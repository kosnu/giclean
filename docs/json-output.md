# JSON 出力（schema version 1）

`br`、`wt`、`wt prune`、`batch br`、`batch wt`、`repos` で `--format json` を指定できます。`--format text` は従来のテキスト出力です。省略時は [設定ファイル](configuration.md) の `format` を使用し、未設定なら `text` です。明示した CLI の値が優先されます。help・version・対話選択・個別確認には設定を適用しません。追加の実行時依存はありません。

```sh
giclean br --dry-run --format json
giclean br --format json
giclean wt -d 7 --dry-run --format json
giclean wt prune -d 7 --dry-run --format json
```

`--explain` と併用しても JSON には説明行を追加しません。判定理由は `decisions` で確認してください。

## 出力と終了状態

stdout は UTF-8 JSON object 1個と改行のみ。候補なし・途中失敗でも収集済みの結果を返します。一括強制削除の保護対象は `skipped`、検査失敗は `inspection_failed`（削除未実行）と全体エラーで区別します。進捗・診断は stderr へ。強制終了や出力先の書き込み失敗では完全な JSON を保証しません。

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

削除成功は `executions[].outcome == "deleted"` で確認します。`deletable` は観測時点の適格性、`candidate` は dry-run の候補です。再検査で判定は更新され、途中中断で配列が不完全になることがあります。不在を成功と解釈しないでください。

部分失敗は `success: false` として全結果を保持し、処理全体の中断がなければ `error: null`。参照削除後の設定処理にも失敗し得るため、`failed` は未変更を意味しません。

## reason code

削除可能: `merged`, `squash_included`, `virtual_merge_included`, `inactive_merged`, `stale_registration`, `registration_squash_included`, `force_allowed`（明示的な強制削除）。

保護: `protected_branch`, `branch_in_use`, `symbolic_branch`, `default_branch`, `not_merged`, `main_worktree`, `unborn_head`, `detached_head`, `bare_worktree`, `locked_worktree`, `prunable_worktree`, `current_worktree`, `git_operation`, `index_flags`, `local_changes`, `waiting_period`, `recent_activity`。

不明: `state_changed`, `target_missing`, `path_unavailable`, `no_verified_merge`, `inspection_failed`, `not_inspected`, `agent_unknown`, `registration_retained`。

エージェントの live 参照による保護は `agent_active`、判定不能は `agent_unknown` です。Codex の観測結果は `detail` に `codex: active`、`codex: historical`、`codex: no_reference`、`codex: incomplete_coverage` などの固定分類で表示します。`no_reference` は Git 側の削除許可ではありません。対象範囲と制約は [Codex 保護](agents/codex.md)を参照してください。

実行失敗: `deletion_failed`。処理全体の失敗: `cleanup_failed`。

## batch の JSON

`batch br` / `batch wt` は `schema_version: 1`、`command`（コマンド名）、`dry_run`、`success`、`repositories`、`summary` を持ちます。

- `repositories[]`: `path`、`outcome`（succeeded / failed / skipped）、`report`（単体 br / wt の JSON。起動・再確認失敗・スキップ時は null）。
- `summary`: succeeded、failed、skipped、discovery_errors の件数。

個別判定・結果は `report.decisions` / `report.executions` を参照。wt と batch wt は実体と登録を含み、`--existing-only` で実体だけに限定できます。

## repos の JSON

`giclean repos --format json` は `schema_version: 1`、`command: "repos"`、`success`、`repositories`、`errors` を持つ読み取り専用の JSON object を1個出力します。`repositories[]` は `path`（正規化された絶対パス）と `bare`（真偽値）。`errors[]` は探索に失敗した `path` と `message` です。UTF-8 に変換できないパスは誤った名前に置換せず、エラーとして扱い `errors[].path` は `null` とします。部分失敗でも発見済みのリポジトリを出力し終了コード1を返します。正常終了は0、引数エラーは2です。

## 互換性方針

`schema_version` が同じ間は既存の必須フィールドの削除・型変更・意味変更は行いません。任意フィールド、reason code、outcome、対象種別は追加される可能性があります。利用側は未知のフィールドを無視し、未知のコードや種類は保守的に扱ってください。破壊的変更時は `schema_version` を上げます。

キーの順序、配列の順序、空白、`detail` / `message` の文言、時刻の正確な値は互換性保証に含みません。判定・実行結果は `target` で対応付け、配列の添字で結合しないでください。reason code の代わりに診断文を解析することも避けてください。
