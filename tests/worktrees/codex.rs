use super::*;

#[test]
fn worktree_cleanup_ignores_codex_state_but_preserves_locks() {
    for command in ["wt", "batch", "force"] {
        let repo = Repo::wt();
        let (tip, merged, tree) = repo.topic("topic", Some("merge"));
        repo.pr(&tip, "topic", &merged, old_time());
        let (tip, merged, locked) = repo.topic("locked", Some("merge"));
        repo.pr(&tip, "locked", &merged, old_time());
        repo.git(&["worktree", "lock", locked.to_str().unwrap()]);
        let stale = stale_registration(&repo, "stale", false);
        let home = repo.root.join(".codex");
        let calls = repo.root.join("detector-calls");
        // An observation would report a Codex process with cwd inside the
        // candidate; later, the index/home is deliberately inconsistent.
        executable(
            &repo.root.join("bin/ps"),
            &format!(
                "#!/bin/sh\nprintf 'ps\\n' >> {}\nprintf '1 codex\\n'\n",
                quote(&calls)
            ),
        );
        executable(
            &repo.root.join("bin/lsof"),
            &format!(
                "#!/bin/sh\nprintf 'lsof\\n' >> {}\nprintf 'p1\\000\\nfcwd\\000n%s\\000\\n' {}\n",
                quote(&calls),
                quote(&tree)
            ),
        );
        executable(
            &repo.root.join("bin/sqlite3"),
            &format!(
                "#!/bin/sh\nprintf 'sqlite3\\n' >> {}\nexit 1\n",
                quote(&calls)
            ),
        );
        let run = |dry: bool| {
            let mut cmd = repo.wt_cli();
            if command == "batch" {
                cmd.args(["batch", "wt"]);
            } else {
                cmd.arg("wt");
            }
            cmd.args(["-d", "3", "--explain"]);
            if command == "force" {
                cmd.arg("--force");
            }
            if dry {
                cmd.arg("--dry-run");
            }
            if command == "batch" {
                cmd.arg(&repo.work);
            }
            checked(&mut cmd)
        };
        let before = run(true);
        fs::create_dir_all(home.join("sqlite")).unwrap();
        fs::write(home.join("state_5.sqlite"), "invalid").unwrap();
        fs::write(home.join("sqlite/state_5.sqlite"), "invalid").unwrap();
        let after = run(true);
        for output in [before, after] {
            let out = text(&output.stdout);
            assert!(out.contains(tree.to_str().unwrap()), "{out}");
            if command == "force" {
                assert!(out.contains("Would delete worktree."), "{out}");
            } else {
                assert!(
                    out.contains(&format!("candidate: {}", tree.display())),
                    "{out}"
                );
            }
            assert!(!out.contains("agent_unknown") && !out.contains("codex:"));
        }
        assert!(tree.exists() && locked.exists() && stale.exists());
        run(false);
        assert!(!tree.exists() && locked.exists() && !stale.exists());
        assert!(!calls.exists(), "Codex inspection was invoked");
    }
}

#[test]
fn force_prune_does_not_inspect_codex_or_remove_a_locked_registration() {
    let repo = Repo::wt();
    let stale = stale_registration(&repo, "stale", true);
    let locked_path = repo.root.join("locked");
    repo.git(&["worktree", "add", "--detach", locked_path.to_str().unwrap()]);
    repo.git(&["worktree", "lock", locked_path.to_str().unwrap()]);
    fs::remove_dir_all(&locked_path).unwrap();
    let locked = repo.work.join(".git/worktrees/locked");
    age_directory(&locked);
    let home = repo.root.join(".codex");
    fs::create_dir(&home).unwrap();
    let calls = repo.root.join("detector-calls");
    executable(
        &repo.root.join("bin/ps"),
        &format!("#!/bin/sh\nprintf 'ps\\n' >> {}\nexit 1\n", quote(&calls)),
    );
    let args = ["wt", "prune", "--force", "--format", "json"];
    let output = checked(repo.wt_cli().args(args).arg("--dry-run"));
    assert!(!text(&output.stdout).contains("agent_"));
    assert!(stale.exists() && locked.exists());
    checked(repo.wt_cli().args(args));
    assert!(!stale.exists() && locked.exists());
    assert!(!calls.exists());
}
