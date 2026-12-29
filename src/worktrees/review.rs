use super::*;
use crate::review::{Inspection, Rejection, select};

#[derive(Debug, PartialEq, Eq)]
struct ReviewSnapshot {
    tree: Worktree,
    root: PathBuf,
    admin: PathBuf,
    root_identity: (u64, u64),
    admin_identity: (u64, u64),
    remote: (String, String),
    merged_at: SystemTime,
    latest_activity: SystemTime,
    agent: Option<String>,
    detail: Option<String>,
    summary: crate::review::CommitSummary,
}

fn review_snapshot(
    requested: &Path,
    age: Duration,
    include_detached: bool,
    ignored_policy: &IgnoredPolicy,
    progress: &Progress,
) -> Inspection<ReviewSnapshot> {
    let current = fs::canonicalize(
        git_text(&["rev-parse", "--show-toplevel"], progress)?.trim_end_matches('\n'),
    )
    .map_err(|_| "cannot verify current worktree")?;
    let root = fs::canonicalize(requested);
    let mut trees = snapshot(include_detached, progress)?;
    let main = trees.first().ok_or("missing main worktree")?.path.clone();
    let index = trees
        .iter()
        .position(|tree| {
            tree.path == requested
                || root
                    .as_ref()
                    .is_ok_and(|root| fs::canonicalize(&tree.path).is_ok_and(|path| &path == root))
        })
        .ok_or("selected worktree not registered")?;
    let tree = trees.remove(index);
    let protection = if index == 0 {
        Some(ReasonCode::MainWorktree)
    } else if root.as_ref().is_ok_and(|root| root == &current) {
        Some(ReasonCode::CurrentWorktree)
    } else if tree.protection.is_some() {
        tree.protection
    } else if tree
        .branch
        .as_deref()
        .is_some_and(|name| matches!(name, "main" | "master" | "production"))
    {
        Some(ReasonCode::ProtectedBranch)
    } else {
        None
    };
    if let Some(reason) = protection {
        return Err(Rejection::retained(
            reason,
            "main/current/locked/protected or otherwise unsupported worktree; retained",
        ));
    }
    let root = root.map_err(|_| "cannot resolve selected worktree")?;
    let target = Target::Worktree {
        path: tree.path.clone(),
        branch: tree.branch.clone(),
        oid: tree.oid.clone(),
    };
    let mut decision = Decision::new(target, ReasonCode::NotInspected);
    protect_with_agents(&tree, &mut decision);
    if decision.reason == ReasonCode::AgentActive {
        return Err(Rejection::retained(
            ReasonCode::AgentActive,
            "active agent reference; retained",
        ));
    }
    let agent = decision.detail.clone();
    let admin = private_git_dir(&tree.path, progress)?;
    let root_identity = crate::review::directory_identity(&root)?;
    let admin_identity = crate::review::directory_identity(&admin)?;
    let expected_common = git_text(
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        progress,
    )?;
    let actual_common = git_command_text(
        at(
            &root,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        ),
        "rev-parse",
        progress,
    )?;
    if fs::canonicalize(expected_common.trim()).map_err(|_| "cannot verify common directory")?
        != fs::canonicalize(actual_common.trim())
            .map_err(|_| "cannot verify selected common directory")?
        || git_command_text(
            at(&root, &["rev-parse", "--verify", "HEAD"]),
            "rev-parse",
            progress,
        )?
        .trim()
            != tree.oid
    {
        return Err("selected worktree identity changed; retained".into());
    }
    let remote = crate::latest_remote_head(progress)?;
    let url = git_text(&["config", "--get", "remote.origin.url"], progress)?;
    let repo = github_repo(url.trim())?;
    let cutoff = SystemTime::now()
        .checked_sub(age)
        .ok_or("invalid waiting period")?;
    let branches = crate::branch_snapshot(None, None, progress)?;
    let reason = inspect_worktree(
        &tree,
        &branches,
        &repo,
        &remote,
        (cutoff, &main, ignored_policy),
        progress,
        &mut decision,
    )?;
    if reason != ReasonCode::InactiveMerged {
        let mut detail = format!(
            "{}; only agent uncertainty can be overridden; retained",
            reason.as_str()
        );
        if let Some(observation) = decision.detail {
            detail.push_str(&format!("; {observation}"));
        }
        return Err(match reason {
            ReasonCode::StateChanged
            | ReasonCode::TargetMissing
            | ReasonCode::PathUnavailable
            | ReasonCode::InspectionFailed
            | ReasonCode::NotInspected => Rejection::Failed(detail),
            _ => Rejection::retained(reason, detail),
        });
    }
    let summary = crate::review::commit_summary(&tree.oid, &remote, progress)?;
    Ok(ReviewSnapshot {
        tree,
        root,
        admin,
        root_identity,
        admin_identity,
        remote: (remote.branch, remote.oid),
        merged_at: decision.evidence.merged_at.ok_or("missing merge proof")?,
        latest_activity: decision
            .evidence
            .latest_activity
            .ok_or("missing activity proof")?,
        agent,
        detail: decision.detail,
        summary,
    })
}

// Resolve existing path components using the filesystem, not lexical ".." folding.
// Only append missing normal components; a dangling symlink or unreadable path
// cannot establish the identity of a stale registration.
fn selection_path(path: &Path) -> Option<PathBuf> {
    match fs::canonicalize(path) {
        Ok(path) => Some(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if !fs::symlink_metadata(path)
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            {
                return None;
            }
            let name = path.file_name()?;
            Some(selection_path(path.parent()?)?.join(name))
        }
        Err(_) => None,
    }
}

pub(crate) fn force(
    requested: Option<&Path>,
    age: Duration,
    include_detached: bool,
    ignored_policy: &IgnoredPolicy,
    mode: (bool, bool),
    out: &mut impl Write,
    report: &mut RunReport,
) -> Result<ExitCode, String> {
    let (combined, dry_run) = mode;
    let progress = Progress::start("Checking force worktree targets...");
    let mut trees = snapshot(include_detached, &progress)?;
    let requested = requested
        .map(|path| {
            if path.is_absolute() {
                Ok(path.to_owned())
            } else {
                std::env::current_dir()
                    .map(|cwd| cwd.join(path))
                    .map_err(|e| e.to_string())
            }
        })
        .transpose()?;
    if let Some(path) = &requested {
        let resolved = selection_path(path);
        trees.retain(|tree| {
            path == &tree.path
                || resolved
                    .as_ref()
                    .is_some_and(|path| selection_path(&tree.path).as_ref() == Some(path))
        });
        match trees.len() {
            0 => return Err("worktree not registered; retained".into()),
            1 => {}
            _ => return Err("ambiguous worktree path; retained".into()),
        }
    }
    let mut selected = Vec::new();
    let mut stale_selected = None;
    for tree in &trees {
        if tree.protections.contains(&ReasonCode::PrunableWorktree) {
            if requested.is_some() {
                stale_selected = Some(tree.path.as_path());
            }
            continue;
        }
        let target = Target::Worktree {
            path: tree.path.clone(),
            branch: tree.branch.clone(),
            oid: tree.oid.clone(),
        };
        if let Some(initial) = select(
            review_snapshot(&tree.path, age, include_detached, ignored_policy, &progress),
            target,
            requested.is_some(),
            out,
            report,
        )? {
            selected.push(initial);
        }
    }
    progress.finish();
    if stale_selected.is_some() && !combined {
        return Err("stale registration excluded by --existing-only".into());
    }
    if combined && (requested.is_none() || stale_selected.is_some()) {
        let _ = crate::worktree_prune::force_registrations(
            age,
            None,
            stale_selected,
            dry_run,
            out,
            report,
        )?;
    }
    for initial in selected {
        let _ = force_one(
            initial,
            age,
            include_detached,
            ignored_policy,
            dry_run,
            out,
            report,
        )?;
    }
    Ok(ExitCode::SUCCESS)
}

fn force_one(
    initial: ReviewSnapshot,
    age: Duration,
    include_detached: bool,
    ignored_policy: &IgnoredPolicy,
    dry_run: bool,
    out: &mut impl Write,
    report: &mut RunReport,
) -> Result<ExitCode, String> {
    let target = Target::Worktree {
        path: initial.tree.path.clone(),
        branch: initial.tree.branch.clone(),
        oid: initial.tree.oid.clone(),
    };
    let reason = if initial.agent.as_deref() == Some("codex: no_reference") {
        ReasonCode::InactiveMerged
    } else {
        ReasonCode::ForceAllowed
    };
    let mut decision = Decision::new(target.clone(), reason);
    decision.detail = initial.detail.clone();
    decision.evidence.merged_at = Some(initial.merged_at);
    decision.evidence.latest_activity = Some(initial.latest_activity);
    report.record(decision);
    writeln!(out, "Worktree {:?}, branch {:?}, HEAD {}\nLatest origin/{}: {}\nVerified merge and age; Git safety checks passed. Agent observation: {}\nDeletion scope: worktree directory and its registration; branch and remote remain.\nWARNING: agent usage may be unknown; confirm no session/process needs this directory. Permitted ignored files are also removed; unreferenced detached commits may become unreachable.", initial.tree.path, initial.tree.branch, initial.tree.oid, initial.remote.0, initial.remote.1, initial.agent.as_deref().unwrap_or("not verified")).map_err(|e| e.to_string())?;
    initial.summary.print(out).map_err(|e| e.to_string())?;
    if initial.detail != initial.agent
        && let Some(detail) = &initial.detail
    {
        writeln!(out, "{detail}").map_err(|e| e.to_string())?;
    }
    if dry_run {
        record_outcome(&mut report.results, &target, Outcome::Candidate);
        writeln!(out, "Would delete worktree.").map_err(|e| e.to_string())?;
        return Ok(ExitCode::SUCCESS);
    }
    let progress = Progress::start("Rechecking selected worktree...");
    let latest = review_snapshot(
        &initial.root,
        age,
        include_detached,
        ignored_policy,
        &progress,
    )?;
    if latest != initial {
        return Err("worktree or verification state changed; nothing deleted".into());
    }
    // Repeat local checks at the deletion boundary, including copies and agents.
    let trees = snapshot(include_detached, &progress)?;
    if !trees.iter().any(|tree| tree == &initial.tree)
        || crate::review::directory_identity(&initial.root)? != initial.root_identity
        || crate::review::directory_identity(&initial.admin)? != initial.admin_identity
    {
        return Err("worktree identity changed; nothing deleted".into());
    }
    let main = &trees.first().ok_or("missing main worktree")?.path;
    let mut check = Decision::new(target.clone(), ReasonCode::NotInspected);
    let mut matches = ignored::Matches::default();
    if worktree_safety(
        &initial.root,
        main,
        ignored_policy,
        &progress,
        &mut check,
        &mut matches,
    )?
    .is_some()
        || activity(&initial.root, &progress)? != initial.latest_activity
    {
        return Err("worktree files or activity changed; nothing deleted".into());
    }
    protect_with_agents(&initial.tree, &mut check);
    if check.reason == ReasonCode::AgentActive
        || check.detail != initial.agent
        || (matches.auto_enabled
            && (recheck_automatic(
                &initial.root,
                main,
                ignored_policy,
                &progress,
                &mut check,
                &mut matches,
            )?
            .is_some()
                || activity(&initial.root, &progress)? != initial.latest_activity))
        || ignored::recheck_copies(&initial.root, main, &matches).is_err()
    {
        return Err("worktree agent usage or ignored files changed; nothing deleted".into());
    }
    let output = git(&["worktree", "remove", "--"])
        .arg(&initial.tree.path)
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| e.to_string())?;
    progress.finish();
    if !output.status.success() {
        record_outcome(
            &mut report.results,
            &target,
            Outcome::Failed("worktree removal failed".into()),
        );
        return Err("worktree removal failed; inspect repository".into());
    }
    record_outcome(&mut report.results, &target, Outcome::Deleted);
    writeln!(out, "Deleted worktree {:?}.", initial.tree.path).map_err(|e| e.to_string())?;
    Ok(ExitCode::SUCCESS)
}
