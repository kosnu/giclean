# Remove stale worktree registrations with `wt prune`

[日本語](wt-prune.md) | English

**Cleanup deletes registrations by default.** Preview with `--dry-run`. The wait starts at the last registration update. Use `-d` or `--days`, `-h` or `--hours`, or [configure](../configuration.en.md) `wt-days` or `wt-hours`.

`giclean` ignores processes and session history, including Codex sessions. Protect worktrees you need with `git worktree lock <path>`.

```sh
giclean wt prune -d 3 --dry-run  # Preview registrations
giclean wt prune -d 3            # Remove without confirmation
giclean wt prune -d 3 --all-or-nothing --dry-run  # Stop if any registration must stay
```

## Which registrations qualify

Only registrations Git marks `prunable` qualify. Files, branches, commits, valid registrations, and locked registrations stay. Only `--allow-squash-history-loss` queries the latest default branch on `origin`. No mode requires `gh` or fetches automatically.

Normal cleanup keeps registrations in these cases.

- The waiting period has yet to expire.
- Git cannot verify that remaining refs preserve the commits and history. A squash that preserves only content is insufficient by default.
- The index contains staged changes, metadata is missing, corrupt, or unreadable, or a Git operation is active or uncertain.
- Checks disagree or cannot establish safety.

By default, cleanup removes eligible registrations and skips the rest. `--all-or-nothing` stops the entire run if any registration must stay. The old `--skip-retained` flag is optional. Structural inconsistencies or contradictory inspection results always stop cleanup. A directory that lost its `.git` file can lose its registration. The directory stays.

Normal sparse checkout and references to Codex local environments are acceptable. Unprotected fetched commits, worktree configuration that points to external settings or other paths, and unsupported data such as split indexes prevent removal. Keep configuration files intact.

## Allow history loss after a squash merge

**Use `--allow-squash-history-loss` only if you accept losing access to the original commits.** Git garbage collection can remove unreachable commits.

```sh
giclean wt prune -d 3 --allow-squash-history-loss --dry-run
giclean wt prune -d 3 --allow-squash-history-loss
```

Only expired, prunable detached HEAD registrations qualify. Every changed path must match in content and mode at one point in the default branch's first-parent history on `origin`. PRs, patch similarity, and virtual merges play no role. A missing local copy of the latest commit blocks this exception.

- Candidate output lists IDs for the tip and ancestors that remaining refs might lose. The command saves no backup of IDs or history.
- Unique reflog, `ORIG_HEAD`, or `FETCH_HEAD` history outside the ancestry of `HEAD` and remaining refs prevents removal. So do partial matches, empty changes, staged changes, operations in progress, repository mismatches, and unverifiable metadata.
- If the remote query fails, selective cleanup can still remove normally reachable registrations. Registrations that require remote evidence stay.
- Before removal, the command rechecks registrations, indexes, refs, the latest default branch, and evidence of inclusion. This mode rejects Git environment variables that can redirect repository access.

## Force deletion

**Forced removal can discard unique history, staged content, and verified merge progress without confirmation.** Without a name, it targets all eligible registrations. Without a specified or configured waiting period, it skips the wait.

```sh
giclean wt prune -d 3 --force registration-name --dry-run
giclean wt prune -d 3 --force registration-name
giclean wt prune --force
```

Use the registration name in the preview. The preview shows retention reasons, unique commit counts, staged and conflicted path counts, and merge state. Forced removal reports `HEAD`, unreachable commit IDs, index and merge summaries, and deletion scope. Unverified data stays unknown. File contents stay private.

Only identifiable, prunable registrations past the waiting period qualify. Unverified metadata, unreadable indexes, unsupported Git operations, and locks prevent deletion.

- The command rechecks, isolates, and removes only selected registrations. Working directories, branches, and other registrations stay. Recovery of indexes, merge progress, reflogs, and unreachable commits is uncertain.
- `--force` excludes `--skip-retained`, `--all-or-nothing`, and `--allow-squash-history-loss`.
- A partial failure reports the recovery location.

## Retained registrations and failures

- Wait for the deadline. Save needed commits on a surviving branch and verify them before retrying.
- For damaged registrations, review Git repair options.
- Interruptions can leave registrations isolated or deleted. Stop other Git operations and worktree creation or moves. Check registrations and the reported recovery location before retrying. Automatic restoration could overwrite new registrations.

Deleted registration metadata has no backup. See [recovery limits](../audit-history.en.md#recovery-limits).

`batch` excludes `wt prune`. Use `--explain` for retention reasons, `--format json` for decisions and results, and `giclean wt prune --help` for options. The equivalent `giclean wt-prune` alias warns on stderr.
