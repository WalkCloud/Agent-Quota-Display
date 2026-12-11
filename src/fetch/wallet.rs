//! 按量付费钱包 / 积分包类供应商：硅基流动、OpenRouter、阶跃 StepFun、Novita、小米 MiMo。
//!
//! 都是「填 API Key 就能查」的余额接口；MiMo  additionally 有 Token Plan（tp- 开头的 Key），
//! 按 Key 前缀自动区分：tp- 查积分包窗口，sk- 查余额。

use serde_json::Value;

use super::{get_json, Clients};
use crate::config::Config;
use crate::model::{Balance, Content, FetchError, ProviderUpdate, WindowQuota};
use crate::util::{json_f64, parse_reset_time};

fn bearer(key: &str) -> Vec<(&'static str, String)> {
    vec![("Authorization", format!("Bearer {key}")), ("Accept", "application/json".to_string())]
}

fn balance(amount: f64, currency: &str) -> ProviderUpdate {
    ProviderUpdate { plan: None, content: Content::Balance(Balance { amount, currency: currency.to_string() }) }
}

// ── 硅基流动 SiliconFlow ────────────────────────────────────
// GET https://api.siliconflow.{cn|com}/v1/user/info → data.totalBalance
pub fn parse_siliconflow(body: &Value) -> Option<f64> {
    json_f64(&body["data"]["totalBalance"])
}

pub async fn siliconflow(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let c = &cfg.siliconflow;
    let key = c.api_key.trim();
    if key.is_empty() {
        return Err(FetchError::other(crate::i18n::tr("没有填写硅基流动 API Key（config.toml 的 [siliconflow]）", "No SiliconFlow API key set (config.toml [siliconflow])")));
    }
    let cn = !c.site.eq_ignore_ascii_case("en");
    let host = if cn { "api.siliconflow.cn" } else { "api.siliconflow.com" };
    let body = get_json(&clients.http, &format!("https://{host}/v1/user/info"), &bearer(key)).await?;
    let amount = parse_siliconflow(&body)
        .ok_or_else(|| FetchError::other(crate::i18n::tr("硅基流动返回里没有 totalBalance", "No totalBalance in SiliconFlow response")))?;
    Ok(balance(amount, if cn { "CNY" } else { "USD" }))
}

// ── OpenRouter ─────────────────────────────────────────────
// GET https://openrouter.ai/api/v1/credits → data.total_credits - data.total_usage
pub fn parse_openrouter(body: &Value) -> Option<f64> {
    let data = body.get("data").unwrap_or(body);
    let credits = json_f64(&data["total_credits"])?;
    let usage = json_f64(&data["total_usage"])?;
    let remaining = credits - usage;
    remaining.is_finite().then_some(remaining)
}

pub async fn openrouter(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let key = cfg.openrouter.api_key.trim();
    if key.is_empty() {
        return Err(FetchError::other(crate::i18n::tr("没有填写 OpenRouter API Key（config.toml 的 [openrouter]）", "No OpenRouter API key set (config.toml [openrouter])")));
    }
    let body = get_json(&clients.http, "https://openrouter.ai/api/v1/credits", &bearer(key)).await?;
    let amount = parse_openrouter(&body)
        .ok_or_else(|| FetchError::other(crate::i18n::tr("OpenRouter 返回里没有有效的 credits/usage", "No valid credits/usage in OpenRouter response")))?;
    Ok(balance(amount, "USD"))
}

// ── 阶跃 StepFun ───────────────────────────────────────────
// GET https://api.stepfun.{com|ai}/v1/accounts → balance
pub fn parse_stepfun(body: &Value) -> Option<f64> {
    json_f64(&body["balance"])
}

pub async fn stepfun(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let c = &cfg.stepfun;
    let key = c.api_key.trim();
    if key.is_empty() {
        return Err(FetchError::other(crate::i18n::tr("没有填写阶跃 API Key（config.toml 的 [stepfun]）", "No StepFun API key set (config.toml [stepfun])")));
    }
    let host = if c.site.eq_ignore_ascii_case("en") { "api.stepfun.ai" } else { "api.stepfun.com" };
    let body = get_json(&clients.http, &format!("https://{host}/v1/accounts"), &bearer(key)).await?;
    let amount = parse_stepfun(&body)
        .ok_or_else(|| FetchError::other(crate::i18n::tr("阶跃返回里没有 balance", "No balance in StepFun response")))?;
    Ok(balance(amount, "CNY"))
}

// ── Novita ─────────────────────────────────────────────────
// GET https://api.novita.ai/v3/user/balance → availableBalance（单位 0.0001 USD）
pub fn parse_novita(body: &Value) -> Option<f64> {
    json_f64(&body["availableBalance"]).map(|v| v / 10_000.0).filter(|v| v.is_finite())
}

pub async fn novita(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let key = cfg.novita.api_key.trim();
    if key.is_empty() {
        return Err(FetchError::other(crate::i18n::tr("没有填写 Novita API Key（config.toml 的 [novita]）", "No Novita API key set (config.toml [novita])")));
    }
    let body = get_json(&clients.http, "https://api.novita.ai/v3/user/balance", &bearer(key)).await?;
    let amount = parse_novita(&body)
        .ok_or_else(|| FetchError::other(crate::i18n::tr("Novita 返回里没有 availableBalance", "No availableBalance in Novita response")))?;
    Ok(balance(amount, "USD"))
}

// ── 小米 MiMo ──────────────────────────────────────────────
// 余额：GET https://api.xiaomimimo.com/v1/platform/balance → balance_infos[].total_available - frozen_balance
// Token Plan：GET https://token-plan-cn.xiaomimimo.com/v1/platform/token_plan → quota + period.end_at
pub fn parse_mimo_balance(body: &Value) -> Option<(f64, String)> {
    let info = body.get("balance_infos")?.as_array()?.first()?;
    let total = json_f64(&info["total_available"])?;
    let frozen = json_f64(&info["frozen_balance"]).unwrap_or(0.0);
    let currency = info.get("currency").and_then(|v| v.as_str()).unwrap_or("CNY").to_string();
    Some((total - frozen, currency))
}

pub fn parse_mimo_plan(body: &Value) -> Option<WindowQuota> {
    let quota = body.get("quota")?;
    let total = json_f64(&quota["total_credits"]).filter(|v| v.is_finite() && *v > 0.0)?;
    let used = json_f64(&quota["used_credits"])
        .or_else(|| json_f64(&quota["remaining_credits"]).map(|r| total - r))?;
    let util = (used / total * 100.0).clamp(0.0, 100.0);
    let reset = body.pointer("/period/end_at").and_then(parse_reset_time);
    Some(WindowQuota::new("credits", crate::i18n::tr("积分", "credits"), util, reset))
}

pub async fn mimo(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let key = cfg.mimo.api_key.trim();
    if key.is_empty() {
        return Err(FetchError::other(crate::i18n::tr("没有填写 MiMo API Key（config.toml 的 [mimo]）", "No MiMo API key set (config.toml [mimo])")));
    }
    if key.starts_with("tp-") {
        let body = get_json(&clients.http, "https://token-plan-cn.xiaomimimo.com/v1/platform/token_plan", &bearer(key)).await?;
        let w = parse_mimo_plan(&body)
            .ok_or_else(|| FetchError::other(crate::i18n::tr("MiMo 账号上没有 Token Plan 积分", "No Token Plan credits on this MiMo account")))?;
        return Ok(ProviderUpdate { plan: Some("Token Plan".to_string()), content: Content::Windows { windows: vec![w] } });
    }
    let body = get_json(&clients.http, "https://api.xiaomimimo.com/v1/platform/balance", &bearer(key)).await?;
    let (amount, currency) = parse_mimo_balance(&body)
        .ok_or_else(|| FetchError::other(crate::i18n::tr("MiMo 返回里没有 balance_infos", "No balance_infos in MiMo response")))?;
    Ok(balance(amount, &currency))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn siliconflow_total_balance() {
        let body = json!({"code": 0, "data": {"balance": 1.0, "chargeBalance": 2.0, "totalBalance": 3.5}});
        assert!((parse_siliconflow(&body).unwrap() - 3.5).abs() < 1e-9);
    }

    #[test]
    fn openrouter_credits_minus_usage() {
        let body = json!({"data": {"total_credits": 10.0, "total_usage": 2.5}});
        assert!((parse_openrouter(&body).unwrap() - 7.5).abs() < 1e-9);
        assert!(parse_openrouter(&json!({"data": {}})).is_none());
    }

    #[test]
    fn novita_unit_is_ten_thousandth_usd() {
        let body = json!({"availableBalance": 123_456});
        assert!((parse_novita(&body).unwrap() - 12.3456).abs() < 1e-9);
    }

    #[test]
    fn mimo_balance_subtracts_frozen() {
        let body = json!({"balance_infos": [{"total_available": 100.0, "frozen_balance": 20.0, "currency": "CNY"}]});
        let (amount, currency) = parse_mimo_balance(&body).unwrap();
        assert!((amount - 80.0).abs() < 1e-9);
        assert_eq!(currency, "CNY");
    }

    #[test]
    fn mimo_plan_utilization_and_reset() {
        let body = json!({"quota": {"total_credits": 1000.0, "used_credits": 250.0}, "period": {"end_at": 1798706433984_i64}});
        let w = parse_mimo_plan(&body).unwrap();
        assert!((w.used_pct - 25.0).abs() < 1e-9);
        assert_eq!(w.resets_at, Some(1_798_706_433));
        // 只给 remaining 也能算
        let body2 = json!({"quota": {"total_credits": 1000.0, "remaining_credits": 750.0}});
        assert!((parse_mimo_plan(&body2).unwrap().used_pct - 25.0).abs() < 1e-9);
    }
}
