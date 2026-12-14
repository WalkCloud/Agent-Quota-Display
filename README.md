<div align="center">

# Agent-Quota-Display

**English** | [简体中文](README.zh-CN.md)

**Turn your AI coding-plan quotas into a row of rings on your desktop.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust 1.88+](https://img.shields.io/badge/Rust-1.88%2B-orange?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows-lightgrey)](#platform-support)
[![GitHub stars](https://img.shields.io/github/stars/WalkCloud/Agent-Quota-Display?style=social)](https://github.com/WalkCloud/Agent-Quota-Display/stargazers)

A pure-Rust desktop widget for your AI coding plans and wallets: coding-plan providers get a **double-arc ring**
(upper arc = 5-hour quota, lower arc = weekly, with a gap between them), while pay-as-you-go wallets show a balance.
Remaining percentage and reset time are printed right below each ring. It sits on the desktop layer, never steals
focus, never gets in your way. Hover for full details; right-click to refresh / configure / quit.
**Single binary · fully local · no server · zero data collection.**

[Features](#features) · [Providers](#supported-providers) · [Quick Start](#quick-start) · [Configuration](#configuration) · [FAQ](#faq) · [Changelog](#changelog) · [License](#license)

</div>

---

## Preview

<p align="center"><img src="docs/screenshot-en.png" alt="Agent-Quota-Display — all providers, English UI, light theme" width="820"></p>
<p align="center"><img src="docs/screenshot-hover-en.png" alt="Hover detail card" width="520"></p>
<p align="center"><img src="docs/screenshot-en-dark.png" alt="Dark theme" width="820"></p>

> Sample data (`--demo`, no network requests). Coding plans show the double-arc ring (upper = 5-hour, lower = weekly); wallets show a balance; budget / credit packs show their own windows. Any arc with ≤ 20% remaining turns red. Hover for the detail card (extra windows, plan tier, failure reason, last update). Light / dark follows the clock.

## Features

- **Double-arc rings** — one circle encodes two billing windows: upper arc = 5-hour, lower arc = weekly, each filled by its remaining share, separated by a clean ~20° gap so the two read apart at a glance. Light mode keeps the upper arc in the brand color for contrast on white and darkens the lower; dark mode brightens the upper and dims the lower. The center shows a big number for the **longest period (month → week → 5h)** remaining, with a small label — more useful than the fleeting 5-hour window.
- **Wallets & budgets too** — pay-as-you-go balances (SiliconFlow, OpenRouter, StepFun, Novita, DeepSeek, MiMo) and budget / credit packs (Mistral, MiMo Token Plan) render right alongside the coding-plan rings.
- **Reset times, not just countdowns** — two lines under each ring show the remaining % and when it resets: same-day shows just the clock (`22:39`); later resets add a day prefix (tomorrow / weekday / `12/13 08:38`). The hover card adds the full date and a live countdown.
- **Desktop-layer fit** — the window sits below normal apps and above desktop icons: a transparent rounded panel with a native shadow. Clicking or dragging it **never steals keyboard focus** from the window you're using; hold and drag to reposition.
- **Crisp on every screen** — laid out in points and scaled with the system; arcs carry their own anti-aliased edges, smooth on 1080p / Retina / 4K. Too small? Scale the whole widget with `zoom` in the config.
- **Bilingual UI** — follows your system language (English / 简体中文); force it with `AQD_LANG=zh|en`.
- **Day / night theme** — Apple-style translucent materials and system colors (systemRed / systemOrange / systemFill); switches with the clock (light 06:00–18:00, dark otherwise), or force `dark` / `light` via `display.theme`.
- **Hover details** — a detail card with every window under its full name (5-hour, weekly, monthly, credit pack, …), plan tier, failure reason, and last update time.
- **Threshold warning** — any arc with ≤ 20% remaining turns red automatically, so you can see at a glance who's running out.
- **Adaptive layout** — size follows the number of providers; more than 5 wraps to extra rows. Pin the column count and order with `columns` / `show`.
- **Hot-reload config** — save `config.toml` and changes apply within seconds, no restart needed.
- **Launch at login** — macOS LaunchAgent / Windows registry Run; one command to install or remove.
- **Fully local, zero telemetry** — a single binary; UI and queries all run locally. Requests go straight to each provider's official endpoints. No server, no data collection.
- **Graceful degradation** — on endpoint failure the last good value is kept and the reason shown; transient network errors retry on the spot and again shortly, only auth / rate-limit errors trigger a long backoff. It never crashes.
- **No proxy meddling** — the app never sets or changes any proxy; direct / TUN / system proxy are decided by your OS and invisible to the app.
- **Bundled fonts** — Inter (multiple weights) for Latin letters and digits, system fonts for Chinese (PingFang on macOS, Microsoft YaHei on Windows) — no tofu boxes on any machine.

## Supported Providers

| Provider | Windows shown | Credentials | Notes |
| --- | --- | --- | --- |
| Claude (official subscription) | 5h / weekly | Claude Code CLI login (Keychain / credentials file) | Pro / Max required; desktop-app-only login can't be read |
| Codex (ChatGPT) | 5h / weekly | `codex login` (`~/.codex/auth.json` / Keychain) | Read-only token, never refreshed; plan tier shown by name (Plus / Pro Lite / Pro / Pro Max / Team / Business / Enterprise / Edu); Pro plans have a weekly limit only, so their 5h arc stays empty |
| Gemini (Antigravity) | 5h / weekly | Antigravity local service | Connects to `127.0.0.1` only, no external requests |
| Grok Build (xAI) | weekly / monthly | `grok login` (`~/.grok/auth.json`) | Off by default; read-only token, never refreshed; one period window, so no 5h arc |
| Zhipu GLM Coding Plan (智谱) | 5h / weekly | API Key in `config.toml` | Personal / international / team; tier shown on hover |
| Kimi For Coding | 5h / weekly / monthly | API Key | CN / international sites |
| MiniMax Coding Plan | 5h / weekly | API Key | CN / international sites |
| Volcengine Ark (火山方舟) Coding / Agent Plan | 5h / weekly / monthly | Console AccessKey ID + Secret | **Not** the inference API key |
| Alibaba Bailian (阿里云百炼) Token Plan | 5h / weekly / monthly | Console AccessKey ID + Secret | Personal edition; **not** the inference key; RAM sub-accounts need extra authorization |
| SiliconFlow (硅基流动) | Balance | API Key | CN / international sites |
| OpenRouter | Balance (credits − usage) | API Key | |
| StepFun (阶跃) | Balance | API Key | CN / international sites |
| Novita AI | Balance | API Key | |
| Xiaomi MiMo (小米) | Balance / Token Plan credits | API Key | `sk-` reads balance, `tp-` reads the credit pack (auto-detected) |
| Mistral | Vibe / API budget | API Key | Includes reset time |
| DeepSeek | Balance | API Key | Pay-as-you-go wallet |

Coding-plan providers render the double-arc ring; pay-as-you-go wallets show a balance figure; budget / credit packs (Mistral, MiMo `tp-`) show their own windows. "Show only what you use": only providers that are enabled **and** have credentials filled in appear in the widget.

> ⚠️ All quota endpoints are unofficial and undocumented. When a provider changes its API, the affected ring shows "—" with the failure reason on hover; wait for an update — the app won't crash.

## Quick Start

### Prebuilt installers (one-click, recommended)

Download from [Releases](https://github.com/WalkCloud/Agent-Quota-Display/releases/latest):

- **macOS**: `Agent-Quota-Display-<version>-macOS.pkg` — double-click to install into `/Applications`; or `-macOS.zip` — unzip and drag the `.app` to Applications.
- **Windows**: `Agent-Quota-Display-<version>-Windows-Setup.exe` — double-click; optional "run at login".

Builds are ad-hoc / unsigned. macOS first launch: right-click the app → **Open** (or allow it in System Settings → Privacy & Security). Windows SmartScreen: **More info → Run anyway**.

### Build from source

Requires a Rust toolchain ([rustup](https://rustup.rs), 1.88+, edition 2024).

### macOS

```bash
git clone https://github.com/WalkCloud/Agent-Quota-Display.git
cd Agent-Quota-Display
cargo build --release
./target/release/agent-quota-display            # launch the widget
./target/release/agent-quota-display --install  # launch at login (LaunchAgent)
./target/release/agent-quota-display --uninstall
```

### Windows

After installing [Rust](https://rustup.rs) (MSVC toolchain):

```powershell
git clone https://github.com/WalkCloud/Agent-Quota-Display.git
cd Agent-Quota-Display
cargo build --release
.\target\release\agent-quota-display.exe            # launch
.\target\release\agent-quota-display.exe --install  # launch at login (registry Run)
.\target\release\agent-quota-display.exe --uninstall
```

On first run an annotated config template is created at `~/.agent-quota-display/config.toml` (Windows: `%USERPROFILE%\.agent-quota-display\`). Fill in the keys you need and save.

### CLI

| Flag | Purpose |
| --- | --- |
| (no args) | Launch the desktop widget |
| `--install` | Enable launch at login |
| `--uninstall` | Disable launch at login |
| `--once` | Query all enabled providers once and print results (keys never echoed) — for debugging / verification |
| `--demo` | Preview the UI with sample data (no network requests); env vars `AQD_HOVER` / `AQD_PPP` / `AQD_COLUMNS` / `AQD_POS` |
| `--version` / `-V` | Print version |
| `--help` / `-h` | Print usage |

Env overrides: `AQD_LANG=zh|en` forces the UI language; `AQD_THEME=auto|dark|light` forces the theme.

## Configuration

Config file: `~/.agent-quota-display/config.toml` (Windows: `%USERPROFILE%\.agent-quota-display\config.toml`). Changes apply within seconds of saving. (The auto-generated template is commented in Chinese; the example below is translated.)

```toml
[display]
columns = 0        # rings per row; 0 = auto (≤5 providers: one row; more: 4 per row)
show = []          # fixed order, e.g. ["zhipu", "codex"]; empty = all enabled
zoom = 1.0         # overall scale; 1.0 follows the system, try 1.25 / 1.5 on hi-DPI
theme = "auto"     # auto = by time (06:00–18:00 light); dark / light force

# ── Official CLI accounts (no key needed; the app reads each CLI's own login) ──
[claude]
enabled = true
[codex]
enabled = true
[gemini]
enabled = true

# Grok Build: reads the grok CLI login (~/.grok/auth.json). Turn on after `grok login`
[grok]
enabled = false

# ── Coding plans & wallets (shown only when a key is filled in) ──
[zhipu]
enabled = true
api_key = "xxxxxxxx.yyyyyyyy"   # open.bigmodel.cn → Account → API Keys
site = "cn"                     # cn = China site; en = api.z.ai international
team_organization = ""          # team edition only (organization ID)
team_project = ""               # team edition only (project ID)

[kimi]
enabled = false
api_key = ""
site = "cn"                     # cn = api.kimi.com; en = api.kimi.ai

[minimax]
enabled = false
api_key = ""
site = "cn"                     # cn = api.minimaxi.com; en = api.minimax.io

[volcengine]
enabled = false
access_key_id = ""              # Volcengine console → Access Keys (NOT the inference key!)
secret_access_key = ""
region = "cn-beijing"

[bailian]
enabled = false
access_key_id = ""              # Alibaba Cloud console → AccessKey (NOT the inference key!)
secret_access_key = ""
region = "cn-beijing"           # cn-beijing = China; ap-southeast-1 = Singapore

[siliconflow]
enabled = false
api_key = ""
site = "cn"                     # cn = api.siliconflow.cn; en = api.siliconflow.com

[openrouter]
enabled = false
api_key = ""                    # balance = total_credits − total_usage

[stepfun]
enabled = false
api_key = ""
site = "cn"                     # cn = api.stepfun.com; en = api.stepfun.ai

[novita]
enabled = false
api_key = ""

[mimo]
enabled = false
api_key = ""                    # sk- reads balance; tp- reads the Token Plan credit pack

[mistral]
enabled = false
api_key = ""                    # Vibe / API budget plans

[deepseek]
enabled = false
api_key = ""
```

**Display controls**

| Key | Default | Description |
| --- | --- | --- |
| `display.columns` | `0` | Rings per row; `0` = auto (≤5 providers one row, more 4 per row) |
| `display.show` | `[]` | Which providers to show and in what order; empty = all enabled |
| `display.zoom` | `1.0` | Overall scale (0.5–3.0); raise it if text looks small on hi-DPI |
| `display.theme` | `"auto"` | `auto` = by time (06:00–18:00 light, else dark); `dark` / `light` force |

**Refresh cadence**

| Provider | Interval |
| --- | --- |
| Claude / Codex | 2 min |
| Gemini (local) | 1 min |
| Grok / coding plans & wallets | 5 min |

Transient failures (timeouts, connection resets) retry up to 3 times on the spot, then again after 45 s; only 401 / 403 / 429 trigger a 10-minute backoff. Success restores the normal interval. Providers are queried concurrently — a slow one never blocks the others. **When any window drops to ≤ 20% remaining, that provider is polled every 30 s**, so running out is reflected promptly instead of waiting out the normal interval.

## Privacy

- **No server, zero telemetry**: nothing is collected; every request goes from your device straight to the provider's official endpoint.
- **API keys** live only in your local `config.toml`; the app reads only its own config file and never reads keys stored by other applications.
- **Claude / Codex / Grok tokens** are used once in memory — never written to disk, never printed, never refreshed (refreshing would invalidate the CLI's own token).
- **Gemini** talks only to Antigravity's local service on `127.0.0.1`; no external requests.

## FAQ

<details>
<summary><b>Claude cell says "CLI login not detected"?</b></summary>

The widget reads the Claude Code CLI login (Keychain `Claude Code-credentials` / credentials file). A machine signed in only to the Claude desktop app, with no CLI installed or logged in, can't be read — run `claude` in a terminal once and sign in.

When the account has been idle for about 5 hours, Anthropic omits the 5h window; the widget shows it as **full (not started)** so both arcs stay present.
</details>

<details>
<summary><b>Codex fails / 401?</b></summary>

Usually an expired token. Open the Codex CLI once to let it renew (the widget only reads, never refreshes). Check that `~/.codex/auth.json` holds an OAuth token, or that `Codex Auth` exists in the Keychain.
</details>

<details>
<summary><b>Codex shows only the weekly arc — the 5h arc stays empty?</b></summary>

Pro plans (Pro Lite / Pro / Pro Max) only have a weekly limit: ChatGPT's usage endpoint returns a single 7-day window for them and no 5-hour window at all. The widget classifies every window by its length, so that limit lands on the lower arc and the 5h row reads "—". On a plan that also has a 5-hour limit (such as Plus) both arcs are filled.
</details>

<details>
<summary><b>Grok cell shows a warning badge / "session token has expired"?</b></summary>

Grok's session token only lasts a few hours, and the widget never refreshes it: Grok rotates the refresh token on every refresh, so renewing it behind the CLI's back would break the CLI's own login. Open the Grok CLI once and it renews the token; the widget picks the new one up on its next read.

Until then the last value stays on the ring with a warning badge. The period quota only changes when you use Grok, and the ring returns to full on its own when the period ends.

`[grok]` is off by default — set `enabled = true` in `config.toml` after `grok login`.
</details>

<details>
<summary><b>Gemini stuck at "—"?</b></summary>

Antigravity must be running and signed in; the widget reads quota from its local language service. Make sure the process is up and that `127.0.0.1` isn't blocked by a firewall.
</details>

<details>
<summary><b>Filled in a key but the provider doesn't show?</b></summary>

The section needs `enabled = true` and a non-empty key. Volcengine and Bailian need both `access_key_id` and `secret_access_key` (console AK/SK, **not** the inference key).
</details>

<details>
<summary><b>Ring shows "—" but used to work?</b></summary>

Usually an upstream API change or temporary rate limiting. Hover for the reason; the last good value is kept and retried per the backoff policy — wait for an update.
</details>

<details>
<summary><b>Widget doesn't show / errors on Windows?</b></summary>

On real Windows hardware, v1.0.0 could show no widget at all: the process was running, but nothing appeared on the desktop. v1.0.1 fixed this and was verified on a Windows 11 machine — make sure you are on 1.0.1 or later.

The UI is rendered on the CPU, no GPU required. If the widget still doesn't show on your Windows version, or you hit an error, please open an issue with your OS version and the error message.
</details>

## Platform Support

| Platform | Status |
| --- | --- |
| macOS | Development & verification platform; Codex / Gemini / Zhipu / Grok tested with real accounts |
| Windows | Desktop widget verified on real Windows 11 hardware (v1.0.1 fixed it not showing at all); CPU-rendered UI, no GPU required; desktop-pinned window, registry autostart |
| Linux | No GUI support yet |

> The widget UI follows your system language (English / 简体中文). The auto-generated config template is commented in Chinese.

## Development

```bash
cargo build            # debug build
cargo test             # unit tests (parsing / signing / config pure functions)
cargo run -- --once    # query all enabled providers once and print (keys never echoed)
cargo run -- --demo    # preview the UI with sample data, no network (AQD_LANG / AQD_THEME / AQD_HOVER …)
cargo build --release  # release build
```

Stack: Rust (edition 2024) · egui / eframe UI · reqwest + tokio queries · serde / toml config · fully local single binary.

<details>
<summary><b>Project structure</b></summary>

```text
src/
├── main.rs        # entry point, CLI & --demo sample data
├── config.rs      # config.toml loading / template / hot reload
├── i18n.rs        # system-language detection (zh / en)
├── model.rs       # provider & window data model
├── store.rs       # quota cache (keeps the last good value)
├── util.rs        # time / countdown / JSON helpers
├── fetch/         # per-provider queries, parsing & scheduling (intervals / backoff)
├── platform/      # macOS / Windows desktop-pinned window & autostart
└── ui/            # egui UI: rings, detail card, context menu, fonts, day/night theme
```

</details>

## Contributing

Issues and PRs welcome: new providers, endpoint fixes, real-hardware verification on more Windows setups, UI improvements. When opening an issue, include your OS version and the `--once` output (keys are never echoed).

## Changelog

See [CHANGELOG.md](CHANGELOG.md) for what changed in each release.

## License

[MIT](LICENSE) © 2026 WalkCloud
