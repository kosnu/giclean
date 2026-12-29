# Codex による worktree 保護

`wt` / `batch wt` は、観測できる Codex の参照を worktree 単位で確認します。マージ済みであっても利用中・判定不能の worktree は削除しません。

## 判定

| 説明の detail | 意味 | 扱い |
| --- | --- | --- |
| `codex: active` | ローカルの Codex プロセスの作業ディレクトリが対象内にある | `agent_active` として保持 |
| `codex: historical` | 利用中かどうかは確定できないが、thread の記録に対象またはその配下・親ディレクトリの参照がある | `agent_unknown` として保持 |
| `codex: no_reference` | 対応する観測範囲で参照が見つからなかった | Git、PR、ローカル変更、待機時間など従来の検査を続ける |
| `codex: incomplete_coverage` など | 情報源の欠落、読み取り失敗、パスの不確実性、観測中の変化など | `agent_unknown` として保持 |

`CODEX_HOME` が未指定で有効な `HOME` の `.codex` が存在しない場合は、従来どおり Git の検査を続けます。
明示された home の欠落、相対パス、symlink、読めないディレクトリは判定不能です。
home が存在すること自体は保持理由ではありません。

## 観測範囲と限界

Linux / macOS で、同じユーザーのローカルプロセスを `ps` の実行ファイル名（引数やプロンプトは取得しない）で列挙します。`codex`、`codex-` または `Codex ` で始まる名前を対象にし、`lsof` の cwd を確認します。名前が変更された実行ファイル、別ユーザー、別ホスト、リモート環境、他のエージェントは対象外です。

- Codex プロセスが観測されない場合、履歴の古さに依存せず、観測範囲で参照なしと判断します。空の App Server 一覧や lock ファイルの不存在は使用しません。
- cwd がファイルシステムのルート（`/`）のプロセスは、それだけで全 worktree の保持理由にはしません。プロセスの再観測と thread 索引の検査は引き続き行います。その他の親ディレクトリ参照は判定不能です。
- プロセスがあれば、`CODEX_SQLITE_HOME` または home 直下／`sqlite` 配下の一意な `state_5.sqlite` から `sqlite3 -readonly` で `threads.cwd`・`rollout_path` のみを読み、`sessions` / `archived_sessions` の一覧と照合します。未索引・未知形式・不完全な一覧・別世代 DB・不確実な cwd・観測中の変更は判定不能。正規化したディレクトリとパス構成要素で照合し、親ディレクトリ参照は安全側に判断します。
- DB の cwd は記録済みのメタデータです。全 App Server の loaded thread、未永続化 thread、ターンやツールごとの作業先までは網羅しません。`no_reference` は観測範囲内の結果であり、未使用の証明ではありません。確実に残すなら `git worktree lock` を使ってください。

`ps`、必要に応じて `lsof` と `sqlite3` が使用できなければ保持します。Codex 本体や App Server の起動、ネットワーク接続、会話履歴本文・認証情報の取得、lock の変更は行いません。観測した home や thread の識別子・パス、生のエラー内容を出力しません。

候補表示・削除直前に再観測します。開始・resume・移動との競合を原子的には防げません。`br` にはこの検出を追加しません。

## 確認方法

`giclean wt -d 3 --dry-run --explain` または `--format json` の `detail` で確認できます。`batch wt` も同じ判定を使用します。初回から保持した場合の実行結果は `not_attempted`、直前再検査で保持した場合は `skipped` です。

形式の根拠は [#24 の調査](https://github.com/kosnu/giclean/issues/24#issuecomment-6821707702) と Codex の [thread metadata](https://github.com/openai/codex/blob/main/codex-rs/state/src/model/thread_metadata.rs) です。
