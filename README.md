<p align="center">
  <img src="src-tauri/icons/logo.svg" alt="Codex Locker" width="128" height="128">
</p>

<h1 align="center">Codex Locker <sub>· 号柜</sub></h1>

<p align="center">
  <strong>One locker per Codex account.</strong><br>
  A cross-platform desktop app for managing multiple OpenAI <a href="https://github.com/openai/codex">Codex</a> accounts —
  switch logins, watch quota, warm up windows, and carry credentials between machines.
</p>

<p align="center">
  每个 Codex 账号一个柜子，开柜即换号。
</p>

<p align="center">
  <img alt="License" src="https://img.shields.io/badge/license-MIT-blue">
  <img alt="Version" src="https://img.shields.io/badge/version-1.0.3-brightgreen">
  <img alt="Platforms" src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey">
</p>

![Codex Locker — macOS](docs/screenshots/02-macos-light-profiles.png)

## 号柜宣言 · The Locker Manifesto

> ⚠️ 前方高能自夸预警：以下内容含 200% 夸张成分，请搭配下方正经功能说明一起食用。

**Codex Locker（号柜）——不是插件，不是脚本，更不是命令行小玩具，而是一整套 Codex 账号的豪宅物业管理系统。**

- 别人还在 `~/.codex/auth.json` 里手忙脚乱地复制粘贴，你已经**一键开柜、秒级换号**，丝滑得像在换一台跑车。
- 5 小时窗口、7 天周限、剩余额度、Credits、重置券到期……所有风吹草动尽收眼底，**比你的记账 App 还懂你的钱包**。
- 手动预热、重置后自动续杯、定时预热排班——**你睡觉的时候它替你值班，比你本人还自律**。
- 原生托盘常驻 + 浏览器远程面板，**人在客厅，号在机房，运筹帷幄之中，决胜千里之外**。
- 简体中文 / English 跟随系统实时切换，macOS / Windows / Linux 同一套界面，**三界通杀，一个不落**。
- 内置 Codex Locker CLI 桥接、账号导入导出、会话恢复、被占用自动让路、Token 轮换保护……**别人有的它都有，别人没有的它也有**。
- 用上 Codex Locker 之后，你只会剩下两个烦恼：**号太多不知道翻谁的牌**，以及**朋友问你为什么能这么丝滑**。

> **One locker per Codex account.** 以前是你伺候 Codex，现在是 Codex 排队等你翻牌。

### The exaggerated pitch (EN)

**Codex Locker is not a plugin, not a script, not a command-line toy — it is a full-service luxury property management system for your Codex accounts.**

- Switch accounts in one click while everyone else is still copy-pasting `auth.json` like it's 2009.
- Watch every 5-hour window, weekly limit, credit balance and reset-credit expiry — **it understands your wallet better than your budgeting app**.
- Manual, post-reset and scheduled warm-ups: **it clocks in while you sleep, with more discipline than you have ever had**.
- Native tray plus a browser dashboard — **run your accounts from the couch while they live in the cloud**.
- Follow-system 简体中文 / English, identical UI on macOS, Windows and Linux — **one app to rule all three platforms**.
- Bundled Codex Locker CLI bridge, import/export, session recovery, blocked-switch recovery, token-rotation protection… **everything you need, plus the things you didn't know you needed**.
- After installing Codex Locker you will have exactly two problems left: **too many accounts to choose from, and friends asking why everything you do feels so smooth**.

## 功能速览（正经版）

Codex Locker（号柜）是一款管理多个 OpenAI Codex 账号的桌面工具：

- **多账号管理**：添加、重命名、隐藏、导入导出账号，一键切换 `~/.codex/auth.json`
- **额度监控**：5 小时 / 7 天窗口用量、剩余比例、重置时间、Credits 与重置券到期提醒
- **CLI Profiles 桥接**：内置 Codex Locker CLI 存档管理（保存 / 切换 / 查额度 / 加密备份之外的明文迁移包导入导出）
- **省心自动化**：定时 / 自动预热、托盘常驻、切换被占用的 Codex 时提供关闭并恢复会话流程
- **界面语言**：支持跟随系统、简体中文、English，主窗口、对话框和托盘菜单实时同步
- **跨平台**：macOS、Windows、Linux 同一套界面，也可通过浏览器访问局域网面板

## Screenshots

| macOS (light) | Windows (dark) |
| --- | --- |
| ![macOS](docs/screenshots/02-macos-light-profiles.png) | ![Windows dark](docs/screenshots/04-windows-dark-switched.png) |

| Windows (light) | Linux (light) |
| --- | --- |
| ![Windows](docs/screenshots/03-windows-light-profiles.png) | ![Linux](docs/screenshots/05-linux-light-profiles.png) |

| 简体中文 (跟随系统) | English |
| --- | --- |
| ![简体中文](docs/screenshots/08-chinese-light.png) | ![English](docs/screenshots/09-english-light.png) |

## Features

- **Multi-account management** — Add, rename, mask, import, export, and manage multiple Codex accounts in one place
- **Quick switching** — Switch from the main window, native tray menu, or tray popup while preserving rotated ChatGPT sessions
- **Usage & rate-limit monitoring** — Real-time 5-hour and weekly windows, reset timing, credits, subscription expiry, reset-credit badges, and per-account usage stats
- **CLI Profiles (Codex Locker CLI bridge)** — Save, switch, query quota, and import/export named CLI profiles without leaving the app
- **Automatic warm-up** — Warm one or all accounts manually, after each 5-hour reset window, or at scheduled times of day
- **System tray & Dock control** — Tray popup with quota and active-account stats; macOS Dock or menu-bar-only mode
- **Blocked-switch recovery** — Detect running Codex sessions and offer a force-close flow before retrying a switch
- **Conversation recovery** — Optionally continue quota-stopped chats (and running macOS chats interrupted by a restart) after switching
- **Dual login mode** — ChatGPT OAuth or import existing `auth.json` files
- **Interface language** — Follow system, 简体中文, or English; switches the main window, dialogs, and tray menu together
- **Browser dashboard** — Serve the same UI and backend actions over HTTP for LAN / Tailscale / tunnel use

## Installation

### Download a release

Grab the package for your platform from the releases page:

- **macOS Apple Silicon:** `Codex.Locker_*_aarch64.dmg`
- **macOS Intel:** `Codex.Locker_*_x64.dmg`
- **Windows:** `Codex.Locker_*_x64-setup.exe` or `Codex.Locker_*_x64_en-US.msi`
- **Linux Debian/Ubuntu:** `Codex.Locker_*_amd64.deb`
- **Linux AppImage:** `Codex.Locker_*_amd64.AppImage`
- **Linux RPM:** `Codex.Locker-*-1.x86_64.rpm`

> **macOS:** release builds are not Apple-notarized. If macOS says the app is
> damaged, move it to `/Applications` and remove the quarantine flag:
>
> ```bash
> sudo xattr -dr com.apple.quarantine "/Applications/Codex Locker.app"
> open "/Applications/Codex Locker.app"
> ```

### Build from source

Prerequisites:

- [Node.js](https://nodejs.org/) (v18+)
- [pnpm](https://pnpm.io/) (or npm)
- [Rust](https://rustup.rs/)
- Python 3.11+ — optional, only needed for the bundled CLI Profiles bridge when no external `codex-account` CLI is on `PATH`

```bash
git clone https://github.com/dseasea-byte/codex-locker.git
cd codex-locker

pnpm install
pnpm tauri dev      # run in development
pnpm tauri build    # build installers into src-tauri/target/release/bundle/
```

> **Windows:** the `pnpm tauri` script uses a POSIX shell wrapper (`sh ./scripts/tauri.sh`)
> and does not work in PowerShell/CMD. Use `pnpm tauri:win dev` / `pnpm tauri:win build` instead.

### Run the dashboard in a browser

```bash
pnpm lan   # build the frontend and serve on 0.0.0.0:3210
```

Environment variables:

- `CODEX_LOCKER_WEB_HOST` — override the bind host
- `CODEX_LOCKER_WEB_PORT` — override the port

The browser dashboard serves the same UI and backend actions through `/api/invoke/*`.

### Troubleshooting

#### Windows: the window opens completely blank (white screen)

On some Windows setups WebView2's GPU process crashes at startup (`GPU process
exited unexpectedly: exit_code=5` in the WebView2 log, Crashpad dumps under
`%LOCALAPPDATA%\com.codexlocker.app\EBWebView\Crashpad\reports\`), leaving the
process alive with a blank window. This is most often seen when the app is
launched from a restricted/sandboxed parent process (an AI agent sandbox, a
service, a job object) instead of the normal desktop.

Since **1.0.2** Codex Locker handles this automatically:

1. The frontend reports readiness to a Rust watchdog; a missing handshake
   (or missed heartbeats confirmed by an active probe) is treated as a dead
   WebView.
2. The main window is recreated once with GPU acceleration disabled
   (`--disable-gpu`).
3. If that still fails, the bundled browser panel starts in-process on
   `http://127.0.0.1:3210`, opens in your default browser, and the tray icon
   stays available with **Open Browser Panel**, **Retry Window** and **Quit**.

Every recovery step is written to `~/.codex-locker/logs/webview-guard.log`.
You can also force the browser panel directly (for example when WebView2 is
missing or broken) by launching with `CODEX_LOCKER_FORCE_BROWSER_PANEL=1`.
In the first place, prefer starting the app from the Start menu or by
double-clicking it.

#### Windows: SmartScreen or antivirus blocks the installer

Release installers are not code-signed yet. If Windows shows "Windows protected
your PC", click **More info → Run anyway**. If a third-party antivirus
(360, Huorong, etc.) quarantines the installer or the app, whitelist it.

## CLI Profiles (Codex Locker CLI bridge)

Open the menu (⋯) → **CLI Profiles** to drive Codex Locker's bundled CLI bridge (based on the MIT-licensed [`codex-account-switcher`](https://github.com/shx2005/codex-account-switcher) 0.3.0) from the same window. Codex Locker keeps its own account store; this panel adds the bridge's named profiles next to it.

- **Bundled CLI** — embedded from `src-tauri/resources/codex-account/` and extracted to `~/.codex-locker/cli-bridge/`. It runs with `python3` (3.11+) when no external `codex-account` CLI is on `PATH`.
- **Resolution order** — `CODEX_LOCKER_ACCOUNT_CLI` env override → `codex-account` on `PATH` → bundled script via Python (`CODEX_LOCKER_PYTHON` overrides the interpreter).
- **Commands** — `cli_profiles_status`, `cli_profiles_list`, `cli_profiles_show`, `cli_profiles_save`, `cli_profiles_use`, `cli_profiles_remove`, `cli_profiles_export`, `cli_profiles_import` (desktop mode and web dashboard).
- **Storage** — profiles live in `$CODEX_HOME/account-switcher/profiles/<name>.json`; the CLI requires `cli_auth_credentials_store = "file"` in `$CODEX_HOME/config.toml`.
- **Windows** — the bundled copy adds small portability shims (`fcntl` → `msvcrt` lock, `ps` → `tasklist`, optional POSIX-only calls). Windows builds still need Python 3.11+ because the bundled CLI is a Python script.
- **Security** — export files are plaintext credentials; exports inside `CODEX_HOME` are rejected by the CLI. Switching is refused while Codex is running.

## How it works

### Safe account switching

ChatGPT can replace an OAuth refresh token after using it. Before Codex Locker writes another account to `~/.codex/auth.json`, it saves the latest tokens from the account that is currently active, so switching back restores the current session instead of an older snapshot. Token refreshes and account switches are serialized so a late background refresh cannot overwrite the account you just selected.

### Usage and reset credits

- **Rate limits** — the account card shows the current 5-hour and weekly windows, remaining percentage, reset timing, credit balance, and subscription expiry.
- **Usage stats** — ChatGPT OAuth accounts can expand the **Usage Stats** panel for lifetime tokens, 7/30-day usage, streaks, activity insights, and most-used integrations.
- **Manual reset credits** — available reset credits appear beside the plan badge, turning amber within 10 days and red within 3 days of expiry.

### Warm-up

- **Manual** — warm one or all accounts from the main window or tray.
- **Automatic** — tracks the 5-hour window and warms it after each reset while the weekly limit is not exhausted.
- **Timed** — pick times of day (e.g. `08:00`, `13:00`, `18:00`); missed times while the machine slept are skipped rather than replayed.

### Where data lives

| Path | Contents |
| --- | --- |
| `~/.codex-locker/` | Codex Locker settings, account store, bundled CLI |
| `~/.codex/auth.json` | Live Codex login (switching replaces this file) |
| `$CODEX_HOME/account-switcher/profiles/` | CLI bridge profiles |

Installs of the original Codex Switcher used `~/.codex-switcher/`; on first launch Codex Locker renames that folder to `~/.codex-locker/` so existing data keeps working.

## Development

```bash
pnpm install
pnpm tauri dev          # desktop app
pnpm test               # frontend tests (node --test)
cargo test --manifest-path src-tauri/Cargo.toml --lib   # Rust tests
```

Version bumping and releases:

```bash
pnpm version:patch      # or version:minor / version:major / version:bump 1.2.3
pnpm release patch      # prepare a release commit + tag
```

### Auto-updates

`src-tauri/tauri.conf.json` ships the Codex Locker updater public key. The release workflow
(`.github/workflows/build.yml`) signs update artifacts and publishes `latest.json`, and the app polls:

```
https://github.com/dseasea-byte/codex-locker/releases/latest/download/latest.json
```

Add two repository secrets (Settings → Secrets and variables → Actions) before publishing a release:

- `TAURI_SIGNING_PRIVATE_KEY` — contents of the private key file (`~/.tauri/codex-locker.key`)
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` — its password

If the repository lives under a different owner or name, update `plugins.updater.endpoints` in
`src-tauri/tauri.conf.json` to match. Keep the private key and its password out of the repository.

## Disclaimer

This tool is designed **exclusively for individuals who personally own multiple OpenAI/ChatGPT accounts**. It is not intended for sharing accounts between users, circumventing OpenAI's terms of service, or any form of account pooling or credential sharing. By using this software you agree that you are the rightful owner of every account you add. The authors are not responsible for misuse or violations of OpenAI's terms of service.

## Credits and License

Codex Locker is released under the [MIT License](LICENSE). It is a fork of [Lampese/codex-switcher](https://github.com/Lampese/codex-switcher) (MIT) and bundles [shx2005/codex-account-switcher](https://github.com/shx2005/codex-account-switcher) 0.3.0 (MIT). See [CREDITS.md](CREDITS.md) for details.
