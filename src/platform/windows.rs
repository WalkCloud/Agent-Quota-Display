//! Windows：窗口压到最底层（桌面之上、其他窗口之下）、不进 Alt+Tab、开机自启（注册表 Run）。
//! 仅支持 64 位构建（GetWindowLongPtrW 在 windows-sys 里按 pointer64 导出）。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_BOTTOM, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

static HWND_CELL: OnceLock<isize> = OnceLock::new();
static CONFIGURED: AtomicBool = AtomicBool::new(false);

/// 由 UI 层把本进程窗口句柄（HWND，isize）注册进来。
pub fn set_hwnd(hwnd: isize) {
    let _ = HWND_CELL.set(hwnd);
}

fn hwnd() -> isize {
    *HWND_CELL.get().unwrap_or(&0)
}

pub fn apply_desktop_window_attributes() {
    let h = hwnd();
    if h == 0 {
        return;
    }
    unsafe {
        let handle = h as HWND;
        // WS_EX_TOOLWINDOW（不进 Alt+Tab）| WS_EX_NOACTIVATE（点击不抢焦点）
        let ex = GetWindowLongPtrW(handle, GWL_EXSTYLE);
        SetWindowLongPtrW(
            handle,
            GWL_EXSTYLE,
            ex | ((WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) as isize),
        );
    }
    CONFIGURED.store(true, Ordering::Relaxed);
    push_bottom();
    // 有新窗口盖上来时会顶起我们；每 2 秒压回最底层
    std::thread::Builder::new()
        .name("push-bottom".into())
        .spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            push_bottom();
        })
        .ok();
}

fn push_bottom() {
    let h = hwnd();
    if h == 0 {
        return;
    }
    unsafe {
        SetWindowPos(
            h as HWND,
            HWND_BOTTOM,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

// ───────── 开机自启（注册表 HKCU\Software\Microsoft\Windows\CurrentVersion\Run） ─────────

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "AgentQuotaDisplay";

pub fn install_autostart() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
    key.set_value(VALUE_NAME, &format!("\"{}\"", exe.display()))
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn uninstall_autostart() -> Result<(), String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(RUN_KEY, winreg::enums::KEY_WRITE)
        .map_err(|e| e.to_string())?;
    key.delete_value(VALUE_NAME).map_err(|e| e.to_string())?;
    Ok(())
}

#[allow(dead_code)]
fn is_configured() -> bool {
    CONFIGURED.load(Ordering::Relaxed)
}
