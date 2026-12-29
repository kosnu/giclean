# Claude Code の公開情報調査

日本語 | [English](claude-code.en.md)

現行の giclean は利用状況を判定しません。[Git のロック](../design.md#利用中の-worktree-の保護)で worktree を保護します。以下は当時の調査記録です。

2026年11月13日の [#26](https://github.com/kosnu/giclean/issues/26) の調査は公開資料のみを対象とし、実機・アカウント・実セッションは使っていません。

## 確認できた事項と限界

| 公開情報で確認できた事項 | giclean で利用する場合の判断・限界 |
| --- | --- |
| SDK の `list_sessions()` は過去セッションを列挙し、`cwd` と更新時刻等を返す。`include_worktrees` で関連 Worktree の履歴も含められる | 関連付けの材料。稼働一覧ではないため履歴だけなら `Historical`。ページング/範囲の不足は `Unknown`。[SDK 公式資料](https://code.claude.com/docs/en/agent-sdk/python#list-sessions) |
| 同 API の結果には `summary`、`first_prompt` 等も含まれる | 「メタデータ API」でも会話由来の内容が混ざる。将来の実装は `cwd` 等の必要項目だけを扱う方式を検討し、応答全体を収集/ログ出力しない。[返却型](https://code.claude.com/docs/en/agent-sdk/python#return-type-sdksessioninfo) |
| hook 共通入力には `session_id` と実行時 `cwd` がある。`SessionStart` は開始/再開、`SessionEnd` は終了時のイベント。`Stop` は応答完了時のイベント | 開始/再開の正の証拠を取る候補。`Stop` をセッション終了扱いしない。hook 未導入・無効化・失敗・取りこぼしを非稼働の根拠にしない。[hooks 公式資料](https://code.claude.com/docs/en/hooks#common-input-fields)、[開始](https://code.claude.com/docs/en/hooks#sessionstart)、[終了](https://code.claude.com/docs/en/hooks#sessionend)、[Stop](https://code.claude.com/docs/en/hooks#stop) |
| hook の `cwd` は Worktree/作業先の変更に追随する一方、`CLAUDE_PROJECT_DIR` は開始元に残る | 開始元の環境変数だけで Worktree を識別できない。複数作業先を落とさない設計が必要。[パスの扱い](https://code.claude.com/docs/en/hooks#reference-scripts-by-path) |
| SDK は会話履歴を保持して再開する仕組みを持つ | 履歴の存在・古さを現在の非稼働に読み替えない。本文読み取り API を検出に使わない。[セッションの公式説明](https://code.claude.com/docs/en/agent-sdk/sessions) |

## 未確認事項

- CLI、Desktop、SDK、別 home、リモートを含む全参照を取得できるか。
- 全セッションで hook が有効で、異常終了や再開時にもイベントを取りこぼさないか。
- バージョン差、複数 cwd、subagent、移動、symlink、消失パスに対応し、必要な項目だけを取得できるか。
- 実環境での精度、性能、対応バージョン。

実装時は未対応版・解析/読取失敗・範囲不明を `Unknown` / `Err`、履歴のみを `Historical` として保持します。自動 stale 判定やロック掃除は行いません。

将来の検証には公開仕様から作った合成 fixture と一時 Git リポジトリを使い、
active/idle/承認・入力待ち/履歴のみ/不明/エラー、複数作業先、初回観測後の状態変化、
dry-run と削除直前の再検査を含めます。Claude Code の実機利用は本 Issue の完了条件に含みません。

Codex 側の安全方針の根拠は [#24 の調査コメント](https://github.com/kosnu/giclean/issues/24#issuecomment-6821707702)
です。Codex 固有の検出と `wt` 接続は #25 の範囲で、今回の調査には含めていません。
