use super::*;
use crate::ReasonCode;
use crate::review::{Inspection, Rejection, select};
use std::io::Write;

// Force inspection is separate from normal verification: known merge state
// and staged index may be discarded only through an explicit force invocation.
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
) -> Inspection<(Target, RegistrationReview)> {
    if !snapshot.candidates.contains(name) && !snapshot.retained.contains_key(name) {
        return Err(Rejection::retained(
            ReasonCode::RegistrationRetained,
            "registration is not prunable; retained",
        ));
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
        return Err(Rejection::retained(
            ReasonCode::WaitingPeriod,
            "registration younger than selected age; retained",
        ));
    }
    verify_metadata(&path, true)?;
    verify_common(&path, &snapshot.common)?;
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
    match fs::symlink_metadata(path.join("index")) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => {
            return Err(Rejection::retained(
                ReasonCode::RegistrationRetained,
                "invalid registration index; retained",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(Rejection::retained(
                ReasonCode::RegistrationRetained,
                "missing registration index; retained",
            ));
        }
        Err(error) => return Err(error.to_string().into()),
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
        return Err(Rejection::retained(
            ReasonCode::AgentActive,
            "active agent reference; retained",
        ));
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

pub(crate) fn force_registrations(
    age: Duration,
    name: Option<&str>,
    workpath: Option<&Path>,
    dry_run: bool,
    out: &mut impl Write,
    report: &mut crate::RunReport,
) -> Result<ExitCode, String> {
    let mut initial = inspect(age, true, false)?;
    let mut chosen = BTreeMap::new();
    for (id, entry) in &initial.registrations {
        if name.is_some_and(|n| n != id)
            || workpath.is_some_and(
                |p| !matches!(&entry.target, crate::Target::Registration { path, .. } if path == p),
            )
        {
            continue;
        }
        if let Some((target, summary)) = select(
            review_target(&initial, id, age, true),
            entry.target.clone(),
            name.is_some() || workpath.is_some(),
            out,
            report,
        )? {
            writeln!(out, "Registration {id:?}, worktree {:?}\n{}\nWARNING: registration metadata only; staged index, merge progress and unreachable history may be lost.", target.workpath, summary.description()).map_err(|e| e.to_string())?;
            for oid in &summary.unique {
                writeln!(out, "  {oid}").map_err(|e| e.to_string())?;
            }
            chosen.insert(id.clone(), (target, summary));
            let mut decision =
                crate::Decision::new(entry.target.clone(), crate::ReasonCode::ForceAllowed);
            decision.detail =
                Some("explicit force; history/index/merge-state loss permitted".into());
            report.record(decision);
            if dry_run {
                crate::record_outcome(
                    &mut report.results,
                    &entry.target,
                    crate::Outcome::Candidate,
                );
            }
        }
    }
    if chosen.is_empty() && (name.is_some() || workpath.is_some()) {
        return Err("registration is not prunable; retained".into());
    }
    if dry_run || chosen.is_empty() {
        return Ok(ExitCode::SUCCESS);
    }
    let current = inspect(age, true, false)?;
    if initial != current {
        return Err("registration or repository changed; nothing pruned".into());
    }
    for (id, expected) in &chosen {
        if &review_target(&current, id, age, true)? != expected {
            return Err("registration or repository changed; nothing pruned".into());
        }
    }
    initial.candidates = chosen.keys().cloned().collect();
    initial.targets = chosen
        .into_iter()
        .map(|(id, (target, _))| (id, target))
        .collect();
    initial.after_list = initial
        .list
        .split_inclusive("\0\0")
        .filter(|record| {
            !record
                .split('\0')
                .next()
                .and_then(|f| f.strip_prefix("worktree "))
                .is_some_and(|path| {
                    initial
                        .targets
                        .values()
                        .any(|t| t.workpath == Path::new(path))
                })
        })
        .collect();
    let mut confirmed = BTreeSet::new();
    let result = selective_prune(&initial, age, false, true, &mut confirmed);
    for id in &initial.candidates {
        let target = &initial.registrations[id].target;
        crate::record_outcome(
            &mut report.results,
            target,
            if confirmed.contains(id) {
                crate::Outcome::Deleted
            } else {
                crate::Outcome::Failed("force prune stopped; inspect recovery information".into())
            },
        );
    }
    result?;
    if git(&["worktree", "list", "--porcelain", "-z"])? != initial.after_list {
        return Err("post-prune registration list differs; inspect repository".into());
    }
    writeln!(
        out,
        "Pruned {} registrations; no worktree directories removed.",
        confirmed.len()
    )
    .map_err(|e| e.to_string())?;
    Ok(ExitCode::SUCCESS)
}
