//! 平台差异：图形界面的入口、窗口属性、开机自启的安装 / 卸载。

use std::sync::{Arc, Mutex};

use crate::config::Config;
use crate::fetch::Bus;
use crate::ui::app::{ConfigError, Preview};

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
pub use macos::{install_autostart, uninstall_autostart};

#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "windows")]
pub use windows::{install_autostart, uninstall_autostart};

/// 命令行模式用：exe 是 GUI 子系统（双击 / 开机自启不弹终端窗口），从终端里运行时
/// 把输出接回调用它的那个终端。其它平台无需处理。
#[cfg(target_os = "windows")]
pub fn attach_console() {
    windows::attach_console();
}

#[cfg(not(target_os = "windows"))]
pub fn attach_console() {}

/// 窗口已经就绪（第一帧）：平台层借机设置窗口属性。
#[cfg(target_os = "macos")]
pub fn on_window_ready() {
    macos::apply_desktop_window_attributes();
}

// Windows 的窗口从建出来就带着这些属性（见 `windows`），不用再改。
#[cfg(not(target_os = "macos"))]
pub fn on_window_ready() {}

/// 启动桌面小组件的窗口（一直跑到用户退出）。
pub fn run_window(cfg: Arc<Mutex<Config>>, bus: Arc<Bus>, config_error: ConfigError) {
    run_window_with(cfg, bus, config_error, Preview::default());
}

/// 同 [`run_window`]，但可以带预览开关（`--demo`）。
#[cfg(target_os = "windows")]
pub fn run_window_with(cfg: Arc<Mutex<Config>>, bus: Arc<Bus>, config_error: ConfigError, preview: Preview) {
    windows::run(cfg, bus, config_error, preview);
}

/// 同 [`run_window`]，但可以带预览开关（`--demo`）。
#[cfg(target_os = "macos")]
pub fn run_window_with(cfg: Arc<Mutex<Config>>, bus: Arc<Bus>, config_error: ConfigError, preview: Preview) {
    use crate::ui;

    // 先克隆配置再算尺寸：同一表达式里锁两次会自死锁
    let (count, columns) = {
        let config = cfg.lock().unwrap();
        (config.shown_providers().len(), config.display.columns)
    };
    let panel_size = ui::cell::content_size(count, columns);
    let options = ui::app::native_options_at(panel_size, preview.position);
    eframe::run_native(
        "Agent-Quota-Display",
        options,
        Box::new(move |cc| {
            ui::app::install_fonts(&cc.egui_ctx);
            let mut app = ui::app::App::new(cfg, bus, config_error);
            app.forced_hover = preview.hover;
            app.forced_ppp = preview.ppp;
            if let Some(pos) = preview.position {
                app.set_panel_origin(pos);
            }
            Ok(Box::new(app))
        }),
    )
    .expect("窗口创建失败");
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn run_window_with(_cfg: Arc<Mutex<Config>>, _bus: Arc<Bus>, _config_error: ConfigError, _preview: Preview) {
    eprintln!("此平台暂不支持图形界面");
}

/// 占位（其他平台）：不做任何事。
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn install_autostart() -> Result<(), String> {
    Err("此平台暂不支持开机自启".into())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn uninstall_autostart() -> Result<(), String> {
    Err("此平台暂不支持开机自启".into())
}
