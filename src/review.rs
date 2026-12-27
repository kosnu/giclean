//! Explicit review of one retained target. Never part of automatic/batch cleanup.
use crate::{Action, Decision, Outcome, OutputFormat, Progress, ReasonCode, RunReport, Target};
use std::ffi::OsString;
use std::io::{self, BufRead, IsTerminal, Write};
use std::process::{ExitCode, Stdio};

pub fn hook(
    args: &[OsString],
    report: &mut RunReport,
    policy: &crate::worktrees::IgnoredPolicy,
) -> Option<ExitCode> {
    if !args.first().is_some_and(|arg| arg == "br" || arg == "wt") {
        return None;
    }
    let mut rest = vec![args[0].clone()];
    let mut name = None;
    let mut iter = args[1..].iter();
    while let Some(arg) = iter.next() {
        if arg == "--review-retained" {
            if name.is_some() {
                return Some(fail("specify --review-retained once"));
            }
            name = match iter.next().filter(|v| !v.is_empty()) {
                Some(v) => Some(v.clone()),
                None => return Some(fail("--review-retained requires a target")),
            };
        } else {
            rest.push(arg.clone());
            if matches!(
                arg.to_str(),
                Some(
                    "--format"
                        | "--allow-ignored"
                        | "--allow-ignored-if-same-as-main"
                        | "--days"
                        | "--hours"
                        | "-d"
                        | "-h"
                )
            ) && let Some(value) = iter.next()
            {
                rest.push(value.clone());
            }
        }
    }
    let name = name?;
    let result = (|| {
        let (action, format) =
            crate::parse_options(rest.into_iter(), policy.clone(), crate::Invocation::Review)?;
        if format != OutputFormat::Text {
            return Err("--review-retained requires text output".into());
        }
        // The individual review command chooses its target explicitly; combined
        // execution is never a valid way to invoke it.
        if matches!(
            &action,
            Action::Worktrees {
                combined: true,
                dry_run: false,
                ..
            } | Action::Worktrees {
                allow_squash: true,
                ..
            }
        ) {
            return Err(
                "--review-retained cannot be combined with --execute; confirmation is individual"
                    .into(),
            );
        }
        let dry_run = match action {
            Action::Branches { dry_run, .. } | Action::Worktrees { dry_run, .. } => dry_run,
            _ => return Err("expected br or wt".into()),
        };
        if !dry_run {
            require_terminal()?;
        }
        require_repository_environment()?;
        let mut out = io::stdout().lock();
        match action {
            Action::Branches { .. } => branch(
                name.to_str().ok_or("invalid branch name")?,
                dry_run,
                &mut out,
                report,
            ),
            Action::Worktrees {
                age,
                include_detached,
                ignored_policy,
                ..
            } => crate::worktrees::review_retained(
                std::path::Path::new(&name),
                age,
                include_detached,
                &ignored_policy,
                dry_run,
                &mut out,
                report,
            ),
            _ => unreachable!(),
        }
    })();
    report.finish(&result);
    Some(result.unwrap_or_else(|error| fail(&error)))
}

fn fail(error: &str) -> ExitCode {
    eprintln!("giclean: {error}");
    ExitCode::FAILURE
}

pub fn require_terminal() -> Result<(), String> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("--review-retained requires terminal stdin and stdout to discard".into());
    }
    Ok(())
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
            return Err(format!("unset {var} before individual review; retained"));
        }
    }
    Ok(())
}

pub fn confirm(out: &mut impl Write) -> Result<bool, String> {
    confirmation(&mut io::stdin().lock(), out).map_err(|e| e.to_string())
}
fn confirmation(input: &mut impl BufRead, out: &mut impl Write) -> io::Result<bool> {
    write!(out, "Discard this target only? Type discard: ")?;
    out.flush()?;
    let mut line = String::new();
    Ok(input.read_line(&mut line)? > 0 && line.ends_with('\n') && line.trim() == "discard")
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

fn branch(
    name: &str,
    dry_run: bool,
    out: &mut impl Write,
    report: &mut RunReport,
) -> Result<ExitCode, String> {
    let progress = Progress::start("Reviewing branch...");
    let initial = branch_review(name, &progress)?;
    let target = initial.target.clone();
    progress.finish();
    let Target::Branch { oid, .. } = &target else {
        unreachable!()
    };
    let mut decision = Decision::new(target.clone(), ReasonCode::NotInspected);
    decision.detail = Some("manual review; automatic inclusion not evaluated".into());
    report.record(decision);
    writeln!(out, "Branch {name:?}, HEAD {oid}\nLatest origin/{}: {}\nDeletion scope: local branch ref and its reflog/config only; worktrees and remote branches remain.\nWARNING: unmerged commits (including branch reflog history) may become unreachable and local branch metadata is not backed up. Stop other Git operations before confirming.", initial.remote.0, initial.remote.1).map_err(|e| e.to_string())?;
    initial.summary.print(out).map_err(|e| e.to_string())?;
    if dry_run || !confirm(out)? {
        writeln!(out, "Nothing deleted.").map_err(|e| e.to_string())?;
        return Ok(ExitCode::SUCCESS);
    }
    let progress = Progress::start("Rechecking selected branch...");
    if branch_review(name, &progress)? != initial {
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
struct BranchReview {
    target: Target,
    remote: (String, String),
    common: std::path::PathBuf,
    common_identity: (u64, u64),
    reflog: String,
    summary: CommitSummary,
}

fn branch_review(name: &str, progress: &Progress) -> Result<BranchReview, String> {
    if crate::git_text(&["rev-parse", "--is-inside-work-tree"], progress)?.trim() != "true" {
        return Err("run inside a Git working tree".into());
    }
    let branches = crate::branch_snapshot(None, Some(name), progress)?;
    let branch = branches.get(name).ok_or("branch not found; retained")?;
    if branch.protection().is_some() {
        return Err("protected or used branch; retained".into());
    }
    let remote = crate::latest_remote_head(progress)?;
    if branch.name == remote.branch {
        return Err("origin default branch; retained".into());
    }
    let common = crate::git_text(
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        progress,
    )?;
    let common = std::fs::canonicalize(common.trim_end_matches('\n'))
        .map_err(|_| "cannot verify repository identity")?;
    if crate::git_text(&["rev-parse", "--is-shallow-repository"], progress)?.trim() != "false"
        || common.join("info/grafts").exists()
    {
        return Err("shallow or grafted history; retained".into());
    }
    let common_identity = directory_identity(&common)?;
    let reference = format!("refs/heads/{name}");
    let reflog = crate::git_text(&["reflog", "show", "--format=%H", &reference], progress)?;
    let ids = reflog.lines().collect::<std::collections::BTreeSet<_>>();
    if !ids.iter().copied().all(crate::valid_oid) {
        return Err("cannot verify branch reflog; retained".into());
    }
    let summary = summarize_commits(
        &branch.oid,
        &ids.into_iter().collect::<Vec<_>>(),
        &remote,
        progress,
    )?;
    Ok(BranchReview {
        target: branch.target(),
        remote: (remote.branch, remote.oid),
        common,
        common_identity,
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_discard_confirms() {
        for (input, expected) in [
            ("", false),
            ("\n", false),
            ("yes\n", false),
            ("discard", false),
            ("discard\n", true),
        ] {
            assert_eq!(
                confirmation(&mut input.as_bytes(), &mut vec![]).unwrap(),
                expected
            );
        }
    }
}
