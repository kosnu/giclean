# batch: 複数リポジトリをまとめて整理する

日本語 | [English](batch.en.md)

**既定では確認なしで削除します。** 一部のリポジトリで失敗しても、他のリポジトリでは削除される場合があります。先に `--dry-run` で範囲を確認してください。

```sh
giclean batch br --dry-run --explain ~/dev              # 候補と保持理由を確認
giclean batch br ~/dev                        # 確認なしで削除
giclean batch wt --days 3 --dry-run ~/dev ~/work         # worktree の候補を確認
giclean batch wt --days 3 ~/dev                # 確認なしで削除
giclean batch wt --days 3 --existing-only --dry-run ~/dev # 実体のみ
giclean batch wt --days 3 --use-ignored-policy --dry-run ~/dev
```

各リポジトリに [br](br.md) / [wt](wt.md) の保護条件を適用し、自動 fetch はしません。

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
- ignored 許可は既定で無効。`--use-ignored-policy` でグローバルとリポジトリ別の ignored 設定 を適用し、CLI での明示許可も追加できます。[許可条件](wt.md#ignored-ファイルを許可する場合)は各リポジトリで独立に検査します。

- `--interactive`、個別破棄、履歴損失の許可は単体コマンドで実行してください。

## リポジトリの探索

`repos` は読み取り専用で、fetch や削除を行いません。`batch` と同じ探索範囲の指定が使えます。

```sh
giclean repos ~/dev --max-depth 4 --exclude node_modules --exclude vendor
giclean repos ~/dev/project-a ~/dev/project-b --max-depth 0
```

入れ子も探索し、指定ルートにも除外を適用します。symlink、`.git` 内部、bare 内部はたどりません。ルート自体が symlink ならエラーです。親パスは通常どおり解決します。

共通 Git ディレクトリごとに主 worktree を表示します。範囲外なら linked worktree を表示します。bare には `bare:` が付きます。

パスは制御文字をエスケープした引用符付き表記で出力します。探索エラーは標準エラーへ出力し、他のルートの探索を続けて終了コード 1 を返します。`--format json` で [JSON 出力](../json-output.md)を利用できます。

## 出力と失敗時の動作

リポジトリごとの結果と成功・失敗・スキップの件数を表示します。対象がなくても正常終了です。探索エラーは標準エラーに出ます。**削除は取り消せません。** 実行後に各結果を確認してください。

`GIT_DIR` や `GIT_WORK_TREE` など、操作先を変える環境変数があると探索前に停止します。通常の Git グローバル設定、認証、SSH 設定は引き継ぎます。

終了コードは全処理成功が `0`、探索または整理の失敗が `1`、引数不正が `2` です。

実行履歴は既定で保存しません。[実行履歴と復旧の限界](../audit-history.md)を参照してください。
