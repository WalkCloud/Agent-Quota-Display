//! Grok Build（xAI）：读取 Grok CLI 的登录令牌，查询套餐的额度周期。
//!
//! 凭证：`GROK_AUTH_PATH` 指定的文件，或 `GROK_HOME`（默认 `~/.grok`）下的 `auth.json`。
//! 它是一张「登录作用域 → 登录信息」的表，取第一个带 `key` 的条目：
//! `key` 是会话令牌，`expires_at` 是它的过期时间。
//!
//! 额度接口（Grok CLI 的 /usage 用的就是它）：
//!   GET https://cli-chat-proxy.grok.com/v1/billing?format=credits
//!   Authorization: Bearer <会话令牌>
//! 返回 `config.currentPeriod`（type 为 USAGE_PERIOD_TYPE_WEEKLY / _MONTHLY，带 start / end）、
//! `config.creditUsagePercent`（已用百分比；这个周期还没用过时整个字段省略），
//! 以及可选的 `subscriptionTier`（套餐名，如 "SuperGrok Lite"）。只有一个周期窗口，没有 5 小时窗口。
//!
//! 只读令牌，不刷新：令牌只有 6 小时，每次刷新还会轮换 refresh token，
//! 自己续期却不写回 auth.json 会让 Grok CLI 自己的登录失效。
//! 过期后保留上次的数据，提示打开一次 grok（CLI 会自己续期）。

use crate::i18n::tr;
use serde_json::Value;
use std::path::PathBuf;

use super::{get_json, Clients};
use crate::config::Config;
use crate::model::{Content, FetchError, ProviderUpdate, WindowQuota, KEY_MONTHLY, KEY_WEEKLY};
use crate::util::{json_f64, parse_reset_time};

const BILLING_URL: &str = "https://cli-chat-proxy.grok.com/v1/billing?format=credits";

/// 过期时间之后再宽限这么多秒：本机时钟和服务器差几十秒时，不至于白白报过期。
const EXPIRY_GRACE_SECS: i64 = 60;

/// auth.json 里读到的登录。
struct GrokAuth {
    token: String,
    /// 令牌过期时间（Unix 秒）。文件里没写或格式认不出就是 `None`，交给服务器判断。
    expires_at: Option<i64>,
}

fn auth_path() -> PathBuf {
    if let Some(path) = std::env::var("GROK_AUTH_PATH").ok().filter(|p| !p.trim().is_empty()) {
        return PathBuf::from(path);
    }
    let home = std::env::var("GROK_HOME").map(PathBuf::from).unwrap_or_else(|_| {
        dirs::home_dir().map(|h| h.join(".grok")).unwrap_or_default()
    });
    home.join("auth.json")
}

/// auth.json 的内容 → 登录。纯函数，测试用。
fn auth_from_json(text: &str) -> Option<GrokAuth> {
    let v: Value = serde_json::from_str(text).ok()?;
    for entry in v.as_object()?.values() {
        let Some(token) = entry.get("key").and_then(|k| k.as_str()) else { continue };
        if token.trim().is_empty() {
            continue;
        }
        let expires_at = entry.get("expires_at").and_then(parse_reset_time);
        return Some(GrokAuth { token: token.trim().to_string(), expires_at });
    }
    None
}

/// 周期类型 → 窗口。type 认不出（或缺失）时按周期长短判断：20 天以上算月，其余算周。
fn period_kind(kind: Option<&str>, start: Option<i64>, end: Option<i64>) -> (&'static str, &'static str) {
    let kind = kind.unwrap_or("").trim().to_ascii_uppercase();
    if kind.ends_with("WEEKLY") {
        return (KEY_WEEKLY, "周");
    }
    if kind.ends_with("MONTHLY") {
        return (KEY_MONTHLY, "月");
    }
    match (start, end) {
        (Some(a), Some(b)) if b - a >= 20 * 86400 => (KEY_MONTHLY, "月"),
        _ => (KEY_WEEKLY, "周"),
    }
}

/// 套餐名去掉 "SuperGrok" 前缀（"SuperGrok Lite" → "Lite"）：单元格右边放不下全名。
pub fn compact_tier(tier: &str) -> String {
    let trimmed = tier.trim();
    let prefixed = trimmed.get(..9).is_some_and(|head| head.eq_ignore_ascii_case("SuperGrok"));
    match trimmed.get(9..).filter(|rest| prefixed && !rest.trim().is_empty()) {
        Some(rest) => rest.trim().to_string(),
        None => trimmed.to_string(),
    }
}

/// 把 billing 接口的返回解析成唯一的额度窗口。纯函数，测试用。
pub fn parse_billing(body: &Value) -> Option<ProviderUpdate> {
    let config = body.get("config")?;
    let period = config.get("currentPeriod");
    let start = period.and_then(|p| p.get("start")).and_then(parse_reset_time);
    let end = period
        .and_then(|p| p.get("end"))
        .and_then(parse_reset_time)
        .or_else(|| config.get("billingPeriodEnd").and_then(parse_reset_time));
    let kind = period.and_then(|p| p.get("type")).and_then(|t| t.as_str());
    let (key, label) = period_kind(kind, start, end);
    // 没有这个字段 = 这个周期还没用过
    let used = json_f64(&config["creditUsagePercent"]).filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0);
    let plan = body.get("subscriptionTier").and_then(|t| t.as_str()).map(compact_tier);
    let windows = vec![WindowQuota::new(key, label, used, end)];
    Some(ProviderUpdate { plan, content: Content::Windows { windows } })
}

pub async fn fetch(_cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let auth = std::fs::read_to_string(auth_path()).ok().and_then(|text| auth_from_json(&text));
    let Some(auth) = auth else {
        return Err(FetchError::other(tr(
            "未检测到 Grok 登录（~/.grok/auth.json 里没有会话令牌）。在终端运行 grok login 登录即可",
            "No Grok login found (no session token in ~/.grok/auth.json). Run `grok login` in a terminal.",
        )));
    };
    // 过期了就不发请求：服务器只会回 401，不如直接告诉用户怎么办
    if auth.expires_at.is_some_and(|t| crate::model::now() > t + EXPIRY_GRACE_SECS) {
        return Err(FetchError::auth(tr(
            "Grok 登录令牌已过期（Grok 的令牌只有几小时有效）。在终端运行一次 grok 就会自动续期",
            "The Grok session token has expired (Grok issues short-lived tokens). Open the Grok CLI once to renew it.",
        )));
    }
    let body = match get_json(
        &clients.http,
        BILLING_URL,
        &[
            ("Authorization", format!("Bearer {}", auth.token)),
            ("Accept", "application/json".to_string()),
        ],
    )
    .await
    {
        Ok(body) => body,
        // 令牌被拒（登录已撤销，或本地的过期时间不准）：说清楚该怎么办，不把服务器的原始报错甩给用户
        Err(e) if e.msg.starts_with("HTTP 401") || e.msg.starts_with("HTTP 403") => {
            return Err(FetchError::auth(tr(
                "Grok 不接受当前的登录令牌。在终端运行 grok login 重新登录",
                "Grok rejected the session token. Run `grok login` in a terminal to sign in again.",
            )));
        }
        Err(e) => return Err(e),
    };
    parse_billing(&body).ok_or_else(|| FetchError::other(tr("接口返回里没有额度数据", "No quota data in response")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 2026-12-14 用真实登录请求得到的返回：这个周期还没用过，所以没有 creditUsagePercent，
    /// 这次也没带 subscriptionTier。
    const REAL_BODY: &str = r#"{
      "config": {
        "currentPeriod": {
          "type": "USAGE_PERIOD_TYPE_WEEKLY",
          "start": "2026-12-10T23:49:37.592+00:00",
          "end": "2026-12-17T23:49:37.592+00:00"
        },
        "isUnifiedBillingUser": true,
        "prepaidBalance": {"val": 0},
        "topUpMethod": "TOP_UP_METHOD_SAVED_PAYMENT_METHOD",
        "additionalUsageLimit": {"state": "STATE_NONE", "spent": {"val": 0}, "resetsAt": "2027-01-01T00:00:00+00:00"},
        "billingPeriodStart": "2026-12-10T23:49:37.592+00:00",
        "billingPeriodEnd": "2026-12-17T23:49:37.592+00:00"
      }
    }"#;

    #[test]
    fn unused_period_is_a_full_week() {
        let body: Value = serde_json::from_str(REAL_BODY).unwrap();
        let update = parse_billing(&body).expect("应解析出周期窗口");
        assert!(update.plan.is_none(), "没带 subscriptionTier 就没有档位");
        let Content::Windows { windows } = update.content else { panic!("应是窗口") };
        assert_eq!(windows.len(), 1, "Grok 只有一个周期窗口");
        assert_eq!(windows[0].key, KEY_WEEKLY);
        assert_eq!(windows[0].label, "周");
        assert!((windows[0].used_pct - 0.0).abs() < 1e-9, "没用过 = 满额");
        // 周期结束时间带小数秒和 +00:00 时区，界面靠它显示"几点刷新"
        assert_eq!(windows[0].resets_at, Some(1_797_551_377));
    }

    #[test]
    fn used_percent_and_tier() {
        // 用过之后的形状（字段名来自 Grok CLI 的日志）；套餐名去掉 SuperGrok 前缀才放得进单元格
        let body = json!({
            "config": {
                "currentPeriod": {"type": "USAGE_PERIOD_TYPE_WEEKLY", "start": "2026-12-10T23:49:37.592+00:00", "end": "2026-12-17T23:49:37.592+00:00"},
                "creditUsagePercent": 37.5
            },
            "onDemandEnabled": null,
            "subscriptionTier": "SuperGrok Lite"
        });
        let update = parse_billing(&body).unwrap();
        assert_eq!(update.plan.as_deref(), Some("Lite"));
        let Content::Windows { windows } = update.content else { panic!() };
        assert!((windows[0].used_pct - 37.5).abs() < 1e-9);
    }

    #[test]
    fn monthly_period_and_reset_fallback() {
        let body = json!({"config": {
            "currentPeriod": {"type": "USAGE_PERIOD_TYPE_MONTHLY"},
            "creditUsagePercent": 12,
            "billingPeriodEnd": "2027-01-01T00:00:00+00:00"
        }});
        let update = parse_billing(&body).unwrap();
        let Content::Windows { windows } = update.content else { panic!() };
        assert_eq!(windows[0].key, KEY_MONTHLY);
        assert_eq!(windows[0].label, "月");
        assert_eq!(windows[0].resets_at, Some(1_798_761_600), "周期里没有 end 时用 billingPeriodEnd");
    }

    #[test]
    fn unknown_period_type_falls_back_to_its_length() {
        let day = 86400;
        let month = json!({"config": {"currentPeriod": {"start": 1_790_000_000_i64, "end": 1_790_000_000 + 30 * day}}});
        let week = json!({"config": {"currentPeriod": {"type": "USAGE_PERIOD_TYPE_UNLISTED", "start": 1_790_000_000_i64, "end": 1_790_000_000 + 7 * day}}});
        assert_eq!(period_kind(None, Some(1_790_000_000), Some(1_790_000_000 + 30 * day)).0, KEY_MONTHLY);
        let Content::Windows { windows } = parse_billing(&month).unwrap().content else { panic!() };
        assert_eq!(windows[0].key, KEY_MONTHLY);
        let Content::Windows { windows } = parse_billing(&week).unwrap().content else { panic!() };
        assert_eq!(windows[0].key, KEY_WEEKLY);
    }

    #[test]
    fn no_config_is_no_data() {
        assert!(parse_billing(&json!({})).is_none());
        assert!(parse_billing(&json!({"error": "Invalid or expired credentials"})).is_none());
        // 有 config 但没有周期：仍然算一个满额的周窗口，不报错
        let Content::Windows { windows } = parse_billing(&json!({"config": {}})).unwrap().content else { panic!() };
        assert_eq!(windows[0].key, KEY_WEEKLY);
        assert!(windows[0].resets_at.is_none());
    }

    #[test]
    fn auth_file_parsing() {
        let text = r#"{
          "https://auth.x.ai::client-a": {"key": "", "auth_mode": "oidc"},
          "https://auth.x.ai::client-b": {"key": "tok-b", "auth_mode": "oidc", "refresh_token": "rt",
                                          "expires_at": "2026-12-13T14:48:14.928585Z"}
        }"#;
        let auth = auth_from_json(text).expect("应取到第一个带 key 的条目");
        assert_eq!(auth.token, "tok-b");
        assert_eq!(auth.expires_at, Some(1_797_173_294));
        // 没写过期时间也能用，交给服务器判断
        let auth = auth_from_json(r#"{"s": {"key": "tok"}}"#).unwrap();
        assert_eq!(auth.expires_at, None);
        assert!(auth_from_json(r#"{"s": {"auth_mode": "oidc"}}"#).is_none(), "没有 key 不算登录");
        assert!(auth_from_json("not json").is_none());
        assert!(auth_from_json("[]").is_none());
    }

    #[test]
    fn tier_names_fit_the_cell() {
        assert_eq!(compact_tier("SuperGrok Lite"), "Lite");
        assert_eq!(compact_tier("  SuperGrok Heavy Plan "), "Heavy Plan");
        assert_eq!(compact_tier("supergrok"), "supergrok", "只有前缀时保持原样");
        assert_eq!(compact_tier("SuperGrok"), "SuperGrok");
        assert_eq!(compact_tier("Team"), "Team");
        assert_eq!(compact_tier(""), "");
    }
}
