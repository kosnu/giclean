use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

mod ignored;
mod review;
pub(crate) use ignored::Policy as IgnoredPolicy;
pub(crate) use review::force;

use crate::decision::{Decision, Outcome, ReasonCode, RunReport, Target, record_outcome};
use crate::{Action, git, git_command_text, git_text, progress::Progress, valid_oid};

pub const HELP: &str = "giclean wt — Clean worktrees and stale registrations

Usage: giclean wt (-d <days> | -h <hours>) [--dry-run] [--interactive | --force [PATH]] [--existing-only] [--explain] [--include-detached] [--format text|json]
                  [--allow-ignored <path>]... [--allow-ignored-if-same-as-main <path>]... [--no-ignored-policy]

Subcommands:
  prune  Remove stale registrations only, not worktree directories or branches
         See giclean wt prune --help

Options:
  -d, --days <days>    Wait this many days after merge or later activity
  -h, --hours <hours>  Wait this many hours after merge or later activity
  --format text|json  Select output format (default: text)
  --interactive       Select individual candidates in a terminal
  --force [PATH]      Select eligible worktrees and force stale registrations; optional exact path
  --dry-run           Preview existing worktrees and stale registrations
  --existing-only     Restrict preview/execution to existing worktrees
  --allow-squash-history-loss  Explicitly permit verified squash history loss for stale registrations
  --allow-ignored <path>
                      Permit this regenerable ignored path (repeatable)
  --allow-ignored-if-same-as-main <path>
                      Allow a file only when identical to the main worktree
  --no-ignored-policy  Skip the default user ignored policy file
  --explain           Explain decisions, including kept worktrees
  --include-detached  Check detached HEADs using verified PR merge evidence
  --no-include-detached  Override configured detached inclusion
  --help              Show help (-h means hours for wt)

Live cleanup requires a GitHub origin and authenticated GitHub CLI (gh).
Uses PR merge time, verifies inclusion with Git, and keeps branches.
Protects main/current/locked worktrees and worktrees with local files or changes.
Running Codex sessions are not checked. Use git worktree lock <path> to protect worktrees.
Automatic cleanup runs by default; use --dry-run to preview. Both scopes are the default.
Use --existing-only for live worktrees only. Interactive remains existing-only; force optionally selects one path.
Force uses the configured or explicit age, defaulting to no wait.
Reads ignored rules from the standard giclean config.toml if present.
Use --dry-run --explain to preview with reasons.
Does not fetch automatically.
";

pub(crate) fn parse_args(
    args: &[OsString],
    config_policy: IgnoredPolicy,
    invocation: crate::Invocation,
) -> Result<Action, String> {
    if args == ["--help"] {
        return Ok(Action::WorktreesHelp);
    }
    let mut age = None;
    let mut allow_ignored = Vec::new();
    let mut allow_same_as_main = Vec::new();
    let mut ignored_policy = None;
    let mut dry_run = false;
    let mut existing_only = false;
    let mut allow_squash = false;
    let mut explain = false;
    let mut include_detached = None;
    let mut args = args.iter();
    while let Some(option) = args.next() {
        if option == "--dry-run" {
            crate::set_dry_run(&mut dry_run)?;
            continue;
        }
        if option == "--existing-only" && !existing_only {
            existing_only = true;
            continue;
        }
        if option == "--allow-squash-history-loss" && !allow_squash {
            allow_squash = true;
            continue;
        }
        if option == "--explain" && !explain {
            explain = true;
            continue;
        }
        if (option == "--include-detached" || option == "--no-include-detached")
            && include_detached.is_none()
        {
            include_detached = Some(option == "--include-detached");
            continue;
        }
        if option == "--allow-ignored" || option == "--allow-ignored-if-same-as-main" {
            let value = args
                .next()
                .ok_or("--allow-ignored requires a relative path")?;
            let path = ignored::relative_path(value)
                .ok_or("--allow-ignored requires a relative path without . / .. / .git")?;
            if option == "--allow-ignored" {
                allow_ignored.push(path);
            } else {
                allow_same_as_main.push(path);
            }
            continue;
        }
        if option == "--no-ignored-policy" {
            if ignored_policy.is_some() {
                return Err("specify --no-ignored-policy only once".into());
            }
            ignored_policy = Some(ignored::Policy::default());
            continue;
        }
        let unit =
            match option.to_str() {
                Some("-d" | "--days") => 86400,
                Some("-h" | "--hours") => 3600,
                _ => return Err(
                    "use wt (-d <days> | -h <hours>) [--dry-run] [--explain] [--include-detached]"
                        .into(),
                ),
            };
        if age.is_some() {
            return Err("specify exactly one of --days or --hours".into());
        }
        age = Some(parse_age(args.next().map(OsString::as_os_str), unit)?);
    }
    let age = age
        .or((invocation == crate::Invocation::Force).then_some(Duration::ZERO))
        .ok_or("specify --days or --hours")?;
    let mut ignored_policy = ignored_policy.unwrap_or(config_policy);
    ignored_policy.add_regenerable(allow_ignored);
    ignored_policy.add_same_as_main(allow_same_as_main);
    let dry_run = crate::resolve_cleanup_mode(dry_run, invocation)?;
    let combined = invocation != crate::Invocation::Interactive && !existing_only;
    if allow_squash && !combined {
        return Err("--allow-squash-history-loss requires combined wt cleanup".into());
    }
    Ok(Action::Worktrees {
        age,
        combined,
        allow_squash,
        ignored_policy,
        dry_run,
        explain,
        include_detached: include_detached.unwrap_or(false),
    })
}

pub(crate) fn parse_age(value: Option<&std::ffi::OsStr>, unit: u64) -> Result<Duration, String> {
    let seconds = value
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .and_then(|value| value.checked_mul(unit))
        .ok_or("days/hours must be a positive integer within range")?;
    Ok(Duration::from_secs(seconds))
}

#[derive(Debug, PartialEq, Eq)]
struct Worktree {
    path: PathBuf,
    oid: String,
    branch: Option<String>,
    detached: bool,
    protection: Option<ReasonCode>,
    protections: Vec<ReasonCode>,
}

fn snapshot(include_detached: bool, progress: &Progress) -> Result<Vec<Worktree>, String> {
    let output = git_text(&["worktree", "list", "--porcelain", "-z"], progress)?;
    let mut worktrees = Vec::new();
    let mut fields = output.split('\0');
    while let Some(field) = fields.next() {
        if field.is_empty() && fields.clone().next().is_none() {
            break;
        }
        let path = field
            .strip_prefix("worktree ")
            .filter(|path| Path::new(path).is_absolute())
            .ok_or("cannot parse worktree path")?;
        let mut worktree = Worktree {
            path: PathBuf::from(path),
            oid: String::new(),
            branch: None,
            detached: false,
            protection: worktrees.is_empty().then_some(ReasonCode::MainWorktree),
            protections: if worktrees.is_empty() {
                vec![ReasonCode::MainWorktree]
            } else {
                vec![]
            },
        };
        let mut ended = false;
        for field in fields.by_ref() {
            if field.is_empty() {
                ended = true;
                break;
            }
            if let Some(oid) = field.strip_prefix("HEAD ") {
                let unborn = matches!(oid.len(), 40 | 64) && oid.bytes().all(|b| b == b'0');
                if !worktree.oid.is_empty() || (!valid_oid(oid) && !unborn) {
                    return Err("cannot parse worktree HEAD".into());
                }
                if unborn {
                    worktree.protection.get_or_insert(ReasonCode::UnbornHead);
                    worktree.protections.push(ReasonCode::UnbornHead);
                }
                worktree.oid = oid.into();
            } else if let Some(branch) = field.strip_prefix("branch refs/heads/") {
                if branch.is_empty() || worktree.branch.replace(branch.into()).is_some() {
                    return Err("cannot parse worktree branch".into());
                }
            } else if matches!(field, "detached" | "bare" | "locked" | "prunable")
                || field.starts_with("locked ")
                || field.starts_with("prunable ")
            {
                let reason = if field == "detached" {
                    worktree.detached = true;
                    ReasonCode::DetachedHead
                } else if field == "bare" {
                    ReasonCode::BareWorktree
                } else if field.starts_with("locked") {
                    ReasonCode::LockedWorktree
                } else {
                    ReasonCode::PrunableWorktree
                };
                if field != "detached" || !include_detached {
                    worktree.protection.get_or_insert(reason);
                    worktree.protections.push(reason);
                }
            } else {
                return Err("cannot parse worktree state".into());
            }
        }
        if worktree.detached && worktree.branch.is_some() {
            return Err("inconsistent detached worktree state".into());
        }
        if !ended || (worktree.oid.is_empty() && worktree.protection.is_none()) {
            return Err("incomplete worktree state".into());
        }
        worktrees.push(worktree);
    }
    if worktrees.is_empty() {
        return Err("cannot find any worktrees".into());
    }
    Ok(worktrees)
}

// Only a literal GitHub origin is accepted; GH_REPO/default gh repository settings
// must never redirect merge-time lookups to another repository.
fn github_repo(url: &str) -> Result<String, String> {
    let path = [
        "git@github.com:",
        "https://github.com/",
        "ssh://git@github.com/",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))
    .ok_or("wt requires origin to use a github.com SSH or HTTPS URL")?;
    let path = path.strip_suffix(".git").unwrap_or(path);
    let parts: Vec<_> = path.split('/').collect();
    if parts.len() != 2
        || parts.iter().any(|part| {
            part.is_empty()
                || matches!(*part, "." | "..")
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
    {
        return Err("cannot determine GitHub repository from origin".into());
    }
    Ok(path.to_owned())
}

fn ancestor(oid: &str, target: &str, progress: &Progress) -> Result<bool, String> {
    let output = progress
        .output(&mut git(&["merge-base", "--is-ancestor", oid, target]))
        .map_err(|e| format!("could not check commit ancestry: {e}"))?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err("cannot check commit ancestry; run git fetch origin and retry".into()),
    }
}

fn merge_time(
    worktree: &Worktree,
    repo: &str,
    remote: &crate::RemoteHead,
    progress: &Progress,
) -> Result<Option<SystemTime>, String> {
    let mut command = Command::new("gh");
    command
        .args([
            "api",
            "--hostname",
            "github.com",
            "--method",
            "GET",
            "--paginate",
            &format!("repos/{repo}/commits/{}/pulls?per_page=100", worktree.oid),
            "--jq",
            ".[] | select(.merged_at != null) | [(.merged_at | fromdateiso8601), .head.sha, .head.ref, .base.ref, .base.repo.full_name, .merge_commit_sha] | @tsv",
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .stderr(Stdio::inherit());
    let output = progress
        .output(&mut command)
        .map_err(|e| format!("could not run gh; install and authenticate GitHub CLI: {e}"))?;
    if !output.status.success() {
        return Err(
            "could not read PR merge times using gh; check authentication and repository access"
                .into(),
        );
    }
    let output = String::from_utf8(output.stdout).map_err(|_| "cannot parse PR merge times")?;
    let mut latest = None;
    for line in output.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() != 6 || !valid_oid(fields[1]) || !valid_oid(fields[5]) {
            return Err("cannot parse PR merge information".into());
        }
        let timestamp = fields[0]
            .parse::<u64>()
            .ok()
            .filter(|seconds| *seconds > 0)
            .and_then(|seconds| UNIX_EPOCH.checked_add(Duration::from_secs(seconds)))
            .ok_or("cannot parse PR merge timestamp")?;
        if (fields[1] != worktree.oid && !(worktree.branch.is_none() && fields[5] == worktree.oid))
            || worktree
                .branch
                .as_deref()
                .is_some_and(|branch| fields[2] != branch)
            || fields[3] != remote.branch
            || !fields[4].eq_ignore_ascii_case(repo)
            || !ancestor(fields[5], &remote.oid, progress)?
        {
            continue;
        }
        // PR data supplies a timestamp, not proof of inclusion. Independently
        // verify ancestry or exact changes against this immutable merge commit.
        if ancestor(&worktree.oid, fields[5], progress)?
            || crate::squash_included(&[&worktree.oid], fields[5], progress)?
                .contains(&worktree.oid)
        {
            latest = Some(latest.map_or(timestamp, |old: SystemTime| old.max(timestamp)));
        }
    }
    Ok(latest)
}

fn at(path: &Path, args: &[&str]) -> Command {
    let mut command = git(args);
    command.current_dir(path).env("GIT_OPTIONAL_LOCKS", "0");
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
    ] {
        command.env_remove(key);
    }
    command
}

fn worktree_safety(
    path: &Path,
    main: &Path,
    ignored_policy: &IgnoredPolicy,
    progress: &Progress,
    decision: &mut Decision,
    matches: &mut ignored::Matches,
) -> Result<Option<ReasonCode>, String> {
    let ignored_policy = ignored_policy.resolve(main)?;
    matches.auto_enabled = ignored_policy.use_gitignore;
    let git_dir = private_git_dir(path, progress)?;
    for marker in [
        "MERGE_HEAD",
        "REBASE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "BISECT_LOG",
        "rebase-merge",
        "rebase-apply",
        "sequencer",
        "index.lock",
        "HEAD.lock",
    ] {
        match fs::symlink_metadata(git_dir.join(marker)) {
            Ok(_) => return Ok(Some(ReasonCode::GitOperation)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot inspect Git operation state: {e}")),
        }
    }
    // An empty status is not proof of a clean worktree when index flags suppress
    // change detection. Preserve those worktrees without modifying their index.
    let indexed = progress
        .output(&mut at(path, &["ls-files", "--cached", "-v", "-z"]))
        .map_err(|e| format!("could not inspect worktree index flags: {e}"))?;
    if !indexed.status.success() {
        return Err("could not inspect worktree index flags".into());
    }
    let mut inspectable = true;
    let mut tracked_ignores = std::collections::BTreeSet::new();
    for entry in indexed.stdout.split_inclusive(|byte| *byte == 0) {
        if entry.len() < 4 || entry[1] != b' ' || entry.last() != Some(&0) {
            return Err("cannot parse worktree index flags".into());
        }
        // --cached -v reports H for ordinary entries, S for skip-worktree,
        // and M for unmerged entries; lowercase means assume-unchanged.
        match entry[0] {
            b'H' => {}
            b'h' | b'S' | b's' | b'M' | b'm' => inspectable = false,
            _ => return Err("cannot parse worktree index flags".into()),
        }
        if ignored_policy.use_gitignore {
            let name = &entry[2..entry.len() - 1];
            if name == b".gitignore" || name.ends_with(b"/.gitignore") {
                tracked_ignores.insert(name.to_vec());
            }
        }
    }
    if !inspectable {
        return Ok(Some(ReasonCode::IndexFlags));
    }
    // Git normally permits deleting ignored files. Include them here so no
    // local-only files are discarded, even when their timestamps are old.
    let status = git_command_text(
        at(
            path,
            &[
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--ignored=matching",
                "--ignore-submodules=none",
            ],
        ),
        "status",
        progress,
    )?;
    let Some(paths) = status
        .split_terminator('\0')
        .map(|entry| entry.strip_prefix("!! "))
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(Some(ReasonCode::LocalChanges));
    };
    let automatic = if ignored_policy.use_gitignore {
        let query: Vec<_> = paths
            .iter()
            .copied()
            .filter(|relative| ignored_policy.needs_gitignore(Path::new(relative)))
            .collect();
        ignored::gitignore_matches(path, &query, &tracked_ignores, progress)?
    } else {
        Default::default()
    };
    for relative in paths {
        if let Err(denial) = ignored::inspect(
            path,
            main,
            Path::new(relative),
            &ignored_policy,
            automatic.contains(Path::new(relative)),
            matches,
        ) {
            if ignored_policy.reports_details() {
                append_detail(
                    decision,
                    format!("ignored policy: {} ({:?})", denial.code(), relative),
                );
            }
            return Ok(Some(ReasonCode::LocalChanges));
        }
    }
    if ignored_policy.reports_details() {
        let mut detail = format!(
            "ignored policy: regenerable={}, same_as_main={}",
            matches.regenerable,
            matches.same_as_main.len()
        );
        if ignored_policy.use_gitignore {
            detail.push_str(&format!(", gitignore={}", matches.gitignore));
        }
        append_detail(decision, detail);
    }
    Ok(None)
}

// Automatic authorization can change when matching rules or directory
// contents change. Re-run local safety at the final removal boundary.
fn recheck_automatic(
    path: &Path,
    main: &Path,
    policy: &IgnoredPolicy,
    progress: &Progress,
    decision: &mut Decision,
    matches: &mut ignored::Matches,
) -> Result<Option<ReasonCode>, String> {
    if !matches.auto_enabled {
        return Ok(None);
    }
    let mut local = Decision::new(decision.target.clone(), ReasonCode::NotInspected);
    let mut latest = ignored::Matches::default();
    let result = worktree_safety(path, main, policy, progress, &mut local, &mut latest)?;
    if let Some(detail) = local.detail {
        append_detail(decision, detail);
    }
    if let Some(reason) = result {
        return Ok(Some(reason));
    }
    *matches = latest;
    Ok(None)
}

fn modified(path: &Path) -> Result<SystemTime, String> {
    fs::symlink_metadata(path)
        .and_then(|metadata| metadata.modified())
        .map_err(|e| format!("cannot read activity time for {}: {e}", path.display()))
}

fn private_git_dir(path: &Path, progress: &Progress) -> Result<PathBuf, String> {
    let git_dir = git_command_text(
        at(path, &["rev-parse", "--absolute-git-dir"]),
        "rev-parse",
        progress,
    )?;
    let path = PathBuf::from(
        git_dir
            .strip_suffix('\n')
            .ok_or("cannot parse Git directory")?,
    );
    if !path.is_absolute() {
        return Err("Git directory is not absolute".into());
    }
    Ok(path)
}

fn latest_modified(path: &Path, skip_git: bool) -> Result<SystemTime, String> {
    if !fs::symlink_metadata(path)
        .map_err(|e| format!("cannot inspect {}: {e}", path.display()))?
        .is_dir()
    {
        return Err(format!("expected a directory at {}", path.display()));
    }
    let mut latest = UNIX_EPOCH;
    let mut pending = vec![path.to_path_buf()];
    while let Some(entry) = pending.pop() {
        let metadata = fs::symlink_metadata(&entry)
            .map_err(|e| format!("cannot inspect {}: {e}", entry.display()))?;
        latest = latest.max(
            metadata
                .modified()
                .map_err(|e| format!("cannot read activity time for {}: {e}", entry.display()))?,
        );
        if metadata.is_dir() {
            for child in fs::read_dir(&entry)
                .map_err(|e| format!("cannot inspect {}: {e}", entry.display()))?
            {
                let child = child.map_err(|e| e.to_string())?.path();
                if !skip_git
                    || entry != path
                    || child
                        .file_name()
                        .is_none_or(|name| !name.to_string_lossy().eq_ignore_ascii_case(".git"))
                {
                    pending.push(child);
                }
            }
        }
    }
    Ok(latest)
}

fn activity(path: &Path, progress: &Progress) -> Result<SystemTime, String> {
    let git_dir = private_git_dir(path, progress)?;
    Ok(latest_modified(path, true)?
        .max(latest_modified(&git_dir, false)?)
        .max(modified(&path.join(".git"))?))
}

struct WorktreeInspection {
    entries: Vec<(Worktree, Decision)>,
    cutoff: Option<SystemTime>,
}

fn append_detail(decision: &mut Decision, detail: String) {
    if let Some(previous) = &mut decision.detail {
        previous.push_str("; ");
        previous.push_str(&detail);
    } else {
        decision.detail = Some(detail);
    }
}

fn inspect_worktrees(
    age: Duration,
    include_detached: bool,
    ignored_policy: &IgnoredPolicy,
    current: &Path,
    progress: &Progress,
    report: &mut RunReport,
) -> Result<WorktreeInspection, String> {
    let mut entries: Vec<_> = snapshot(include_detached, progress)?
        .into_iter()
        .map(|tree| {
            let reason = if let Some(reason) = tree.protection {
                reason
            } else if (tree.branch.is_none() && !tree.detached)
                || tree
                    .branch
                    .as_deref()
                    .is_some_and(|branch| matches!(branch, "main" | "master" | "production"))
            {
                ReasonCode::ProtectedBranch
            } else {
                match fs::canonicalize(&tree.path) {
                    Ok(path) if path == current => ReasonCode::CurrentWorktree,
                    Ok(_) => ReasonCode::NotInspected,
                    Err(_) => ReasonCode::PathUnavailable,
                }
            };
            let decision = Decision::new(
                Target::Worktree {
                    path: tree.path.clone(),
                    branch: tree.branch.clone(),
                    oid: tree.oid.clone(),
                },
                reason,
            );
            (tree, decision)
        })
        .collect();
    let main = entries[0].0.path.clone();
    for (_, decision) in &entries {
        report.record(decision.clone());
    }
    if !entries
        .iter()
        .any(|(_, d)| d.reason == ReasonCode::NotInspected)
    {
        return Ok(WorktreeInspection {
            entries,
            cutoff: None,
        });
    }
    let url = git_text(&["config", "--get", "remote.origin.url"], progress)?;
    let repo = github_repo(url.trim())?;
    let remote = crate::latest_remote_head(progress)?;
    let cutoff = SystemTime::now()
        .checked_sub(age)
        .ok_or("requested waiting period exceeds the system clock range")?;
    progress.update("Checking PR merge times and worktree activity...");
    let branches = crate::branch_snapshot(None, None, progress)?;
    // Finish all initial eligibility checks before deleting anything.
    for (tree, decision) in &mut entries {
        if decision.reason != ReasonCode::NotInspected {
            continue;
        }
        decision.evidence.cutoff = Some(cutoff);
        let result = inspect_worktree(
            tree,
            &branches,
            &repo,
            &remote,
            (cutoff, &main, ignored_policy),
            progress,
            decision,
        );
        match result {
            Ok(reason) => {
                let detail = decision.detail.take();
                decision.revise(reason);
                decision.detail = detail;
            }
            Err(error) => {
                decision.inspection_failed(error.clone());
                report.record(decision.clone());
                return Err(error);
            }
        }
        report.record(decision.clone());
    }
    Ok(WorktreeInspection {
        entries,
        cutoff: Some(cutoff),
    })
}

fn inspect_worktree(
    tree: &Worktree,
    branches: &std::collections::BTreeMap<String, crate::Branch>,
    repo: &str,
    remote: &crate::RemoteHead,
    checks: (SystemTime, &Path, &IgnoredPolicy),
    progress: &Progress,
    decision: &mut Decision,
) -> Result<ReasonCode, String> {
    let (cutoff, main, ignored_policy) = checks;
    if let Some(name) = tree.branch.as_deref() {
        if name == remote.branch {
            return Ok(ReasonCode::DefaultBranch);
        }
        let Some(branch) = branches.get(name) else {
            return Ok(ReasonCode::TargetMissing);
        };
        if branch.symbolic {
            return Ok(ReasonCode::SymbolicBranch);
        }
        if branch.oid != tree.oid {
            return Ok(ReasonCode::StateChanged);
        }
    }
    if let Some(reason) = worktree_safety(
        &tree.path,
        main,
        ignored_policy,
        progress,
        decision,
        &mut ignored::Matches::default(),
    )? {
        return Ok(reason);
    }
    let merged_at = merge_time(tree, repo, remote, progress)?;
    decision.evidence.merged_at = merged_at;
    let Some(merged_at) = merged_at else {
        return Ok(ReasonCode::NoVerifiedMerge);
    };
    if merged_at > cutoff {
        return Ok(ReasonCode::WaitingPeriod);
    }
    let latest_activity = activity(&tree.path, progress)?;
    decision.evidence.latest_activity = Some(latest_activity);
    if latest_activity > cutoff {
        return Ok(ReasonCode::RecentActivity);
    }
    Ok(ReasonCode::InactiveMerged)
}

pub fn clean(
    age: Duration,
    dry_run: bool,
    include_detached: bool,
    ignored_policy: &IgnoredPolicy,
    out: &mut impl Write,
    report: &mut RunReport,
) -> Result<ExitCode, String> {
    let result = execute(
        age,
        dry_run,
        include_detached,
        ignored_policy,
        None,
        out,
        report,
    );
    report.finish(&result);
    result
}

/// Explicit combined cleanup. The two existing safety engines retain their
/// distinct age clocks and deletion boundaries. Verify both scopes before
/// mutating either, isolate the stale registrations first, and then recheck
/// only the live worktrees selected during the initial inspection.
pub fn clean_all(
    age: Duration,
    dry_run: bool,
    include_detached: bool,
    ignored_policy: &IgnoredPolicy,
    allow_squash: bool,
    out: &mut impl Write,
    report: &mut RunReport,
) -> Result<ExitCode, String> {
    let result = (|| {
        // Combined execution is a new opt-in; do not let ambient Git variables
        // point the two safety engines at different repositories or indexes.
        if !dry_run || allow_squash {
            crate::review::require_repository_environment()?;
        }
        let status = if dry_run {
            execute(
                age,
                true,
                include_detached,
                ignored_policy,
                None,
                out,
                report,
            )?
        } else {
            let (progress, inspection) =
                prepare_worktrees(age, include_detached, ignored_policy, report)?;
            // If there are no stale registrations, no mutation needs to occur
            // between planning and live cleanup. Reuse the same initial
            // inspection and the usual final per-worktree safety checks.
            if !crate::worktree_prune::has_prunable()? {
                return execute_inspection(
                    inspection,
                    progress,
                    false,
                    include_detached,
                    ignored_policy,
                    None,
                    out,
                    report,
                );
            }
            execute_inspection(
                inspection,
                progress,
                true,
                include_detached,
                ignored_policy,
                None,
                &mut std::io::sink(),
                report,
            )?
        };
        if status != ExitCode::SUCCESS {
            return Ok(status);
        }
        let selected: Vec<_> = report
            .results
            .iter()
            .filter(|r| r.outcome == Outcome::Candidate)
            .map(|r| r.target.clone())
            .collect();
        // Only a preview reports a candidate outcome. On execution, none of
        // the initial directory candidates has been removed yet.
        if !dry_run {
            for result in &mut report.results {
                if result.outcome == Outcome::Candidate {
                    result.outcome = Outcome::NotAttempted;
                }
            }
        }
        let plan = if crate::worktree_prune::has_prunable()? {
            Some(crate::worktree_prune::Plan::prepare(
                age,
                !dry_run,
                allow_squash,
                true,
            )?)
        } else {
            None
        };
        if let Some(plan) = &plan {
            plan.record(report, dry_run);
            plan.write(out, !dry_run, report.explain_details, false)?;
            if dry_run {
                writeln!(
                    out,
                    "Remove --dry-run to apply the selected cleanup scopes."
                )
                .map_err(|e| e.to_string())?;
            }
            if !dry_run {
                let mut confirmed = std::collections::BTreeSet::new();
                let result = plan.execute(out, &mut confirmed, false);
                plan.record_execution(&confirmed, &result, report);
                result?;
            }
        }
        if dry_run || selected.is_empty() {
            return Ok(ExitCode::SUCCESS);
        }
        // The candidate scan is intentionally repeated. A newly eligible
        // worktree, or a target whose identity changed, is NOT authorized by
        // the initial plan even though the user requested combined cleanup.
        let result = execute(
            age,
            false,
            include_detached,
            ignored_policy,
            Some(&selected),
            out,
            report,
        );
        if let Some(plan) = &plan {
            plan.remove_stale_worktree_rows(report);
        }
        result
    })();
    report.finish(&result);
    result
}

#[allow(clippy::too_many_arguments)]
pub(super) fn execute(
    age: Duration,
    dry_run: bool,
    include_detached: bool,
    ignored_policy: &IgnoredPolicy,
    selected: Option<&[crate::Target]>,
    out: &mut impl Write,
    report: &mut RunReport,
) -> Result<ExitCode, String> {
    let (progress, inspection) = prepare_worktrees(age, include_detached, ignored_policy, report)?;
    execute_inspection(
        inspection,
        progress,
        dry_run,
        include_detached,
        ignored_policy,
        selected,
        out,
        report,
    )
}

fn prepare_worktrees(
    age: Duration,
    include_detached: bool,
    ignored_policy: &IgnoredPolicy,
    report: &mut RunReport,
) -> Result<(Progress, WorktreeInspection), String> {
    let progress = Progress::start("Checking worktrees...");
    if git_text(&["rev-parse", "--is-inside-work-tree"], &progress)?.trim() != "true" {
        return Err("run this command inside a Git working tree".into());
    }
    let current = git_text(&["rev-parse", "--show-toplevel"], &progress)?;
    let current = fs::canonicalize(
        current
            .strip_suffix('\n')
            .ok_or("cannot find current worktree")?,
    )
    .map_err(|e| e.to_string())?;
    let inspection = inspect_worktrees(
        age,
        include_detached,
        ignored_policy,
        &current,
        &progress,
        report,
    )?;
    if report.explain_details {
        explain_retained(
            &inspection,
            &current,
            age,
            ignored_policy,
            &progress,
            report,
        );
    }
    Ok((progress, inspection))
}

#[allow(clippy::too_many_arguments)]
fn execute_inspection(
    inspection: WorktreeInspection,
    progress: Progress,
    dry_run: bool,
    include_detached: bool,
    ignored_policy: &IgnoredPolicy,
    selected: Option<&[crate::Target]>,
    out: &mut impl Write,
    report: &mut RunReport,
) -> Result<ExitCode, String> {
    let cutoff = inspection.cutoff;
    if cutoff.is_none() {
        progress.finish();
        return Ok(ExitCode::SUCCESS);
    }
    progress.update(if dry_run {
        "Checking deletion candidates..."
    } else {
        "Deleting worktrees..."
    });
    let mut failed = false;
    for (tree, initial_decision) in &inspection.entries {
        let decision = report
            .decisions
            .iter_mut()
            .find(|d| d.target == initial_decision.target)
            .expect("inspected worktree has a decision");
        if !decision.is_deletable()
            || selected.is_some_and(|targets| !targets.contains(&decision.target))
        {
            continue;
        }
        let main = &inspection.entries[0].0.path;
        let mut matches = ignored::Matches::default();
        decision.detail = None;
        let recheck: Result<Option<ReasonCode>, String> = (|| {
            let latest = snapshot(include_detached, &progress)?;
            if latest.first().is_none_or(|primary| &primary.path != main)
                || !latest.iter().any(|current| current == tree)
            {
                return Ok(Some(ReasonCode::StateChanged));
            }
            if let Some(reason) = worktree_safety(
                &tree.path,
                main,
                ignored_policy,
                &progress,
                decision,
                &mut matches,
            )? {
                return Ok(Some(reason));
            }
            let latest_activity = activity(&tree.path, &progress)?;
            decision.evidence.latest_activity = Some(latest_activity);
            Ok((Some(latest_activity) > cutoff).then_some(ReasonCode::RecentActivity))
        })();
        match recheck {
            Ok(Some(reason)) => {
                let detail = decision.detail.take();
                decision.revise(reason);
                decision.detail = detail;
                record_outcome(&mut report.results, &decision.target, Outcome::Skipped);
                continue;
            }
            Ok(None) => {
                let detail = decision.detail.take();
                decision.revise(decision.reason);
                decision.detail = detail;
            }
            Err(error) => {
                decision.inspection_failed(error.clone());
                return Err(error);
            }
        }
        if matches.auto_enabled {
            decision.detail = None;
            let local = recheck_automatic(
                &tree.path,
                main,
                ignored_policy,
                &progress,
                decision,
                &mut matches,
            );
            let reason = match local {
                Ok(Some(reason)) => Some(reason),
                Ok(None) => match activity(&tree.path, &progress) {
                    Ok(latest) => {
                        decision.evidence.latest_activity = Some(latest);
                        (Some(latest) > cutoff).then_some(ReasonCode::RecentActivity)
                    }
                    Err(error) => {
                        decision.inspection_failed(error.clone());
                        return Err(error);
                    }
                },
                Err(error) => {
                    decision.inspection_failed(error.clone());
                    return Err(error);
                }
            };
            if let Some(reason) = reason {
                let detail = decision.detail.take();
                decision.revise(reason);
                decision.detail = detail;
                record_outcome(&mut report.results, &decision.target, Outcome::Skipped);
                continue;
            }
        }
        if let Err((path, denial)) = ignored::recheck_copies(&tree.path, main, &matches) {
            decision.revise(ReasonCode::LocalChanges);
            append_detail(
                decision,
                format!("ignored policy: {} ({:?})", denial.code(), path),
            );
            record_outcome(&mut report.results, &decision.target, Outcome::Skipped);
            continue;
        }
        progress.suspend();
        if dry_run {
            record_outcome(&mut report.results, &decision.target, Outcome::Candidate);
            writeln!(out, "{}", crate::render::candidate(tree.path.display()))
                .map_err(|e| e.to_string())?;
            continue;
        }
        let output = git(&["worktree", "remove", "--"])
            .arg(&tree.path)
            .stderr(Stdio::piped())
            .output();
        match output {
            Ok(output) if output.status.success() => {
                record_outcome(&mut report.results, &decision.target, Outcome::Deleted);
                writeln!(out, "{}", crate::render::deleted(tree.path.display()))
                    .map_err(|e| e.to_string())?;
            }
            result => {
                failed = true;
                let reason = match result {
                    Ok(output) => format!(
                        "{} ({})",
                        String::from_utf8_lossy(&output.stderr).trim(),
                        output.status
                    ),
                    Err(error) => format!("could not run git: {error}"),
                };
                record_outcome(
                    &mut report.results,
                    &decision.target,
                    Outcome::Failed(reason.clone()),
                );
                writeln!(
                    out,
                    "{}",
                    crate::render::failed(tree.path.display(), reason)
                )
                .map_err(|e| e.to_string())?;
            }
        }
    }
    progress.finish();
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// Independent observations for retained worktrees. These do not modify the
/// eligibility decision or make skipped checks appear successful.
fn explain_retained(
    inspection: &WorktreeInspection,
    current: &Path,
    age: Duration,
    policy: &IgnoredPolicy,
    progress: &Progress,
    report: &mut RunReport,
) {
    let main = &inspection.entries[0].0.path;
    let cutoff = SystemTime::now().checked_sub(age);
    for (tree, initial) in &inspection.entries {
        if initial.is_deletable() {
            continue;
        }
        let Some(decision) = report
            .decisions
            .iter_mut()
            .find(|d| d.target == initial.target)
        else {
            continue;
        };
        for reason in &tree.protections {
            if *reason != decision.reason {
                append_detail(decision, format!("also: {}", reason.as_str()));
            }
        }
        if tree
            .branch
            .as_deref()
            .is_some_and(|name| matches!(name, "main" | "master" | "production"))
            && decision.reason != ReasonCode::ProtectedBranch
        {
            append_detail(decision, "also: protected_branch".into());
        }
        let root = fs::canonicalize(&tree.path);
        if root.as_ref().is_ok_and(|root| root == current)
            && decision.reason != ReasonCode::CurrentWorktree
        {
            append_detail(decision, "also: current_worktree".into());
        }
        if root.is_ok()
            && !tree.protections.iter().any(|r| {
                matches!(
                    r,
                    ReasonCode::MainWorktree
                        | ReasonCode::BareWorktree
                        | ReasonCode::PrunableWorktree
                        | ReasonCode::UnbornHead
                )
            })
            && root.as_ref().is_ok_and(|r| r != current)
        {
            let mut local = Decision::new(decision.target.clone(), ReasonCode::NotInspected);
            match worktree_safety(
                &tree.path,
                main,
                policy,
                progress,
                &mut local,
                &mut ignored::Matches::default(),
            ) {
                Ok(Some(reason)) if reason != decision.reason => {
                    append_detail(decision, format!("also: {}", reason.as_str()))
                }
                Ok(None) => append_detail(decision, "local safety: passed".into()),
                Err(_) => append_detail(decision, "local safety: not verified".into()),
                _ => {}
            }
            match activity(&tree.path, progress) {
                Ok(latest) => {
                    decision.evidence.latest_activity = Some(latest);
                    if cutoff.is_some_and(|at| latest > at)
                        && decision.reason != ReasonCode::RecentActivity
                    {
                        append_detail(decision, "also: recent_activity".into());
                    }
                }
                Err(_) => append_detail(decision, "activity: not verified".into()),
            }
        } else {
            append_detail(
                decision,
                "additional local safety/activity: not inspected".into(),
            );
        }
        if decision.evidence.merged_at.is_none() && decision.reason != ReasonCode::NoVerifiedMerge {
            append_detail(
                decision,
                "PR merge time: not inspected or not verified".into(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_urls_are_literal_repository_names() {
        for url in [
            "git@github.com:owner/repo.git",
            "https://github.com/owner/repo",
            "ssh://git@github.com/owner/repo.git",
        ] {
            assert_eq!(github_repo(url).unwrap(), "owner/repo");
        }
        for url in [
            "/tmp/repo",
            "https://elsewhere/owner/repo",
            "https://github.com/owner/repo/more",
            "https://github.com/../repo",
            "https://github.com/owner/repo?x=y",
        ] {
            assert!(github_repo(url).is_err(), "{url}");
        }
    }
}
