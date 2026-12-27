# giclean

マージ済みのローカルブランチや使い終わった Git worktree を整理する CLI。

## インストール

macOS / Linux（x86_64・ARM64）、Git 2.47 以降に対応。Linux は glibc 2.39 以降が必要です。

[GitHub Releases](https://github.com/kosnu/giclean/releases) から環境に合うバイナリをダウンロードし、`SHA256SUMS` で検証し、展開した `giclean` を PATH に配置します。更新時も同様です。

ソースからのインストール・更新：

```sh
rustup toolchain install
make install
```

## 使い方

**削除コマンドは指定なしで実行します。`--dry-run` を付けると削除せず確認できます。**

| コマンド | 用途 |
| --- | --- |
| [`giclean br`](docs/commands/br.md) | マージ済みのローカルブランチを整理 |
| [`giclean wt -d 3`](docs/commands/wt.md) | worktree と消失登録を整理 |
| [`giclean wt prune -d 3`](docs/commands/wt-prune.md) | 消失登録だけを整理 |
| [`giclean repos ~/dev`](docs/commands/batch.md#リポジトリの探索) | リポジトリを探索（削除なし） |
| [`giclean batch br --dry-run ~/dev`](docs/commands/batch.md) | 複数リポジトリのブランチ整理を確認 |
| [`giclean batch wt -d 3 --dry-run ~/dev`](docs/commands/batch.md) | 複数リポジトリの worktree 整理を確認 |

`wt` の実体を整理するには github.com の origin と認証済みの [GitHub CLI (`gh`)](https://cli.github.com/) が必要です。未取り込みの変更や使用中の対象は保持します。自動 fetch は行いません。

## ドキュメント

- [設定ファイル](docs/configuration.md)
- [JSON 出力](docs/json-output.md) ・ [実行履歴](docs/audit-history.md)
- [開発・検証](CONTRIBUTING.md) ・ [設計](docs/design.md)
