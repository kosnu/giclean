//! User-owned, data-only defaults. Never discover configuration in a repository.
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Default)]
struct Config {
    paths: Vec<OsString>,
    excludes: Vec<OsString>,
    depth: Option<OsString>,
    format: Option<OsString>,
    age: Option<(OsString, OsString)>,
    include_detached: Option<bool>,
    ignored_policy: crate::worktrees::IgnoredPolicy,
}

impl Config {
    fn parse(text: &str, directory: &Path) -> Result<Self, String> {
        let mut config = Self::default();
        for (line, source) in text.lines().enumerate() {
            let source = source.trim();
            if source.is_empty() || source.starts_with('#') {
                continue;
            }
            let invalid = || format!("invalid configuration at line {}", line + 1);
            let (key, value) = source.split_once('=').ok_or_else(invalid)?;
            let value = value.trim();
            if value.is_empty() || value.chars().any(char::is_control) {
                return Err(invalid());
            }
            config
                .set(key.trim(), value, directory)
                .map_err(|_| invalid())?;
        }
        Ok(config)
    }

    fn set(&mut self, key: &str, value: &str, directory: &Path) -> Result<(), String> {
        let invalid = || "invalid configuration value".to_owned();
        if value.is_empty() || value.chars().any(char::is_control) {
            return Err(invalid());
        }
        match key {
            "path" => self.paths.push(directory.join(value).into_os_string()),
            "exclude" => {
                crate::discovery::parse(&["--exclude".into(), value.into()])?;
                self.excludes.push(value.into());
            }
            "max-depth" if self.depth.is_none() => {
                crate::discovery::parse(&["--max-depth".into(), value.into()])?;
                self.depth = Some(value.into());
            }
            "format" if self.format.is_none() && matches!(value, "text" | "json") => {
                self.format = Some(value.into());
            }
            "wt-days" | "wt-hours" if self.age.is_none() => {
                let (flag, unit) = if key == "wt-days" {
                    ("--days", 86400)
                } else {
                    ("--hours", 3600)
                };
                crate::worktrees::parse_age(Some(value.as_ref()), unit)?;
                self.age = Some((flag.into(), value.into()));
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }

    fn parse_toml(text: &str, directory: &Path) -> Result<Self, String> {
        let table: toml::Table = toml::from_str(text).map_err(|_| "invalid TOML configuration")?;
        let mut config = Self::default();
        for (key, value) in table {
            let invalid = || "invalid TOML configuration key or value".to_owned();
            match key.as_str() {
                "path" | "exclude" => {
                    for entry in value.as_array().ok_or_else(invalid)? {
                        config.set(&key, entry.as_str().ok_or_else(invalid)?, directory)?;
                    }
                }
                "max-depth" | "wt-days" | "wt-hours" => {
                    config.set(
                        &key,
                        &value.as_integer().ok_or_else(invalid)?.to_string(),
                        directory,
                    )?;
                }
                "format" => {
                    config.set(&key, value.as_str().ok_or_else(invalid)?, directory)?;
                }
                "include-detached" => {
                    config.include_detached = Some(value.as_bool().ok_or_else(invalid)?);
                }
                "ignored" => {
                    let mut regenerable = Vec::new();
                    let mut same_as_main = Vec::new();
                    for (key, value) in value.as_table().ok_or_else(invalid)? {
                        let target = match key.as_str() {
                            "regenerable" => &mut regenerable,
                            "same-as-main" => &mut same_as_main,
                            _ => return Err(invalid()),
                        };
                        for entry in value.as_array().ok_or_else(invalid)? {
                            let path = crate::worktrees::ignored_relative_path(
                                entry.as_str().ok_or_else(invalid)?.as_ref(),
                            )
                            .ok_or_else(invalid)?;
                            if !target.contains(&path) {
                                target.push(path);
                            }
                        }
                    }
                    config.ignored_policy =
                        crate::worktrees::IgnoredPolicy::from_config(regenerable, same_as_main);
                }
                _ => return Err(invalid()),
            }
        }
        Ok(config)
    }

    fn apply(self, mut args: Vec<OsString>) -> Result<Vec<OsString>, String> {
        let command = args.first().and_then(|s| s.to_str());
        let discovery = matches!(command, Some("repos" | "batch"));
        let wt = matches!(command, Some("wt" | "wt-prune"))
            || (command == Some("batch") && args.get(1).is_some_and(|s| s == "wt"));
        let start = if command == Some("batch") { 2 } else { 1 };
        // Help must keep its exact existing shape, and must not turn into a run.
        if !discovery && !wt && command != Some("br")
            || args
                .get(start)
                .is_some_and(|s| s == "--help" || (!wt && s == "-h"))
            || (command == Some("batch") && args.len() <= start)
        {
            return Ok(args);
        }
        let mut depth = false;
        let mut format = false;
        let mut text_only = false;
        let mut excludes = false;
        let mut age = false;
        let mut detached = false;
        let mut paths = false;
        let mut i = start;
        while i < args.len() {
            let takes_value = matches!(
                args[i].to_str(),
                Some(
                    "--max-depth"
                        | "--exclude"
                        | "--format"
                        | "--allow-ignored"
                        | "--allow-ignored-if-same-as-main"
                        | "--review-retained"
                )
            ) || (wt
                && matches!(args[i].to_str(), Some("--days" | "--hours" | "-d" | "-h")));
            if takes_value && i + 1 == args.len() {
                return Err("CLI option requires a value".into());
            }
            match args[i].to_str() {
                Some("--") => {
                    paths |= i + 1 < args.len();
                    break;
                }
                Some("--max-depth") => {
                    depth = true;
                    i += 1;
                }
                Some("--exclude") => {
                    excludes = true;
                    i += 1;
                }
                Some("--days" | "--hours" | "-d" | "-h") if wt => {
                    age = true;
                    i += 1;
                }
                Some("--include-detached" | "--no-include-detached") if wt => {
                    detached = true;
                }
                Some("--format") => {
                    format = true;
                    i += 1;
                }
                Some("--review-retained") => {
                    text_only = true;
                    i += 1;
                }
                Some("--interactive") => text_only = true,
                Some("--allow-ignored" | "--allow-ignored-if-same-as-main") => {
                    i += 1;
                }
                Some(s) if s.starts_with('-') => {}
                _ => {
                    paths = true;
                }
            }
            i += 1;
        }
        let mut defaults = Vec::new();
        // Text-only operations remain usable with a JSON default. An explicit
        // --format still goes to the command parser, including its error checks.
        if !format
            && !text_only
            && let Some(value) = self.format
        {
            defaults.extend(["--format".into(), value]);
        }
        if discovery {
            if !depth && let Some(value) = self.depth {
                defaults.extend(["--max-depth".into(), value]);
            }
            if !excludes {
                for value in self.excludes {
                    defaults.extend(["--exclude".into(), value]);
                }
            }
        }
        if wt
            && !age
            && let Some((flag, value)) = self.age
        {
            defaults.extend([flag, value]);
        }
        if wt && command != Some("wt-prune") && !detached && self.include_detached == Some(true) {
            defaults.push("--include-detached".into());
        }
        // Place defaults before any `--`, and roots after the user's options.
        args.splice(start.min(args.len())..start.min(args.len()), defaults);
        if discovery && !paths && !self.paths.is_empty() {
            if !args.iter().any(|s| s == "--") {
                args.push("--".into());
            }
            args.extend(self.paths);
        }
        Ok(args)
    }
}

pub fn resolve(
    args: Vec<OsString>,
    selected: Option<OsString>,
    skip_default: bool,
) -> Result<(Vec<OsString>, crate::worktrees::IgnoredPolicy), String> {
    let explicit = selected.is_some();
    let path = if let Some(path) = selected {
        if args.is_empty() {
            return Err("use --config PATH <command> [options]".into());
        }
        Some(PathBuf::from(path))
    } else if skip_default
        || !args.first().is_some_and(|arg| {
            matches!(
                arg.to_str(),
                Some("br" | "repos" | "batch" | "wt" | "wt-prune")
            )
        })
        || args.get(1).is_some_and(|a| a == "--help")
        || (args.first().is_some_and(|a| a == "br" || a == "repos")
            && args.get(1).is_some_and(|a| a == "-h")
            && args.len() == 2)
        || (args.first().is_some_and(|a| a == "batch")
            && (args.len() == 1 || args.get(2).is_some_and(|a| a == "--help")))
    {
        None
    } else {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|path| path.is_absolute())
                    .map(|path| path.join(".config"))
            });
        let path = base.map(|base| base.join("giclean/config.toml"));
        match path {
            Some(path) => match std::fs::symlink_metadata(&path) {
                Ok(_) => Some(path),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) =>
                {
                    None
                }
                Err(_) => return Err("cannot inspect default configuration".into()),
            },
            None => None,
        }
    };
    let Some(path) = path else {
        return Ok((args, Default::default()));
    };
    let is_toml = !explicit || path.extension().is_some_and(|ext| ext == "toml");
    // Anchor relative config roots to the selected file, not cwd.
    let path = path
        .canonicalize()
        .map_err(|e| format!("cannot read configuration: {e}"))?;
    if !path.is_file() {
        return Err("configuration must be a regular file".into());
    }
    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("cannot read configuration: {e}"))?;
    let parent = path.parent().ok_or("configuration has no parent")?;
    let mut config = if is_toml {
        Config::parse_toml(&text, parent)?
    } else {
        Config::parse(&text, parent)?
    };
    let policy = std::mem::take(&mut config.ignored_policy);
    Ok((config.apply(args)?, policy))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn apply(config: &str, args: &[&str]) -> Vec<OsString> {
        Config::parse(config, Path::new("/config"))
            .unwrap()
            .apply(args.iter().map(OsString::from).collect())
            .unwrap()
    }
    #[test]
    fn toml_standard_settings_and_ignored_paths_are_validated() {
        let config = Config::parse_toml(
            r#"path = ["with spaces", "/absolute"]
exclude = ["vendor", "old"]
max-depth = 4
wt-days = 5
[ignored]
regenerable = ["node_modules"]
same-as-main = [".env"]"#,
            Path::new("/config"),
        )
        .unwrap();
        assert_eq!(
            config.paths,
            ["/config/with spaces", "/absolute"].map(OsString::from)
        );
        assert_eq!(config.excludes, ["vendor", "old"].map(OsString::from));
        for malformed in [
            "wt-days=1\nwt-hours=2",
            "path=1",
            "exclude=[1]",
            "max-depth=-1",
            "wt-days=0",
            "wt-days=1\nwt-days=2",
            "format=1",
            "format=\"xml\"",
            "format=\"json\"\nformat=\"text\"",
            "[ignored]\nregenerable=[1]",
            "[ignored]\nsame-as-main=['../.env']",
        ] {
            assert!(
                Config::parse_toml(malformed, Path::new("/config")).is_err(),
                "{malformed}"
            );
        }
    }
    #[test]
    fn explicit_defaults_override_each_field() {
        let args = apply(
            "path=other\nmax-depth=9\nexclude=keep\nwt-days=5",
            &[
                "batch",
                "wt",
                "--dry-run",
                "--max-depth",
                "3",
                "--exclude",
                "skip",
                "--hours",
                "24",
                ".",
            ],
        );
        assert_eq!(
            args,
            [
                "batch",
                "wt",
                "--dry-run",
                "--max-depth",
                "3",
                "--exclude",
                "skip",
                "--hours",
                "24",
                "."
            ]
            .map(OsString::from)
        );
    }
    #[test]
    fn applies_only_relevant_defaults() {
        let config = "path=repo with spaces\nexclude=keep\nmax-depth=0\nwt-days=5";
        assert_eq!(
            apply(config, &["wt", "--dry-run"]),
            ["wt", "--days", "5", "--dry-run"].map(OsString::from)
        );
        for args in [
            &["br", "--dry-run"][..],
            &["wt", "--help"],
            &["batch", "wt", "--help"],
        ] {
            assert_eq!(
                apply(config, args),
                args.iter().map(OsString::from).collect::<Vec<_>>()
            );
        }
        assert_eq!(
            apply(config, &["wt-prune", "--dry-run"]),
            ["wt-prune", "--days", "5", "--dry-run"].map(OsString::from)
        );
        assert_eq!(
            apply(config, &["repos"]),
            [
                "repos",
                "--max-depth",
                "0",
                "--exclude",
                "keep",
                "--",
                "/config/repo with spaces"
            ]
            .map(OsString::from)
        );
    }
    #[test]
    fn values_are_not_flags_and_separator_is_respected() {
        assert_eq!(
            apply("wt-days=5", &["wt", "--allow-ignored", "--hours"]),
            ["wt", "--days", "5", "--allow-ignored", "--hours"].map(OsString::from)
        );
        assert_eq!(
            apply("path=unused\nexclude=keep", &["repos", "--", "--exclude"]),
            ["repos", "--exclude", "keep", "--", "--exclude"].map(OsString::from)
        );
    }
    #[test]
    fn format_defaults_respect_literal_values_and_text_only_operations() {
        assert_eq!(
            apply(
                "format=json",
                &["repos", "--exclude", "--format", "--", "--interactive"]
            ),
            [
                "repos",
                "--format",
                "json",
                "--exclude",
                "--format",
                "--",
                "--interactive"
            ]
            .map(OsString::from),
        );
        assert_eq!(
            apply(
                "format=json",
                &[
                    "wt",
                    "--allow-ignored",
                    "--review-retained",
                    "-d",
                    "3",
                    "--dry-run"
                ]
            ),
            [
                "wt",
                "--format",
                "json",
                "--allow-ignored",
                "--review-retained",
                "-d",
                "3",
                "--dry-run"
            ]
            .map(OsString::from),
        );
        for args in [
            &["br", "--interactive"][..],
            &[
                "wt",
                "--review-retained",
                "--format",
                "-d",
                "3",
                "--dry-run",
            ],
            &[
                "wt-prune",
                "--review-retained",
                "name",
                "-d",
                "3",
                "--dry-run",
            ],
            &["br", "--dry-run", "--format", "text"],
            &["br", "--help"],
            &["repos", "-h"],
            &["--version"],
        ] {
            assert_eq!(
                apply("format=json", args),
                args.iter().map(OsString::from).collect::<Vec<_>>()
            );
        }
    }
    #[test]
    fn missing_cli_values_are_not_filled_by_defaults() {
        for flag in ["--exclude", "--max-depth", "--format"] {
            let config = Config::parse("path=repo", Path::new("/config")).unwrap();
            assert!(config.apply(vec!["repos".into(), flag.into()]).is_err());
        }
    }
    #[test]
    fn rejects_ambiguous_or_invalid_configuration() {
        for text in [
            "bad=true",
            "max-depth=1\nmax-depth=2",
            "wt-days=2\nwt-hours=2",
            "wt-days=0",
            "wt-hours=-1",
            "wt-days=18446744073709551615",
            "max-depth=x",
            "exclude=../keep",
            "path=",
            "execute=true",
            "format=xml",
            "format=json\nformat=text",
            "allow-ignored=target",
            "path=x\0y",
        ] {
            assert!(Config::parse(text, Path::new("/config")).is_err(), "{text}");
        }
    }
}
