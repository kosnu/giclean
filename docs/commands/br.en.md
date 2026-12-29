# Remove merged local branches with `br`

[日本語](br.md) | English

**Noninteractive cleanup deletes without confirmation.** Preview with `--dry-run` anywhere in the repository, including a linked worktree. Remove obsolete `--execute` flags.

```sh
giclean br --dry-run --explain  # Preview candidates and reasons for keeping branches
giclean br --interactive        # Select candidates and enter yes to confirm
giclean br                      # Delete without confirmation
```

## Which branches qualify

A local branch qualifies against the latest default branch on `origin` if any condition holds.

- A normal merge includes the tip.
- All changed paths match in content and mode at one point in current or past history.
- A conflict-free virtual merge of the tip into a first parent exactly reproduces the corresponding first-parent commit.

**Past matches count even after a revert or an independent identical change.** Partial matches and extra unmerged changes stay. See [history checks](../design.en.md#remote-queries-and-history) for empty changes, discard drivers, and rename detection.

Normal cleanup keeps these branches.

- `main`, `master`, `production`, and the default branch on `origin`.
- Branches in use in any worktree.
- Branches whose inclusion is uncertain or whose tip or use changes during inspection.

Remote branches and worktree directories stay intact. Deleting a local branch removes its configuration and reflog. See [recovery limits](../audit-history.en.md#recovery-limits).

## Options and output

| Option | Effect |
| --- | --- |
| `--dry-run` | Preview candidates without deleting them |
| `--explain` | Show decisions, reasons, and results. Deletion still runs by default |
| `--interactive` | Select space-separated numbers in a terminal. Blank input, `q`, EOF, or declining confirmation cancels the operation |
| `--force [NAME]` | Include unmerged branches. Specify a name to target one branch |
| `--format json` | Return [JSON output](../json-output.en.md) |
| `--help` | Show help |

`--interactive` excludes `--dry-run`, JSON output, and pipes. Selection preserves protections. A branch that changes before deletion stays.

Typical output includes `candidate: <branch>`, `<branch>: deleted`, and `<branch>: failed (<reason>)`. Reasons and diagnostics appear in English. Without `--explain`, an empty result produces no output.

### Force deletion

**Without a name, `--force` deletes all eligible branches without confirmation, including unmerged branches.** Recovery of refs and reflogs is uncertain.

```sh
giclean br --force topic --dry-run
giclean br --force topic
giclean br --force  # All eligible branches
```

Output includes the tip, tip and reflog IDs unreachable from the latest default branch on `origin`, and diff counts between tips. Counts alone cannot prove inclusion. File contents and commit messages stay private.

Protected branches, the default branch, branches in use, and branches of uncertain identity stay. A state change stops cleanup. `--force` excludes `--interactive` and `batch`.

## Failures

- Previews query the remote. Connection failure, an unknown default branch, a bare repository, or uncertain state blocks cleanup.
- `br` never fetches automatically. If the latest commit is missing, run `git fetch origin` and preview again.
- Individual deletion errors appear in the results. A failed recheck stops cleanup. **Completed deletions stand.**
- Avoid concurrent Git operations to prevent races.

Results go to stdout. Progress and diagnostics go to stderr. Exit codes are `0` for success or no candidates, `1` for query, inspection, or deletion failure, and `2` for invalid arguments.

[Audit logs](../audit-history.en.md) are optional.
