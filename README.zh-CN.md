<div align="center">

# Agent-Quota-Display

[English](README.md) | **简体中文**

**把 AI Coding Plan 的额度，变成桌面上的一排圆环。**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust 1.88+](https://img.shields.io/badge/Rust-1.88%2B-orange?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows-lightgrey)](#平台支持)
[![GitHub stars](https://img.shields.io/github/stars/WalkCloud/Agent-Quota-Display?style=social)](https://github.com/WalkCloud/Agent-Quota-Display/stargazers)

一个纯 Rust 的桌面小组件，盯住你的 AI Coding Plan 与钱包：套餐类供应商画**双弧圆环**（上弧 5 小时、下弧每周，
两弧之间留出间隙），按量付费钱包显示余额。圆环下方直接写明**剩余百分比和几点刷新**。贴在桌面层、不挡操作、不抢焦点。
悬停看完整明细，右键刷新 / 配置 / 退出。
**单二进制 · 全本地 · 无服务器 · 不收集任何数据。**

[功能特性](#功能特性) · [支持供应商](#支持的供应商) · [快速开始](#快速开始) · [配置](#配置) · [常见问题](#常见问题) · [更新日志](#更新日志) · [许可](#许可)

</div>

---

## 预览

<p align="center"><img src="docs/screenshot.png" alt="Agent-Quota-Display 桌面预览（中文界面，白天主题）" width="820"></p>
<p align="center"><img src="docs/screenshot-hover.png" alt="悬停展开明细卡" width="520"></p>
<p align="center"><img src="docs/screenshot-dark.png" alt="黑夜主题" width="820"></p>

> 示例数据（`--demo`，不发任何网络请求）。套餐类画双弧圆环（上弧 5 小时、下弧每周），钱包类显示余额，预算 / 积分包显示各自窗口；任一弧段剩余 ≤ 20% 变红。悬停展开明细卡（额外窗口、档位 / 套餐、失败原因、最近更新时间）。白天 / 黑夜随时间切换。

## 功能特性

- **双弧圆环** — 一个圆同时表达两个计费窗口：上弧 5 小时、下弧每周，各自按剩余比例填充，两弧之间留约 20° 的干净断口，上=5h、下=周/月 一眼可分；浅色上弧用品牌原色保证白底对比、下弧压暗，深色上弧提亮、下弧压暗。环心是**最长周期（月 → 周 → 5h）的剩余**大数字，带小字标注，比一眼即逝的 5h 更有参考价值。
- **钱包与预算也纳入** — 按量付费余额（硅基流动、OpenRouter、阶跃、Novita、DeepSeek、小米 MiMo）与预算 / 积分包（Mistral、MiMo Token Plan）和套餐圆环并排显示。
- **几点刷新** — 圆环下方两行写明剩余百分比与刷新时间：今天只显示钟点（`22:39`），跨天显示 `明天02:18` / `周日09:04` / `12/13 08:38`；悬停卡里还有完整日期与倒计时。
- **桌面层贴合** — 窗口压在普通应用之下、桌面图标之上，透明圆角面板 + 原生阴影；点它 / 拖它**不会抢走**你正在用的窗口的键盘焦点；按住即可拖动位置。
- **各种屏幕都清晰** — 全部按「点」布局、随系统缩放自动放大；圆弧自带抗锯齿边缘，1080p / Retina / 4K 都平滑。觉得小可在配置里用 `zoom` 整体放大。
- **中英双语界面** — 随系统语言自动切换（中文 / English）；可用 `AQD_LANG=zh|en` 强制。
- **昼夜主题** — Apple 风格半透明材质与系统色（systemRed / systemOrange / systemFill）；随时间自动切换（6:00–18:00 白天，其余黑夜），也可在配置里用 `theme` 强制 `dark` / `light`。
- **悬停明细** — 明细卡按完整名称列出每个窗口（5 小时、每周、每月额度、积分包等）、档位 / 套餐、失败原因与最近更新时间。
- **阈值告警** — 任一弧段剩余 ≤ 20% 自动变红，一眼看出哪家快用完。
- **自适应布局** — 尺寸随供应商数量变化，超过 5 家自动折行；可用 `columns` / `show` 固定列数与显示顺序。
- **热加载配置** — 改完 `config.toml` 保存，几秒内生效，无需重启。
- **开机自启** — macOS LaunchAgent / Windows 注册表 Run，一条命令安装或卸载。
- **纯本地、零遥测** — 单二进制，界面与查询全部本地运行；请求直连各家官方接口，无服务器、不收集任何数据。
- **优雅降级** — 接口失效或出错时保留上次成功值并显示原因；网络超时当场重试、稍后再查，只有鉴权 / 限流才长退避，程序不崩。
- **不做代理判断** — 程序不设置、不修改任何代理；直连 / TUN / 系统代理都由系统决定，对程序无感。
- **内置字体** — 拉丁字母与数字用内置 Inter（多字重），中文交给系统字体（macOS 苹方 / Windows 雅黑），换机器不变方块。

## 支持的供应商

| 供应商 | 展示窗口 | 凭证来源 | 备注 |
| --- | --- | --- | --- |
| Claude（官方订阅） | 5h / 周 | Claude Code CLI 登录（钥匙串 / 凭证文件） | 需 Pro / Max；仅桌面应用登录无法出数 |
| Codex（ChatGPT） | 5h / 周 | `codex login`（`~/.codex/auth.json` / 钥匙串） | 只读令牌，不刷新；套餐名按档位显示（Plus / Pro Lite / Pro / Pro Max / Team / Business / Enterprise / Edu）；Pro 系列只有周额度，5h 弧留空 |
| Gemini（Antigravity） | 5h / 周 | Antigravity 本地服务 | 仅连 `127.0.0.1`，不对外发请求 |
| Grok Build（xAI） | 周 / 月 | `grok login`（`~/.grok/auth.json`） | 默认关闭；只读令牌，不刷新；只有一个周期窗口，没有 5h 弧 |
| 智谱 GLM Coding Plan | 5h / 周 | `config.toml` 里的 API Key | 个人 / 国际站 / 团队版；档位在悬停里 |
| Kimi For Coding | 5h / 周 / 月 | API Key | 国内 / 国际站 |
| MiniMax Coding Plan | 5h / 周 | API Key | 国内 / 国际站 |
| 火山方舟 Coding / Agent Plan | 5h / 周 / 月 | 控制台 AccessKey ID + Secret | **不是**推理 API Key |
| 阿里云百炼 Token Plan | 5h / 周 / 月 | 控制台 AccessKey ID + Secret | 个人版；**不是**推理 Key；RAM 子账号需额外授权 |
| 硅基流动 SiliconFlow | 余额 | API Key | 国内 / 国际站 |
| OpenRouter | 余额（credits − usage） | API Key | |
| 阶跃 StepFun | 余额 | API Key | 国内 / 国际站 |
| Novita AI | 余额 | API Key | |
| 小米 MiMo | 余额 / Token Plan 积分 | API Key | `sk-` 查余额，`tp-` 查积分包（自动识别） |
| Mistral | Vibe / API 预算 | API Key | 含重置时间 |
| DeepSeek | 余额 | API Key | 按量计费钱包 |

套餐类画双弧圆环，按量付费钱包显示余额数字，预算 / 积分包（Mistral、`tp-` 的 MiMo）显示各自窗口。「用哪家就显示哪家」：只有启用且填好凭证的供应商才会出现在小组件里。

> ⚠️ 各家额度接口均为非官方、无公开文档。官方调整后对应圆环会显示「—」，悬停可见失败原因；等本项目更新即可，程序不会崩溃。

## 快速开始

### 预编译一键安装包（推荐）

到 [Releases](https://github.com/WalkCloud/Agent-Quota-Display/releases/latest) 下载：

- **macOS**：`Agent-Quota-Display-<版本>-macOS.pkg` 双击安装到 `/Applications`；或 `-macOS.zip` 解压后把 `.app` 拖进 Applications。
- **Windows**：`Agent-Quota-Display-<版本>-Windows-Setup.exe` 双击安装，可选「开机自启」。

构建为 ad-hoc / 未签名。macOS 首次启动：右键 app → **打开**（或在系统设置 → 隐私与安全性里允许）；Windows SmartScreen：**更多信息 → 仍要运行**。

### 从源码构建

需要 Rust 工具链（[rustup](https://rustup.rs)，1.88+，edition 2024）。

### macOS

```bash
git clone https://github.com/WalkCloud/Agent-Quota-Display.git
cd Agent-Quota-Display
cargo build --release
./target/release/agent-quota-display            # 启动小组件
./target/release/agent-quota-display --install  # 开机自启（LaunchAgent）
./target/release/agent-quota-display --uninstall
```

### Windows

安装 [Rust](https://rustup.rs)（MSVC 工具链）后：

```powershell
git clone https://github.com/WalkCloud/Agent-Quota-Display.git
cd Agent-Quota-Display
cargo build --release
.\target\release\agent-quota-display.exe            # 启动
.\target\release\agent-quota-display.exe --install  # 开机自启（注册表 Run）
.\target\release\agent-quota-display.exe --uninstall
```

首次启动会在 `~/.agent-quota-display/config.toml`（Windows：`%USERPROFILE%\.agent-quota-display\`）生成带注释的配置模板，填好对应 Key、保存即可。

### 命令行

| 参数 | 作用 |
| --- | --- |
| （无参数） | 启动桌面小组件 |
| `--install` | 设置开机自启 |
| `--uninstall` | 取消开机自启 |
| `--once` | 查询一次所有已启用供应商并打印结果（密钥不回显），用于调试 / 验证 |
| `--demo` | 用示例数据预览界面（不发任何网络请求），可配 `AQD_HOVER` / `AQD_PPP` / `AQD_COLUMNS` / `AQD_POS` 环境变量 |
| `--version` / `-V` | 打印版本 |
| `--help` / `-h` | 打印用法 |

环境变量覆盖：`AQD_LANG=zh|en` 强制界面语言；`AQD_THEME=auto|dark|light` 强制主题。

## 配置

配置文件：`~/.agent-quota-display/config.toml`（Windows：`%USERPROFILE%\.agent-quota-display\config.toml`）。保存后几秒内自动生效。

```toml
[display]
columns = 0        # 每行几个；0 = 自动（≤5 家单行，更多每行 4 个）
show = []          # 固定显示顺序，如 ["zhipu", "codex"]；留空 = 全部启用的
zoom = 1.0         # 整体缩放；1.0 跟随系统，高分屏觉得小可调 1.25 / 1.5
theme = "auto"     # auto = 随时间（6:00–18:00 白天）；dark / light 强制

# ── 官方 CLI 账号（不用填 Key，程序读各自的登录存储）──
[claude]
enabled = true
[codex]
enabled = true
[gemini]
enabled = true

# Grok Build：读 grok CLI 的登录（~/.grok/auth.json）。grok login 之后改成 true
[grok]
enabled = false

# ── 套餐与钱包（填 Key 才显示）──
[zhipu]
enabled = true
api_key = "xxxxxxxx.yyyyyyyy"   # open.bigmodel.cn → 账户 → API Keys
site = "cn"                     # cn = 国内站；en = api.z.ai 国际站
team_organization = ""          # 团队版才填（组织 ID）
team_project = ""               # 团队版才填（项目 ID）

[kimi]
enabled = false
api_key = ""
site = "cn"                     # cn = api.kimi.com；en = api.kimi.ai

[minimax]
enabled = false
api_key = ""
site = "cn"                     # cn = api.minimaxi.com；en = api.minimax.io

[volcengine]
enabled = false
access_key_id = ""              # 火山引擎控制台 → 密钥管理（不是推理 Key！）
secret_access_key = ""
region = "cn-beijing"

[bailian]
enabled = false
access_key_id = ""              # 阿里云控制台 → AccessKey（不是推理 Key！）
secret_access_key = ""
region = "cn-beijing"           # cn-beijing 国内；ap-southeast-1 新加坡

[siliconflow]
enabled = false
api_key = ""
site = "cn"                     # cn = api.siliconflow.cn；en = api.siliconflow.com

[openrouter]
enabled = false
api_key = ""                    # 余额 = total_credits − total_usage

[stepfun]
enabled = false
api_key = ""
site = "cn"                     # cn = api.stepfun.com；en = api.stepfun.ai

[novita]
enabled = false
api_key = ""

[mimo]
enabled = false
api_key = ""                    # sk- 查余额；tp- 查 Token Plan 积分包（自动识别）

[mistral]
enabled = false
api_key = ""                    # Vibe / API 预算套餐

[deepseek]
enabled = false
api_key = ""
```

**显示控制**

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `display.columns` | `0` | 每行圆环数；`0` 自动（≤5 家单行，更多每行 4 个） |
| `display.show` | `[]` | 固定显示哪些供应商及顺序；留空显示全部已启用的 |
| `display.zoom` | `1.0` | 整体缩放倍数（0.5–3.0）；高分屏觉得字小可调大 |
| `display.theme` | `"auto"` | `auto` 随时间切换（6:00–18:00 白天，其余黑夜）；`dark` / `light` 强制 |

**刷新频率**

| 供应商 | 间隔 |
| --- | --- |
| Claude / Codex | 2 分钟 |
| Gemini（本地） | 1 分钟 |
| Grok / 套餐 / 钱包类 | 5 分钟 |

网络超时 / 连接被重置这类临时故障：当场重试最多 3 次，仍失败 45 秒后再查；只有 401 / 403 / 429 才退避 10 分钟。成功即恢复正常间隔。各家并发查询，慢的一家不挡别人。**任一窗口剩余 ≤ 20% 时，该家加密到 30 秒一查**，额度耗尽后小组件尽快反映，而不是等满常规间隔还显示旧值。

## 数据来源与隐私

- **无服务器、零遥测**：不收集任何数据；所有请求从你的设备发往各家官方接口。
- **各家 API Key** 只存在你本机的 `config.toml`；程序只读自己的配置文件，不会去读其他应用里保存的 Key。
- **Claude / Codex / Grok 令牌** 只在内存里用一次，不写盘、不打印、不刷新（刷新会让 CLI 自己的令牌失效）。
- **Gemini** 只连接 `127.0.0.1` 上 Antigravity 的本地服务，不对外发请求。

## 常见问题

<details>
<summary><b>Claude 格显示「未检测到 CLI 登录」？</b></summary>

本组件读的是 Claude Code CLI 的登录（钥匙串 `Claude Code-credentials` / 凭证文件）。只登录了 Claude 桌面应用、没装或没登录 CLI 的机器上无法出数——在终端运行一次 `claude` 并登录即可。

账号近 5 小时没使用时，Anthropic 会省略 5h 窗口；组件会把它显示为**满额（未开始）**，保证圆环上下两弧都在。
</details>

<details>
<summary><b>Codex 显示失败 / 401？</b></summary>

多为令牌过期。打开一次 Codex CLI 让它续上令牌（组件只读不刷新）。确认 `~/.codex/auth.json` 里有 OAuth 令牌，或钥匙串里存在 `Codex Auth`。
</details>

<details>
<summary><b>Codex 只有周额度那一弧，5h 一直是「—」？</b></summary>

Pro 系列（Pro Lite / Pro / Pro Max）本来就只有周额度：ChatGPT 的用量接口对这类套餐只返回一个 7 天窗口，没有 5 小时窗口。组件按窗口时长归类，周额度落在下弧，5h 一行显示「—」。同时带 5 小时限额的套餐（如 Plus）两弧都会有。
</details>

<details>
<summary><b>Grok 格带角标 / 提示「登录令牌已过期」？</b></summary>

Grok 的登录令牌只有几小时有效，而组件不会替它续期：Grok 每次续期都会轮换 refresh token，绕过 CLI 自己续期会让 CLI 的登录失效。打开一次 grok CLI，它会自己续上令牌，组件下次读取时自动用新的。

在那之前圆环保留上次的数据并带一个角标。周期额度只在你使用 Grok 时才会变化，周期结束后圆环会自己回到满额。

`[grok]` 默认关闭——`grok login` 之后，在 `config.toml` 里把 `enabled` 改成 `true`。
</details>

<details>
<summary><b>Gemini 一直是「—」？</b></summary>

需要 Antigravity 应用开着并已登录；组件从本机语言服务读取额度。确认进程在运行，且没有被防火墙拦截 `127.0.0.1`。
</details>

<details>
<summary><b>填了 Key 却不显示？</b></summary>

对应 section 要 `enabled = true` 且 Key 非空。火山方舟、百炼需同时填 `access_key_id` 和 `secret_access_key`（控制台 AK/SK，**不是**推理 Key）。
</details>

<details>
<summary><b>圆环显示「—」但之前正常？</b></summary>

多为官方接口调整或临时限流。悬停看失败原因；组件会保留上次成功值并按退避策略重试，等更新即可。
</details>

<details>
<summary><b>Windows 上小组件不显示 / 报错？</b></summary>

v1.0.0 在 Windows 真机上会出现小组件完全不显示的问题：进程正常运行，桌面上却什么都没有。v1.0.1 已修复，并在 Windows 11 真机上验证过，请先确认装的是 1.0.1 或更新的版本。

界面由纯 CPU 渲染，不依赖显卡。其他系统版本上如果仍然不显示或报错，欢迎提 Issue，附系统版本与报错信息。
</details>

## 平台支持

| 平台 | 状态 |
| --- | --- |
| macOS | 开发与验证平台；Codex / Gemini / 智谱 / Grok 已用真实账号实测 |
| Windows | 桌面小组件已在 Windows 11 真机验证（v1.0.1 修复了完全不显示的问题）；纯 CPU 渲染，不依赖显卡；压底窗口、注册表自启 |
| Linux | 暂不支持图形界面 |

## 开发

```bash
cargo build            # 调试构建
cargo test             # 单元测试（解析 / 签名 / 配置等纯函数）
cargo run -- --once    # 查一次所有启用供应商并打印（密钥不回显）
cargo run -- --demo    # 用示例数据预览界面，不发网络请求（AQD_LANG / AQD_THEME / AQD_HOVER …）
cargo build --release  # 发布构建
```

技术栈：Rust（edition 2024）· egui / eframe 界面 · reqwest + tokio 查询 · serde / toml 配置 · 纯本地单二进制。

<details>
<summary><b>项目结构</b></summary>

```text
src/
├── main.rs        # 入口、命令行与 --demo 示例数据
├── config.rs      # config.toml 加载 / 模板 / 热加载
├── i18n.rs        # 系统语言探测（中 / 英）
├── model.rs       # 供应商与窗口数据模型
├── store.rs       # 额度缓存（保留上次成功值）
├── util.rs        # 时间 / 倒计时 / JSON 工具
├── fetch/         # 各供应商查询、解析与调度（间隔 / 退避）
├── platform/      # macOS / Windows 压底窗口与开机自启
└── ui/            # egui 界面：圆环、明细卡、右键菜单、字体、昼夜主题
```

</details>

## 贡献

欢迎 Issue 与 PR：新供应商接入、接口失效修复、更多 Windows 环境的真机验证、界面改进。提 Issue 时请附系统版本与 `--once` 输出（密钥不会回显）。

## 更新日志

每个版本的改动见 [CHANGELOG.zh-CN.md](CHANGELOG.zh-CN.md)。

## 许可

[MIT](LICENSE) © 2026 WalkCloud
