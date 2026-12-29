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

[repositories."/Users/me/dev/project".ignored]
use-gitignore = true
same-as-main = ["apps/api/.env"]
exclude = [".env.production", "secrets"]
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
| `repositories."<絶対パス>".ignored` | 同上 | 主 worktree の絶対パスで指定。全 worktree にグローバル設定と追加適用 |
| `use-gitignore` / `exclude`（リポジトリ別） | 同上 | 追跡済み `.gitignore` による自動許可（既定 false）とその除外相対パス |

待機時間の起点は [wt](commands/wt.md#実体のある-worktree-の条件) と [wt prune](commands/wt-prune.md) を参照してください。batch は設定を一度読み、解決済みの引数を各プロセスへ渡します。

## 優先順位

項目ごとに **明示的な CLI 引数 > 選択された設定ファイル > 既存の既定値** です。`--config` は標準ファイル全体を置き換え、`--no-config` は標準ファイルを無効にします。

- 探索パス・除外リスト・待機時間は、CLI で指定すると設定値全体を置換。CLI の相対パスは実行ディレクトリ基準。
- `--include-detached` / `--no-include-detached`、`--format text` / `--format json` は今回だけ上書き。help・version・対話操作には設定の format を適用しません。対話操作と明示的な JSON は併用不可。
- ignored 許可は例外的に追加方式です。[許可条件](commands/wt.md#ignored-ファイルを許可する場合)を参照してください。
- 未設定時は探索ルート `.`、深さ3、追加除外なし。待機時間・ignored 許可の既定値はなし。
- 上書きする設定値も検証し、対象外コマンドには適用しません。

## 安全性

実行モード（`--dry-run`）、個別破棄、履歴損失の許可は保存できません。非対話コマンドは既定で実行するため、設定変更後は `--dry-run --explain` で確認してください。
