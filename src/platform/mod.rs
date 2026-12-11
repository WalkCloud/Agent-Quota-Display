//! 平台差异：窗口属性、开机自启的安装 / 卸载。

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
pub use macos::{apply_desktop_window_attributes, install_autostart, uninstall_autostart};

#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "windows")]
pub use windows::{apply_desktop_window_attributes, install_autostart, uninstall_autostart};

/// 占位（其他平台）：不做任何事。
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn apply_desktop_window_attributes() {}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn install_autostart() -> Result<(), String> {
    Err("此平台暂不支持开机自启".into())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn uninstall_autostart() -> Result<(), String> {
    Err("此平台暂不支持开机自启".into())
}
