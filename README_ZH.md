<div align="center">
  <p><img src="assets/aitoolplus_icon.png" alt="AIToolPlus Logo" width="108" /></p>
  <h1>AIToolPlus</h1>
  <p><strong>基于 Rust + GPUI 的高性能原生 AI 编程助手配置工作台与会话管理中心</strong></p>
  <p>原生 GPU 硬件加速渲染 · 毫秒级冷启动 · 极低内存开销 · 告别 Electron 与 WebView 臃肿卡顿</p>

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
    <a href="#下载与安装">下载与安装</a> ·
    <a href="#界面预览">界面预览</a> ·
    <a href="#主要特性">主要特性</a> ·
    <a href="#技术栈">技术栈</a> ·
    <a href="#开发与构建">开发与构建</a> ·
    <a href="#鸣谢">鸣谢</a> ·
    <a href="https://github.com/821869798/aitoolplus/releases/latest">最新发布</a>
  </p>

  <p><img src="docs/screenshots/banner-zh.png" alt="AIToolPlus 主界面概览" width="860" /></p>
</div>

`AIToolPlus` 是一款面向开发者的**原生高性能 AI 编程工具工作台**。深度解决多 AI 命令行工具（Claude Code、Codex、OpenCode、OpenClaw、Pi、MiniMax Code、Grok 等）配置分散、切换繁琐、API 成本与 Token 无法直观监控、Antigravity 配额容易超限等痛点。

本项目采用纯 **Rust** 开发，基于 Zed 同款的 **GPUI Kit** 框架进行 GPU 原生渲染，具有极快的响应速度与极低的系统常驻资源占用。

---

## 涵盖的 AI 工具矩阵

`AIToolPlus` 原生集成并持续支持主流 AI 编程助手与扩展环境：

| AI 编程工具 / 环境 | 核心功能支持 |
| :--- | :--- |
| **Claude Code** | 提供商预设/切换、模型映射、Prompt 注入、插件管理、历史会话解析 |
| **Claude Desktop** | 多 Profile 配置文件切换与原生配置监控 |
| **Codex** | TOML 预设配置管理、模型重定向/目录管理、推理强度预设、插件生命周期与 MCP 联动 |
| **Grok** | 独立提供商管理、端点路由、会话树查看与缓存清理 |
| **Kimi** | Kimi 编程助手生态对接、模型目录与配置同步 |
| **OpenCode / OpenClaw** | 提供商层级管理、默认/回退模型设置、Add-ons 本地桥接、SQLite V2 会话与用量统计 |
| **Pi** | Extensions 与内置扩展管理、Model/Other 复合设置合并、多包保留与会话用量 |
| **MiniMax Code (MCode)** | `~/.minimax` `config.yaml` 自定义供应商（含 `defaultModel` 防护）、`mcp.json`、Skills、32 KiB `AGENTS.md` 与 SQLite 会话用量 |
| **Hermes / DSH** | 多提供商目录、DSH 推理强度与凭据隔离、记忆配置、历史会话与用量解析 |
| **通用 Agent (`~/.agents`)** | 跨工具共享 Skills 与 MCP 目录集中分发同步 |
| **Antigravity (专区)** | 多账号配额监控、Gemini 5小时/周配额、Claude/GPT 配额、增量会话用量同步与周配额耗尽预警 |

---

## 下载与安装

> [!IMPORTANT]
> **官方渠道安全提示**：请务必通过官方 GitHub Releases 下载安装包。切勿运行任何来自第三方不可信来源的修改包，以确保您的 API 密钥与账号数据绝对安全。

### Windows 安装包与便携版

前往 [GitHub Releases 最新发布页](https://github.com/821869798/aitoolplus/releases/latest) 下载：
- **官方安装程序**：`aitoolplus-windows-x64-setup.exe`（基于 Inno Setup 打包，支持安全升级与卸载）
- **免安装便携版**：`aitoolplus-windows-x86_64.zip`
- **支持应用内自动更新**：支持一键检查新版本，并内置国内高速 CDN 镜像加速下载。

### macOS (Apple Silicon / arm64)

前往 [GitHub Releases 最新发布页](https://github.com/821869798/aitoolplus/releases/latest) 下载 **`aitoolplus-macos-arm64.dmg`**，双击打开后将 **`AIToolPlus.app`** 拖入 **`Applications`（应用程序）** 文件夹。

> [!NOTE]
> **首次启动说明（解除隔离属性）**：由于当前 macOS 安装包暂未使用 Apple 开发者证书公证，首次打开时系统可能会提示 *“AIToolPlus.app 已损坏，无法打开”*。在终端执行一次以下命令清除隔离属性即可正常打开：
> ```bash
> xattr -cr /Applications/AIToolPlus.app
> ```

### Linux (`x86_64` & `ARM64`)

前往 [GitHub Releases 最新发布页](https://github.com/821869798/aitoolplus/releases/latest) 下载对应架构的安装包：
- **Debian / Ubuntu 系（`.deb`）**：
  ```bash
  # x86_64
  sudo apt install ./aitoolplus-linux-amd64.deb

  # ARM64
  sudo apt install ./aitoolplus-linux-arm64.deb
  ```
- **通用压缩包（`.tar.gz`）** *（适用于 Arch、Fedora、openSUSE 等所有发行版）*：
  - `aitoolplus-linux-x86_64.tar.gz`（x64） / `aitoolplus-linux-aarch64.tar.gz`（ARM64）
  - 解压后可直接运行 `./aitoolplus`，也可执行解压目录内的 `./install.sh` 一键安装到 `~/.local/bin` 并创建桌面快捷方式。
  - 运行依赖 Vulkan 驱动及常见桌面系统库（`libgtk-3-0`、`libayatana-appindicator3-1`、`libxkbcommon0`、`libxkbcommon-x11-0`、`libwayland-client0`、`libfontconfig1`）。

---

## 界面预览

| 提供商管理与会话工作台 | Antigravity 多账号三列配额与耗尽预警 |
| :---: | :---: |
| ![Providers & Workspace](docs/screenshots/readme-providers.png) | ![Antigravity Quota](docs/screenshots/readme-antigravity.png) |
| **Token 用量统计与平滑成本走势图** | **Skills 技能商店与 Git 多仓库源管理** |
| ![Usage Analytics & Trend](docs/screenshots/readme-usage.png) | ![Skills Repo Manager](docs/screenshots/readme-skills.png) |
| **MCP 服务器管理与实时语法校验** | **应用更新与国内高速 CDN 镜像加速** |
| ![MCP Server Management](docs/screenshots/readme-mcp.png) | ![App Updater & CDN Mirrors](docs/screenshots/readme-settings.png) |

---

## 主要特性

### 1. ⚡ 原生性能取向与极低资源开销
- **纯 Rust + GPUI Kit 渲染**：彻底抛弃基于 Electron 或 WebView 的庞大运行时依赖，启动时间小于 100 毫秒，常驻内存仅为传统工具的 1/5。
- **非阻塞异步调度**：基于 Tokio 与非阻塞 Channel 实现后台任务调度，配置监听、网络测速、用量同步与大文件扫描均在后台完成，界面永不掉帧。

### 2. 🛡️ Antigravity 专区：多账号配额管理与精细化预警
- **三列独立视觉架构**：
  - **第一列 (Gemini 配额)**：清晰展示 Gemini 5小时配额与当周配额进度条。
  - **第二列 (Claude / GPT 配额)**：展示多模型并行配额与重置倒计时。
  - **第三列 (操作区)**：一键快速切换账号、编辑、测速与状态刷新。
- **周配额耗尽深红预警**：实时追踪当周配额剩余比例，若当周配额为 0%，自动触发深红边框预警，防止关键任务因配额熔断中断。
- **灵活的导入生态**：同时支持 **Google 网页端 OAuth 自动化授权**、**RefreshToken 快速导入**，以及从现有 Antigravity 客户端一键无缝导入。

### 3. 📊 Token 用量统计与成本走势分析
- **对齐 CC-Switch 经典算法**：支持按天、周、月统计各提供商、模型的 Token 消耗、调用次数与费用。
- **Pi 桥接 Antigravity**：同时显示两个工具时，总览按 agy 原生步骤统计，不再叠加 `pi-antigravity-bridge` 对同一回合的估算。找不到对应的原生用量时保留 Pi 记录；单独查看 Pi 或 Antigravity 仍显示各自的原始记录。
- **平滑三次贝塞尔用量趋势曲线**：支持双击/悬停交互，精确浮窗提示每日具体模型用量明细；鼠标离开图表区域自动平滑销毁浮框。
- **模型价格倍率自定义**：内置官方默认计费标准，并支持用户针对各类 API 代理中转平台自定义价格倍率。
- **生态无缝导入**：支持一键读取导入 CC-Switch 的历史数据与 TokenRouter 数据库，无缝承接历史账单。

### 4. 🧩 MCP 服务与 Skills 技能商店
- **MCP 服务器管理**：支持一键开关与 JSON 语法高亮校验，提供可视化错误定位。
- **Skills 技能多源生态**：
  - 支持官方推荐技能市场、本地 ZIP 导入、以及通过 Git 托管的多仓库技能源（如 GitHub / Gitee / GitLab / 自建源）。
  - **Windows Junction 软链接**：集中存储库管理，一键软链接映射至 Claude Code、Codex 等各工具目录，修改实时生效无需重复复制。

### 5. 🚀 全自动热更新与国内 CDN 镜像加速
- **双模 API 适配**：同时兼容 GitHub Releases API 与轻量级 `latest.json` 清单。
- **一键切换国内镜像加速**：内置 `GitHub 官方`、`ghproxy.net (推荐)`、`mirror.ghproxy`、`gh-proxy.com` 以及自定义 CDN 前缀，国内用户无需配置翻墙代理即可享受 10~50 MB/s 高速更新。
- **EMA 指数平滑测速**：采用与 `ai-toolbox` 一致的移动均值测速算法，消除瞬时网络抖动，直观呈现真实下载进度与速率。
- **原子安全更新**：通过 SHA-256 校验并采用原子重命名，下载完成后一键拉起官方安装器无缝重启。

### 6. 🔒 数据安全、备份与云端同步
- **本地多版本快照**：支持一键创建本地全量备份，记录配置快照，随时按需回滚。
- **云端 WebDAV / 坚果云同步**：支持标准 WebDAV 协议远程备份与多端还原。
- **敏感数据保护**：API Key 等敏感机密默认通过操作系统底层安全数据保护接口（Windows DPAPI）安全加密存储。

---

## 技术栈

- **编程语言**：[Rust 2024 Edition](https://www.rust-lang.org/) (MSRV 1.100+)
- **UI 框架**：[GPUI Kit](https://github.com/zed-industries/zed) (基于 GPU 原生渲染的跨平台现代桌面界面系统)
- **异步运行时**：[Tokio](https://tokio.rs/) & [async-channel](https://crates.io/crates/async-channel)
- **网络与传输**：[Reqwest](https://crates.io/crates/reqwest) (连接池、流式分块、自定义代理支持)
- **数据序列化与配置**：[Serde](https://serde.rs/)、[serde_json](https://crates.io/crates/serde_json)、[toml_edit](https://crates.io/crates/toml_edit)
- **安全与加密**：[sha2](https://crates.io/crates/sha2)、[hmac](https://crates.io/crates/hmac)、Windows DPAPI
- **打包分发**：[Inno Setup](https://jrsoftware.org/isinfo.php)（可选 `-Nsis` 兼容旧版 NSIS）

---

## 开发与构建

### 1. 环境准备

- 安装 [Rust 构建工具链](https://rustup.rs/)（建议 1.100 或更高版本）。
- Windows 环境需要安装带 C++ 支持的 Visual Studio Build Tools（MSVC）。
- 如需编译正式安装包，系统需已安装 [Inno Setup](https://jrsoftware.org/isinfo.php)（确保 `ISCC.exe` 可用；如需旧版 NSIS 则安装 `makensis` 并传 `-Nsis`）。

### 2. 运行与本地测试

```powershell
# 启动本地开发调试
cargo run -p aitoolplus

# 运行全工作区单元测试
cargo test --workspace

# 代码质量与 Clippy 零警告校验
cargo clippy --workspace --all-targets -- -D warnings
```

### 3. 发布版本编译与多平台打包

```powershell
# Windows：编译 Release 二进制并打包 Inno Setup 安装包（输出至 target/dist/aitoolplus-windows-x64-setup.exe）
cargo build --release
powershell -ExecutionPolicy Bypass -File tools/build-installer.ps1
```

```bash
# macOS (arm64)：编译并打包 AIToolPlus.app 与 target/dist/aitoolplus-macos-arm64.dmg
cargo build --release --target aarch64-apple-darwin
bash tools/package-macos.sh

# Linux (x86_64 / aarch64)：编译并打包 .tar.gz 与 .deb 安装包至 target/dist/
cargo build --release
bash tools/package-linux.sh
```

---

## 鸣谢

`AIToolPlus` 的诞生与迭代离不开开源社区的灵感启发与优秀先驱项目。特此向以下项目致以崇高的谢意：

- **[cc-switch](https://github.com/farion1231/cc-switch)**：由 farion1231 打造的极其出色的 Claude / Codex 提供商切换与用量统计工具。AIToolPlus 在提供商交互体验、Token 用量分析算法、数据导入格式规范等方面深受其优秀设计启发。
- **[ai-toolbox](https://github.com/coulsontl/ai-toolbox)**：由 coulsontl 主导的全方位多智能体桌面工作台。AIToolPlus 在多工具生命周期覆盖、平滑更新测速算法与统一桌面控制台理念上汲取了大量宝贵经验。

---

## 开源许可证

本项目基于 [GNU General Public License v3.0 或更高版本 (GPL-3.0-or-later)](./LICENSE) 协议开源。
