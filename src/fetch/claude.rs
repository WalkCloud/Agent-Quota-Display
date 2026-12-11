//! Claude：读取 Claude Code CLI 的 OAuth 登录令牌（macOS 钥匙串 / 凭证文件），
//! 查询 api.anthropic.com/api/oauth/usage。
//!
//! 兼容两种凭证键名（claudeAiOauth / 旧版 claude.ai_oauth）；
//! 只有 mcpOAuth 的钥匙串条目会被跳过（比如只在 Claude 桌面应用里登录过 MCP 的机器）。
//! 程序只读令牌，不刷新、不落盘。

use crate::i18n::tr;
use serde_json::Value;

use super::{get_json, Clients};
use crate::config::Config;
use crate::model::{Content, FetchError, ProviderUpdate, WindowQuota};
use crate::util::{countdown, json_f64, parse_iso_to_epoch};

const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";

/// 凭证 JSON 里有没有可用的 Claude OAuth 令牌。
fn token_from_credentials(json_text: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json_text).ok()?;
    for key in ["claudeAiOauth", "claude.ai_oauth"] {
        if let Some(tok) = v.get(key).and_then(|e| e.get("accessToken")).and_then(|t| t.as_str())
            && !tok.is_empty() {
                return Some(tok.to_string());
            }
    }
    None
}

/// macOS 钥匙串：先按当前用户名找，再不带账号名找。
#[cfg(target_os = "macos")]
fn token_from_keychain() -> Option<String> {
    let user = std::env::var("USER").ok();
    for account in user.iter().map(Some).chain(std::iter::once(None)) {
        let mut cmd = std::process::Command::new("security");
        cmd.args(["find-generic-password", "-s", "Claude Code-credentials"]);
        if let Some(a) = account {
            cmd.args(["-a", a]);
        }
        cmd.arg("-w");
        if let Ok(out) = cmd.output()
            && out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if let Some(tok) = token_from_credentials(&text) {
                    return Some(tok);
                }
                // 该条目只有 mcpOAuth（比如 Claude 桌面应用写的），继续找别的条目
            }
    }
    None
}

#[cfg(not(target_os = "macos"))]
fn token_from_keychain() -> Option<String> {
    None
}

/// 凭证文件：<CLAUDE_CONFIG_DIR 或 ~/.claude>/.credentials.json
fn token_from_file() -> Option<String> {
    let dir = std::env::var("CLAUDE_CONFIG_DIR").unwrap_or_else(|_| {
        dirs::home_dir().map(|h| h.join(".claude").display().to_string()).unwrap_or_default()
    });
    if dir.is_empty() {
        return None;
    }
    let text = std::fs::read_to_string(std::path::Path::new(&dir).join(".credentials.json")).ok()?;
    token_from_credentials(&text)
}

fn access_token() -> Result<String, FetchError> {
    if let Some(t) = token_from_keychain() {
        return Ok(t);
    }
    if let Some(t) = token_from_file() {
        return Ok(t);
    }
    // Windows 没有钥匙串，凭证只在文件里；别在 Windows 上提钥匙串误导用户
    Err(FetchError::other(tr(
        if cfg!(target_os = "macos") {
            "未检测到 Claude Code CLI 登录（钥匙串里没有 Claude Code-credentials，或只有桌面应用写的 mcpOAuth）。在终端运行一次 claude 并登录即可"
        } else {
            "未检测到 Claude Code CLI 登录（~/.claude/.credentials.json 里没有凭证）。在终端运行一次 claude 并登录即可"
        },
        if cfg!(target_os = "macos") {
            "No Claude Code CLI login found (keychain lacks Claude Code-credentials, or only the desktop app mcpOAuth). Run `claude` in a terminal and sign in once."
        } else {
            "No Claude Code CLI login found (no credentials in ~/.claude/.credentials.json). Run `claude` in a terminal and sign in once."
        },
    )))
}

/// 解析 /api/oauth/usage 返回（纯函数，测试用）。
pub fn parse_usage(body: &Value) -> Option<ProviderUpdate> {
    let mut windows: Vec<WindowQuota> = Vec::new();

    // 旧式顶层窗口：five_hour / seven_day（以及可能新增的顶层窗口）
    for (key, label) in
        [("five_hour", "5h"), ("seven_day", "周"), ("seven_day_opus", "周 Opus"), ("seven_day_sonnet", "周 Sonnet"), ("seven_day_fable", "周 Fable")]
    {
        let Some(w) = body.get(key) else { continue };
        let Some(util) = json_f64(&w["utilization"]) else { continue };
        let resets_at = w.get("resets_at").and_then(parse_iso_or_epoch);
        windows.push(WindowQuota::new(key, label, util, resets_at));
    }

    // 新式模型专属周限额（limits[]），覆盖同名旧窗口
    if let Some(limits) = body.get("limits").and_then(|v| v.as_array()) {
        for limit in limits {
            if limit.get("kind").and_then(|v| v.as_str()) != Some("weekly_scoped") {
                continue;
            }
            if limit.get("group").and_then(|v| v.as_str()) != Some("weekly") {
                continue;
            }
            // 特定使用场景的子限额不合并进整个模型的周限额
            if limit.pointer("/scope/surface").map(|v| !v.is_null()).unwrap_or(false) {
                continue;
            }
            let Some(model) = limit.pointer("/scope/model/display_name").and_then(|v| v.as_str())
            else {
                continue;
            };
            let (key, label) = match model.trim().to_ascii_lowercase().as_str() {
                "opus" => ("seven_day_opus", "周 Opus"),
                "sonnet" => ("seven_day_sonnet", "周 Sonnet"),
                "fable" => ("seven_day_fable", "周 Fable"),
                _ => continue,
            };
            let Some(percent) = json_f64(&limit["percent"]) else { continue };
            if !percent.is_finite() || !(0.0..=100.0).contains(&percent) {
                continue;
            }
            let resets_at = limit.get("resets_at").and_then(parse_iso_or_epoch);
            let quota = WindowQuota::new(key, label, percent, resets_at);
            match windows.iter_mut().find(|w| w.key == key) {
                Some(w) => *w = quota,
                None => windows.push(quota),
            }
        }
    }

    if windows.is_empty() {
        return None;
    }
    // 账号近 5 小时没用时 Anthropic 会省略 five_hour（null）。只要读到了周窗口，
    // 就说明 5h 窗口存在只是还没开始：补一个满额、无重置时间的 5h，保证圆环两弧都在。
    if !windows.iter().any(|w| w.key == "five_hour")
        && windows.iter().any(|w| w.key == "seven_day")
    {
        windows.push(WindowQuota::new("five_hour", "5h", 0.0, None));
    }
    // five_hour / weekly 排前面，界面好取
    windows.sort_by_key(|w| match w.key.as_str() {
        "five_hour" => 0,
        "seven_day" => 1,
        _ => 2,
    });
    Some(ProviderUpdate { plan: None, content: Content::Windows { windows } })
}

/// resets_at 兼容 ISO 字符串与数字。
fn parse_iso_or_epoch(v: &Value) -> Option<i64> {
    match v {
        Value::String(s) => parse_iso_to_epoch(s),
        Value::Number(_) => crate::util::parse_reset_time(v),
        _ => None,
    }
}

pub async fn fetch(_cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let token = access_token()?;
    let body = get_json(
        &clients.http,
        USAGE_URL,
        &[
            ("Authorization", format!("Bearer {token}")),
            ("anthropic-beta", "oauth-2025-04-20".to_string()),
            ("Accept", "application/json".to_string()),
        ],
    )
    .await?;
    parse_usage(&body).ok_or_else(|| FetchError::other(tr("接口返回里没有额度数据", "No quota data in response")))
}

/// 调试输出用（--debug 模式）。
#[allow(dead_code)]
pub fn describe(windows: &[WindowQuota]) -> String {
    windows
        .iter()
        .map(|w| {
            let cd = countdown(w.resets_at, crate::model::now(), false);
            let suffix = if cd.is_empty() { String::new() } else { format!(" {cd}") };
            format!("{} 剩{}%{}", w.label, (100.0 - w.used_pct) as i32, suffix)
        })
        .collect::<Vec<_>>()
        .join("，")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_legacy_windows() {
        let body = json!({
            "five_hour": {"utilization": 13.0, "resets_at": "2026-12-11T15:00:00Z"},
            "seven_day": {"utilization": 45.0, "resets_at": null}
        });
        let update = parse_usage(&body).expect("应解析出窗口");
        let Content::Windows { windows } = update.content else { panic!() };
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].key, "five_hour");
        assert!((windows[0].used_pct - 13.0).abs() < 1e-9);
        assert!(windows[0].resets_at.is_some());
        assert_eq!(windows[1].key, "seven_day");
        assert!(windows[1].resets_at.is_none());
    }

    #[test]
    fn idle_account_gets_a_full_unstarted_five_hour() {
        // 近 5 小时没用：Anthropic 省略 five_hour，只给周窗口
        let body = json!({ "seven_day": {"utilization": 45.0, "resets_at": "2026-12-14T00:00:00Z"} });
        let update = parse_usage(&body).expect("有周窗口就该出数");
        let Content::Windows { windows } = update.content else { panic!() };
        let five = windows.iter().find(|w| w.key == "five_hour").expect("应补出未开始的 5h");
        assert!((five.used_pct - 0.0).abs() < 1e-9, "未开始 = 满额");
        assert!(five.resets_at.is_none(), "未开始没有重置时间");
        assert_eq!(windows[0].key, "five_hour", "5h 排最前");
    }

    #[test]
    fn scoped_limits_override_same_tier() {
        let body = json!({
            "five_hour": {"utilization": 10.0, "resets_at": null},
            "limits": [
                {"kind": "weekly_scoped", "group": "weekly", "percent": 22.5, "resets_at": null,
                 "scope": {"model": {"display_name": "Opus"}, "surface": null}},
                {"kind": "weekly_scoped", "group": "weekly", "percent": 3.0, "resets_at": null,
                 "scope": {"model": {"display_name": "sonnet"}, "surface": "compact"}},
                {"kind": "other", "group": "weekly", "percent": 99.0}
            ]
        });
        let update = parse_usage(&body).unwrap();
        let Content::Windows { windows } = update.content else { panic!() };
        let opus = windows.iter().find(|w| w.key == "seven_day_opus").expect("opus 档应存在");
        assert!((opus.used_pct - 22.5).abs() < 1e-9);
        // surface 非 null 的子限额被跳过：不应出现 sonnet 档
        assert!(windows.iter().all(|w| w.key != "seven_day_sonnet"));
    }

    #[test]
    fn rejects_empty_body() {
        assert!(parse_usage(&json!({})).is_none());
    }
}
