# 設定ファイル

標準の `~/.config/giclean/config.toml` を自動で読みます。絶対パスの `XDG_CONFIG_HOME` が設定されていれば、その配下の `giclean/config.toml` を使います。リポジトリ内の設定は暗黙に読み込みません。

```toml
# ~/.config/giclean/config.toml
path = ["/Users/me/dev", "/Users/me/other-projects"]
max-depth = 3
exclude = ["archived", "vendor"]
wt-days = 5
include-detached = true
format = "json"

[ignored]
regenerable = ["node_modules", "apps/web/node_modules"]
same-as-main = [".env", "apps/web/.env.local"]
```

```sh
giclean repos
giclean wt --dry-run --explain
giclean wt prune --dry-run
giclean batch wt --dry-run --explain
# CLI の明示値で設定を上書き
giclean wt --hours 24 --dry-run --explain --format text
# 今回だけ別ファイルを使う、または標準設定を読まない
giclean --config ./alternative.toml wt --dry-run
giclean --no-config wt -d 5 --dry-run
```

## 形式

標準は TOML です。旧来の `キー = 値` 形式は、`--config PATH` で拡張子が `.toml` でないファイルを明示した場合のみ引き続き使えます。旧形式に ignored 許可は追加しません。TOML の不明なキー・不正値・重複、読み取れない設定ファイルは処理開始前にエラーになります。標準ファイルがない場合は従来の動作です。

| キー | 対象 | 値 |
| --- | --- | --- |
| `format` | `br`, `wt`, `wt prune`, `repos`, `batch br`, `batch wt` | `text` または `json`（既定は `text`） |
| `path` | `repos`, `batch br`, `batch wt` | 探索ルートの配列。相対パスは設定ファイルの実体のあるディレクトリ基準 |
| `max-depth` | 同上 | 0 以上の整数 |
| `exclude` | 同上 | 除外ディレクトリの正確な basename の配列。glob やパスは不可 |
| `wt-days` / `wt-hours` | `wt`, `wt prune`, `batch wt` | 待機時間。正の整数でいずれか一つだけ指定 |
| `include-detached` | `wt`, `batch wt` | detached HEAD の検査を有効化する真偽値。既定は false |
| `ignored.regenerable` | 単体の `wt`、`batch wt --use-ignored-policy` | 再生成可能な相対パスの配列 |
| `ignored.same-as-main` | 単体の `wt`、`batch wt --use-ignored-policy` | 主 worktree と内容が完全一致する場合だけ削除を許可するファイルの相対パスの配列 |

同じ待機時間を、実体のある worktree はマージまたはそれより新しい活動後、消失登録は登録情報の最終更新後から数えます。
設定ファイルは一度だけ読み込み、batch の各プロセスには解決済みの CLI 引数を渡します。batch では `--use-ignored-policy` を明示した場合に限り設定の ignored 許可を適用します。

## 優先順位

項目ごとに **明示的な CLI 引数 > 選択された設定ファイル > 既存の既定値** です。`--config` は標準ファイル全体を置き換え、`--no-config` は標準ファイルを無効にします。

- CLI に探索パスが一つでもあれば、設定の `path` リスト全体を置き換えます。CLI の相対パスは実行ディレクトリ基準です。
- CLI の `--exclude` があれば、設定の除外リスト全体を置き換えます。
- CLI の `--days` / `--hours`（`-d` / `-h`）のどちらでも設定の待機時間を置き換えます。
- `--include-detached` / `--no-include-detached` は設定を今回だけ上書きします。
- `--format text` / `--format json` は設定を今回だけ上書きします。help・version・対話選択（`--interactive`）・個別確認（`--review-retained`）には設定の `format` を適用しません。対話操作は明示的な `--format json` と併用できません。
- `--allow-ignored` は再生成可能なパスへの追加、`--allow-ignored-if-same-as-main` は同一ファイル条件への追加です。完全一致条件を優先し、`--no-ignored-policy` は設定内の ignored 許可のみ無効化します。
- 未設定なら探索は `.`、深さ 3、追加の除外なし。 worktree の待機時間・ignored 許可には既定値を追加しません。
- 設定値は CLI で上書きしていても検証します。対象外のコマンドには適用しません。help はコマンドを実行しません。

## 安全性

ignored 許可は利用者自身が [設定の条件](commands/wt.md#ignored-ファイルを許可する場合) を理解したうえで追加してください。すべての単体 `wt` と、明示的に選択した batch に適用されるので、再生成できるパスか主 worktree に同一コピーのあるファイルに限定します。`--execute`、`--dry-run`、個別破棄や履歴損失の許可は保存できません。
batch と `wt prune` の実行モードは引き続き毎回明示してください。設定だけで統合削除の実行範囲は拡大しません。
`br` / モード無指定の `wt` の従来の削除範囲は変わりません。`wt` の統合整理は `--execute` を明示します。候補確認には必ず `--dry-run --explain` を指定してください。保護対象、no-fetch、保守的な削除判定、削除直前の再検査は維持します。
