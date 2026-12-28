use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Repo(PathBuf);
impl Repo {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "giclean-prune-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        let r = Self(root);
        r.git(&["init", "-b", "main"]);
        r.git(&["config", "gc.auto", "0"]);
        r.git(&["config", "gc.worktreePruneExpire", "never"]);
        r.git(&["config", "user.name", "Test"]);
        r.git(&["config", "user.email", "test@example.invalid"]);
        r.git(&["commit", "--allow-empty", "-m", "initial"]);
        r
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .current_dir(&self.0)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
    fn stale(&self, name: &str, unique: bool) {
        self.git(&["worktree", "add", "--detach", name]);
        if unique {
            self.git(&["-C", name, "commit", "--allow-empty", "-m", "unique"]);
        }
        // Only synthetic fixtures are removed. Real worktrees are never touched.
        fs::remove_dir_all(self.0.join(name)).unwrap();
        age(&self.0.join(".git/worktrees").join(name));
    }
    fn run(&self, args: &[&str]) -> Output {
        self.run_with_env(args, &[])
    }
    fn run_with_env(&self, args: &[&str], env: &[(&str, &Path)]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_giclean"))
            .current_dir(&self.0)
            .env("HOME", &self.0)
            .env_remove("XDG_CONFIG_HOME")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .envs(env.iter().copied())
            .args(["wt", "prune"])
            .args(args)
            .output()
            .unwrap()
    }
    fn exists(&self, name: &str) -> bool {
        self.0.join(".git/worktrees").join(name).exists()
    }
}
impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn age(path: &Path) {
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            age(&entry.unwrap().path());
        }
    }
    File::open(path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(946684800)))
        .unwrap();
}
#[test]
fn dry_run_then_execute_removes_only_registration() {
    let r = Repo::new();
    r.stale("stale", false);
    fs::create_dir(r.0.join("stale")).unwrap();
    fs::write(r.0.join("stale/keep.txt"), "valuable files").unwrap();
    let o = r.run(&["-d", "3", "--dry-run"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(r.exists("stale"));
    let o = r.run(&["-d", "3"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(!r.exists("stale"));
    assert_eq!(
        fs::read_to_string(r.0.join("stale/keep.txt")).unwrap(),
        "valuable files"
    );
}
#[test]
fn one_unique_commit_blocks_entire_prune() {
    let r = Repo::new();
    r.stale("safe", false);
    r.stale("unique", true);
    let o = r.run(&["-d", "1", "--all-or-nothing"]);
    assert!(!o.status.success());
    assert!(r.exists("safe"));
    assert!(r.exists("unique"));
    assert!(String::from_utf8_lossy(&o.stderr).contains("unique registered"));
}
#[test]
fn recent_registration_blocks_entire_prune() {
    let r = Repo::new();
    r.stale("safe", false);
    r.stale("recent", false);
    File::open(r.0.join(".git/worktrees/recent/HEAD"))
        .unwrap()
        .set_times(FileTimes::new().set_modified(std::time::SystemTime::now()))
        .unwrap();
    assert!(!r.run(&["-d", "2", "--all-or-nothing"]).status.success());
    assert!(r.exists("safe"));
    assert!(r.exists("recent"));
}
#[test]
fn live_and_locked_registrations_survive() {
    let r = Repo::new();
    r.stale("stale", false);
    r.git(&["worktree", "add", "--detach", "live"]);
    r.git(&["worktree", "add", "--detach", "locked"]);
    r.git(&["worktree", "lock", "locked"]);
    fs::remove_dir_all(r.0.join("locked")).unwrap();
    let o = r.run(&["-h", "1"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(r.exists("live"));
    assert!(r.exists("locked"));
    assert!(!r.exists("stale"));
}
#[cfg(unix)]
#[test]
fn dry_run_rejects_unreadable_metadata_even_for_a_live_registration() {
    use std::os::unix::fs::PermissionsExt;

    let r = Repo::new();
    r.git(&["worktree", "add", "--detach", "live"]);
    let index = r.0.join(".git/worktrees/live/index");
    fs::set_permissions(&index, fs::Permissions::from_mode(0o000)).unwrap();
    if File::open(&index).is_ok() {
        return; // A privileged test runner can still read the file.
    }
    for options in [
        vec!["-d", "1", "--dry-run"],
        vec!["-d", "1", "--dry-run", "--skip-retained"],
    ] {
        let output = r.run(&options);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(r.exists("live"));
    }
}

#[test]
fn age_is_required_and_removed_modes_are_rejected() {
    let r = Repo::new();
    for args in [
        vec![],
        vec!["-d", "1", "--execute"],
        vec!["-d", "0"],
        vec!["-d", "1", "--dry-run", "--dry-run"],
    ] {
        assert!(!r.run(&args).status.success());
    }
}
#[test]
fn unique_reflog_commit_is_retained_even_after_reset() {
    let r = Repo::new();
    r.git(&["worktree", "add", "--detach", "stale"]);
    r.git(&["-C", "stale", "commit", "--allow-empty", "-m", "unique"]);
    r.git(&["-C", "stale", "reset", "--hard", "main"]);
    fs::remove_dir_all(r.0.join("stale")).unwrap();
    age(&r.0.join(".git/worktrees/stale"));
    assert!(r.run(&["-d", "1"]).status.success());
    assert!(r.exists("stale"));
}

#[test]
fn staged_contents_block_prune() {
    let r = Repo::new();
    r.git(&["worktree", "add", "--detach", "stale"]);
    fs::write(r.0.join("stale/pending"), "uncommitted").unwrap();
    r.git(&["-C", "stale", "add", "pending"]);
    fs::remove_dir_all(r.0.join("stale")).unwrap();
    age(&r.0.join(".git/worktrees/stale"));
    let o = r.run(&["-h", "1"]);
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("index"));
    assert!(r.exists("stale"));
}

#[test]
fn malformed_registration_blocks_other_candidates() {
    let r = Repo::new();
    r.stale("safe", false);
    fs::create_dir(r.0.join(".git/worktrees/broken")).unwrap();
    assert!(!r.run(&["-h", "1"]).status.success());
    assert!(r.exists("safe"));
    assert!(r.exists("broken"));
}

#[test]
fn caller_selected_age_is_not_fixed() {
    let r = Repo::new();
    r.stale("stale", false);
    let p = r.0.join(".git/worktrees/stale/HEAD");
    File::open(p)
        .unwrap()
        .set_times(
            FileTimes::new().set_modified(std::time::SystemTime::now() - Duration::from_secs(7200)),
        )
        .unwrap();
    let preview = r.run(&["-h", "3", "--dry-run"]);
    assert!(preview.status.success());
    assert!(String::from_utf8_lossy(&preview.stderr).contains("younger than selected age"));
    assert!(!String::from_utf8_lossy(&preview.stdout).contains("Would prune"));
    assert!(r.run(&["-h", "1", "--dry-run"]).status.success());
    assert!(r.exists("stale"));
}

#[test]
fn replacement_objects_cannot_hide_unique_history() {
    let r = Repo::new();
    r.stale("unique", true);
    let oid = fs::read_to_string(r.0.join(".git/worktrees/unique/HEAD")).unwrap();
    r.git(&["replace", oid.trim(), "main"]);
    let o = r.run(&["-h", "1"]);
    assert!(o.status.success());
    assert!(r.exists("unique"));
}

#[test]
fn grafted_history_is_retained() {
    let r = Repo::new();
    r.stale("safe", false);
    fs::write(r.0.join(".git/info/grafts"), "").unwrap();
    assert!(!r.run(&["-h", "1"]).status.success());
    assert!(r.exists("safe"));
}

#[test]
fn alternate_clean_index_cannot_hide_registered_staged_changes() {
    let r = Repo::new();
    r.git(&["worktree", "add", "--detach", "stale"]);
    fs::write(r.0.join("stale/pending"), "only staged copy").unwrap();
    r.git(&["-C", "stale", "add", "pending"]);
    let index = r.0.join(".git/worktrees/stale/index");
    let original = fs::read(&index).unwrap();
    fs::remove_dir_all(r.0.join("stale")).unwrap();
    age(&r.0.join(".git/worktrees/stale"));
    // Create a clean alternate index even though the initial commit is empty.
    r.git(&["read-tree", "HEAD"]);
    for mode in [&["--dry-run"][..], &[][..]] {
        let out = r.run_with_env(
            &[&["-h", "1", "--all-or-nothing"][..], mode].concat(),
            &[("GIT_INDEX_FILE", &r.0.join(".git/index"))],
        );
        assert!(
            !out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(String::from_utf8_lossy(&out.stderr).contains("index"));
        assert_eq!(fs::read(&index).unwrap(), original);
    }
}

#[test]
fn dirty_alternate_index_does_not_replace_clean_registration_index() {
    let r = Repo::new();
    r.stale("stale", false);
    fs::write(r.0.join("pending"), "main staged file").unwrap();
    r.git(&["add", "pending"]);
    let alternate = r.0.join(".git/index");
    let original = fs::read(&alternate).unwrap();
    let out = r.run_with_env(&["-h", "1"], &[("GIT_INDEX_FILE", &alternate)]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!r.exists("stale"));
    assert_eq!(fs::read(alternate).unwrap(), original);
}

#[test]
fn missing_or_corrupt_registration_index_is_not_substituted() {
    for missing in [true, false] {
        let r = Repo::new();
        r.stale("stale", false);
        r.git(&["read-tree", "HEAD"]);
        let index = r.0.join(".git/worktrees/stale/index");
        if missing {
            fs::remove_file(&index).unwrap();
        } else {
            fs::write(&index, "corrupt index").unwrap();
        }
        age(&r.0.join(".git/worktrees/stale"));
        let out = r.run_with_env(&["-h", "1"], &[("GIT_INDEX_FILE", &r.0.join(".git/index"))]);
        assert!(out.status.success());
        assert!(r.exists("stale"));
        assert!(String::from_utf8_lossy(&out.stderr).contains("index"));
    }
}

#[test]
fn inherited_repo_selection_does_not_redirect_registration_inspection() {
    let selected = Repo::new();
    selected.stale("stale", false);
    let cwd = Repo::new();
    cwd.stale("keep", true);
    let out = cwd.run_with_env(
        &["-h", "1"],
        &[
            ("GIT_DIR", &selected.0.join(".git")),
            ("GIT_COMMON_DIR", &selected.0.join(".git")),
            ("GIT_WORK_TREE", &selected.0),
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!selected.exists("stale"));
    assert!(cwd.exists("keep"));
}

fn cli(repo: &Repo, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_giclean"))
        .current_dir(&repo.0)
        .env("HOME", &repo.0)
        .env_remove("XDG_CONFIG_HOME")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .unwrap()
}

const WARNING: &str = "giclean: wt-prune is deprecated; use `giclean wt prune` instead.\n";

#[test]
fn alias_and_canonical_have_equal_results_except_deprecation_warning() {
    let r = Repo::new();
    r.stale("safe", false);
    for args in [
        vec!["-d", "3", "--dry-run"],
        vec!["-d", "0"],
        vec!["-d", "3", "--execute"],
        vec!["-d", "3", "--dry-run", "--dry-run"],
        vec!["--help"],
    ] {
        let old = cli(&r, &[&["wt-prune"][..], &args].concat());
        let new = cli(&r, &[&["wt", "prune"][..], &args].concat());
        assert_eq!(old.status.code(), new.status.code());
        assert_eq!(old.stdout, new.stdout);
        assert_eq!(old.stderr, [WARNING.as_bytes(), &new.stderr].concat());
        assert!(r.exists("safe"));
    }
    // Failure retains every registration for either spelling.
    r.stale("unique", true);
    let old = cli(&r, &["wt-prune", "-d", "3", "--all-or-nothing"]);
    let new = r.run(&["-d", "3", "--all-or-nothing"]);
    assert_eq!(old.status.code(), new.status.code());
    assert_eq!(old.stdout, new.stdout);
    assert_eq!(old.stderr, [WARNING.as_bytes(), &new.stderr].concat());
    assert!(r.exists("safe") && r.exists("unique"));
}

#[test]
fn alias_execute_still_only_removes_registration() {
    let r = Repo::new();
    r.stale("safe", false);
    r.git(&["branch", "keep"]);
    let old = cli(&r, &["wt-prune", "-d", "3"]);
    assert!(old.status.success());
    assert_eq!(old.stderr, WARNING.as_bytes());
    assert!(!r.exists("safe"));
    r.git(&["rev-parse", "--verify", "keep"]);
    r.stale("safe", false);
    let new = r.run(&["-d", "3"]);
    assert_eq!(old.status.code(), new.status.code());
    assert_eq!(old.stdout, new.stdout);
    assert!(new.stderr.is_empty());
    assert!(!r.exists("safe"));
    r.git(&["rev-parse", "--verify", "keep"]);
}

#[test]
fn config_supplies_prune_age_and_audit_keeps_command_identity() {
    let r = Repo::new();
    r.stale("safe", false);
    // A flag-shaped path must stay a path, not be treated as a command or flag.
    fs::write(r.0.join("wt-prune"), "wt-days=3\n").unwrap();
    for prefix in [
        vec!["--config", "wt-prune", "--audit-log", "log-a"],
        vec!["--audit-log", "log-b", "--config", "wt-prune"],
    ] {
        let args = [&prefix[..], &["wt", "prune", "--dry-run"]].concat();
        let out = cli(&r, &args);
        assert!(out.status.success());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("deprecated"));
        assert!(r.exists("safe"));
    }
    for name in ["log-a", "log-b"] {
        let text = fs::read_to_string(r.0.join(name)).unwrap();
        assert!(text.contains("\"command\":\"wt-prune\""));
        assert!(text.contains("\"target_results_available\":false"));
    }
    let out = cli(
        &r,
        &[
            "--config",
            "wt-prune",
            "--audit-log",
            "--config",
            "wt",
            "prune",
            "-d",
            "3",
            "--dry-run",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty());
    assert!(
        fs::read_to_string(r.0.join("--config"))
            .unwrap()
            .contains("\"command\":\"wt-prune\"")
    );
    assert!(r.exists("safe"));
    assert!(
        cli(&r, &["--config", "wt-prune", "wt", "prune"])
            .status
            .success()
    );
    assert!(!r.exists("safe"));
}

#[test]
fn help_discovers_subcommand_without_changing_other_command_positions() {
    let r = Repo::new();
    let help = cli(&r, &["wt", "--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("giclean wt prune --help"));
    assert!(help.stderr.is_empty());
    for args in [
        vec!["br", "prune", "--dry-run"],
        vec!["wt", "-d", "3", "prune", "--dry-run"],
    ] {
        let out = cli(&r, &args);
        assert!(!out.status.success());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("deprecated"));
    }
}

#[test]
fn batch_still_treats_prune_as_a_root_path_not_a_subcommand() {
    let r = Repo::new();
    r.stale("safe", false);
    fs::create_dir(r.0.join("prune")).unwrap();
    let out = cli(&r, &["batch", "wt", "prune", "-d", "3"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(r.exists("safe"));
    assert!(!String::from_utf8_lossy(&out.stdout).contains("registration"));
    assert!(out.stderr.is_empty());
}

fn configured_worktree(r: &Repo, name: &str) {
    fs::create_dir_all(r.0.join("src")).unwrap();
    fs::create_dir_all(r.0.join("docs")).unwrap();
    fs::write(r.0.join("src/kept"), "tracked").unwrap();
    fs::write(r.0.join("docs/hidden"), "outside sparse checkout").unwrap();
    r.git(&["add", "src", "docs"]);
    r.git(&["commit", "-m", "tracked files"]);
    r.git(&["config", "extensions.worktreeConfig", "true"]);
    r.git(&["worktree", "add", "--detach", name]);
    r.git(&["-C", name, "config", "--worktree", "core.bare", "false"]);
    r.git(&[
        "-C",
        name,
        "sparse-checkout",
        "set",
        "--cone",
        "--sparse-index",
        "src",
    ]);
}

#[test]
fn git_generated_sparse_config_and_patterns_can_be_pruned() {
    let r = Repo::new();
    configured_worktree(&r, "stale");
    let admin = r.0.join(".git/worktrees/stale");
    assert!(admin.join("config.worktree").is_file());
    assert!(admin.join("info/sparse-checkout").is_file());
    fs::remove_dir_all(r.0.join("stale")).unwrap();
    age(&admin);
    let before = fs::read(admin.join("config.worktree")).unwrap();
    let preview = r.run(&["-d", "5", "--dry-run"]);
    assert!(
        preview.status.success(),
        "{}",
        String::from_utf8_lossy(&preview.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&preview.stdout),
        "Would prune registration stale\n"
    );
    assert_eq!(fs::read(admin.join("config.worktree")).unwrap(), before);
    let execute = r.run(&["-d", "5"]);
    assert!(
        execute.status.success(),
        "{}",
        String::from_utf8_lossy(&execute.stderr)
    );
    assert!(!r.exists("stale"));
}

#[test]
fn config_does_not_bypass_staged_or_unique_commit_protection() {
    for unique in [false, true] {
        let r = Repo::new();
        r.stale("safe", false);
        configured_worktree(&r, "keep");
        if unique {
            r.git(&["-C", "keep", "commit", "--allow-empty", "-m", "unique"]);
        } else {
            fs::create_dir_all(r.0.join("keep/src")).unwrap();
            fs::write(r.0.join("keep/src/pending"), "staged only").unwrap();
            r.git(&["-C", "keep", "add", "src/pending"]);
        }
        fs::remove_dir_all(r.0.join("keep")).unwrap();
        age(&r.0.join(".git/worktrees/keep"));
        let out = r.run(&["-d", "5", "--all-or-nothing"]);
        assert!(!out.status.success());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            error.contains(if unique {
                "unique registered"
            } else {
                "staged or unverifiable index"
            }),
            "{error}"
        );
        assert!(r.exists("safe") && r.exists("keep"));
    }
}

#[test]
fn unsupported_or_invalid_config_retains_all_registrations() {
    for config in [
        "[core]\nworktree = ../elsewhere\n",
        "[core]\nbare = true\n",
        "[core]\nsparseCheckout = invalid\n",
        "[include]\npath = ordinary-extra-config\n",
        "[user]\nname = Test\n",
        "[invalid\n",
    ] {
        let r = Repo::new();
        r.stale("safe", false);
        r.stale("keep", false);
        let admin = r.0.join(".git/worktrees/keep");
        fs::write(admin.join("config.worktree"), config).unwrap();
        age(&admin);
        let out = r.run(&["-d", "5", "--all-or-nothing"]);
        assert!(!out.status.success(), "{config}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("config.worktree"),
            "{config}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(r.exists("safe") && r.exists("keep"));
    }
}

#[test]
fn recent_config_and_unknown_info_files_are_retained() {
    for unknown_info in [false, true] {
        let r = Repo::new();
        configured_worktree(&r, "keep");
        fs::remove_dir_all(r.0.join("keep")).unwrap();
        let admin = r.0.join(".git/worktrees/keep");
        age(&admin);
        if unknown_info {
            fs::write(admin.join("info/unknown"), "keep").unwrap();
            age(&admin);
        } else {
            fs::write(admin.join("config.worktree"), "[core]\nbare = false\n").unwrap();
        }
        let out = r.run(&["-d", "5"]);
        assert!(out.status.success());
        assert!(r.exists("keep"));
    }
}

#[cfg(unix)]
#[test]
fn symlink_config_or_sparse_patterns_are_retained() {
    use std::os::unix::fs::symlink;
    for name in ["config.worktree", "info/sparse-checkout", "FETCH_HEAD"] {
        let r = Repo::new();
        r.stale("keep", false);
        let admin = r.0.join(".git/worktrees/keep");
        fs::create_dir_all(admin.join("info")).unwrap();
        let target = r.0.join("ordinary-file");
        fs::write(&target, "").unwrap();
        symlink(&target, admin.join(name)).unwrap();
        let out = r.run(&["-d", "5"]);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("symlink"));
        assert!(r.exists("keep"));
        assert!(target.exists());
    }
}

#[test]
fn split_index_metadata_remains_retained() {
    let r = Repo::new();
    configured_worktree(&r, "keep");
    r.git(&["-C", "keep", "sparse-checkout", "disable"]);
    r.git(&["-C", "keep", "update-index", "--split-index"]);
    let admin = r.0.join(".git/worktrees/keep");
    assert!(fs::read_dir(&admin).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("sharedindex.")
    }));
    fs::remove_dir_all(r.0.join("keep")).unwrap();
    age(&admin);
    let out = r.run(&["-d", "5"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("sharedindex."));
    assert!(r.exists("keep"));
}

#[test]
fn codex_environment_pointer_is_inert_and_case_insensitive() {
    for key in [
        "codex.localenvironmentconfigpath",
        "CoDeX.LocalEnvironmentConfigPath",
    ] {
        let r = Repo::new();
        configured_worktree(&r, "stale");
        let target = r.0.join("environment files/local settings.toml");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        // Not Git config: success demonstrates the pointer is not an include.
        fs::write(&target, "environment metadata, not Git configuration\n").unwrap();
        r.git(&[
            "-C",
            "stale",
            "config",
            "--worktree",
            key,
            target.to_str().unwrap(),
        ]);
        fs::remove_dir_all(r.0.join("stale")).unwrap();
        let admin = r.0.join(".git/worktrees/stale");
        age(&admin);
        let config = fs::read(admin.join("config.worktree")).unwrap();
        let out = r.run(&["-d", "5", "--dry-run"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(fs::read(admin.join("config.worktree")).unwrap(), config);
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "Would prune registration stale\n"
        );
        let out = r.run(&["-d", "5"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!r.exists("stale"));
        assert_eq!(
            fs::read_to_string(&target).unwrap(),
            "environment metadata, not Git configuration\n"
        );
    }
}

#[test]
fn codex_pointer_does_not_allow_other_keys_or_unique_history() {
    for extra in [
        "codex.other",
        "core.worktree",
        "include.path",
        "unique-history",
    ] {
        let r = Repo::new();
        r.stale("safe", false);
        r.git(&["config", "extensions.worktreeConfig", "true"]);
        r.git(&["worktree", "add", "--detach", "keep"]);
        r.git(&[
            "-C",
            "keep",
            "config",
            "--worktree",
            "codex.localEnvironmentConfigPath",
            "nonexistent config with spaces.toml",
        ]);
        if extra == "unique-history" {
            r.git(&["-C", "keep", "commit", "--allow-empty", "-m", "unique"]);
        } else {
            r.git(&["-C", "keep", "config", "--worktree", extra, "unverified"]);
        }
        fs::remove_dir_all(r.0.join("keep")).unwrap();
        age(&r.0.join(".git/worktrees/keep"));
        let out = r.run(&["-d", "5", "--all-or-nothing"]);
        assert!(!out.status.success(), "{extra}");
        assert!(r.exists("safe") && r.exists("keep"));
    }
}

#[test]
fn fetched_commit_is_verified_even_when_not_for_merge() {
    for unique in [false, true] {
        for not_for_merge in [false, true] {
            let r = Repo::new();
            let donor = Repo::new();
            donor.git(&["commit", "--allow-empty", "-m", "unique fetched commit"]);
            r.stale("safe", false);
            r.git(&["worktree", "add", "--detach", "keep"]);
            let remote = if unique { &donor.0 } else { &r.0 };
            r.git(&[
                "-C",
                "keep",
                "fetch",
                "--no-tags",
                remote.to_str().unwrap(),
                "main",
            ]);
            let admin = r.0.join(".git/worktrees/keep");
            let fetch_head = admin.join("FETCH_HEAD");
            let original = fs::read_to_string(&fetch_head).unwrap();
            let record = if not_for_merge {
                original.replacen("\t\t", "\tnot-for-merge\t", 1)
            } else {
                original
            };
            // Duplicate fetch records are ordinary and must not lose protection.
            fs::write(&fetch_head, format!("{record}{record}")).unwrap();
            fs::remove_dir_all(r.0.join("keep")).unwrap();
            age(&admin);
            let out = r.run(&["-d", "5", "--all-or-nothing"]);
            assert_eq!(
                out.status.success(),
                !unique,
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(r.exists("keep"), unique);
            assert_eq!(r.exists("safe"), unique);
            if unique {
                assert!(String::from_utf8_lossy(&out.stderr).contains("HEAD/reflog/FETCH_HEAD"));
            }
        }
    }
}

#[test]
fn empty_fetch_head_is_safe_but_malformed_or_noncommit_records_are_retained() {
    for kind in [
        "empty",
        "malformed",
        "bad-marker",
        "missing-description",
        "tag",
        "tree",
    ] {
        let r = Repo::new();
        r.stale("keep", false);
        let admin = r.0.join(".git/worktrees/keep");
        let head = fs::read_to_string(admin.join("HEAD")).unwrap();
        let oid = head.trim();
        let contents = match kind {
            "empty" => String::new(),
            "malformed" => format!("{oid} no tabs\n"),
            "bad-marker" => format!("{oid}\tother\tbranch main\n"),
            "missing-description" => format!("{oid}\t\t\n"),
            "tag" | "tree" => {
                r.git(&["tag", "-a", "fetched-tag", "-m", "annotated", "HEAD"]);
                let revision = if kind == "tag" {
                    "fetched-tag"
                } else {
                    "HEAD^{tree}"
                };
                let output = Command::new("git")
                    .current_dir(&r.0)
                    .args(["rev-parse", revision])
                    .output()
                    .unwrap();
                assert!(output.status.success());
                format!(
                    "{}\t\tfetched object\n",
                    String::from_utf8(output.stdout).unwrap().trim()
                )
            }
            _ => unreachable!(),
        };
        fs::write(admin.join("FETCH_HEAD"), contents).unwrap();
        age(&admin);
        let out = r.run(&["-d", "5"]);
        assert!(
            out.status.success(),
            "{kind}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(r.exists("keep"), kind != "empty");
    }
}

#[test]
fn codex_thread_metadata_remains_protected() {
    let r = Repo::new();
    r.stale("keep", false);
    let admin = r.0.join(".git/worktrees/keep");
    fs::write(admin.join("codex-thread.json"), "{}").unwrap();
    age(&admin);
    assert!(r.run(&["-d", "5"]).status.success());
    assert!(r.exists("keep"));
}

#[test]
fn default_prune_only_removes_safe_missing_registrations() {
    let r = Repo::new();
    r.stale("safe", false);
    r.stale("unique", true);
    r.stale("recent", false);
    fs::write(r.0.join(".git/worktrees/recent/COMMIT_EDITMSG"), "recent").unwrap();
    r.git(&["worktree", "add", "--detach", "live"]);
    r.git(&["worktree", "add", "--detach", "locked"]);
    r.git(&["worktree", "lock", "locked"]);
    fs::remove_dir_all(r.0.join("locked")).unwrap();
    let unique = fs::read(r.0.join(".git/worktrees/unique/HEAD")).unwrap();
    let preview = r.run(&["-d", "5", "--dry-run"]);
    assert!(
        preview.status.success(),
        "{}",
        String::from_utf8_lossy(&preview.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&preview.stdout),
        "Would prune registration safe\n"
    );
    assert!(String::from_utf8_lossy(&preview.stderr).contains("Retained registration unique"));
    assert!(r.exists("safe"));
    let out = r.run(&["-d", "5"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!r.exists("safe"));
    for name in ["unique", "recent", "live", "locked"] {
        assert!(r.exists(name), "{name}");
    }
    assert_eq!(
        fs::read(r.0.join(".git/worktrees/unique/HEAD")).unwrap(),
        unique
    );
    assert!(r.0.join("live/.git").exists());
    assert!(!fs::read_dir(r.0.join(".git")).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("giclean-prune-recovery-")
    }));
}

#[test]
fn selective_mode_prunes_registration_but_keeps_existing_unregistered_directory() {
    let r = Repo::new();
    r.stale("safe", false);
    r.stale("reappeared", false);
    fs::create_dir(r.0.join("reappeared")).unwrap();
    fs::write(r.0.join("reappeared/keep"), "real files").unwrap();
    let out = r.run(&["-d", "5", "--skip-retained"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!r.exists("safe"));
    assert!(!r.exists("reappeared"));
    assert_eq!(
        fs::read_to_string(r.0.join("reappeared/keep")).unwrap(),
        "real files"
    );
}

#[test]
fn selective_structural_error_still_blocks_everything() {
    let r = Repo::new();
    r.stale("safe", false);
    fs::create_dir(r.0.join(".git/worktrees/broken")).unwrap();
    let out = r.run(&["-d", "5", "--skip-retained"]);
    assert!(!out.status.success());
    assert!(r.exists("safe") && r.exists("broken"));
}

#[test]
fn selective_all_retained_is_successful_noop_and_requires_age() {
    let r = Repo::new();
    r.stale("unique", true);
    let out = r.run(&["-d", "5", "--skip-retained"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("No stale registrations"));
    assert!(r.exists("unique"));
    for args in [
        vec!["--skip-retained"],
        vec!["--skip-retained", "--skip-retained", "-d", "5"],
    ] {
        assert!(!r.run(&args).status.success());
    }
}

#[cfg(unix)]
fn selective_with_change(r: &Repo, list_call: usize, change: &str) -> Output {
    selective_with_change_and_flags(r, list_call, change, &[])
}

#[cfg(unix)]
fn selective_with_change_and_flags(
    r: &Repo,
    list_call: usize,
    change: &str,
    flags: &[&str],
) -> Output {
    use std::os::unix::fs::PermissionsExt;
    let tools = r.0.join("test-tools");
    fs::create_dir(&tools).unwrap();
    let real_git = Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    assert!(real_git.status.success());
    let real_git = String::from_utf8(real_git.stdout).unwrap();
    let wrapper = tools.join("git");
    let script = format!(
        r#"#!/bin/sh
if [ "$1" = worktree ] && [ "$2" = list ]; then
  count=0
  [ ! -f '{root}/list-count' ] || count=$(cat '{root}/list-count')
  count=$((count + 1))
  printf '%s' "$count" > '{root}/list-count'
  if [ "$count" -eq {list_call} ]; then
    {change}
  fi
fi
exec '{real_git}' "$@"
"#,
        root = r.0.display(),
        real_git = real_git.trim()
    );
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let mut paths = vec![tools];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let path = PathBuf::from(std::env::join_paths(paths).unwrap());
    r.run_with_env(
        &[&["-d", "5", "--skip-retained"][..], flags].concat(),
        &[("PATH", &path)],
    )
}

#[cfg(unix)]
#[test]
fn selective_recheck_stops_before_isolation_if_worktree_reappears() {
    let r = Repo::new();
    r.stale("safe", false);
    let out = selective_with_change(
        &r,
        2,
        &format!(
            "mkdir '{0}/safe'; printf keep > '{0}/safe/keep'; printf marker > '{0}/safe/.git'",
            r.0.display()
        ),
    );
    assert!(!out.status.success());
    assert!(r.exists("safe"));
    assert_eq!(fs::read_to_string(r.0.join("safe/keep")).unwrap(), "keep");
}

#[cfg(unix)]
#[test]
fn selective_post_isolation_changes_preserve_recovery_without_rollback() {
    for change in [
        "worktree",
        "registration",
        "metadata",
        "refs",
        "parent",
        "recovery-parent",
    ] {
        let r = Repo::new();
        r.stale("safe", false);
        let root = r.0.display();
        let command = match change {
            "worktree" => format!(
                "mkdir '{root}/safe'; printf keep > '{root}/safe/keep'; printf marker > '{root}/safe/.git'"
            ),
            "registration" => format!(
                "mkdir '{root}/.git/worktrees/safe'; printf new > '{root}/.git/worktrees/safe/keep'"
            ),
            "metadata" => {
                format!(
                    "for d in '{root}/.git'/giclean-prune-recovery-*; do printf new > \"$d/safe/new-metadata\"; done"
                )
            }
            "refs" => format!("cp '{root}/.git/refs/heads/main' '{root}/.git/refs/heads/new-ref'"),
            "parent" => format!(
                "mv '{root}/.git/worktrees' '{root}/.git/worktrees-saved'; mkdir '{root}/.git/worktrees'"
            ),
            "recovery-parent" => format!(
                "for d in '{root}/.git'/giclean-prune-recovery-*; do mv \"$d\" \"$d.saved\"; ln -s \"$d.saved\" \"$d\"; done"
            ),
            _ => unreachable!(),
        };
        let out = selective_with_change(&r, 3, &command);
        assert!(!out.status.success(), "{change}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("recovery metadata"),
            "{change}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let recovery = fs::read_dir(r.0.join(".git"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("giclean-prune-recovery-")
                    && fs::symlink_metadata(p).unwrap().is_dir()
            })
            .unwrap();
        assert!(recovery.join("safe/HEAD").is_file(), "{change}");
        if change == "worktree" {
            assert_eq!(fs::read_to_string(r.0.join("safe/keep")).unwrap(), "keep");
        }
        if change == "registration" {
            assert_eq!(
                fs::read_to_string(r.0.join(".git/worktrees/safe/keep")).unwrap(),
                "new"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn selective_mode_retains_nonordinary_worktree_paths() {
    use std::os::unix::fs::symlink;
    for link in [false, true] {
        let r = Repo::new();
        r.stale("safe", false);
        r.stale("keep", false);
        let target = r.0.join("ordinary-target");
        fs::create_dir(&target).unwrap();
        if link {
            symlink(&target, r.0.join("keep")).unwrap();
        } else {
            fs::write(r.0.join("keep"), "valuable").unwrap();
        }
        let out = r.run(&["-d", "5", "--skip-retained"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(r.exists("keep"));
        assert!(!r.exists("safe"));
        assert!(fs::symlink_metadata(r.0.join("keep")).is_ok());
        assert!(target.exists());
    }
}

#[cfg(unix)]
#[test]
fn selective_late_unregistered_folder_is_never_removed() {
    let r = Repo::new();
    r.stale("safe", false);
    let out = selective_with_change(
        &r,
        3,
        &format!(
            "mkdir '{0}/safe'; printf keep > '{0}/safe/keep'",
            r.0.display()
        ),
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!r.exists("safe"));
    assert_eq!(fs::read_to_string(r.0.join("safe/keep")).unwrap(), "keep");
}

#[cfg(unix)]
#[test]
fn selective_recovery_directory_collision_is_not_overwritten() {
    let r = Repo::new();
    r.stale("safe", false);
    let out = selective_with_change(
        &r,
        2,
        &format!(
            "printf keep > '{0}/.git/giclean-prune-recovery-'\"$PPID\"'-0'",
            r.0.display()
        ),
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let collision = fs::read_dir(r.0.join(".git"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("giclean-prune-recovery-")
        })
        .unwrap();
    assert_eq!(fs::read_to_string(collision).unwrap(), "keep");
    assert!(!r.exists("safe"));
}

const ALLOW_SQUASH: &str = "--allow-squash-history-loss";

impl Repo {
    fn git_result(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(&self.0)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    fn squash_stale(&self, name: &str, partial: bool) -> (String, String) {
        self.git(&["worktree", "add", "--detach", name]);
        fs::write(self.0.join(name).join("one"), "one\n").unwrap();
        self.git(&["-C", name, "add", "one"]);
        self.git(&["-C", name, "commit", "-m", "one"]);
        let ancestor = self.git_result(&["-C", name, "rev-parse", "HEAD"]);
        fs::write(self.0.join(name).join("two"), "two\n").unwrap();
        self.git(&["-C", name, "add", "two"]);
        self.git(&["-C", name, "commit", "-m", "two"]);
        let tip = self.git_result(&["-C", name, "rev-parse", "HEAD"]);
        if partial {
            fs::copy(self.0.join(name).join("one"), self.0.join("one")).unwrap();
            self.git(&["add", "one"]);
        } else {
            self.git(&["merge", "--squash", &tip]);
        }
        self.git(&["commit", "-m", "integrate"]);
        // Remote HEAD is the live authority, not a stale tracking reference.
        self.git(&["init", "--bare", "-b", "main", "origin.git"]);
        self.git(&["remote", "add", "origin", "origin.git"]);
        self.git(&["push", "origin", "main"]);
        fs::remove_dir_all(self.0.join(name)).unwrap();
        age(&self.0.join(".git/worktrees").join(name));
        (tip, ancestor)
    }
}

#[test]
fn explicit_squash_prune_discloses_and_removes_only_registration() {
    for selective in [false, true] {
        let r = Repo::new();
        let (tip, ancestor) = r.squash_stale("squash", false);
        // Later edits must not erase historical proof.
        fs::write(r.0.join("one"), "later\n").unwrap();
        r.git(&["commit", "-am", "later change"]);
        r.git(&["push", "origin", "main"]);
        r.git(&["branch", "keep"]);
        assert!(r.run(&["-d", "5"]).status.success());
        assert!(r.exists("squash"));
        let kept = r.run(&["-d", "5", "--dry-run", "--skip-retained"]);
        assert!(kept.status.success());
        assert!(!String::from_utf8_lossy(&kept.stdout).contains("Would prune"));
        // An existing ordinary directory with no registration marker is not
        // removed by this operation; its unrelated data must survive.
        fs::create_dir(r.0.join("squash")).unwrap();
        fs::write(r.0.join("squash/keep"), "valuable").unwrap();
        let refs = r.git_result(&["show-ref"]);
        let mut preview = vec!["-d", "5", "--dry-run", ALLOW_SQUASH];
        if selective {
            preview.push("--skip-retained");
        }
        let out = r.run(&preview);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("Would prune registration squash") && text.contains("origin/main"));
        assert!(
            text.contains("history may become unreachable (2 commits)"),
            "{text}"
        );
        assert!(text.contains(&tip) && text.contains(&ancestor), "{text}");
        assert!(r.exists("squash"));
        assert_eq!(r.git_result(&["show-ref"]), refs);
        if selective {
            r.stale("unrelated", true);
        }
        let mut execute = vec!["-d", "5", ALLOW_SQUASH];
        if selective {
            execute.push("--skip-retained");
        }
        let out = r.run(&execute);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!r.exists("squash"));
        if selective {
            assert!(r.exists("unrelated"));
        }
        assert_eq!(
            fs::read_to_string(r.0.join("squash/keep")).unwrap(),
            "valuable"
        );
        assert_eq!(r.git_result(&["show-ref"]), refs);
        // Objects are not explicitly removed.
        assert_eq!(r.git_result(&["cat-file", "-t", &tip]), "commit");
        assert_eq!(r.git_result(&["cat-file", "-t", &ancestor]), "commit");
    }
}

#[test]
fn explicit_squash_prune_retains_partial_or_unique_auxiliary_history() {
    for case in ["partial", "orig", "fetch", "reflog"] {
        let r = Repo::new();
        let (tip, _) = r.squash_stale("squash", case == "partial");
        let admin = r.0.join(".git/worktrees/squash");
        if case != "partial" {
            let tree = r.git_result(&["rev-parse", "HEAD^{tree}"]);
            let other = r.git_result(&["commit-tree", &tree, "-p", "HEAD", "-m", "other history"]);
            match case {
                "orig" => fs::write(admin.join("ORIG_HEAD"), format!("{other}\n")).unwrap(),
                "fetch" => fs::write(
                    admin.join("FETCH_HEAD"),
                    format!("{other}\tnot-for-merge\tother\n"),
                )
                .unwrap(),
                _ => {
                    use std::io::Write;
                    let mut log = fs::OpenOptions::new()
                        .append(true)
                        .open(admin.join("logs/HEAD"))
                        .unwrap();
                    writeln!(
                        log,
                        "{tip} {other} Test <test@example.invalid> 946684800 +0000\tother"
                    )
                    .unwrap();
                }
            }
        }
        age(&admin);
        r.stale("safe", false);
        let out = r.run(&["-d", "5", ALLOW_SQUASH, "--all-or-nothing"]);
        assert!(!out.status.success(), "{case}");
        assert!(r.exists("safe") && r.exists("squash"));
        let out = r.run(&["-d", "5", ALLOW_SQUASH]);
        assert!(
            out.status.success(),
            "{case}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!r.exists("safe") && r.exists("squash"));
        let reason = String::from_utf8_lossy(&out.stderr);
        assert!(
            reason.contains(if case == "partial" {
                "no exact squash inclusion"
            } else {
                "outside detached HEAD ancestry"
            }),
            "{case}: {reason}"
        );
    }
}

#[cfg(unix)]
#[test]
fn squash_history_loss_recheck_refuses_changed_registration() {
    let r = Repo::new();
    r.squash_stale("squash", false);
    let out = selective_with_change_and_flags(
        &r,
        2,
        &format!(
            "printf altered > '{}/.git/worktrees/squash/COMMIT_EDITMSG'",
            r.0.display()
        ),
        &[ALLOW_SQUASH],
    );
    assert!(!out.status.success());
    assert!(r.exists("squash"));
}

#[test]
fn explicit_squash_prune_uses_latest_remote_and_preserves_safe_cleanup_on_lookup_failure() {
    let r = Repo::new();
    let (_, ancestor) = r.squash_stale("squash", false);
    let base = r.git_result(&["rev-parse", &format!("{ancestor}^")]);
    // Remote rewound; the local tracking ref still points at the integration.
    r.git(&[
        "--git-dir=origin.git",
        "update-ref",
        "refs/heads/main",
        &base,
    ]);
    let before = r.git_result(&["show-ref"]);
    let out = r.run(&["-d", "5", ALLOW_SQUASH]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no exact squash inclusion"));
    assert!(r.exists("squash"));
    assert_eq!(r.git_result(&["show-ref"]), before);
    assert!(!r.0.join(".git/FETCH_HEAD").exists());
    r.git(&["remote", "set-url", "origin", "not-a-repository"]);
    r.stale("safe", false);
    let out = r.run(&["-d", "5", ALLOW_SQUASH, "--skip-retained"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(r.exists("squash") && !r.exists("safe"));
}

#[test]
fn explicit_squash_prune_still_checks_operation_state_and_index() {
    for case in ["operation", "stage"] {
        let r = Repo::new();
        let (tip, _) = r.squash_stale("squash", false);
        let admin = r.0.join(".git/worktrees/squash");
        if case == "operation" {
            fs::write(admin.join("MERGE_HEAD"), format!("{tip}\n")).unwrap();
        } else {
            let blob = r.git_result(&["rev-parse", &format!("{tip}:one")]);
            r.git(&[
                &format!("--git-dir={}", admin.display()),
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("100644,{blob},staged"),
            ]);
        }
        age(&admin);
        let out = r.run(&["-d", "5", ALLOW_SQUASH]);
        assert!(
            out.status.success(),
            "{case}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(r.exists("squash"));
    }
}

#[cfg(unix)]
#[test]
fn squash_history_loss_recheck_refuses_changed_remote_default() {
    let r = Repo::new();
    let (_, ancestor) = r.squash_stale("squash", false);
    let base = r.git_result(&["rev-parse", &format!("{ancestor}^")]);
    let out = selective_with_change_and_flags(
        &r,
        1,
        &format!(
            "printf '%s\\n' '{base}' > '{}/origin.git/refs/heads/main'",
            r.0.display()
        ),
        &[ALLOW_SQUASH],
    );
    assert!(!out.status.success());
    assert!(r.exists("squash"));
}

#[cfg(unix)]
#[test]
fn force_prune_removes_merge_index_and_only_selected_registration() {
    for bulk in [false, true] {
        let r = Repo::new();
        fs::write(r.0.join("conflict"), "base\n").unwrap();
        r.git(&["add", "conflict"]);
        r.git(&["commit", "-m", "base"]);
        r.git(&["worktree", "add", "--detach", "target"]);
        fs::write(r.0.join("target/conflict"), "PRIVATE_MARKER\n").unwrap();
        r.git(&["-C", "target", "commit", "-am", "topic"]);
        fs::write(r.0.join("conflict"), "main\n").unwrap();
        r.git(&["commit", "-am", "main"]);
        let merge = Command::new("git")
            .current_dir(r.0.join("target"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args(["merge", "main"])
            .output()
            .unwrap();
        assert!(!merge.status.success());
        let admin = r.0.join(".git/worktrees/target");
        assert!(admin.join("MERGE_HEAD").exists());
        fs::write(r.0.join("target/private"), "PRIVATE_MARKER").unwrap();
        r.git(&["-C", "target", "add", "private"]);
        fs::remove_dir_all(r.0.join("target")).unwrap();
        fs::create_dir(r.0.join("target")).unwrap();
        fs::write(r.0.join("target/keep"), "keep").unwrap();
        age(&admin);
        r.stale("other", false);
        let before = r.git_result(&["show-ref"]);
        let preview = r.run(&["-d", "3", "--dry-run"]);
        assert!(preview.status.success());
        let preview = String::from_utf8_lossy(&preview.stderr);
        assert!(
            preview.contains("merge operation present")
                && preview.contains("1 unmerged index paths"),
            "{preview}"
        );
        // Isolate agent discovery from this machine's real Codex state.
        let bin = r.0.join("tools");
        fs::create_dir(&bin).unwrap();
        fs::write(bin.join("ps"), "#!/bin/sh\nexit 1\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(bin.join("ps"), fs::Permissions::from_mode(0o755)).unwrap();
        let mut paths = vec![bin];
        paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
        let mut command = Command::new(env!("CARGO_BIN_EXE_giclean"));
        command
            .current_dir(&r.0)
            .env("HOME", &r.0)
            .env("PATH", std::env::join_paths(paths).unwrap())
            .env_remove("CODEX_HOME")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        let mut args = vec!["wt", "prune", "-d", "3", "--force"];
        if !bulk {
            args.push("target");
        }
        // Use a fresh command for preview so the execution is noninteractive.
        let output = cli(
            &r,
            &args
                .iter()
                .copied()
                .chain(["--dry-run"])
                .collect::<Vec<_>>(),
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(r.exists("target") && r.exists("other"));
        let output = command.args(args).output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{} {}",
            text,
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!text.contains("PRIVATE_MARKER"));
        assert!(text.contains("registration metadata only"), "{text}");
        assert!(!r.exists("target"));
        assert_eq!(r.exists("other"), !bulk);
        assert_eq!(r.git_result(&["show-ref"]), before);
        assert_eq!(fs::read_to_string(r.0.join("target/keep")).unwrap(), "keep");
    }
}

#[test]
fn force_prune_bulk_keeps_recent_and_stops_on_corrupt_index() {
    let r = Repo::new();
    r.stale("safe", false);
    r.stale("recent", false);
    fs::write(r.0.join(".git/worktrees/recent/COMMIT_EDITMSG"), "new").unwrap();
    let output = r.run(&["-d", "3", "--force", "--dry-run", "--format", "json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("\"reason_code\":\"waiting_period\"")
            && text.contains("\"outcome\":\"skipped\""),
        "{text}"
    );
    r.stale("corrupt", false);
    let admin = r.0.join(".git/worktrees/corrupt");
    fs::write(admin.join("index"), "broken index").unwrap();
    age(&admin);
    let output = r.run(&["-d", "3", "--force", "--format", "json"]);
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("\"success\":false")
            && text.contains("\"reason_code\":\"inspection_failed\""),
        "{text}"
    );
    assert!(r.exists("safe") && r.exists("recent") && r.exists("corrupt"));
}

#[test]
fn force_prune_keeps_live_locked_recent_and_unverifiable_registrations() {
    let r = Repo::new();
    r.git(&["worktree", "add", "--detach", "live"]);
    r.git(&["worktree", "add", "--detach", "locked"]);
    r.git(&["worktree", "lock", "locked"]);
    fs::remove_dir_all(r.0.join("locked")).unwrap();
    r.stale("recent", false);
    fs::write(r.0.join(".git/worktrees/recent/COMMIT_EDITMSG"), "new").unwrap();
    r.stale("unverifiable", false);
    fs::remove_file(r.0.join(".git/worktrees/unverifiable/index")).unwrap();
    for name in ["live", "locked", "recent", "unverifiable", "../recent"] {
        let output = r.run(&["-d", "3", "--dry-run", "--force", name]);
        assert!(
            !output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
    for name in ["live", "locked", "recent", "unverifiable"] {
        assert!(r.exists(name));
    }
}

#[test]
fn combined_cleanup_requires_explicit_history_loss_permission() {
    let r = Repo::new();
    let (tip, _) = r.squash_stale("squash", false);
    let refs = r.git_result(&["show-ref"]);
    let output = cli(&r, &["wt", "-d", "3"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(r.exists("squash"));
    let output = cli(&r, &["wt", "-d", "3", ALLOW_SQUASH]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!r.exists("squash"));
    assert!(String::from_utf8_lossy(&output.stdout).contains(&tip));
    assert_eq!(r.git_result(&["show-ref"]), refs);
}

#[test]
fn mismatched_common_directory_blocks_registration_cleanup() {
    let repo = Repo::new();
    let donor = Repo::new();
    repo.stale("safe", false);
    repo.stale("mismatch", false);
    let admin = repo.0.join(".git/worktrees/mismatch");
    fs::write(
        admin.join("commondir"),
        format!("{}\n", donor.0.join(".git").display()),
    )
    .unwrap();
    age(&admin);
    let output = repo.run(&["-d", "3"]);
    assert!(!output.status.success());
    assert!(repo.exists("safe") && repo.exists("mismatch"));
}

#[test]
fn registration_only_json_uses_same_report_and_never_deletes_in_preview() {
    let repo = Repo::new();
    repo.stale("safe", false);
    repo.stale("unique", true);
    let output = repo.run(&["-d", "3", "--dry-run", "--format", "json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.starts_with('{') && report.trim_end().ends_with('}'));
    assert!(
        report.contains("\"command\":\"wt prune\"") && report.contains("\"kind\":\"registration\"")
    );
    assert!(
        report.contains("\"outcome\":\"candidate\"") && report.contains("\"outcome\":\"skipped\"")
    );
    assert!(repo.exists("safe") && repo.exists("unique"));
}
