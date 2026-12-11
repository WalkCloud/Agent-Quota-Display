//! Kimi For Coding（月之暗面）：GET {api.kimi.com | api.kimi.ai}/coding/v1/usages
//! 兼容两代返回：
//! - 旧：limits[].detail.{limit, remaining, resetTime} → 5h；usage.{…} → 周
//! - 新：usages.{limit_5h, limit_7d, limit_month_total, limit_month_code}.{used_ratio, reset_time}

use crate::i18n::tr;
use serde_json::Value;

use super::{get_json, Clients};
use crate::config::Config;
use crate::model::{
    Content, FetchError, ProviderUpdate, WindowQuota, KEY_FIVE_HOUR, KEY_MONTHLY, KEY_WEEKLY,
};
use crate::util::{json_f64, parse_reset_time};

fn base(site: &str) -> &'static str {
    if site.eq_ignore_ascii_case("en") { "https://api.kimi.ai/coding/v1" } else { "https://api.kimi.com/coding/v1" }
}

/// (5h, 周, 月总额, 月编程) 的已用百分比。纯函数，测试用。
pub fn parse_usages(body: &Value) -> (Option<f64>, Option<f64>, Option<f64>, Option<f64>) {
    let mut five = None;
    let mut weekly = None;
    let mut month_total = None;
    let mut month_code = None;

    // 旧格式
    if let Some(limits) = body.get("limits").and_then(|v| v.as_array()) {
        for l in limits {
            let Some(detail) = l.get("detail") else { continue };
            let limit = json_f64(&detail["limit"]).unwrap_or(0.0);
            let remaining = json_f64(&detail["remaining"]).unwrap_or(0.0);
            if limit <= 0.0 {
                continue;
            }
            let used = ((limit - remaining).max(0.0) / limit * 100.0).clamp(0.0, 100.0);
            if five.is_none() {
                five = Some(used);
            }
        }
    }
    if let Some(usage) = body.get("usage") {
        let limit = json_f64(&usage["limit"]).unwrap_or(0.0);
        let remaining = json_f64(&usage["remaining"]).unwrap_or(0.0);
        if limit > 0.0 {
            weekly = Some(((limit - remaining).max(0.0) / limit * 100.0).clamp(0.0, 100.0));
        }
    }

    // 新格式：只填旧格式没有给出的档
    if let Some(usages) = body.get("usages").and_then(|v| v.as_object()) {
        for (field, slot) in [
            ("limit_5h", &mut five),
            ("limit_7d", &mut weekly),
            ("limit_month_total", &mut month_total),
            ("limit_month_code", &mut month_code),
        ] {
            if slot.is_some() {
                continue;
            }
            let Some(entry) = usages.get(field) else { continue };
            let Some(ratio) = json_f64(&entry["used_ratio"]) else { continue };
            if !ratio.is_finite() || ratio < 0.0 {
                continue;
            }
            *slot = Some((ratio * 100.0).clamp(0.0, 100.0));
        }
    }
    (five, weekly, month_total, month_code)
}

fn to_update(f: Option<f64>, w: Option<f64>, mt: Option<f64>, mc: Option<f64>, body: &Value) -> Option<ProviderUpdate> {
    if f.is_none() && w.is_none() && mt.is_none() && mc.is_none() {
        return None;
    }
    let reset_of = |field: &str| {
        body.pointer(&format!("/usages/{field}")).and_then(|e| e.get("reset_time")).and_then(parse_reset_time)
    };
    let mut windows = Vec::new();
    if let Some(u) = f {
        windows.push(WindowQuota::new(KEY_FIVE_HOUR, "5h", u, reset_of("limit_5h")));
    }
    if let Some(u) = w {
        windows.push(WindowQuota::new(KEY_WEEKLY, "周", u, reset_of("limit_7d")));
    }
    if let Some(u) = mt {
        windows.push(WindowQuota::new(KEY_MONTHLY, "月总额", u, reset_of("limit_month_total")));
    }
    if let Some(u) = mc {
        windows.push(WindowQuota::new("month_code", "月编程", u, reset_of("limit_month_code")));
    }
    Some(ProviderUpdate { plan: None, content: Content::Windows { windows } })
}

pub async fn fetch(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let k = &cfg.kimi;
    if !k.has_key() {
        return Err(FetchError::other(tr("没有填写 Kimi API Key（config.toml 的 [kimi]）", "No Kimi API key set (config.toml [kimi])")));
    }
    let url = format!("{}/usages", base(&k.site));
    let body = get_json(
        &clients.http,
        &url,
        &[
            ("Authorization", format!("Bearer {}", k.api_key.trim())),
            ("Accept", "application/json".to_string()),
        ],
    )
    .await?;
    let (f, w, mt, mc) = parse_usages(&body);
    to_update(f, w, mt, mc, &body)
        .ok_or_else(|| FetchError::other(tr("接口返回里没有额度数据", "No quota data in response")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_limits_and_usage() {
        let body = json!({
            "limits": [{"detail": {"limit": 100, "remaining": 40, "resetTime": 1797000000}}],
            "usage": {"limit": 1000, "remaining": 250}
        });
        let (f, w, mt, mc) = parse_usages(&body);
        assert!((f.unwrap() - 60.0).abs() < 1e-9);
        assert!((w.unwrap() - 75.0).abs() < 1e-9);
        assert!(mt.is_none() && mc.is_none());
    }

    #[test]
    fn new_ratio_fields_fill_missing() {
        let body = json!({
            "limits": [{"detail": {"limit": 100, "remaining": 40}}],
            "usages": {
                "limit_5h": {"used_ratio": 0.1, "reset_time": 1797000000},
                "limit_7d": {"used_ratio": 0.8, "reset_time": 1797600000},
                "limit_month_total": {"used_ratio": 0.5},
                "limit_month_code": {"used_ratio": 0.3}
            }
        });
        let (f, w, mt, mc) = parse_usages(&body);
        // 旧格式已给出 5h → 不被新格式覆盖
        assert!((f.unwrap() - 60.0).abs() < 1e-9);
        assert!((w.unwrap() - 80.0).abs() < 1e-9);
        assert!((mt.unwrap() - 50.0).abs() < 1e-9);
        assert!((mc.unwrap() - 30.0).abs() < 1e-9);
    }

    #[test]
    fn negative_ratio_rejected() {
        let body = json!({"usages": {"limit_5h": {"used_ratio": -0.5}}});
        let (f, _, _, _) = parse_usages(&body);
        assert!(f.is_none());
    }

    #[test]
    fn new_only_body() {
        let body = json!({"usages": {"limit_5h": {"used_ratio": 0.25, "reset_time": "2026-12-12T00:00:00Z"}}});
        let update = to_update(parse_usages(&body).0, parse_usages(&body).1, parse_usages(&body).2, parse_usages(&body).3, &body);
        let Content::Windows { windows } = update.unwrap().content else { panic!() };
        assert_eq!(windows.len(), 1);
        assert!(windows[0].resets_at.is_some());
    }
}
