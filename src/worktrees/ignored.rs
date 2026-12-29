// User-configured opt-in only. Inspect collapsed ignored directories without following links.
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub(crate) struct Policy {
    global: Rules,
    repositories: BTreeMap<PathBuf, Rules>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Rules {
    regenerable: Vec<PathBuf>,
    same_as_main: Vec<PathBuf>,
    exclude: Vec<PathBuf>,
    pub(super) use_gitignore: bool,
    configured: bool,
}

pub(crate) fn relative_path(value: &std::ffi::OsStr) -> Option<PathBuf> {
    let path = PathBuf::from(value);
    (!path.as_os_str().is_empty()
        && path.components().all(|part| matches!(part, Component::Normal(name) if !name.to_string_lossy().eq_ignore_ascii_case(".git")))
        && value.to_str().is_some_and(|value| !value.chars().any(char::is_control) && !value.split('/').any(|part| matches!(part, "." | ".."))))
        .then_some(path)
}

impl Rules {
    fn parse(value: &toml::Value, repository: bool) -> Result<Self, String> {
        let invalid = || "invalid ignored policy key or value".to_owned();
        let mut rules = Self {
            configured: true,
            ..Self::default()
        };
        for (key, value) in value.as_table().ok_or_else(invalid)? {
            let target = match key.as_str() {
                "regenerable" => &mut rules.regenerable,
                "same-as-main" => &mut rules.same_as_main,
                "exclude" if repository => &mut rules.exclude,
                "use-gitignore" if repository => {
                    rules.use_gitignore = value.as_bool().ok_or_else(invalid)?;
                    continue;
                }
                _ => return Err(invalid()),
            };
            for entry in value.as_array().ok_or_else(invalid)? {
                let path = relative_path(entry.as_str().ok_or_else(invalid)?.as_ref())
                    .ok_or_else(invalid)?;
                if !target.contains(&path) {
                    target.push(path);
                }
            }
        }
        Ok(rules)
    }

    fn write_snapshot(&self, out: &mut Vec<u8>) {
        use std::io::Write;
        for (key, paths) in [
            ("regenerable", &self.regenerable),
            ("same-as-main", &self.same_as_main),
            ("exclude", &self.exclude),
        ] {
            if paths.is_empty() {
                continue;
            }
            write!(out, "{key} = [").unwrap();
            for (index, path) in paths.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                // JSON string escaping is also valid TOML basic-string escaping
                // for the validated, control-free UTF-8 paths.
                crate::json::string(out, path.to_str().expect("validated path")).unwrap();
            }
            out.extend_from_slice(b"]\n");
        }
        if self.use_gitignore {
            out.extend_from_slice(b"use-gitignore = true\n");
        }
    }

    pub(super) fn reports_details(&self) -> bool {
        self.configured || !self.regenerable.is_empty() || !self.same_as_main.is_empty()
    }

    pub(super) fn needs_gitignore(&self, path: &Path) -> bool {
        !self.same_as_main.iter().any(|entry| entry == path)
            && !self.regenerable.iter().any(|entry| path.starts_with(entry))
    }
}

impl Policy {
    pub(crate) fn parse(
        global: Option<toml::Value>,
        repositories: Option<toml::Value>,
    ) -> Result<Self, String> {
        let mut policy = Self::default();
        if let Some(value) = global {
            policy.global = Rules::parse(&value, false)?;
        }
        if let Some(value) = repositories {
            let invalid = || "invalid repository ignored policy".to_owned();
            for (key, value) in value.as_table().ok_or_else(invalid)? {
                let path = PathBuf::from(key);
                if !path.is_absolute()
                    || key.chars().any(char::is_control)
                    || path
                        .components()
                        .any(|part| matches!(part, Component::ParentDir))
                {
                    return Err(invalid());
                }
                let table = value.as_table().ok_or_else(invalid)?;
                if table.len() != 1 {
                    return Err(invalid());
                }
                let rules = Rules::parse(table.get("ignored").ok_or_else(invalid)?, true)?;
                policy.repositories.insert(path, rules);
            }
        }
        Ok(policy)
    }

    pub(super) fn add_regenerable(&mut self, paths: Vec<PathBuf>) {
        self.global.regenerable.extend(paths);
    }

    pub(super) fn add_same_as_main(&mut self, paths: Vec<PathBuf>) {
        self.global.same_as_main.extend(paths);
    }

    pub(super) fn resolve(&self, main: &Path) -> Result<Rules, String> {
        let mut rules = self.global.clone();
        if self.repositories.is_empty() {
            return Ok(rules);
        }
        let main = main
            .canonicalize()
            .map_err(|_| "cannot resolve primary worktree for ignored policy")?;
        let identity = crate::review::directory_identity(&main)?;
        let mut selected = None;
        for (path, candidate) in &self.repositories {
            if path.canonicalize().is_ok_and(|path| {
                path == main
                    || crate::review::directory_identity(&path).is_ok_and(|other| other == identity)
            }) && selected.replace(candidate).is_some()
            {
                return Err("multiple ignored policies match the primary worktree".into());
            }
        }
        if let Some(candidate) = selected {
            rules.configured = true;
            rules
                .regenerable
                .extend(candidate.regenerable.iter().cloned());
            rules
                .same_as_main
                .extend(candidate.same_as_main.iter().cloned());
            rules.exclude = candidate.exclude.clone();
            rules.use_gitignore = candidate.use_gitignore;
        }
        Ok(rules)
    }

    // Batch forwards only the validated policy snapshot; the child resolves
    // its own primary worktree even when launched from a linked worktree.
    pub(crate) fn snapshot(&self) -> String {
        let mut out = Vec::new();
        if self.global.reports_details() {
            out.extend_from_slice(b"[ignored]\n");
            self.global.write_snapshot(&mut out);
        }
        for (path, rules) in &self.repositories {
            out.extend_from_slice(b"[repositories.");
            crate::json::string(&mut out, path.to_str().expect("validated repository path"))
                .unwrap();
            out.extend_from_slice(b".ignored]\n");
            rules.write_snapshot(&mut out);
        }
        String::from_utf8(out).expect("UTF-8 ignored policy")
    }

    pub(crate) fn parse_snapshot(text: &str) -> Result<Self, String> {
        let mut table: toml::Table =
            toml::from_str(text).map_err(|_| "invalid ignored policy snapshot")?;
        let policy = Self::parse(table.remove("ignored"), table.remove("repositories"))?;
        if !table.is_empty() {
            return Err("invalid ignored policy snapshot".into());
        }
        Ok(policy)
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
    Excluded,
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
            Self::Excluded => "excluded_from_gitignore",
        }
    }
}

#[derive(Default)]
pub(super) struct Matches {
    pub(super) regenerable: usize,
    pub(super) gitignore: usize,
    pub(super) auto_enabled: bool,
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

// Protection must not be bypassed by an alternate spelling on a
// case-insensitive filesystem. Compare identities only for protection rules,
// never to broaden an explicit or automatic deletion permission.
fn protects_alias(
    root: &Path,
    path: &Path,
    rule: &Path,
    rule_metadata: &Metadata,
    exact: bool,
) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let depth = rule.components().count();
        let length = path.components().count();
        if length < depth || (exact && length != depth) {
            return false;
        }
        let prefix: PathBuf = path.components().take(depth).collect();
        if let Ok(a) = fs::symlink_metadata(root.join(prefix)) {
            return (a.dev(), a.ino()) == (rule_metadata.dev(), rule_metadata.ino());
        }
    }
    false
}

// Only tracked repository .gitignore rules can grant automatic permission.
// Git's actual matching semantics (including nested files and negations)
// select the source; local/global ignores never independently authorize removal.
pub(super) fn gitignore_matches(
    root: &Path,
    paths: &[&str],
    tracked: &BTreeSet<Vec<u8>>,
    progress: &crate::Progress,
) -> Result<BTreeSet<PathBuf>, String> {
    if paths.is_empty() {
        return Ok(BTreeSet::new());
    }
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path.as_bytes());
        input.push(0);
    }
    let output = progress
        .output_with_input(
            &mut super::at(
                root,
                &[
                    "check-ignore",
                    "--verbose",
                    "--non-matching",
                    "-z",
                    "--stdin",
                ],
            ),
            &input,
        )
        .map_err(|_| "could not inspect .gitignore matches")?;
    if !matches!(output.status.code(), Some(0 | 1)) || output.stdout.last() != Some(&0) {
        return Err("could not inspect .gitignore matches".into());
    }
    let fields: Vec<_> = output.stdout[..output.stdout.len() - 1]
        .split(|&byte| byte == 0)
        .collect();
    if fields.len() != paths.len() * 4 {
        return Err("invalid .gitignore match response".into());
    }
    let mut matches = BTreeSet::new();
    for (path, [source, line, pattern, reported]) in paths.iter().zip(fields.as_chunks::<4>().0) {
        if *reported != path.as_bytes() {
            return Err("invalid .gitignore match path".into());
        }
        if tracked.contains(*source)
            && !line.is_empty()
            && line.iter().all(u8::is_ascii_digit)
            && !pattern.is_empty()
            && !pattern.starts_with(b"!")
        {
            matches.insert(PathBuf::from(path));
        }
    }
    Ok(matches)
}

pub(super) fn inspect(
    root: &Path,
    main: &Path,
    relative: &Path,
    policy: &Rules,
    automatic: bool,
    matches: &mut Matches,
) -> Result<(), Denial> {
    if !policy.reports_details() || relative_path(relative.as_os_str()).is_none() {
        return Err(Denial::NotAllowed);
    }
    // A directly reported symlink or a symlink in its ancestors is not permitted.
    metadata(root, relative, false)?;
    let aliases = |rules: &[PathBuf]| -> Result<Vec<_>, Denial> {
        let mut result = Vec::new();
        for rule in rules {
            match fs::symlink_metadata(root.join(rule)) {
                Ok(meta) => result.push((rule.clone(), meta)),
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) => {}
                Err(_) => return Err(Denial::Unreadable),
            }
        }
        Ok(result)
    };
    let same_aliases = if policy.use_gitignore {
        aliases(&policy.same_as_main)?
    } else {
        Vec::new()
    };
    let excluded_aliases = if automatic {
        aliases(&policy.exclude)?
    } else {
        Vec::new()
    };
    let mut pending = vec![relative.to_path_buf()];
    while let Some(path) = pending.pop() {
        if path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(".git"))
        {
            return Err(Denial::NestedRepository);
        }
        // Exact-file rules take precedence even inside a regenerable directory.
        if policy.same_as_main.contains(&path)
            || same_aliases
                .iter()
                .any(|(rule, meta)| protects_alias(root, &path, rule, meta, true))
        {
            compare(root, main, &path)?;
            matches.same_as_main.push(path);
            continue;
        }
        let m = fs::symlink_metadata(root.join(&path)).map_err(|_| Denial::Unreadable)?;
        let explicit = policy
            .regenerable
            .iter()
            .any(|entry| path.starts_with(entry));
        // Git cannot re-include a descendant of an excluded directory.
        // Explicit rules remain independent of automatic permission.
        let excluded = automatic
            && !explicit
            && (policy.exclude.iter().any(|entry| path.starts_with(entry))
                || excluded_aliases
                    .iter()
                    .any(|(rule, meta)| protects_alias(root, &path, rule, meta, false)));
        let permitted = explicit || (automatic && !excluded);
        let denial = if automatic && excluded {
            Denial::Excluded
        } else {
            Denial::NotAllowed
        };
        if m.is_dir() {
            check_directory(&root.join(&path))?;
            if !permitted
                && !policy
                    .regenerable
                    .iter()
                    .chain(&policy.same_as_main)
                    .any(|entry| entry.starts_with(&path))
            {
                return Err(denial);
            }
            let mut children = 0;
            for entry in fs::read_dir(root.join(&path)).map_err(|_| Denial::Unreadable)? {
                children += 1;
                pending.push(path.join(entry.map_err(|_| Denial::Unreadable)?.file_name()));
            }
            if !permitted && children == 0 {
                return Err(denial);
            }
            if permitted {
                if explicit {
                    matches.regenerable += 1;
                } else {
                    matches.gitignore += 1;
                }
            }
        } else if m.file_type().is_symlink()
            && policy
                .same_as_main
                .iter()
                .any(|entry| entry.starts_with(&path))
        {
            return Err(Denial::Symlink);
        } else if !permitted {
            return Err(denial);
        } else if !m.is_file() && !m.file_type().is_symlink() {
            return Err(Denial::NotRegular);
        } else {
            // Existing regenerable directories can contain symlink entries (e.g.
            // pnpm). Never traverse them; exact-file matching rejects symlinks.
            if explicit {
                matches.regenerable += 1;
            } else {
                matches.gitignore += 1;
            }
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
