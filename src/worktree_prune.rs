//! Registration-only cleanup. Selective cleanup isolates verified metadata
//! and never removes working directories. Strict mode stops on any retained registration.
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
mod review;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

const HELP: &str = "giclean wt prune — Remove stale Git worktree registrations only

Usage: giclean wt prune (-d <days> | -h <hours>) [--dry-run] [--all-or-nothing] [--allow-squash-history-loss] [--force [NAME]]

  -d, --days <days>    Wait this many days since registration activity
  -h, --hours <hours>  Wait this many hours since registration activity
  --dry-run           Preview candidates without removing registrations
  --all-or-nothing    Retain everything if any registration is retained
  --skip-retained     Compatibility alias for the default selective behavior
  --explain           Include additional verified registration facts
  --format text|json  Select output format (default: text)
  --force [NAME]     Force eligible stale registrations; optionally specify one
  --allow-squash-history-loss
                      Permit detached registrations with fully integrated changes;
                      original commit history may become unreachable
  --help              Show help

Deprecated alias: giclean wt-prune (warns on stderr).

Requires a positive age (CLI or config), except --force defaults to no wait. Cleanup runs by default; use --dry-run to preview. Does not delete worktree directories,
branches, directly delete commit objects, fetch, or archive unreachable commits. Git's prunable signal
is required. Age is the latest modification of registration metadata, not PR age.
Running Codex sessions are not checked. Use git worktree lock <path> to protect worktrees.
By default, safe stale registrations are selected independently; retained
registrations and their reasons are reported. --all-or-nothing restores the
previous all-or-nothing behavior. Structural uncertainty
still stops everything. Unique history is retained unless explicitly allowed and
verified against the latest origin default branch. Automatic cleanup retains staged changes and unique history outside HEAD ancestry.
Unverifiable metadata remains protected. Force permits verified history/index/merge-state loss without confirmation. Stop other Git/worktree operations while executing; Git offers no atomic scoped prune API.
";

pub fn hook(args: &[OsString]) -> Option<ExitCode> {
    if args.first().is_none_or(|a| a != "wt-prune") {
        return None;
    }
    if args[1..] == ["--help"] {
        print!("{HELP}");
        return Some(ExitCode::SUCCESS);
    }
    Some(match run(&args[1..]) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("giclean wt-prune: {error}");
            ExitCode::FAILURE
        }
    })
}

fn command() -> std::process::Command {
    let mut command = crate::git::command();
    command
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1");
    command
}

fn git(args: &[&str]) -> Result<String, String> {
    let output = command().args(args).output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    String::from_utf8(output.stdout).map_err(|_| "non-UTF-8 Git output; retained".into())
}

fn run(args: &[OsString]) -> Result<(), String> {
    let mut age = None;
    let mut dry_run = false;
    let mut selection_mode = None;
    let mut explain = false;
    let mut format = None;
    let mut allow_squash = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.to_str() {
            Some("--skip-retained" | "--all-or-nothing") if selection_mode.is_none() => {
                selection_mode = Some(arg == "--skip-retained")
            }
            Some("--explain") if !explain => explain = true,
            Some("--format") if format.is_none() => {
                format = Some(match iter.next().and_then(|value| value.to_str()) {
                    Some("text") => crate::OutputFormat::Text,
                    Some("json") => crate::OutputFormat::Json,
                    _ => return Err("--format requires text or json".into()),
                });
            }
            Some("--allow-squash-history-loss") if !allow_squash => allow_squash = true,
            Some("--dry-run") => {
                crate::set_dry_run(&mut dry_run)?;
            }
            Some("-d" | "--days" | "-h" | "--hours") if age.is_none() => {
                let unit = if arg == "-d" || arg == "--days" {
                    86400
                } else {
                    3600
                };
                age = Some(crate::worktrees::parse_age(
                    iter.next().map(OsString::as_os_str),
                    unit,
                )?);
            }
            _ => return Err(HELP.into()),
        }
    }
    let age = age.ok_or(HELP)?;
    let execute = !dry_run;
    let skip_retained = selection_mode.unwrap_or(true);
    let mut out = io::stdout().lock();
    let mut report = crate::RunReport::default();
    let cleanup =
        |mut output: &mut dyn Write, report: &mut crate::RunReport| -> Result<ExitCode, String> {
            let plan = Plan::prepare(age, execute, allow_squash, skip_retained)?;
            plan.record(report, !execute);
            plan.write(&mut output, execute, explain, true)?;
            if execute {
                let mut confirmed = BTreeSet::new();
                let result = plan.execute(&mut output, &mut confirmed, true);
                plan.record_execution(&confirmed, &result, report);
                result?;
            }
            Ok(ExitCode::SUCCESS)
        };
    if format == Some(crate::OutputFormat::Json) {
        let result = cleanup(&mut io::sink(), &mut report);
        report.finish(&result);
        crate::json_result(&mut out, "wt prune", !execute, &report, result).map(|_| ())
    } else {
        cleanup(&mut out, &mut report).map(|_| ())
    }
}

pub(crate) fn force(
    args: &[OsString],
    name: Option<&OsString>,
    report: &mut crate::RunReport,
) -> Result<ExitCode, String> {
    let mut age = None;
    let mut dry_run = false;
    let mut format = None;
    let mut explain = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.to_str() {
            Some("--dry-run") => crate::set_dry_run(&mut dry_run)?,
            Some("--explain") if !explain => explain = true,
            Some("--format") if format.is_none() => {
                format = Some(match iter.next().and_then(|v| v.to_str()) {
                    Some("text") => crate::OutputFormat::Text,
                    Some("json") => crate::OutputFormat::Json,
                    _ => return Err("--format requires text or json".into()),
                })
            }
            Some("-d" | "--days" | "-h" | "--hours") if age.is_none() => {
                let unit = if arg == "-d" || arg == "--days" {
                    86400
                } else {
                    3600
                };
                age = Some(crate::worktrees::parse_age(
                    iter.next().map(OsString::as_os_str),
                    unit,
                )?);
            }
            _ => return Err("invalid force prune option".into()),
        }
    }
    let name = name
        .map(|n| n.to_str().ok_or("invalid registration name"))
        .transpose()?;
    let mut stdout = io::stdout().lock();
    let mut sink = io::sink();
    let mut out: &mut dyn Write = if format == Some(crate::OutputFormat::Json) {
        &mut sink
    } else {
        &mut stdout
    };
    let result = force_registrations(
        age.unwrap_or(Duration::ZERO),
        name,
        None,
        dry_run,
        &mut out,
        report,
    );
    report.finish(&result);
    if format == Some(crate::OutputFormat::Json) {
        crate::json_result(&mut stdout, "wt prune", dry_run, report, result)
    } else {
        result
    }
}

pub(crate) use review::force_registrations;

/// Both cleanup entry points use the exact same registration snapshot and
/// selective isolation. The combined command verifies this plan before any
/// live worktree removal and never extends the selected registration set.
pub(crate) struct Plan {
    initial: Snapshot,
    age: Duration,
    allow_squash: bool,
    skip_retained: bool,
}
impl Plan {
    pub(crate) fn prepare(
        age: Duration,
        execute: bool,
        allow_squash: bool,
        skip_retained: bool,
    ) -> Result<Self, String> {
        if allow_squash {
            crate::review::require_repository_environment()?;
        }
        let initial = inspect(age, execute, allow_squash)?;
        Ok(Self {
            initial,
            age,
            allow_squash,
            skip_retained,
        })
    }

    pub(crate) fn remove_stale_worktree_rows(&self, report: &mut crate::RunReport) {
        let is_stale = |target: &crate::Target| matches!(target, crate::Target::Worktree { path, .. } if self.initial.registrations.values().any(|entry| matches!(&entry.target,crate::Target::Registration{path: p,..} if p==path)));
        report
            .decisions
            .retain(|decision| !is_stale(&decision.target));
        report.results.retain(|result| !is_stale(&result.target));
    }

    pub(crate) fn record(&self, report: &mut crate::RunReport, dry_run: bool) {
        use crate::{Decision, Outcome, ReasonCode, record_outcome};
        self.remove_stale_worktree_rows(report);
        for (name, entry) in &self.initial.registrations {
            let reason = if self.initial.retained.contains_key(name) {
                ReasonCode::RegistrationRetained
            } else if self.initial.losses.contains_key(name) {
                ReasonCode::RegistrationSquashIncluded
            } else {
                ReasonCode::StaleRegistration
            };
            let mut decision = Decision::new(entry.target.clone(), reason);
            decision.evidence.latest_activity = Some(entry.latest_activity);
            decision.evidence.cutoff = SystemTime::now().checked_sub(self.age);
            if let Some(reason) = self.initial.retained.get(name) {
                decision.detail = Some(reason.clone());
            }
            if let Some(loss) = self.initial.losses.get(name) {
                decision.detail = Some(format!(
                    "WARNING: original history may become unreachable: {:?}",
                    loss.commits
                ));
            }
            report.record(decision);
            let outcome = if self.initial.retained.contains_key(name) {
                Outcome::Skipped
            } else if dry_run && (self.skip_retained || self.initial.retained.is_empty()) {
                Outcome::Candidate
            } else {
                Outcome::NotAttempted
            };
            record_outcome(&mut report.results, &entry.target, outcome);
        }
    }

    pub(crate) fn record_execution(
        &self,
        confirmed: &BTreeSet<String>,
        result: &Result<(), String>,
        report: &mut crate::RunReport,
    ) {
        for name in &self.initial.candidates {
            let target = &self.initial.registrations[name].target;
            let outcome = if confirmed.contains(name) {
                crate::Outcome::Deleted
            } else if result.is_err() {
                crate::Outcome::Failed(
                    "registration cleanup stopped; inspect recovery information".into(),
                )
            } else {
                crate::Outcome::Skipped
            };
            crate::record_outcome(&mut report.results, target, outcome);
        }
    }

    pub(crate) fn write(
        &self,
        out: &mut impl Write,
        execute: bool,
        explain: bool,
        standalone: bool,
    ) -> Result<(), String> {
        let initial = &self.initial;
        for (name, reason) in &initial.retained {
            eprintln!(
                "Retained registration {name}: {}",
                reason.replace("; entire operation retained", "")
            );
        }
        if !execute || explain {
            for name in initial.retained.keys() {
                if let Ok(target) = review::review_target(initial, name, self.age, false) {
                    eprintln!("  registration {name:?}: {}", target.1.description());
                } else {
                    eprintln!(
                        "  registration {name:?}: additional history/index checks not verified"
                    );
                }
            }
        }
        if !self.skip_retained && !initial.retained.is_empty() {
            return Err("one or more registrations retained; entire operation retained".into());
        }
        if initial.candidates.is_empty() {
            if standalone {
                writeln!(out, "No stale registrations to prune.").map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        for name in &initial.candidates {
            writeln!(
                out,
                "{} registration {name}{}",
                if execute { "Candidate:" } else { "Would prune" },
                if standalone {
                    ""
                } else {
                    " (registration only)"
                }
            )
            .map_err(|e| e.to_string())?;
            if let Some(loss) = initial.losses.get(name) {
                let (branch, oid) = initial
                    .remote
                    .as_ref()
                    .and_then(|remote| remote.as_ref().ok())
                    .ok_or("missing verified origin default branch")?;
                writeln!(
                    out,
                    "  Exact changed-path inclusion: origin/{branch} ({oid}), detached HEAD {}",
                    loss.head
                )
                .map_err(|e| e.to_string())?;
                writeln!(
                    out,
                    "  WARNING: original history may become unreachable ({} commits):",
                    loss.commits.len()
                )
                .map_err(|e| e.to_string())?;
                for commit in &loss.commits {
                    writeln!(out, "    {commit}").map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn execute(
        &self,
        out: &mut impl Write,
        confirmed: &mut BTreeSet<String>,
        standalone: bool,
    ) -> Result<(), String> {
        let initial = &self.initial;
        if initial.candidates.is_empty() {
            return Ok(());
        }
        if !self.skip_retained && !initial.retained.is_empty() {
            return Err("one or more registrations retained; entire operation retained".into());
        }
        let current = inspect(self.age, true, self.allow_squash)?;
        if *initial != current {
            return Err("repository changed during verification; nothing pruned".into());
        }
        selective_prune(initial, self.age, self.allow_squash, false, confirmed)?;
        let remaining = git(&["worktree", "list", "--porcelain", "-z"])?;
        if remaining != initial.after_list {
            return Err(
                "post-prune registration list differs from expected; inspect repository".into(),
            );
        }
        confirmed.extend(initial.candidates.iter().cloned());
        writeln!(
            out,
            "Pruned {} stale registrations; {}",
            initial.candidates.len(),
            if standalone {
                "no worktree directories removed."
            } else {
                "registration-only phase (worktree directories unchanged by prune)."
            }
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// A no-op registration phase must not add a structural scan of every live
/// index to ordinary wt previews. Git's two read-only inventories must agree
/// there is nothing to prune; otherwise the full proof is required.
pub(crate) fn has_prunable() -> Result<bool, String> {
    let list = git(&["worktree", "list", "--porcelain", "-z"])?;
    if list
        .split('\0')
        .any(|field| field == "prunable" || field.starts_with("prunable "))
    {
        return Ok(true);
    }
    let output = command()
        .env("LC_ALL", "C")
        .args([
            "worktree",
            "prune",
            "--dry-run",
            "--verbose",
            "--expire=now",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Git prune preview failed".into());
    }
    Ok(!output.stderr.is_empty() || !output.stdout.is_empty())
}

#[derive(Debug, PartialEq, Eq)]
struct Target {
    admin: PathBuf,
    workpath: PathBuf,
    identity: (u64, u64),
}

fn path_absent(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

// A stale directory may still hold valuable files. We never remove or
// traverse it. Only its ordinary type and missing registration marker matter.
fn registration_missing(workpath: &Path) -> bool {
    workpath.is_absolute()
        && match fs::symlink_metadata(workpath) {
            Ok(meta) => meta.is_dir(),
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        }
        && path_absent(&workpath.join(".git"))
}

#[cfg(unix)]
fn directory_identity(path: &Path) -> Result<(u64, u64), String> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_dir() {
        return Err("registration is not a directory; retained".into());
    }
    Ok((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn directory_identity(_path: &Path) -> Result<(u64, u64), String> {
    Err("selective registration cleanup is unsupported on this platform".into())
}

fn selective_prune(
    initial: &Snapshot,
    age: Duration,
    allow_squash: bool,
    force: bool,
    confirmed: &mut BTreeSet<String>,
) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    verify_parents(initial)?;
    let quarantine = loop {
        let path = initial.common.join(format!(
            "giclean-prune-recovery-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&path) {
            Ok(()) => break path,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!(
                    "could not create recovery directory: {error}; nothing pruned"
                ));
            }
        }
    };
    let quarantine_identity = directory_identity(&quarantine)?;
    let mut isolated_names = BTreeSet::new();
    let mut removed_names = BTreeSet::new();
    let result = (|| {
        for (name, target) in &initial.targets {
            verify_parents(initial)?;
            if !registration_missing(&target.workpath)
                || directory_identity(&target.admin)? != target.identity
                || directory_identity(&quarantine)? != quarantine_identity
            {
                return Err("registration or working directory changed before isolation".into());
            }
            let mut files = vec![];
            collect(&target.admin, name, &mut files, true)?;
            if files != registration_files(initial, name) {
                return Err("registration changed before isolation".into());
            }
            // Only a Git administrative directory is moved, never a worktree
            // directory. Same depth keeps its relative commondir meaningful.
            let isolated = quarantine.join(name);
            if !path_absent(&isolated) {
                return Err("unexpected recovery destination; nothing overwritten".into());
            }
            // Destination is inside a fresh owner-only directory, never an
            // existing registration name. Do not attempt automatic rollback:
            // restoring would require a portable atomic no-replace rename.
            fs::rename(&target.admin, &isolated).map_err(|e| e.to_string())?;
            isolated_names.insert(name.clone());
            verify_isolated(initial, name, target, &quarantine, quarantine_identity)?;
        }
        verify_remaining(initial, age, allow_squash, force)?;
        for (name, target) in &initial.targets {
            verify_isolated(initial, name, target, &quarantine, quarantine_identity)?;
        }
        // No scoped Git prune exists. Delete only isolated administrative
        // metadata after validating it, never a recorded working directory.
        // This is not a lock against concurrent writers holding open files.
        for (name, target) in &initial.targets {
            verify_remaining(initial, age, allow_squash, force)?;
            verify_isolated(initial, name, target, &quarantine, quarantine_identity)?;
            fs::remove_dir_all(quarantine.join(name)).map_err(|e| e.to_string())?;
            removed_names.insert(name.clone());
            confirmed.insert(name.clone());
        }
        verify_parents(initial)?;
        if directory_identity(&quarantine)? != quarantine_identity {
            return Err("recovery parent changed".into());
        }
        fs::remove_dir(&quarantine).map_err(|e| e.to_string())?;
        Ok(())
    })();
    result.map_err(|error: String| {
        let pending: Vec<_> = isolated_names.difference(&removed_names).cloned().collect();
        format!(
            "selective prune stopped: {error}. Confirmed removed registrations: {removed_names:?}; isolated but not confirmed removed: {pending:?}. recovery metadata, if any, is at {} (it may be incomplete after a deletion error). No worktree directories were removed. Stop Git operations and inspect before retrying; no automatic rollback was attempted.", quarantine.display())
    })
}

fn verify_remaining(
    initial: &Snapshot,
    age: Duration,
    allow_squash: bool,
    force: bool,
) -> Result<(), String> {
    verify_parents(initial)?;
    let current = inspect(age, true, allow_squash)?;
    let expected_files: Vec<_> = initial
        .files
        .iter()
        .filter(|(label, _, _)| {
            !initial
                .candidates
                .iter()
                .any(|name| label == name || label.starts_with(&format!("{name}/")))
        })
        .cloned()
        .collect();
    if current.list != initial.after_list
        || current.refs != initial.refs
        || current.ref_state != initial.ref_state
        || current.remote != initial.remote
        || current.files != expected_files
        || (!force && (current.retained != initial.retained || !current.candidates.is_empty()))
    {
        return Err("repository changed after isolation".into());
    }
    Ok(())
}

fn verify_parents(snapshot: &Snapshot) -> Result<(), String> {
    let expected = snapshot
        .parent_identities
        .ok_or("missing parent identity")?;
    if directory_identity(&snapshot.common)? != expected.0
        || directory_identity(&snapshot.common.join("worktrees"))? != expected.1
    {
        return Err("registration parent identity changed".into());
    }
    Ok(())
}

fn registration_files(snapshot: &Snapshot, name: &str) -> Vec<(String, Vec<u8>, SystemTime)> {
    snapshot
        .files
        .iter()
        .filter(|(label, _, _)| label == name || label.starts_with(&format!("{name}/")))
        .cloned()
        .collect()
}

fn verify_isolated(
    snapshot: &Snapshot,
    name: &str,
    target: &Target,
    quarantine: &Path,
    quarantine_identity: (u64, u64),
) -> Result<(), String> {
    verify_parents(snapshot)?;
    if directory_identity(quarantine)? != quarantine_identity {
        return Err("recovery parent changed".into());
    }
    let isolated = quarantine.join(name);
    if !path_absent(&target.admin)
        || !registration_missing(&target.workpath)
        || directory_identity(&isolated)? != target.identity
    {
        return Err("isolated registration identity or working directory changed".into());
    }
    let mut files = vec![];
    collect(&isolated, name, &mut files, true)?;
    if files != registration_files(snapshot, name) {
        return Err("isolated registration changed; recovery metadata preserved".into());
    }
    Ok(())
}

#[derive(PartialEq, Eq)]
struct HistoryLoss {
    head: String,
    commits: BTreeSet<String>,
}

type OriginProof = Result<(String, String), String>;

#[derive(PartialEq, Eq)]
struct RegistrationInfo {
    target: crate::Target,
    latest_activity: SystemTime,
}
#[derive(PartialEq, Eq)]
struct Snapshot {
    registrations: BTreeMap<String, RegistrationInfo>,
    candidates: BTreeSet<String>,
    retained: BTreeMap<String, String>,
    losses: BTreeMap<String, HistoryLoss>,
    remote: Option<OriginProof>,
    targets: BTreeMap<String, Target>,
    common: PathBuf,
    parent_identities: Option<((u64, u64), (u64, u64))>,
    files: Vec<(String, Vec<u8>, SystemTime)>,
    refs: String,
    ref_state: String,
    list: String,
    after_list: String,
    preview: String,
}

fn inspect(age: Duration, keep_contents: bool, allow_squash: bool) -> Result<Snapshot, String> {
    let repository = git(&[
        "rev-parse",
        "--is-shallow-repository",
        "--path-format=absolute",
        "--git-common-dir",
    ])?;
    // The first field is scalar; the remainder is the exact Git path.
    let (shallow, common) = repository
        .split_once('\n')
        .ok_or("invalid repository metadata")?;
    if shallow != "false" || Path::new(common.trim()).join("info/grafts").exists() {
        return Err("shallow or grafted history cannot verify retention; nothing pruned".into());
    }
    // Only the explicit opt-in requires a remote. Re-query on each verification
    // (including after selective isolation) to detect changes in default HEAD.
    let progress = allow_squash.then(|| crate::Progress::start("Checking registration history..."));
    // A failed remote lookup invalidates only the relaxed proof; ordinary
    // reachability and --skip-retained keep their original meaning.
    let remote = progress
        .as_ref()
        .map(|progress| crate::latest_remote_head(progress).map(|head| (head.branch, head.oid)));
    let common_path = fs::canonicalize(common.trim()).map_err(|e| e.to_string())?;
    let admin = common_path.join("worktrees");
    let list = git(&["worktree", "list", "--porcelain", "-z"])?;
    // Reachability inputs and the recheck fingerprint must refer to the
    // same snapshot. Obtain both from one ref enumeration.
    let ref_state = git(&["for-each-ref", "--format=%(refname)%09%(objectname)"])?;
    let mut refs = String::new();
    for row in ref_state.lines() {
        let (name, oid) = row.split_once('\t').ok_or("invalid ref state")?;
        if !name.starts_with("refs/") || !crate::valid_oid(oid) {
            return Err("invalid ref state".into());
        }
        refs.push_str(name);
        refs.push('\n');
    }
    let mut result = Snapshot {
        registrations: BTreeMap::new(),
        candidates: BTreeSet::new(),
        retained: BTreeMap::new(),
        losses: BTreeMap::new(),
        remote,
        targets: BTreeMap::new(),
        common: common_path,
        parent_identities: None,
        files: vec![],
        refs,
        ref_state,
        list: list.clone(),
        after_list: String::new(),
        preview: String::new(),
    };
    let mut stale_paths = BTreeMap::new();
    for record in list.split_inclusive("\0\0") {
        let fields: Vec<_> = record.split('\0').filter(|s| !s.is_empty()).collect();
        let stale = fields
            .iter()
            .any(|f| *f == "prunable" || f.starts_with("prunable "));
        if stale {
            if fields
                .iter()
                .any(|f| *f == "locked" || f.starts_with("locked "))
            {
                return Err("locked prunable registration; entire operation retained".into());
            }
            let path = fields
                .first()
                .and_then(|s| s.strip_prefix("worktree "))
                .ok_or("unverifiable worktree list")?;
            let oid = fields
                .iter()
                .find_map(|field| field.strip_prefix("HEAD "))
                .filter(|oid| crate::valid_oid(oid))
                .unwrap_or("")
                .to_owned();
            if stale_paths
                .insert(Path::new(path).join(".git"), oid)
                .is_some()
            {
                return Err("duplicate prunable worktree path; retained".into());
            }
        }
    }
    if !admin.exists() {
        if !stale_paths.is_empty() {
            return Err("missing registration metadata".into());
        }
        result.after_list = list;
        return Ok(result);
    }
    if !fs::symlink_metadata(&admin)
        .map_err(|e| e.to_string())?
        .is_dir()
        || !fs::symlink_metadata(&result.common)
            .map_err(|e| e.to_string())?
            .is_dir()
    {
        return Err("non-directory registration parent; nothing pruned".into());
    }
    result.parent_identities = Some((
        directory_identity(&result.common)?,
        directory_identity(&admin)?,
    ));
    let mut selected_paths = BTreeSet::new();
    let mut dirs: Vec<_> = fs::read_dir(&admin)
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    dirs.sort_by_key(|e| e.file_name());
    for entry in dirs {
        let path = entry.path();
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            return Err("unexpected registration entry; retained".into());
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "non-UTF-8 registration")?;
        let gitdir = fs::read_to_string(path.join("gitdir"))
            .map_err(|_| "unreadable registration; entire operation retained")?;
        let marker = Path::new(gitdir.trim_end_matches('\n'));
        if !marker.is_absolute() || marker.file_name().is_none_or(|name| name != ".git") {
            return Err("invalid absolute registration marker; entire operation retained".into());
        }
        let stale_oid = stale_paths.remove(Path::new(gitdir.trim_end_matches('\n')));
        let is_stale = stale_oid.is_some();
        // Even non-candidates must be accounted for in porcelain. Malformed
        // metadata can otherwise be removed by a repository-wide Git prune.
        if !is_stale {
            let workpath = Path::new(gitdir.trim_end_matches('\n'))
                .parent()
                .ok_or("invalid gitdir")?;
            let field = format!(
                "worktree {}\0",
                workpath.to_str().ok_or("invalid worktree path")?
            );
            if !list.split("\0\0").any(|record| record.starts_with(&field)) {
                return Err("registration absent from Git list; entire operation retained".into());
            }
        }
        let start = result.files.len();
        collect(&path, &name, &mut result.files, keep_contents)?;
        verify_common(&path, &result.common)?;
        if !is_stale {
            continue;
        }
        let now = SystemTime::now();
        let workpath = Path::new(gitdir.trim_end_matches('\n'))
            .parent()
            .ok_or("invalid gitdir")?
            .to_owned();
        let latest_activity = result.files[start..]
            .iter()
            .map(|(_, _, modified)| *modified)
            .max()
            .ok_or("missing registration activity")?;
        result.registrations.insert(
            name.clone(),
            RegistrationInfo {
                target: crate::Target::Registration {
                    name: name.clone(),
                    path: workpath.clone(),
                    oid: stale_oid.ok_or("missing prunable identity")?,
                },
                latest_activity,
            },
        );
        let verification = if result.files[start..].iter().any(|(_, _, modified)| {
            now.duration_since(*modified)
                .map_or(true, |elapsed| elapsed < age)
        }) {
            Err("younger than selected age; entire operation retained".into())
        } else if !registration_missing(&workpath) {
            Err("worktree registration marker or path cannot be verified stale; retained".into())
        } else {
            verify_commits(
                &path,
                &result.common,
                &result.refs,
                result.remote.as_ref().zip(progress.as_ref()),
                match &result.registrations[&name].target {
                    crate::Target::Registration { oid, .. } => oid,
                    _ => unreachable!(),
                },
            )
        };
        match verification {
            Ok(Some(loss)) => {
                result.losses.insert(name.clone(), loss);
            }
            Ok(None) => {}
            Err(error) => {
                result.retained.insert(name, error);
                continue;
            }
        }
        selected_paths.insert(workpath.clone());
        result.targets.insert(
            name.clone(),
            Target {
                admin: path.clone(),
                workpath,
                identity: directory_identity(&path)?,
            },
        );
        result.candidates.insert(name);
    }
    if !stale_paths.is_empty() {
        return Err("unmatched prunable worktree; retained".into());
    }
    // Preserve porcelain order, omitting only registrations selected for removal.
    for record in list.split_inclusive("\0\0") {
        let selected = record
            .split('\0')
            .next()
            .and_then(|field| field.strip_prefix("worktree "))
            .is_some_and(|path| selected_paths.contains(Path::new(path)));
        if !selected {
            result.after_list.push_str(record);
        }
    }
    // Git dry-run prints to stderr. Account for retained candidates too; its
    // repository-wide prune must NEVER be invoked in selective mode.
    let output = command()
        .env("LC_ALL", "C")
        .args([
            "worktree",
            "prune",
            "--dry-run",
            "--verbose",
            "--expire=now",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Git prune preview failed".into());
    }
    let preview = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut ids = BTreeSet::new();
    for line in preview.lines() {
        let id = line
            .strip_prefix("Removing worktrees/")
            .and_then(|s| s.split_once(": ").map(|(id, _)| id))
            .ok_or("unrecognized Git prune preview; retained")?;
        if !ids.insert(id.to_owned()) {
            return Err("duplicate prune preview; retained".into());
        }
    }
    let expected_ids = result
        .candidates
        .iter()
        .chain(result.retained.keys())
        .cloned()
        .collect();
    if ids != expected_ids {
        return Err("Git prune scope differs from verified candidates; retained".into());
    }
    result.preview = preview;
    if let Some(progress) = progress {
        progress.finish();
    }
    Ok(result)
}

fn collect(
    path: &Path,
    label: &str,
    files: &mut Vec<(String, Vec<u8>, SystemTime)>,
    keep_contents: bool,
) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    let modified = meta.modified().map_err(|e| e.to_string())?;
    if meta.is_dir() {
        files.push((label.into(), vec![], modified));
        let mut entries: Vec<_> = fs::read_dir(path)
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "non-UTF-8 metadata")?;
            collect(
                &entry.path(),
                &format!("{label}/{name}"),
                files,
                keep_contents,
            )?;
        }
    } else if meta.is_file() {
        let contents = if keep_contents {
            fs::read(path).map_err(|e| e.to_string())?
        } else {
            // Preview still verifies readability through EOF. Only execution
            // compares these bytes with a later snapshot.
            let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
            io::copy(&mut file, &mut io::sink()).map_err(|e| e.to_string())?;
            Vec::new()
        };
        files.push((label.into(), contents, modified));
    } else {
        return Err("symlink or special metadata; retained".into());
    }
    Ok(())
}

fn verify_commits(
    path: &Path,
    common: &Path,
    refs: &str,
    allow_squash: Option<(&OriginProof, &crate::Progress)>,
    expected_head: &str,
) -> Result<Option<HistoryLoss>, String> {
    verify_metadata(path, false)?;
    // --git-dir alone does not override GIT_INDEX_FILE or GIT_COMMON_DIR.
    // Bind every registration inspection to its own metadata/object database,
    // not to repo-local overrides inherited from the invoking Git process.
    let index = path.join("index");
    if !fs::symlink_metadata(&index)
        .map_err(|_| "missing or unreadable registration index; retained")?
        .is_file()
    {
        return Err("registration index is not a regular file; retained".into());
    }
    fs::File::open(&index).map_err(|_| "unreadable registration index; retained")?;
    let head = registration_git(path, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    if !crate::valid_oid(expected_head) || head.trim() != expected_head {
        return Err("registration HEAD does not match Git inventory; retained".into());
    }
    registration_git(
        path,
        &["diff-index", "--cached", "--quiet", head.trim(), "--"],
    )
    .map_err(|_| "staged or unverifiable index; retained")?;
    let commits = registered_history(path, head.trim())?;
    let mut args = vec!["rev-list", "--max-count=1"];
    args.extend(commits.iter().map(String::as_str));
    args.push("--not");
    args.extend(refs.lines());
    args.push("--");
    if registration_git(path, &args)?.trim().is_empty() {
        return Ok(None);
    }
    let Some((remote, progress)) = allow_squash else {
        return Err("unique registered HEAD/reflog/FETCH_HEAD commits are not reachable from retained refs; entire operation retained".into());
    };
    let (branch, target) = remote
        .as_ref()
        .map_err(|error| format!("origin default branch cannot be verified: {error}; retained"))?;
    let registration_common = registration_git(
        path,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    if fs::canonicalize(registration_common.trim())
        .map_err(|_| "unverifiable registration common directory; retained")?
        != fs::canonicalize(common)
            .map_err(|_| "unverifiable repository common directory; retained")?
    {
        return Err("registration points to a different Git object store; retained".into());
    }
    let head = head.trim();
    // Never relax protection for a symbolic branch or uncertain HEAD.
    if fs::read_to_string(path.join("HEAD"))
        .map_err(|_| "unreadable HEAD; retained")?
        .trim()
        != head
    {
        return Err("unique history is only eligible for a detached HEAD; retained".into());
    }
    // All recorded identities must be commits. A tag/object whose commit
    // happens to be an ancestor is not evidence that its identity is retained.
    for oid in &commits {
        if registration_git(path, &["cat-file", "-t", oid])?.trim() != "commit" {
            return Err("non-commit registered history cannot be verified; retained".into());
        }
    }
    // Anything reachable from auxiliary records but not from either the
    // detached tip or retained refs is outside the opt-in's authorized loss.
    let mut extra = vec!["rev-list", "--max-count=1"];
    extra.extend(commits.iter().map(String::as_str));
    extra.extend(["--not", head]);
    extra.extend(refs.lines());
    extra.push("--");
    if !registration_git(path, &extra)?.trim().is_empty() {
        return Err(
            "unique reflog/ORIG_HEAD/FETCH_HEAD history outside detached HEAD ancestry; retained"
                .into(),
        );
    }
    let mut lost = vec!["rev-list", head, "--not"];
    lost.extend(refs.lines());
    lost.push("--");
    let output = registration_git(path, &lost)?;
    let lost: BTreeSet<String> = output
        .lines()
        .map(|oid| {
            if crate::valid_oid(oid) {
                Ok(oid.to_owned())
            } else {
                Err("invalid potentially unreachable commit; retained")
            }
        })
        .collect::<Result<_, _>>()?;
    if !lost.contains(head) {
        return Err("detached HEAD loss cannot be verified; retained".into());
    }
    // Use the same immutable-tree, first-parent changed-path comparison as br,
    // not PR data, patch similarity, or the optional virtual-merge extension.
    if !crate::squash_included(&[head], target, progress)?.contains(head) {
        return Err(format!(
            "no exact squash inclusion in origin/{branch} history; retained"
        ));
    }
    Ok(Some(HistoryLoss {
        head: head.to_owned(),
        commits: lost,
    }))
}

/// A linked registration must point back to this repository before any Git
/// command can load its configuration or interpret its index and refs.
fn verify_common(path: &Path, expected: &Path) -> Result<(), String> {
    let pointer =
        fs::read_to_string(path.join("commondir")).map_err(|_| "unreadable commondir; retained")?;
    let pointer = pointer.strip_suffix('\n').unwrap_or(&pointer);
    if pointer.is_empty()
        || pointer.contains(['\r', '\n'])
        || fs::canonicalize(path.join(pointer)).map_err(|_| "unverifiable commondir; retained")?
            != fs::canonicalize(expected).map_err(|_| "unverifiable repository common directory")?
    {
        return Err("registration common directory mismatch; entire operation retained".into());
    }
    Ok(())
}

fn verify_metadata(path: &Path, allow_merge: bool) -> crate::review::Inspection<()> {
    // Validate before any command opens this registration as a repository.
    // Per-worktree config is loaded before -c overrides, including includes.
    if path.join("config.worktree").exists() {
        verify_worktree_config(&path.join("config.worktree"))?;
    }
    for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        if name == "info" && sparse_checkout_only(&path.join(&name))? {
            continue;
        }
        if name == "refs" && empty_directories(&path.join(&name))? {
            continue;
        }
        if allow_merge
            && ["MERGE_HEAD", "MERGE_MSG", "MERGE_MODE", "AUTO_MERGE"]
                .iter()
                .any(|allowed| name == *allowed)
        {
            continue;
        }
        if ![
            "HEAD",
            "index",
            "commondir",
            "gitdir",
            "logs",
            "ORIG_HEAD",
            "COMMIT_EDITMSG",
            "config.worktree",
            "FETCH_HEAD",
        ]
        .iter()
        .any(|allowed| name == *allowed)
        {
            return Err(crate::review::Rejection::retained(
                crate::ReasonCode::RegistrationRetained,
                format!("operation state or unknown registration metadata {name:?}; retained"),
            ));
        }
    }
    Ok(())
}

fn registered_history(path: &Path, head: &str) -> Result<BTreeSet<String>, String> {
    let mut commits = BTreeSet::from([head.to_owned()]);
    add_fetch_heads(path, &mut commits)?;
    match fs::read_to_string(path.join("ORIG_HEAD")) {
        Ok(orig) => {
            commits.insert(orig.trim().into());
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err("unreadable ORIG_HEAD; retained".into()),
    }
    let logs = path.join("logs");
    if logs.exists() {
        for entry in fs::read_dir(&logs).map_err(|e| e.to_string())? {
            if entry.map_err(|e| e.to_string())?.file_name() != "HEAD" {
                return Err("unknown worktree reflog; retained".into());
            }
        }
        let log = fs::read_to_string(logs.join("HEAD")).map_err(|_| "unreadable reflog")?;
        for line in log.lines() {
            let ids: Vec<_> = line.split_whitespace().take(2).collect();
            if ids.len() != 2 {
                return Err("invalid reflog; retained".into());
            }
            for id in ids {
                if !id.bytes().all(|b| b == b'0') {
                    commits.insert(id.into());
                }
            }
        }
    }
    if commits.iter().any(|id| !crate::valid_oid(id)) {
        return Err("invalid registered commit; retained".into());
    }
    Ok(commits)
}

// FETCH_HEAD can be the only remaining name for a fetched commit. Include
// every record, including not-for-merge, rather than discarding a known file.
fn add_fetch_heads(path: &Path, commits: &mut BTreeSet<String>) -> Result<(), String> {
    let file = path.join("FETCH_HEAD");
    match fs::symlink_metadata(&file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Ok(metadata) if metadata.is_file() => {}
        _ => return Err("unreadable or nonregular FETCH_HEAD; retained".into()),
    }
    let contents = fs::read_to_string(&file).map_err(|_| "unreadable FETCH_HEAD; retained")?;
    if contents.contains('\r') || (!contents.is_empty() && !contents.ends_with('\n')) {
        return Err("malformed FETCH_HEAD; retained".into());
    }
    let mut fetched = BTreeSet::new();
    for line in contents.lines() {
        let mut fields = line.splitn(3, '\t');
        let oid = fields.next().unwrap_or("");
        let merge = fields.next();
        let description = fields.next();
        if !crate::valid_oid(oid)
            || !matches!(merge, Some("" | "not-for-merge"))
            || description.is_none_or(|value| value.is_empty() || value.contains(['\t', '\r']))
        {
            return Err("malformed FETCH_HEAD; retained".into());
        }
        fetched.insert(oid.to_owned());
    }
    for oid in fetched {
        // A tag object's distinct identity is not proven safe by reachability
        // of its peeled commit alone. Keep non-commit objects conservatively.
        if registration_git(path, &["cat-file", "-t", &oid])?.trim() != "commit" {
            return Err("non-commit FETCH_HEAD object cannot be verified; retained".into());
        }
        commits.insert(oid);
    }
    Ok(())
}

// Git's sparse-checkout writes this exact worktree-local file. Other info
// files, split-index files and per-worktree refs remain unverified and retained.
fn sparse_checkout_only(path: &Path) -> Result<bool, String> {
    if !fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .is_dir()
    {
        return Ok(false);
    }
    for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name() != "sparse-checkout"
            || !entry.file_type().map_err(|e| e.to_string())?.is_file()
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn verify_worktree_config(path: &Path) -> crate::review::Inspection<()> {
    if !fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .is_file()
    {
        return Err(crate::review::Rejection::retained(
            crate::ReasonCode::RegistrationRetained,
            "config.worktree is not a regular file; retained",
        ));
    }
    // Explicit file scope and --no-includes parse syntax without following any
    // includes. Accept only vetted checkout booleans and inert Codex metadata;
    // unknown keys are not harmless merely because Git recognizes their syntax.
    let output = command()
        .args(["config", "--no-includes", "--null", "--list", "--file"])
        .arg(path)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("invalid or unreadable config.worktree; retained".into());
    }
    let contents =
        String::from_utf8(output.stdout).map_err(|_| "non-UTF-8 config.worktree; retained")?;
    for record in contents.split_terminator('\0') {
        let (key, value) = record.split_once('\n').unwrap_or((record, "true"));
        // Git does not interpret this Codex-owned pointer as a Git config
        // include or repository/index setting. Never open its target; pruning
        // removes the registration, not the referenced environment file.
        // Git normalizes section/key casing; do not allow other codex.* keys.
        if key == "codex.localenvironmentconfigpath" {
            continue;
        }
        if !matches!(
            key,
            "core.bare" | "core.sparsecheckout" | "core.sparsecheckoutcone" | "index.sparse"
        ) {
            return Err(crate::review::Rejection::retained(
                crate::ReasonCode::RegistrationRetained,
                format!("unsupported config.worktree key {key:?}; retained"),
            ));
        }
        let value = value.to_ascii_lowercase();
        let boolean = match value.as_str() {
            "true" | "yes" | "on" | "1" => true,
            "false" | "no" | "off" | "0" | "" => false,
            _ => {
                return Err(crate::review::Rejection::retained(
                    crate::ReasonCode::RegistrationRetained,
                    format!("unverifiable config.worktree boolean {key:?}; retained"),
                ));
            }
        };
        if key == "core.bare" && boolean {
            return Err(crate::review::Rejection::retained(
                crate::ReasonCode::RegistrationRetained,
                "bare config.worktree cannot be verified; retained",
            ));
        }
    }
    Ok(())
}

fn empty_directories(path: &Path) -> Result<bool, String> {
    if !fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .is_dir()
    {
        return Ok(false);
    }
    for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
        if !empty_directories(&entry.map_err(|e| e.to_string())?.path())? {
            return Ok(false);
        }
    }
    Ok(true)
}

// Preserve the caller's top-level repository selection, but never let it
// redirect inspection of a specific registration to another index or repo.
fn registration_git(path: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = command();
    for key in [
        "GIT_DIR",
        "GIT_COMMON_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
        "GIT_SHALLOW_FILE",
        "GIT_GRAFT_FILE",
        "GIT_CONFIG",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_PREFIX",
        "GIT_INTERNAL_SUPER_PREFIX",
        "GIT_IMPLICIT_WORK_TREE",
        "GIT_REPLACE_REF_BASE",
    ] {
        cmd.env_remove(key);
    }
    let output = cmd
        .arg("--git-dir")
        .arg(path)
        .env("GIT_INDEX_FILE", path.join("index"))
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    String::from_utf8(output.stdout).map_err(|_| "non-UTF-8 registration output; retained".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_keeps_the_file_timestamp_without_its_contents() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let mut preview = Vec::new();
        let mut execution = Vec::new();
        collect(&path, "file", &mut preview, false).unwrap();
        collect(&path, "file", &mut execution, true).unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(preview, [("file".into(), vec![], modified)]);
        assert_eq!(
            execution,
            [("file".into(), fs::read(path).unwrap(), modified)]
        );
    }
}
