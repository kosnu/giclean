# giclean

[日本語](README.md) | English

Use `giclean` to remove merged local branches and Git worktrees you no longer need.

## Install giclean

Use Git 2.47 or later on macOS or Linux with x86_64 or ARM64. Linux requires glibc 2.39 or later.

Follow these steps to install or update.

1. Download your archive and `SHA256SUMS` from [GitHub Releases](https://github.com/kosnu/giclean/releases).
2. Verify the archive against `SHA256SUMS`.
3. Extract `giclean` to a directory on your `PATH`.

To install or update from source, run these commands.

```sh
rustup toolchain install
make install
```

## Preview and run cleanup

**Cleanup commands delete by default.**

1. Run `giclean br --dry-run --explain` in your repository to preview candidates and see why branches stay.
2. To delete all candidates, run `giclean br`.

**Cleanup can delete a worktree in use.** `giclean` ignores processes and session history, including Codex sessions. Protect worktrees you need with `git worktree lock <path>`.

| Command | Purpose |
| --- | --- |
| [`giclean br`](docs/commands/br.en.md) | Remove merged local branches |
| [`giclean wt -d 3`](docs/commands/wt.en.md) | Remove worktrees and stale registrations |
| [`giclean wt prune -d 3`](docs/commands/wt-prune.en.md) | Remove only stale registrations |
| [`giclean repos ~/dev`](docs/commands/batch.en.md#find-repositories) | Find repositories without deleting anything |
| [`giclean batch br --dry-run ~/dev`](docs/commands/batch.en.md) | Preview branch cleanup across repositories |
| [`giclean batch wt -d 3 --dry-run ~/dev`](docs/commands/batch.en.md) | Preview worktree cleanup across repositories |

Existing worktrees require an `origin` on github.com and an authenticated [GitHub CLI (`gh`)](https://cli.github.com/). `giclean` never fetches automatically.

## Documentation

- [Configuration](docs/configuration.en.md)
- [JSON output](docs/json-output.en.md) and [audit logs](docs/audit-history.en.md)
- [Development and testing](CONTRIBUTING.en.md), [design](docs/design.en.md), and [performance measurements](docs/performance.en.md)
- [Claude Code research](docs/agents/claude-code.en.md)
