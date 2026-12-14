//! Agent-Quota-Display：把各 AI Coding Plan 的 5 小时 / 每周额度画成双弧圆环，贴在桌面上。
//!
//! 纯 Rust 实现（Mac + Windows），不依赖任何第三方应用的数据：
//! 国内套餐的 Key 填在自己的 config.toml 里，官方 CLI 账号读其各自的登录存储。

// Windows 上用 GUI 子系统：双击 exe、开机自启时不会带出一个黑色终端窗口。
// 命令行模式（--help / --once / --install …）在 main 里把输出接回调用它的终端。
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod config;
mod fetch;
mod i18n;
mod model;
mod platform;
mod render;
mod store;
mod ui;
mod util;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use config::Config;
use fetch::{Bus, Clients};
use i18n::tr;
use model::{Content, ProviderUpdate};
use store::QuotaCache;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    i18n::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        // 图形界面：不接终端，也不往终端写东西
        None => run_gui(),
        Some("--demo") => run_demo(),
        // 其余都是命令行模式：exe 是 GUI 子系统，先把输出接回调用它的终端
        other => {
            platform::attach_console();
            cli(other);
        }
    }
}

/// 命令行模式（已接好终端）。
fn cli(mode: Option<&str>) {
    match mode {
        Some("--version") | Some("-V") => {
            println!("agent-quota-display {VERSION}");
        }
        Some("--help") | Some("-h") => print_help(),
        Some("--install") => {
            std::process::exit(match platform::install_autostart() {
                Ok(()) => {
                    println!("{}", tr("已设置开机自启。", "Launch at login enabled."));
                    0
                }
                Err(e) => {
                    eprintln!("{}{e}", tr("设置开机自启失败：", "Failed to enable launch at login: "));
                    1
                }
            });
        }
        Some("--uninstall") => {
            std::process::exit(match platform::uninstall_autostart() {
                Ok(()) => {
                    println!("{}", tr("已取消开机自启。", "Launch at login disabled."));
                    0
                }
                Err(e) => {
                    eprintln!("{}{e}", tr("取消开机自启失败：", "Failed to disable launch at login: "));
                    1
                }
            });
        }
        Some("--once") => {
            std::process::exit(run_once());
        }
        Some(other) => {
            eprintln!("{}{other}{}", tr("未知参数 ", "Unknown argument "), tr("（--help 查看用法）", " (see --help)"));
            std::process::exit(2);
        }
        None => unreachable!(),
    }
}

fn print_help() {
    println!("Agent-Quota-Display {VERSION}");
    println!("{}", tr("用法：agent-quota-display [选项]", "Usage: agent-quota-display [options]"));
    println!("  {}", tr("（无参数）        启动桌面小组件", "(no args)         start the desktop widget"));
    println!("  --install         {}", tr("设置开机自启", "enable launch at login"));
    println!("  --uninstall       {}", tr("取消开机自启", "disable launch at login"));
    println!("  --once            {}", tr("查询一次所有已启用的供应商并打印结果（密钥不回显）", "query every enabled provider once and print the result (keys are never echoed)"));
    println!("  --demo            {}", tr("用示例数据预览界面（不发任何网络请求）", "preview the UI with sample data (no network requests)"));
    println!("  --version         {}", tr("打印版本", "print the version"));
}

/// GUI：启动调度线程 + 桌面窗口。
fn run_gui() {
    let (cfg, config_error) = Config::load_or_create();
    let cfg = Arc::new(Mutex::new(cfg));
    let bus = Arc::new(Bus::new(QuotaCache::load()));
    fetch::spawn_scheduler(cfg.clone(), bus.clone());
    platform::run_window(cfg, bus, Arc::new(Mutex::new(config_error)));
}

/// --demo：用示例数据把各种状态都画出来（正常 / 告急 / 用完 / 余额 / 未配置 / 数据过期），
/// 不发任何网络请求。环境变量：`AQD_HOVER=<供应商>` 强制展开那一格的明细，
/// `AQD_PPP=2` 模拟高分屏的缩放比，`AQD_COLUMNS=4` 指定每行几个，`AQD_POS=x,y` 指定摆在屏幕哪里。
fn run_demo() {
    let (mut cfg, _) = Config::load_or_create();
    cfg.display.show = std::env::var("AQD_DEMO_SHOW")
        .map(|v| v.split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect())
        .unwrap_or_else(|_| model::ALL_PROVIDERS.iter().map(|s| s.to_string()).collect());
    cfg.display.show.retain(|id| model::ALL_PROVIDERS.contains(&id.as_str()));
    if let Ok(columns) = std::env::var("AQD_COLUMNS") {
        cfg.display.columns = columns.trim().parse().unwrap_or(0);
    }
    let cfg = Arc::new(Mutex::new(cfg));
    let bus = Arc::new(Bus::new(QuotaCache { snapshots: demo_snapshots() }));
    platform::run_window_with(cfg, bus, Arc::default(), ui::app::Preview::from_env());
}

/// 示例数据：覆盖界面上会出现的每一种状态。
fn demo_snapshots() -> BTreeMap<String, model::ProviderSnapshot> {
    use model::{
        Balance, Content, ProviderSnapshot, WindowQuota, KEY_FIVE_HOUR, KEY_MONTHLY, KEY_WEEKLY,
    };
    let now = model::now();
    let at = |minutes: i64| Some(now + minutes * 60);
    let windows = |id: &str, plan: Option<&str>, list: Vec<WindowQuota>| {
        let mut s = ProviderSnapshot::new(id);
        s.apply(plan.map(str::to_string), Content::Windows { windows: list }, now - 42);
        s
    };
    let five = |used: f64, reset: i64| WindowQuota::new(KEY_FIVE_HOUR, "5h", used, at(reset));
    let weekly = |used: f64, reset: i64| WindowQuota::new(KEY_WEEKLY, "周", used, at(reset));

    let mut map = BTreeMap::new();
    let mut claude = ProviderSnapshot::new(model::CLAUDE);
    claude.fail(crate::i18n::tr("未检测到 Claude Code CLI 登录", "No Claude Code CLI login found").to_string());
    map.insert(model::CLAUDE.to_string(), claude);
    map.insert(
        model::CODEX.to_string(),
        windows(model::CODEX, Some("plus"), vec![WindowQuota::new(KEY_FIVE_HOUR, "5h", 0.0, None), weekly(30.0, 706)]),
    );
    map.insert(
        model::GEMINI.to_string(),
        windows(model::GEMINI, None, vec![weekly(40.0, 1560)]),
    );
    // Grok 只有一个周期窗口（这里是周），没有 5 小时那一弧
    map.insert(
        model::GROK.to_string(),
        windows(model::GROK, Some("Lite"), vec![weekly(12.0, 3 * 1440 + 200)]),
    );
    map.insert(
        model::ZHIPU.to_string(),
        windows(model::ZHIPU, Some("max"), vec![five(85.0, 135), weekly(90.0, 4 * 1440 + 180)]),
    );
    let mut kimi = windows(
        model::KIMI,
        None,
        vec![
            five(35.0, 50),
            weekly(60.0, 1440 + 360),
            WindowQuota::new(KEY_MONTHLY, "月总额", 10.0, at(20 * 1440)),
        ],
    );
    kimi.updated = Some(now - 14 * 60); // 上次成功是 14 分钟前
    kimi.fail("网络错误 error sending request（原因：operation timed out）".to_string());
    map.insert(model::KIMI.to_string(), kimi);
    let mut minimax = ProviderSnapshot::new(model::MINIMAX);
    minimax.fail("没有填写 MiniMax API Key（config.toml 的 [minimax]）".to_string());
    map.insert(model::MINIMAX.to_string(), minimax);
    map.insert(
        model::VOLCENGINE.to_string(),
        windows(model::VOLCENGINE, None, vec![five(100.0, 40), weekly(100.0, 2 * 1440), WindowQuota::new(KEY_MONTHLY, "月", 50.0, at(20 * 1440))]),
    );
    map.insert(
        model::BAILIAN.to_string(),
        windows(model::BAILIAN, Some("Token Plan"), vec![five(29.0, 135), weekly(98.0, 4 * 1440 + 180), WindowQuota::new(KEY_MONTHLY, "月", 10.0, at(20 * 1440))]),
    );
    let bal = |id: &str, amount: f64, cur: &str| {
        let mut s = ProviderSnapshot::new(id);
        s.apply(None, Content::Balance(Balance { amount, currency: cur.to_string() }), now - 3 * 60);
        s
    };
    map.insert(model::SILICONFLOW.to_string(), bal(model::SILICONFLOW, 3.5, "CNY"));
    map.insert(model::OPENROUTER.to_string(), bal(model::OPENROUTER, 7.5, "USD"));
    map.insert(model::STEPFUN.to_string(), bal(model::STEPFUN, 20.0, "CNY"));
    map.insert(model::NOVITA.to_string(), bal(model::NOVITA, 12.34, "USD"));
    map.insert(
        model::MIMO.to_string(),
        windows(model::MIMO, Some("Token Plan"), vec![WindowQuota::new("credits", "积分", 25.0, at(20 * 1440))]),
    );
    map.insert(
        model::MISTRAL.to_string(),
        windows(model::MISTRAL, None, vec![WindowQuota::new("vibe", "Vibe", 40.0, at(20 * 1440)), WindowQuota::new("api", "API", 10.0, at(20 * 1440))]),
    );
    let mut deepseek = ProviderSnapshot::new(model::DEEPSEEK);
    deepseek.apply(None, Content::Balance(Balance { amount: 120.5, currency: "CNY".to_string() }), now - 5 * 60);
    map.insert(model::DEEPSEEK.to_string(), deepseek);
    map
}

/// --once：查询一次所有已启用的供应商并打印（用于调试 / 验证，密钥不回显）。
fn run_once() -> i32 {
    let (cfg, config_error) = Config::load_or_create();
    if !config_error.is_empty() {
        eprintln!("{config_error}");
    }
    let rt = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("{}{e}", tr("无法启动 tokio runtime：", "Could not start the tokio runtime: "));
            return 1;
        }
    };
    let clients = match Clients::new() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}{e}", tr("无法创建 HTTP 客户端：", "Could not create the HTTP client: "));
            return 1;
        }
    };
    let gemini_conn = Mutex::new(None);
    let mut failures = 0;
    for id in model::ALL_PROVIDERS {
        if !cfg.provider_enabled(id) {
            continue;
        }
        print!("▶ {id:<10} ");
        match rt.block_on(fetch::fetch_with_retry(id, &cfg, &clients, &gemini_conn)) {
            Ok(update) => println!("{}", describe_update(&update)),
            Err(e) => {
                failures += 1;
                println!("{}{}", tr("失败：", "Failed: "), e.msg);
            }
        }
    }
    failures.min(1)
}

fn describe_update(update: &ProviderUpdate) -> String {
    let text = match &update.content {
        Content::Windows { windows } => {
            if windows.is_empty() {
                return tr("没有窗口", "no windows").into();
            }
            let now = model::now();
            windows
                .iter()
                .map(|w| {
                    let remaining = w.remaining_pct(now) as i32;
                    let mut text = format!("{} {}{}% ({} {}%)", w.label, tr("已用", "used "), w.used_pct as i32, tr("剩", "left "), remaining);
                    let clock = util::reset_clock(w.resets_at, now, true);
                    if clock != "—" {
                        text.push_str(&format!("{}{clock}{}", tr("，", ", "), tr(" 刷新", " reset")));
                    }
                    text
                })
                .collect::<Vec<_>>()
                .join(tr("；", "; "))
        }
        Content::Balance(b) => {
            let sym = match b.currency.as_str() { "CNY" => "¥", "USD" => "$", c => c };
            format!("{} {sym}{:.2}", tr("余额", "Balance"), b.amount)
        }
        Content::Empty => tr("空", "empty").to_string(),
    };
    // 套餐档位放在最前面，一眼能看出认出来的是哪一档
    match &update.plan {
        Some(plan) => format!("[{plan}] {text}"),
        None => text,
    }
}
