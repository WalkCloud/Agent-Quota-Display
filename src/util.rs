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

use chrono::Datelike;

use crate::i18n::{lang, Lang};

/// 「几点刷新」的简短说法，用在圆环下面的窄列里：
/// 今天 `22:38`；明天 `明天01:20`；一周内 `周六08:38`；更远 `12/13 08:38`。
/// `full = true` 时今天也带日期（`今天22:38`），用在明细卡里。
pub fn reset_clock(resets_at: Option<i64>, now: i64, full: bool) -> String {
    reset_clock_lang(resets_at, now, full, lang())
}

/// 同 [`reset_clock`]，但指定语言（测试用）。
pub fn reset_clock_lang(resets_at: Option<i64>, now: i64, full: bool, l: Lang) -> String {
    let Some(t) = resets_at else { return "—".to_string() };
    if t <= now {
        return match l { Lang::Zh => "已重置", Lang::En => "Reset" }.to_string();
    }
    let (today, target) = match (local_date(now), local_date(t)) {
        (Some(a), Some(b)) => (a, b),
        _ => return "—".to_string(),
    };
    let clock = clock_hm(t);
    let idx = target.weekday().num_days_from_monday() as usize;
    match l {
        Lang::Zh => match (target - today).num_days() {
            0 if !full => clock,
            0 => format!("今天{clock}"),
            1 => format!("明天{clock}"),
            d if d > 1 && d < 7 => format!("{}{clock}", WEEKDAYS_ZH[idx]),
            _ => format!("{}/{} {clock}", target.month(), target.day()),
        },
        Lang::En => match (target - today).num_days() {
            0 if !full => clock,
            0 => format!("Today {clock}"),
            1 => format!("Tomorrow {clock}"),
            d if d > 1 && d < 7 => format!("{}{clock}", WEEKDAYS_EN[idx]),
            _ => format!("{}/{} {clock}", target.month(), target.day()),
        },
    }
}

const WEEKDAYS_ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
const WEEKDAYS_EN: [&str; 7] = ["Mon ", "Tue ", "Wed ", "Thu ", "Fri ", "Sat ", "Sun "];

fn local_date(t: i64) -> Option<chrono::NaiveDate> {
    Some(chrono::DateTime::from_timestamp(t, 0)?.with_timezone(&chrono::Local).date_naive())
}

/// 某个时刻的本地钟点 `HH:MM`。
pub fn clock_hm(t: i64) -> String {
    chrono::DateTime::from_timestamp(t, 0)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_else(|| "--:--".to_string())
}

/// 倒计时文案："3时12分后"、"2天4时后"；`short` 时去掉"后"。
pub fn countdown(resets_at: Option<i64>, now: i64, short: bool) -> String {
    countdown_lang(resets_at, now, short, lang())
}

/// 同 [`countdown`]，但指定语言（测试用）。
pub fn countdown_lang(resets_at: Option<i64>, now: i64, short: bool, l: Lang) -> String {
    let Some(t) = resets_at else { return String::new() };
    let s = t - now;
    if s <= 0 {
        return match l { Lang::Zh => "已重置", Lang::En => "Reset" }.to_string();
    }
    let h = s / 3600;
    let m = (s % 3600) / 60;
    match l {
        Lang::Zh => {
            let suffix = if short { "" } else { "后" };
            if h >= 24 {
                format!("{}天{}时{}", h / 24, h % 24, suffix)
            } else if h > 0 {
                format!("{}时{}分{}", h, m, suffix)
            } else {
                format!("{}分{}", m, suffix)
            }
        }
        Lang::En => {
            if h >= 24 {
                format!("{}d{}h", h / 24, h % 24)
            } else if h > 0 {
                format!("{}h{}m", h, m)
            } else {
                format!("{m}m")
            }
        }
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
    fn reset_clock_text() {
        use chrono::TimeZone;
        // 固定在本地时区的某个正午，避免测试依赖机器时区
        let noon = chrono::Local
            .from_local_datetime(
                &chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap().and_hms_opt(12, 0, 0).unwrap(),
            )
            .unwrap()
            .timestamp();
        let zh = |t: Option<i64>, full| reset_clock_lang(t, noon, full, Lang::Zh);
        let en = |t: Option<i64>, full| reset_clock_lang(t, noon, full, Lang::En);
        assert_eq!(zh(None, false), "—");
        assert_eq!(zh(Some(noon - 1), false), "已重置");
        assert_eq!(en(Some(noon - 1), false), "Reset");
        // 同一天只显示钟点
        assert_eq!(zh(Some(noon + 6 * 3600 + 38 * 60), false), "18:38");
        assert_eq!(zh(Some(noon + 6 * 3600 + 38 * 60), true), "今天18:38");
        assert_eq!(en(Some(noon + 6 * 3600 + 38 * 60), true), "Today 18:38");
        // 明天
        assert_eq!(zh(Some(noon + 24 * 3600), false), "明天12:00");
        assert_eq!(en(Some(noon + 24 * 3600), false), "Tomorrow 12:00");
        // 2026-12-11 是周五；三天后是周一
        let monday = chrono::Local
            .from_local_datetime(&chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap().and_hms_opt(8, 38, 0).unwrap())
            .unwrap()
            .timestamp();
        assert_eq!(zh(Some(monday), false), "周一08:38");
        assert_eq!(en(Some(monday), false), "Mon 08:38");
        // 八天以外用日期
        let far = noon + 8 * 86400;
        assert!(zh(Some(far), false).contains('/'));
        assert!(en(Some(far), false).contains('/'));
    }

    #[test]
    fn countdown_text() {
        let now = 1_000_000i64;
        let zh = |t: Option<i64>, s| countdown_lang(t, now, s, Lang::Zh);
        let en = |t: Option<i64>, s| countdown_lang(t, now, s, Lang::En);
        assert_eq!(zh(Some(now + 3 * 3600 + 12 * 60), false), "3时12分后");
        assert_eq!(zh(Some(now + 3 * 3600 + 12 * 60), true), "3时12分");
        assert_eq!(en(Some(now + 3 * 3600 + 12 * 60), true), "3h12m");
        assert_eq!(zh(Some(now + 2 * 86400 + 4 * 3600), false), "2天4时后");
        assert_eq!(en(Some(now + 2 * 86400 + 4 * 3600), false), "2d4h");
        assert_eq!(zh(Some(now - 10), false), "已重置");
        assert_eq!(en(Some(now - 10), false), "Reset");
        assert_eq!(zh(None, false), "");
    }
}
