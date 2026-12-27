use super::*;
use std::io::Write;

// Manual review is intentionally separate from verify_commits: a known merge
// operation/staged index can be discarded by a human, never by automatic prune.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct RegistrationReview {
    head: String,
    unique: BTreeSet<String>,
    staged: usize,
    unmerged: usize,
    merging: bool,
    auto_merge_tree: bool,
    agent: Option<giclean::agents::Protection>,
}
impl RegistrationReview {
    pub(super) fn description(&self) -> String {
        format!(
            "HEAD {}; {} commits outside retained refs; {} staged/changed paths; {} unmerged index paths; merge operation {}; AUTO_MERGE tree {}; agent usage {}",
            self.head,
            self.unique.len(),
            self.staged,
            self.unmerged,
            if self.merging {
                "present"
            } else {
                "not present"
            },
            if self.auto_merge_tree {
                "present"
            } else {
                "not present"
            },
            match self.agent {
                Some(giclean::agents::Protection::Clear) => "no reference observed",
                Some(giclean::agents::Protection::Active) => "active",
                Some(giclean::agents::Protection::Unknown) => "unknown",
                None => "not inspected",
            }
        )
    }
}

pub(super) fn review_target(
    snapshot: &Snapshot,
    name: &str,
    age: Duration,
    manual: bool,
) -> Result<(Target, RegistrationReview), String> {
    if !snapshot.candidates.contains(name) && !snapshot.retained.contains_key(name) {
        return Err("registration is not prunable; retained".into());
    }
    // Membership above establishes an actual single directory entry, not a path.
    let path = snapshot.common.join("worktrees").join(name);
    let marker =
        fs::read_to_string(path.join("gitdir")).map_err(|_| "unreadable registration marker")?;
    let marker = Path::new(marker.trim_end_matches('\n'));
    let workpath = marker
        .parent()
        .ok_or("invalid registration path")?
        .to_owned();
    if !registration_missing(&workpath) {
        return Err("registration marker or identity uncertain; retained".into());
    }
    let target = Target {
        admin: path.clone(),
        workpath,
        identity: directory_identity(&path)?,
    };
    let current = SystemTime::now();
    if manual
        && registration_files(snapshot, name)
            .iter()
            .any(|(_, _, modified)| {
                current
                    .duration_since(*modified)
                    .map_or(true, |elapsed| elapsed < age)
            })
    {
        return Err("registration younger than selected age; retained".into());
    }
    verify_metadata(&path, true)?;
    // Check the plain commondir pointer before opening a registration as a Git
    // repository; never read another repository's configuration for a review.
    let pointer =
        fs::read_to_string(path.join("commondir")).map_err(|_| "unreadable commondir; retained")?;
    let pointer = pointer.strip_suffix('\n').unwrap_or(&pointer);
    if pointer.is_empty()
        || pointer.contains(['\r', '\n'])
        || fs::canonicalize(path.join(pointer)).map_err(|_| "unverifiable commondir; retained")?
            != fs::canonicalize(&snapshot.common)
                .map_err(|_| "unverifiable repository common directory")?
    {
        return Err("registration common directory mismatch; retained".into());
    }
    let common = registration_git(
        &path,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    if fs::canonicalize(common.trim()).map_err(|_| "unverifiable common directory")?
        != fs::canonicalize(&snapshot.common)
            .map_err(|_| "unverifiable repository common directory")?
    {
        return Err("registration points to a different repository; retained".into());
    }
    let head = registration_git(&path, &["rev-parse", "--verify", "HEAD^{commit}"])?
        .trim()
        .to_owned();
    let field = format!(
        "worktree {}\0",
        target.workpath.to_str().ok_or("invalid worktree path")?
    );
    let record = snapshot
        .list
        .split_inclusive("\0\0")
        .find(|record| record.starts_with(&field))
        .ok_or("registration missing from Git list")?;
    if !crate::valid_oid(&head) || !record.split('\0').any(|f| f == format!("HEAD {head}")) {
        return Err("registration HEAD differs from Git list; retained".into());
    }
    if !fs::symlink_metadata(path.join("index")).is_ok_and(|m| m.is_file()) {
        return Err("missing or invalid registration index; retained".into());
    }
    let mut commits = registered_history(&path, &head)?;
    match fs::read_to_string(path.join("MERGE_HEAD")) {
        Ok(data) => {
            if data.trim().is_empty() || !data.lines().all(crate::valid_oid) {
                return Err("invalid MERGE_HEAD; retained".into());
            }
            commits.extend(data.lines().map(str::to_owned));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err("unreadable MERGE_HEAD; retained".into()),
    }
    for oid in &commits {
        if !crate::valid_oid(oid)
            || registration_git(&path, &["cat-file", "-t", oid])?.trim() != "commit"
        {
            return Err("unverified registered history; retained".into());
        }
    }
    let mut revs = vec!["rev-list"];
    revs.extend(commits.iter().map(String::as_str));
    revs.push("--not");
    revs.extend(snapshot.refs.lines());
    revs.push("--");
    let unique = registration_git(&path, &revs)?
        .lines()
        .map(|oid| {
            if crate::valid_oid(oid) {
                Ok(oid.to_owned())
            } else {
                Err("invalid unique commit")
            }
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let staged = registration_git(
        &path,
        &["diff-index", "--cached", "--name-only", "-z", &head, "--"],
    )?
    .split_terminator('\0')
    .collect::<BTreeSet<_>>()
    .len();
    let unmerged_output = registration_git(&path, &["ls-files", "--unmerged", "-z"])?;
    let unmerged = unmerged_output
        .split_terminator('\0')
        .map(|entry| {
            entry
                .split_once('\t')
                .map(|(_, file)| file)
                .ok_or("invalid unmerged index")
        })
        .collect::<Result<BTreeSet<_>, _>>()?
        .len();
    let merging = path.join("MERGE_HEAD").exists();
    let auto_merge_tree = path.join("AUTO_MERGE").exists();
    if auto_merge_tree {
        let oid =
            fs::read_to_string(path.join("AUTO_MERGE")).map_err(|_| "unreadable AUTO_MERGE")?;
        if !crate::valid_oid(oid.trim())
            || registration_git(&path, &["cat-file", "-t", oid.trim()])?.trim() != "tree"
        {
            return Err("unverified AUTO_MERGE tree; retained".into());
        }
    }
    // Other operations or incomplete merge state are not silently interpreted.
    if !merging && (path.join("MERGE_MODE").exists() || auto_merge_tree) {
        return Err("unverifiable merge state; retained".into());
    }
    let agent = if manual {
        Some(
            giclean::agents::inspect(&target.workpath, &[&giclean::agents::codex::CodexDetector])
                .protection(),
        )
    } else {
        None
    };
    if agent == Some(giclean::agents::Protection::Active) {
        return Err("active agent reference; retained".into());
    }
    Ok((
        target,
        RegistrationReview {
            head,
            unique,
            staged,
            unmerged,
            merging,
            auto_merge_tree,
            agent,
        },
    ))
}

pub(super) fn review_registration(name: &str, age: Duration, execute: bool) -> Result<(), String> {
    let mut initial = inspect(age, true, true, false, false)?;
    let (target, summary) = review_target(&initial, name, age, true)?;
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "Registration {name:?}, worktree {:?}\n{}",
        target.workpath,
        summary.description()
    )
    .map_err(|e| e.to_string())?;
    if let Some(reason) = initial.retained.get(name) {
        writeln!(out, "Automatic decision: {reason:?}").map_err(|e| e.to_string())?;
    }
    for oid in &summary.unique {
        writeln!(out, "  {oid}").map_err(|e| e.to_string())?;
    }
    writeln!(out,"Deletion scope: registration metadata only; worktree directories, branches and other registrations remain.\nWARNING: staged index/merge progress, reflogs and otherwise unreachable commits may be lost; no automatic backup or recovery is provided. Agent usage may be unknown. Stop any related Git/agent operations before confirming.").map_err(|e| e.to_string())?;
    if !execute || !crate::review::confirm(&mut out)? {
        writeln!(out, "Nothing pruned.").map_err(|e| e.to_string())?;
        return Ok(());
    }
    let current = inspect(age, true, true, false, false)?;
    let (current_target, current_summary) = review_target(&current, name, age, true)?;
    if initial != current || current_target != target || current_summary != summary {
        return Err("registration or repository changed; nothing pruned".into());
    }
    // Restrict the already validated snapshot to the exact confirmed registration.
    initial.candidates = BTreeSet::from([name.into()]);
    initial.targets = BTreeMap::from([(name.into(), target)]);
    let workpath = &initial.targets[name].workpath;
    initial.after_list = initial
        .list
        .split_inclusive("\0\0")
        .filter(|record| {
            !record
                .split('\0')
                .next()
                .and_then(|field| field.strip_prefix("worktree "))
                .is_some_and(|path| Path::new(path) == workpath)
        })
        .collect();
    selective_prune(&initial, age, false, true)?;
    if git(&["worktree", "list", "--porcelain", "-z"])? != initial.after_list {
        return Err("post-prune registration list differs; inspect repository".into());
    }
    writeln!(out, "Pruned registration {name:?} only.").map_err(|e| e.to_string())?;
    Ok(())
}
