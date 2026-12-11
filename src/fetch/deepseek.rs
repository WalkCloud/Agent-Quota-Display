//! DeepSeek（按量付费）：GET https://api.deepseek.com/user/balance，查钱包余额。

use crate::i18n::tr;
use super::{get_json, Clients};
use crate::config::Config;
use crate::model::{Balance, Content, FetchError, ProviderUpdate};
use crate::util::json_f64;

pub fn parse_balance(body: &serde_json::Value) -> Option<Balance> {
    let infos = body.get("balance_infos")?.as_array()?;
    // 多币种时取第一个有余额的（通常只有 CNY 或 CNY+USD）
    for info in infos {
        let Some(total) = info.get("total_balance").and_then(json_f64) else { continue };
        let currency = info.get("currency").and_then(|v| v.as_str()).unwrap_or("CNY");
        if total != 0.0 {
            return Some(Balance { amount: total, currency: currency.to_string() });
        }
    }
    // 全是 0 也显示出来（余额为 0 本身是有效信息）
    infos.first().and_then(|info| {
        let amount = info.get("total_balance").and_then(json_f64)?;
        let currency = info.get("currency").and_then(|v| v.as_str()).unwrap_or("CNY");
        Some(Balance { amount, currency: currency.to_string() })
    })
}

pub async fn fetch(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let d = &cfg.deepseek;
    if !d.has_key() {
        return Err(FetchError::other(tr("没有填写 DeepSeek API Key（config.toml 的 [deepseek]）", "No DeepSeek API key set (config.toml [deepseek])")));
    }
    let body = get_json(
        &clients.http,
        "https://api.deepseek.com/user/balance",
        &[
            ("Authorization", format!("Bearer {}", d.api_key.trim())),
            ("Accept", "application/json".to_string()),
        ],
    )
    .await?;
    parse_balance(&body)
        .map(|b| ProviderUpdate { plan: None, content: Content::Balance(b) })
        .ok_or_else(|| FetchError::other(tr("余额接口返回里没有 balance_infos", "No balance_infos in balance response")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_cny_wallet() {
        let body = json!({
            "is_available": true,
            "balance_infos": [{"currency": "CNY", "total_balance": "110.50", "granted_balance": "10.00", "topped_up_balance": "100.50"}]
        });
        let b = parse_balance(&body).unwrap();
        assert!((b.amount - 110.50).abs() < 1e-9);
        assert_eq!(b.currency, "CNY");
    }

    #[test]
    fn skips_empty_wallet_when_another_has_funds() {
        let body = json!({
            "balance_infos": [
                {"currency": "USD", "total_balance": "0.00"},
                {"currency": "CNY", "total_balance": "88.00"}
            ]
        });
        let b = parse_balance(&body).unwrap();
        assert_eq!(b.currency, "CNY");
    }

    #[test]
    fn zero_balance_is_still_shown() {
        let body = json!({"balance_infos": [{"currency": "CNY", "total_balance": "0.00"}]});
        let b = parse_balance(&body).unwrap();
        assert!((b.amount - 0.0).abs() < 1e-9);
    }
}
