//! 归一化的额度数据模型：所有供应商的查询结果都转成同一结构，界面只认这一层。

use serde::{Deserialize, Serialize};

/// 供应商 id（也是 config.toml 里的节名）。
pub const CLAUDE: &str = "claude";
pub const CODEX: &str = "codex";
pub const GEMINI: &str = "gemini";
pub const GROK: &str = "grok";
pub const ZHIPU: &str = "zhipu";
pub const KIMI: &str = "kimi";
pub const MINIMAX: &str = "minimax";
pub const VOLCENGINE: &str = "volcengine";
pub const BAILIAN: &str = "bailian";
pub const SILICONFLOW: &str = "siliconflow";
pub const OPENROUTER: &str = "openrouter";
pub const STEPFUN: &str = "stepfun";
pub const NOVITA: &str = "novita";
pub const MIMO: &str = "mimo";
pub const MISTRAL: &str = "mistral";
pub const DEEPSEEK: &str = "deepseek";

/// 默认展示顺序（有配置 `display.show` 时按配置来）。
pub const ALL_PROVIDERS: &[&str] = &[
    CLAUDE, CODEX, GEMINI, GROK, ZHIPU, KIMI, MINIMAX, VOLCENGINE, BAILIAN, SILICONFLOW, OPENROUTER,
    STEPFUN, NOVITA, MIMO, MISTRAL, DEEPSEEK,
];

/// 剩余 ≤ 这个百分比算告急（弧变红、查询加密）。
pub const LOW_REMAINING_PCT: f64 = 20.0;

/// 窗口 key 的约定值。界面把 `five_hour` 画进圆环上弧、`weekly` 画进下弧，
/// 其余窗口只在悬停明细里列出。
pub const KEY_FIVE_HOUR: &str = "five_hour";
pub const KEY_WEEKLY: &str = "weekly";
pub const KEY_MONTHLY: &str = "monthly";

/// 一个额度窗口：已用百分比 + 重置时间。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WindowQuota {
    pub key: String,
    pub label: String,
    /// 已用百分比（0–100）。剩余 = 100 - used。
    pub used_pct: f64,
    /// Unix 秒；None = 无重置时间。
    #[serde(default)]
    pub resets_at: Option<i64>,
}

impl WindowQuota {
    pub fn new(key: &str, label: &str, used_pct: f64, resets_at: Option<i64>) -> Self {
        Self { key: key.to_string(), label: label.to_string(), used_pct, resets_at }
    }

    /// 剩余百分比（0–100）。重置时间已过视为满额。
    pub fn remaining_pct(&self, now: i64) -> f64 {
        if let Some(t) = self.resets_at
            && now >= t {
                return 100.0;
            }
        (100.0 - self.used_pct).clamp(0.0, 100.0)
    }
}

/// 余额型（按量付费）：没有窗口，只有金额。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Balance {
    pub amount: f64,
    pub currency: String,
}

/// 一个供应商查到的内容。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Content {
    Windows { windows: Vec<WindowQuota> },
    Balance(Balance),
    /// 还没有拿到数据（刚装好 / 未配置 Key）。
    Empty,
}

/// 单个供应商的展示快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderSnapshot {
    pub provider: String,
    /// 最近一次成功查询的 Unix 秒。
    #[serde(default)]
    pub updated: Option<i64>,
    /// 套餐档位（如智谱的 "max"、Codex 的 "plus"）。
    #[serde(default)]
    pub plan: Option<String>,
    pub content: Content,
    /// 最近一次失败的原因（显示在悬停明细里，不含任何密钥）。
    #[serde(default)]
    pub error: Option<String>,
}

impl ProviderSnapshot {
    pub fn new(provider: &str) -> Self {
        Self {
            provider: provider.to_string(),
            updated: None,
            plan: None,
            content: Content::Empty,
            error: None,
        }
    }

    /// 查询成功：更新内容、清掉错误。
    pub fn apply(&mut self, plan: Option<String>, content: Content, now: i64) {
        self.updated = Some(now);
        self.plan = plan.or(self.plan.take());
        self.content = content;
        self.error = None;
    }

    /// 查询失败：保留上次成功的内容，只记录原因。
    pub fn fail(&mut self, msg: String) {
        self.error = Some(msg);
    }

    /// 界面取窗口的辅助：按 key 找。
    pub fn window(&self, key: &str) -> Option<&WindowQuota> {
        match &self.content {
            Content::Windows { windows } => windows.iter().find(|w| w.key == key),
            _ => None,
        }
    }

    /// 除 5h / 周之外的其他窗口（悬停明细里列出）。
    pub fn extra_windows(&self) -> Vec<&WindowQuota> {
        match &self.content {
            Content::Windows { windows } => windows
                .iter()
                .filter(|w| w.key != KEY_FIVE_HOUR && w.key != KEY_WEEKLY)
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// 供应商查询成功后返回的更新。
pub struct ProviderUpdate {
    pub plan: Option<String>,
    pub content: Content,
}

/// 查询失败。
/// - `backoff`：鉴权失败 / 限流，值得退避一阵（10 分钟）。
/// - `transient`：网络超时、连接被重置这类临时故障——当场重试，稍后再查，不要久等。
#[derive(Debug)]
pub struct FetchError {
    pub msg: String,
    pub backoff: bool,
    pub transient: bool,
}

impl FetchError {
    pub fn other(msg: impl Into<String>) -> Self {
        Self { msg: msg.into(), backoff: false, transient: false }
    }

    pub fn auth(msg: impl Into<String>) -> Self {
        Self { msg: msg.into(), backoff: true, transient: false }
    }

    /// 带 HTTP 状态码的错误：401/403/429 触发退避；408 / 5xx 是临时故障。
    pub fn http(status: u16, body_hint: &str) -> Self {
        let truncated: String = body_hint.chars().take(160).collect();
        Self {
            msg: format!("HTTP {status} {truncated}"),
            backoff: matches!(status, 401 | 403 | 429),
            transient: status == 408 || status >= 500,
        }
    }

    /// 带完整错误源链的网络错误（reqwest 的根因在 source() 里）。
    pub fn network(err: &(impl std::error::Error + ?Sized)) -> Self {
        let mut msg = err.to_string();
        let mut src = err.source();
        while let Some(e) = src {
            msg.push_str(&format!("（原因：{e}）"));
            src = e.source();
        }
        Self { msg: format!("{} {msg}", crate::i18n::tr("网络错误", "Network error")), backoff: false, transient: true }
    }
}

/// 当前时间（Unix 秒）。
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
