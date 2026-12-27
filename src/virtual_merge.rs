//! Conservative virtual-merge proof in a disposable Git object store.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{Progress, TreeChanges, git_text, tree_changes, valid_oid};

#[derive(Debug)]
pub(crate) struct Commit {
    pub oid: String,
    pub parent: String,
    pub tree: String,
}

pub(crate) fn parse_history(output: &str) -> Result<Vec<Commit>, String> {
    output
        .lines()
        .map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields.len() < 3 || fields.iter().any(|oid| !valid_oid(oid)) {
                return Err("cannot parse first-parent history".into());
            }
            Ok(Commit {
                oid: fields[0].to_owned(),
                parent: fields[1].to_owned(),
                tree: fields[fields.len() - 1].to_owned(),
            })
        })
        .collect()
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Scratch {
    fn create(progress: &Progress) -> Result<Option<Self>, String> {
        // A shallow or grafted history has different merge bases in an isolated
        // object store. Do not infer virtual inclusion in either case.
        let meta = git_text(
            &[
                "rev-parse",
                "--path-format=absolute",
                "--is-shallow-repository",
                "--git-path",
                "info/grafts",
                "--git-path",
                "objects",
                "--show-object-format",
                "--show-toplevel",
                "--git-common-dir",
            ],
            progress,
        )?;
        let fields: Vec<_> = meta.lines().collect();
        let [shallow, grafts, objects, format, worktree, common] = fields.as_slice() else {
            return Err("cannot inspect object store for virtual merge".into());
        };
        if !matches!(*shallow, "true" | "false")
            || !matches!(*format, "sha1" | "sha256")
            || !Path::new(grafts).is_absolute()
            || !Path::new(objects).is_absolute()
        {
            return Err("cannot inspect object store for virtual merge".into());
        }
        if *shallow == "true" {
            return Ok(None);
        }
        match fs::symlink_metadata(grafts) {
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("cannot inspect grafts for virtual merge".into()),
        }
        let source = [objects, worktree, common].map(|path| Path::new(path).canonicalize());
        let source: Vec<_> = source
            .into_iter()
            .collect::<Result<_, _>>()
            .map_err(|_| "virtual merge source directories are unavailable")?;
        let safe_temp = |base: PathBuf| -> Option<PathBuf> {
            let path = base.canonicalize().ok()?;
            (!source.iter().any(|dir| path.starts_with(dir))).then_some(path)
        };
        let temp = safe_temp(std::env::temp_dir())
            .or_else(|| safe_temp(PathBuf::from("/tmp")))
            .ok_or("cannot allocate temporary merge store outside source repository")?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let mut scratch = None;
        for attempt in 0..32 {
            let path = temp.join(format!(
                "giclean-merge-{}-{stamp}-{attempt}",
                std::process::id()
            ));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => {
                    scratch = Some(Self(path));
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("cannot create temporary merge store: {e}")),
            }
        }
        let scratch = scratch.ok_or("cannot allocate temporary merge store")?;
        let repo = &scratch.0;
        let setup = || -> std::io::Result<()> {
            fs::create_dir_all(repo.join("objects/info"))?;
            fs::create_dir_all(repo.join("refs/heads"))?;
            fs::create_dir(repo.join("info"))?;
            fs::write(repo.join("HEAD"), "ref: refs/heads/unused\n")?;
            let config = if *format == "sha256" {
                "[core]\nrepositoryformatversion=1\nbare=true\n[extensions]\nobjectformat=sha256\n"
            } else {
                "[core]\nrepositoryformatversion=0\nbare=true\n"
            };
            fs::write(repo.join("config"), config)?;
            fs::write(repo.join("objects/info/alternates"), format!("{objects}\n"))?;
            // Highest-priority attributes select Git's built-in text driver;
            // a configured or historical ours/custom driver cannot discard changes.
            fs::write(repo.join("info/attributes"), "* merge=text\n")?;
            Ok(())
        };
        setup().map_err(|e| format!("cannot prepare temporary merge store: {e}"))?;
        Ok(Some(scratch))
    }

    fn merge(
        &self,
        pairs: &[(String, String)],
        renames: bool,
        progress: &Progress,
    ) -> Result<Vec<Option<String>>, String> {
        let mut command = crate::git::command();
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(key);
            }
        }
        command
            .args([
                "--no-lazy-fetch",
                "merge-tree",
                "--write-tree",
                "--stdin",
                "-z",
                "--no-messages",
            ])
            .env("GIT_DIR", &self.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_CONFIG_COUNT", "2")
            .env("GIT_CONFIG_KEY_0", "merge.renames")
            .env("GIT_CONFIG_VALUE_0", if renames { "true" } else { "false" })
            .env("GIT_CONFIG_KEY_1", "core.attributesFile")
            .env("GIT_CONFIG_VALUE_1", "/dev/null")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("LC_ALL", "C")
            .stderr(Stdio::null());
        let input: String = pairs
            .iter()
            .map(|(parent, tip)| format!("{parent} {tip}\n"))
            .collect();
        let output = progress
            .output_with_input(&mut command, input.as_bytes())
            .map_err(|e| format!("could not run git merge-tree: {e}"))?;
        if !output.status.success() {
            return Err(format!("git merge-tree failed ({})", output.status));
        }
        let mut records = output.stdout.split(|b| *b == 0);
        let mut results = Vec::new();
        for _ in pairs {
            let status = records.next().ok_or("cannot parse virtual merge status")?;
            let tree = records
                .next()
                .and_then(|b| std::str::from_utf8(b).ok())
                .filter(|oid| valid_oid(oid))
                .ok_or("cannot parse virtual merge tree")?;
            match status {
                b"1" => {
                    if records.next() != Some(b"".as_slice()) {
                        return Err("unexpected clean virtual merge output".into());
                    }
                    results.push(Some(tree.to_owned()));
                }
                b"0" => {
                    // Conflict entries are NUL-delimited; not evidence regardless
                    // of the synthetic conflict tree's identity.
                    loop {
                        if records
                            .next()
                            .ok_or("incomplete conflicting merge output")?
                            .is_empty()
                        {
                            break;
                        }
                    }
                    results.push(None);
                }
                _ => return Err("cannot parse virtual merge status".into()),
            }
        }
        if records.next() != Some(b"".as_slice()) || records.next().is_some() {
            return Err("unexpected trailing virtual merge output".into());
        }
        Ok(results)
    }
}

pub(crate) struct Checker {
    // None means not yet needed; Some(None) means the source cannot be proven.
    scratch: Option<Option<Scratch>>,
}
impl Checker {
    pub(crate) fn new() -> Self {
        Self { scratch: None }
    }

    pub(crate) fn prove(
        &mut self,
        base: &str,
        base_tree: &str,
        history: &[Commit],
        tips: &BTreeMap<String, BTreeSet<Vec<u8>>>,
        cached: &BTreeMap<(String, String), TreeChanges>,
        progress: &Progress,
    ) -> Result<BTreeMap<String, String>, String> {
        if tips.is_empty() || history.is_empty() {
            return Ok(BTreeMap::new());
        }
        // A name-only first-parent walk gives a cheap union of touched paths
        // for long histories. Unlike a broad pathspec, it does not repeatedly
        // match every topic path while walking the trees.
        if history.len() > 128 {
            let range = format!("{base}..{}", history[0].oid);
            let mut command = crate::git(&[
                "log",
                "--format=",
                "--first-parent",
                "--diff-merges=first-parent",
                "--ancestry-path",
                "--name-only",
                "-z",
                "--no-renames",
                "--no-relative",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=none",
                &range,
                "--",
            ]);
            let output = progress
                .output(&mut command)
                .map_err(|e| format!("could not inspect historical paths: {e}"))?;
            if !output.status.success() {
                return Err("git log failed during virtual merge inspection".into());
            }
            if !output.stdout.is_empty() && !output.stdout.ends_with(&[0]) {
                return Err("cannot parse historical path list".into());
            }
            let touched: BTreeSet<_> = output
                .stdout
                .split(|b| *b == 0)
                .filter(|p| !p.is_empty())
                .collect();
            if !tips
                .values()
                .any(|paths| paths.iter().any(|p| touched.contains(p.as_slice())))
            {
                return Ok(BTreeMap::new());
            }
        }
        let mut trees: BTreeMap<&str, String> = history
            .iter()
            .map(|m| (m.oid.as_str(), m.tree.clone()))
            .collect();
        trees.insert(base, base_tree.to_owned());
        // A side-branch merge base can leave the oldest first parent outside
        // the traversed ancestry path. Resolve only missing tree IDs.
        let missing: BTreeSet<_> = history
            .iter()
            .filter(|m| !trees.contains_key(m.parent.as_str()))
            .map(|m| m.parent.as_str())
            .collect();
        for parent in missing {
            let tree = git_text(
                &["rev-parse", "--verify", &format!("{parent}^{{tree}}")],
                progress,
            )?;
            let tree = tree.trim();
            if !valid_oid(tree) {
                return Err("cannot parse historical parent tree".into());
            }
            trees.insert(parent, tree.to_owned());
        }
        let mut found = BTreeMap::new();
        for chunk in history.chunks(128) {
            let pairs: BTreeSet<_> = chunk
                .iter()
                .filter_map(|m| {
                    let pair = (trees[m.parent.as_str()].clone(), m.tree.clone());
                    (pair.0 != pair.1 && !cached.contains_key(&pair)).then_some(pair)
                })
                .collect();
            let changes = if pairs.is_empty() {
                BTreeMap::new()
            } else {
                tree_changes(&pairs, progress)?
            };
            // Without rename inference, a nontrivial clean merge must change
            // at least one path changed by the topic. This is a conservative
            // prefilter, never proof; verify both rename modes below.
            let mut candidates = Vec::new();
            for m in chunk {
                let pair = (trees[m.parent.as_str()].clone(), m.tree.clone());
                if pair.0 == pair.1 {
                    continue;
                }
                let delta = cached
                    .get(&pair)
                    .or_else(|| changes.get(&pair))
                    .ok_or("missing historical delta")?;
                for (tip, paths) in tips {
                    if !found.contains_key(tip) && paths.iter().any(|p| delta.contains_key(p)) {
                        candidates.push((m, tip.clone()));
                    }
                }
            }
            if candidates.is_empty() {
                continue;
            }
            if self.scratch.is_none() {
                self.scratch = Some(Scratch::create(progress)?);
            }
            let Some(store) = self.scratch.as_ref().and_then(Option::as_ref) else {
                return Ok(found);
            };
            for candidates in candidates.chunks(128) {
                let inputs: Vec<_> = candidates
                    .iter()
                    .map(|(m, tip)| (m.parent.clone(), tip.clone()))
                    .collect();
                let first = store.merge(&inputs, false, progress)?;
                let confirmed: Vec<_> = candidates
                    .iter()
                    .zip(first)
                    .filter_map(|((m, tip), result)| {
                        (result.as_deref() == Some(m.tree.as_str())).then_some((*m, tip.clone()))
                    })
                    .collect();
                if confirmed.is_empty() {
                    continue;
                }
                let inputs: Vec<_> = confirmed
                    .iter()
                    .map(|(m, tip)| (m.parent.clone(), tip.clone()))
                    .collect();
                for ((m, tip), result) in confirmed
                    .into_iter()
                    .zip(store.merge(&inputs, true, progress)?)
                {
                    if result.as_deref() == Some(m.tree.as_str()) {
                        found.insert(tip, m.oid.clone());
                    }
                }
            }
            if found.len() == tips.len() {
                break;
            }
        }
        Ok(found)
    }
}
