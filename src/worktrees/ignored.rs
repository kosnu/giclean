// User-configured opt-in only. Inspect collapsed ignored directories without following links.
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Default)]
pub(crate) struct Policy {
    regenerable: Vec<PathBuf>,
    same_as_main: Vec<PathBuf>,
    configured: bool,
}

pub(super) fn relative_path(value: &std::ffi::OsStr) -> Option<PathBuf> {
    let path = PathBuf::from(value);
    (!path.as_os_str().is_empty()
        && path.components().all(|part| matches!(part, Component::Normal(name) if !name.to_string_lossy().eq_ignore_ascii_case(".git")))
        && value.to_str().is_some_and(|value| !value.chars().any(char::is_control) && !value.split('/').any(|part| matches!(part, "." | ".."))))
        .then_some(path)
}

impl Policy {
    pub(super) fn load_default() -> Result<Self, String> {
        // XDG config paths must be absolute; never discover repository-local policy.
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|path| path.is_absolute())
                    .map(|path| path.join(".config"))
            });
        let Some(path) = base.map(|base| base.join("giclean/ignored.conf")) else {
            return Ok(Self::default());
        };
        match fs::symlink_metadata(&path) {
            Ok(_) => Self::load(&path),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                Ok(Self::default())
            }
            Err(_) => Err("cannot inspect default ignored policy".into()),
        }
    }

    pub(super) fn load(path: &Path) -> Result<Self, String> {
        if !fs::metadata(path).is_ok_and(|m| m.is_file()) {
            return Err("ignored policy must be a readable regular file".into());
        }
        let text = fs::read_to_string(path).map_err(|_| "cannot read ignored policy")?;
        let mut policy = Self {
            configured: true,
            ..Self::default()
        };
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let invalid = || format!("invalid ignored policy at line {}", i + 1);
            let (key, value) = line.split_once('=').ok_or_else(invalid)?;
            let path = relative_path(value.trim().as_ref()).ok_or_else(invalid)?;
            let list = match key.trim() {
                "regenerable" => &mut policy.regenerable,
                "same-as-main" => &mut policy.same_as_main,
                _ => return Err(invalid()),
            };
            if !list.contains(&path) {
                list.push(path);
            }
        }
        Ok(policy)
    }

    pub(super) fn add_regenerable(&mut self, paths: Vec<PathBuf>) {
        self.regenerable.extend(paths);
    }

    pub(super) fn reports_details(&self) -> bool {
        self.configured || !self.regenerable.is_empty()
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Denial {
    NotAllowed,
    Symlink,
    NestedRepository,
    NotRegular,
    MainMissing,
    Different,
    Unreadable,
}

impl Denial {
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::NotAllowed => "not_allowed",
            Self::Symlink => "symlink",
            Self::NestedRepository => "nested_repository",
            Self::NotRegular => "not_regular",
            Self::MainMissing => "main_missing",
            Self::Different => "different_from_main",
            Self::Unreadable => "unreadable",
        }
    }
}

#[derive(Default)]
pub(super) struct Matches {
    pub(super) regenerable: usize,
    pub(super) same_as_main: Vec<PathBuf>,
}

fn exists(path: &Path) -> Result<bool, Denial> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Denial::Unreadable),
    }
}

fn check_directory(path: &Path) -> Result<(), Denial> {
    if exists(&path.join(".git"))?
        || (exists(&path.join("HEAD"))?
            && exists(&path.join("objects"))?
            && exists(&path.join("refs"))?)
    {
        return Err(Denial::NestedRepository);
    }
    Ok(())
}

// The worktree root itself may contain .git. Every relative parent must be a
// real directory outside nested Git repositories.
fn metadata(root: &Path, relative: &Path, main: bool) -> Result<Metadata, Denial> {
    let read = |path: &Path| {
        fs::symlink_metadata(path).map_err(|e| {
            if main && e.kind() == std::io::ErrorKind::NotFound {
                Denial::MainMissing
            } else {
                Denial::Unreadable
            }
        })
    };
    let root_metadata = read(root)?;
    if root_metadata.file_type().is_symlink() {
        return Err(Denial::Symlink);
    }
    if !root_metadata.is_dir() {
        return Err(Denial::NotRegular);
    }
    let mut path = root.to_path_buf();
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        let m = read(&path)?;
        if m.file_type().is_symlink() {
            return Err(Denial::Symlink);
        }
        if parts.peek().is_none() {
            return Ok(m);
        }
        if !m.is_dir() {
            return Err(Denial::NotRegular);
        }
        check_directory(&path)?;
    }
    Err(Denial::NotAllowed)
}

#[cfg(unix)]
fn unchanged(a: &Metadata, b: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.is_file()
        && b.is_file()
        && a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
}

#[cfg(not(unix))]
fn unchanged(a: &Metadata, b: &Metadata) -> bool {
    a.is_file()
        && b.is_file()
        && a.len() == b.len()
        && a.modified()
            .is_ok_and(|t| b.modified().is_ok_and(|u| t == u))
}

fn compare(root: &Path, main: &Path, relative: &Path) -> Result<(), Denial> {
    // A bare repository is not a primary worktree containing user files.
    if !exists(&main.join(".git"))? {
        return Err(Denial::MainMissing);
    }
    let a = metadata(root, relative, false)?;
    let b = metadata(main, relative, true)?;
    if !a.is_file() || !b.is_file() {
        return Err(Denial::NotRegular);
    }
    if a.len() != b.len() {
        return Err(Denial::Different);
    }
    let open = |r: &Path| File::open(r.join(relative)).map_err(|_| Denial::Unreadable);
    let (mut first, mut second) = (open(root)?, open(main)?);
    let get = |f: &File| f.metadata().map_err(|_| Denial::Unreadable);
    if !unchanged(&a, &get(&first)?) || !unchanged(&b, &get(&second)?) {
        return Err(Denial::Unreadable);
    }
    let mut x = [0; 8192];
    let mut y = [0; 8192];
    let mut remaining = a.len();
    while remaining > 0 {
        let n = remaining.min(x.len() as u64) as usize;
        first
            .read_exact(&mut x[..n])
            .map_err(|_| Denial::Unreadable)?;
        second
            .read_exact(&mut y[..n])
            .map_err(|_| Denial::Unreadable)?;
        if x[..n] != y[..n] {
            return Err(Denial::Different);
        }
        remaining -= n as u64;
    }
    if first.read(&mut x[..1]).map_err(|_| Denial::Unreadable)? != 0
        || second.read(&mut y[..1]).map_err(|_| Denial::Unreadable)? != 0
        || !unchanged(&a, &get(&first)?)
        || !unchanged(&b, &get(&second)?)
        || !unchanged(&a, &metadata(root, relative, false)?)
        || !unchanged(&b, &metadata(main, relative, true)?)
    {
        return Err(Denial::Unreadable);
    }
    Ok(())
}

pub(super) fn inspect(
    root: &Path,
    main: &Path,
    relative: &Path,
    policy: &Policy,
    matches: &mut Matches,
) -> Result<(), Denial> {
    if !policy.reports_details() || relative_path(relative.as_os_str()).is_none() {
        return Err(Denial::NotAllowed);
    }
    // A directly reported symlink or a symlink in its ancestors is not permitted.
    metadata(root, relative, false)?;
    let mut pending = vec![relative.to_path_buf()];
    while let Some(path) = pending.pop() {
        if path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(".git"))
        {
            return Err(Denial::NestedRepository);
        }
        // Exact-file rules take precedence even inside a regenerable directory.
        if policy.same_as_main.contains(&path) {
            compare(root, main, &path)?;
            matches.same_as_main.push(path);
            continue;
        }
        let m = fs::symlink_metadata(root.join(&path)).map_err(|_| Denial::Unreadable)?;
        let permitted = policy
            .regenerable
            .iter()
            .any(|entry| path.starts_with(entry));
        if m.is_dir() {
            check_directory(&root.join(&path))?;
            if !permitted
                && !policy
                    .regenerable
                    .iter()
                    .chain(&policy.same_as_main)
                    .any(|entry| entry.starts_with(&path))
            {
                return Err(Denial::NotAllowed);
            }
            let mut children = 0;
            for entry in fs::read_dir(root.join(&path)).map_err(|_| Denial::Unreadable)? {
                children += 1;
                pending.push(path.join(entry.map_err(|_| Denial::Unreadable)?.file_name()));
            }
            if !permitted && children == 0 {
                return Err(Denial::NotAllowed);
            }
            if permitted {
                matches.regenerable += 1;
            }
        } else if m.file_type().is_symlink()
            && policy
                .same_as_main
                .iter()
                .any(|entry| entry.starts_with(&path))
        {
            return Err(Denial::Symlink);
        } else if !permitted {
            return Err(Denial::NotAllowed);
        } else if !m.is_file() && !m.file_type().is_symlink() {
            return Err(Denial::NotRegular);
        } else {
            // Existing regenerable directories can contain symlink entries (e.g.
            // pnpm). Never traverse them; exact-file matching rejects symlinks.
            matches.regenerable += 1;
        }
    }
    Ok(())
}

// Same-as-main copies are re-read once more immediately before reporting a
// candidate or invoking Git removal, after the agent and activity checks.
pub(super) fn recheck_copies(
    root: &Path,
    main: &Path,
    matches: &Matches,
) -> Result<(), (PathBuf, Denial)> {
    for path in &matches.same_as_main {
        compare(root, main, path).map_err(|denial| (path.clone(), denial))?;
    }
    Ok(())
}
