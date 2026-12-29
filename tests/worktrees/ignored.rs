use super::*;

fn fixture() -> (Repo, PathBuf) {
    let repo = Repo::wt();
    let (tip, merged, tree) = repo.topic("topic", Some("ff"));
    repo.pr(&tip, "topic", &merged, old_time());
    fs::write(repo.work.join(".git/info/exclude"), "cache/\n").unwrap();
    fs::create_dir_all(tree.join("cache/generated")).unwrap();
    fs::write(tree.join("cache/generated/output"), "regenerable").unwrap();
    repo.age_tree(&tree);
    (repo, tree)
}

#[test]
fn explicit_ignored_paths_preview_then_delete_without_force() {
    let (repo, tree) = fixture();
    let output = checked(repo.wt_cli().args(["wt", "--existing-only", "-d", "3"]));
    assert!(!text(&output.stdout).contains("deleted"));
    assert!(tree.exists());
    let args = [
        "wt",
        "--existing-only",
        "-d",
        "3",
        "--allow-ignored",
        "cache/generated",
    ];
    let output = checked(repo.wt_cli().args(args).arg("--dry-run"));
    assert!(text(&output.stdout).contains("candidate"));
    assert!(tree.exists());
    repo.git_wrapper("for arg do if [ \"$arg\" = --force ]; then exit 99; fi; done");
    let output = checked(repo.wt_cli().args(args));
    assert!(text(&output.stdout).contains("deleted"));
    assert!(!tree.exists());
    assert!(repo.exists("topic"));
}

#[test]
fn explicit_ignored_paths_preserve_other_safety_checks() {
    for case in [
        "sibling",
        "untracked",
        "dirty",
        "nested",
        "git-alias",
        "bare",
        "empty-sibling",
        "locked",
        "recent",
        "codex",
    ] {
        let (repo, tree) = fixture();
        match case {
            "sibling" => fs::write(tree.join("cache/personal"), "keep").unwrap(),
            "untracked" => fs::write(tree.join("personal"), "keep").unwrap(),
            "dirty" => fs::write(tree.join("topic"), "changed").unwrap(),
            "nested" => {
                fs::create_dir(tree.join("cache/generated/.git")).unwrap();
            }
            "git-alias" => {
                fs::create_dir(tree.join("cache/generated/.GiT")).unwrap();
            }
            "bare" => {
                fs::write(tree.join("cache/generated/HEAD"), "ref: refs/heads/main").unwrap();
                fs::create_dir(tree.join("cache/generated/objects")).unwrap();
                fs::create_dir(tree.join("cache/generated/refs")).unwrap();
            }
            "empty-sibling" => {
                fs::create_dir(tree.join("cache/personal")).unwrap();
            }
            "locked" => {
                repo.git(&["worktree", "lock", tree.to_str().unwrap()]);
            }
            "recent" => {}
            "codex" => {
                fs::create_dir(repo.root.join("codex-present")).unwrap();
            }
            _ => unreachable!(),
        }
        repo.age_tree(&tree);
        if case == "recent" {
            set_time(&tree.join("cache/generated/output"), SystemTime::now());
        }
        let mut command = repo.wt_cli();
        if case == "codex" {
            command.env("CODEX_HOME", repo.root.join("codex-present"));
        }
        let output = checked(command.args([
            "wt",
            "--existing-only",
            "-h",
            "1",
            "--allow-ignored",
            "cache/generated",
        ]));
        assert!(!text(&output.stdout).contains("deleted"), "{case}");
        assert!(tree.exists(), "{case}");
    }
}

#[test]
fn explicit_ignored_paths_recheck_new_unapproved_files() {
    let (repo, tree) = fixture();
    fs::write(
        repo.root.join("gh-action"),
        format!(
            "printf keep > {}/cache/personal\ntouch -t 202001010000 {}/cache/personal {}/cache",
            quote(&tree),
            quote(&tree),
            quote(&tree)
        ),
    )
    .unwrap();
    let output = checked(repo.wt_cli().args([
        "wt",
        "--existing-only",
        "-d",
        "3",
        "--allow-ignored",
        "cache/generated",
    ]));
    assert!(!text(&output.stdout).contains("deleted"));
    assert!(tree.join("cache/personal").exists());
}

#[test]
fn explicit_ignored_paths_reject_unsafe_arguments() {
    let repo = Repo::wt();
    for value in [
        "/tmp",
        ".",
        "..",
        "cache/../x",
        "./cache",
        ".git",
        "cache/.git",
    ] {
        assert!(
            !repo
                .wt_cli()
                .args(["wt", "--existing-only", "-d", "3", "--allow-ignored", value])
                .output()
                .unwrap()
                .status
                .success(),
            "{value}"
        );
    }
}

fn policy(repo: &Repo, text: &str) -> PathBuf {
    let path = repo.root.join("config.toml");
    fs::write(&path, text).unwrap();
    path
}

fn copy_fixture() -> (Repo, PathBuf, PathBuf) {
    let (repo, tree) = fixture();
    fs::write(repo.work.join(".git/info/exclude"), "cache/\n.env\n").unwrap();
    fs::write(repo.work.join(".env"), b"dummy-value\0\n").unwrap();
    fs::write(tree.join(".env"), b"dummy-value\0\n").unwrap();
    repo.age_tree(&tree);
    let file = policy(
        &repo,
        "[ignored]\nregenerable = [\"cache/generated\"]\nsame-as-main = [\".env\"]\n",
    );
    (repo, tree, file)
}

#[test]
fn policy_is_explicit_and_only_regenerable_paths_need_no_copy() {
    let (repo, tree) = fixture();
    let file = policy(&repo, "[ignored]\nregenerable = [\"cache/generated\"]\n");
    assert!(
        checked(repo.wt_cli().args(["wt", "-d", "3", "--dry-run"]))
            .stdout
            .is_empty()
    );
    let preview = checked(repo.wt_cli().arg("--config").arg(&file).args([
        "wt",
        "-d",
        "3",
        "--dry-run",
        "--explain",
    ]));
    let out = text(&preview.stdout);
    assert!(out.contains("candidate:"), "{out}");
    assert!(out.contains("same_as_main=0"), "{out}");
    let result = checked(repo.wt_cli().arg("--config").arg(&file).args([
        "wt",
        "--existing-only",
        "-d",
        "3",
    ]));
    assert!(text(&result.stdout).contains("deleted"));
    assert!(!tree.exists());
}

#[test]
fn policy_identical_copy_and_cli_allowance_preserve_primary_file() {
    let (repo, tree, file) = copy_fixture();
    // CLI regenerable entries are additive. A same-as-main entry stays strict.
    fs::write(&file, "[ignored]\nsame-as-main = [\".env\"]\n").unwrap();
    let mut args = repo.wt_cli();
    args.arg("--config")
        .arg(&file)
        .args(["wt", "--existing-only", "-d", "3"])
        .args([
            "--allow-ignored",
            "cache/generated",
            "--dry-run",
            "--explain",
        ]);
    let preview = checked(&mut args);
    let out = text(&preview.stdout);
    assert!(out.contains("candidate:"), "{out}");
    assert!(out.contains("same_as_main=1"), "{out}");
    assert!(!out.contains("dummy-value"), "{out}");
    let result = checked(
        repo.wt_cli()
            .arg("--config")
            .arg(&file)
            .args(["wt", "--existing-only", "-d", "3"])
            .args(["--allow-ignored", "cache/generated"]),
    );
    assert!(text(&result.stdout).contains("deleted"));
    assert!(!tree.exists());
    assert_eq!(
        fs::read(repo.work.join(".env")).unwrap(),
        b"dummy-value\0\n"
    );
    assert!(repo.exists("topic"));
}

#[test]
fn policy_retains_mismatched_missing_nonregular_and_unapproved_files() {
    for (case, reason) in [
        ("different", "different_from_main"),
        ("missing", "main_missing"),
        ("directory", "not_regular"),
        ("mixed", "not_allowed"),
        ("no_default", "not_allowed"),
        ("dirty", "local changes"),
        ("untracked", "local changes"),
        ("nested", "nested_repository"),
    ] {
        let (repo, tree, file) = copy_fixture();
        match case {
            "different" => fs::write(tree.join(".env"), b"other-value\0\n").unwrap(),
            "missing" => fs::remove_file(repo.work.join(".env")).unwrap(),
            "directory" => {
                fs::remove_file(repo.work.join(".env")).unwrap();
                fs::create_dir(repo.work.join(".env")).unwrap();
            }
            "mixed" => fs::write(tree.join("cache/personal"), "private-dummy").unwrap(),
            "no_default" => {
                fs::write(&file, "[ignored]\nregenerable = [\"cache/generated\"]\n").unwrap()
            }
            "dirty" => fs::write(tree.join("topic"), "changed").unwrap(),
            "untracked" => fs::write(tree.join("new"), "private-dummy").unwrap(),
            "nested" => fs::create_dir(tree.join("cache/generated/.git")).unwrap(),
            _ => unreachable!(),
        }
        repo.age_tree(&tree);
        let mut command = repo.wt_cli();
        command
            .arg("--config")
            .arg(&file)
            .args(["wt", "--existing-only", "-d", "3"])
            .arg("--explain");
        if case != "no_default" {
            command.args(["--allow-ignored", ".env"]);
        }
        let output = checked(&mut command);
        let out = text(&output.stdout);
        assert!(tree.exists(), "{case}: {out}");
        assert!(out.contains(reason), "{case}: {out}");
        assert!(
            !out.contains("dummy-value")
                && !out.contains("other-value")
                && !out.contains("private-dummy"),
            "{out}"
        );
    }
}

#[test]
fn policy_rechecks_either_copy_after_remote_lookup_even_with_old_mtime() {
    for change_main in [false, true] {
        let (repo, tree, file) = copy_fixture();
        let changed = if change_main { &repo.work } else { &tree };
        fs::write(
            repo.root.join("gh-action"),
            format!(
                "printf 'other-value' > {}/.env\ntouch -t 202001010000 {}/.env",
                quote(changed),
                quote(changed)
            ),
        )
        .unwrap();
        let output = checked(
            repo.wt_cli()
                .arg("--config")
                .arg(&file)
                .args(["wt", "--existing-only", "-d", "3"])
                .arg("--explain"),
        );
        assert!(tree.exists());
        assert!(text(&output.stdout).contains("different_from_main"));
    }
}

#[cfg(unix)]
#[test]
fn same_as_main_refuses_symlink_paths_and_unreadable_copy() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    for side in ["candidate", "main", "main-parent", "unreadable"] {
        let (repo, tree, file) = copy_fixture();
        let reason = if side == "main-parent" {
            fs::create_dir_all(tree.join("cache/settings")).unwrap();
            fs::write(tree.join("cache/settings/local"), b"dummy").unwrap();
            fs::create_dir(repo.work.join("external")).unwrap();
            fs::write(repo.work.join("external/local"), b"dummy").unwrap();
            fs::create_dir(repo.work.join("cache")).unwrap();
            symlink(repo.work.join("external"), repo.work.join("cache/settings")).unwrap();
            fs::write(&file, "[ignored]\nregenerable = [\"cache/generated\"]\nsame-as-main = [\".env\", \"cache/settings/local\"]\n").unwrap();
            "symlink"
        } else if side == "unreadable" {
            fs::set_permissions(repo.work.join(".env"), fs::Permissions::from_mode(0o000)).unwrap();
            if fs::File::open(repo.work.join(".env")).is_ok() {
                // Privileged test environments cannot exercise this failure.
                continue;
            }
            "unreadable"
        } else {
            let base = if side == "main" { &repo.work } else { &tree };
            fs::rename(base.join(".env"), repo.root.join("other")).unwrap();
            symlink(repo.root.join("other"), base.join(".env")).unwrap();
            "symlink"
        };
        repo.age_tree(&tree);
        let output = checked(
            repo.wt_cli()
                .arg("--config")
                .arg(&file)
                .args(["wt", "--existing-only", "-d", "3"])
                .arg("--explain"),
        );
        let out = text(&output.stdout);
        assert!(tree.exists(), "{side}: {out}");
        assert!(out.contains(reason), "{side}: {out}");
    }
}

#[test]
fn malformed_or_missing_policy_fails_before_deletion() {
    let (repo, tree) = fixture();
    for content in [
        "[ignored]\nregenerable=[\"../cache\"]",
        "[ignored]\nsame-as-main=[\"cache/.git\"]",
        "[ignored]\nunknown=[\"cache\"]",
        "[ignored]\nregenerable=",
        "[ignored]\nsame-as-main=[\"/tmp/x\"]",
    ] {
        let file = policy(&repo, content);
        let output = repo
            .wt_cli()
            .arg("--config")
            .arg(&file)
            .args(["wt", "--existing-only", "-d", "3"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{content}");
        assert!(tree.exists());
    }
    let output = repo
        .wt_cli()
        .arg("--config")
        .arg(repo.root.join("missing.toml"))
        .args(["wt", "--existing-only", "-d", "3"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(tree.exists());
}

#[test]
fn policy_rechecks_copy_after_final_agent_observation() {
    let (repo, tree, file) = copy_fixture();
    // The merge lookup occurs after initial local inspection. Observe a clear
    // agent census, but change the primary copy during that final observation.
    let home = repo.root.join("codex-present");
    fs::create_dir(&home).unwrap();
    executable(
        &repo.root.join("bin/ps"),
        &format!(
            r#"#!/bin/sh
set -eu
if [ -s "$TEST_GH_ROOT/gh-calls" ]; then printf 'changed' > {}/.env; fi
printf '2 ps\n'
"#,
            quote(&repo.work)
        ),
    );
    let output = checked(
        repo.wt_cli()
            .env("CODEX_HOME", &home)
            .arg("--config")
            .arg(&file)
            .args(["wt", "--existing-only", "-d", "3"])
            .arg("--explain"),
    );
    let out = text(&output.stdout);
    assert!(tree.exists(), "{out}");
    assert!(out.contains("different_from_main"), "{out}");
    assert_eq!(fs::read(repo.work.join(".env")).unwrap(), b"changed");
}

#[test]
fn policy_and_standard_config_compose_without_implicit_permissions() {
    let (repo, tree, _) = copy_fixture();
    let file = policy(
        &repo,
        "wt-days=3\n[ignored]\nregenerable = [\"cache/generated\"]\nsame-as-main = [\".env\"]\n",
    );
    let preview =
        checked(
            repo.wt_cli()
                .arg("--config")
                .arg(&file)
                .args(["wt", "--dry-run", "--explain"]),
        );
    assert!(text(&preview.stdout).contains("candidate:"));
    assert!(tree.exists());
}

#[test]
fn user_policy_applies_automatically_and_can_be_overridden_or_disabled() {
    let (repo, tree, _) = copy_fixture();
    let dir = repo.root.join(".config/giclean");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("config.toml"),
        "wt-days=3\n[ignored]\nregenerable = [\"cache/generated\"]\nsame-as-main = [\".env\"]\n",
    )
    .unwrap();
    let preview = checked(repo.wt_cli().args(["wt", "--dry-run", "--explain"]));
    assert!(text(&preview.stdout).contains("candidate:"));
    assert!(text(&preview.stdout).contains("same_as_main=1"));
    for flag in ["--no-ignored-policy", "--no-config", "--config"] {
        let mut command = repo.wt_cli();
        match flag {
            "--config" => {
                command.arg(flag).arg(policy(
                    &repo,
                    "[ignored]\nregenerable = [\"cache/generated\"]\n",
                ));
            }
            "--no-config" => {
                command.arg(flag);
            }
            _ => {}
        }
        command.args(["wt", "-d", "3", "--dry-run", "--explain"]);
        if flag == "--no-ignored-policy" {
            command.arg(flag);
        }
        let preview = checked(&mut command);
        assert!(text(&preview.stdout).contains("local changes"));
        assert!(!text(&preview.stdout).contains("candidate:"));
    }
    let result = checked(repo.wt_cli().args(["wt", "--existing-only", "-d", "3"]));
    assert!(text(&result.stdout).contains("deleted"));
    assert!(!tree.exists());
    assert_eq!(
        fs::read(repo.work.join(".env")).unwrap(),
        b"dummy-value\0\n"
    );
}

#[test]
fn xdg_policy_overrides_home_and_never_discovers_repository_policy() {
    let (repo, tree, _) = copy_fixture();
    let home = repo.root.join(".config/giclean");
    let xdg = repo.root.join("custom-config");
    let untrusted = repo.work.join(".config/giclean");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(xdg.join("giclean")).unwrap();
    fs::create_dir_all(&untrusted).unwrap();
    fs::write(
        home.join("config.toml"),
        "[ignored]\nregenerable = [\"cache/generated\"]\nsame-as-main = [\".env\"]\n",
    )
    .unwrap();
    fs::write(
        untrusted.join("config.toml"),
        "[ignored]\nregenerable = [\"cache/generated\"]\nsame-as-main = [\".env\"]\n",
    )
    .unwrap();
    fs::write(
        xdg.join("giclean/config.toml"),
        "[ignored]\nregenerable = [\"cache/generated\"]\n",
    )
    .unwrap();
    let preview = checked(repo.wt_cli().env("XDG_CONFIG_HOME", &xdg).args([
        "wt",
        "-d",
        "3",
        "--dry-run",
        "--explain",
    ]));
    assert!(!text(&preview.stdout).contains("candidate:"));
    fs::remove_file(home.join("config.toml")).unwrap();
    let preview = checked(repo.wt_cli().env("XDG_CONFIG_HOME", ".config").args([
        "wt",
        "-d",
        "3",
        "--dry-run",
        "--explain",
    ]));
    assert!(!text(&preview.stdout).contains("candidate:"));
    assert!(tree.exists());
}

#[test]
fn malformed_default_config_fails_closed_and_help_remains_available() {
    let (repo, tree, _) = copy_fixture();
    let dir = repo.root.join(".config/giclean");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("config.toml"), "[ignored]\nunknown=[\"cache\"]\n").unwrap();
    let output = repo
        .wt_cli()
        .args(["wt", "--existing-only", "-d", "3"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(tree.exists());
    checked(repo.wt_cli().args(["wt", "--help"]));
    let explicit = policy(
        &repo,
        "[ignored]\nregenerable = [\"cache/generated\"]\nsame-as-main = [\".env\"]\n",
    );
    let preview =
        checked(
            repo.wt_cli()
                .arg("--config")
                .arg(explicit)
                .args(["wt", "-d", "3", "--dry-run"]),
        );
    assert!(text(&preview.stdout).contains("candidate:"));
    fs::write(
        dir.join("config.toml"),
        "[ignored]\nregenerable = [\"cache/generated\"]\nsame-as-main = [\".env\"]\n",
    )
    .unwrap();
    checked(
        repo.wt_cli()
            .args(["batch", "wt", "-d", "3"])
            .arg(&repo.work),
    );
    assert!(
        tree.exists(),
        "batch must not apply ignored-file permissions implicitly"
    );
}

#[test]
fn batch_ignored_policy_without_config_keeps_explicit_permissions() {
    let (repo, tree) = fixture();
    let args = [
        "--no-config",
        "batch",
        "wt",
        "-d",
        "3",
        "--use-ignored-policy",
    ];
    let preview = checked(repo.wt_cli().args(args).arg("--dry-run").arg(&repo.work));
    assert!(!text(&preview.stdout).contains("candidate:"));
    assert!(tree.exists());
    let preview = checked(
        repo.wt_cli()
            .args(args)
            .args(["--allow-ignored", "cache/generated", "--dry-run"])
            .arg(&repo.work),
    );
    assert!(text(&preview.stdout).contains("candidate:"));
    assert!(tree.exists());
    checked(
        repo.wt_cli()
            .args(args)
            .args(["--allow-ignored", "cache/generated"])
            .arg(&repo.work),
    );
    assert!(!tree.exists());
}

#[test]
fn batch_ignored_policy_requires_opt_in_and_preserves_same_as_main() {
    for identical in [true, false] {
        let (repo, tree, config) = copy_fixture();
        if !identical {
            fs::write(tree.join(".env"), "different").unwrap();
            repo.age_tree(&tree);
        }
        checked(
            repo.wt_cli()
                .arg("--config")
                .arg(&config)
                .args(["batch", "wt", "-d", "3"])
                .arg(&repo.work),
        );
        assert!(tree.exists());
        let preview = checked(
            repo.wt_cli()
                .arg("--config")
                .arg(&config)
                .args([
                    "batch",
                    "wt",
                    "-d",
                    "3",
                    "--use-ignored-policy",
                    "--allow-ignored",
                    ".env",
                    "--dry-run",
                ])
                .arg(&repo.work),
        );
        assert_eq!(text(&preview.stdout).contains("candidate:"), identical);
        assert!(tree.exists());
        checked(
            repo.wt_cli()
                .arg("--config")
                .arg(&config)
                .args([
                    "batch",
                    "wt",
                    "-d",
                    "3",
                    "--use-ignored-policy",
                    "--allow-ignored",
                    ".env",
                ])
                .arg(&repo.work),
        );
        assert_eq!(tree.exists(), !identical);
        assert_eq!(
            fs::read(repo.work.join(".env")).unwrap(),
            b"dummy-value\0\n"
        );
    }
}

fn repository_ignore_fixture() -> (Repo, PathBuf, PathBuf) {
    let repo = Repo::wt();
    fs::write(
        repo.work.join(".gitignore"),
        "cache/\n*.tmp\n!.env.tmp\n.env\n",
    )
    .unwrap();
    fs::create_dir(repo.work.join("app")).unwrap();
    fs::write(
        repo.work.join("app/.gitignore"),
        "*.generated\n!keep.generated\n",
    )
    .unwrap();
    repo.git(&["add", "--", ".gitignore", "app/.gitignore"]);
    repo.git(&["commit", "-m", "ignore rules"]);
    let (tip, merged, tree) = repo.topic("topic", Some("ff"));
    repo.pr(&tip, "topic", &merged, old_time());
    fs::write(repo.work.join(".git/info/exclude"), "local/\n").unwrap();
    fs::create_dir_all(tree.join("cache/generated")).unwrap();
    fs::write(tree.join("cache/generated/output"), "generated").unwrap();
    fs::write(tree.join("app/output.generated"), "generated").unwrap();
    fs::write(tree.join(".env"), "same").unwrap();
    fs::write(repo.work.join(".env"), "same").unwrap();
    fs::create_dir(tree.join("local")).unwrap();
    fs::write(tree.join("local/generated"), "explicit").unwrap();
    repo.age_tree(&tree);
    let config = policy(
        &repo,
        &format!(
            "[ignored]\nregenerable = ['local']\n[repositories.{:?}.ignored]\nuse-gitignore = true\nsame-as-main = ['.env']\nexclude = ['cache/secret', '.env.production']\n",
            repo.work
        ),
    );
    (repo, tree, config)
}

#[test]
fn repository_ignored_policy_applies_to_all_worktrees_and_batch_only_on_opt_in() {
    let (repo, tree, config) = repository_ignore_fixture();
    let (tip, merged, launch) = repo.topic("launch", Some("ff"));
    repo.pr(&tip, "launch", &merged, old_time());
    let args = ["wt", "--existing-only", "-d", "3", "--dry-run", "--explain"];
    let preview = checked(
        repo.wt_cli()
            .arg("--config")
            .arg(&config)
            .args(args)
            .current_dir(&launch),
    );
    assert!(text(&preview.stdout).contains("gitignore="));
    assert!(text(&preview.stdout).contains("candidate:"));
    let batch = |opt_in: bool, dry: bool| {
        let mut cmd = repo.wt_cli();
        cmd.arg("--config")
            .arg(&config)
            .args(["batch", "wt", "--existing-only", "-d", "3", "--explain"])
            .args(opt_in.then_some("--use-ignored-policy"))
            .args(dry.then_some("--dry-run"))
            .arg(&repo.work)
            .current_dir(&launch);
        checked(&mut cmd)
    };
    assert!(!text(&batch(false, true).stdout).contains("candidate:"));
    assert!(text(&batch(true, true).stdout).contains("candidate:"));
    assert!(tree.exists());
    assert!(text(&batch(true, false).stdout).contains("deleted"));
    assert!(!tree.exists());
    assert!(launch.exists());
}

#[test]
fn repository_gitignore_automation_retains_exclusions_and_other_local_files() {
    let (repo, tree, config) = repository_ignore_fixture();
    let preview = || {
        checked(repo.wt_cli().arg("--config").arg(&config).args([
            "wt",
            "--existing-only",
            "-d",
            "3",
            "--dry-run",
            "--explain",
        ]))
    };
    for (path, reason) in [
        ("cache/secret", "excluded_from_gitignore"),
        ("app/keep.generated", "local changes"),
        (".env.tmp", "local changes"),
    ] {
        fs::write(tree.join(path), "keep").unwrap();
        repo.age_tree(&tree);
        let result = preview();
        assert!(!text(&result.stdout).contains("candidate:"));
        assert!(
            text(&result.stdout).contains(reason),
            "{}",
            text(&result.stdout)
        );
        fs::remove_file(tree.join(path)).unwrap();
    }
    fs::write(tree.join(".env"), "different").unwrap();
    repo.age_tree(&tree);
    assert!(text(&preview().stdout).contains("different_from_main"));
    fs::write(tree.join(".env"), "same").unwrap();
    fs::write(repo.work.join(".git/info/exclude"), "local/\nprivate\n").unwrap();
    fs::write(tree.join("private"), "keep").unwrap();
    repo.age_tree(&tree);
    assert!(text(&preview().stdout).contains("not_allowed"));
    fs::remove_file(tree.join("private")).unwrap();
    repo.age_tree(&tree);
    assert!(text(&preview().stdout).contains("candidate:"));
    let original = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        original.replace(repo.work.to_str().unwrap(), repo.root.to_str().unwrap()),
    )
    .unwrap();
    assert!(!text(&preview().stdout).contains("candidate:"));
    fs::write(&config, &original).unwrap();
    // A subsequent worktree sees the new tracked ignore rule without a config edit.
    fs::write(
        repo.work.join(".gitignore"),
        "cache/\n*.tmp\n!.env.tmp\n.env\nnew-output\n",
    )
    .unwrap();
    repo.git(&["add", "--", ".gitignore"]);
    repo.git(&["commit", "-m", "new ignored output"]);
    let (tip, merged, later) = repo.topic("later", Some("ff"));
    repo.pr(&tip, "later", &merged, old_time());
    fs::write(later.join("new-output"), "generated").unwrap();
    repo.age_tree(&later);
    let result = preview();
    assert!(text(&result.stdout).contains(&format!("candidate: {}", later.display())));
    // Disabling the repository opt-in does not discard explicit global rules.
    let text = fs::read_to_string(&config)
        .unwrap()
        .replace("use-gitignore = true", "use-gitignore = false");
    fs::write(&config, text).unwrap();
    assert!(!super::text(&preview().stdout).contains("candidate:"));
    assert!(tree.exists());
}

#[test]
fn repository_gitignore_rechecks_new_excluded_content_after_agent_observation() {
    let (repo, tree, config) = repository_ignore_fixture();
    let home = repo.root.join("codex-present");
    fs::create_dir(&home).unwrap();
    executable(
        &repo.root.join("bin/ps"),
        &format!(
            "#!/bin/sh\nset -eu\nif [ -s \"$TEST_GH_ROOT/gh-calls\" ]; then printf keep > {}/cache/secret; fi\nprintf '2 ps\\n'\n",
            quote(&tree)
        ),
    );
    let result = checked(
        repo.wt_cli()
            .env("CODEX_HOME", home)
            .arg("--config")
            .arg(&config)
            .args(["wt", "--existing-only", "-d", "3", "--explain"]),
    );
    assert!(tree.exists());
    assert!(
        text(&result.stdout).contains("excluded_from_gitignore"),
        "{}",
        text(&result.stdout)
    );
}
