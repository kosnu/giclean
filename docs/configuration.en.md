# Configuration

[日本語](configuration.md) | English

`giclean` reads `~/.config/giclean/config.toml` automatically. If `XDG_CONFIG_HOME` is an absolute path, it reads `giclean/config.toml` under that directory instead. `giclean` never loads a configuration file from the repository automatically.

```toml
# ~/.config/giclean/config.toml
path = ["/Users/me/dev", "/Users/me/other-projects"]
max-depth = 3
exclude = ["archived", "vendor"]
wt-days = 5
include-detached = true
format = "json"

[ignored]
regenerable = ["node_modules", "apps/web/node_modules"]
same-as-main = [".env", "apps/web/.env.local"]

[repositories."/Users/me/dev/project".ignored]
use-gitignore = true
same-as-main = ["apps/api/.env"]
exclude = [".env.production", "secrets"]
```

```sh
giclean repos
giclean wt --dry-run --explain
giclean wt prune --dry-run
giclean batch wt --dry-run --explain
# Override settings on the command line
giclean wt --hours 24 --dry-run --explain --format text
# Select another file or skip the default file for one run
giclean --config ./alternative.toml wt --dry-run
giclean --no-config wt -d 5 --dry-run
```

## Format

TOML is the default. Legacy `key = value` files require `--config PATH` and a non-`.toml` extension. They cannot allow ignored files.

A missing default file leaves built-in defaults in effect. Unknown keys, invalid values, duplicates, and read errors stop processing.

| Key | Commands | Value |
| --- | --- | --- |
| `format` | `br`, `wt`, `wt prune`, `repos`, `batch br`, `batch wt` | `text` by default, or `json` |
| `path` | `repos`, `batch br`, `batch wt` | Array of search roots. Relative paths start at the directory containing the resolved configuration file |
| `max-depth` | `repos`, `batch br`, `batch wt` | Nonnegative integer |
| `exclude` | `repos`, `batch br`, `batch wt` | Array of exact directory names without globs or paths |
| `wt-days`, `wt-hours` | `wt`, `wt prune`, `batch wt` | Positive integer for the waiting period. Set only one |
| `include-detached` | `wt`, `batch wt` | Boolean for detached HEAD checks. Defaults to `false` |
| `ignored.regenerable` | `wt`, `batch wt --use-ignored-policy` | Array of relative paths you can regenerate |
| `ignored.same-as-main` | `wt`, `batch wt --use-ignored-policy` | Array of relative file paths that require identical content in the main worktree |
| `repositories."<absolute-path>".ignored` | `wt`, `batch wt --use-ignored-policy` | Use the main worktree’s absolute path. These permissions add to global settings for all its worktrees |
| `use-gitignore`, `exclude` | Same commands, per repository | Allow files ignored by tracked `.gitignore` rules. Defaults to `false`. Exclude relative paths from this permission |

The start of the waiting period differs for [existing worktrees](commands/wt.en.md#existing-worktree-criteria) and [stale registrations](commands/wt-prune.en.md). Batch cleanup reads the configuration once and passes resolved arguments to each process.

## Precedence

**Command-line arguments override file settings, which override defaults.** `--config` replaces the default file. `--no-config` skips it.

- Roots, exclusions, and waits each replace the entire corresponding setting. Relative arguments start at the current directory.
- `--include-detached`, `--no-include-detached`, `--format text`, and `--format json` apply once. Help, version, and interactive output ignore configured formats. Interactive mode excludes explicit JSON.
- [Ignored file permissions](commands/wt.en.md#allow-ignored-files) add to configured permissions.
- Defaults are `.` and depth 3, without extra exclusions, waits, or ignored file permissions.
- Validation includes overridden settings. Each command uses only applicable settings.

## Safety

Configuration cannot store `--dry-run`, individual discard choices, or permission to lose history. Noninteractive cleanup deletes by default. After changes, preview with `--dry-run --explain`.
