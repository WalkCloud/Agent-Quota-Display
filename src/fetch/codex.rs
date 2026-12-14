//! Codex（ChatGPT）：读取 ~/.codex/auth.json（macOS 另查钥匙串 "Codex Auth"）里的
//! OAuth 令牌，查询 chatgpt.com/backend-api/wham/usage。
//! 只读令牌，不刷新（刷新会让 Codex 自己的令牌失效）。
//!
//! 窗口：Plus 是 5 小时 + 每周两个；Pro 系列（prolite / pro / promax）只有每周一个，
//! 接口把它放在 primary_window、secondary_window 为 null。按窗口时长归类，不依赖它们的位置。

use crate::i18n::tr;
use serde_json::Value;

use super::{get_json, Clients};
use crate::config::Config;
use crate::model::{Content, FetchError, ProviderUpdate, WindowQuota, KEY_FIVE_HOUR, KEY_WEEKLY};
use crate::util::{json_f64, parse_reset_time};

const USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";

/// auth.json / 钥匙串里存的是同一种结构：tokens.access_token / tokens.account_id。
fn auth_from_blob(v: &Value) -> Option<(String, Option<String>)> {
    let tokens = v.get("tokens")?;
    let token = tokens
        .get("access_token")
        .and_then(|t| t.as_str())
        .or_else(|| tokens.get("accessToken").and_then(|t| t.as_str()))?;
    if token.is_empty() {
        return None;
    }
    let account = tokens
        .get("account_id")
        .and_then(|t| t.as_str())
        .or_else(|| tokens.get("accountId").and_then(|t| t.as_str()))
        .map(|s| s.to_string());
    Some((token.to_string(), account))
}

fn auth_from_file() -> Option<(String, Option<String>)> {
    let home = std::env::var("CODEX_HOME").map(std::path::PathBuf::from).unwrap_or_else(|_| {
        dirs::home_dir().map(|h| h.join(".codex")).unwrap_or_default()
    });
    if home.as_os_str().is_empty() {
        return None;
    }
    let text = std::fs::read_to_string(home.join("auth.json")).ok()?;
    auth_from_blob(&serde_json::from_str(&text).ok()?)
}

#[cfg(target_os = "macos")]
fn auth_from_keychain() -> Option<(String, Option<String>)> {
    let out = std::process::Command::new("security")
        .args(["find-generic-password", "-s", "Codex Auth", "-w"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    auth_from_blob(&serde_json::from_str(&text).ok()?)
}

#[cfg(not(target_os = "macos"))]
fn auth_from_keychain() -> Option<(String, Option<String>)> {
    None
}

/// 认不出的套餐代码最多显示这么多字符：再长会撑出单元格，盖住右边一家的名字。
const PLAN_LABEL_MAX: usize = 12;

/// 套餐代码 → 显示名。
///
/// `plan_type` 是 ChatGPT 账户的内部代码，ChatGPT 应用和 codex CLI 共用同一套枚举
/// （free / go / plus / pro / prolite / promax / team / business / enterprise / edu / sci…）。
/// 原样显示的话，Plus 以上要么是小写代码（prolite），要么长得放不进单元格
/// （self_serve_business_usage_based）。认不出的代码原样保留、只截短。
pub fn plan_name(code: &str) -> Option<String> {
    let code = code.trim();
    let name = match code.to_ascii_lowercase().as_str() {
        "" | "unknown" => return None,
        "free" => "Free",
        "go" => "Go",
        "plus" => "Plus",
        "pro" => "Pro",
        "prolite" => "Pro Lite",
        "promax" => "Pro Max",
        "team" => "Team",
        "business" | "self_serve_business_prolite" | "self_serve_business_usage_based" => "Business",
        "enterprise" | "enterprise_cbp_automation" | "enterprise_cbp_usage_based" => "Enterprise",
        "edu" => "Edu",
        "edu_plus" => "Edu Plus",
        "edu_pro" => "Edu Pro",
        _ => return Some(shorten_plan(code)),
    };
    Some(name.to_string())
}

fn shorten_plan(code: &str) -> String {
    if code.chars().count() <= PLAN_LABEL_MAX {
        return code.to_string();
    }
    code.chars().take(PLAN_LABEL_MAX - 1).chain(std::iter::once('…')).collect()
}

/// 按窗口长度归类：一天以内算 5 小时，更长的算每周。Plus 及以下两个窗口，Pro 系列只有每周。
pub fn parse_usage(body: &Value) -> Option<ProviderUpdate> {
    let rl = body.get("rate_limit")?;
    let mut windows: Vec<WindowQuota> = Vec::new();
    for key in ["primary_window", "secondary_window"] {
        let Some(w) = rl.get(key) else { continue };
        let Some(used) = json_f64(&w["used_percent"]) else { continue };
        let secs = json_f64(&w["limit_window_seconds"]).unwrap_or(0.0);
        let mut reset = w.get("reset_at").and_then(parse_reset_time);
        if reset.is_none()
            && let Some(after) = json_f64(&w["reset_after_seconds"]) {
                reset = Some(crate::model::now() + after as i64);
            }
        let (key_out, label) =
            if secs > 0.0 && secs <= 86400.0 { (KEY_FIVE_HOUR, "5h") } else { (KEY_WEEKLY, "周") };
        if windows.iter().any(|x| x.key == key_out) {
            continue;
        }
        windows.push(WindowQuota::new(key_out, label, used, reset));
    }
    if windows.is_empty() {
        return None;
    }
    let plan = body.get("plan_type").and_then(|v| v.as_str()).and_then(plan_name);
    Some(ProviderUpdate { plan, content: Content::Windows { windows } })
}

pub async fn fetch(_cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let Some((token, account)) = auth_from_file().or_else(auth_from_keychain) else {
        return Err(FetchError::other(tr(
            if cfg!(target_os = "macos") {
                "未检测到 Codex 登录（~/.codex/auth.json 或钥匙串里没有 OAuth 令牌）。在终端运行 codex login 登录即可"
            } else {
                "未检测到 Codex 登录（~/.codex/auth.json 里没有 OAuth 令牌）。在终端运行 codex login 登录即可"
            },
            if cfg!(target_os = "macos") {
                "No Codex login found (no OAuth token in ~/.codex/auth.json or the keychain). Run `codex login` in a terminal."
            } else {
                "No Codex login found (no OAuth token in ~/.codex/auth.json). Run `codex login` in a terminal."
            },
        )));
    };
    let mut headers = vec![
        ("Authorization", format!("Bearer {token}")),
        ("User-Agent", "codex-cli".to_string()),
        ("Accept", "application/json".to_string()),
    ];
    if let Some(acc) = account {
        headers.push(("ChatGPT-Account-Id", acc));
    }
    let body = get_json(&clients.http, USAGE_URL, &headers).await?;
    parse_usage(&body).ok_or_else(|| FetchError::other(tr("接口返回里没有 rate_limit 数据", "No rate_limit data in response")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_windows_and_plan() {
        let body = json!({
            "plan_type": "plus",
            "rate_limit": {
                "primary_window": {"used_percent": 0.0, "limit_window_seconds": 18000, "reset_at": 1797001418},
                "secondary_window": {"used_percent": 100.0, "limit_window_seconds": 604800, "reset_at": 1797032427}
            }
        });
        let update = parse_usage(&body).expect("应解析出窗口");
        assert_eq!(update.plan.as_deref(), Some("Plus"));
        let Content::Windows { windows } = update.content else { panic!() };
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].key, KEY_FIVE_HOUR);
        assert_eq!(windows[1].key, KEY_WEEKLY);
    }

    /// 2026-12-14 用真实登录请求得到的返回（去掉账户信息）：Pro 系列只有每周一个窗口，
    /// 放在 primary_window，secondary_window 为 null。
    const PROLITE_BODY: &str = r#"{
      "plan_type": "prolite",
      "rate_limit": {
        "allowed": true,
        "limit_reached": false,
        "primary_window": {
          "used_percent": 55,
          "limit_window_seconds": 604800,
          "reset_after_seconds": 463270,
          "reset_at": 1797675382
        },
        "secondary_window": null
      },
      "code_review_rate_limit": null,
      "additional_rate_limits": null,
      "credits": {"has_credits": false, "unlimited": false, "balance": "0"}
    }"#;

    #[test]
    fn pro_plan_is_weekly_only_and_gets_a_readable_name() {
        let body: Value = serde_json::from_str(PROLITE_BODY).unwrap();
        let update = parse_usage(&body).expect("Pro 系列也应解析出窗口");
        assert_eq!(update.plan.as_deref(), Some("Pro Lite"), "不能把内部代码 prolite 原样显示");
        let Content::Windows { windows } = update.content else { panic!() };
        assert_eq!(windows.len(), 1, "Pro 系列没有 5 小时窗口");
        assert_eq!(windows[0].key, KEY_WEEKLY, "按时长归类，不看它在 primary 还是 secondary");
        assert!((windows[0].used_pct - 55.0).abs() < 1e-9);
        assert_eq!(windows[0].resets_at, Some(1_797_675_382));
    }

    #[test]
    fn plan_codes_get_readable_names() {
        // ChatGPT 应用和 codex CLI 共用的 plan_type 枚举，Plus 及以上逐个认
        for (code, name) in [
            ("free", "Free"),
            ("go", "Go"),
            ("plus", "Plus"),
            ("pro", "Pro"),
            ("prolite", "Pro Lite"),
            ("promax", "Pro Max"),
            ("team", "Team"),
            ("business", "Business"),
            ("self_serve_business_prolite", "Business"),
            ("self_serve_business_usage_based", "Business"),
            ("enterprise", "Enterprise"),
            ("enterprise_cbp_automation", "Enterprise"),
            ("enterprise_cbp_usage_based", "Enterprise"),
            ("edu", "Edu"),
            ("edu_plus", "Edu Plus"),
            ("edu_pro", "Edu Pro"),
        ] {
            assert_eq!(plan_name(code).as_deref(), Some(name), "套餐代码 {code}");
        }
        // 大小写、首尾空白不影响
        assert_eq!(plan_name("  ProLite ").as_deref(), Some("Pro Lite"));
        assert_eq!(plan_name("unknown"), None);
        assert_eq!(plan_name(""), None);
    }

    #[test]
    fn unknown_plan_code_stays_short_enough_for_the_cell() {
        // 认不出的代码原样显示，但不能撑出单元格盖住右边一家的名字
        assert_eq!(plan_name("ent26").as_deref(), Some("ent26"));
        let long = plan_name("some_brand_new_plan_code").unwrap();
        assert_eq!(long.chars().count(), PLAN_LABEL_MAX);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn single_window_free_account() {
        let body = json!({
            "rate_limit": {
                "primary_window": {"used_percent": 5.0, "limit_window_seconds": 18000}
            }
        });
        let update = parse_usage(&body).unwrap();
        let Content::Windows { windows } = update.content else { panic!() };
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].key, KEY_FIVE_HOUR);
    }

    #[test]
    fn reset_after_seconds_fallback() {
        let body = json!({
            "rate_limit": {
                "primary_window": {"used_percent": 5.0, "limit_window_seconds": 18000, "reset_after_seconds": 600}
            }
        });
        let update = parse_usage(&body).unwrap();
        let Content::Windows { windows } = update.content else { panic!() };
        let reset = windows[0].resets_at.expect("应由 reset_after_seconds 推出重置时间");
        assert!(reset > crate::model::now());
    }

    #[test]
    fn auth_blob_parsing() {
        let v = json!({"tokens": {"access_token": "tok", "account_id": "acc"}});
        let (t, a) = auth_from_blob(&v).unwrap();
        assert_eq!(t, "tok");
        assert_eq!(a.as_deref(), Some("acc"));
        assert!(auth_from_blob(&json!({"OPENAI_API_KEY": "sk"})).is_none());
    }
}
