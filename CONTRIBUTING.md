# 開発手順

## 環境

- 開発・CI・配布ビルドは [`rust-toolchain.toml`](rust-toolchain.toml) で指定した Rust / Cargo を使います。
- 最低対応 Rust（MSRV）は 1.89 です。ビルド用の固定バージョンとは別に、`Cargo.toml` で宣言しています。
- Git 2.47 以降。macOS / Linux を対象にしています。
- 性能チェックには Python 3（標準ライブラリのみ）も使用します。
- [rustup](https://rustup.rs/) の利用を想定しています。外部クレートの導入は不要です。

`RUSTUP_TOOLCHAIN` や rustup のディレクトリ設定が指定されていると、ツールチェーンファイルより優先されます。使用バージョンは `rustup show active-toolchain` で確認できます。

## 実行とビルド

```sh
rustup toolchain install
cargo run -- br --dry-run
make fmt    # フォーマット
make check  # フォーマット・Clippy・テスト
make build  # target/release/giclean を生成
```

PATH 上で利用する場合は、`make install` で Cargo の bin ディレクトリにインストールします。通常は `~/.cargo/bin` です。内部では `cargo install --path . --locked` を実行します。

### 実時間の性能チェック

CI は同じ Linux / macOS ランナーで変更前後のリリースバイナリを比較します。PR は取り込み先、push は直前のコミット（新規ブランチは親）を基準にし、親のない初期コミットではスキップします。

一時リポジトリで通常マージ20本・完全一致10本・未マージ100本・混在・過去に完全一致する10本を12組のペアで測定し、**中央値が30%超かつ30ms超悪化すると失敗**します。初回の閾値超過時は同条件で12組を追加し、全24組の中央値で判断します。ウォームアップ後に交互に実行し、準備・ビルド・復元・事後検査は計測外です。削除結果、残存参照、HEAD・作業差分、FETCH_HEAD の不在も確認します。

```sh
python3 scripts/check_performance.py --baseline /path/to/before/giclean --candidate target/release/giclean
```

全サンプルと中央値・変化率は CI ログ、ジョブサマリー、`performance-results.json` に残ります。実ネットワーク・SSH・wt は対象外です。初回2秒未満・再利用時1秒未満は実環境での手動計測目標（[過去の実測](docs/performance.md)）。小さな悪化の累積や異なる履歴構成は網羅しません。

## 検証

`make check` は fmt、Clippy（警告をエラー扱い）、Rust 全ターゲットのテスト、Python unittest を実行します。`make build` は locked release build です。

結合テストは一時リポジトリと bare origin を使用します。Git のグローバル設定を隔離し、実リポジトリ・外部ネットワーク・実セッションには触れません。wt の GitHub API 境界はテスト用 gh、SSH はローカル upload-pack で検証します。主な対象:

- br: 取り込み判定、保護条件、SHA-1 / SHA-256、履歴・差分・バッチ境界、削除直前の競合と部分失敗。
- wt / wt prune: PR と活動時刻、変更・ignored・操作途中、登録と履歴損失の判定。
- repos / batch: 探索範囲、重複排除、bare・linked・入れ子、symlink、パスとエラーの隔離。
- Git / SSH: 起動・照会回数、明示設定、ソケット安全性、プロトコル、PTY 進捗と認証入力。

詳細なケースは [tests](tests/) と [性能チェック](scripts/check_performance.py) を正本とします。振る舞いを変更したら適切な結合テストを追加し、`make check` と `make build` を実行してください。リモート CI の成功は実行結果で確認します。

## 配布とドキュメント

公開・配布ライセンスは未設定で、`Cargo.toml` は `publish = false` にしています。

バージョンは `Cargo.toml` の `package.version` を正本とし、対応する `vX.Y.Z` タグと GitHub Releases で管理します。通常の修正は patch、機能追加は minor、互換性を壊す変更は major を更新します。`Cargo.lock` と `giclean --version` も同じバージョンに揃えます。`--version` はビルド時に `Cargo.toml` から埋め込まれます。

リリース手順:

1. `Cargo.toml` のバージョンを更新し、`cargo check` で `Cargo.lock` を同期します。初回は既存の `0.1.0` を使います。
2. `make check` と `make build` を実行し、変更を `main` に反映します。
3. リリース対象の `main` のコミットに注釈付きタグを作り、そのタグだけを push します。例（X.Y.Z は対象バージョン）:

   ```sh
   git tag -a vX.Y.Z -m "giclean vX.Y.Z"
   git push origin vX.Y.Z
   ```

4. GitHub Actions の `Release` が成功したことと、[GitHub Releases](https://github.com/kosnu/giclean/releases) の公開内容を確認します。

`Release` はタグと `Cargo.toml` の一致を確認し、macOS / Linux の x86_64 / aarch64 それぞれで `make check` と `make build` を実行します。すべて成功した場合に、バージョン・ターゲット名付きの `.tar.gz`、`SHA256SUMS`、自動生成したリリースノートを公開します。Linux 版は Ubuntu 24.04 上でビルドするため、配布先には glibc 2.39 以降が必要です。

`0.2.0-rc.1` のようなバージョンと `v0.2.0-rc.1` タグは GitHub の prerelease として公開します。一度公開したタグは移動・再利用せず、修正は新しいバージョンでリリースします。crates.io への公開は行いません。

[README](README.md) は概要、インストール、基本の使い方と詳細へのリンクに絞ります。コマンドの仕様と制約は [br の仕様](docs/commands/br.md)・[wt の仕様](docs/commands/wt.md)、設計判断や SSH 接続の説明は [設計](docs/design.md)に記載します。
