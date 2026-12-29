# Design

[日本語](design.md) | English

## Why giclean runs Git

Rust's standard library runs Git with argument arrays. Git handles authentication, credential helpers, SSH settings, worktree protection, and branch configuration removal. No external crates such as `git2` or `gix` are required. Only existing worktrees need the GitHub CLI.

The shared SSH command uses only fixed options, a validated user ID, and a URL hash.

When macOS selects `/usr/bin/git`, `xcrun --find git` locates the binary once to avoid repeated launcher calls. Linux, earlier wrappers or binaries on `PATH`, and failed lookups use normal Git invocation.

## Remote queries and history

`br` gets the default branch name and latest commit ID in one `git ls-remote --symref --exit-code origin HEAD` query. [`--symref`](https://git-scm.com/docs/git-ls-remote#Documentation/git-ls-remote.txt---symref) removes the separate `gh repo view` call in `gitcleanbr`.

Git receives `--no-lazy-fetch` to prevent automatic downloads of missing objects. Unsupported Git versions fail at startup. `GIT_NO_REPLACE_OBJECTS=1` prevents local replacement objects from changing merge decisions.

### Exact matches and virtual merges

For tips outside the merged history, `git rev-parse --revs-only` receives [three-dot notation](https://git-scm.com/docs/gitrevisions#_the_three_dot_symmetric_difference_notation), `tipOID...defaultOID`, to find merge bases. An exact match requires a unique base and a nonempty change between the base and tip. All changed paths, OIDs, and modes must match at one point on the default branch.

- `git diff-tree --stdin --raw -r -z --no-abbrev --no-renames` compares pairs of fixed trees. Batches of 128 tips avoid duplicate comparisons. Renames require both the deletion and the addition to match.
- Identical tree IDs skip the diff. Equal base and tip trees keep the branch. Equal default and base trees trigger a history search. Equal tip and default trees qualify when the change is nonempty.
- If the latest tree differs, `git rev-list --format=%H%x20%P%x20%T --no-commit-header --first-parent --ancestry-path baseOID..defaultOID` supplies past trees for comparison in groups of 128. Discarded side histories and partial matches at different times cannot qualify. A later revert leaves a past exact match valid.
- For more than 128 historical trees, the oldest state gets the first comparison. When needed, `git rev-list --objects --no-object-names defaultOID` excludes tips with missing required blobs. Deleted paths and gitlinks require no blobs. Mode changes still count. Blob presence alone cannot establish inclusion.

For first-parent commit `M` and its parent `P`, `br` checks whether their diff overlaps paths changed by tip `T`. If so, `git merge-tree --write-tree P T` must reproduce `M` exactly without conflicts, both with and without rename detection.

Batches of 128 pairs skip blob filtering. A temporary bare repository reads original objects through alternates and receives all writes. Git uses built-in text merge in isolation from external settings, replacements, and custom drivers. Shallow history and grafts disable this check.

[Raw diff](https://git-scm.com/docs/git-diff-tree#_raw_output_format) paths are NUL-delimited bytes. Git runs without relative display, external diffs, text conversion, or suppression of submodule changes. Checks validate OIDs, response counts, and correspondence with requests. Query failures and malformed replies stop cleanup before deletion. Patch similarity plays no role.

Results and object sets last for one run. Enumeration and storage cost time and memory in large repositories. Inspection leaves the original working tree, index, refs, and object store unchanged and never fetches automatically. Tip and worktree use get a final check before deletion.

## Batched branch deletion

Groups in branch name order contain up to 128 branches and 16 KiB of name arguments including terminators. Single branches get individual rechecks. Larger groups use one `git branch -D` call.

After ref locking, the `reference-transaction` hook runs a separate Git process at `prepared`. It rechecks each OID, HEAD, worktree use, and symbolic status. All OIDs must match and all candidates must remain unprotected.

The hook symlinks to the running executable. An exclusively created temporary directory with mode `0700` holds expected refs and check results. Its name includes the process ID, time, and sequence number. Exit paths clean up the directory.

Only the deletion command sets `core.hooksPath`. Existing executable hooks cause a fallback to individual processing. The parent process resolves Git to an absolute path before Git can change `PATH` for the hook.

- State changes or ref lock conflicts trigger individual rechecks for the group.
- Failed checks or invalid responses stop later groups and preserve completed results.
- Configuration failure after ref removal still counts as failure.

Ref updates and worktree creation lack a common lock. Races remain possible after the final check.

## SSH connections

For ordinary OpenSSH 6.7 or later on macOS and Linux, SSH remote queries use these options automatically.

| Option | Purpose |
| --- | --- |
| `ControlMaster=auto` | Reuse an existing connection or create one |
| `ControlPersist=60` | Keep the connection for 60 seconds after last use |
| `SendEnv=GIT_PROTOCOL` | Pass each query's Git protocol to the server even on reused connections |
| `ControlPath=/tmp/giclean-ssh-<uid>/cm-<url-hash>-%C` | Separate sockets by user and remote URL. `%C` distinguishes host, port, user, and other connection details |

The socket directory uses mode `0700` for owner-only access. Checks verify ownership, permissions, and absence of a symlink. OpenSSH manages sharing without a resident Rust process.

Explicit `GIT_SSH_COMMAND`, `GIT_SSH`, `GIT_SSH_VARIANT`, `core.sshCommand`, or `ssh.variant` settings disable automatic options. Unsupported OpenSSH versions or an unsafe socket directory also lead to normal Git connections. HTTPS and local remotes skip these options.

Automatic SSH queries default to v0 to save the round trip for [v2 `ls-refs`](https://git-scm.com/docs/protocol-v2#_ls_refs). Since v0 advertises every ref, v2 may suit large ref sets. Explicit [`protocol.version`](https://git-scm.com/docs/git-config#Documentation/git-config.txt-protocolversion) values in repository, global, or command settings take precedence. Git settings and remotes stay unchanged.

OpenSSH retains keys, host key verification, and `ProxyJump` settings. `giclean` leaves SSH and shell configuration untouched. Each run queries the remote for the default branch name and commit ID, even on a shared connection. The first connection still incurs setup time.

### Use existing connection settings

An explicit SSH command disables automatic options.

```sh
GIT_SSH_COMMAND=ssh giclean br --dry-run
```

Normal Git settings then apply. This example in `~/.ssh/config` shares connections with other Git commands.

```sshconfig
Host github.com
    ControlMaster auto
    ControlPersist 60
    ControlPath ~/.ssh/cm-%C
```

Use your actual host name. See the [OpenSSH manual](https://man.openbsd.org/ssh_config#ControlMaster) and [Git environment variables](https://git-scm.com/docs/git#Documentation/git.txt-codeGITSSHCOMMANDcode).

## Migration from gitcleanbr

Installation preserves `gitcleanbr`. After testing, you can update your dotfiles as shown. Pass `--dry-run` for previews.

```sh
gitcleanbr() { giclean br "$@"; }
```

## Background

- [Rust migration notes](https://chatgpt.com/space/page_9253f07aeb948191a99222be36b4ffd6)
- [Original gitcleanbr](https://github.com/kosnu/dotfiles/blob/1fd56078ea2032d5e769613c0632f90623101785/.zshrc#L64)
- Git [for-each-ref](https://git-scm.com/docs/git-for-each-ref) and [branch](https://git-scm.com/docs/git-branch)
- [Performance measurements](performance.en.md)

## Shared decisions

`decision::Decision` records the target, OID, observation time, reason code, and evidence. It classifies eligibility as `Deletable`, `Protected`, or `Unknown`. Unchecked targets, failures, and state changes remain distinct from unmerged changes. Missing evidence triggers no extra queries.

`RunReport` separates decisions and outcomes and retains collected results after failure. An observation requires a fresh check before deletion. `render` keeps display text separate from reason codes. See the [output contract](json-output.en.md).

## Protect worktrees in use

**Cleanup can delete a worktree in use.** `giclean` ignores processes and session history, including Codex sessions. Protect worktrees you need with `git worktree lock <path>`.

See the [Claude Code research](agents/claude-code.en.md) for historical context.
