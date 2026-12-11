# Agent-Quota-Display

把各 AI Coding Plan 的 **5 小时 / 每周额度**画成一排**双弧圆环**，贴在 **macOS / Windows 桌面**上。

一个圆同时展示两个窗口：**上弧 = 5 小时额度，下弧 = 每周额度**，各自按剩余比例填充；
圆环下面两行小字是各自的剩余百分比和重置倒计时。鼠标悬停展开完整明细（含月度等额外窗口、
失败原因、最近更新时间）。按住可拖动位置，右键菜单可刷新 / 编辑配置 / 退出。

```
╭──────────────────────────────────────────╮
│  ╭✳╮   ╭◆╮   ╭✦╮   ╭</>╮   ╭Z╮   ╭D╮    │
│      （每家一个圆：上弧 5h，下弧 周）      │
│  5h 62%  5h 92%  5h 0%  5h 15%  5h 80%  │
│  周 18%  周  5%  周 —   周 —    周 2%    │
╰──────────────────────────────────────────╯
```

- 剩余 ≤ 20% 的弧段变红
- 圆环贴在桌面层：在其他窗口之下、桌面图标之上，不挡操作
- 透明圆角面板，尺寸随供应商数量自适应（>5 家自动折行）
- 纯 Rust 单二进制，界面（egui）+ 查询全部本地运行，**不收集任何数据、没有服务器**

---

## 支持的供应商

| 供应商 | 展示内容 | 需要什么 |
| --- | --- | --- |
| Claude（官方订阅） | 5h / 周 | 在终端运行过 `claude` 并登录（Claude Code CLI 登录） |
| Codex（ChatGPT） | 5h / 周 | 在终端运行过 `codex login` |
| Gemini（Antigravity） | 5h / 周 | Antigravity 应用开着并已登录（数据从本机服务读取，不对外发请求） |
| **智谱 GLM Coding Plan** | 5h / 周（档位显示在悬停里） | 在 config.toml 里填 API Key（个人版 / 国际站 / 团队版均可） |
| **Kimi For Coding** | 5h / 周 / 月 | 填 API Key |
| **MiniMax Coding Plan** | 5h / 周 | 填 API Key |
| **火山方舟 Coding / Agent Plan** | 5h / 周 / 月 | 填控制台 AccessKey ID + Secret（**不是**推理 API Key） |
| **DeepSeek** | 余额 | 填 API Key |

「用哪家就显示哪家」：只启用/填写了的才会出现在小组件里。阿里云百炼暂不支持（无公开额度接口）。

⚠️ 各家额度接口均为非官方（无公开文档），官方更新后对应圆环会显示"—"，悬停可看失败原因，
等本项目更新即可。程序不崩。

## 使用前提

- **Claude**：需要 Claude Pro / Max 订阅，并已用 Claude Code CLI 登录
  （钥匙串 `Claude Code-credentials`）。只登录了 Claude 桌面应用、没装 CLI 的机器上，
  Claude 格会显示"未检测到 CLI 登录"。
- **Codex**：用 ChatGPT 账号登录过 Codex CLI（`~/.codex/auth.json`）。
- **Gemini**：Antigravity 开着（查询走 `127.0.0.1`）。
- **国内套餐**：在 `config.toml` 里填对应 Key。程序**只读自己的配置文件**，
  不读取 CC Switch、ZCode 等任何第三方应用的数据。

## 安装：macOS

需要 Rust 工具链（[rustup](https://rustup.rs)）：

```bash
git clone https://github.com/WalkCloud/Agent-Quota-Display.git
cd Agent-Quota-Display
cargo build --release
./target/release/agent-quota-display           # 启动小组件
./target/release/agent-quota-display --install # 开机自启（LaunchAgent）
./target/release/agent-quota-display --uninstall
```

首次启动会在 `~/.agent-quota-display/config.toml` 生成带注释的配置模板。

## 安装：Windows

安装 [Rust](https://rustup.rs) 后（MSVC 工具链）：

```powershell
git clone https://github.com/WalkCloud/Agent-Quota-Display.git
cd Agent-Quota-Display
cargo build --release
.\target\release\agent-quota-display.exe            # 启动
.\target\release\agent-quota-display.exe --install  # 开机自启（注册表 Run）
```

## 配置

`~/.agent-quota-display/config.toml`（Windows 在 `%USERPROFILE%\.agent-quota-display\`）：

```toml
[display]
columns = 0        # 每行几个；0 = 自动（≤5 家单行，更多每行 4 个）
show = []          # 固定显示顺序，如 ["zhipu", "codex"]；留空 = 全部启用的

[claude]
enabled = true     # 官方 CLI 账号，不用填 Key
[codex]
enabled = true
[gemini]
enabled = true

[zhipu]
enabled = true
api_key = "xxxxxxxx.yyyyyyyy"   # open.bigmodel.cn → 账户 → API Keys
site = "cn"                     # cn = 国内站；en = api.z.ai 国际站
team_organization = ""          # 团队版才填
team_project = ""

[kimi]
enabled = false
api_key = ""
site = "cn"

[minimax]
enabled = false
api_key = ""
site = "cn"

[volcengine]
enabled = false
access_key_id = ""         # 火山引擎控制台 → 密钥管理（不是推理 Key！）
secret_access_key = ""
region = "cn-beijing"

[deepseek]
enabled = false
api_key = ""
```

改完保存，几秒内自动生效。查询频率：Claude/Codex 每 2 分钟、Gemini 每 1 分钟、
国内套餐每 5 分钟；出错（401 / 限流）后退避 10 分钟。

## 调试

```bash
cargo run -- --once     # 查一次所有启用的供应商并打印结果（密钥不回显）
```

## 隐私

- 不收集任何数据、没有服务器；所有请求从你的设备直接发往各家官方接口。
- 国内套餐的 Key 只存在你本机的 `config.toml`。
- Claude / Codex 的登录令牌只在内存里用一次，不写盘、不打印。
- Gemini 只连接 `127.0.0.1`。

## 平台说明（如实）

- **macOS**：本项目的开发与验证平台。额度查询（Codex / Gemini / 智谱）已用真实账号实测通过。
- **Windows**：代码已按 Windows 编译目标编写（压底窗口、注册表自启），
  但**尚未在真实 Windows 上运行验证**；构建或运行遇到问题请提 Issue。
- Claude 在只安装了 Claude 桌面应用、未安装 CLI 的机器上无法出数（桌面应用的登录
  不暴露给第三方程序），格内会显示原因。

## 致谢

- 设计与查询逻辑参考了 [agent-widget](https://github.com/eros69991-beep/agent-widget)
  （Swift / Python / C# 实现，MIT，作者 Kai），本项目是其纯 Rust 重写；
  国内套餐额度接口的实现细节参考了 [cc-switch](https://github.com/farion1231/cc-switch)。

## 许可

MIT，详见 [LICENSE](LICENSE)。
