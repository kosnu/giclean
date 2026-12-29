# 実行履歴と復旧の限界

日本語 | [English](audit-history.en.md)

**実行履歴を有効にしても削除は止まりません。** 既定では記録しません。

1. 削除対象外に、他のユーザーが書き込めないディレクトリを用意します。
2. サブコマンドの前に `--audit-log` と毎回異なるファイル名を指定します。

```sh
giclean --audit-log /private/logs/preview-001.jsonl br --dry-run
giclean --audit-log /private/logs/cleanup-001.jsonl wt -d 5
```

権限 `0600` で新規作成します。既存ファイル、symlink、作成失敗の場合は削除前に停止します。自動ローテーションや送信は行いません。

JSON Lines（`schema_version: 1`）に開始時刻、コマンド、`dry_run_token_present`、終了時の成否を記録します。`--dry-run` は引数の値にもなり得るため、削除の有無は実行結果で確認します。

- `br` / `wt`: outcome（candidate / deleted / failed / skipped / not_attempted）と OID。統合 wt は `kind: "registration"` も記録。
- `batch` / 単独の `wt prune`: 全体の成否のみ（`target_results_available: false`）。後者の種別は `wt-prune`。対象別詳細は単体 br / wt の `--explain` を利用。
- パス・リポジトリ名・ブランチ名・URL・セッション/ファイル内容・任意の引数・エラー本文は記録しません。OID も照合可能なので共有・公開ログには置かないでください。

処理前に開始記録を同期します。中断や終了記録の失敗で、開始記録だけが残る場合があります。終了記録に失敗すると非ゼロで終了します。**削除は戻りません。再実行前に現状を確認してください。**

## 復旧可能な範囲

必要なコミットは削除前に別の参照やバックアップで保護してください。以下は手動での復旧例です。既存の名前やパスは使わないでください。

- ブランチは `git cat-file -t <OID>` でコミットの存在を確認し、`git branch <new-name> <OID>` で再作成します。元の名前、追跡設定、reflog は戻りません。
- worktree は `git worktree add --detach <new-path> <OID>` で追跡済みの内容を再展開できます。ignored ファイル、キャッシュ、元の index、セッション状態は戻りません。
- `wt prune` は登録をバックアップしません。オブジェクトと参照を調べ、必要なら worktree を新設します。
- Git GC で失われたオブジェクト、未コミットの内容、外部データは復旧できません。

## オプションの併用

`--config PATH` と `--audit-log PATH` はサブコマンドの前に各一回、順不同で指定します。設定検証・ログ新規作成後に処理を開始します。サブコマンド以降の値やパスは通常の CLI 引数です。

```sh
giclean --config settings.conf --audit-log /private/logs/run-002.jsonl wt --dry-run
```

`br --interactive` / `wt --interactive` では選択後の実行結果を記録します。キャンセルは正常終了・空の結果（削除成功ではない）、端末なしは失敗・削除なしです。
