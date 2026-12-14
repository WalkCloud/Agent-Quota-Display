# Changelog

**English** | [简体中文](CHANGELOG.zh-CN.md)

All notable changes to this project are documented in this file, newest first. Versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## 1.1.0 (2026-12-14)

### Added

- **Grok Build (xAI) quota monitoring.** Reads the grok CLI login (`~/.grok/auth.json`) and shows the weekly / monthly quota period. Off by default: after `grok login`, set `enabled = true` under `[grok]` in `config.toml`. Like Claude and Codex it uses the token read-only and never refreshes it; when the token expires, the last value stays on the ring with a hint to open the grok CLI once.
- **Windows desktop widget: pure CPU software rendering**, no GPU required. Pixel-perfect transparency and an individual rounded corner and shadow for every cell; the white fringe and the black box around the whole window are gone. Never steals focus, absent from Alt+Tab and the taskbar, click-through over the shadow and transparent margins, re-attached to the desktop after explorer restarts. Config hot reload; fixed `zoom` scaling the content but not the window. Double-clicking the exe no longer opens a terminal window; `--help` and error messages are available in English.

### Fixed

- **Codex plan tiers above Plus were not recognized.** The cell used to show the raw internal code from the API (such as `prolite`); it now shows the tier by name: Plus / Pro Lite / Pro / Pro Max / Team / Business / Enterprise / Edu. Unrecognized codes are shown as-is, truncated so they cannot overflow the cell.
- **The desktop widget did not show at all on Windows.** On a real Windows 11 machine the process was running and the window existed, but not a single pixel reached the screen. Four problems were found and fixed:
  - Pixels never made it into the bitmap (the bitmap pointer was lost on submission).
  - Premultiplied alpha was applied the wrong way round, turning rounded corners and anti-aliased edges white.
  - The window used to be attached as a child of the desktop (Progman), which Windows 11 does not compose. It is now a top-level window placed behind the desktop: above the wallpaper and desktop icons, below every normal window.
  - The window position and size were not passed along when each frame was submitted.

### Other

- `--once` now prefixes each line with the plan tier (e.g. `[Pro Lite]`).
- Pro plans (Pro Lite / Pro / Pro Max) only have a weekly limit, so the upper 5h arc stays empty — see the README FAQ.

## 1.0.1 (2026-12-12)

First installers carrying the Windows real-hardware fix; see the Windows entries under 1.1.0 above for details.

## 1.0.0 (2026-12-11)

First public release.

- **Desktop widget**: coding-plan providers get a double-arc ring (upper arc = 5-hour quota, lower arc = weekly / monthly), wallets show a balance; remaining percentage and reset time sit right below each ring; pinned to the desktop layer without stealing focus.
- **15 providers**: Claude, Codex, Gemini, Zhipu GLM, Kimi, MiniMax, Volcengine, Alibaba Cloud Bailian, SiliconFlow, OpenRouter, StepFun, Novita, Xiaomi MiMo, Mistral, DeepSeek.
- Hover detail card, context menu, day/night theme, English / Chinese UI, config hot reload, launch at login; rings turn red and poll faster when quota runs low; the last good value is kept, with the reason, when an API fails.
- **One-click installers** for macOS (universal: Apple silicon and Intel) and Windows.
