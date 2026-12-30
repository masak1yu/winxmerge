---
title: インストール
description: WinXMerge のインストール方法。
---

## ダウンロード

ビルド済みバイナリは [GitHub Releases](https://github.com/masak1yu/winxmerge/releases) ページからダウンロードできます。

| プラットフォーム | ファイル |
|----------|------|
| macOS (Apple Silicon) | `winxmerge-macos-aarch64.zip` |
| Linux (x86_64) | `winxmerge-linux-x86_64.tar.gz` |
| Windows (x86_64) | `winxmerge-windows-x86_64.zip` |

## アップデート

**Help → Check for Updates...**（アップデートを確認、v0.57.0 以降）で、新しい版があるかとリリースノートを確認できます。新しい版はリリースページからダウンロードし、古いものと入れ替えてください。

macOS（Apple シリコン、v0.58.0 以降）では、**ダウンロードして更新** を押すとアプリが入れ替えまで行います。入れ替える前に SHA-256、署名、公証を確認し、再起動の前に未保存の変更を確認します。新しい版が起動しない場合、前の版が隣に `WinXMerge x.y.z (backup).app` として残っています。新しい版が起動すると自動で消えます。

Linux（x86_64、v0.59.0 以降）でも、**ダウンロードして更新** で実行ファイル `winxmerge` を入れ替えられます。入れ替える前に、GitHub が公開している SHA-256 と、新しい版がお使いの環境で起動できることを確認します。前の版は、新しい版が起動するまで `winxmerge-x.y.z.backup` として隣に残ります。Linux の配布ファイルには署名がないため、壊れたダウンロードは検出できますが、リリース自体の改ざんは検出できません。

macOS の「アプリケーション」や Linux の `~/.local/bin` など、書き込めるフォルダに置いてある必要があります。macOS でダウンロードフォルダから直接開いた場合は、先に移してください。パッケージ管理で入れた場合は、そちらで更新してください。

GitHub に接続するのは、このメニューを選んだときだけです。使っている版の番号や利用状況は送りません。

## Web版

インストール不要 — ブラウザで直接 **[wasm.winxmerge.app](https://wasm.winxmerge.app)** にアクセスしてお試しください。

## ソースからビルド

### 前提条件

- [asdf](https://asdf-vm.com/) または [mise](https://mise.jdx.dev/) がインストール済み
- macOS / Linux / Windows (WSL)

### 手順

```bash
# リポジトリをクローン
git clone git@github.com:masak1yu/winxmerge.git
cd winxmerge

# asdf で Rust をインストール
asdf plugin add rust
asdf install

# ビルド
cargo build --features desktop

# テスト実行
cargo test --features desktop

# アプリを起動
cargo run --features desktop
```

## WASM版のビルド

```bash
# WASMターゲットとtrunkをインストール
rustup target add wasm32-unknown-unknown
cargo install trunk

# 開発サーバー
trunk serve

# 本番ビルド（dist/ に出力）
trunk build --release
```

## macOS アプリバンドル

Finder Sync Extension 付きの `.app` バンドルをビルドするには：

```bash
./scripts/build-macos-bundle.sh
```

`target/` ディレクトリに `WinXMerge.app` が生成されます。
