# wt: worktree と消失した登録を整理する

`wt` はworktreeの整理全体の入口です。実体のある worktree は GitHub の PR と活動から判断し、消失登録は Git の登録情報から判断します。**実体がある場合はディレクトリと登録が消え、消失登録は登録情報だけが消えます。ブランチは残ります。**

```sh
giclean wt -d 3 --dry-run --explain  # 両方の対象の候補と保持理由
giclean wt -d 3 --execute            # 両方の対象を安全に整理
giclean wt -d 3 --existing-only --dry-run # 実体があるworktreeのみ確認
giclean wt -d 3 --interactive        # 従来の実体あり候補の対話選択
giclean wt -h 12 --dry-run            # 待機時間を12時間に指定
```

実体のある worktree の検証には Git 2.47 以降と、認証済みの [GitHub CLI (`gh`)](https://cli.github.com/) が必要です。`origin` は github.com の HTTPS / SSH URL に対応します。GitHub Enterprise・SSH ホストの別名・他サービスは対象外です。

## 登録だけを整理する

作業フォルダを削除せず、消失した worktree の古い登録だけを整理するには、サブコマンド [`giclean wt prune`](wt-prune.md) を使います。`wt --dry-run` / `wt --execute` は両方の対象を扱い、登録だけの処理には `wt prune` を使用します。

**互換性:** 既存の `wt -d 3` のようなモード無指定の呼び出しは、従来どおり実体のある worktree だけを削除します。既存の alias・設定だけで消失登録が新たに削除されることはありません。明示的な `--execute` で両方の整理を選択します。従来と同じ範囲をプレビューするには `--existing-only --dry-run`、明示実行するには `--existing-only --execute` を使います。`--interactive` と `--review-retained` は従来の個別操作のままで、登録個別確認は `wt prune --review-retained` とします。

統合実行では両方の候補を事前に検査し、消失登録を選択的に隔離・再検査して整理した後、事前に選んだ実体ありの worktree だけを再検査して削除します。安全確認できない対象は保持し、別の安全な対象を整理します。構造的な検査失敗で処理を停止し、後半の処理失敗時も既に削除したものは戻しません。

## 実体のある worktree の条件

対応する PR が `origin` の既定ブランチにマージされ、その変更が最新の既定ブランチに取り込まれていると確認できるものだけが対象です。PR の元コミットと元ブランチ名が、現在の worktree の HEAD とブランチ名に一致する必要があります（detached HEAD の例外は下記参照）。通常マージ・squash・fast-forward に対応します。PR を介さない取り込み、PR と一致しない改名・追加コミット、日時や取り込みを確認できないものは残します。

待機時間は **PR のマージ時刻と、最後のファイル更新・Git 操作のうち新しい方**から数えます。月曜にマージ、水曜に最後の操作をした場合、`-d 3` なら水曜から72時間後が対象です。

実体のある worktree の整理では次を削除しません。消失登録の条件・待機時間の起点（登録メタデータの最終更新）は [wt prune](wt-prune.md) を参照してください。

- 主 worktree、現在の worktree、ロック済み、消失した登録。
- `main` / `master` / `production` / 既定ブランチ。detached HEAD は既定で残します。
- 未コミット変更、未追跡ファイル、ignored ファイルがあるもの。
- `assume-unchanged` / `skip-worktree` が設定されたファイル、進行中の Git 操作やロックがあるもの。
- 更新時刻が未来のもの、検査中に状態が変わったもの、エージェントの利用状況を安全に確認できないもの。

Codex の利用状況を worktree ごとに観測し、利用中・判定不能なら保持します。参照なしの場合も従来の Git 条件が必要です。 詳しくは [Codex 保護](../agents/codex.md)を参照してください。

読み取りだけの利用や未保存の編集は更新として検出できません。別プロセスが使用・書き込み中の worktree では実行しないでください。確実に残すには `git worktree lock` を使います。

## オプション

| オプション | 用途 |
| --- | --- |
| `-d` / `--days`、`-h` / `--hours` | 待機時間。正の整数でどちらか一つを指定。[設定ファイル](../configuration.md)の値も利用可能 |
| `--dry-run` | 両方の削除候補を確認。削除しない |
| `--execute` | 両方を明示的に整理 |
| `--existing-only` | 従来の実体あり worktree のみに限定 |
| `--allow-squash-history-loss` | 消失登録のみに適用する[明示許可](wt-prune.md#squash-で取り込まれた消失登録を整理する) |
| `--explain` | 候補・保持の理由、確認できた時刻、実行結果を表示。単独では削除を止めない |
| `--interactive` | 端末上で番号をスペース区切りで選択。空入力・`q`・EOF・確認の拒否でキャンセル |
| `--review-retained PATH` | 保留 worktree をパス指定で個別確認。エージェント利用状況の不明だけを明示的に許可 |
| `--include-detached` | 対応 PR の先端またはマージ結果と HEAD が完全一致する detached worktree も検査 |
| `--no-include-detached` | 設定の `include-detached` を今回だけ無効化 |
| `--allow-ignored <path>` | 削除してよい ignored ファイルの worktree 相対パス。繰り返し指定可能 |
| `--allow-ignored-if-same-as-main <path>` | 主 worktree と同じ相対パスに内容が完全一致するファイルだけを許可（繰り返し指定可能） |
| `--no-ignored-policy` | 設定の ignored 許可リストを今回だけ無効化 |
| `--format json` | [JSON 出力](../json-output.md) |
| `--help` | ヘルプ。`-h` は時間指定 |

`--interactive` は `--dry-run`・統合 `--execute`・JSON 出力・パイプと併用できません。選択や追加オプションは、取り込み確認・待機時間・その他の保護を解除しません。

### 保留 worktree の利用状況を個別に判断する

```sh
giclean wt -d 3 --review-retained /path/to/worktree --dry-run
giclean wt -d 3 --review-retained /path/to/worktree
```

先端・ブランチ・最新 origin に対するコミットと差分件数、エージェントの観測状態、削除範囲を表示します。エージェントの判定が不明でも、本人が使用していないと判断できる場合に限り、端末で `discard` と入力してその worktree だけを削除できます。取得できた利用中の参照、主・現在・ロック済み、保護ブランチ、未確認の取り込み、待機期間、変更や Git 操作・不明な index などの保護は解除しません。確認の前後に状態を照合し、変更があれば中止します。worktree ディレクトリと登録（許可済み ignored ファイルを含む）が消え、ブランチは残ります。非対話環境、EOF、取消では削除しません。JSON・`--interactive`・`batch` との併用はできません。

`--explain` では保持理由に加え、安全に確認できた別の保持条件や、検査できなかった項目も表示します。

### ignored ファイルを許可する場合

```sh
giclean wt -d 3 --allow-ignored node_modules --dry-run --explain
```

指定したディレクトリ内の ignored ファイルはすべて削除してよい、という指定です。**再生成できる内容だけに限定し、個人データを含む広いパスは指定しないでください。** 未追跡ファイル、許可外の ignored ファイル、入れ子の Git リポジトリや検査できない内容があれば残します。symlink 経由の指定も許可しません。

繰り返し使う許可は、[標準の設定ファイル](../configuration.md) `~/.config/giclean/config.toml` に保存できます。単体の `wt` では自動的に読み込みます。

```toml
[ignored]
regenerable = ["node_modules", "apps/web/node_modules"]
same-as-main = [".env", "apps/web/.env.local"]
```

```sh
giclean wt -d 3 --dry-run --explain
# 今回だけ別の設定を使う
giclean --config other.toml wt -d 3 --dry-run --explain
```

- `regenerable` は `--allow-ignored` と同じく、指定した相対パスとその配下の ignored 内容を許可します。
- `same-as-main` はファイル単位です。Git の主 worktree（現在の worktree とは限りません）の同じ相対パスに通常ファイルがあり、バイト単位で内容が一致するものだけを許可します。欠落、不一致、読取不能、symlink を経由するパスは保持します。`.env` 等を既定では許可しません。
- `--allow-ignored` は `regenerable` への追加です。`--allow-ignored-if-same-as-main` は `same-as-main` への追加です。同じファイルが両方の指定に含まれても `same-as-main` の一致条件を優先します。未追跡・追跡済みの変更、入れ子の Git リポジトリ、許可外の内容は保護します。生成物の配下にある symlink 自体は従来と同じく許可され得ますが、リンク先には入りません。
- TOML の配列に相対パスを指定します（`. / .. / .git` を含めない）。glob・変数展開はありません。不正な設定は検査・削除前にエラーにします。
- 標準の許可はすべての単体の `wt` に適用されます。リポジトリ内の設定は自動探索しません。`--config` は標準の設定全体を置き換え、`--no-ignored-policy` は ignored 許可のみ無効化します。
- `--dry-run --explain` または JSON の補足診断で許可の照合結果・保持理由を確認できます。ファイル内容は出力しません。候補表示・削除直前に再検査し、同一コピーは他の検査の終了後にも再比較します。並行変更と削除を完全に原子的にはできないため、他の処理と並行実行しないでください。

`--include-detached` と併用できますが、`batch wt` は標準の許可リストを自動適用せず、明示的な `--use-ignored-policy` で適用します。CLI の両方の許可オプションも使えます。削除済みの ignored ファイルは履歴から復元できません。[復旧の限界](../audit-history.md#復旧可能な範囲)を確認してください。

## 出力と失敗時の動作

通常の出力は `candidate: <path>`（候補）、`<path>: deleted`（削除成功）、`<path>: failed (<reason>)`（失敗）です。理由や診断は英語です。`--explain` なしで対象がなければ、結果は出力しません。

- dry-run でも GitHub・リモート照会を行います。認証・照会・初期検査に失敗した場合は削除を始めません。
- 自動 fetch はしません。最新コミットが未取得と案内されたら、`git fetch origin` 後に再確認してください。
- 削除直前にも状態を再検査します。状態が変わった対象は残し、再検査自体に失敗した場合は以降を中止します。
- 個別の削除失敗は報告して残りを処理します。**成功済みの削除は取り消しません。** 同時操作を完全には防げないため、他の処理と並行して実行しないでください。

終了コードは正常・対象なしが `0`、照会・検査・削除などの失敗が `1`、引数不正が `2` です。進捗と診断は標準エラー、結果は標準出力に出ます。

実行履歴を残したい場合は [実行履歴](../audit-history.md)を参照してください。既定では保存しません。
