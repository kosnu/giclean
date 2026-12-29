# Clean multiple repositories with `batch`

[日本語](batch.md) | English

**Cleanup deletes without confirmation by default.** Deletion can continue in other repositories after a failure. Preview the scope with `--dry-run`.

```sh
giclean batch br --dry-run --explain ~/dev  # Preview candidates and reasons
giclean batch br ~/dev                       # Delete without confirmation
giclean batch wt --days 3 --dry-run ~/dev ~/work  # Preview worktrees
giclean batch wt --days 3 ~/dev                   # Delete without confirmation
giclean batch wt --days 3 --existing-only --dry-run ~/dev # Existing worktrees only
giclean batch wt --days 3 --use-ignored-policy --dry-run ~/dev
```

Each repository gets the [br](br.en.md) or [wt](wt.en.md) protections. `batch` never fetches automatically.

`batch wt` covers existing worktrees and stale registrations. `--existing-only` excludes stale registrations. Existing worktrees require an `origin` on github.com and authenticated `gh`. The old `--execute` and `--include-registrations` flags no longer work.

## Search scope

| Argument | Effect |
| --- | --- |
| Paths | Search one or more roots. The default is the current directory |
| `--max-depth N` | Search to depth `N`. Roots have depth 0. The default is 3 |
| `--exclude NAME` | Skip directories with this exact name. Repeat for multiple names. Globs are unsupported |
| `--` | Treat all remaining arguments as paths |

Command-line values override the search scope and `wt` waiting period in the [configuration file](../configuration.en.md). You cannot save the execution mode.

- Cleanup skips symlinks and bare repositories.
- Each repository runs once. The main worktree takes precedence within the search scope. The current worktree stays protected.
- `batch wt` accepts `--include-detached` and `--no-include-detached`. Both commands accept `--format json` for [per-repository results](../json-output.en.md#batch-json).
- Permissions for ignored files default to off. Use `--use-ignored-policy` to apply global and repository-specific ignored file settings. You can add permissions on the command line. Each repository gets separate [ignored file checks](wt.en.md#allow-ignored-files).
- Use single-repository commands for `--interactive`, individual discards, or permission to lose history.

## Find repositories

`repos` uses the same search arguments as `batch`. It never fetches or deletes.

```sh
giclean repos ~/dev --max-depth 4 --exclude node_modules --exclude vendor
giclean repos ~/dev/project-a ~/dev/project-b --max-depth 0
```

Search includes nested repositories and applies exclusions to roots. It skips symlinks and the contents of `.git` and bare repositories. A symlink root causes an error. Parent paths resolve normally.

Each common Git directory appears once through its main worktree or, if outside scope, a linked worktree. Bare repositories have the prefix `bare:`.

Output quotes paths and escapes control characters. Search errors go to stderr. Search continues on other roots and returns `1` on error. Use `--format json` for [JSON output](../json-output.en.md).

## Output and failures

Check each result and the totals for successes, failures, and skips. Empty searches succeed. Search errors go to stderr. **Completed deletions stand.**

Variables that redirect Git, such as `GIT_DIR` and `GIT_WORK_TREE`, stop processing before search. Global Git, authentication, and SSH settings still apply.

Exit codes are `0` for success, `1` for search or cleanup failure, and `2` for invalid arguments.

Logging defaults to off. See [audit logs and recovery limits](../audit-history.en.md).
