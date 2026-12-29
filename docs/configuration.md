# 設定ファイル

日本語 | [English](configuration.en.md)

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

標準形式は TOML です。旧 `キー = 値` 形式は `--config PATH` で `.toml` 以外のファイルを指定した場合だけ使えます。旧形式では ignored ファイルの削除を許可できません。

標準ファイルがなければ既定値を使います。未知のキー、不正値、重複、読取失敗は処理前にエラーになります。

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

**CLI 引数、設定ファイル、既定値**の順に優先します。`--config` は標準ファイルを置き換え、`--no-config` は読み込みを無効にします。

- 探索パス、除外リスト、待機時間は項目ごとに置換します。CLI の相対パスは実行ディレクトリが基準です。
- `--include-detached`、`--no-include-detached`、`--format text`、`--format json` は今回だけ有効です。ヘルプ、バージョン、対話操作では設定の `format` を無視します。対話操作と明示的な JSON は併用できません。
- [ignored ファイルの許可](commands/wt.md#ignored-ファイルを許可する場合)は設定に追加します。
- 既定は探索ルート `.`、深さ3です。追加除外、待機時間、ignored ファイルの許可はありません。
- 上書きする値も検証します。各コマンドには対象の設定だけを適用します。

## 安全性

実行モード（`--dry-run`）、個別破棄、履歴損失の許可は保存できません。非対話コマンドは既定で実行するため、設定変更後は `--dry-run --explain` で確認してください。
