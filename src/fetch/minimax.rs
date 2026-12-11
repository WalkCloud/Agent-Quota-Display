//! MiniMax Coding Plan：
//! GET {api.minimaxi.com（国内）| api.minimax.io（国际）}/v1/api/openplatform/coding_plan/remains
//! 返回的是**剩余**百分比（要取反成已用）；model_remains 里只看 model_name == "general"。
//! current_weekly_status：1 = 计量中，2 = 已用尽（照常显示），3 = 该套餐无周限额（跳过）。

use crate::i18n::tr;
use serde_json::Value;

use super::{get_json, Clients};
use crate::config::Config;
use crate::model::{Content, FetchError, ProviderUpdate, WindowQuota, KEY_FIVE_HOUR, KEY_WEEKLY};
use crate::util::parse_reset_time;

fn host(site: &str) -> &'static str {
    if site.eq_ignore_ascii_case("en") { "api.minimax.io" } else { "api.minimaxi.com" }
}

/// (5h 已用%, 周 已用%)。纯函数，测试用。
pub fn parse_remains(body: &Value) -> Option<(Option<f64>, Option<f64>)> {
    let code = body.pointer("/base_resp/status_code").and_then(crate::util::json_f64);
    if let Some(c) = code
        && c != 0.0 {
            return None; // 业务错误，由 fetch 层报错信息
        }
    let remains = body.get("model_remains")?.as_array()?;
    let item = remains
        .iter()
        .find(|i| i.get("model_name").and_then(|v| v.as_str()) == Some("general"))?;

    let five = item
        .get("current_interval_remaining_percent")
        .and_then(crate::util::json_f64)
        .map(|r| (100.0 - r).clamp(0.0, 100.0));

    // 3 = 套餐没有周限额（剩余恒为 100），跳过
    let status = item.get("current_weekly_status").and_then(|v| v.as_i64());
    let weekly = if status == Some(1) || status == Some(2) {
        item.get("current_weekly_remaining_percent")
            .and_then(crate::util::json_f64)
            .map(|r| (100.0 - r).clamp(0.0, 100.0))
    } else if status.is_none() {
        // 老返回没有 status 字段：有剩余百分比就显示
        item.get("current_weekly_remaining_percent")
            .and_then(crate::util::json_f64)
            .map(|r| (100.0 - r).clamp(0.0, 100.0))
    } else {
        None
    };

    if five.is_none() && weekly.is_none() {
        None
    } else {
        Some((five, weekly))
    }
}

pub fn resets(body: &Value) -> (Option<i64>, Option<i64>) {
    let item = body
        .get("model_remains")
        .and_then(|v| v.as_array())
        .and_then(|a| a.iter().find(|i| i.get("model_name").and_then(|v| v.as_str()) == Some("general")));
    match item {
        Some(i) => (
            i.get("end_time").and_then(parse_reset_time),
            i.get("weekly_end_time").and_then(parse_reset_time),
        ),
        None => (None, None),
    }
}

fn to_update(five: Option<f64>, weekly: Option<f64>, r5: Option<i64>, rw: Option<i64>) -> Option<ProviderUpdate> {
    if five.is_none() && weekly.is_none() {
        return None;
    }
    let mut windows = Vec::new();
    if let Some(u) = five {
        windows.push(WindowQuota::new(KEY_FIVE_HOUR, "5h", u, r5));
    }
    if let Some(u) = weekly {
        windows.push(WindowQuota::new(KEY_WEEKLY, "周", u, rw));
    }
    Some(ProviderUpdate { plan: None, content: Content::Windows { windows } })
}

pub async fn fetch(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let m = &cfg.minimax;
    if !m.has_key() {
        return Err(FetchError::other(tr("没有填写 MiniMax API Key（config.toml 的 [minimax]）", "No MiniMax API key set (config.toml [minimax])")));
    }
    let url = format!("https://{}/v1/api/openplatform/coding_plan/remains", host(&m.site));
    let body = get_json(
        &clients.http,
        &url,
        &[
            ("Authorization", format!("Bearer {}", m.api_key.trim())),
            ("Content-Type", "application/json".to_string()),
        ],
    )
    .await?;
    if let Some(msg) = body.pointer("/base_resp/status_msg").and_then(|v| v.as_str()) {
        let code = body.pointer("/base_resp/status_code").and_then(crate::util::json_f64);
        if code.map(|c| c != 0.0).unwrap_or(false) {
            return Err(FetchError::other(format!("{}{msg}", tr("MiniMax 接口错误：", "MiniMax API error: "))));
        }
    }
    let (five, weekly) = parse_remains(&body)
        .ok_or_else(|| FetchError::other(tr("返回里没有 model_remains[general] 额度", "No model_remains[general] quota in response")))?;
    let (r5, rw) = resets(&body);
    to_update(five, weekly, r5, rw)
        .ok_or_else(|| FetchError::other(tr("返回里没有额度窗口", "No quota window in response")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn inverts_remaining_percent() {
        let body = json!({
            "base_resp": {"status_code": 0, "status_msg": "success"},
            "model_remains": [{
                "model_name": "general",
                "current_interval_remaining_percent": 40.0, "end_time": 1797000000000i64,
                "current_weekly_remaining_percent": 75.0, "current_weekly_status": 1, "weekly_end_time": 1797600000000i64
            }]
        });
        let (f, w) = parse_remains(&body).unwrap();
        assert!((f.unwrap() - 60.0).abs() < 1e-9);
        assert!((w.unwrap() - 25.0).abs() < 1e-9);
        let (r5, rw) = resets(&body);
        assert_eq!(r5, Some(1797000000));
        assert_eq!(rw, Some(1797600000));
    }

    #[test]
    fn weekly_status_three_means_no_weekly_limit() {
        let body = json!({
            "model_remains": [{
                "model_name": "general",
                "current_interval_remaining_percent": 10.0,
                "current_weekly_remaining_percent": 100.0, "current_weekly_status": 3
            }]
        });
        let (f, w) = parse_remains(&body).unwrap();
        assert!((f.unwrap() - 90.0).abs() < 1e-9);
        assert!(w.is_none(), "status 3 = 无周限额，不应显示");
    }

    #[test]
    fn exhausted_weekly_still_shown() {
        let body = json!({
            "model_remains": [{
                "model_name": "general",
                "current_interval_remaining_percent": 100.0,
                "current_weekly_remaining_percent": 0.0, "current_weekly_status": 2
            }]
        });
        let (f, w) = parse_remains(&body).unwrap();
        assert!((f.unwrap() - 0.0).abs() < 1e-9);
        assert!((w.unwrap() - 100.0).abs() < 1e-9);
    }

    #[test]
    fn skips_video_model_only() {
        let body = json!({"model_remains": [{"model_name": "video", "current_interval_remaining_percent": 0.0}]});
        assert!(parse_remains(&body).is_none());
    }
}
