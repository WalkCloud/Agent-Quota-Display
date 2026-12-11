//! Mistral（La Plateforme / Vibe）预算套餐：纯 API Key 可查。
//!
//! GET https://api.mistral.ai/v1/billing/budget → { vibe_budget, api_budget }，
//! 每档 { usage_percentage(已用 0–100), initial_budget, currency, reset_at(RFC3339) }。
//! 两档都没有 5h/周语义，作为额外窗口进悬停明细，圆环整圈画第一档。

use serde_json::Value;

use super::{get_json, Clients};
use crate::config::Config;
use crate::model::{Content, FetchError, ProviderUpdate, WindowQuota};
use crate::util::{json_f64, parse_iso_to_epoch};

const URL: &str = "https://api.mistral.ai/v1/billing/budget";

fn window(key: &str, label: &str, v: &Value) -> Option<WindowQuota> {
    let used = json_f64(&v["usage_percentage"]).filter(|x| x.is_finite())?;
    let reset = v.get("reset_at").and_then(|x| x.as_str()).and_then(parse_iso_to_epoch);
    Some(WindowQuota::new(key, label, used.clamp(0.0, 100.0), reset))
}

/// 解析 billing/budget（纯函数，测试用）。
pub fn parse_budget(body: &Value) -> Vec<WindowQuota> {
    let mut out = Vec::new();
    if let Some(w) = window("vibe", "Vibe", &body["vibe_budget"]) {
        out.push(w);
    }
    if let Some(w) = window("api", "API", &body["api_budget"]) {
        out.push(w);
    }
    out
}

pub async fn fetch(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let key = cfg.mistral.api_key.trim();
    if key.is_empty() {
        return Err(FetchError::other(crate::i18n::tr(
            "没有填写 Mistral API Key（config.toml 的 [mistral]）",
            "No Mistral API key set (config.toml [mistral])",
        )));
    }
    let headers = vec![
        ("Authorization", format!("Bearer {key}")),
        ("Accept", "application/json".to_string()),
    ];
    let body = get_json(&clients.http, URL, &headers).await?;
    let windows = parse_budget(&body);
    if windows.is_empty() {
        return Err(FetchError::other(crate::i18n::tr(
            "Mistral 返回里没有预算档（vibe_budget / api_budget）",
            "No budget tiers (vibe_budget / api_budget) in Mistral response",
        )));
    }
    Ok(ProviderUpdate { plan: None, content: Content::Windows { windows } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_both_budgets_with_reset() {
        let body = json!({
            "vibe_budget": {"usage_percentage": 40.0, "initial_budget": 300.0, "currency": "EUR", "reset_at": "2026-11-01T00:00:00Z"},
            "api_budget": {"usage_percentage": 10.0, "initial_budget": 50.0, "currency": "EUR", "reset_at": "2026-11-01T00:00:00Z"}
        });
        let ws = parse_budget(&body);
        assert_eq!(ws.len(), 2);
        assert_eq!(ws[0].key, "vibe");
        assert!((ws[0].used_pct - 40.0).abs() < 1e-9);
        assert_eq!(ws[0].resets_at, parse_iso_to_epoch("2026-11-01T00:00:00Z"));
        assert_eq!(ws[1].key, "api");
    }

    #[test]
    fn missing_budgets_yield_empty() {
        assert!(parse_budget(&json!({})).is_empty());
    }
}
