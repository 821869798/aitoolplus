<div align="center">
  <p><img src="assets/aitoolplus_icon.png" alt="AIToolPlus Logo" width="108" /></p>
  <h1>AIToolPlus</h1>
  <p><strong>A High-Performance Native AI Coding Assistant Configuration Workbench &amp; Workspace</strong></p>
  <p>GPU Hardware-Accelerated Native Rendering · Sub-100ms Cold Start · Ultra-Low Memory · Zero Electron or WebView Overhead</p>

  <p>
    <a href="https://github.com/821869798/aitoolplus/releases/latest"><img src="https://img.shields.io/github/v/release/821869798/aitoolplus?style=for-the-badge&color=2563eb" alt="Latest Release" /></a>
    <a href="https://github.com/821869798/aitoolplus/releases"><img src="https://img.shields.io/github/downloads/821869798/aitoolplus/total?style=for-the-badge&color=10b981" alt="Downloads" /></a>
    <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-2024%20(1.100+)-dea584?style=for-the-badge&logo=rust&logoColor=white" alt="Rust Edition 2024" /></a>
    <a href="https://github.com/zed-industries/zed"><img src="https://img.shields.io/badge/UI-GPUI%20Kit-7c3aed?style=for-the-badge" alt="GPUI Kit" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--or--later-blue?style=for-the-badge" alt="License: GPL-3.0-or-later" /></a>
  </p>

  <p>
    <a href="./README.md">English</a> ·
    <a href="./README_ZH.md">简体中文</a> ·
    <a href="#installation--download">Installation</a> ·
    <a href="#screenshots">Screenshots</a> ·
    <a href="#highlights--key-features">Key Features</a> ·
    <a href="#technology-stack">Tech Stack</a> ·
    <a href="#development--building">Development</a> ·
    <a href="#acknowledgements">Acknowledgements</a> ·
    <a href="https://github.com/821869798/aitoolplus/releases/latest">Latest Release</a>
  </p>

  <p><img src="docs/screenshots/banner-en.png" alt="AIToolPlus Overview Banner" width="860" /></p>
</div>

`AIToolPlus` is a **native, ultra-fast desktop workbench designed for developers using AI coding assistants**. It addresses fragmented configurations across multiple AI CLI tools (Claude Code, Codex, OpenCode, OpenClaw, Pi, MiniMax Code, Grok, etc.), tedious endpoint switching, lack of real-time Token and cost monitoring, and quota exhaustion issues in multi-account environments.

Built with **pure Rust** and powered by the **GPUI Kit** framework (the same engine backing the Zed editor), AIToolPlus delivers instant UI responsiveness, GPU hardware-accelerated rendering, and a fraction of the system memory footprint compared to Electron or WebView-based alternatives.

---

## Supported AI Ecosystems

`AIToolPlus` natively integrates and supports the following AI coding CLI tools and runtime environments:

| Tool / Environment | Core Capabilities |
| :--- | :--- |
| **Claude Code** | Provider presets, endpoint switching, model mappings, prompt injection, plugin lifecycle, rich session parsing |
| **Claude Desktop** | Multi-profile switching and native configuration monitoring |
| **Codex** | TOML config management, model redirection/catalog, reasoning effort presets, plugin manager, MCP interoperability |
| **Grok** | Dedicated provider management, endpoint routing, session tree navigation, and cache clearing |
| **Kimi** | Kimi assistant configuration sync, model catalog, and endpoint management |
| **OpenCode / OpenClaw** | Provider hierarchy, default/fallback model selection, local add-on bridging, SQLite V2 session & usage analytics |
| **Pi** | Extensions & built-in extensions lifecycle, composite settings merge, multi-package retention, session usage |
| **MiniMax Code (MCode)** | `~/.minimax` `config.yaml` custom providers with `defaultModel` guard, `mcp.json`, Skills, 32 KiB `AGENTS.md`, SQLite sessions & usage |
| **Hermes / DSH** | Multi-provider catalog, DSH reasoning effort & credential isolation, memory settings, session & usage parsing |
| **Universal Agent (`~/.agents`)** | Shared cross-tool Skills and MCP directory synchronization |
| **Antigravity (Dedicated)** | Multi-account quota tracking, Gemini 5-hour/weekly quotas, Claude/GPT quotas, incremental session usage sync, exhaustion alerts |

---

## Installation & Download

> [!IMPORTANT]
> **Official Distribution Security Notice**: Please only download installers from official GitHub Releases. Never run modified binaries from untrusted third-party sources to ensure your API keys and credentials remain secure.

### Windows (`x64 / x86_64`) Official Installer & Portable Archive

Download directly from the [GitHub Releases Page](https://github.com/821869798/aitoolplus/releases/latest):
- **Installer (`x64`)**: `aitoolplus-windows-x64-setup.exe` (Inno Setup installer, supports clean upgrades and uninstallation)
- **Portable (`x64`)**: `aitoolplus-windows-x86_64.zip`
- **In-App Auto Update**: Features one-click update checks, real-time download progress with EMA smoothing, and domestic CDN mirror acceleration.

### macOS (Apple Silicon / arm64)

Download `aitoolplus-macos-arm64.dmg` from the [GitHub Releases Page](https://github.com/821869798/aitoolplus/releases/latest), open the disk image, and drag **`AIToolPlus.app`** into the **`Applications`** folder.

> [!NOTE]
> **First-Launch Gatekeeper Notice**: Since the macOS build currently uses ad-hoc code signing without an Apple Developer ID notarization certificate, macOS may prompt *"AIToolPlus.app is damaged and can't be opened"*. Run the following command once in Terminal to clear the quarantine attribute, and then launch normally:
> ```bash
> xattr -cr /Applications/AIToolPlus.app
> ```

### Linux (`x86_64` & `ARM64`)

Download the package matching your architecture from the [GitHub Releases Page](https://github.com/821869798/aitoolplus/releases/latest):
- **Debian / Ubuntu (`.deb`)**:
  ```bash
  # x86_64
  sudo apt install ./aitoolplus-linux-amd64.deb

  # ARM64
  sudo apt install ./aitoolplus-linux-arm64.deb
  ```
- **Universal Tarball (`.tar.gz`)** *(for Arch, Fedora, openSUSE, NixOS, etc.)*:
  - `aitoolplus-linux-x86_64.tar.gz` (`x86_64`) / `aitoolplus-linux-aarch64.tar.gz` (`ARM64`)
  - Extract and run `./aitoolplus` directly, or run `./install.sh` inside the extracted folder to install to `~/.local/bin` and add a desktop menu entry.
  - Requires a Vulkan-capable GPU driver and standard desktop libraries (`libgtk-3-0`, `libayatana-appindicator3-1`, `libxkbcommon0`, `libxkbcommon-x11-0`, `libwayland-client0`, `libfontconfig1`).

---

## Screenshots

| Provider Management & Workspace | Antigravity Multi-Account 3-Column Quota |
| :---: | :---: |
| ![Providers & Workspace](docs/screenshots/readme-providers.png) | ![Antigravity Quota](docs/screenshots/readme-antigravity.png) |
| **Token Usage Analytics & Smooth Trend Chart** | **Skills Store & Multi-Repo Git Manager** |
| ![Usage Analytics & Trend](docs/screenshots/readme-usage.png) | ![Skills Repo Manager](docs/screenshots/readme-skills.png) |
| **MCP Server Management & Live Validation** | **App Updater & Domestic CDN Acceleration** |
| ![MCP Server Management](docs/screenshots/readme-mcp.png) | ![App Updater & CDN Mirrors](docs/screenshots/readme-settings.png) |

---

## Highlights & Key Features

### 1. ⚡ Native Performance & Ultra-Low Resource Usage
- **Pure Rust + GPUI Kit**: Replaces heavy Chromium runtimes with direct GPU rendering. Cold starts take less than 100ms, while memory usage remains consistently under 50MB.
- **Non-blocking Concurrency**: Powered by Tokio and non-blocking channels. Network speed testing, file scanning, and config synchronization run smoothly in background threads without UI jitter.

### 2. 🛡️ Antigravity Multi-Account Quota & Exhaustion Alerts
- **Three-Column Information Architecture**:
  - **Column 1 (Gemini Quota)**: Displays 5-hour rolling quota and weekly quota progress bars.
  - **Column 2 (Claude / GPT Quota)**: Displays multi-model quotas and reset countdowns.
  - **Column 3 (Actions)**: Instant account switching, editing, speed tests, and quota refreshes.
- **Weekly Quota Exhaustion Warning**: Real-time tracking of weekly usage. If a weekly quota reaches 0%, a distinct crimson warning badge is applied to prevent workflow interruptions.
- **Multi-Modal Import Ecosystem**: Supports **automated Google Web OAuth**, **RefreshToken instant import**, and 1-click import from existing Antigravity desktop clients.

### 3. 📊 Token Usage Analytics & Cost Trend Curves
- **CC-Switch Algorithm Parity**: Track Token consumption, request volume, and costs across daily, weekly, and monthly dimensions.
- **Pi through Antigravity**: When both tools are visible, combined statistics use the native Antigravity steps for a mapped `pi-antigravity-bridge` turn instead of adding Pi's estimate. If no matching native usage is available, Pi's record is kept. Each tool's own view still shows its original records.
- **Smooth Cubic Bézier Trend Line**: Hover and interact with data points to view detailed model breakdowns. Tooltips automatically vanish when the cursor leaves the chart boundary.
- **Custom Model Pricing Multipliers**: Ships with official reference rates and allows customized price multipliers for third-party API proxy gateways.
- **Seamless Data Import**: One-click import for legacy CC-Switch and TokenRouter databases.

### 4. 🧩 MCP Server & Skills Ecosystem
- **MCP Server Controls**: Quick toggle switches with real-time JSON syntax highlighting and schema validation.
- **Multi-Source Skills Management**:
  - Discover skills from the official store, local ZIP archives, or Git repositories (GitHub, Gitee, GitLab, self-hosted).
  - **Windows NTFS Junctions**: Centrally manage skills and project them to Claude Code, Codex, and other tool directories without duplicating files.

### 5. 🚀 In-App Updates with Domestic CDN Mirror Support
- **Dual API Compatibility**: Supports both standard GitHub Releases API and lightweight `latest.json` manifests.
- **Fast Regional Mirrors**: Built-in 1-click switching between `GitHub Official`, `ghproxy.net (Recommended)`, `mirror.ghproxy`, `gh-proxy.com`, and custom CDN proxies, delivering 10–50 MB/s download speeds in mainland China.
- **EMA Smooth Speed Calculation**: Employs an exponential moving average (`speed = speed * 0.7 + speed_calc * 0.3`) to eliminate bandwidth display jitter.
- **Atomic Safe Replacement**: Validates SHA-256 integrity, streams into `.tmp` files, and automatically launches the official Windows installer.

### 6. 🔒 Data Privacy, Snapshots & Cloud Backup
- **Local Multi-Version Snapshots**: Create full configuration snapshots and rollback at any time.
- **WebDAV Cloud Synchronization**: Compatible with standard WebDAV servers (such as Jianguoyun) for cross-device backup and recovery.
- **Hardware-Level Encryption**: Sensitive credentials and API keys are protected using Windows DPAPI.

---

## Technology Stack

- **Core Language**: [Rust 2024 Edition](https://www.rust-lang.org/) (MSRV 1.100+)
- **UI Framework**: [GPUI Kit](https://github.com/zed-industries/zed) (GPU hardware-accelerated desktop UI engine)
- **Async Runtime**: [Tokio](https://tokio.rs/) & [async-channel](https://crates.io/crates/async-channel)
- **Networking**: [Reqwest](https://crates.io/crates/reqwest) (Connection pooling, streaming chunk downloads, proxy auto-discovery)
- **Serialization**: [Serde](https://serde.rs/), [serde_json](https://crates.io/crates/serde_json), [toml_edit](https://crates.io/crates/toml_edit)
- **Security & Crypto**: [sha2](https://crates.io/crates/sha2), [hmac](https://crates.io/crates/hmac), Windows DPAPI
- **Distribution Packaging**: [Inno Setup](https://jrsoftware.org/isinfo.php) (with optional legacy NSIS support)

---

## Development & Building

### 1. Prerequisites

- [Rust Toolchain](https://rustup.rs/) (1.100 or later).
- Windows MSVC C++ Build Tools (via Visual Studio Installer).
- [Inno Setup](https://jrsoftware.org/isinfo.php) (`ISCC.exe`) installed or on `PATH` (or NSIS `makensis` with `-Nsis` for packaging Windows installer packages).

### 2. Local Testing & Verification

```powershell
# Run local debug build
cargo run -p aitoolplus

# Run all workspace unit tests
cargo test --workspace

# Validate code quality with zero compiler warnings
cargo clippy --workspace --all-targets -- -D warnings
```

### 3. Production Release & Multi-Platform Packaging

```powershell
# Windows: compile release binary and package Inno Setup installer (target/dist/aitoolplus-windows-x64-setup.exe)
cargo build --release
powershell -ExecutionPolicy Bypass -File tools/build-installer.ps1
```

```bash
# macOS (arm64): compile and package AIToolPlus.app + target/dist/aitoolplus-macos-arm64.dmg
cargo build --release --target aarch64-apple-darwin
bash tools/package-macos.sh

# Linux (x86_64 or aarch64): compile and package .tar.gz + .deb into target/dist/
cargo build --release
bash tools/package-linux.sh
```

---

## Acknowledgements

The inception and growth of `AIToolPlus` are inspired by remarkable pioneers in the open-source community. We express our deepest gratitude to:

- **[cc-switch](https://github.com/farion1231/cc-switch)**: Crafted by farion1231, setting the gold standard for Claude/Codex provider management and usage analysis. AIToolPlus is profoundly inspired by its intuitive provider interaction design, Token usage statistics models, and import architecture.
- **[ai-toolbox](https://github.com/coulsontl/ai-toolbox)**: Developed by coulsontl, pioneering a comprehensive desktop workbench for AI coding tools. AIToolPlus drew invaluable insights from its multi-tool lifecycle coverage, updater smoothing algorithms, and unified desktop workspace philosophy.

---

## License

This project is licensed under the [GNU General Public License v3.0 or later (GPL-3.0-or-later)](./LICENSE).
