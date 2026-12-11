//! Gemini（Antigravity）：找到本机正在运行的 Antigravity 语言服务，向 127.0.0.1 上的
//! 本地端口查询额度。不对外发请求。
//!
//! 发现顺序：
//! 1. 上次成功的连接（缓存）；
//! 2. ~/.gemini/antigravity/daemon/hub_<端口>.json（新版 Antigravity 写的端口 + CSRF 令牌）；
//! 3. 进程命令行参数（macOS：pgrep 扫 agy / language_server）；
//! 4. 进程正在监听的端口（macOS 用 lsof，Windows 用 netstat）。

use crate::i18n::tr;
use std::sync::Mutex;

use serde_json::Value;

use super::{Clients, GeminiConn};
use crate::config::Config;
use crate::model::{
    Content, FetchError, ProviderUpdate, WindowQuota, KEY_FIVE_HOUR, KEY_WEEKLY,
};
use crate::util::{json_f64, parse_iso_to_epoch};

/// 一个窗口的解析结果：(已用%, 重置时间 Unix 秒)。
pub type ParsedWindow = (f64, Option<i64>);

const SVC: &str = "/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary";
const META: &str = "{\"metadata\":{\"ideName\":\"antigravity\",\"extensionName\":\"antigravity\",\"locale\":\"en\",\"ideVersion\":\"unknown\"}}";

fn hub_dir() -> std::path::PathBuf {
    dirs::home_dir().unwrap_or_default().join(".gemini").join("antigravity").join("daemon")
}

fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return true;
    }
    #[cfg(target_os = "macos")]
    {
        // kill(pid, 0)：能发信号 = 活着；EPERM（无权限）也算活着
        unsafe { kill(pid as i32, 0) == 0 || errno() == 13 }
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Windows 上不校验 pid（tasklist 太慢），连接失败自然回退
        true
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
    #[link_name = "__error"]
    fn errno() -> i32;
}

/// hub_*.json 里的候选。
fn hub_candidates() -> Vec<(u16, String, u32)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(hub_dir()) else { return out };
    let mut files: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    files.sort_by_key(|f| {
        f.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH)
    });
    files.reverse(); // 最近修改的优先
    for f in files {
        let name = f.file_name().to_string_lossy().to_string();
        let Some(port) = name
            .strip_prefix("hub_")
            .and_then(|s| s.strip_suffix(".json"))
            .and_then(|s| s.parse::<u16>().ok())
        else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(f.path()) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        let Some(token) = v.get("csrfToken").and_then(|t| t.as_str()) else { continue };
        let pid = v.get("pid").and_then(|p| p.as_u64()).unwrap_or(0) as u32;
        if !pid_alive(pid) {
            continue;
        }
        out.push((port, token.to_string(), pid));
    }
    out
}

/// 进程命令行里的候选（仅 macOS：pgrep 扫描）。
#[cfg(target_os = "macos")]
fn process_candidates() -> Vec<(u16, String, u32)> {
    let mut out = Vec::new();
    let Ok(output) = std::process::Command::new("pgrep")
        .args(["-fl", "(agy|language_server)"])
        .env("LC_ALL", "C")
        .output()
    else {
        return out;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let Some((pid_s, cmd)) = line.split_once(' ') else { continue };
        let Ok(pid) = pid_s.parse::<u32>() else { continue };
        if !(cmd.contains("--extension_server_port")
            || cmd.contains("--hub-port")
            || cmd.contains("--csrf_token"))
        {
            continue;
        }
        let low = cmd.to_lowercase();
        if !low.contains("antigravity") && !(low.contains("agy") && low.contains("--hub")) {
            continue;
        }
        let token = flag_value(cmd, &["--extension_server_csrf_token", "--csrf_token"]);
        let mut port = flag_value(cmd, &["--extension_server_port", "--hub-port", "--server_port"])
            .and_then(|p| p.parse::<u16>().ok());
        let mut token = token;
        if token.is_none() {
            // 新版 agy hub：令牌在 daemon 文件里
            if let Some(hub_port) = flag_value(cmd, &["--hub-port"]) {
                let f = hub_dir().join(format!("hub_{hub_port}.json"));
                if let Ok(text) = std::fs::read_to_string(f)
                    && let Ok(v) = serde_json::from_str::<Value>(&text)
                        && v.get("pid").and_then(|p| p.as_u64()) == Some(pid as u64)
                            && let Some(t) = v.get("csrfToken").and_then(|t| t.as_str()) {
                                token = Some(t.to_string());
                            }
            }
        }
        if token.is_none() && port.is_none() {
            continue;
        }
        if port.is_none() {
            port = Some(0); // 让后面的 lsof 端口扫描兜底
        }
        out.push((port.unwrap(), token.unwrap_or_default(), pid));
    }
    out
}

#[cfg(not(target_os = "macos"))]
fn process_candidates() -> Vec<(u16, String, u32)> {
    Vec::new()
}

/// 找 "--flag VALUE" 或 "--flag=VALUE" 的值（值为字母数字与连字符）。
fn flag_value(cmd: &str, flags: &[&str]) -> Option<String> {
    for flag in flags {
        let Some(idx) = cmd.find(flag) else { continue };
        let rest = &cmd[idx + flag.len()..];
        let rest = rest.strip_prefix('=').unwrap_or(rest);
        let rest = rest.strip_prefix(' ').unwrap_or(rest);
        let value: String =
            rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        if !value.is_empty() {
            return Some(value);
        }
    }
    None
}

/// 进程正在监听的 TCP 端口。
fn listening_ports(pid: u32) -> Vec<u16> {
    let mut out = Vec::new();
    #[cfg(target_os = "macos")]
    {
        let Ok(output) = std::process::Command::new("lsof")
            .args(["-nP", "-a", "-iTCP", "-sTCP:LISTEN", "-p", &pid.to_string()])
            .output()
        else {
            return out;
        };
        let text = String::from_utf8_lossy(&output.stdout);
        for line in text.lines() {
            // 形如 `TCP 127.0.0.1:49152 (LISTEN)`
            for seg in line.split_whitespace() {
                if let Some((_, port)) = seg.rsplit_once(':')
                    && let Ok(p) = port.parse::<u16>()
                        && line.contains("(LISTEN)") && !out.contains(&p) {
                            out.push(p);
                        }
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        let Ok(output) = std::process::Command::new("netstat").args(["-ano", "-p", "TCP"]).output()
        else {
            return out;
        };
        let text = String::from_utf8_lossy(&output.stdout);
        for line in text.lines() {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 5 || !cols[0].eq_ignore_ascii_case("TCP") {
                continue;
            }
            if !cols[2].ends_with(":0") {
                continue;
            }
            let Ok(listen_pid) = cols[cols.len() - 1].parse::<u32>() else { continue };
            if listen_pid != pid {
                continue;
            }
            if let Some((_, port)) = cols[1].rsplit_once(':') {
                if let Ok(p) = port.parse::<u16>() {
                    if !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = pid;
    }
    out
}

/// 解析 RetrieveUserQuotaSummary 的返回（纯函数，测试用）。
/// 每个窗口是 (已用%, 重置时间 Unix 秒)。
pub fn parse_summary(body: &Value) -> Option<(Option<ParsedWindow>, Option<ParsedWindow>)> {
    let groups = body.pointer("/response/groups")?.as_array()?;
    let mut buckets: Vec<(String, ParsedWindow)> = Vec::new();
    for g in groups {
        let Some(arr) = g.get("buckets").and_then(|b| b.as_array()) else { continue };
        for b in arr {
            let Some(id) = b
                .get("bucketId")
                .and_then(|v| v.as_str())
                .or_else(|| b.get("bucket_id").and_then(|v| v.as_str()))
            else {
                continue;
            };
            let reset_str = b
                .get("resetTime")
                .and_then(|v| v.as_str())
                .or_else(|| b.get("reset_time").and_then(|v| v.as_str()))
                .unwrap_or("");
            let reset = parse_iso_to_epoch(reset_str);
            let frac = json_f64(&b["remainingFraction"]).or_else(|| json_f64(&b["remaining_fraction"]));
            // proto3 省略 0：有重置时间 = 用完了；没有 = 满的
            let frac = match frac {
                Some(f) => f,
                None => {
                    if reset.map(|t| t > 0).unwrap_or(false) {
                        0.0
                    } else {
                        1.0
                    }
                }
            };
            buckets.push((id.to_string(), ((1.0 - frac).clamp(0.0, 1.0) * 100.0, reset)));
        }
    }
    if buckets.is_empty() {
        return None;
    }
    let mut five = None;
    let mut weekly = None;
    for (id, window) in &buckets {
        let low = id.to_lowercase();
        if low.contains("gemini") && low.contains("5h") {
            five = Some(*window);
        } else if low.contains("gemini") && (low.contains("week") || low.contains("7d")) {
            weekly = Some(*window);
        }
    }
    // 没有 gemini 前缀时退回泛匹配（老的桶命名）
    if five.is_none() {
        five = buckets
            .iter()
            .find(|(id, _)| { let l = id.to_lowercase(); l.contains("5h") || l.contains("five") })
            .map(|(_, window)| *window);
    }
    if weekly.is_none() {
        weekly = buckets
            .iter()
            .find(|(id, _)| { let l = id.to_lowercase(); l.contains("week") || l.contains("7d") })
            .map(|(_, window)| *window);
    }
    Some((five, weekly))
}

async fn try_conn(
    clients: &Clients,
    conn: &GeminiConn,
) -> Result<serde_json::Value, FetchError> {
    if !conn_url(conn).contains("127.0.0.1") {
        return Err(FetchError::other(tr("只允许连接 127.0.0.1", "Only 127.0.0.1 connections are allowed")));
    }
    let resp = clients
        .local
        .post(conn_url(conn))
        .header("Content-Type", "application/json")
        .header("Connect-Protocol-Version", "1")
        .header("X-Codeium-Csrf-Token", &conn.token)
        .body(META)
        .send()
        .await
        .map_err(|e| FetchError::network(&e))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(FetchError::other(format!("{}{status}", tr("本地服务 HTTP", "Local service HTTP"))));
    }
    let text = resp.text().await.map_err(|e| FetchError::other(format!("{}{e}", tr("本地服务返回异常：", "Local service returned an error: "))))?;
    serde_json::from_str(&text).map_err(|e| FetchError::other(format!("{}{e}", tr("本地服务返回不是 JSON：", "Local service response is not JSON: "))))
}

fn conn_url(conn: &GeminiConn) -> String {
    format!("{}://127.0.0.1:{}{}", if conn.tls { "https" } else { "http" }, conn.port, SVC)
}

fn to_update(five: Option<ParsedWindow>, weekly: Option<ParsedWindow>) -> Option<ProviderUpdate> {
    if five.is_none() && weekly.is_none() {
        return None;
    }
    let mut windows = Vec::new();
    if let Some((used, resets_at)) = five {
        windows.push(WindowQuota::new(KEY_FIVE_HOUR, "5h", used, resets_at));
    }
    if let Some((used, resets_at)) = weekly {
        windows.push(WindowQuota::new(KEY_WEEKLY, "周", used, resets_at));
    }
    Some(ProviderUpdate { plan: None, content: Content::Windows { windows } })
}

pub async fn fetch(
    _cfg: &Config,
    clients: &Clients,
    cached: &Mutex<Option<GeminiConn>>,
) -> Result<ProviderUpdate, FetchError> {
    // 1. 上次成功的连接（先把锁放开，再去请求）
    let previous = cached.lock().unwrap().clone();
    if let Some(conn) = previous {
        if let Ok(body) = try_conn(clients, &conn).await
            && let Some((five, weekly)) = parse_summary(&body)
                && let Some(update) = to_update(five, weekly) {
                    return Ok(update);
                }
        *cached.lock().unwrap() = None;
    }

    // 2-4. 重新发现
    let mut candidates = hub_candidates();
    candidates.extend(process_candidates());
    for (port, token, pid) in candidates {
        let mut ports = Vec::new();
        if port > 0 {
            ports.push(port);
        }
        for p in listening_ports(pid) {
            if !ports.contains(&p) {
                ports.push(p);
            }
        }
        for p in ports {
            for tls in [false, true] {
                let conn = GeminiConn { port: p, tls, token: token.clone() };
                let Ok(body) = try_conn(clients, &conn).await else { continue };
                let Some((five, weekly)) = parse_summary(&body) else { continue };
                if five.is_none() && weekly.is_none() {
                    continue;
                }
                *cached.lock().unwrap() = Some(conn);
                return to_update(five, weekly)
                    .ok_or_else(|| FetchError::other(tr("本地服务返回的桶为空", "Local service returned empty buckets")));
            }
        }
    }
    Err(FetchError::other(
        tr("没有找到 Antigravity 本地服务（需要 Antigravity 应用开着并已登录）", "Antigravity local service not found (the Antigravity app must be running and signed in)"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_buckets() {
        let body = json!({
            "response": {"groups": [{"buckets": [
                {"bucketId": "gemini-5h", "remainingFraction": 0.4, "resetTime": "2026-12-11T09:47:37Z"},
                {"bucketId": "gemini-weekly", "remainingFraction": 0.0, "resetTime": "2026-12-13T00:17:27Z"},
                {"bucketId": "3p-weekly", "remainingFraction": 1.0}
            ]}]}
        });
        let (five, weekly) = parse_summary(&body).unwrap();
        let five = five.unwrap();
        let weekly = weekly.unwrap();
        assert!((five.0 - 60.0).abs() < 1e-9);
        assert!((weekly.0 - 100.0).abs() < 1e-9);
        // resetTime（ISO 字符串）要带出去，界面靠它显示刷新时间
        assert_eq!(five.1, parse_iso_to_epoch("2026-12-11T09:47:37Z"));
        assert_eq!(weekly.1, parse_iso_to_epoch("2026-12-13T00:17:27Z"));

        let update = to_update(Some(five), Some(weekly)).unwrap();
        let Content::Windows { windows } = update.content else { panic!("应是窗口") };
        assert_eq!(windows[0].resets_at, five.1, "5h 重置时间丢失");
        assert_eq!(windows[1].resets_at, weekly.1, "周重置时间丢失");
    }

    #[test]
    fn proto3_zero_omission() {
        // remainingFraction 缺省：有 resetTime = 用完；无 = 满的
        let body = json!({
            "response": {"groups": [{"buckets": [
                {"bucketId": "gemini-5h", "resetTime": "2026-12-11T09:47:37Z"},
                {"bucketId": "gemini-weekly"}
            ]}]}
        });
        let (five, weekly) = parse_summary(&body).unwrap();
        assert!((five.unwrap().0 - 100.0).abs() < 1e-9);
        let weekly = weekly.unwrap();
        assert!((weekly.0 - 0.0).abs() < 1e-9);
        assert_eq!(weekly.1, None, "没用过的窗口没有重置时间");
    }

    #[test]
    fn falls_back_to_generic_bucket_names() {
        let body = json!({
            "response": {"groups": [{"buckets": [
                {"bucketId": "five_hour_bucket", "remainingFraction": 0.9},
                {"bucketId": "weekly_bucket", "remainingFraction": 0.2}
            ]}]}
        });
        let (five, weekly) = parse_summary(&body).unwrap();
        assert!((five.unwrap().0 - 10.0).abs() < 1e-9);
        assert!((weekly.unwrap().0 - 80.0).abs() < 1e-9);
    }

    #[test]
    fn flag_value_helper() {
        assert_eq!(flag_value("--csrf_token abc123", &["--csrf_token"]).as_deref(), Some("abc123"));
        assert_eq!(flag_value("--extension_server_port=8080", &["--extension_server_port", "--hub-port"]).as_deref(), Some("8080"));
        assert_eq!(flag_value("--hub-port 9090 --csrf_token tok", &["--hub-port"]).as_deref(), Some("9090"));
        assert_eq!(flag_value("nothing here", &["--csrf_token"]), None);
        // 更具体的旗标优先
        assert_eq!(flag_value("--extension_server_csrf_token long-token", &["--extension_server_csrf_token", "--csrf_token"]).as_deref(), Some("long-token"));
    }
}
