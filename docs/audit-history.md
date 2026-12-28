# 実行履歴と復旧の限界

履歴は既定で **無効**。必要な実行にだけコマンドの前へ指定する。

```sh
giclean --audit-log /private/logs/preview-001.jsonl br --dry-run
giclean --audit-log /private/logs/cleanup-001.jsonl wt -d 5
```

親ディレクトリは事前に用意し、他ユーザーが書き込めず削除対象外の場所を選びます。ログは毎回別名で新規作成（権限 `0600`）。既存ファイル・symlink・作成不能な保存先は削除前にエラーになります。自動ローテーション・送信はありません。

JSON Lines（`schema_version: 1`）に開始時刻、コマンド、`dry_run_token_present`、終了時の成否を記録します。dry-run トークンの存在は読み取り専用の保証ではありません（値として渡される場合もあるため）。実際の outcome を確認してください。

- `br` / `wt`: outcome（candidate / deleted / failed / skipped / not_attempted）と OID。統合 wt は `kind: "registration"` も記録。
- `batch` / 単独の `wt prune`: 全体の成否のみ（`target_results_available: false`）。後者の種別は `wt-prune`。対象別詳細は単体 br / wt の `--explain` を利用。
- パス・リポジトリ名・ブランチ名・URL・セッション/ファイル内容・任意の引数・エラー本文は記録しません。OID も照合可能なので共有・公開ログには置かないでください。

開始レコードは処理前に同期。中断や終了ログの失敗では開始だけが残ることがあります。終了ログ失敗は非ゼロ終了ですが削除は戻りません。**再実行前に現状を確認してください。** ログはバックアップや完全なジャーナルではありません。

## 復旧可能な範囲

- ブランチ削除：対象オブジェクトがまだ存在すれば、記録した ID を
  `git cat-file -t <OID>` で確認し、適切な名前で `git branch <new-name> <OID>`
  として参照を再作成できる。元の名前・追跡設定・reflog は復元しない。
- Worktree 削除：オブジェクトが残っていれば、空いた別パスへ
  `git worktree add --detach <new-path> <OID>` で追跡済み内容を再展開できる。
  削除済みの ignored ファイル、キャッシュ、元の index やセッション状態は戻らない。
- `wt prune`：削除された登録メタデータのバックアップはない。オブジェクトの
  存在・参照を調べ、必要なら新しい Worktree を作る。元登録の復元ではない。
- Git GC 等で失われたオブジェクト、未コミット内容や外部データは履歴から復元できない。

復旧コマンドは例であり自動実行しない。既存の名前・パスを上書きせず、
必要なコミットを実行前に別参照や独立バックアップで保持する。

## オプションの併用

`--config PATH` と `--audit-log PATH` はサブコマンドの前に各一回、順不同で指定します。設定検証・ログ新規作成後に処理を開始します。サブコマンド以降の値やパスは通常の CLI 引数です。

```sh
giclean --config settings.conf --audit-log /private/logs/run-002.jsonl wt --dry-run
```

`br --interactive` / `wt --interactive` では選択後の実行結果を記録します。キャンセルは正常終了・空の結果（削除成功ではない）、端末なしは失敗・削除なしです。
