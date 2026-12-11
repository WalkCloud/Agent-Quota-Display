//! Agent-Quota-Display：把各 AI Coding Plan 的 5 小时 / 每周额度画成双弧圆环，贴在桌面上。
//!
//! 纯 Rust 实现（Mac + Windows），不依赖任何第三方应用的数据：
//! 国内套餐的 Key 填在自己的 config.toml 里，官方 CLI 账号读其各自的登录存储。

mod config;
mod fetch;
mod i18n;
mod model;
mod platform;
mod store;
mod ui;
mod util;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use config::Config;
use fetch::{Bus, Clients};
use model::{Content, ProviderUpdate};
use store::QuotaCache;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    i18n::init();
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
            println!("  --demo            用示例数据预览界面（不发任何网络请求）");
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
        Some("--demo") => run_demo(),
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
    // 先克隆配置再算尺寸：同一表达式里锁两次会自死锁
    let (count, columns) = {
        let c = cfg.lock().unwrap();
        (c.shown_providers().len(), c.display.columns)
    };
    let panel_size = ui::cell::content_size(count, columns);
    let options = ui::app::native_options(panel_size);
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
    let forced_hover = std::env::var("AQD_HOVER").ok().filter(|s| !s.is_empty());
    let forced_ppp =
        std::env::var("AQD_PPP").ok().and_then(|s| s.trim().parse::<f32>().ok()).filter(|v| *v > 0.0);

    let panel_size = ui::cell::content_size(cfg.shown_providers().len(), cfg.display.columns);
    let demo_pos = std::env::var("AQD_POS").ok().and_then(|s| {
        let (x, y) = s.split_once(',')?;
        Some(egui::pos2(x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?))
    });
    let options = ui::app::native_options_at(panel_size, demo_pos);
    let cfg = Arc::new(Mutex::new(cfg));
    let bus = Arc::new(Bus::new(QuotaCache { snapshots: demo_snapshots() }));
    eframe::run_native(
        "Agent-Quota-Display",
        options,
        Box::new(move |cc| {
            ui::app::install_fonts(cc);
            let mut app = ui::app::App::new(Arc::clone(&cfg), Arc::clone(&bus), String::new());
            app.forced_hover = forced_hover.clone();
            app.forced_ppp = forced_ppp;
            if let Some((x, y)) = std::env::var("AQD_POS").ok().and_then(|s| {
                let (x, y) = s.split_once(',')?;
                Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?))
            }) {
                app.set_panel_origin(egui::pos2(x, y));
            }
            Ok(Box::new(app))
        }),
    )
    .expect("窗口创建失败");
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
                    let mut text = format!("{} 已用{}%（剩 {}%）", w.label, w.used_pct as i32, remaining);
                    let clock = util::reset_clock(w.resets_at, now, true);
                    if clock != "—" {
                        text.push_str(&format!("，{clock} 刷新"));
                    }
                    text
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
