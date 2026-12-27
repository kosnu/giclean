# batch: 複数リポジトリをまとめて整理する

```sh
giclean batch br --dry-run --explain ~/dev              # 候補と保持理由を確認
giclean batch br --execute ~/dev                        # 確認なしで削除
giclean batch wt --days 3 --dry-run ~/dev ~/work         # worktree の候補を確認
giclean batch wt --days 3 --execute ~/dev                # 確認なしで削除
```

**`--dry-run` または `--execute` のどちらかが必須です。** 発見したリポジトリごとに [br](br.md) / [wt](wt.md) と同じ削除・保護条件を使います。自動 fetch はしません。`batch wt` は互換性のため実体のある worktree のみを対象とします。消失登録も整理するには各リポジトリで `wt --execute` を明示してください。github.com の `origin` と認証済み `gh` が必要です。

## 探索する範囲

| 指定 | 動作 |
| --- | --- |
| パス | 複数指定可能。省略時は現在のディレクトリ |
| `--max-depth N` | 探索の深さ。指定ルートが0、既定は3 |
| `--exclude NAME` | 同名のディレクトリを除外。複数指定可能。glob ではない |
| `--` | 以降をすべて探索パスとして扱う |

[設定ファイル](../configuration.md)で探索範囲や `wt` の待機時間を指定した場合はその値を使い、CLI で指定すると上書きします。実行モードは毎回明示が必要です。

- シンボリックリンクをたどらず、bare リポジトリは処理しません。
- 同じリポジトリの worktree は重複して処理しません。探索範囲内の主 worktree を優先しますが、現在いる worktree の保護は維持します。
- `wt` の `--include-detached` / `--no-include-detached` は使えます。`--format json` で [リポジトリごとの判定と実行結果](../json-output.md#batch-wt-の-json) を取得できます。ignored 許可リストは自動適用せず、`--allow-ignored`・`--no-ignored-policy`・`--interactive` は使えません。必要なら各リポジトリで単体のコマンドを実行してください。

## 出力と失敗時の動作

結果はリポジトリごとに表示し、最後に成功・失敗・スキップ数を表示します。探索エラーは標準エラーに出ます。対象が0件でも正常終了です。

**途中で失敗しても、他のリポジトリでは削除される場合があります。成功済みの削除は取り消しません。** 対象範囲を dry-run で確認し、実行後はリポジトリごとの結果を確認してください。

別のリポジトリへ誤操作するおそれのある Git 環境変数（`GIT_DIR`・`GIT_WORK_TREE` など）が設定されている場合は、探索・削除前に中止します。エラーに示された設定を確認してください。通常の Git グローバル設定、認証・SSH 設定は引き継ぎます。

終了コードは全処理成功が `0`、探索または整理の失敗が `1`、引数不正が `2` です。

実行履歴は既定で保存しません。[実行履歴と復旧の限界](../audit-history.md)を参照してください。
