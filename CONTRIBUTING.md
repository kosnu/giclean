# 開発手順

日本語 | [English](CONTRIBUTING.en.md)

## 環境

macOS または Linux で Git 2.47 以降、[rustup](https://rustup.rs/)、性能チェック用の Python 3 を用意します。外部クレートや Python パッケージは不要です。

開発・CI・配布には [rust-toolchain.toml](rust-toolchain.toml) の Rust と Cargo を使います。最低対応版は `Cargo.toml` の Rust 1.89 です。`RUSTUP_TOOLCHAIN` やディレクトリ設定が優先されるため、`rustup show active-toolchain` で確認します。

## 実行とビルド

```sh
rustup toolchain install
cargo run -- br --dry-run
make fmt    # フォーマット
make check  # フォーマット・Clippy・テスト
make build  # target/release/giclean を生成
```

`make install` は `cargo install --path . --locked` を実行し、Cargo の bin ディレクトリ（通常は `~/.cargo/bin`）にインストールします。

### 実時間の性能チェック

CI は Linux と macOS の各ランナーでリリースビルドを比較します。基準は PR のマージ先、push 前のコミット、新規ブランチの親です。親がない場合は省略します。

各条件で両版を2回ずつウォームアップし、順序を交互に変えて12組を測定します。中央値が30%超かつ30ms超悪化した場合は12組を追加します。全24組の中央値でも両方の閾値を超えると失敗します。

```sh
python3 scripts/check_performance.py --baseline /path/to/before/giclean --candidate target/release/giclean
```

測定値は CI ログ、ジョブサマリー、`performance-results.json` で確認します。準備・復元・検査は計測外です。実ネットワーク、SSH、`wt` は対象外です。初回2秒未満・再利用時1秒未満は[手動計測の目標](docs/performance.md)です。

## 検証

1. 振る舞いを変更したら、[結合テスト](tests/)を追加します。性能の測定条件は[検証スクリプト](scripts/check_performance.py)で確認します。
2. `make check` で書式、Clippy（警告もエラー）、Rust の全ターゲット、Python の単体テストを確認します。
3. `make build` でロックファイルを使ってリリースビルドを作成します。
4. CI の成功を報告する前に、リモートの結果を確認します。

削除テストは一時リポジトリと bare の `origin` に限定します。Git のグローバル設定を隔離し、実セッションや外部ネットワークには接続しません。GitHub API にはテスト用 `gh`、SSH にはローカルの `upload-pack` を使います。

## 配布とドキュメント

公開・配布ライセンスは未設定です。`publish = false` を維持し、crates.io には公開しません。

`Cargo.toml` の `package.version` を基準に、修正は patch、機能追加は minor、破壊的変更は major を更新します。`giclean --version` はビルド時にこの値を使います。

1. `Cargo.toml` のバージョンを更新し、`cargo check` で `Cargo.lock` を同期します。
2. `make check` と `make build` を実行し、変更を `main` に反映します。
3. `main` の対象コミットに注釈付きタグを作ります。`X.Y.Z` は対象バージョンに置き換え、そのタグだけを push します。

   ```sh
   git tag -a vX.Y.Z -m "giclean vX.Y.Z"
   git push origin vX.Y.Z
   ```

4. GitHub Actions の `Release` が成功したことと、[GitHub Releases](https://github.com/kosnu/giclean/releases) の公開内容を確認します。

`Release` はタグと `Cargo.toml` の一致を確認し、macOS / Linux の x86_64 / aarch64 それぞれで `make check` と `make build` を実行します。すべて成功した場合に、バージョン・ターゲット名付きの `.tar.gz`、`SHA256SUMS`、自動生成したリリースノートを公開します。Linux 版は Ubuntu 24.04 上でビルドするため、配布先には glibc 2.39 以降が必要です。

`0.2.0-rc.1` のようなバージョンと `v0.2.0-rc.1` タグは GitHub の prerelease として公開します。一度公開したタグは移動・再利用せず、修正は新しいバージョンでリリースします。

[README](README.md) は概要、インストール、基本の使い方と詳細へのリンクに絞ります。コマンドの仕様と制約は [br の仕様](docs/commands/br.md)・[wt の仕様](docs/commands/wt.md)、設計判断や SSH 接続の説明は [設計](docs/design.md)に記載します。

## 日本語版と英語版を同期する

1. 同じディレクトリの `名前.md` と `名前.en.md` を同時に更新します。
2. 冒頭の言語リンクは対訳へ、本文のリンクは同じ言語のページや見出しへ向けます。既存のリンク先も維持します。
3. コマンド例、動作要件、削除条件、保護対象、`--dry-run`、自動 fetch を行わない点を照合します。
4. 両言語のプレビューで各リンク先を確認します。
