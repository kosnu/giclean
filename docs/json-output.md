# JSON 出力（schema version 1）

日本語 | [English](json-output.en.md)

`br`、`wt`、`wt prune`、`batch br`、`batch wt`、`repos` は `--format json` と `--format text` に対応します。CLI、[設定ファイル](configuration.md)の `format`、既定値 `text` の順で優先します。ヘルプ、バージョン、対話選択、個別確認では設定を無視します。追加の依存は不要です。

**`--format json` は削除を止めません。** 候補の確認には `--dry-run` を指定します。

```sh
giclean br --dry-run --format json
giclean br --format json
giclean wt -d 7 --dry-run --format json
giclean wt prune -d 7 --dry-run --format json
```

`--explain` と併用しても JSON には説明行を追加しません。判定理由は `decisions` で確認してください。

## 出力と終了状態

標準出力は UTF-8 の JSON オブジェクト1個と改行です。候補なしや途中失敗でも収集済みの結果を返します。強制削除の一括実行では、保護対象は `skipped`、検査失敗は `inspection_failed` と全体エラーで示します。検査失敗時は削除しません。進捗・診断は標準エラーに出ます。強制終了や書き込み失敗で JSON が途切れる場合があります。

- `0`: 正常（候補なし・dry-run 含む）。
- `1`: 照会・再検査・削除・出力などの失敗。
- `2`: 引数不正（stdout は空、stderr に説明）。

format の値は text / json のみ。重複・値なし・明示 JSON と help の併用はエラーです。グローバル help / version はテキスト。[機械可読スキーマ](json-schema-v1.json)も参照してください。

## スキーマ

トップレベルのフィールドは次の通りです。`null` は値がないことを表します。

| フィールド | 型 | 意味 |
| --- | --- | --- |
| `schema_version` | integer | `1` |
| `command` | string | `br`、`wt`、`wt prune` |
| `dry_run` | boolean | 削除せず候補を確認したか |
| `success` | boolean | cleanup 処理が成功したか。stdout 書き込み失敗は反映できない場合があります |
| `decisions` | array | 各対象について最後に観測した判定 |
| `executions` | array | 実行結果。判定とは別に扱います |
| `error` | object / null | 処理全体を中断した失敗。`code: "cleanup_failed"` と `message: string` |

`decisions[]`:

- `target`: 下記の対象情報。
- `eligibility`: `deletable` / `protected` / `unknown`。`unknown` は削除許可ではありません。
- `reason_code`: 判定の安定した機械可読コード。
- `inspected_at`: `{ "unix_seconds": integer, "nanoseconds": integer }`。観測時刻であり、現在も有効である保証ではありません。Unix epoch より前の時刻は `null`。
- `evidence`: `merged_at`, `latest_activity`, `cutoff`。各値は `inspected_at` と同じ時刻形式または `null`。worktree のマージ日時・最終活動日時・待機期限の比較に使用した観測値です。未照会の場合は `null`。
- `detail`: 補足診断 string / `null`。機械判定には使用しないでください。

`executions[]`:

- `target`: 下記の対象情報。
- `outcome`: `candidate` / `deleted` / `failed` / `skipped` / `not_attempted`。
- `reason_code`: `failed` の場合 `deletion_failed`、それ以外は `null`。
- `detail`: 削除失敗の診断 string / `null`。

対象情報:

- branch: `{ "kind": "branch", "name": string, "oid": string }`
- worktree: `{ "kind": "worktree", "path": string, "branch": string | null, "oid": string }`
- registration: `{ "kind": "registration", "name": string, "path": string, "oid": string }`。統合 `wt --dry-run` / `wt` と `wt prune` で出力される登録専用の対象です。パスは記録上の worktree パスで、実体を削除しません。OID が未検証の場合は空文字列。`latest_activity` は登録メタデータの更新時刻で、`merged_at` は `null` です。

OID は Git の object format に従います（長さを SHA-1 に固定しないでください）。worktree の path は絶対パスです。文字列内の引用符・バックスラッシュ・制御文字は JSON escape されます。Git の一覧を UTF-8 として解釈できない場合は保守的に失敗し、非 UTF-8 名を勝手に置換して削除しません。

## 判定と実行結果の読み方

**削除成功を示すのは `executions[].outcome == "deleted"` だけです。**

- `deletable` は検査時点の判定です。再検査で変わることがあります。
- `candidate` はプレビューの候補です。中断時に結果が欠けても成功とは限りません。
- `failed` でも参照削除後に設定処理だけが失敗した可能性があります。

部分失敗でも結果は残ります。`success: false` になり、全体が中断しなければ `error: null` です。

## reason code

削除可能: `merged`, `squash_included`, `virtual_merge_included`, `inactive_merged`, `stale_registration`, `registration_squash_included`, `force_allowed`（明示的な強制削除）。

保護: `protected_branch`, `branch_in_use`, `symbolic_branch`, `default_branch`, `not_merged`, `main_worktree`, `unborn_head`, `detached_head`, `bare_worktree`, `locked_worktree`, `prunable_worktree`, `current_worktree`, `git_operation`, `index_flags`, `local_changes`, `waiting_period`, `recent_activity`。

不明: `state_changed`, `target_missing`, `path_unavailable`, `no_verified_merge`, `inspection_failed`, `not_inspected`, `registration_retained`。

実行失敗: `deletion_failed`。処理全体の失敗: `cleanup_failed`。

## batch の JSON

`batch br` / `batch wt` は `schema_version: 1`、`command`（コマンド名）、`dry_run`、`success`、`repositories`、`summary` を持ちます。

- `repositories[]`: `path`、`outcome`（succeeded / failed / skipped）、`report`（単体 br / wt の JSON。起動・再確認失敗・スキップ時は null）。
- `summary`: succeeded、failed、skipped、discovery_errors の件数。

個別判定・結果は `report.decisions` / `report.executions` を参照。wt と batch wt は実体と登録を含み、`--existing-only` で実体だけに限定できます。

## repos の JSON

`giclean repos --format json` は読み取り専用です。`schema_version: 1`、`command: "repos"`、`success` と次の配列を返します。

- `repositories[]` は正規化済みの絶対パス `path` と真偽値 `bare` を含みます。
- `errors[]` は探索に失敗した `path` と `message` を含みます。UTF-8 に変換できない場合は `errors[].path` が `null` になります。

部分失敗でも発見済みのリポジトリを返します。終了コードは成功が `0`、探索失敗が `1`、引数不正が `2` です。

## 互換性方針

同じ `schema_version` では必須フィールドの有無、型、意味を維持します。破壊的変更時はバージョンを上げます。未知の任意フィールドは無視し、未知の理由コード、結果、対象種別は安全側に扱ってください。

判定と結果は `target` で対応付け、判定には理由コードを使います。キーや配列の順序、空白、`detail` と `message` の文言、時刻の値は保証しません。
