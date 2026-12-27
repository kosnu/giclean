use super::*;

fn rows(output: &Output) -> Vec<String> {
    String::from_utf8(output.stdout.clone())
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}
fn row(kind: &str, path: &Path) -> String {
    format!("{kind}: {:?}", path.canonicalize().unwrap())
}
fn init(repo: &Repo, path: &Path) {
    checked(
        repo.git_command()
            .args(["init", "--initial-branch=main"])
            .arg(path),
    );
}

#[test]
fn lists_normal_bare_and_nested_without_parent_false_positives() {
    let repo = Repo::new();
    let nested = repo.work.join("nested");
    init(&repo, &nested);
    let output = checked(repo.cli().arg("repos").arg(&repo.root));
    let found = rows(&output);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.contains(&row("repository", &repo.work)));
    assert!(found.contains(&row("repository", &nested)));
    assert!(found.contains(&row("bare", &repo.origin)));
    let subdir = repo.work.join("ordinary");
    fs::create_dir(&subdir).unwrap();
    assert!(rows(&checked(repo.cli().arg("repos").arg(subdir))).is_empty());
    assert!(
        rows(&checked(
            repo.cli().arg("repos").arg(repo.work.join(".git"))
        ))
        .is_empty()
    );
    assert!(!repo.work.join(".git/FETCH_HEAD").exists());
}

#[test]
fn ordinary_discovery_uses_one_git_query_and_batch_rechecks_identity() {
    let repo = Repo::new();
    for (args, expected_queries) in [(vec!["repos"], 1), (vec!["batch", "br", "--dry-run"], 2)] {
        let trace = repo.root.join(args[0].to_owned() + ".trace");
        checked(
            repo.cli()
                .current_dir(&repo.root)
                .args(args)
                .args(["--max-depth", "0"])
                .arg(&repo.work)
                .env("GIT_TRACE", &trace),
        );
        let trace = fs::read_to_string(trace).unwrap();
        let queries: Vec<_> = trace
            .lines()
            .filter(|line| line.contains("built-in: git rev-parse --path-format=absolute"))
            .collect();
        assert_eq!(queries.len(), expected_queries, "{trace}");
        assert!(queries.iter().all(|line| line.contains("--git-common-dir")));
    }
}

#[test]
fn gitfile_pointing_to_a_bare_repository_needs_no_worktree_root() {
    let repo = Repo::new();
    let path = repo.root.join("bare-link");
    fs::create_dir(&path).unwrap();
    fs::write(
        path.join(".git"),
        format!("gitdir: {}\n", repo.origin.display()),
    )
    .unwrap();
    let output = checked(repo.cli().arg("repos").arg(&path));
    assert_eq!(rows(&output), vec![row("bare", &path)]);
}

#[test]
fn configured_worktree_root_must_match_the_discovered_directory() {
    let repo = Repo::new();
    let other = repo.root.join("other");
    fs::create_dir(&other).unwrap();
    for root in [&repo.root, &other] {
        checked(
            repo.git_command()
                .args(["config", "core.worktree"])
                .arg(root),
        );
        let output = repo.cli().arg("repos").arg(&repo.work).output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert!(text(&output.stderr).contains("root does not match"));
    }
}

#[test]
fn depth_excludes_defaults_and_overlapping_roots() {
    let repo = Repo::new();
    let nested = repo.work.join("group").join("nested");
    init(&repo, &nested);
    assert_eq!(
        rows(&checked(repo.cli().args(["repos", "--max-depth", "0"]))),
        vec![row("repository", &repo.work)]
    );
    let output = checked(
        repo.cli()
            .args(["repos", "--max-depth", "1", "--exclude", "origin.git"])
            .arg(&repo.root),
    );
    assert_eq!(rows(&output), vec![row("repository", &repo.work)]);
    // repo is first visited with no remaining depth, then as a root with one level.
    let output = checked(
        repo.cli()
            .args(["repos", "--max-depth", "2"])
            .arg(&repo.root)
            .arg(&repo.work)
            .arg(&repo.work),
    );
    assert_eq!(rows(&output).len(), 3);
    assert!(rows(&output).contains(&row("repository", &nested)));
    let output = checked(
        repo.cli()
            .args(["repos", "--exclude", "repo", "--exclude", "origin.git"])
            .arg(&repo.root),
    );
    assert!(rows(&output).is_empty());
}

#[test]
fn linked_worktrees_are_deduplicated_and_main_worktree_is_preferred() {
    let repo = Repo::new();
    repo.git(&["branch", "linked"]);
    repo.add_worktree("linked", "aaa-linked");
    let linked = repo.root.join("aaa-linked");
    let output = checked(repo.cli().arg("repos").arg(&linked));
    assert_eq!(rows(&output), vec![row("repository", &linked)]);
    let output = checked(
        repo.cli()
            .arg("repos")
            .arg(&linked)
            .arg(&repo.work)
            .arg(&repo.root),
    );
    assert_eq!(rows(&output).len(), 2);
    assert!(rows(&output).contains(&row("repository", &repo.work)));
}

#[test]
fn failures_do_not_hide_healthy_repositories() {
    let repo = Repo::new();
    let broken = repo.root.join("broken");
    fs::create_dir(&broken).unwrap();
    fs::write(
        broken.join(".git"),
        "gitdir: /missing-giclean-test-git-dir\n",
    )
    .unwrap();
    let output = repo
        .cli()
        .arg("repos")
        .arg(repo.root.join("missing"))
        .arg(&repo.root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(rows(&output).len(), 2);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("missing"));
    assert!(error.contains("broken"));
}

#[cfg(unix)]
#[test]
fn symlink_cycles_are_not_followed_and_explicit_symlinks_fail() {
    use std::os::unix::fs::symlink;
    let repo = Repo::new();
    symlink(&repo.root, repo.root.join("cycle")).unwrap();
    symlink(&repo.work, repo.root.join("alias")).unwrap();
    let output = checked(
        repo.cli()
            .args(["repos", "--max-depth", "100"])
            .arg(&repo.root),
    );
    assert_eq!(rows(&output).len(), 2);
    let output = repo
        .cli()
        .arg("repos")
        .arg(repo.root.join("alias"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(rows(&output).is_empty());
}

#[test]
fn inherited_git_repository_selection_cannot_override_discovery() {
    let repo = Repo::new();
    let other = Repo::new();
    let output = checked(
        repo.cli()
            .arg("repos")
            .arg(&repo.root)
            .env("GIT_DIR", other.work.join(".git"))
            .env("GIT_COMMON_DIR", other.work.join(".git"))
            .env("GIT_WORK_TREE", &other.work),
    );
    let found = rows(&output);
    assert_eq!(found.len(), 2);
    assert!(found.contains(&row("repository", &repo.work)));
    assert!(found.contains(&row("bare", &repo.origin)));
}

#[cfg(unix)]
#[test]
fn unusual_path_bytes_are_preserved_and_output_is_escaped() {
    let repo = Repo::new();
    let strange = repo.root.join("line\nJapanese-日本語");
    init(&repo, &strange);
    let output = checked(repo.cli().arg("repos").arg(&strange));
    assert_eq!(rows(&output), vec![row("repository", &strange)]);
}

#[test]
fn repos_option_validation_and_dash_prefixed_roots() {
    let repo = Repo::new();
    for args in [
        vec!["--max-depth"],
        vec!["--max-depth", "-1"],
        vec!["--max-depth", "+1"],
        vec!["--max-depth", "1", "--max-depth", "2"],
        vec!["--exclude"],
        vec!["--exclude", "a/b"],
        vec!["--exclude", ".."],
        vec!["--wat"],
        vec!["--format", "invalid"],
    ] {
        let output = repo.cli().arg("repos").args(&args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
    }
    let path = repo.work.join("--repo");
    init(&repo, &path);
    let output = checked(repo.cli().args(["repos", "--", "--repo"]));
    assert_eq!(rows(&output), vec![row("repository", &path)]);
    assert!(
        String::from_utf8_lossy(&checked(repo.cli().args(["repos", "--help"])).stdout)
            .contains("--max-depth")
    );
}

#[cfg(target_os = "linux")]
#[test]
fn non_utf8_path_bytes_are_preserved() {
    use std::os::unix::ffi::OsStringExt;
    let repo = Repo::new();
    let strange = repo.root.join(OsString::from_vec(b"invalid-\xff".to_vec()));
    init(&repo, &strange);
    let output = checked(repo.cli().arg("repos").arg(&strange));
    assert_eq!(rows(&output), vec![row("repository", &strange)]);
    let output = repo
        .cli()
        .args(["repos", "--format", "json"])
        .arg(&strange)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let doc = json_support::parse(&output.stdout);
    assert!(doc.get("repositories").array().is_empty());
    assert_eq!(
        doc.get("errors").array()[0].get("path"),
        &json_support::Json::Null
    );
}

#[cfg(unix)]
#[test]
fn explicit_symlink_roots_with_trailing_slashes_are_rejected() {
    use std::os::unix::fs::symlink;
    let repo = Repo::new();
    let alias = repo.root.join("alias");
    symlink(&repo.work, &alias).unwrap();
    for suffix in ["/", "///", "/.", "/./", "/././"] {
        let mut path = alias.clone().into_os_string();
        path.push(suffix);
        let output = repo.cli().arg("repos").arg(path).output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(rows(&output).is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("symbolic links are not followed")
        );
        let mut regular = repo.work.clone().into_os_string();
        regular.push(suffix);
        let output = checked(repo.cli().arg("repos").arg(regular));
        assert_eq!(rows(&output), vec![row("repository", &repo.work)]);
    }
    // Do not collapse parent components through an ancestor symlink: the OS
    // resolves alias/.. to the real worktree's parent, not the link's parent.
    let container = repo.root.join("container");
    fs::create_dir(&container).unwrap();
    symlink(&repo.work, container.join("ancestor")).unwrap();
    let output = checked(
        repo.cli()
            .arg("repos")
            .arg(container.join("ancestor/../repo/")),
    );
    assert_eq!(rows(&output), vec![row("repository", &repo.work)]);
}

#[test]
fn separate_git_directory_is_skipped_and_main_worktree_wins() {
    let repo = Repo::new();
    let root = repo.root.join("separate");
    fs::create_dir(&root).unwrap();
    let main = root.join("main");
    let metadata = root.join("metadata");
    checked(
        repo.git_command()
            .args(["init", "--initial-branch=main", "--separate-git-dir"])
            .arg(&metadata)
            .arg(&main),
    );
    checked(repo.git_command().current_dir(&main).args([
        "-c",
        "commit.gpgSign=false",
        "commit",
        "--allow-empty",
        "-m",
        "initial",
    ]));
    let linked = root.join("aaa-linked");
    checked(
        repo.git_command()
            .current_dir(&main)
            .args(["worktree", "add", "-b", "linked"])
            .arg(&linked),
    );
    // If metadata is traversed this nested repository would leak into results.
    init(&repo, &metadata.join("must-not-descend"));
    assert!(rows(&checked(repo.cli().arg("repos").arg(&metadata))).is_empty());
    assert_eq!(
        rows(&checked(repo.cli().arg("repos").arg(&root))),
        vec![row("repository", &main)]
    );
    assert_eq!(
        rows(&checked(repo.cli().arg("repos").arg(&linked).arg(&main))),
        vec![row("repository", &main)]
    );
    assert_eq!(
        rows(&checked(repo.cli().arg("repos").arg(&linked))),
        vec![row("repository", &linked)]
    );
}

#[test]
fn explicit_config_resolves_paths_and_cli_overrides_per_item() {
    let repo = Repo::new();
    let config = repo.root.join("defaults.conf");
    fs::write(
        &config,
        "path=repo\nmax-depth=0\nexclude=origin.git\nwt-days=5\n",
    )
    .unwrap();
    let configured = checked(repo.cli().arg("--config").arg(&config).arg("repos"));
    assert_eq!(rows(&configured), vec![row("repository", &repo.work)]);
    let overridden = checked(
        repo.cli()
            .arg("--config")
            .arg(&config)
            .args(["repos", "--max-depth", "3", "--exclude", "repo"])
            .arg(&repo.root),
    );
    assert_eq!(rows(&overridden), vec![row("bare", &repo.origin)]);
    assert!(!repo.work.join(".git/FETCH_HEAD").exists());
}

#[test]
fn invalid_config_stops_default_execution_before_cleanup() {
    let repo = Repo::new();
    repo.git(&["branch", "merged"]);
    let config = repo.root.join("defaults.toml");
    fs::write(&config, "wt-hours = 1\n").unwrap();
    let output = checked(
        repo.cli()
            .arg("--config")
            .arg(&config)
            .args(["br", "--dry-run"]),
    );
    assert!(text(&output.stdout).contains("candidate: merged"));
    assert!(repo.exists("merged"));
    let output = checked(
        repo.cli()
            .arg("--config")
            .arg(&config)
            .args(["wt", "--help"]),
    );
    assert!(text(&output.stdout).contains("giclean wt"));
    for invalid in ["wt-days = 0", "execute = true", "dry-run = true"] {
        fs::write(&config, invalid).unwrap();
        let output = repo
            .cli()
            .arg("--config")
            .arg(&config)
            .args(["br"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{invalid}");
        assert!(output.stdout.is_empty());
        assert!(repo.exists("merged"));
    }
    let output = repo
        .cli()
        .arg("--config")
        .arg(repo.root.join("missing.toml"))
        .args(["repos"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(!repo.work.join(".git/FETCH_HEAD").exists());
}

#[test]
fn repos_json_reports_discovery_and_partial_failure_without_mutation() {
    let repo = Repo::new();
    let nested = repo.work.join("nested \"repo");
    init(&repo, &nested);
    let missing = repo.root.join("missing");
    let output = repo
        .cli()
        .args(["repos", "--format", "json"])
        .arg(&repo.root)
        .arg(&missing)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let document = json_support::parse(&output.stdout);
    assert_eq!(document.get("command").string(), "repos");
    assert_eq!(document.get("success"), &json_support::Json::Bool(false));
    let entries = document.get("repositories").array();
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().any(|entry| entry.get("path").string()
        == nested.canonicalize().unwrap().to_str().unwrap()
        && entry.get("bare") == &json_support::Json::Bool(false)));
    assert!(
        entries
            .iter()
            .any(|entry| entry.get("bare") == &json_support::Json::Bool(true))
    );
    assert_eq!(
        document.get("errors").array()[0].get("path").string(),
        missing.to_str().unwrap()
    );
    assert!(!repo.work.join(".git/FETCH_HEAD").exists());
    // The separator preserves a literal flag-shaped root.
    let flag_root = repo.root.join("--format");
    init(&repo, &flag_root);
    let output = checked(
        repo.cli()
            .current_dir(&repo.root)
            .args(["repos", "--format", "json", "--", "--format"]),
    );
    assert_eq!(
        json_support::parse(&output.stdout)
            .get("repositories")
            .array()
            .len(),
        1
    );
    for args in [
        vec!["repos", "--format"],
        vec!["repos", "--format", "json", "--format", "text"],
    ] {
        let output = repo.cli().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn configured_format_is_shared_by_every_command_and_cli_can_override_it() {
    let repo = Repo::new();
    repo.git(&["branch", "merged"]);
    let before = repo.git(&["show-ref"]);
    let dir = repo.root.join(".config/giclean");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    fs::write(&path, "format = \"json\"\n").unwrap();
    for (args, command) in [
        (&["br", "--dry-run"][..], "br"),
        (&["wt", "-d", "3", "--dry-run"], "wt"),
        (&["wt", "prune", "-d", "3", "--dry-run"], "wt prune"),
        (&["wt-prune", "-d", "3", "--dry-run"], "wt prune"),
        (&["repos", "--max-depth", "0"], "repos"),
        (
            &["batch", "br", "--max-depth", "0", "--dry-run"],
            "batch br",
        ),
        (
            &["batch", "wt", "-d", "3", "--max-depth", "0", "--dry-run"],
            "batch wt",
        ),
    ] {
        let output = checked(repo.cli().args(args));
        let doc = json_support::parse(&output.stdout);
        assert_eq!(doc.get("command").string(), command);
        assert_eq!(doc.get("success"), &json_support::Json::Bool(true));
        let explicit = checked(repo.cli().args(args).args(["--format", "text"]));
        let default_text = checked(repo.cli().arg("--no-config").args(args));
        assert_eq!(explicit.stdout, default_text.stdout, "{command}");
    }
    for args in [
        &["br", "--help"][..],
        &["br", "-h"],
        &["repos", "-h"],
        &["wt", "--help"],
        &["wt", "prune", "--help"],
        &["batch"],
        &["batch", "wt", "--help"],
        &["--version"],
    ] {
        let output = checked(repo.cli().args(args));
        assert_eq!(
            output.stdout,
            checked(repo.cli().arg("--no-config").args(args)).stdout
        );
    }
    for args in [
        &["br", "--interactive"][..],
        &["wt", "-d", "3", "--interactive"],
        &["br", "--review-retained", "merged", "--dry-run"],
        &["wt", "-d", "3", "--review-retained", "missing", "--dry-run"],
        &[
            "wt",
            "prune",
            "-d",
            "3",
            "--review-retained",
            "missing",
            "--dry-run",
        ],
    ] {
        let output = repo.run(args);
        let baseline = repo.cli().arg("--no-config").args(args).output().unwrap();
        assert_eq!(output.status.code(), baseline.status.code(), "{args:?}");
        assert_eq!(output.stdout, baseline.stdout, "{args:?}");
        assert_eq!(output.stderr, baseline.stderr, "{args:?}");
    }
    // Explicit config replaces the standard one, including format. CLI wins again.
    let alternate = repo.root.join("other.toml");
    fs::write(&alternate, "format = \"text\"\n").unwrap();
    let result = checked(
        repo.cli()
            .arg("--config")
            .arg(&alternate)
            .args(["br", "--dry-run"]),
    );
    assert_eq!(text(&result.stdout), "candidate: merged");
    let result = checked(repo.cli().arg("--config").arg(&alternate).args([
        "br",
        "--dry-run",
        "--format",
        "json",
    ]));
    assert_eq!(
        json_support::parse(&result.stdout).get("command").string(),
        "br"
    );
    fs::write(&path, "format = \"xml\"\n").unwrap();
    let invalid = repo.run(&["br", "--format", "text"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert_eq!(repo.git(&["show-ref"]), before);
}
