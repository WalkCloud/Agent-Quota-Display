//! 火山方舟 Coding Plan / Agent Plan：
//! POST https://open.volcengineapi.com/?Action=GetAFPUsage&Region=…&Version=2024-01-01
//! （Agent Plan 查不到额度时改查 Action=GetCodingPlanUsage）
//!
//! 注意：这里用的是火山引擎**控制台 API 访问密钥（AK/SK）**，不是推理 API Key。
//! 签名是火山 SigV4 变体（与 AWS 的三点差异：算法串不带 AWS4 前缀、scope 以 /request
//! 结尾、kDate = HMAC(SK, date) 不带前缀）。

use crate::i18n::tr;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{Clients};
use crate::config::Config;
use crate::model::{
    Content, FetchError, ProviderUpdate, WindowQuota, KEY_FIVE_HOUR, KEY_MONTHLY, KEY_WEEKLY,
};
use crate::util::parse_reset_time;

const HOST: &str = "open.volcengineapi.com";
const SERVICE: &str = "ark";
const VERSION: &str = "2024-01-01";
const CONTENT_TYPE: &str = "application/json; charset=utf-8";
const SIGNED_HEADERS: &str = "host;x-date;x-content-sha256;content-type";

fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut mac = <Hmac<Sha256>>::new_from_slice(key).expect("HMAC 接受任意长度 key");
    mac.update(data);
    let out = mac.finalize().into_bytes();
    let mut buf = [0u8; 32];
    buf.copy_from_slice(&out);
    buf
}

/// 火山签名（纯函数，测试用）。
pub fn sign_request(
    access_key: &str,
    secret_key: &str,
    canonical_query: &str,
    region: &str,
    x_date: &str,
    short_date: &str,
    payload_sha256: &str,
) -> String {
    let canonical_headers = format!(
        "host:{HOST}\nx-date:{x_date}\nx-content-sha256:{payload_sha256}\ncontent-type:{CONTENT_TYPE}\n"
    );
    let canonical_request =
        format!("POST\n/\n{canonical_query}\n{canonical_headers}\n{SIGNED_HEADERS}\n{payload_sha256}");
    let credential_scope = format!("{short_date}/{region}/{SERVICE}/request");
    let string_to_sign = format!(
        "HMAC-SHA256\n{x_date}\n{credential_scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );
    let k_date = hmac_sha256(secret_key.as_bytes(), short_date.as_bytes());
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, SERVICE.as_bytes());
    let k_signing = hmac_sha256(&k_service, b"request");
    let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));
    format!("HMAC-SHA256 Credential={access_key}/{credential_scope}, SignedHeaders={SIGNED_HEADERS}, Signature={signature}")
}

/// Action & Region & Version 按字母序排（Action < Region < Version）。
pub fn canonical_query(action: &str, region: &str) -> String {
    format!("Action={action}&Region={region}&Version={VERSION}")
}

fn classify_level(level: &str) -> Option<&'static str> {
    let l = level.to_lowercase();
    if ["session", "5h", "fivehour", "five_hour", "rolling_5h"].iter().any(|k| l.contains(k)) {
        Some(KEY_FIVE_HOUR)
    } else if ["weekly", "week", "7d"].iter().any(|k| l.contains(k)) {
        Some(KEY_WEEKLY)
    } else if ["monthly", "month"].iter().any(|k| l.contains(k)) {
        Some(KEY_MONTHLY)
    } else {
        None
    }
}

/// 解析 GetAFPUsage：Result.{AFPFiveHour, AFPWeekly, AFPMonthly}.{Quota, Used, ResetTime}。
/// Quota <= 0 = 该窗口未订阅，跳过。返回 (5h, 周, 月) 的已用百分比。
pub fn parse_afp(body: &Value) -> Option<(Option<f64>, Option<f64>, Option<f64>)> {
    let result = body.get("Result")?;
    let mut five = None;
    let mut weekly = None;
    let mut monthly = None;
    for (key, slot) in
        [("AFPFiveHour", &mut five), ("AFPWeekly", &mut weekly), ("AFPMonthly", &mut monthly)]
    {
        let Some(win) = result.get(key) else { continue };
        let quota = crate::util::json_f64(&win["Quota"]).unwrap_or(0.0);
        if quota <= 0.0 {
            continue;
        }
        let used = crate::util::json_f64(&win["Used"]).unwrap_or(0.0);
        *slot = Some(used / quota * 100.0);
    }
    if five.is_none() && weekly.is_none() && monthly.is_none() {
        None
    } else {
        Some((five, weekly, monthly))
    }
}

/// 解析 GetCodingPlanUsage：Result.QuotaUsage[].{Level, Percent, ResetTimestamp(秒，-1 = 无)}。
pub fn parse_coding_plan(body: &Value) -> Option<Vec<(&'static str, f64, Option<i64>)>> {
    let result = body.get("Result")?;
    let arr = result
        .get("QuotaUsage")
        .or_else(|| result.get("Usages"))
        .or_else(|| result.get("Details"))
        .and_then(|v| v.as_array())?;
    let mut out = Vec::new();
    for item in arr {
        let level = item
            .get("Level")
            .or_else(|| item.get("Type"))
            .or_else(|| item.get("Period"))
            .or_else(|| item.get("Label"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let Some(key) = classify_level(level) else { continue };
        let Some(percent) = item
            .get("Percent")
            .or_else(|| item.get("UsedPercent"))
            .or_else(|| item.get("UsagePercent"))
            .and_then(crate::util::json_f64)
        else {
            continue;
        };
        let reset = item
            .get("ResetTime")
            .or_else(|| item.get("ResetTimestamp"))
            .and_then(parse_reset_time);
        if !out.iter().any(|(k, _, _): &(&'static str, f64, Option<i64>)| *k == key) {
            out.push((key, percent, reset));
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn to_update(tiers: Vec<(&'static str, f64, Option<i64>)>) -> Option<ProviderUpdate> {
    if tiers.is_empty() {
        return None;
    }
    let mut windows = Vec::new();
    for (key, used, reset) in tiers {
        let label = match key {
            KEY_FIVE_HOUR => "5h",
            KEY_WEEKLY => "周",
            KEY_MONTHLY => "月",
            _ => continue,
        };
        windows.push(WindowQuota::new(key, label, used, reset));
    }
    if windows.is_empty() {
        return None;
    }
    Some(ProviderUpdate { plan: None, content: Content::Windows { windows } })
}

/// HTTP 200 但带 ResponseMetadata.Error 时，判断是不是鉴权问题。
fn envelope_error_auth(body: &Value) -> Option<(bool, String)> {
    let err = body
        .pointer("/ResponseMetadata/Error")
        .or_else(|| body.get("Error"))?;
    let code = err.get("Code").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
    let msg = err.get("Message").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let auth = ["auth", "signature", "accessdenied", "denied", "unauthorized", "forbidden", "credential", "token"]
        .iter()
        .any(|kw| code.contains(kw));
    Some((auth, format!("{}{code}{}{msg}", tr("火山接口错误（", "Volcengine API error ("), tr("）：", "): "))))
}

async fn call_openapi(
    clients: &Clients,
    action: &str,
    cfg: &Config,
    ak: &str,
    sk: &str,
) -> Result<Value, FetchError> {
    let region = if cfg.volcengine.region.trim().is_empty() { "cn-beijing" } else { cfg.volcengine.region.trim() };
    let query = canonical_query(action, region);
    let now_utc = chrono::Utc::now();
    let x_date = now_utc.format("%Y%m%dT%H%M%SZ").to_string();
    let short_date = now_utc.format("%Y%m%d").to_string();
    let payload: &[u8] = b"";
    let payload_sha = sha256_hex(payload);
    let authorization = sign_request(ak, sk, &query, region, &x_date, &short_date, &payload_sha);
    let url = format!("https://{HOST}/?{query}");
    let resp = clients
        .http
        .post(&url)
        .header("X-Date", &x_date)
        .header("X-Content-Sha256", &payload_sha)
        .header("Content-Type", CONTENT_TYPE)
        .header("Authorization", authorization)
        .body(payload.to_vec())
        .send()
        .await
        .map_err(|e| FetchError::network(&e))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(FetchError::http(status.as_u16(), &body));
    }
    serde_json::from_str(&body).map_err(|e| FetchError::other(format!("响应不是 JSON：{e}")))
}

pub async fn fetch(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let v = &cfg.volcengine;
    let ak = v.access_key_id.trim();
    let sk = v.secret_access_key.trim();
    if ak.is_empty() || sk.is_empty() {
        return Err(FetchError::other(
            tr("火山方舟需要控制台的 AccessKey ID + Secret（config.toml 的 [volcengine]），不是推理 API Key", "Volcengine Ark needs the console AccessKey ID + Secret (config.toml [volcengine]), not an inference API key"),
        ));
    }

    // 先查 Agent Plan，查不到再查 Coding Plan
    let afp = call_openapi(clients, "GetAFPUsage", cfg, ak, sk).await?;
    if let Some((auth, msg)) = envelope_error_auth(&afp) {
        return Err(if auth {
            FetchError::auth(format!("{msg}{}", tr("。请检查 AccessKey ID / Secret 是否正确、是否有方舟用量查询（OpenAPI）权限", ". Check that the AccessKey ID / Secret are correct and have the Ark usage-query (OpenAPI) permission")))
        } else {
            FetchError::other(msg)
        });
    }
    if let Some((five, weekly, monthly)) = parse_afp(&afp) {
        let mut tiers = Vec::new();
        if let Some(u) = five {
            tiers.push((KEY_FIVE_HOUR, u, afp.pointer("/Result/AFPFiveHour/ResetTime").and_then(parse_reset_time)));
        }
        if let Some(u) = weekly {
            tiers.push((KEY_WEEKLY, u, afp.pointer("/Result/AFPWeekly/ResetTime").and_then(parse_reset_time)));
        }
        if let Some(u) = monthly {
            tiers.push((KEY_MONTHLY, u, afp.pointer("/Result/AFPMonthly/ResetTime").and_then(parse_reset_time)));
        }
        if let Some(update) = to_update(tiers) {
            return Ok(update);
        }
    }

    let plan = call_openapi(clients, "GetCodingPlanUsage", cfg, ak, sk).await?;
    if let Some((auth, msg)) = envelope_error_auth(&plan) {
        return Err(if auth {
            FetchError::auth(format!("{msg}{}", tr("。请检查 AccessKey ID / Secret 是否正确、是否有方舟用量查询（OpenAPI）权限", ". Check that the AccessKey ID / Secret are correct and have the Ark usage-query (OpenAPI) permission")))
        } else {
            FetchError::other(msg)
        });
    }
    match parse_coding_plan(&plan) {
        Some(tiers) if !tiers.is_empty() => {
            to_update(tiers).ok_or_else(|| FetchError::other(tr("Coding Plan 返回里没有可用窗口", "No usable window in Coding Plan response")))
        }
        _ => Err(FetchError::other(
            tr("签名正确但没有找到生效的订阅（Agent Plan 与 Coding Plan 都没有额度窗口）", "Signature valid but no active subscription found (neither Agent Plan nor Coding Plan has quota windows)"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// canonical query 的已知答案：三段按字母序（Action < Region < Version）。
    #[test]
    fn canonical_query_is_sorted() {
        assert_eq!(canonical_query("GetAFPUsage", "cn-beijing"), "Action=GetAFPUsage&Region=cn-beijing&Version=2024-01-01");
    }

    #[test]
    fn sha_and_hmac_basics() {
        // sha256("") 的公认值
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        // RFC 4231 测试向量 1：HMAC-SHA256(key = 0x0b×20, data = "Hi There")
        assert_eq!(
            hex::encode(hmac_sha256(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn parses_afp_windows() {
        let body = json!({
            "Result": {
                "PlanType": "pro",
                "AFPFiveHour": {"Quota": 100, "Used": 40, "ResetTime": 1797000000},
                "AFPWeekly": {"Quota": 0, "Used": 0},            // 未订阅 → 跳过
                "AFPMonthly": {"Quota": 1000, "Used": 250, "ResetTime": -1}   // 无重置
            }
        });
        let (five, weekly, monthly) = parse_afp(&body).unwrap();
        assert!((five.unwrap() - 40.0).abs() < 1e-9);
        assert!(weekly.is_none());
        assert!((monthly.unwrap() - 25.0).abs() < 1e-9);
    }

    #[test]
    fn parses_coding_plan_quota_usage() {
        let body = json!({
            "Result": {"QuotaUsage": [
                {"Level": "session", "Percent": 12.5, "ResetTimestamp": 1797000000},
                {"Level": "weekly", "Percent": 88.0, "ResetTimestamp": -1},
                {"Level": "monthly", "Percent": 5.0}
            ]}
        });
        let tiers = parse_coding_plan(&body).unwrap();
        assert_eq!(tiers.len(), 3);
        assert_eq!(tiers[0].0, KEY_FIVE_HOUR);
        assert_eq!(tiers[1].1, 88.0);
        assert_eq!(tiers[1].2, None, "-1 应视为无重置时间");
    }

    #[test]
    fn envelope_error_classification() {
        let body = json!({"ResponseMetadata": {"Error": {"Code": "InvalidAuthorization", "Message": "bad"}}});
        let (auth, _) = envelope_error_auth(&body).unwrap();
        assert!(auth);
        let body2 = json!({"ResponseMetadata": {"Error": {"Code": "InternalError", "Message": "oops"}}});
        let (auth2, _) = envelope_error_auth(&body2).unwrap();
        assert!(!auth2);
    }
}
