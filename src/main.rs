//! Agent-Quota-Display：把各 AI Coding Plan 的 5 小时 / 每周额度画成双弧圆环，贴在桌面上。
//!
//! 纯 Rust 实现（Mac + Windows），不依赖任何第三方应用的数据：
//! 国内套餐的 Key 填在自己的 config.toml 里，官方 CLI 账号读其各自的登录存储。

mod config;
mod fetch;
mod model;
mod platform;
mod store;
mod ui;
mod util;

use std::sync::{Arc, Mutex};

use config::Config;
use fetch::{Bus, Clients};
use model::{Content, ProviderUpdate};
use store::QuotaCache;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("--version") | Some("-V") => {
            println!("agent-quota-display {VERSION}");
        }
        Some("--help") | Some("-h") => {
            println!("Agent-Quota-Display {VERSION}");
            println!("用法：agent-quota-display [选项]");
            println!("  （无参数）        启动桌面小组件");
            println!("  --install         设置开机自启");
            println!("  --uninstall       取消开机自启");
            println!("  --once            查询一次所有已启用的供应商并打印结果（密钥不回显）");
            println!("  --version         打印版本");
        }
        Some("--install") => {
            std::process::exit(match platform::install_autostart() {
                Ok(()) => {
                    println!("已设置开机自启。");
                    0
                }
                Err(e) => {
                    eprintln!("设置开机自启失败：{e}");
                    1
                }
            });
        }
        Some("--uninstall") => {
            std::process::exit(match platform::uninstall_autostart() {
                Ok(()) => {
                    println!("已取消开机自启。");
                    0
                }
                Err(e) => {
                    eprintln!("取消开机自启失败：{e}");
                    1
                }
            });
        }
        Some("--once") => {
            std::process::exit(run_once());
        }
        Some(other) => {
            eprintln!("未知参数 {other}（--help 查看用法）");
            std::process::exit(2);
        }
        None => run_gui(),
    }
}

/// GUI：启动调度线程 + 透明窗口。
fn run_gui() {
    let (cfg, config_error) = Config::load_or_create();
    let cfg = Arc::new(Mutex::new(cfg));
    let bus = Arc::new(Bus::new(QuotaCache::load()));
    fetch::spawn_scheduler(cfg.clone(), bus.clone());
    run_window(cfg, bus, config_error);
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn run_window(cfg: Arc<Mutex<Config>>, bus: Arc<Bus>, config_error: String) {
    let options = ui::app::native_options();
    eframe::run_native(
        "Agent-Quota-Display",
        options,
        Box::new(move |cc| {
            ui::app::install_fonts(cc);
            Ok(Box::new(ui::app::App::new(cfg, bus, config_error)))
        }),
    )
    .expect("窗口创建失败");
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn run_window(_cfg: Arc<Mutex<Config>>, _bus: Arc<Bus>, _config_error: String) {
    eprintln!("此平台暂不支持图形界面");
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
            eprintln!("无法启动 tokio runtime：{e}");
            return 1;
        }
    };
    let clients = match Clients::new() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("无法创建 HTTP 客户端：{e}");
            return 1;
        }
    };
    let mut gemini_conn = None;
    let mut failures = 0;
    for id in model::ALL_PROVIDERS {
        if !cfg.provider_enabled(id) {
            continue;
        }
        print!("▶ {id:<10} ");
        match rt.block_on(fetch::fetch_one(id, &cfg, &clients, &mut gemini_conn)) {
            Ok(update) => println!("{}", describe_update(&update)),
            Err(e) => {
                failures += 1;
                println!("失败：{}", e.msg);
            }
        }
    }
    failures.min(1)
}

fn describe_update(update: &ProviderUpdate) -> String {
    match &update.content {
        Content::Windows { windows } => {
            if windows.is_empty() {
                return "没有窗口".into();
            }
            let now = model::now();
            windows
                .iter()
                .map(|w| {
                    let remaining = w.remaining_pct(now) as i32;
                    let cd = util::countdown(w.resets_at, now, false);
                    if cd.is_empty() {
                        format!("{} 已用{}%（剩 {}%）", w.label, w.used_pct as i32, remaining)
                    } else {
                        format!(
                            "{} 已用{}%（剩 {}%，{}重置）",
                            w.label,
                            w.used_pct as i32,
                            remaining,
                            cd.trim_end_matches('后')
                        )
                    }
                })
                .collect::<Vec<_>>()
                .join("；")
        }
        Content::Balance(b) => {
            let sym = match b.currency.as_str() { "CNY" => "¥", "USD" => "$", c => c };
            format!("余额 {sym}{:.2}", b.amount)
        }
        Content::Empty => "空".into(),
    }
}
