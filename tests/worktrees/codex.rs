use super::*;

fn assert_unknown(output: &Output, tree: &Path, detail: &str, outcome: &str) {
    assert_success(output);
    let document = json_support::parse(&output.stdout);
    let decision = document
        .get("decisions")
        .array()
        .iter()
        .find(|entry| entry.get("target").get("path").string() == tree.to_str().unwrap())
        .unwrap();
    assert_eq!(decision.get("reason_code").string(), "agent_unknown");
    assert_eq!(decision.get("eligibility").string(), "unknown");
    assert_eq!(decision.get("detail").string(), detail);
    let execution = document
        .get("executions")
        .array()
        .iter()
        .find(|entry| entry.get("target").get("path").string() == tree.to_str().unwrap())
        .unwrap();
    assert_eq!(execution.get("outcome").string(), outcome);
    assert!(tree.exists());
}

#[test]
fn codex_home_keeps_every_tree_without_interpreting_session_contents_or_age() {
    let repo = Repo::wt();
    let (_, _, first) = repo.topic("a", Some("merge"));
    let (_, _, second) = repo.topic("b", None);
    let home = repo.root.join(".codex");
    fs::create_dir_all(home.join("sessions")).unwrap();
    // Metadata-only synthetic subsets of the public 0.167.2 ThreadStatus
    // format, plus history/unsupported/corrupt inputs. No real sessions.
    let fixtures: &[(&str, &[u8])] = &[
        ("empty", b""),
        (
            "active.json",
            br#"{"status":{"type":"active","activeFlags":[]}}"#,
        ),
        ("idle.json", br#"{"status":{"type":"idle"}}"#),
        (
            "approval.json",
            br#"{"status":{"type":"active","activeFlags":["waitingOnApproval"]}}"#,
        ),
        (
            "input.json",
            br#"{"status":{"type":"active","activeFlags":["waitingOnUserInput"]}}"#,
        ),
        (
            "archived.jsonl",
            br#"{"type":"session_meta","payload":{"cwd":"/elsewhere","cli_version":"0.50.0"}}"#,
        ),
        (
            "future.jsonl",
            br#"{"type":"future","payload":{"cli_version":"99.0.0"}}"#,
        ),
        ("partial.jsonl", b"{\"type\":"),
        ("compressed.jsonl.zst", b"\x28\xb5\x2f\xfd\x00"),
        ("private-marker", b"SYNTHETIC_DO_NOT_OUTPUT"),
    ];
    for (name, contents) in fixtures {
        let fixture = home.join("sessions").join(name);
        fs::write(&fixture, contents).unwrap();
        age_directory(&home);
        let modified = fs::metadata(&fixture).unwrap().modified().unwrap();
        for dry in [true, false] {
            let mut command = repo.wt_cli();
            command
                .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
                .args(dry.then_some("--dry-run"));
            let output = command.output().unwrap();
            for tree in [&first, &second] {
                assert_unknown(&output, tree, "codex: incomplete_coverage", "not_attempted");
            }
            assert!(!text(&output.stdout).contains("SYNTHETIC_DO_NOT_OUTPUT"));
            assert!(!text(&output.stderr).contains("SYNTHETIC_DO_NOT_OUTPUT"));
            assert_eq!(fs::read(&fixture).unwrap(), *contents);
            assert_eq!(
                fs::metadata(&fixture).unwrap().modified().unwrap(),
                modified
            );
        }
    }
    // Protection is decided before PR or origin queries, including an unmerged
    // tree. A home is uncertainty, not a claim about which thread uses a tree.
    assert!(!repo.root.join("gh-calls").exists());
    let output = checked(
        repo.wt_cli()
            .args(["wt", "-d", "3", "--dry-run", "--explain"]),
    );
    assert!(text(&output.stdout).contains("agent usage could not be ruled out safely"));
    assert!(text(&output.stdout).contains("codex: incomplete_coverage"));
    assert!(!text(&output.stdout).contains("candidate:"));
    assert!(!repo.work.join(".git/FETCH_HEAD").exists());
}

#[test]
fn codex_home_configuration_and_path_failures_are_unknown() {
    let repo = Repo::wt();
    let (_, _, tree) = repo.topic("a", Some("merge"));
    let custom = repo.root.join("custom-codex");
    fs::create_dir(&custom).unwrap();
    let missing = repo.root.join("missing");
    let file = repo.root.join("file");
    fs::write(&file, "SYNTHETIC_SECRET").unwrap();
    let symlink = repo.root.join("alias");
    let dangling = repo.root.join("dangling");
    std::os::unix::fs::symlink(&custom, &symlink).unwrap();
    std::os::unix::fs::symlink(&missing, &dangling).unwrap();
    for (value, failure) in [
        (custom.as_os_str(), "incomplete_coverage"),
        (missing.as_os_str(), "unavailable"),
        (file.as_os_str(), "invalid_data"),
        (symlink.as_os_str(), "path_uncertain"),
        (dangling.as_os_str(), "path_uncertain"),
        (std::ffi::OsStr::new("relative-home"), "path_uncertain"),
        (std::ffi::OsStr::new(""), "path_uncertain"),
    ] {
        let output = repo
            .wt_cli()
            .env("CODEX_HOME", value)
            .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
            .output()
            .unwrap();
        assert_unknown(
            &output,
            &tree,
            &format!("codex: {failure}"),
            "not_attempted",
        );
        assert!(!text(&output.stdout).contains("SYNTHETIC_SECRET"));
        assert!(!text(&output.stdout).contains(custom.to_str().unwrap()));
    }
    for (home, failure) in [
        (None, "unavailable"),
        (Some(missing.as_os_str()), "read_failed"),
        (Some(file.as_os_str()), "invalid_data"),
        (Some(std::ffi::OsStr::new("")), "path_uncertain"),
        (Some(std::ffi::OsStr::new("relative")), "path_uncertain"),
    ] {
        let mut command = repo.wt_cli();
        if let Some(home) = home {
            command.env("HOME", home);
        } else {
            command.env_remove("HOME");
        }
        let output = command
            .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
            .output()
            .unwrap();
        assert_unknown(
            &output,
            &tree,
            &format!("codex: {failure}"),
            "not_attempted",
        );
    }
    // Explicit CODEX_HOME takes precedence even when HOME is unavailable.
    let output = repo
        .wt_cli()
        .env_remove("HOME")
        .env("CODEX_HOME", custom)
        .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
        .output()
        .unwrap();
    assert_unknown(
        &output,
        &tree,
        "codex: incomplete_coverage",
        "not_attempted",
    );
}

#[test]
fn codex_default_home_alias_and_inaccessible_children_cannot_clear_protection() {
    for alias in [false, true] {
        let repo = Repo::wt();
        let (_, _, tree) = repo.topic("a", Some("merge"));
        let home = repo.root.join(".codex");
        let detail = if alias {
            std::os::unix::fs::symlink(repo.root.join("missing"), &home).unwrap();
            "codex: path_uncertain"
        } else {
            fs::create_dir_all(home.join("sessions")).unwrap();
            fs::set_permissions(home.join("sessions"), fs::Permissions::from_mode(0o000)).unwrap();
            "codex: incomplete_coverage"
        };
        let output = repo
            .wt_cli()
            .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
            .output()
            .unwrap();
        assert_unknown(&output, &tree, detail, "not_attempted");
        if !alias {
            fs::set_permissions(home.join("sessions"), fs::Permissions::from_mode(0o700)).unwrap();
        }
    }
}

#[test]
fn codex_new_home_or_source_failure_after_initial_inspection_vetoes_deletion() {
    for action in ["mkdir \"$HOME/.codex\"", "mv \"$HOME\" \"$HOME.before\""] {
        for dry in [true, false] {
            let repo = Repo::wt();
            let (tip, merged, tree) = repo.topic("a", Some("merge"));
            repo.pr(&tip, "a", &merged, old_time());
            let home = repo.root.join("user-home");
            fs::create_dir(&home).unwrap();
            fs::write(repo.root.join("gh-action"), action).unwrap();
            let mut command = repo.wt_cli();
            command
                .env("HOME", home)
                .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
                .args(dry.then_some("--dry-run"));
            let output = command.output().unwrap();
            let detail = if action.starts_with("mkdir") {
                "codex: incomplete_coverage"
            } else {
                "codex: read_failed"
            };
            assert_unknown(&output, &tree, detail, "skipped");
            assert!(repo.root.join("gh-calls").exists());
            assert!(repo.exists("a"));
        }
    }
}

#[test]
fn codex_observation_is_refreshed_after_the_final_git_snapshot() {
    for dry in [true, false] {
        let repo = Repo::wt();
        let (tip, merged, tree) = repo.topic("a", Some("merge"));
        repo.pr(&tip, "a", &merged, old_time());
        repo.git_wrapper(
            r#"case "$*" in
 *'worktree list --porcelain -z'*)
   if [ -f "$TEST_GH_ROOT/initial-snapshot" ]; then mkdir -p "$HOME/.codex";
   else : > "$TEST_GH_ROOT/initial-snapshot"; fi;;
esac"#,
        );
        let mut command = repo.wt_cli();
        command
            .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
            .args(dry.then_some("--dry-run"));
        let output = command.output().unwrap();
        assert_unknown(&output, &tree, "codex: incomplete_coverage", "skipped");
    }
}

#[test]
fn codex_home_has_no_effect_on_br() {
    let repo = Repo::new();
    repo.git(&["branch", "topic"]);
    fs::create_dir(repo.root.join(".codex")).unwrap();
    let output = checked(repo.cli().args(["br", "--dry-run"]));
    assert!(text(&output.stdout).contains("candidate: topic"));
    assert!(repo.exists("topic"));
}

#[test]
fn codex_home_protection_is_inherited_by_batch_wt() {
    let repo = Repo::wt();
    let (tip, merged, tree) = repo.topic("topic", Some("merge"));
    repo.pr(&tip, "topic", &merged, old_time());
    let home = repo.root.join("custom-codex");
    fs::create_dir(&home).unwrap();
    for mode in [&["--dry-run"][..], &[][..]] {
        let output = checked(
            repo.wt_cli()
                .env("CODEX_HOME", &home)
                .args(["batch", "wt", "-d", "3", "--explain"])
                .args(mode)
                .arg(&repo.work),
        );
        assert!(text(&output.stdout).contains("codex: incomplete_coverage"));
        assert!(!text(&output.stdout).contains("candidate:"));
        assert!(!text(&output.stdout).contains(": deleted"));
        assert!(tree.exists());
    }
    assert!(!repo.root.join("gh-calls").exists());
}

// Desktop helpers and the app server can start at the filesystem root.
fn desktop_processes(repo: &Repo) {
    fs::write(
        repo.root.join("ps-fixture"),
        "1 codex\n2 ps\n3 Codex (Aperitif)\n4 Codex (Aperitif Renderer)\n5 codex\n6 codex-code-mode-host\n",
    )
    .unwrap();
    for pid in 3..=6 {
        fs::write(repo.root.join(format!("cwd-fixture-{pid}")), "/").unwrap();
    }
}

fn index_paths(repo: &Repo, home: &Path, paths: &[&Path]) {
    fn hex(path: &Path) -> String {
        path.as_os_str()
            .as_encoded_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
    fs::create_dir_all(home.join("sessions")).unwrap();
    fs::write(home.join("state_5.sqlite"), "synthetic index").unwrap();
    let mut rows = String::new();
    for (i, path) in paths.iter().enumerate() {
        let rollout = home.join("sessions").join(format!("rollout-{i}.jsonl"));
        fs::write(&rollout, "SYNTHETIC_DO_NOT_OUTPUT").unwrap();
        rows.push_str(&format!("{}\t{}\n", hex(path), hex(&rollout)));
    }
    fs::write(repo.root.join("index-fixture"), rows).unwrap();
}

fn assert_agent(output: &Output, tree: &Path, reason: &str, detail: &str, outcome: &str) {
    assert_success(output);
    let doc = json_support::parse(&output.stdout);
    let decision = doc
        .get("decisions")
        .array()
        .iter()
        .find(|entry| entry.get("target").get("path").string() == tree.to_str().unwrap())
        .unwrap();
    assert_eq!(decision.get("reason_code").string(), reason);
    assert_eq!(decision.get("detail").string(), detail);
    let execution = doc
        .get("executions")
        .array()
        .iter()
        .find(|entry| entry.get("target").get("path").string() == tree.to_str().unwrap())
        .unwrap();
    assert_eq!(execution.get("outcome").string(), outcome);
    assert!(!text(&output.stdout).contains("SYNTHETIC_DO_NOT_OUTPUT"));
}

#[test]
fn codex_observations_distinguish_worktree_paths_and_preserve_git_checks() {
    let repo = Repo::wt();
    desktop_processes(&repo);
    let (tip, merge, active) = repo.topic("active", Some("merge"));
    repo.pr(&tip, "active", &merge, old_time());
    let (tip, merge, historical) = repo.topic("history", Some("merge"));
    repo.pr(&tip, "history", &merge, old_time());
    let (tip, merge, clear) = repo.topic("active-suffix", Some("merge"));
    repo.pr(&tip, "active-suffix", &merge, old_time());
    let (_, _, unmerged) = repo.topic("unmerged", None);
    let home = repo.root.join(".codex");
    index_paths(&repo, &home, &[&active, &historical]);
    fs::write(
        repo.root.join("cwd-fixture"),
        active.as_os_str().as_encoded_bytes(),
    )
    .unwrap();
    for dry in [true, false] {
        let mut command = repo.wt_cli();
        command
            .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
            .args(dry.then_some("--dry-run"));
        let output = command.output().unwrap();
        assert_agent(
            &output,
            &active,
            "agent_active",
            "codex: active",
            "not_attempted",
        );
        assert_unknown(&output, &historical, "codex: historical", "not_attempted");
        assert_agent(
            &output,
            &clear,
            "inactive_merged",
            "codex: no_reference",
            if dry { "candidate" } else { "deleted" },
        );
        assert_agent(
            &output,
            &unmerged,
            "no_verified_merge",
            "codex: no_reference",
            "not_attempted",
        );
        assert_eq!(clear.exists(), dry);
        assert!(active.exists() && historical.exists() && unmerged.exists());
    }
}

#[test]
fn completed_local_process_census_without_codex_allows_git_checks_despite_history() {
    let repo = Repo::wt();
    let (tip, merged, tree) = repo.topic("history", Some("merge"));
    repo.pr(&tip, "history", &merged, old_time());
    let home = repo.root.join(".codex");
    index_paths(&repo, &home, &[&tree]);
    fs::write(repo.root.join("ps-fixture"), "2 ps\n").unwrap();
    let output = repo
        .wt_cli()
        .args(["wt", "-d", "3", "--dry-run", "--format", "json"])
        .output()
        .unwrap();
    assert_agent(
        &output,
        &tree,
        "inactive_merged",
        "codex: no_reference",
        "candidate",
    );
    assert!(tree.exists());
}

#[test]
fn incomplete_index_or_failed_live_observation_keeps_worktree() {
    let repo = Repo::wt();
    desktop_processes(&repo);
    let (tip, merged, tree) = repo.topic("clear", Some("merge"));
    repo.pr(&tip, "clear", &merged, old_time());
    let home = repo.root.join(".codex");
    index_paths(&repo, &home, &[&repo.work]);
    let extra = home.join("sessions/unindexed.jsonl");
    fs::write(&extra, "SYNTHETIC_DO_NOT_OUTPUT").unwrap();
    let output = repo
        .wt_cli()
        .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
        .output()
        .unwrap();
    assert_unknown(
        &output,
        &tree,
        "codex: incomplete_coverage",
        "not_attempted",
    );
    fs::remove_file(extra).unwrap();
    // A non-root ancestor is still an ambiguous workspace reference.
    let helper = repo.root.join("cwd-fixture-3");
    fs::write(&helper, repo.root.as_os_str().as_encoded_bytes()).unwrap();
    let output = repo
        .wt_cli()
        .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
        .output()
        .unwrap();
    assert_unknown(
        &output,
        &tree,
        "codex: incomplete_coverage",
        "not_attempted",
    );
    fs::remove_file(&helper).unwrap();
    let output = repo
        .wt_cli()
        .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
        .output()
        .unwrap();
    assert_unknown(&output, &tree, "codex: read_failed", "not_attempted");
    fs::write(&helper, "/").unwrap();
    for failure in ["ps-failed", "lsof-failed", "index-failed"] {
        let marker = repo.root.join(failure);
        fs::write(&marker, "").unwrap();
        let output = repo
            .wt_cli()
            .args(["wt", "--existing-only", "-d", "3", "--format", "json"])
            .output()
            .unwrap();
        assert_unknown(&output, &tree, "codex: read_failed", "not_attempted");
        fs::remove_file(marker).unwrap();
    }
}

#[test]
fn codex_becoming_active_during_git_checks_vetoes_candidate_and_deletion() {
    for dry in [true, false] {
        let repo = Repo::wt();
        let (tip, merged, tree) = repo.topic("clear", Some("merge"));
        repo.pr(&tip, "clear", &merged, old_time());
        let home = repo.root.join(".codex");
        index_paths(&repo, &home, &[&repo.work]);
        fs::write(
            repo.root.join("gh-action"),
            format!(
                "printf '%s' {} > \"$TEST_GH_ROOT/cwd-fixture\"",
                quote(&tree)
            ),
        )
        .unwrap();
        let mut cmd = repo.wt_cli();
        cmd.args(["wt", "--existing-only", "-d", "3", "--format", "json"])
            .args(dry.then_some("--dry-run"));
        let output = cmd.output().unwrap();
        assert_agent(&output, &tree, "agent_active", "codex: active", "skipped");
        assert!(tree.exists());
    }
}

#[test]
fn batch_wt_json_reports_agent_reasons_per_repository() {
    let repo = Repo::wt();
    desktop_processes(&repo);
    let (tip, merged, active) = repo.topic("active", Some("merge"));
    repo.pr(&tip, "active", &merged, old_time());
    let (tip, merged, clear) = repo.topic("clear", Some("merge"));
    repo.pr(&tip, "clear", &merged, old_time());
    let home = repo.root.join(".codex");
    index_paths(&repo, &home, &[&active]);
    fs::write(
        repo.root.join("cwd-fixture"),
        active.as_os_str().as_encoded_bytes(),
    )
    .unwrap();
    let output = checked(
        repo.wt_cli()
            .args(["batch", "wt", "-d", "3", "--dry-run", "--format", "json"])
            .arg(&repo.work),
    );
    let doc = json_support::parse(&output.stdout);
    let entries = doc.get("repositories").array();
    assert_eq!(entries.len(), 1);
    let report = entries[0].get("report");
    let decisions = report.get("decisions").array();
    for (tree, detail) in [(&active, "codex: active"), (&clear, "codex: no_reference")] {
        assert_eq!(
            decisions
                .iter()
                .find(|entry| entry.get("target").get("path").string() == tree.to_str().unwrap())
                .unwrap()
                .get("detail")
                .string(),
            detail
        );
    }
    assert!(active.exists() && clear.exists());
}
