//! Read-only local process and indexed thread-path observations.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::os::unix::{ffi::OsStringExt, fs::MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{AgentDetector, AgentState, DetectionFailure};

pub struct CodexDetector;

type Observation<T> = Result<T, DetectionFailure>;

impl AgentDetector for CodexDetector {
    fn name(&self) -> &'static str {
        "codex"
    }

    fn detect(&self, worktree: &Path) -> Observation<AgentState> {
        if !worktree.is_absolute() {
            return Err(DetectionFailure::PathUncertain);
        }
        let Some(home) = resolve_home(std::env::var_os("CODEX_HOME"), std::env::var_os("HOME"))?
        else {
            return Ok(AgentState::NoReference);
        };
        let root = canonical(worktree)?;
        let processes = codex_processes()?;
        let mut failure = None;
        let mut working_dirs = Vec::new();
        for pid in &processes {
            match process_cwd(*pid).and_then(|cwd| {
                if contains(&root, &cwd)? {
                    return Ok(None);
                }
                // A filesystem-root cwd provides no workspace scope (e.g.
                // Desktop helpers and the app server). Keep the process in
                // the census and require the same thread-index observation.
                if cwd.parent().is_some() && contains(&cwd, &root)? {
                    return Err(DetectionFailure::IncompleteCoverage);
                }
                Ok(Some(cwd))
            }) {
                Ok(None) => return Ok(AgentState::Active),
                Ok(Some(cwd)) => working_dirs.push((*pid, cwd)),
                Err(error) => failure = Some(error),
            }
        }
        if let Some(error) = failure {
            return Err(error);
        }
        // A complete local process census is independent of one server's
        // loaded list, history age, or the existence of a writer lock.
        // When live processes exist, their cwd alone cannot describe loaded
        // threads. Require the local thread index and its rollout inventory.
        let state = if processes.is_empty() {
            Ok(AgentState::NoReference)
        } else {
            indexed_paths(&home, &root)
        };
        // Detect births/exits during enumeration. A later start is still a
        // race; callers repeat this observation immediately before deletion.
        if codex_processes()? != processes {
            return Err(DetectionFailure::IncompleteCoverage);
        }
        for (pid, cwd) in working_dirs {
            let current = process_cwd(pid)?;
            if contains(&root, &current)? {
                return Ok(AgentState::Active);
            }
            if current != cwd {
                return Err(DetectionFailure::IncompleteCoverage);
            }
        }
        state
    }
}

fn canonical(path: &Path) -> Observation<PathBuf> {
    fs::canonicalize(path).map_err(|_| DetectionFailure::PathUncertain)
}

// Compare directory identities along ancestors as well as canonical path names:
// case-insensitive volumes and aliases must not hide a live reference.
fn contains(root: &Path, path: &Path) -> Observation<bool> {
    let root = fs::metadata(root).map_err(|_| DetectionFailure::PathUncertain)?;
    for ancestor in path.ancestors() {
        let entry = fs::metadata(ancestor).map_err(|_| DetectionFailure::PathUncertain)?;
        if (entry.dev(), entry.ino()) == (root.dev(), root.ino()) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn resolve_home(
    explicit: Option<OsString>,
    user_home: Option<OsString>,
) -> Observation<Option<PathBuf>> {
    let configured = explicit.is_some();
    let path = if let Some(value) = explicit {
        PathBuf::from(value)
    } else {
        let home = PathBuf::from(user_home.ok_or(DetectionFailure::Unavailable)?);
        if !home.is_absolute() {
            return Err(DetectionFailure::PathUncertain);
        }
        if !fs::metadata(&home)
            .map_err(|_| DetectionFailure::ReadFailed)?
            .is_dir()
        {
            return Err(DetectionFailure::InvalidData);
        }
        home.join(".codex")
    };
    if !path.is_absolute() {
        return Err(DetectionFailure::PathUncertain);
    }
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(DetectionFailure::PathUncertain),
        Ok(metadata) if !metadata.is_dir() => Err(DetectionFailure::InvalidData),
        Ok(_) => canonical(&path).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !configured => Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(DetectionFailure::Unavailable)
        }
        Err(_) => Err(DetectionFailure::ReadFailed),
    }
}

fn output(command: &mut Command) -> Observation<Vec<u8>> {
    let result = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| DetectionFailure::Unavailable)?;
    if !result.status.success() {
        return Err(DetectionFailure::ReadFailed);
    }
    Ok(result.stdout)
}

fn codex_processes() -> Observation<BTreeSet<u32>> {
    // Only executable names, not argv (which may contain a prompt/token).
    // ps -x covers the invoking user's processes without a controlling tty.
    let bytes = output(Command::new("ps").args(["-x", "-o", "pid=", "-o", "comm="]))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| DetectionFailure::InvalidData)?;
    let mut result = BTreeSet::new();
    let mut rows = 0;
    for line in text.lines() {
        let line = line.trim_start();
        let (pid, executable) = line
            .split_once(char::is_whitespace)
            .ok_or(DetectionFailure::InvalidData)?;
        let pid = pid
            .parse::<u32>()
            .ok()
            .filter(|pid| *pid > 0)
            .ok_or(DetectionFailure::InvalidData)?;
        let name = Path::new(executable.trim_start())
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(DetectionFailure::InvalidData)?;
        rows += 1;
        let name = name.to_ascii_lowercase();
        if name == "codex" || name.starts_with("codex-") || name.starts_with("codex ") {
            result.insert(pid);
        }
    }
    if rows == 0 {
        return Err(DetectionFailure::IncompleteCoverage);
    }
    Ok(result)
}

fn process_cwd(pid: u32) -> Observation<PathBuf> {
    // lsof's NUL-delimited cwd name avoids shell parsing and never reads the
    // file descriptor contents. Failure or an ambiguous cwd is not absence.
    let bytes =
        output(Command::new("lsof").args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-F0fn"]))?;
    let mut name = None;
    let mut process = false;
    let mut field = None;
    for token in bytes.split(|byte| *byte == 0) {
        let token = token.strip_prefix(b"\n").unwrap_or(token);
        if token.is_empty() {
            continue;
        }
        match token[0] {
            b'p' if !process && token[1..] == *pid.to_string().as_bytes() => process = true,
            b'f' if process && field.is_none() && &token[1..] == b"cwd" => field = Some(()),
            b'n' if field.is_some() && name.is_none() => {
                name = Some(PathBuf::from(OsString::from_vec(token[1..].to_vec())))
            }
            _ => return Err(DetectionFailure::InvalidData),
        }
    }
    let name = name
        .filter(|path| path.is_absolute())
        .ok_or(DetectionFailure::PathUncertain)?;
    canonical(&name)
}

fn decode_hex(value: &str) -> Observation<PathBuf> {
    if value.is_empty()
        || !value.len().is_multiple_of(2)
        || !value.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(DetectionFailure::InvalidData);
    }
    let bytes = (0..value.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&value[i..i + 2], 16).map_err(|_| DetectionFailure::InvalidData)
        })
        .collect::<Observation<Vec<_>>>()?;
    let path = PathBuf::from(OsString::from_vec(bytes));
    if !path.is_absolute() {
        return Err(DetectionFailure::PathUncertain);
    }
    Ok(path)
}

fn rollout_inventory(home: &Path) -> Observation<BTreeSet<PathBuf>> {
    let mut pending = vec![home.join("sessions"), home.join("archived_sessions")];
    let mut files = BTreeSet::new();
    while let Some(path) = pending.pop() {
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound && path.parent() == Some(home) =>
            {
                continue;
            }
            Err(_) => return Err(DetectionFailure::ReadFailed),
        };
        if metadata.is_dir() {
            for entry in fs::read_dir(&path).map_err(|_| DetectionFailure::ReadFailed)? {
                pending.push(entry.map_err(|_| DetectionFailure::ReadFailed)?.path());
            }
        } else if metadata.is_file()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".jsonl") || name.ends_with(".jsonl.zst"))
        {
            files.insert(path);
        } else {
            return Err(DetectionFailure::UnsupportedFormat);
        }
    }
    Ok(files)
}

type FileStamp = (u64, u64, u64, i64, i64);

fn index_stamp(home: &Path) -> Observation<Vec<FileStamp>> {
    let mut result = Vec::new();
    for name in ["state_5.sqlite", "state_5.sqlite-wal"] {
        match fs::symlink_metadata(home.join(name)) {
            Ok(meta) if meta.is_file() => result.push((
                meta.dev(),
                meta.ino(),
                meta.size(),
                meta.mtime(),
                meta.mtime_nsec(),
            )),
            Ok(_) => return Err(DetectionFailure::UnsupportedFormat),
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound && name.ends_with("-wal") => {}
            Err(_) => return Err(DetectionFailure::ReadFailed),
        }
    }
    Ok(result)
}

fn index_directory(home: &Path) -> Observation<PathBuf> {
    if let Some(value) = std::env::var_os("CODEX_SQLITE_HOME") {
        let path = PathBuf::from(value);
        if !path.is_absolute() {
            return Err(DetectionFailure::PathUncertain);
        }
        let metadata = fs::symlink_metadata(&path).map_err(|_| DetectionFailure::ReadFailed)?;
        if !metadata.is_dir() {
            return Err(DetectionFailure::PathUncertain);
        }
        return canonical(&path);
    }
    // The CLI default and Desktop's sqlite subdirectory are supported. If
    // both have a state index, the effective store is not unambiguous.
    let nested = home.join("sqlite");
    let mut dirs = Vec::new();
    for dir in [home.to_path_buf(), nested] {
        match fs::symlink_metadata(&dir) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(DetectionFailure::PathUncertain),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(DetectionFailure::ReadFailed),
        }
        match fs::symlink_metadata(dir.join("state_5.sqlite")) {
            Ok(metadata) if metadata.is_file() => dirs.push(dir),
            Ok(_) => return Err(DetectionFailure::UnsupportedFormat),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(DetectionFailure::ReadFailed),
        }
    }
    if dirs.len() != 1 {
        return Err(DetectionFailure::IncompleteCoverage);
    }
    Ok(dirs.remove(0))
}

fn indexed_paths(home: &Path, root: &Path) -> Observation<AgentState> {
    // The currently documented local state DB schema. Do not search arbitrary
    // .sqlite files or parse conversations. An unindexed rollout is unknown.
    let index = index_directory(home)?;
    let state = index.join("state_5.sqlite");
    let metadata =
        fs::symlink_metadata(&state).map_err(|_| DetectionFailure::IncompleteCoverage)?;
    if !metadata.is_file() {
        return Err(DetectionFailure::UnsupportedFormat);
    }
    for entry in fs::read_dir(&index).map_err(|_| DetectionFailure::ReadFailed)? {
        let name = entry.map_err(|_| DetectionFailure::ReadFailed)?.file_name();
        if name.to_str().is_some_and(|name| {
            name.starts_with("state_") && name.ends_with(".sqlite") && name != "state_5.sqlite"
        }) {
            return Err(DetectionFailure::UnsupportedFormat);
        }
    }
    let stamp = index_stamp(&index)?;
    let before = rollout_inventory(home)?;
    // Hex protects delimiters in arbitrary filesystem paths. Only cwd and
    // rollout_path are selected; neither thread contents nor auth are read.
    let bytes = output(
        Command::new("sqlite3")
            .args([
                "-readonly",
                "-batch",
                "-init",
                "/dev/null",
                "-noheader",
                "-separator",
                "\t",
            ])
            .arg(&state)
            .arg("SELECT hex(cwd), hex(rollout_path) FROM threads;"),
    )?;
    let text = std::str::from_utf8(&bytes).map_err(|_| DetectionFailure::InvalidData)?;
    let mut indexed = BTreeSet::new();
    let mut historical = false;
    let mut uncertain = false;
    for line in text.lines() {
        let (cwd, rollout) = line.split_once('\t').ok_or(DetectionFailure::InvalidData)?;
        let cwd = decode_hex(cwd)?;
        let rollout = decode_hex(rollout)?;
        if !indexed.insert(rollout) {
            return Err(DetectionFailure::InvalidData);
        }
        match canonical(&cwd) {
            Ok(cwd) => historical |= contains(root, &cwd)? || contains(&cwd, root)?,
            Err(_) => uncertain = true,
        }
    }
    if historical {
        return Ok(AgentState::Historical);
    }
    if uncertain {
        return Err(DetectionFailure::PathUncertain);
    }
    if indexed.is_empty()
        || indexed != before
        || rollout_inventory(home)? != before
        || index_stamp(&index)? != stamp
        || index_directory(home)? != index
    {
        return Err(DetectionFailure::IncompleteCoverage);
    }
    Ok(AgentState::NoReference)
}
