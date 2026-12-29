# giclean

日本語 | [English](README.en.md)

マージ済みのローカルブランチと不要な Git worktree を整理します。

## インストール

対応環境は macOS・Linux（x86_64、ARM64）、Git 2.47 以降です。Linux は glibc 2.39 以降が必要です。

1. [GitHub Releases](https://github.com/kosnu/giclean/releases) から環境に合うアーカイブと `SHA256SUMS` をダウンロードします。
2. `SHA256SUMS` でアーカイブを検証します。
3. 展開した `giclean` を `PATH` 上に置きます。

ソースからは次の手順でインストール・更新します。

```sh
rustup toolchain install
make install
```

## 使い方

**整理コマンドは既定で削除を実行します。**

1. リポジトリ内で `giclean br --dry-run --explain` を実行し、候補と保持理由を確認します。
2. 全候補を削除するには、`giclean br` を実行します。

**利用中でも worktree は削除される場合があります。** Codex などのプロセスやセッション履歴は確認しません。残す worktree は `git worktree lock <path>` で保護してください。

| コマンド | 用途 |
| --- | --- |
| [`giclean br`](docs/commands/br.md) | マージ済みのローカルブランチを整理 |
| [`giclean wt -d 3`](docs/commands/wt.md) | worktree と消失登録を整理 |
| [`giclean wt prune -d 3`](docs/commands/wt-prune.md) | 消失登録だけを整理 |
| [`giclean repos ~/dev`](docs/commands/batch.md#リポジトリの探索) | リポジトリを探索（削除なし） |
| [`giclean batch br --dry-run ~/dev`](docs/commands/batch.md) | 複数リポジトリのブランチ候補を確認 |
| [`giclean batch wt -d 3 --dry-run ~/dev`](docs/commands/batch.md) | 複数リポジトリの worktree 整理を確認 |

実体のある worktree の整理には github.com の `origin` と認証済みの [GitHub CLI（`gh`）](https://cli.github.com/) が必要です。自動 fetch は行いません。

## ドキュメント

- [設定ファイル](docs/configuration.md)
- [JSON 出力](docs/json-output.md) ・ [実行履歴](docs/audit-history.md)
- [開発・検証](CONTRIBUTING.md) ・ [設計](docs/design.md) ・ [速度検証](docs/performance.md)
- [Claude Code の調査](docs/agents/claude-code.md)
