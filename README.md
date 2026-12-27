# giclean

Git のお掃除コマンドです。

## インストール

macOS / Linux 対応。実行には Git 2.47 以降が必要です。

[GitHub Releases](https://github.com/kosnu/giclean/releases) から OS・CPU に合う `.tar.gz` をダウンロードし、展開した `giclean` を PATH の通ったディレクトリに配置します。macOS / Linux ともに x86_64 / aarch64（ARM64）向けを配布します。Linux 版は glibc 2.39 以降が必要です。

同じリリースの `SHA256SUMS` でファイルの整合性を確認できます。バージョンは `giclean --version` で確認します。

ソースからのビルド・インストールには [`rust-toolchain.toml`](rust-toolchain.toml) で指定した Rust を使用します。

```sh
rustup toolchain install
make install
```

## 更新

配布バイナリを使っている場合は、[GitHub Releases](https://github.com/kosnu/giclean/releases) から更新したいリリースの OS・CPU に合う `.tar.gz` をダウンロードします。同じリリースの `SHA256SUMS` で整合性を確認し、展開した `giclean` で配置済みのバイナリを置き換えます。

ソースからインストールした場合は、ソースを更新したうえで、そのディレクトリで再インストールします。

```sh
make install
```

`make install` は `cargo install --path . --locked` を実行します。毎回ビルド・インストールするため、通常は `--force` は不要です。

更新後はバージョンを確認します。

```sh
giclean --version
```

## 使い方

整理したいリポジトリ内で実行します。

```sh
giclean br --dry-run  # 削除候補を確認
giclean br  # 確認なしで削除
giclean wt -d 3 --dry-run  # worktree と消失登録をまとめて確認
giclean wt -d 3  # 安全確認できた worktree と消失登録を整理
giclean wt prune -d 3  # 消失登録だけ整理
giclean --help
```

`origin` の最新の既定ブランチにマージ済みのローカルブランチを削除します。
通常のマージに加え、squash などで変更した全パスの内容・権限が、既定ブランチの現在または過去の同一コミットで完全一致するブランチも対象です。過去の比較は第一親の履歴を使い、取り込み後に同じファイルが更新・取り消しされた場合も対象にします。変更パスの一致で判定できない場合は、隔離した一時領域での競合しない仮想マージが過去のコミットのツリー全体と完全一致することでも取り込みを判定します。未取り込みの追加変更がある場合は保持します。
`main` / `master` / `production`、既定ブランチ、使用中のブランチは保持します。
自動 fetch は行いません。最新コミットが未取得の場合は `git fetch origin` 後に再実行してください。

`wt` の実体のある worktree の整理は、GitHub の PR マージ日時と worktree の最終更新日時のうち、新しい方から指定時間が経過した linked worktree を削除します。マージ後にファイルの更新や Git 操作があれば、その時点から数え直します。通常のマージ・squash・fast-forward に対応し、取り込み済みかどうかも Git で検査します。

実体のある worktree の整理には、github.com の `origin` と認証済みの [GitHub CLI (`gh`)](https://cli.github.com/) が必要です。マージ日時が不明なもの、現在の worktree、主 worktree、ロック済み、未コミット変更・未追跡ファイル・ignored ファイルがあるものは保持します。ユーザー管理の `~/.config/giclean/config.toml` の `[ignored]`で再生成可能なパスや主 worktree と同一内容のファイルだけを許可できます。ブランチ自体は削除しません。消失登録は登録情報の最終更新から待機時間を数え、Git の登録メタデータのみを削除します。非対話の整理コマンドは既定で実行し、`--dry-run` を指定すると候補確認のみになります。単体・batch の `wt` は既定で実体と消失登録の両方を扱い、`--existing-only` で実体のみに限定できます。読み取りだけの利用はアクティビティとして検出できません。詳しい判定条件は [wt の仕様](docs/commands/wt.md)を参照してください。

## 旧バージョンからの移行（破壊的変更）

| 以前の呼び出し | 同じ動作を維持する呼び出し |
| --- | --- |
| `giclean br --execute` | `giclean br` |
| `giclean wt -d 3`（旧・実体のみ） | `giclean wt -d 3 --existing-only` |
| `giclean batch wt -d 3 --execute ~/dev`（旧・実体のみ） | `giclean batch wt -d 3 --existing-only ~/dev` |
| `giclean batch wt -d 3 --include-registrations --execute ~/dev` | `giclean batch wt -d 3 ~/dev` |

batch のプレビューも同様に、旧来の範囲だけを見る場合は `--existing-only` を追加してください。
`--execute` と旧 `--include-registrations` は廃止されました。非対話コマンドはモード無指定で実行するため、確認だけの呼び出しには必ず `--dry-run` を付けてください。既存の alias / スクリプトは上記のように更新し、削除実行前に同じ対象範囲の `--dry-run` で確認してください。設定から実行モードは指定できません。

## ドキュメント

- [br の仕様・出力・制約](docs/commands/br.md)
- [wt の仕様・出力・制約](docs/commands/wt.md)
- [消失した worktree 登録だけの整理: wt prune](docs/commands/wt-prune.md)（履歴損失を許可する場合のみ `--allow-squash-history-loss`）
- [設計・SSH 接続・背景資料](docs/design.md)
- [開発・検証手順](CONTRIBUTING.md)

## JSON 出力

`--format json` で判定理由と実行結果を機械可読形式で出力できます。`--dry-run` と併用できます。仕様と互換性方針は [JSON 出力](docs/json-output.md) を参照してください。

### 複数リポジトリの探索

```sh
giclean repos ~/dev --max-depth 4 --exclude node_modules --exclude vendor
giclean repos ~/dev/project-a ~/dev/project-b --max-depth 0
```

`repos` は読み取り専用で、fetch・削除はしません。パス未指定時は現在のディレクトリを探索します。
指定したルートを深度0とし、既定では深度3まで調べます。入れ子のリポジトリも探索対象です。
`--exclude NAME` はディレクトリ名の完全一致で、複数回指定できます（globではありません）。
指定ルート自体にも除外が適用されます。`--` の後は `-` で始まるパスも指定できます。

探索中に見つかったシンボリックリンクと `.git` 内部は辿りません。
リンクをルートに直接指定した場合はエラーになります。指定ルートの親パスは通常どおり解決します。
linked worktreeは正規化した共通Gitディレクトリで重複排除し、探索範囲内の通常のメインworktreeを優先します。
そのため、メインworktreeが探索範囲外の場合は発見したlinked worktreeを代表として表示します。
bareリポジトリは `bare:` として表示し、その内部は探索しません（`br` / `wt` の実行対象ではありません）。
一覧のパスは制御文字をエスケープした引用符付き表記です。
探索エラーは標準エラーに出力し、他のパスの探索を続行したうえで終了コード1を返します。
`repos --format json` で機械可読の探索結果を取得できます。
## 複数リポジトリの一括処理

`giclean batch br --dry-run ~/dev` で複数リポジトリをまとめて確認し、`--dry-run` を外して実行します。`batch wt --days 3 --dry-run ~/dev` も利用できます。`batch wt` は通常の `wt` と同じく消失登録も整理します。`--existing-only` で実体のみに限定でき、`--use-ignored-policy` で設定の ignored 許可を明示的に適用します。`batch br` / `batch wt` とも `--format json` に対応します。探索深度・除外・エラー分離などの仕様は [一括クリーンアップ](docs/commands/batch.md) を参照してください。

実行履歴は opt-in です。[保存方針と復旧の限界](docs/audit-history.md)を参照してください。
## 設定ファイル

探索パス・除外・待機時間・出力形式の既定値と ignored 許可リストは[設定ファイル](docs/configuration.md)を参照してください。
