//! 智谱 GLM Coding Plan（国内 open.bigmodel.cn / 国际 api.z.ai）。
//!
//! 额度接口：GET {站点}/api/monitor/usage/quota/limit
//!   Authorization: <Key>（注意：智谱不加 Bearer 前缀）
//! 返回 data.limits[]：type 为 TOKENS_LIMIT / CREDIT_LIMIT 的条目带
//!   unit: 3 = 5 小时窗口，6 = 周窗口；percentage = 已用%；nextResetTime = 毫秒时间戳。
//! data.level 是套餐档位（glg-4.x / lite / pro / max …）。
//!
//! 按量付费账号没有套餐：接口回 HTTP 200 + {"success":false,"msg":"…不存在coding plan…"}，
//! 此时回退查余额接口 query-customer-account-report。

use serde_json::Value;

use super::{get_json, Clients};
use crate::config::Config;
use crate::model::{
    Balance, Content, FetchError, ProviderUpdate, WindowQuota, KEY_FIVE_HOUR, KEY_WEEKLY,
};
use crate::util::{json_f64, millis_to_iso};

fn quota_base(site: &str) -> &'static str {
    if site.eq_ignore_ascii_case("en") { "https://api.z.ai" } else { "https://open.bigmodel.cn" }
}

fn auth_headers(api_key: &str, team_org: &str, team_proj: &str) -> Vec<(&'static str, String)> {
    let mut headers = vec![
        // 注意：智谱不加 Bearer 前缀
        ("Authorization", api_key.to_string()),
        ("Content-Type", "application/json".to_string()),
        ("Accept-Language", "en-US,en".to_string()),
    ];
    if !team_org.is_empty() {
        headers.push(("bigmodel-organization", team_org.to_string()));
    }
    if !team_proj.is_empty() {
        headers.push(("bigmodel-project", team_proj.to_string()));
    }
    headers
}

/// HTTP 200 + 业务错误「当前用户不存在coding plan」→ 按量付费，应回退查余额。
/// Key 无效（401/403）或网络错误都不是这种情况。
fn body_has_no_plan(body: &Value) -> bool {
    if body.get("success").and_then(|v| v.as_bool()) != Some(false) {
        return false;
    }
    let msg = body.get("msg").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
    let compact: String =
        msg.chars().filter(|c| !c.is_whitespace() && *c != '_' && *c != '-').collect();
    compact.contains("codingplan")
        && ["不存在", "没有", "未开通", "not exist", "not found", "not have", "doesn't have", "no coding plan", "not subscribed"]
            .iter()
            .any(|kw| msg.contains(kw))
}

/// unit 字段 → 窗口：3 = 5 小时，6 = 周；缺失/未知返回 None，由启发式兜底。
fn classify_window(item: &Value) -> Option<&'static str> {
    match item.get("unit").and_then(|v| v.as_i64()) {
        Some(3) => Some(KEY_FIVE_HOUR),
        Some(6) => Some(KEY_WEEKLY),
        _ => None,
    }
}

/// 把 data.limits[] 解析成 (5h 已用%, 周 已用%)。纯函数，测试用。
pub fn parse_limits(data: &Value) -> Option<(Option<f64>, Option<f64>)> {
    let limits = data.get("limits")?.as_array()?;
    // (nextResetTime 秒, percentage, reset ISO)
    let mut five: Option<(Option<i64>, f64, Option<String>)> = None;
    let mut weekly: Option<(Option<i64>, f64, Option<String>)> = None;
    let mut unclassified: Vec<(Option<i64>, f64, Option<String>)> = Vec::new();

    for item in limits {
        let limit_type = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if !limit_type.eq_ignore_ascii_case("TOKENS_LIMIT")
            && !limit_type.eq_ignore_ascii_case("CREDIT_LIMIT")
        {
            continue; // TIME_LIMIT（搜索等工具额度）不进圆环
        }
        let percentage = json_f64(&item["percentage"]).unwrap_or(0.0);
        let reset_ms = item.get("nextResetTime").and_then(|v| v.as_i64());
        let reset_iso = reset_ms.and_then(millis_to_iso);
        let entry = (reset_ms.map(|ms| ms / 1000), percentage, reset_iso);
        match classify_window(item) {
            Some(KEY_FIVE_HOUR) if five.is_none() => five = Some(entry),
            Some(KEY_WEEKLY) if weekly.is_none() => weekly = Some(entry),
            _ => unclassified.push(entry),
        }
    }

    // unit 缺失时的兜底：没有 nextResetTime 的条目优先归 5h（0% 状态下可能没有 reset），
    // 其余按 reset 升序填空位。不能按时间排序代替 unit——周期末尾周窗口可能比 5h 更早重置。
    unclassified.sort_by_key(|(reset, _, _)| (*reset, reset.is_none()));
    let mut fallback = unclassified.into_iter();
    let mut out = (None, None);
    for slot in [&mut five, &mut weekly] {
        if slot.is_none()
            && let Some((_, percentage, _)) = fallback.next() {
                *slot = Some((None, percentage, None));
            }
    }
    if let Some((_, pct, _)) = five {
        out.0 = Some(pct);
    }
    if let Some((_, pct, _)) = weekly {
        out.1 = Some(pct);
    }
    if out.0.is_none() && out.1.is_none() {
        None
    } else {
        Some(out)
    }
}

/// 余额接口解析：data.availableBalance（回退 data.balance）。
pub fn parse_balance(body: &Value, site: &str) -> Option<Balance> {
    let data = body.get("data")?;
    let amount = data
        .get("availableBalance")
        .and_then(crate::util::json_f64)
        .or_else(|| data.get("balance").and_then(crate::util::json_f64))?;
    Some(Balance {
        amount,
        currency: if site.eq_ignore_ascii_case("en") { "USD" } else { "CNY" }.to_string(),
    })
}

fn to_update(five: Option<f64>, weekly: Option<f64>, plan: Option<String>) -> Option<ProviderUpdate> {
    if five.is_none() && weekly.is_none() {
        return None;
    }
    let mut windows = Vec::new();
    if let Some(u) = five {
        windows.push(WindowQuota::new(KEY_FIVE_HOUR, "5h", u, None));
    }
    if let Some(u) = weekly {
        windows.push(WindowQuota::new(KEY_WEEKLY, "周", u, None));
    }
    Some(ProviderUpdate { plan, content: Content::Windows { windows } })
}

pub async fn fetch(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let z = &cfg.zhipu;
    if !z.has_key() {
        return Err(FetchError::other("没有填写智谱 API Key（config.toml 的 [zhipu]）"));
    }
    let key = z.api_key.trim().to_string();
    let base = quota_base(&z.site);
    let headers = auth_headers(&key, z.team_organization.trim(), z.team_project.trim());

    let url = format!("{base}/api/monitor/usage/quota/limit");
    let body = match get_json(&clients.http, &url, &headers).await {
        Ok(b) => b,
        Err(FetchError { msg, backoff: false }) if body_has_no_plan_hint(&msg) => {
            // HTTP 层面的非 2xx 不会是"没有套餐"（那是 200）；走不到这里，保险起见留着
            return Err(FetchError::other(msg));
        }
        Err(e) => return Err(e),
    };

    if body_has_no_plan(&body) {
        // 按量付费账号：改查余额
        let bal_url = format!("{base}/api/biz/account/query-customer-account-report");
        let bal = get_json(&clients.http, &bal_url, &headers).await?;
        return parse_balance(&bal, &z.site)
            .map(|b| ProviderUpdate { plan: None, content: Content::Balance(b) })
            .ok_or_else(|| FetchError::other("余额接口返回里没有 availableBalance"));
    }
    if body.get("success").and_then(|v| v.as_bool()) == Some(false) {
        let msg = body.get("msg").and_then(|v| v.as_str()).unwrap_or("Unknown error");
        return Err(FetchError::other(format!("智谱接口错误：{msg}")));
    }
    let Some(data) = body.get("data") else {
        return Err(FetchError::other("智谱返回里缺少 data 字段"));
    };
    let (five, weekly) =
        parse_limits(data).ok_or_else(|| FetchError::other("智谱返回的 limits 为空"))?;
    let plan = data.get("level").and_then(|v| v.as_str()).map(|s| s.to_string());
    to_update(five, weekly, plan).ok_or_else(|| FetchError::other("智谱返回里没有额度窗口"))
}

/// 从 HTTP 错误消息里粗判"没有套餐"（正常不会命中，见上）。
fn body_has_no_plan_hint(msg: &str) -> bool {
    let low = msg.to_lowercase();
    low.contains("coding plan") && low.contains("不存在")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 2026-12-11 用真实 Key 请求得到的返回（截取额度相关部分）。
    const REAL_BODY: &str = r#"{
      "code": 200, "msg": "Operation successful", "success": true,
      "data": {
        "limits": [
          {"type": "TOKENS_LIMIT", "unit": 3, "number": 5, "percentage": 8, "nextResetTime": 1796999987286},
          {"type": "TOKENS_LIMIT", "unit": 6, "number": 1, "percentage": 95, "nextResetTime": 1797123899984},
          {"type": "TIME_LIMIT", "unit": 5, "number": 1, "usage": 4000, "currentValue": 208, "remaining": 3792, "percentage": 5, "nextResetTime": 1798706433984}
        ],
        "level": "max"
      }
    }"#;

    #[test]
    fn parses_real_response() {
        let body: Value = serde_json::from_str(REAL_BODY).unwrap();
        assert!(!body_has_no_plan(&body));
        let (five, weekly) = parse_limits(body.get("data").unwrap()).expect("应有额度");
        assert!((five.unwrap() - 8.0).abs() < 1e-9, "5h 已用应为 8%");
        assert!((weekly.unwrap() - 95.0).abs() < 1e-9, "周已用应为 95%");
    }

    #[test]
    fn no_plan_is_detected() {
        let body = json!({"code": 500, "msg": "当前用户不存在coding plan", "success": false});
        assert!(body_has_no_plan(&body));
        let body2 = json!({"code": 500, "msg": "no coding plan for user", "success": false});
        assert!(body_has_no_plan(&body2));
        // Key 无效不算"没有套餐"
        let body3 = json!({"code": 401, "msg": "invalid api key", "success": false});
        assert!(!body_has_no_plan(&body3));
    }

    #[test]
    fn unit_missing_fallback_prefers_no_reset_as_five_hour() {
        let data = json!({"limits": [
            {"type": "TOKENS_LIMIT", "percentage": 30, "nextResetTime": 1000},
            {"type": "TOKENS_LIMIT", "percentage": 70}
        ]});
        let (five, weekly) = parse_limits(&data).unwrap();
        assert!((five.unwrap() - 70.0).abs() < 1e-9, "无 reset 的条目优先归 5h");
        assert!((weekly.unwrap() - 30.0).abs() < 1e-9);
    }

    #[test]
    fn credit_limit_counts_too() {
        let data = json!({"limits": [
            {"type": "credit_limit", "unit": 3, "percentage": 12},
            {"type": "CREDIT_LIMIT", "unit": 6, "percentage": 40}
        ]});
        let (five, weekly) = parse_limits(&data).unwrap();
        assert!((five.unwrap() - 12.0).abs() < 1e-9);
        assert!((weekly.unwrap() - 40.0).abs() < 1e-9);
    }

    #[test]
    fn balance_parse() {
        let body = json!({"success": true, "data": {"availableBalance": 120.55}});
        let b = parse_balance(&body, "cn").unwrap();
        assert!((b.amount - 120.55).abs() < 1e-9);
        assert_eq!(b.currency, "CNY");
    }
}
