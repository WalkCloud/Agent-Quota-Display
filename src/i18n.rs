//! 随系统语言的中英文。启动时探测一次（系统语言极少变），全局共享。
//! 预览可用环境变量 `AQD_LANG=zh|en` 强制。

use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Zh,
    En,
}

static LANG: OnceLock<Lang> = OnceLock::new();

/// 探测系统语言：macOS 读 AppleLocale / AppleLanguages，Windows 读用户 UI 语言，
/// 其余看 LANG / LC_ALL。探测不到默认中文。
pub fn detect() -> Lang {
    if let Ok(v) = std::env::var("AQD_LANG") {
        return if v.trim().eq_ignore_ascii_case("en") { Lang::En } else { Lang::Zh };
    }
    if let Some(l) = platform_locale() {
        return if l.starts_with("zh") { Lang::Zh } else { Lang::En };
    }
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(key) {
            let v = v.to_ascii_lowercase();
            if v.starts_with("zh") {
                return Lang::Zh;
            }
            if !v.is_empty() && v != "c" && v != "posix" {
                return Lang::En;
            }
        }
    }
    Lang::Zh
}

#[cfg(target_os = "macos")]
fn platform_locale() -> Option<String> {
    for args in [["-g", "AppleLocale"], ["-g", "AppleLanguages"]] {
        let out = std::process::Command::new("defaults").args(args).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if text.is_empty() {
            continue;
        }
        // AppleLanguages 形如 (\n "zh-Hans-CN",\n "en-CN"\n)：取第一个引号串
        let first = text
            .split('"')
            .nth(1)
            .map(|s| s.to_string())
            .unwrap_or(text);
        if !first.is_empty() {
            return Some(first.to_ascii_lowercase());
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn platform_locale() -> Option<String> {
    // GetUserDefaultUILanguage 返回 LANGID；主语言低 10 位，中文 = 0x04
    let langid = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    Some(if (langid & 0x3ff) == 0x04 { "zh".to_string() } else { "en".to_string() })
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn platform_locale() -> Option<String> {
    None
}

pub fn init() {
    let _ = LANG.set(detect());
}

pub fn lang() -> Lang {
    *LANG.get_or_init(detect)
}

/// 按当前语言二选一。
pub fn tr(zh: &'static str, en: &'static str) -> &'static str {
    match lang() {
        Lang::Zh => zh,
        Lang::En => en,
    }
}

/// 窗口标签的显示名（兼容缓存里的旧中文标签与新的中性标签）。
pub fn window_label(label: &str) -> String {
    let en = match label {
        "5h" | "five_hour" => "5h",
        "周" | "week" | "weekly" => "wk",
        "月" | "month" | "monthly" => "mo",
        "月总额" => "mo total",
        "月编程" => "mo code",
        "日" | "daily" => "day",
        "积分" | "credits" => "credits",
        "周 Opus" => "wk Opus",
        "周 Sonnet" => "wk Sonnet",
        "周 Fable" => "wk Fable",
        other => other,
    };
    match lang() {
        Lang::Zh => label.to_string(),
        Lang::En => en.to_string(),
    }
}
