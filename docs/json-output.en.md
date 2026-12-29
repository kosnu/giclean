# JSON output for schema version 1

[日本語](json-output.md) | English

`br`, `wt`, `wt prune`, `batch br`, `batch wt`, and `repos` accept `--format json` or `--format text`. Explicit values override the [configured format](configuration.en.md). The default is `text`. Help, version, interactive selection, and individual confirmation ignore configured formats. No extra dependencies are required.

**`--format json` does not prevent deletion.** Use `--dry-run` to preview candidates.

```sh
giclean br --dry-run --format json
giclean br --format json
giclean wt -d 7 --dry-run --format json
giclean wt prune -d 7 --dry-run --format json
```

`--explain` adds no lines to JSON. See `decisions` for reasons.

## Output and exit status

Stdout contains one UTF-8 JSON object and a newline, even for empty results or partial failure. Bulk forced deletion reports `skipped` for protected targets. Inspection errors produce `inspection_failed` and an overall error without deletion. Progress and diagnostics go to stderr. Forced termination or write failure can truncate JSON.

| Code | Meaning |
| --- | --- |
| `0` | Success, including previews and empty results |
| `1` | Query, recheck, deletion, or output failure |
| `2` | Invalid arguments. Stdout stays empty and stderr explains the error |

Only `text` and `json` are valid. Duplicate flags, missing values, and explicit JSON with help cause errors. Global help and version use text. See the [machine-readable schema](json-schema-v1.json).

## Schema

Single-repository cleanup returns these fields. `null` means no value.

| Field | Type | Meaning |
| --- | --- | --- |
| `schema_version` | integer | `1` |
| `command` | string | `br`, `wt`, or `wt prune` |
| `dry_run` | boolean | Whether the command previewed candidates without deletion |
| `success` | boolean | Cleanup success. A stdout write failure may occur after this value is set |
| `decisions` | array | Last observed decision for each target |
| `executions` | array | Execution results, separate from decisions |
| `error` | object or null | Failure that stopped the run, with `code: "cleanup_failed"` and `message: string` |

Each entry in `decisions[]` describes an observation.

- `target` identifies the target as defined below.
- `eligibility` is `deletable`, `protected`, or `unknown`. An unknown state never grants permission.
- `reason_code` is a stable machine-readable decision code.
- `inspected_at` records the observation time as `{ "unix_seconds": integer, "nanoseconds": integer }`. Earlier times than the Unix epoch use `null`. The observation can become stale.
- `evidence` contains `merged_at`, `latest_activity`, and `cutoff` for the worktree waiting period comparison. Each uses the same timestamp format or `null` for unavailable or unqueried values.
- `detail` is an optional diagnostic string or `null`. Keep it out of automated decisions.

Each entry in `executions[]` describes a result.

- `target` identifies the same kind of target as in a decision.
- `outcome` is `candidate`, `deleted`, `failed`, `skipped`, or `not_attempted`.
- `reason_code` is `deletion_failed` for `failed` and `null` otherwise.
- `detail` is a deletion failure diagnostic string or `null`.

The target has one of these forms.

- Branch: `{ "kind": "branch", "name": string, "oid": string }`
- Worktree: `{ "kind": "worktree", "path": string, "branch": string | null, "oid": string }`
- Registration: `{ "kind": "registration", "name": string, "path": string, "oid": string }`

Combined `wt --dry-run`, `wt`, and `wt prune` report registrations. The recorded path identifies the worktree. Registration removal leaves the directory alone. An unverified OID is an empty string. `latest_activity` is the last registration metadata update and `merged_at` is `null`.

OID length follows Git's object format. Avoid assuming SHA-1. Worktree paths are absolute. JSON escapes quotes, backslashes, and control characters. Invalid UTF-8 in Git listings stops processing to prevent deletion under a substituted name.

## Interpret decisions and results

**Only `executions[].outcome == "deleted"` confirms deletion.**

- `deletable` records eligibility at inspection. Rechecks can change it.
- `candidate` marks a preview. Missing results after interruption never imply success.
- `failed` can mean configuration cleanup failed after ref deletion.

Partial failures retain results with `success: false` and `error: null` unless the whole run stops.

## Reason codes

Eligible targets use `merged`, `squash_included`, `virtual_merge_included`, `inactive_merged`, `stale_registration`, `registration_squash_included`, or `force_allowed` for explicit forced removal.

Protected targets use `protected_branch`, `branch_in_use`, `symbolic_branch`, `default_branch`, `not_merged`, `main_worktree`, `unborn_head`, `detached_head`, `bare_worktree`, `locked_worktree`, `prunable_worktree`, `current_worktree`, `git_operation`, `index_flags`, `local_changes`, `waiting_period`, or `recent_activity`.

Unknown states use `state_changed`, `target_missing`, `path_unavailable`, `no_verified_merge`, `inspection_failed`, `not_inspected`, or `registration_retained`.

An execution failure uses `deletion_failed`. A failure that stops cleanup uses `cleanup_failed`.

## Batch JSON

`batch br` and `batch wt` return `schema_version: 1`, `command`, `dry_run`, `success`, `repositories`, and `summary`.

- Each `repositories[]` entry includes `path`, `outcome`, and `report`. Outcomes are `succeeded`, `failed`, and `skipped`. The report contains standalone `br` or `wt` JSON, or `null` for skips and startup or recheck failures.
- `summary` counts `succeeded`, `failed`, `skipped`, and `discovery_errors`.

See `report.decisions` and `report.executions` for target results. Both `wt` and `batch wt` include existing worktrees and registrations. `--existing-only` limits output to existing worktrees.

## Repos JSON

The read-only command `giclean repos --format json` returns `schema_version: 1`, `command: "repos"`, `success`, and two arrays.

- `repositories[]` contains a canonical absolute `path` and a boolean `bare`.
- `errors[]` contains the failed `path` and a `message`. Invalid UTF-8 sets `errors[].path` to `null`.

Partial failure preserves discovered repositories. Exit codes are `0` for success, `1` for search failure, and `2` for invalid arguments.

## Compatibility

Required fields keep their types and meaning within a `schema_version`. Breaking changes increment the version. Ignore new optional fields and handle unfamiliar codes, outcomes, and target kinds conservatively.

Join results by `target` and use reason codes for decisions. Key and array order, whitespace, `detail` and `message` wording, and exact times can change.
