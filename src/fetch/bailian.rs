//! 阿里云百炼 Token Plan（个人版）。
//!
//! 百炼的额度**不对推理 Key 开放**（Key 去问只会得到 NotLogined），要用控制台 AccessKey：
//! 1. 用 AK/SK 以 ACS3-HMAC-SHA256 签名调 ModelStudio 的 GenerateCLIAccessToken，换一枚
//!    临时控制台 token（约 20 分钟有效，缓存复用，被拒就重换）；
//! 2. 带 token 调控制台网关的 tokenplan/personal/api/v2/usage，返回
//!    per5Hour / per1Week / per1Month 的 Percentage（已用比例 0–1）与 ResetTime（毫秒）。
//!
//! 接口无公开文档，字段按官方客户端的读法解析；RAM 子账号需要主账号额外授权
//! （modelstudio:GenerateCLIAccessToken 等），否则会在第一步被拒。

use crate::i18n::tr;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::Clients;
use crate::config::Config;
use crate::model::{
    Content, FetchError, ProviderUpdate, WindowQuota, KEY_FIVE_HOUR, KEY_MONTHLY, KEY_WEEKLY,
};
use crate::util::{json_f64, parse_reset_time};

const ACS_ACTION: &str = "GenerateCLIAccessToken";
const ACS_VERSION: &str = "2026-02-10";
const ACS_PATH: &str = "/modelstudio/cli/generateAccessToken";
const USAGE_API: &str = "zeldaHttp.apikeyMgr./tokenplan/personal/api/v2/usage";
const TOKEN_TTL: Duration = Duration::from_secs(20 * 60);

/// 区域 → (换 token 的主机, 控制台网关主机, 网关 action)。
fn site(region: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match region {
        "ap-southeast-1" => Some((
            "modelstudio.ap-southeast-1.aliyuncs.com",
            "bailian-singapore-cs.alibabacloud.com",
            "IntlBroadScopeAspnGateway",
        )),
        _ => Some((
            "modelstudio.cn-beijing.aliyuncs.com",
            "bailian-cs.console.aliyun.com",
            "BroadScopeAspnGateway",
        )),
    }
}

/// ACS3-HMAC-SHA256 签名（无 query、body 为空），返回要设置的请求头。
fn acs3_headers(ak: &str, sk: &str, host: &str, now: &chrono::DateTime<chrono::Utc>, nonce: &str) -> Vec<(String, String)> {
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::{Digest, Sha256};

    let hashed_body = hex::encode(Sha256::digest(b""));
    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    headers.insert("content-type".into(), "application/json".into());
    headers.insert("host".into(), host.into());
    headers.insert("x-acs-action".into(), ACS_ACTION.into());
    headers.insert("x-acs-content-sha256".into(), hashed_body.clone());
    headers.insert("x-acs-date".into(), now.format("%Y-%m-%dT%H:%M:%SZ").to_string());
    headers.insert("x-acs-signature-nonce".into(), nonce.into());
    headers.insert("x-acs-version".into(), ACS_VERSION.into());

    let signed: Vec<&str> = headers.keys().map(|s| s.as_str()).collect();
    let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let signed_joined = signed.join(";");
    let canonical = format!("POST\n{ACS_PATH}\n\n{canonical_headers}\n{signed_joined}\n{hashed_body}");
    let to_sign = format!("ACS3-HMAC-SHA256\n{}", hex::encode(Sha256::digest(canonical.as_bytes())));
    let mut mac = Hmac::<Sha256>::new_from_slice(sk.as_bytes()).expect("hmac 接受任意长度 key");
    mac.update(to_sign.as_bytes());
    let signature = hex::encode(mac.finalize().into_bytes());

    let mut out: Vec<(String, String)> = headers.into_iter().collect();
    out.push((
        "authorization".into(),
        format!("ACS3-HMAC-SHA256 Credential={ak},SignedHeaders={signed_joined},Signature={signature}"),
    ));
    out
}

fn nonce() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{t:x}{n:x}")
}

/// 控制台 token 缓存：(ak+region) → (token, 换取时间)。
fn token_cache() -> &'static Mutex<BTreeMap<String, (String, Instant)>> {
    static CACHE: std::sync::OnceLock<Mutex<BTreeMap<String, (String, Instant)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

async fn mint_token(client: &reqwest::Client, ak: &str, sk: &str, mint_host: &str) -> Result<String, FetchError> {
    let now = chrono::Utc::now();
    let headers = acs3_headers(ak, sk, mint_host, &now, &nonce());
    let mut req = client.post(format!("https://{mint_host}{ACS_PATH}")).header("Accept", "application/json");
    for (k, v) in &headers {
        if k != "host" {
            req = req.header(k.as_str(), v.as_str());
        }
    }
    let resp = req.send().await.map_err(|e| FetchError::network(&e))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| FetchError::other(format!("{}{e}", tr("读取响应失败：", "Failed to read the response: "))))?;
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if status.is_success()
        && let Some(tok) = body.get("cliAccessToken").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty())
    {
        return Ok(tok.to_string());
    }
    let code = body.get("Code").and_then(|v| v.as_str()).unwrap_or("");
    let message = body.get("Message").and_then(|v| v.as_str()).unwrap_or("");
    let denied_action = body.pointer("/AccessDeniedDetail/AuthAction").and_then(|v| v.as_str()).unwrap_or("");
    if code == "NoPermission" || code.starts_with("Forbidden.RAM") || !denied_action.is_empty() {
        return Err(FetchError::auth(tr("百炼：AccessKey 有效但 RAM 未授权。需主账号授予 modelstudio:GenerateCLIAccessToken 及 Token Plan 只读权限，或改用主账号 AccessKey", "Bailian: AccessKey valid but RAM not authorised. The root account must grant modelstudio:GenerateCLIAccessToken and Token Plan read access, or use the root account AccessKey")));
    }
    if matches!(code, "InvalidAccessKeyId" | "InvalidAccessKeySecret" | "SignatureDoesNotMatch" | "Forbidden.AccessKeyDisabled") {
        return Err(FetchError::auth(format!("{}{code} {message}", tr("百炼：", "Bailian: "))));
    }
    Err(FetchError::other(format!("{}HTTP {status} {code} {message}", tr("百炼换 token 失败：", "Bailian token mint failed: "))))
}

/// 带 token 问控制台网关，返回业务数据（剥掉外层信封）。
async fn ask_usage(client: &reqwest::Client, token: &str, gateway: &str, action: &str, region: &str) -> Result<Value, FetchError> {
    let params = json!({
        "Api": USAGE_API, "V": "1.0",
        "Data": {"cornerstoneParam": {"protocol": "V2", "console": "ONE_CONSOLE", "productCode": "p_efm", "switchUserType": 3, "consoleSite": "BAILIAN_ALIYUN"}},
    });
    let url = format!("https://{gateway}/cli/api.json?action={action}&product=sfm_bailian&api={}", urlencode(USAGE_API));
    let form = format!("params={}&region={}", urlencode(&params.to_string()), urlencode(region));
    let resp = client
        .post(&url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "*/*")
        .body(form)
        .send()
        .await
        .map_err(|e| FetchError::network(&e))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| FetchError::other(format!("{}{e}", tr("读取响应失败：", "Failed to read the response: "))))?;
    if !status.is_success() {
        return Err(FetchError::http(status.as_u16(), &text));
    }
    let body: Value = serde_json::from_str(&text).map_err(|e| FetchError::other(format!("{}{e}", tr("百炼返回不是 JSON：", "Bailian response is not JSON: "))))?;
    let data = body.get("data").cloned().unwrap_or(Value::Null);
    if data.get("success").and_then(|v| v.as_bool()) == Some(false) {
        let code = data.get("errorCode").and_then(|v| v.as_str()).unwrap_or("");
        if code.contains("NotLogined") {
            return Err(FetchError::auth(tr("百炼控制台返回 NotLogined：该 AccessKey 无法读个人版 Token Plan，检查账号与授权", "Bailian console returned NotLogined: this AccessKey cannot read the personal Token Plan; check account and grants")));
        }
        if code.contains("NotAuthorised") || code.contains("NotAuthorized") {
            return Err(FetchError::auth(format!("{}{code}", tr("百炼：RAM 子账号需主账号授予 Token Plan 相关权限：", "Bailian: RAM sub-account needs Token Plan grants from the root account: "))));
        }
        let msg = data.get("errorMsg").and_then(|v| v.as_str()).unwrap_or("");
        return Err(FetchError::other(format!("{}{code} {msg}", tr("百炼：", "Bailian: "))));
    }
    // 业务数据可能包在一到两层 {data:{...}} 里
    let mut node = data.get("DataV2").cloned().unwrap_or(Value::Null);
    for _ in 0..2 {
        match node.get("data") {
            Some(inner) if inner.is_object() => node = inner.clone(),
            _ => break,
        }
    }
    Ok(node)
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// (n, unit) → (窗口 key, 标签, 跨度小时)。只认官方客户端会返回的几档。
fn window_meta(n: u32, unit: &str) -> Option<(String, &'static str, u64)> {
    let hours = match unit {
        "Hour" => 1,
        "Day" => 24,
        "Week" => 24 * 7,
        "Month" => 24 * 30,
        _ => return None,
    };
    let (key, label) = match (n, unit) {
        (5, "Hour") => (KEY_FIVE_HOUR.to_string(), "5h"),
        (1, "Week") => (KEY_WEEKLY.to_string(), "周"),
        (1, "Month") => (KEY_MONTHLY.to_string(), "月"),
        (1, "Day") => ("daily".to_string(), "日"),
        _ => (format!("{n}{unit}"), "其他"),
    };
    Some((key, label, n as u64 * hours))
}

/// 累加器：(已用%, 重置时间, 跨度小时, 标签)。
type WinAcc = (Option<f64>, Option<i64>, u64, &'static str);

/// 解析 usage 业务数据里的 per<N><Unit>Percentage / ResetTime 对（纯函数，测试用）。
pub fn parse_windows(raw: &Value) -> Vec<WindowQuota> {
    let Some(map) = raw.as_object() else { return Vec::new() };
    // key → (used, reset, span, label)
    let mut acc: BTreeMap<String, WinAcc> = BTreeMap::new();
    for (k, v) in map {
        let Some(rest) = k.strip_prefix("per") else { continue };
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            continue;
        }
        let n: u32 = match digits.parse() {
            Ok(n) => n,
            Err(_) => continue,
        };
        let tail = &rest[digits.len()..];
        let (unit, is_reset) = if let Some(u) = tail.strip_suffix("Percentage") {
            (u, false)
        } else if let Some(u) = tail.strip_suffix("ResetTime") {
            (u, true)
        } else {
            continue;
        };
        let Some((key, label, span)) = window_meta(n, unit) else { continue };
        let entry = acc.entry(key).or_insert((None, None, span, label));
        if is_reset {
            entry.1 = parse_reset_time(v);
        } else if let Some(f) = json_f64(v) {
            entry.0 = Some(f.clamp(0.0, 1.0) * 100.0);
        }
    }
    let mut out: Vec<(u64, WindowQuota)> = acc
        .into_iter()
        .filter_map(|(key, (used, reset, span, label))| {
            used.map(|u| (span, WindowQuota::new(&key, label, u, reset)))
        })
        .collect();
    out.sort_by_key(|(span, _)| *span);
    out.into_iter().map(|(_, w)| w).collect()
}

pub async fn fetch(cfg: &Config, clients: &Clients) -> Result<ProviderUpdate, FetchError> {
    let b = &cfg.bailian;
    let ak = b.access_key_id.trim();
    let sk = b.secret_access_key.trim();
    if ak.is_empty() || sk.is_empty() {
        return Err(FetchError::other(tr("没有填写百炼 AccessKey（config.toml 的 [bailian]）", "No Bailian AccessKey set (config.toml [bailian])")));
    }
    let region = if b.region.trim().is_empty() { "cn-beijing" } else { b.region.trim() };
    let (mint_host, gateway, action) = site(region).ok_or_else(|| FetchError::other(format!("{}{region}", tr("百炼不支持的区域：", "Unsupported Bailian region: "))))?;

    let cache_key = format!("{ak} {region}");
    // 缓存 token；过期或没有就重换
    let cached = token_cache().lock().unwrap().get(&cache_key).cloned();
    let token = match cached {
        Some((t, at)) if at.elapsed() < TOKEN_TTL => t,
        _ => {
            let t = mint_token(&clients.http, ak, sk, mint_host).await?;
            token_cache().lock().unwrap().insert(cache_key.clone(), (t.clone(), Instant::now()));
            t
        }
    };
    let raw = match ask_usage(&clients.http, &token, gateway, action, region).await {
        Ok(v) => v,
        Err(e) if e.msg.contains("NotLogined") => {
            // token 可能失效：重换一次再问
            token_cache().lock().unwrap().remove(&cache_key);
            let t = mint_token(&clients.http, ak, sk, mint_host).await?;
            token_cache().lock().unwrap().insert(cache_key, (t.clone(), Instant::now()));
            ask_usage(&clients.http, &t, gateway, action, region).await?
        }
        Err(e) => return Err(e),
    };
    let windows = parse_windows(&raw);
    if windows.is_empty() {
        return Err(FetchError::other(tr("百炼控制台没有返回任何额度窗口（可能是不限量或非个人版 Token Plan）", "Bailian console returned no quota window (plan may be unlimited or not a personal Token Plan)")));
    }
    Ok(ProviderUpdate { plan: Some("Token Plan".to_string()), content: Content::Windows { windows } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_percentage_and_reset_pairs() {
        let raw = json!({
            "per5HourPercentage": 0.29, "per5HourResetTime": 1796999987286_i64,
            "per1WeekPercentage": 0.98, "per1WeekResetTime": 1797123899984_i64,
            "per1MonthPercentage": 0.10, "per1MonthResetTime": 1798706433984_i64,
            "unrelated": 1
        });
        let ws = parse_windows(&raw);
        assert_eq!(ws.len(), 3);
        assert_eq!(ws[0].key, KEY_FIVE_HOUR);
        assert!((ws[0].used_pct - 29.0).abs() < 1e-9);
        assert_eq!(ws[0].resets_at, Some(1_796_999_987));
        assert_eq!(ws[1].key, KEY_WEEKLY);
        assert!((ws[1].used_pct - 98.0).abs() < 1e-9);
        assert_eq!(ws[2].key, KEY_MONTHLY);
    }

    #[test]
    fn window_without_percentage_is_skipped() {
        let raw = json!({ "per1WeekResetTime": 1797123899984_i64, "per5HourPercentage": 0.5 });
        let ws = parse_windows(&raw);
        assert_eq!(ws.len(), 1);
        assert_eq!(ws[0].key, KEY_FIVE_HOUR);
    }

    #[test]
    fn acs3_signature_shape() {
        let now = chrono::DateTime::from_timestamp(1_796_999_987, 0).unwrap();
        let h = acs3_headers("AKID", "SECRET", "modelstudio.cn-beijing.aliyuncs.com", &now, "nonce123");
        let auth = h.iter().find(|(k, _)| k == "authorization").map(|(_, v)| v.clone()).unwrap();
        assert!(auth.starts_with("ACS3-HMAC-SHA256 Credential=AKID,SignedHeaders="));
        assert!(auth.contains("content-type;host;x-acs-action;x-acs-content-sha256;x-acs-date;x-acs-signature-nonce;x-acs-version"));
        assert!(auth.ends_with(|c: char| c.is_ascii_hexdigit()));
        // host 头不随请求发送（由 HTTP 层带），但参与签名
        assert!(h.iter().any(|(k, v)| k == "host" && v == "modelstudio.cn-beijing.aliyuncs.com"));
    }

    #[test]
    fn urlencode_keeps_unreserved() {
        assert_eq!(urlencode("a.b-c_d~e"), "a.b-c_d~e");
        assert_eq!(urlencode("a/b c"), "a%2Fb%20c");
    }
}
