# Claude Code research

[日本語](claude-code.md) | English

Current versions rely on [Git locks](../design.en.md#protect-worktrees-in-use) to protect worktrees. The findings below describe a past study of session detection.

The November 13, 2026 review for [issue #26](https://github.com/kosnu/giclean/issues/26) used public documentation only, without live installations, accounts, or sessions.

## Findings and limits

| Public documentation | Implication for giclean |
| --- | --- |
| [SDK `list_sessions()`](https://code.claude.com/docs/en/agent-sdk/python#list-sessions) lists past sessions with `cwd` and update times. `include_worktrees` includes related worktree history | History alone supports `Historical`. Incomplete paging or scope requires `Unknown` |
| The [return type](https://code.claude.com/docs/en/agent-sdk/python#return-type-sdksessioninfo) includes `summary` and `first_prompt` | Metadata can contain conversation content. A detector should process only required fields such as `cwd` and avoid collecting or logging full responses |
| [Hook inputs](https://code.claude.com/docs/en/hooks#common-input-fields) include `session_id` and current `cwd`. [SessionStart](https://code.claude.com/docs/en/hooks#sessionstart) covers starts and resumes. [SessionEnd](https://code.claude.com/docs/en/hooks#sessionend) marks termination. [Stop](https://code.claude.com/docs/en/hooks#stop) marks response completion | Start events can establish use. A response can end while the session continues. Missing, disabled, failed, or missed hooks cannot establish inactivity |
| [Hook paths](https://code.claude.com/docs/en/hooks#reference-scripts-by-path) track worktree and directory changes through `cwd`. `CLAUDE_PROJECT_DIR` retains the starting directory | The initial environment variable alone misses other working directories. Detection needs to cover each one |
| [SDK sessions](https://code.claude.com/docs/en/agent-sdk/sessions) retain conversation history for resumption | Neither history age nor presence establishes inactivity. Detection should avoid APIs that read conversation bodies |

## Open questions

- Can one interface cover CLI, Desktop, SDK, alternate homes, and remote use?
- Can hooks cover every session, crash, and concurrent resume?
- Can versions handle multiple directories, subagents, moves, symlinks, and missing paths while collecting only required fields?
- Which versions work, and how accurate and fast is detection in practice?

A future detector should keep targets on unsupported versions, parse or read failures, and uncertain scope with `Unknown` or `Err`. History alone calls for `Historical`. The detector should neither infer stale sessions nor clean locks.

Future tests should use synthetic fixtures based on public specifications and temporary Git repositories. Cases include active, idle, approval or input waits, history only, unknown states, errors, multiple directories, and changes after initial inspection. Tests should cover previews and rechecks before deletion. Issue #26 required no live Claude Code session.

[Issue #24 research](https://github.com/kosnu/giclean/issues/24#issuecomment-6821707702) explains the Codex safety policy. Issue #25 covers Codex detection and integration with `wt` separately.
