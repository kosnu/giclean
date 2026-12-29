# Remove worktrees and stale registrations with `wt`

[日本語](wt.md) | English

**Cleanup deletes without confirmation by default.** Preview with `--dry-run` first. `wt` removes each eligible directory and its registration. For missing worktrees, it removes only the registration. Branches stay.

**Cleanup can delete a worktree in use.** `giclean` ignores processes and session history, including Codex sessions. Protect worktrees you need with `git worktree lock <path>`. Reads and unsaved edits leave no detectable update.

```sh
giclean wt -d 3 --dry-run --explain  # Preview both kinds and see reasons
giclean wt -d 3                       # Clean both kinds
giclean wt -d 3 --existing-only --dry-run # Preview existing worktrees only
giclean wt -d 3 --interactive         # Select existing worktrees
giclean wt -h 12 --dry-run            # Use a 12-hour waiting period
```

Existing worktrees require Git 2.47 or later and an authenticated [GitHub CLI (`gh`)](https://cli.github.com/). `origin` must use an HTTPS or SSH URL on github.com. GitHub Enterprise, SSH host aliases, and other services are unsupported.

## Choose what to clean

Use [`wt prune`](wt-prune.en.md) for stale registrations alone or `--existing-only` for existing worktrees alone. `--execute` is obsolete.

`wt` inspects both groups, then rechecks and removes stale registrations before existing worktrees. Structural errors stop cleanup. Select existing worktrees with `wt --interactive`, registrations with `wt prune --force NAME`, or either with `wt --force PATH`.

## Existing worktree criteria

The PR must merge into the default branch on `origin` by normal merge, squash, or fast-forward. The latest default branch must include the changes.

The PR head and branch name must match the worktree's `HEAD` and branch name. Missing PRs, mismatched names or commits, and uncertain dates or inclusion block deletion. See `--include-detached` for the detached HEAD exception.

The wait starts at **the latest PR merge, file update, or Git operation**. After a Monday merge and a Wednesday edit, `-d 3` requires 72 hours from the edit.

Normal cleanup of existing worktrees excludes these targets.

- The main worktree, current worktree, locked worktrees, and missing worktrees. [Stale registrations](wt-prune.en.md) use the last registration metadata update instead.
- `main`, `master`, `production`, the default branch, and by default detached worktrees.
- Worktrees with uncommitted changes, untracked files, or ignored files.
- Worktrees with `assume-unchanged` or `skip-worktree` flags, Git operations in progress, or locks.
- Worktrees with future timestamps or state changes during inspection.

## Options

| Option | Effect |
| --- | --- |
| `-d`, `--days`, `-h`, `--hours` | Specify one positive integer in days or hours. A [configuration file](../configuration.en.md) can supply the value |
| `--dry-run` | Preview both kinds without deleting |
| `--existing-only` | Check existing worktrees only |
| `--allow-squash-history-loss` | [Allow history loss](wt-prune.en.md#allow-history-loss-after-a-squash-merge) for stale registrations only |
| `--explain` | Show reasons, verified times, and results. Deletion still runs by default |
| `--interactive` | Select space-separated numbers in a terminal. Blank input, `q`, EOF, or declining confirmation cancels cleanup |
| `--force [PATH]` | Select existing candidates and allow history loss for stale registrations. A path selects one target |
| `--include-detached` | Check detached worktrees whose `HEAD` exactly matches the PR head or merge result |
| `--no-include-detached` | Disable configured `include-detached` for this run |
| `--allow-ignored <path>` | Allow an ignored path relative to the worktree. Repeat for more paths |
| `--allow-ignored-if-same-as-main <path>` | Require identical contents at the same relative path in the main worktree. Repeat for more paths |
| `--no-ignored-policy` | Disable configured permissions for ignored files for this run |
| `--format json` | Return [JSON output](../json-output.en.md) |
| `--help` | Show help. `-h` specifies hours |

`--interactive` excludes `--dry-run`, JSON output, and pipes. Selection leaves inclusion checks, waiting periods, and other protections in place.

### Force deletion

**Without a path, `--force` targets all eligible worktrees and registrations without confirmation.** It uses the specified or configured waiting period. If neither exists, it skips the wait.

```sh
giclean wt -d 3 --force /path/to/worktree --dry-run
giclean wt -d 3 --force /path/to/worktree
giclean wt --force
```

The report shows the tip, branch, differences against the latest default branch on `origin`, and deletion scope.

- Git, PR, waiting period, local change, and lock checks still apply to existing worktrees. Stale registrations follow [forced pruning rules](wt-prune.en.md#force-deletion).
- A state change at the final recheck stops cleanup. Deletion removes the directory, including permitted ignored files, and the registration. The branch stays.
- `--force` excludes `--interactive`, `batch`, and `--allow-squash-history-loss`.

`--explain` shows the reason for retention, other protections that inspection could confirm, and checks that could not run.

### Allow ignored files

**Allow only paths you can regenerate or files with an identical copy in the main worktree.** Deleted ignored files [cannot be recovered](../audit-history.en.md#recovery-limits).

```sh
giclean wt -d 3 --allow-ignored node_modules --dry-run --explain
```

Standalone `wt` applies global and repository-specific ignored file settings in the [configuration file](../configuration.en.md) automatically. Batch cleanup requires `--use-ignored-policy`.

- Before enabling `use-gitignore = true` for a repository, exclude files you cannot regenerate. Only tracked `.gitignore` rules qualify, including nested rules and negations. Global ignores, `.git/info/exclude`, and untracked `.gitignore` files alone grant no permission.
- `exclude` blocks automatic permission for each path and its descendants. Explicit permissions still apply. `same-as-main` takes precedence.
- `regenerable` and `--allow-ignored` allow the path and ignored files below it.
- `same-as-main` and `--allow-ignored-if-same-as-main` require byte-identical regular files at the same relative path in the main worktree. Missing, different, unreadable, or symlinked copies prevent deletion.
- Command-line permissions add to configured permissions. An exact match takes precedence when rules overlap. `--no-ignored-policy` disables only configured permissions.

Relative paths cannot contain `.`, `..`, or `.git` components, globs, or variable expansion. Invalid settings stop cleanup before processing. Protections cover untracked files, tracked changes, unapproved files, nested Git repositories, and unreadable content. Cleanup can remove a symlink inside an allowed directory without following it.

Checks run before candidate output and deletion. Identical copies get another comparison after other checks. Use `--dry-run --explain` or JSON to inspect results without file contents. You can combine these permissions with `--include-detached`.

## Output and failures

Output follows the [branch output format](br.en.md#options-and-output) with paths in place of branch names.

- Previews query GitHub and the remote. Authentication, query, or initial inspection failures block deletion.
- `wt` never fetches automatically. If the latest commit is missing, run `git fetch origin` and preview again.
- Changed targets stay. A failed recheck stops cleanup. Individual deletion errors appear in the results and cleanup continues. **Completed deletions stand.** Avoid concurrent operations.

Results go to stdout and diagnostics and progress to stderr. Exit codes are `0` for success or no targets, `1` for failure, and `2` for invalid arguments.

[Audit logs](../audit-history.en.md) are optional.
