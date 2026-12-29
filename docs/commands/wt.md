# wt: worktree と消失した登録を整理する

日本語 | [English](wt.en.md)

**既定では確認なしで削除します。** 先に `--dry-run` で候補を確認してください。実体がある場合はディレクトリと登録を、消失した場合は登録だけを削除します。ブランチは残ります。

**利用中でも worktree は削除される場合があります。** Codex などのプロセスやセッション履歴は確認しません。残す worktree は `git worktree lock <path>` で保護してください。 読み取りや未保存の編集は更新として検出できません。

```sh
giclean wt -d 3 --dry-run --explain  # 両方の対象の候補と保持理由
giclean wt -d 3            # 両方の対象を安全に整理
giclean wt -d 3 --existing-only --dry-run # 実体があるworktreeのみ確認
giclean wt -d 3 --interactive        # 従来の実体あり候補の対話選択
giclean wt -h 12 --dry-run            # 待機時間を12時間に指定
```

実体のある worktree の検証には Git 2.47 以降と、認証済みの [GitHub CLI (`gh`)](https://cli.github.com/) が必要です。`origin` は github.com の HTTPS / SSH URL に対応します。GitHub Enterprise・SSH ホストの別名・他サービスは対象外です。

## 登録だけを整理する

消失登録だけなら [`wt prune`](wt-prune.md)、実体だけなら `--existing-only` を使います。旧 `--execute` は廃止しました。

両方を事前検査し、消失登録、実体の順に再検査して削除します。構造上の矛盾があれば中止します。個別に指定するには、実体は `wt --interactive`、登録は `wt prune --force NAME`、どちらもパス指定なら `wt --force PATH` を使います。

## 実体のある worktree の条件

`origin` の既定ブランチに PR がマージされ、最新の既定ブランチに変更が含まれることが条件です。通常マージ、squash、fast-forward に対応します。

PR の先端とブランチ名は worktree の `HEAD` とブランチ名に一致する必要があります。改名や追加コミットで一致しない場合、PR がない場合、日時や取り込みが不明な場合は残します。detached HEAD の例外は `--include-detached` を参照してください。

待機時間は **PR のマージ、ファイル更新、Git 操作のうち最後の時刻**から数えます。月曜にマージして水曜に操作した場合、`-d 3` なら水曜の操作から72時間後に対象になります。

実体のある worktree の整理では次を削除しません。消失登録の条件・待機時間の起点（登録メタデータの最終更新）は [wt prune](wt-prune.md) を参照してください。

- 主 worktree、現在の worktree、ロック済み、消失した登録。
- `main` / `master` / `production` / 既定ブランチ。detached HEAD は既定で残します。
- 未コミット変更、未追跡ファイル、ignored ファイルがあるもの。
- `assume-unchanged` / `skip-worktree` が設定されたファイル、進行中の Git 操作やロックがあるもの。
- 更新時刻が未来のもの、検査中に状態が変わったもの。

## オプション

| オプション | 用途 |
| --- | --- |
| `-d` / `--days`、`-h` / `--hours` | 待機時間。正の整数でどちらか一つを指定。[設定ファイル](../configuration.md)の値も利用可能 |
| `--dry-run` | 両方の削除候補を確認。削除しない |
| `--existing-only` | 従来の実体あり worktree のみに限定 |
| `--allow-squash-history-loss` | 消失登録のみに適用する[明示許可](wt-prune.md#squash-で取り込まれた消失登録を整理する) |
| `--explain` | 候補・保持の理由、確認できた時刻、実行結果を表示。単独では削除を止めない |
| `--interactive` | 端末上で番号をスペース区切りで選択。空入力・`q`・EOF・確認の拒否でキャンセル |
| `--force [PATH]` | 実体の候補を選択し、消失登録の履歴損失を許可。パス指定で一件に限定 |
| `--include-detached` | 対応 PR の先端またはマージ結果と HEAD が完全一致する detached worktree も検査 |
| `--no-include-detached` | 設定の `include-detached` を今回だけ無効化 |
| `--allow-ignored <path>` | 削除してよい ignored ファイルの worktree 相対パス。繰り返し指定可能 |
| `--allow-ignored-if-same-as-main <path>` | 主 worktree と同じ相対パスに内容が完全一致するファイルだけを許可（繰り返し指定可能） |
| `--no-ignored-policy` | 設定の ignored 許可リストを今回だけ無効化 |
| `--format json` | [JSON 出力](../json-output.md) |
| `--help` | ヘルプ。`-h` は時間指定 |

`--interactive` は `--dry-run`・JSON 出力・パイプと併用できません。選択や追加オプションは、取り込み確認・待機時間・その他の保護を解除しません。

### 強制削除

**パスを省略すると、対象の worktree と消失登録をすべて確認なしで削除します。** 待機時間の指定も設定もなければ待機しません。

```sh
giclean wt -d 3 --force /path/to/worktree --dry-run
giclean wt -d 3 --force /path/to/worktree
giclean wt --force
```

先端・ブランチ・最新 origin との差分、削除範囲を表示します。待機時間は指定または設定の値を使います。

- 実体では Git・PR・待機期間・ローカル変更・ロックの条件を維持します。消失登録は [force prune](wt-prune.md#強制削除) と同じ条件です。
- 削除前に再照合し、状態変化で中止。ディレクトリと登録（許可済み ignored を含む）が消え、ブランチは残ります。
- `--interactive`・batch・`--allow-squash-history-loss` と併用不可。

`--explain` では保持理由に加え、安全に確認できた別の保持条件や、検査できなかった項目も表示します。

### ignored ファイルを許可する場合

**再生成可能なパスか、主 worktree に同一コピーがあるファイルだけを許可してください。** 単体の `wt` は [設定ファイル](../configuration.md) のグローバル設定とリポジトリ別の ignored 設定を自動適用します。batch は `--use-ignored-policy` が必要です。

```sh
giclean wt -d 3 --allow-ignored node_modules --dry-run --explain
```

- リポジトリ別の `use-gitignore = true` は、各対象 worktree の追跡済み `.gitignore` による Git の無視判定を削除許可に追加します。サブディレクトリの規則と否定パターンも Git に従います。`.git/info/exclude`、グローバル ignore、未追跡の `.gitignore` だけでは自動許可しません。
- `exclude` は指定パスとその配下を自動許可から除外します。明示許可は独立し、`same-as-main` の完全一致条件を優先します。**自動許可を有効にする前に、再生成できない ignored ファイルを除外してください。**
- `regenerable` / `--allow-ignored`: 指定パスと配下の ignored ファイルを許可。
- `same-as-main` / `--allow-ignored-if-same-as-main`: 主 worktree の同じ相対パスにある通常ファイルとバイト単位で一致するものだけ許可。欠落・不一致・読取不能・symlink 経由は保持。
- CLI は設定に追加し、両条件が重なる場合は完全一致を優先。`--no-ignored-policy` は設定分だけ無効化。

相対パスに `.` / `..` / `.git`、glob、変数展開は使えません。不正な設定は処理前にエラー。未追跡・追跡済みの変更、許可外の内容、入れ子の Git リポジトリ、検査不能な内容は保護します。許可済みディレクトリ内の symlink 自体は削除され得ますが、リンク先はたどりません。

候補表示・削除直前に照合し、同一コピーは他の検査後にも再比較します。`--dry-run --explain` または JSON で確認できます（ファイル内容は出力しません）。`--include-detached` と併用可。削除済みの ignored ファイルは [復元できません](../audit-history.md#復旧可能な範囲)。

## 出力と失敗時の動作

出力は [br と同じ形式](br.md#オプションと出力)です（ブランチ名の代わりにパス）。

- `--dry-run` でも GitHub とリモートを照会します。認証・照会・初期検査に失敗すると削除しません。
- 自動 fetch は行いません。最新コミットがなければ `git fetch origin` 後に再確認してください。
- 直前の再検査で状態が変わった対象は残します。再検査の失敗で停止し、個別の削除失敗は報告して続行します。**削除は取り消せません。** 同時操作は避けてください。

結果は標準出力、進捗と診断は標準エラーに出ます。終了コードは成功・対象なしが `0`、処理失敗が `1`、引数不正が `2` です。

[実行履歴](../audit-history.md)は任意です。
