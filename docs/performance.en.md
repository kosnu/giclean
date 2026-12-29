# Performance measurements

[日本語](performance.md) | English

These measurements date to November 3, 2026 JST. They describe past runs and give no guarantee for current versions. The tests used release builds on macOS with Apple Silicon, Git 2.54.0, and Rust 1.89.0. Timings exclude setup, builds, post-run checks, and trace collection. Deletions ran only in temporary repositories.

The squash, identical-tree, and history comparisons used one warmup and seven alternating `br --dry-run` runs per version. Pipes captured output. Local tests used temporary repositories with bare origins.

## SSH connection sharing

### Conditions

- In `savings`, `br --dry-run` with 49a213b and automatic [SSH sharing](design.en.md#ssh-connections) found zero candidates among 18 branches, 16 in use.
- Only the new binary shared a connection. Normal settings were `ControlMaster=false` and `ControlPersist=no`.
- After one warmup each, the test closed the connection and timed one fresh connection and five alternating runs per version.

### Results

| Version | First connection in seconds | Median of next 5 in seconds | Range of next 5 in seconds |
| --- | ---: | ---: | ---: |
| Before | 2.494 | 2.350 | 2.326 to 2.491 |
| After | 2.540 | 0.869 | 0.831 to 0.882 |

Reuse cut median elapsed time by about 63%. Median `git ls-remote` time fell from 2.250 to 0.763 seconds. First connection times were similar.

All 14 runs including warmups succeeded with one remote query each. Candidates, refs, HEAD, worktree layout, and working changes matched. The test closed its connection afterward. See [SSH design](design.en.md#ssh-connections) and integration tests for safety checks.

These runs had zero candidates. After 60 seconds of inactivity, the next run needs a new connection.

## Batch comparisons for exact squash matches

The baseline used the initial exact match implementation. The second version grouped comparisons.

### Conditions

The default branch added 100 paths to 1,000 shared files. Each tip added one path with different content for unmerged branches or matching content for squashed branches.

### Results

| Branches | Median before in seconds | Median after in seconds | Candidates in both |
| --- | ---: | ---: | ---: |
| 20 merged | 0.327 | 0.327 | 20 |
| 10 unmerged | 0.445 | 0.130 | 0 |
| 100 unmerged | 3.689 | 0.174 | 0 |
| 10 squashed | 0.563 | 0.248 | 10 |

For 100 unmerged branches, time fell 95%. The 100 `merge-base` and 200 `diff-tree` calls became two `rev-parse` calls and one `diff-tree --stdin` call. Identical comparisons fell from 100 to one.

Every run succeeded with matching candidate counts, unchanged tips and working trees, no `FETCH_HEAD`, and one remote query. Normally merged branches skipped the additional check. Final rechecks still ran individually.

Timing excludes SSH. See [history checks](design.en.md#remote-queries-and-history) and [verification](../CONTRIBUTING.en.md#verify-changes).

## Skip diffs for identical trees

The comparison used 40bd56a and a version that skipped diffs for identical trees.

- Unmerged tips added one path to 1,000 shared files. The default tree matched the base. For exact matches, 10 distinct commits and the default branch shared a tree with 50,000 paths added to an empty base.
- The mixed case used 1,000 shared files, four tips matching the default tree, and eight unmerged tips requiring diffs.

| Branches | Median before in seconds | Median after in seconds | Candidates in both |
| --- | ---: | ---: | ---: |
| 100 unmerged, no net change on default | 0.163 | 0.138 | 0 |
| 10 exact matches, 50,000 paths | 0.320 | 0.226 | 10 |
| 20 merged | 0.316 | 0.316 | 20 |
| 4 exact matches and 8 unmerged | 0.168 | 0.168 | 4 |

Elapsed time fell by about 15% for 100 unmerged branches and 29% for 10 exact matches. Both cases went from one `diff-tree` call to zero. Merge base and tree ID lookups and final rechecks remained.

All candidate output matched. Tips, working changes, and worktree layout stayed unchanged. No run created `FETCH_HEAD`. Traces showed one remote query per run for both versions. Local savings leave SSH and authentication latency unchanged.

## Five rounds of end-to-end measurements

The targets covered connection through deletion. Each sample had to take under 2 seconds on first connection and under 1 second on reuse. **All four cases met the reuse target. First connections missed the target in two cases.**

1. On macOS, the median of 15 `/usr/bin/git --version` calls was about 12 ms. The same Git binary selected by `xcrun --find git` took about 3 ms. Resolving the Apple launcher once cut median time for 20 deletions on reuse from about 1.30 to 0.96 seconds.
2. Separate first connections to the `giclean` remote took about 1.76 to 1.78 seconds for v0 queries and 1.93 to 1.96 for v2. Automatic SSH settings adopted v0 while preserving overrides.
3. `SendEnv=GIT_PROTOCOL` passed each query's protocol over shared connections. To avoid sharing connections across versions, the next measurement covered only the changed version with new and reused connections separately. Integration tests checked SHA-1, SHA-256, and explicit settings.
4. The `savings` remote had more refs. Reused queries took about 0.57 to 0.59 seconds with v0 and 0.75 to 0.78 with v2. One initial v0 query alone took about 2.26 seconds.
5. Final measurements followed all checks and a release build. Every sample had to meet the target for its case.

### Final conditions

- Normal `giclean br` runs used temporary repositories and the real GitHub remote `ssh://git@github.com:22/kosnu/giclean.git`. No deletion ran in existing repositories.
- Remote HEAD was `4f022bc8b1f2e53fcb8bfa7e3e830a615903a1ce` with 20 files. The earlier 50,000-path fixture used a local origin.
- Unmerged tips added missing paths to the target. Exact matches branched from its parent with distinct commits and the same tree as the target. Merged branches pointed to its parent. The mixed case had four matches and eight unmerged branches.
- Each case included three first connections with the shared connection closed before each run, then five reused connections. All samples counted. DNS and OS caches stayed intact.
- Timings covered process start to exit. Pipes captured stdout and stderr. Setup, branch restoration, checks, and traces fell outside timing. No builds or tests ran concurrently.

### Final results

All times are in seconds.

| Case | Three first connections | Median of five reused connections and maximum | Result |
| --- | --- | ---: | --- |
| 100 unmerged, 0 deleted | 2.300, 1.877, 1.939 | 0.648, max 0.654 | First missed |
| 10 exact matches deleted | 1.917, 1.918, 1.949 | 0.724, max 0.735 | Passed |
| 20 merged deleted | 2.027, 2.002, 2.088 | 0.787, max 0.791 | First missed |
| 4 matches deleted, 8 unmerged kept | 1.876, 1.880, 1.902 | 0.661, max 0.663 | Passed |

Every run produced expected deletions and remaining branches, unchanged HEAD and working changes, and no `FETCH_HEAD`. Separate traces showed one v0 remote query per case and 0, 10, 20, and 4 deletion commands respectively. At that point `make check` passed 56 tests. `make build` and whitespace checks passed. Remote CI results remained unchecked.

## Batched deletion with protection

The test compared individual deletion at cb30766 with batched deletion that rechecks locked refs.

Both versions ran in alternating order with the same remote, HEAD, and measurement conditions as above.

The table compares maximum times in seconds for individual and batched deletion, in that order.

| Case | First connection | Reused connection |
| --- | ---: | ---: |
| 100 unmerged, 0 deleted | 2.292 to 2.231 | 0.664 to 0.664 |
| 10 exact matches deleted | 1.931 to 1.885 | 0.729 to 0.674 |
| 20 merged deleted | 2.007 to 1.870 | 0.836 to 0.654 |
| 4 matches deleted, 8 unmerged kept | 1.879 to 1.878 | 0.678 to 0.728 |

For 20 deletions on reuse, the median fell about 19%, from 0.795 to 0.643 seconds. Traces showed 40 Git calls for final checks and deletion falling to two, with one remote query per run. The 100 unmerged branches skipped deletion and missed the first connection target at 2.231 seconds. Network variation affected small candidate sets. Some cases took longer.

Checks covered output, remaining refs, unchanged HEAD and working changes, and the absence of `FETCH_HEAD`. Separate temporary integration tests covered races, existing hooks, and inspection errors. See [ref locks and concurrent worktree use](design.en.md#batched-branch-deletion).

## Search for historical exact matches

The baseline was a release build of the working tree just before the search change. Deletion criteria stayed the same.

Only the four-branch case used an existing repository with a reused SSH connection to GitHub at remote HEAD `b1452444c93378e17e8d5cb63d9a6a87d62303a8`. Other cases used temporary repositories with a local bare origin and 1,000 shared files.

In histories of 1,000 commits, each branch added one path since the base. The 10 included branches matched at the first commit, followed by unrelated changes and a final update to the same paths. Blobs for the 100 unmerged branches never appeared in default branch history.

Times are medians and ranges in seconds.

| Case | Before | After | Candidates in both |
| --- | ---: | ---: | ---: |
| 4 branches, reused SSH | 0.717, 0.706 to 0.762 | 0.699, 0.684 to 0.710 | 4 |
| 20 merged, local origin | 0.121, 0.120 to 0.142 | 0.124, 0.122 to 0.137 | 20 |
| 10 current matches, local origin | 0.097, 0.096 to 0.108 | 0.097, 0.095 to 0.115 | 10 |
| 10 past matches, 1,000 commits | 0.206, 0.203 to 0.208 | 0.180, 0.179 to 0.184 | 10 |
| 100 unmerged, 1,000 commits | 0.362, 0.358 to 0.365 | 0.274, 0.272 to 0.283 | 0 |

Ten historical matches took 13% less time and 100 unmerged branches took 24% less. Normal merges and current matches changed little.

For 100 unmerged branches, `diff-tree` calls fell from 10 to two and `rev-list` calls rose from one to two. For 10 past matches, the oldest state sufficed and `diff-tree` calls fell from three to two. For four branches, reuse of branch diffs cut calls from nine to five. Both versions queried the remote once per run.

All candidate names and counts matched. Tips, HEAD, worktree layout, working changes, and `FETCH_HEAD` stayed unchanged. No deletion ran in existing repositories. At that point `make check` passed 73 tests and `make build` succeeded.

Timing excludes initial SSH and deletion. Comparisons continue when required objects exist in history. Repository size affects enumeration and storage costs.

## Git object queries and measurement stability

Batched commit, tree, and parent lookups skip repeat scans of empty ranges and one generation at the default tip. Forced branch deletion shares initial repository and origin queries and still rechecks before deletion. Unchanged commit IDs and reflog diff summaries avoid repeat calculations.

The comparison against ab73b6c used isolated repositories with local origins on Mac arm64. Median time for 100 unmerged branches fell 13%, from 100 to 87 ms. The mixed case fell from 84 to 79 ms. Three other cases changed little.

For 20 forced deletions over six paired runs, preview time fell from 900 to 256 ms and execution time from 1,974 to 968 ms. Timing excluded ref restoration and SSH. Remaining refs matched on every run.

CI warms up each version twice per case and balances the order across 12 alternating pairs. A regression must exceed both 30% and 30 ms in median time. If the first block exceeds both thresholds, CI adds 12 pairs and checks the median across all 24 pairs.
