//! Explicit force cleanup. Never part of automatic/batch cleanup.
use crate::{Action, Decision, Outcome, OutputFormat, Progress, ReasonCode, RunReport, Target};
use std::ffi::OsString;
use std::io::{self, Write};
use std::process::{ExitCode, Stdio};

/// A safety policy can retain a known target without failing the run. An
/// unsuccessful observation is different: it must abort planning, regardless
/// of whether the target was specified individually or selected in bulk.
#[derive(Debug)]
pub(crate) enum Rejection {
    Retained(ReasonCode, String),
    Failed(String),
}
pub(crate) type Inspection<T> = Result<T, Rejection>;

impl Rejection {
    pub(crate) fn retained(reason: ReasonCode, detail: impl Into<String>) -> Self {
        Self::Retained(reason, detail.into())
    }
}
impl From<String> for Rejection {
    fn from(value: String) -> Self {
        Self::Failed(value)
    }
}
impl From<&str> for Rejection {
    fn from(value: &str) -> Self {
        Self::Failed(value.into())
    }
}
impl From<Rejection> for String {
    fn from(value: Rejection) -> Self {
        match value {
            Rejection::Retained(_, detail) | Rejection::Failed(detail) => detail,
        }
    }
}

pub(crate) fn select<T>(
    result: Inspection<T>,
    target: Target,
    individual: bool,
    out: &mut impl Write,
    report: &mut RunReport,
) -> Result<Option<T>, String> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(Rejection::Retained(reason, detail)) => {
            let mut decision = Decision::new(target.clone(), reason);
            decision.detail = Some(detail.clone());
            report.record(decision);
            crate::record_outcome(&mut report.results, &target, Outcome::Skipped);
            if individual {
                return Err(detail);
            }
            writeln!(out, "Retained {target:?}: {detail}").map_err(|e| e.to_string())?;
            Ok(None)
        }
        Err(Rejection::Failed(detail)) => {
            let mut decision = Decision::new(target.clone(), ReasonCode::InspectionFailed);
            decision.detail = Some(detail.clone());
            report.record(decision);
            // No deletion was attempted: report the observation failure separately.
            Err(detail)
        }
    }
}

pub fn hook(
    args: &[OsString],
    report: &mut RunReport,
    policy: &crate::worktrees::IgnoredPolicy,
) -> Option<ExitCode> {
    let command = args.first()?.to_str()?;
    if !matches!(command, "br" | "wt" | "wt-prune") {
        return None;
    }
    let mut rest = vec![args[0].clone()];
    let mut force = false;
    let mut targets = Vec::new();
    let mut iter = args[1..].iter();
    while let Some(arg) = iter.next() {
        if arg == "--force" {
            if force {
                return Some(fail("specify --force once"));
            }
            force = true;
        } else if arg == "--" {
            targets.extend(iter.cloned());
            break;
        } else if arg.to_str().is_some_and(|s| s.starts_with('-')) {
            rest.push(arg.clone());
            if (matches!(
                arg.to_str(),
                Some("--format" | "--allow-ignored" | "--allow-ignored-if-same-as-main")
            ) || (command != "br"
                && matches!(arg.to_str(), Some("-d" | "--days" | "-h" | "--hours"))))
                && let Some(value) = iter.next()
            {
                rest.push(value.clone());
            }
        } else {
            targets.push(arg.clone());
        }
    }
    if !force {
        return None;
    }
    let result = (|| {
        if targets.len() > 1 {
            return Err("--force accepts at most one exact target".into());
        }
        require_repository_environment()?;
        let target = targets.first();
        if command == "wt-prune" {
            return crate::worktree_prune::force(&rest[1..], target, report);
        }
        let (action, format) =
            crate::parse_options(rest.into_iter(), policy.clone(), crate::Invocation::Force)?;
        let dry_run = match &action {
            Action::Branches { dry_run, .. } | Action::Worktrees { dry_run, .. } => *dry_run,
            _ => return Err("expected br or wt cleanup".into()),
        };
        let mut stdout = io::stdout().lock();
        let mut sink = io::sink();
        let mut output: &mut dyn Write = if format == OutputFormat::Json {
            &mut sink
        } else {
            &mut stdout
        };
        let result = match action {
            Action::Branches { .. } => branches(target, dry_run, &mut output, report),
            Action::Worktrees {
                age,
                include_detached,
                ignored_policy,
                combined,
                allow_squash,
                ..
            } => {
                if allow_squash {
                    return Err(
                        "--force and --allow-squash-history-loss are mutually exclusive".into(),
                    );
                }
                crate::worktrees::force(
                    target.map(std::path::Path::new),
                    age,
                    include_detached,
                    &ignored_policy,
                    (combined, dry_run),
                    &mut output,
                    report,
                )
            }
            _ => unreachable!(),
        };
        report.finish(&result);
        if format == OutputFormat::Json {
            crate::json_result(&mut stdout, command, dry_run, report, result)
        } else {
            result
        }
    })();
    report.finish(&result);
    Some(result.unwrap_or_else(|error| fail(&error)))
}
fn fail(error: &str) -> ExitCode {
    eprintln!("giclean: {error}");
    ExitCode::FAILURE
}

pub fn require_repository_environment() -> Result<(), String> {
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
        "GIT_SHALLOW_FILE",
        "GIT_GRAFT_FILE",
        "GIT_CONFIG",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_REPLACE_REF_BASE",
    ] {
        if std::env::var_os(var).is_some() {
            return Err(format!("unset {var} before force cleanup; retained"));
        }
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub struct CommitSummary {
    pub unique: String,
    pub diff: String,
}
impl CommitSummary {
    pub fn print(&self, out: &mut impl Write) -> io::Result<()> {
        writeln!(
            out,
            "Commits outside the latest origin default branch: {}",
            self.unique.lines().count()
        )?;
        for oid in self.unique.lines() {
            writeln!(out, "  {oid}")?;
        }
        writeln!(
            out,
            "Net difference from origin default tip: {}",
            if self.diff.trim().is_empty() {
                "no changed files"
            } else {
                self.diff.trim()
            }
        )
    }
}

pub fn commit_summary(
    oid: &str,
    remote: &crate::RemoteHead,
    progress: &Progress,
) -> Result<CommitSummary, String> {
    summarize_commits(oid, &[], remote, progress)
}

fn summarize_commits(
    oid: &str,
    extra: &[&str],
    remote: &crate::RemoteHead,
    progress: &Progress,
) -> Result<CommitSummary, String> {
    let mut args = vec!["rev-list", oid];
    args.extend(extra);
    args.extend(["--not", &remote.oid, "--"]);
    let unique = crate::git_text(&args, progress)?;
    if !unique.lines().all(crate::valid_oid) {
        return Err("cannot verify commit identities; retained".into());
    }
    let diff = crate::git_text(
        &[
            "diff",
            "--shortstat",
            "--no-ext-diff",
            "--no-textconv",
            &remote.oid,
            oid,
            "--",
        ],
        progress,
    )?;
    Ok(CommitSummary { unique, diff })
}

fn branches(
    requested: Option<&OsString>,
    dry_run: bool,
    out: &mut impl Write,
    report: &mut RunReport,
) -> Result<ExitCode, String> {
    let progress = Progress::start("Checking force branch targets...");
    let branches = crate::branch_snapshot(None, None, &progress)?;
    let targets: Vec<_> = if let Some(name) = requested {
        let name = name.to_str().ok_or("invalid branch name")?;
        vec![branches.get(name).ok_or("branch not found; retained")?]
    } else {
        branches.values().collect()
    };
    let mut selected = Vec::new();
    let mut context = None;
    for target in targets {
        if let Some(initial) = select(
            branch_review(target, &mut context, &progress),
            target.target(),
            requested.is_some(),
            out,
            report,
        )? {
            selected.push((target.name.clone(), initial));
        }
    }
    progress.finish();
    for (name, initial) in selected {
        let _ = branch(
            &name,
            initial,
            context
                .as_ref()
                .ok_or("missing branch inspection context")?,
            dry_run,
            out,
            report,
        )?;
    }
    Ok(ExitCode::SUCCESS)
}

fn branch(
    name: &str,
    initial: BranchReview,
    context: &BranchContext,
    dry_run: bool,
    out: &mut impl Write,
    report: &mut RunReport,
) -> Result<ExitCode, String> {
    let target = initial.target.clone();
    let Target::Branch { oid, .. } = &target else {
        unreachable!()
    };
    let mut decision = Decision::new(target.clone(), ReasonCode::ForceAllowed);
    decision.detail = Some("explicit force; merge inclusion not required".into());
    report.record(decision);
    writeln!(out, "Branch {name:?}, HEAD {oid}\nLatest origin/{}: {}\nDeletion scope: local branch ref and its reflog/config only; worktrees and remote branches remain.\nWARNING: unmerged commits (including branch reflog history) may become unreachable and local branch metadata is not backed up. Stop other Git operations while executing.", context.remote.branch, context.remote.oid).map_err(|e| e.to_string())?;
    initial.summary.print(out).map_err(|e| e.to_string())?;
    if dry_run {
        crate::record_outcome(&mut report.results, &target, Outcome::Candidate);
        writeln!(out, "Would delete branch.").map_err(|e| e.to_string())?;
        return Ok(ExitCode::SUCCESS);
    }
    let progress = Progress::start("Rechecking selected branch...");
    // Re-query origin at the deletion boundary, as before. The summary is
    // a pure function of immutable commit IDs and the captured reflog; there
    // is no need to traverse or diff those same objects again if unchanged.
    if branch_context(&progress)? != *context || branch_reflog(name, &progress)? != initial.reflog {
        return Err("branch, reflog, or origin changed; nothing deleted".into());
    }
    // Recheck exact identity and use Git's branch deletion, which also vetoes checked-out branches.
    let branches = crate::branch_snapshot(None, Some(name), &progress)?;
    if branches
        .get(name)
        .is_none_or(|branch| branch.recheck_protection(oid).is_some())
    {
        return Err("branch changed or protected; nothing deleted".into());
    }
    let output = crate::git(&["branch", "-D", "--quiet", "--", name])
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| e.to_string())?;
    progress.finish();
    if !output.status.success() {
        crate::record_outcome(
            &mut report.results,
            &target,
            Outcome::Failed("branch deletion failed".into()),
        );
        return Err("branch deletion failed; inspect repository".into());
    }
    crate::record_outcome(&mut report.results, &target, Outcome::Deleted);
    writeln!(out, "Deleted branch {name:?}.").map_err(|e| e.to_string())?;
    Ok(ExitCode::SUCCESS)
}

#[derive(PartialEq, Eq)]
struct BranchContext {
    remote: crate::RemoteHead,
    common: std::path::PathBuf,
    common_identity: (u64, u64),
}

struct BranchReview {
    target: Target,
    reflog: String,
    summary: CommitSummary,
}

fn branch_context(progress: &Progress) -> Result<BranchContext, String> {
    let meta = crate::git_text(
        &[
            "rev-parse",
            "--is-inside-work-tree",
            "--path-format=absolute",
            "--git-common-dir",
            "--is-shallow-repository",
        ],
        progress,
    )?;
    let fields: Vec<_> = meta.lines().collect();
    let ["true", common, shallow] = fields.as_slice() else {
        return Err("run inside a Git working tree".into());
    };
    let common = std::fs::canonicalize(common).map_err(|_| "cannot verify repository identity")?;
    if *shallow != "false" || common.join("info/grafts").exists() {
        return Err("shallow or grafted history; retained".into());
    }
    Ok(BranchContext {
        remote: crate::latest_remote_head(progress)?,
        common_identity: directory_identity(&common)?,
        common,
    })
}

fn branch_reflog(name: &str, progress: &Progress) -> Result<String, String> {
    let reference = format!("refs/heads/{name}");
    crate::git_text(&["reflog", "show", "--format=%H", &reference], progress)
}

fn branch_review(
    branch: &crate::Branch,
    context: &mut Option<BranchContext>,
    progress: &Progress,
) -> Inspection<BranchReview> {
    if let Some(reason) = branch.protection() {
        return Err(Rejection::retained(
            reason,
            "protected or used branch; retained",
        ));
    }
    // All selected branches share the initial repository/remote snapshot.
    // No cache survives this invocation; each deletion still rechecks state.
    if context.is_none() {
        *context = Some(branch_context(progress)?);
    }
    let context = context.as_ref().unwrap();
    if branch.name == context.remote.branch {
        return Err(Rejection::retained(
            ReasonCode::DefaultBranch,
            "origin default branch; retained",
        ));
    }
    let reflog = branch_reflog(&branch.name, progress)?;
    let ids = reflog.lines().collect::<std::collections::BTreeSet<_>>();
    if !ids.iter().copied().all(crate::valid_oid) {
        return Err("cannot verify branch reflog; retained".into());
    }
    let summary = summarize_commits(
        &branch.oid,
        &ids.into_iter().collect::<Vec<_>>(),
        &context.remote,
        progress,
    )?;
    Ok(BranchReview {
        target: branch.target(),
        reflog,
        summary,
    })
}

#[cfg(unix)]
pub fn directory_identity(path: &std::path::Path) -> Result<(u64, u64), String> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path).map_err(|_| "cannot verify directory identity")?;
    if !meta.is_dir() {
        return Err("not an ordinary directory; retained".into());
    }
    Ok((meta.dev(), meta.ino()))
}
#[cfg(not(unix))]
pub fn directory_identity(_: &std::path::Path) -> Result<(u64, u64), String> {
    Err("individual directory verification unsupported on this platform".into())
}
