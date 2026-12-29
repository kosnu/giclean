# 設計

## Git コマンドを使う理由

Rust の標準ライブラリから Git コマンドを引数配列で起動します。SSH 接続共有に使うコマンド文字列は、固定オプションと検証済みのユーザー ID・URL のハッシュ値で組み立て、リモート URL などの入力を直接埋め込みません。

Git の認証、credential helper、SSH 設定、worktree 保護、ブランチ設定の削除を既存の Git に任せるため、`git2` / `gix` は採用していません。Rust の外部クレートは不要です。GitHub CLI は実体のある worktree の検査にのみ必要です。

macOS で PATH 上の Git が `/usr/bin/git` の場合だけ、`xcrun --find git` で同じ開発ツール設定が選ぶ Git 本体を実行中に一度解決します。ブランチごとの検査・削除で Apple の起動用プログラムを繰り返し通る時間を省きます。PATH 上で別の Git やラッパーが先に選ばれる場合はその指定を維持し、解決に失敗した場合も通常の `git` 起動に戻ります。Linux の起動方法は変更しません。

## リモート照会と履歴判定

`br` は `git ls-remote --symref --exit-code origin HEAD` で既定ブランチ名と最新コミット ID をまとめて取得します。元の `gitcleanbr` の `gh repo view` と `git ls-remote` の二段階を、Git のリモート照会一回にしています。[Git の `--symref` 仕様](https://git-scm.com/docs/git-ls-remote#Documentation/git-ls-remote.txt---symref)に基づく構成です。

不足オブジェクトの自動取得を防ぐため、Git に `--no-lazy-fetch` を指定します。対応していない Git は処理開始時に失敗します。ローカルの replacement object でマージ判定が変わらないように、`GIT_NO_REPLACE_OBJECTS=1` も指定します。

### 完全一致と仮想マージ

履歴上マージ済みでない先端は、Git の [三点記法](https://git-scm.com/docs/gitrevisions#_the_three_dot_symmetric_difference_notation)（先端OID...既定ブランチOID）を `git rev-parse --revs-only` に渡して共通祖先を求めます。一意の共通祖先から先端への非空の変更が、既定ブランチの同一時点で全パス・OID・権限とも一致する場合に候補とします。

- `git diff-tree --stdin --raw -r -z --no-abbrev --no-renames` で固定 OID のツリーペアを比較。128先端単位で重複比較を省きます。rename は削除・追加の両方が一致する必要があります。
- ツリー ID が同一なら差分を省略。共通祖先と先端が同一なら保持、既定ブランチと共通祖先が同一なら過去を探索、先端と既定ブランチが同一なら候補。
- 最新で一致しない場合は `git rev-list --format=%H%x20%P%x20%T --no-commit-header --first-parent --ancestry-path 共通祖先OID..既定ブランチOID` で過去のツリーを取得し、128ツリーずつ比較。破棄されたマージ側や別々の時点の部分一致は証拠にしません。後から取り消されても過去の完全一致は有効です。
- 履歴ツリーが128個超なら最古の状態を先に比較し、必要に応じて `git rev-list --objects --no-object-names 既定ブランチOID` で必要 blob が存在しない先端を除外します。削除パス・gitlink は blob を要求せず、権限変更も比較します。blob の存在だけでは取り込み証明にしません。

br の追加検査では第一親履歴の M とその第一親 P を比較し、非空の変更が先端 T の変更パスと重なるものについて `git merge-tree --write-tree P T` を実行します。rename 検出の有無の両方で競合なく M のツリーを完全再現できることが条件です。128組ずつ検査し、blob 不在による除外は使いません。元オブジェクトを alternate で参照する一時 bare 領域にのみ書き込み、外部設定・replace・カスタムドライバーを隔離して組み込み text merge を使います。shallow/graft 履歴では行いません。

[raw 差分](https://git-scm.com/docs/git-diff-tree#_raw_output_format) のパスは NUL 区切りのバイト列として扱い、相対表示・外部 diff・textconv・submodule 差分の無視を無効にします。OID・応答数・要求との対応を検証し、照会失敗や不正応答で削除前に停止します。パッチの類似性は使いません。結果・オブジェクト集合は実行中だけ再利用し、次回へのキャッシュはしません。大規模リポジトリでは列挙・集合保持にも時間とメモリを要します。元の作業ツリー・index・ref・オブジェクト領域は変更せず、自動取得もしません。削除直前には先端と worktree 使用状態を再確認します。

## 削除の一括処理

削除候補をブランチ名順に、最大128本、名前の引数が終端を含めて合計16KiB以内の組に分けます。2本以上の組は `git branch -D` の一回の起動で削除し、1本だけの組は個別に再確認して削除します。Git の `reference-transaction` フックの `prepared` 段階で、ロック取得後にその組の全候補の OID・HEAD・worktree 使用状態・symbolic 状態を別の Git プロセスで読み直します。初期 OID と一致し、保護対象に変わっていない場合だけ削除の確定を許可します。

フックには現在の実行ファイルへのシンボリックリンクを使用します。一時ディレクトリは PID・時刻・連番を含む名前で排他的に `0700` で作成し、期待する参照情報と検査結果を置きます。終了経路では一時領域を片付けます。`core.hooksPath` は削除コマンドに限定して指定します。既存の実行可能なフックがある場合は元の個別処理を使います。Git がフック実行前に変更する PATH に影響されないよう、検査に使う Git 実行先は親プロセスで絶対パスに解決します。

状態変化による拒否や参照ロック競合ではその組を個別処理に戻し、各枝を再確認します。検査の実行失敗・応答不正では以降の組も中止し、それまでに完了した削除を報告します。参照削除後のブランチ設定処理で失敗した場合も、削除済みの枝を結果から落とさず失敗として報告します。参照ロックと他プロセスの worktree 作成を共通のロックで管理する構成ではないため、最終確認後の同時操作を完全に防ぐ保証はありません。

## SSH 接続

macOS / Linux で通常の OpenSSH 6.7 以降を使う SSH リモートには、照会時に次のオプションを自動適用します。

- `ControlMaster=auto`：接続があれば再利用し、なければ接続を作ります。
- `ControlPersist=60`：最後の利用から60秒間、OpenSSH が接続を保持します。
- `SendEnv=GIT_PROTOCOL`：接続を再利用した場合も、その照会が選んだ Git プロトコルをサーバーへ渡します。
- `ControlPath=/tmp/giclean-ssh-<uid>/cm-<url-hash>-%C`：利用者とリモート URL ごとに共有先を分けます。`%C` は接続先のホスト・ポート・ユーザーなどを区別します。

制御ソケットのディレクトリは所有者本人だけがアクセスできる `0700` で作成し、所有者・権限・シンボリックリンクでないことを確認します。接続共有は OpenSSH が管理し、Rust の常駐プロセスは起動しません。

`GIT_SSH_COMMAND` / `GIT_SSH` / `GIT_SSH_VARIANT`、Git の `core.sshCommand` / `ssh.variant` が指定済みの場合は、自動適用せず、その指定に従います。OpenSSH が対応していない場合や安全なソケットディレクトリを用意できない場合も、通常の Git 接続を使います。HTTPS やローカルリモートには適用しません。

この自動適用時に `protocol.version` が未指定なら、リモート照会に限って Git のプロトコル v0 を指定します。v2 の能力交渉後の `ls-refs` 要求を省き、通信往復を一回減らします。v0 は全参照の広告を受信するため、参照が非常に多い環境では v2 の方が適する可能性があります。リポジトリ・グローバル設定・コマンドスコープの環境変数で `protocol.version` が明示されている場合は維持します。Git の設定ファイルやリモート設定は書き換えません。[プロトコルの選択](https://git-scm.com/docs/git-config#Documentation/git-config.txt-protocolversion)と [v2 の参照照会](https://git-scm.com/docs/protocol-v2#_ls_refs)は Git の公式仕様に従います。

鍵・ホスト鍵検証・ProxyJump など、通常の OpenSSH 設定は引き継ぎます。SSH 設定ファイルやシェル設定は変更しません。共有するのは接続だけで、既定ブランチ名・コミット ID は毎回リモートへ問い合わせます。初回接続の待ち時間は残ります。

### 既存の接続共有設定を使う場合

ツールによるオプションの自動適用を避けるには、SSH コマンドを明示します。

```sh
GIT_SSH_COMMAND=ssh giclean br --dry-run
```

この場合は通常の Git と同じ設定で接続します。例えば、ほかの Git 操作とも共有する設定を利用者の `~/.ssh/config` に置く場合は以下の形です。

```sshconfig
Host github.com
    ControlMaster auto
    ControlPersist 60
    ControlPath ~/.ssh/cm-%C
```

ホスト名は実際の接続先に合わせてください。設定の意味は [OpenSSH 公式マニュアル](https://man.openbsd.org/ssh_config#ControlMaster)、明示的な SSH コマンドの扱いは [Git の環境変数](https://git-scm.com/docs/git#Documentation/git.txt-codeGITSSHCOMMANDcode)を参照してください。

## gitcleanbr からの移行

既存の `gitcleanbr` 関数は自動置換しません。動作確認後に利用者の dotfiles 側で変更する場合は、次のように `br` を明示します。確認だけの場合は呼び出し元で `--dry-run` を指定してください。

```sh
gitcleanbr() { giclean br "$@"; }
```

## 背景資料

- [Rust 化の引き継ぎ資料](https://chatgpt.com/space/page_9253f07aeb948191a99222be36b4ffd6)
- [元の gitcleanbr](https://github.com/kosnu/dotfiles/blob/1fd56078ea2032d5e769613c0632f90623101785/.zshrc#L64)
- [Git: for-each-ref](https://git-scm.com/docs/git-for-each-ref) / [branch](https://git-scm.com/docs/git-branch)
- [速度検証](performance.md)

## 共通の判定結果

`decision::Decision` は対象・OID・観測時刻・理由コード・根拠を保持し、削除可否を `Deletable` / `Protected` / `Unknown` に分類します。未検査・失敗・状態変化は未マージと区別し、未取得の根拠を補うための追加照会はしません。

`RunReport` は判定と実行結果を分離し、途中で失敗しても収集済みの結果を保持します。判定は削除許可ではなく観測記録であり、直前再検査は必須です。表示は `render` に置き、理由コードと分離します。[出力契約](json-output.md)を参照してください。

## 利用中の worktree の保護

削除可否は Git・PR・ローカル変更・待機期間などで判定し、Codex 等のプロセスやセッション履歴は参照しません。利用中でも条件を満たせば削除され得るため、残す worktree は利用者または利用ツールが `git worktree lock <path>` で保護します。
