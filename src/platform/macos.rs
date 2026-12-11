//! macOS：把窗口压到桌面图标层（在其他窗口之下、桌面图标之上）、无 Dock 图标、
//! 开机自启（LaunchAgent）。
//!
//! 层级值来自 CoreGraphics：CGWindowLevelForKey(kCGDesktopIconWindowLevelKey)。
//! （CommandLineTools SDK 的 CGWindowLevel.h 里 kCGDesktopIconWindowLevelKey = 4。）

use objc2::ffi::{objc_getClass, objc_msgSend};
use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowLevelForKey(key: i32) -> i32;
}

// 运行时给窗口换子类用的几个 Objective-C 运行时函数（libobjc）
#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn object_getClass(obj: *const AnyObject) -> *const AnyObject;
    fn object_setClass(obj: *mut AnyObject, class: *const AnyObject) -> *const AnyObject;
    fn objc_allocateClassPair(
        superclass: *const AnyObject,
        name: *const std::ffi::c_char,
        extra_bytes: usize,
    ) -> *mut AnyObject;
    fn class_addMethod(
        class: *mut AnyObject,
        name: *mut AnyObject,
        imp: Option<unsafe extern "C" fn(*mut AnyObject, *mut AnyObject) -> bool>,
        types: *const std::ffi::c_char,
    ) -> bool;
    fn objc_registerClassPair(class: *mut AnyObject);
}

const CG_DESKTOP_ICON_WINDOW_LEVEL_KEY: i32 = 4;

/// NSWindowStyleMaskNonactivatingPanel：点这个窗口不会激活本程序，
/// 也就不会把用户正在用的窗口（终端、编辑器……）的键盘焦点抢走。
const NS_WINDOW_STYLE_MASK_NONACTIVATING_PANEL: usize = 1 << 7;

/// `canBecomeKey` 永远返回 NO。
unsafe extern "C" fn cannot_become_key(_window: *mut AnyObject, _selector: *mut AnyObject) -> bool {
    false
}

/// 让窗口不激活程序、也不能成为 key window。
unsafe fn make_non_activating(window: *mut AnyObject) {
    unsafe {
        let style: usize = call0(window, "styleMask");
        let _: *mut AnyObject = call(window, "setStyleMask:", style | NS_WINDOW_STYLE_MASK_NONACTIVATING_PANEL);

        // 运行时建一个子类覆盖 canBecomeKey（同一个名字只能注册一次，之后复用）
        let superclass: *const AnyObject = object_getClass(window);
        let mut subclass: *mut AnyObject =
            objc_allocateClassPair(superclass, c"AQDWidgetWindow".as_ptr(), 0);
        if subclass.is_null() {
            subclass = class("AQDWidgetWindow");
        } else {
            class_addMethod(subclass, sel("canBecomeKey"), Some(cannot_become_key), c"B@:".as_ptr());
            objc_registerClassPair(subclass);
        }
        if !subclass.is_null() && superclass != subclass {
            object_setClass(window, subclass);
        }
    }
}

unsafe fn class(name: &str) -> *mut AnyObject {
    let c = std::ffi::CString::new(name).unwrap();
    unsafe { objc_getClass(c.as_ptr()) as *mut AnyObject }
}

#[allow(dead_code)]
unsafe fn nsstring(s: &str) -> *mut AnyObject {
    let mut bytes = s.as_bytes().to_vec();
    bytes.push(0);
    unsafe {
        let sel = sel("stringWithUTF8String:");
        let f: unsafe extern "C" fn(*mut AnyObject, *mut AnyObject, *const i8) -> *mut AnyObject =
            std::mem::transmute(objc_msgSend as *const ());
        f(class("NSString"), sel, bytes.as_ptr() as *const i8)
    }
}

unsafe fn sel(name: &str) -> *mut AnyObject {
    let c = std::ffi::CString::new(name).unwrap();
    unsafe {
        let sel_register_name: unsafe extern "C" fn(*const i8) -> *mut AnyObject =
            std::mem::transmute(objc2::ffi::sel_registerName as *const ());
        sel_register_name(c.as_ptr())
    }
}

/// obj / sel / 一个整型或指针参数 / 整型或指针返回值。
unsafe fn call<R, A>(receiver: *mut AnyObject, selector: &str, arg: A) -> R {
    unsafe {
        let f: unsafe extern "C" fn(*mut AnyObject, *mut AnyObject, A) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        f(receiver, sel(selector), arg)
    }
}

/// obj / sel / 无参数 / 整型或指针返回值。
unsafe fn call0<R>(receiver: *mut AnyObject, selector: &str) -> R {
    unsafe {
        let f: unsafe extern "C" fn(*mut AnyObject, *mut AnyObject) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        f(receiver, sel(selector))
    }
}

pub fn apply_desktop_window_attributes() {
    autoreleasepool(|_token| unsafe {
        // 无 Dock 图标（NSApplicationActivationPolicyAccessory = 1）
        let app: *mut AnyObject = call0(class("NSApplication"), "sharedApplication");
        if app.is_null() {
            return;
        }
        let _: *mut AnyObject = call(app, "setActivationPolicy:", 1_i64);

        // 遍历本进程的可见窗口，设置层级与空间行为
        let windows: *mut AnyObject = call0(app, "windows");
        if windows.is_null() {
            return;
        }
        let count: usize = call0(windows, "count");
        let level = CGWindowLevelForKey(CG_DESKTOP_ICON_WINDOW_LEVEL_KEY);
        // canJoinAllSpaces(1<<0) | stationary(1<<4) | ignoresCycle(1<<10)
        let behavior: u64 = 1 | (1 << 4) | (1 << 10);
        for i in 0..count {
            let w: *mut AnyObject = call(windows, "objectAtIndex:", i);
            let visible: bool = call0(w, "isVisible");
            if visible {
                make_non_activating(w);
                let _: *mut AnyObject = call(w, "setLevel:", level as i64);
                let _: *mut AnyObject = call(w, "setCollectionBehavior:", behavior);
                let _: *mut AnyObject = call(w, "setOpaque:", false);
                // 系统原生的窗口阴影：让面板看起来"浮"在壁纸上
                let _: *mut AnyObject = call(w, "setHasShadow:", true);
                if std::env::var_os("AQD_DEBUG_WINDOW").is_some() {
                    let style: usize = call0(w, "styleMask");
                    let key: bool = call0(w, "canBecomeKey");
                    let level_now: i64 = call0(w, "level");
                    let shadow: bool = call0(w, "hasShadow");
                    eprintln!(
                        "窗口 {}：styleMask={style:#b} canBecomeKey={key} level={level_now} hasShadow={shadow}",
                        std::ffi::CStr::from_ptr(call0::<*const std::ffi::c_char>(w, "className")).to_string_lossy()
                    );
                }
            }
        }
    });
}

// ───────── 开机自启（LaunchAgent） ─────────

const LAUNCH_LABEL: &str = "cn.walkcloud.agent-quota-display";

fn plist_path() -> std::path::PathBuf {
    dirs::home_dir()
        .unwrap_or_default()
        .join("Library/LaunchAgents")
        .join(format!("{LAUNCH_LABEL}.plist"))
}

fn users_uid() -> u32 {
    std::process::Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok())
        .unwrap_or(501)
}

pub fn install_autostart() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = plist_path();
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>{LAUNCH_LABEL}</string>
  <key>ProgramArguments</key><array><string>{}</string></array>
  <key>RunAtLoad</key><true/>
</dict></plist>
"#,
        exe.display()
    );
    std::fs::write(&path, plist).map_err(|e| e.to_string())?;
    let gui = format!("gui/{}", users_uid());
    let _ = std::process::Command::new("launchctl")
        .args(["bootout", &gui, &path.display().to_string()])
        .output();
    let out = std::process::Command::new("launchctl")
        .args(["bootstrap", &gui, &path.display().to_string()])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "launchctl bootstrap 失败：{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

pub fn uninstall_autostart() -> Result<(), String> {
    let path = plist_path();
    if path.exists() {
        let gui = format!("gui/{}", users_uid());
        let _ = std::process::Command::new("launchctl")
            .args(["bootout", &gui, &path.display().to_string()])
            .output();
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    Ok(())
}
