//! 小工具：时间解析、倒计时文案。

/// 解析重置时间，容错各种格式，统一成 Unix 秒。
/// 支持数字（秒 / 毫秒自动判断）、ISO 8601 / RFC 3339 字符串。
pub fn parse_reset_time(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::Number(n) => {
            let v = n.as_f64()?;
            if !v.is_finite() || v <= 0.0 {
                return None; // 0 / 负数（火山无活跃窗口回 -1）视为无重置时间
            }
            // < 1e12 是秒，>= 1e12 是毫秒
            Some(if v < 1_000_000_000_000.0 { v as i64 } else { (v / 1000.0) as i64 })
        }
        serde_json::Value::String(s) => parse_iso_to_epoch(s),
        _ => None,
    }
}

/// ISO 8601 / RFC 3339 字符串 → Unix 秒；兼容毫秒数字符串。
pub fn parse_iso_to_epoch(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(dt.timestamp());
    }
    // 兼容 "YYYY-MM-DD HH:MM:SS"（按 UTC，小米 MiMo 的格式）
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        return Some(dt.and_utc().timestamp());
    }
    // 纯数字字符串
    s.parse::<f64>().ok().and_then(|v| {
        if v.is_finite() && v > 0.0 {
            Some(if v < 1_000_000_000_000.0 { v as i64 } else { (v / 1000.0) as i64 })
        } else {
            None
        }
    })
}

/// 毫秒时间戳 → RFC 3339 字符串（智谱 nextResetTime）。
pub fn millis_to_iso(ms: i64) -> Option<String> {
    chrono::DateTime::from_timestamp_millis(ms).map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

/// 倒计时文案："3时12分后"、"2天4时后"；`short` 时去掉"后"。
pub fn countdown(resets_at: Option<i64>, now: i64, short: bool) -> String {
    let Some(t) = resets_at else { return String::new() };
    let s = t - now;
    if s <= 0 {
        return "已重置".to_string();
    }
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let suffix = if short { "" } else { "后" };
    if h >= 24 {
        format!("{}天{}时{}", h / 24, h % 24, suffix)
    } else if h > 0 {
        format!("{}时{}分{}", h, m, suffix)
    } else {
        format!("{}分{}", m, suffix)
    }
}

/// 从 JSON 里取 f64，兼容数字和字符串格式。
pub fn json_f64(value: &serde_json::Value) -> Option<f64> {
    match value {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// 从 JSON 里取字符串字段。
#[allow(dead_code)]
pub fn json_str<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(|v| v.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reset_time_seconds_vs_millis() {
        assert_eq!(parse_reset_time(&json!(1_796_999_987i64)), Some(1_796_999_987));
        assert_eq!(parse_reset_time(&json!(1_796_999_987_286i64)), Some(1_796_999_987));
        assert_eq!(parse_reset_time(&json!(0)), None);
        assert_eq!(parse_reset_time(&json!(-1)), None);
        assert_eq!(parse_reset_time(&json!("1796999987")), Some(1_796_999_987));
    }

    #[test]
    fn reset_time_iso() {
        let v = parse_reset_time(&json!("2026-12-13T00:17:27Z")).unwrap();
        let dt = chrono::DateTime::from_timestamp(v, 0).unwrap();
        assert_eq!(dt.format("%Y-%m-%d %H:%M").to_string(), "2026-12-13 00:17");
    }

    #[test]
    fn naive_datetime_is_utc() {
        let v = parse_reset_time(&json!("2026-12-13 08:17:27")).unwrap();
        let dt = chrono::DateTime::from_timestamp(v, 0).unwrap();
        assert_eq!(dt.format("%Y-%m-%d %H:%M:%S").to_string(), "2026-12-13 08:17:27");
    }

    #[test]
    fn countdown_text() {
        let now = 1_000_000i64;
        assert_eq!(countdown(Some(now + 3 * 3600 + 12 * 60), now, false), "3时12分后");
        assert_eq!(countdown(Some(now + 3 * 3600 + 12 * 60), now, true), "3时12分");
        assert_eq!(countdown(Some(now + 2 * 86400 + 4 * 3600), now, false), "2天4时后");
        assert_eq!(countdown(Some(now - 10), now, false), "已重置");
        assert_eq!(countdown(None, now, false), "");
    }
}
