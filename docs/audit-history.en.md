# Audit logs and recovery limits

[日本語](audit-history.md) | English

**Logging does not prevent deletion.** Logs are off by default.

1. Create a directory outside the deletion scope where other users cannot write.
2. Put `--audit-log` and a new filename before the subcommand on each run.

```sh
giclean --audit-log /private/logs/preview-001.jsonl br --dry-run
giclean --audit-log /private/logs/cleanup-001.jsonl wt -d 5
```

Logs use mode `0600`. Existing files, symlinks, and creation errors stop cleanup before deletion. Logs stay local without automatic rotation.

JSON Lines records include `schema_version: 1`, start time, command, `dry_run_token_present`, and final status. Check outcomes for deletions because `--dry-run` can be an argument value.

- `br` and `wt` record the OID and outcome of each target. Outcomes include `candidate`, `deleted`, `failed`, `skipped`, and `not_attempted`. Combined `wt` also records `kind: "registration"`.
- `batch` and standalone `wt prune` record only overall success or failure with `target_results_available: false`. The latter uses `wt-prune` as its command type. Use standalone `br` or `wt` with `--explain` for target details.
- Logs omit paths, repository and branch names, URLs, session and file contents, arbitrary arguments, and error text. Keep logs private because OIDs can identify commits.

The start record syncs before cleanup. Interruption or a failed final write can leave only that record. A failed write returns a nonzero status. **Deletions stand. Check the current state before retrying.**

## Recovery limits

Save important commits under separate refs or in a backup before deletion. Use new names and paths for manual recovery.

- Check `git cat-file -t <OID>` for the commit. Run `git branch <new-name> <OID>` to recreate a branch without its original name, tracking settings, or reflog.
- If objects remain, `git worktree add --detach <new-path> <OID>` restores tracked content. Ignored files, caches, the original index, and session state stay lost.
- `wt prune` saves no registration backup. Check objects and refs before creating a new worktree.
- Logs cannot restore garbage-collected objects, uncommitted work, or external data.

## Combine options

Specify `--config PATH` and `--audit-log PATH` once each before the subcommand, in either order. Processing starts after configuration validation and log creation. Values and paths after the subcommand follow normal argument rules.

```sh
giclean --config settings.conf --audit-log /private/logs/run-002.jsonl wt --dry-run
```

`br --interactive` and `wt --interactive` record results after selection. Cancellation succeeds with empty results and no deletion. A missing terminal causes failure without deletion.
