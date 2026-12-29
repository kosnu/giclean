# batch: 複数リポジトリをまとめて整理する

```sh
giclean batch br --dry-run --explain ~/dev              # 候補と保持理由を確認
giclean batch br ~/dev                        # 確認なしで削除
giclean batch wt --days 3 --dry-run ~/dev ~/work         # worktree の候補を確認
giclean batch wt --days 3 ~/dev                # 確認なしで削除
giclean batch wt --days 3 --existing-only --dry-run ~/dev # 実体のみ
giclean batch wt --days 3 --use-ignored-policy --dry-run ~/dev
```

既定で実行、`--dry-run` は確認のみ。各リポジトリに [br](br.md) / [wt](wt.md) の保護条件を適用し、自動 fetch はしません。

`batch wt` は実体と消失登録を対象にし、`--existing-only` で実体のみに限定します。実体の整理には github.com の `origin` と認証済み `gh` が必要です。旧 `--execute`、`--include-registrations` は廃止しました。

## 探索する範囲

| 指定 | 動作 |
| --- | --- |
| パス | 複数指定可能。省略時は現在のディレクトリ |
| `--max-depth N` | 探索の深さ。指定ルートが0、既定は3 |
| `--exclude NAME` | 同名のディレクトリを除外。複数指定可能。glob ではない |
| `--` | 以降をすべて探索パスとして扱う |

[設定ファイル](../configuration.md)で探索範囲や `wt` の待機時間を指定した場合はその値を使い、CLI で指定すると上書きします。実行モードは設定ファイルに保存できません。

- シンボリックリンクをたどらず、bare リポジトリは処理しません。
- 同じリポジトリの worktree は重複して処理しません。探索範囲内の主 worktree を優先しますが、現在いる worktree の保護は維持します。
- `wt` の `--include-detached` / `--no-include-detached` は使えます。`br`・`wt` とも `--format json` で [リポジトリごとの判定と実行結果](../json-output.md#batch-の-json) を取得できます。
- ignored 許可は既定で無効。`--use-ignored-policy` でグローバルとリポジトリ別の ignored 設定を適用し、CLI での明示許可も追加できます。[許可条件](wt.md#ignored-ファイルを許可する場合)は各リポジトリで独立に検査します。

- `--interactive`、個別破棄、履歴損失の許可は単体コマンドで実行してください。

## リポジトリの探索

`repos` は読み取り専用で、fetch や削除を行いません。`batch` と同じ探索範囲の指定が使えます。

```sh
giclean repos ~/dev --max-depth 4 --exclude node_modules --exclude vendor
giclean repos ~/dev/project-a ~/dev/project-b --max-depth 0
```

入れ子のリポジトリも探索します。指定ルートにも除外を適用し、symlink・.git 内部・bare 内部はたどりません。symlink を直接指定するとエラー（親パスは通常解決）。共通 Git ディレクトリで重複排除し、主 worktree を優先、範囲外なら linked worktree を代表表示します。bare は `bare:` と表示します。

パスは制御文字をエスケープした引用符付き表記で出力します。探索エラーは標準エラーへ出力し、他のルートの探索を続けて終了コード 1 を返します。`--format json` で [JSON 出力](../json-output.md)を利用できます。

## 出力と失敗時の動作

結果はリポジトリごとに表示し、最後に成功・失敗・スキップ数を表示します。探索エラーは標準エラーに出ます。対象が0件でも正常終了です。

**途中で失敗しても、他のリポジトリでは削除される場合があります。成功済みの削除は取り消しません。** 対象範囲を dry-run で確認し、実行後はリポジトリごとの結果を確認してください。

別のリポジトリへ誤操作するおそれのある Git 環境変数（`GIT_DIR`・`GIT_WORK_TREE` など）が設定されている場合は、探索・削除前に中止します。エラーに示された設定を確認してください。通常の Git グローバル設定、認証・SSH 設定は引き継ぎます。

終了コードは全処理成功が `0`、探索または整理の失敗が `1`、引数不正が `2` です。

実行履歴は既定で保存しません。[実行履歴と復旧の限界](../audit-history.md)を参照してください。
