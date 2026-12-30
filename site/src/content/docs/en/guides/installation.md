---
title: Installation
description: How to install WinXMerge on your system.
---

## Download

Pre-built binaries are available from the [GitHub Releases](https://github.com/masak1yu/winxmerge/releases) page.

| Platform | File |
|----------|------|
| macOS (Apple Silicon) | `winxmerge-macos-aarch64.zip` |
| Linux (x86_64) | `winxmerge-linux-x86_64.tar.gz` |
| Windows (x86_64) | `winxmerge-windows-x86_64.zip` |

## Updating

Choose **Help → Check for Updates...** (v0.57.0 or later) to see whether a newer version is available and read its release notes. Download the new version from the release page and replace the old one.

On macOS (Apple Silicon, v0.58.0 or later), **Download and update** does this for you. The app checks the SHA-256, signature and notarization before replacing itself, and asks about unsaved changes before restarting. If the new version does not start, the previous one is next to it as `WinXMerge x.y.z (backup).app`; it is removed once the new version has started.

On Linux (x86_64, v0.59.0 or later), **Download and update** replaces the `winxmerge` executable in the same way. The app checks the SHA-256 published by GitHub and that the new version runs on your system before replacing itself. The previous version is kept as `winxmerge-x.y.z.backup` until the new one has started. The Linux download is not signed, so these checks catch a damaged download but not a release that was itself tampered with.

This needs the app to be in a folder you can write to, such as Applications on macOS or `~/.local/bin` on Linux. On macOS, if you opened it straight from the Downloads folder, move it first. If you installed it with a package manager, update it there.

The app connects to GitHub only when you choose this menu item. It does not send your version number or any usage data.

## Web Version

No installation required — try WinXMerge directly in your browser at **[wasm.winxmerge.app](https://wasm.winxmerge.app)**.

## Build from Source

### Prerequisites

- [asdf](https://asdf-vm.com/) or [mise](https://mise.jdx.dev/) installed
- macOS / Linux / Windows (WSL)

### Steps

```bash
# Clone the repository
git clone git@github.com:masak1yu/winxmerge.git
cd winxmerge

# Install Rust via asdf
asdf plugin add rust
asdf install

# Build
cargo build --features desktop

# Run tests
cargo test --features desktop

# Launch the app
cargo run --features desktop
```

## Build WASM Version

```bash
# Install WASM target and trunk
rustup target add wasm32-unknown-unknown
cargo install trunk

# Development server
trunk serve

# Production build (outputs to dist/)
trunk build --release
```

## macOS App Bundle

To build a `.app` bundle with the Finder Sync Extension:

```bash
./scripts/build-macos-bundle.sh
```

The resulting `WinXMerge.app` will be in the `target/` directory.
