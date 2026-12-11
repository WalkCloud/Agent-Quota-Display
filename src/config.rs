//! 配置：~/.agent-quota-display/config.toml
//!
//! 所有 API Key 都只存在这个文件里（由你自己填写），不会去读其他应用里保存的 Key。

use std::path::PathBuf;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

/// 数据目录。
pub fn data_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".agent-quota-display")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.toml")
}

pub fn cache_path() -> PathBuf {
    data_dir().join("quota.json")
}

pub fn position_path() -> PathBuf {
    data_dir().join("position.json")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayCfg {
    /// 每行几个单元格。0 = 自动（≤5 家单行，更多则每行 4 个）。
    pub columns: usize,
    /// 固定显示哪些供应商（按此顺序）。留空 = 显示所有 enabled 的供应商。
    pub show: Vec<String>,
    /// 整体缩放（1.0 = 跟随系统）。屏幕分辨率高、觉得字小时调大，如 1.25 / 1.5。
    pub zoom: f32,
    /// 主题：auto = 随时间（6:00–18:00 白天，其余黑夜）；dark / light 强制。
    pub theme: String,
}

impl Default for DisplayCfg {
    fn default() -> Self {
        Self { columns: 0, show: Vec::new(), zoom: 1.0, theme: "auto".to_string() }
    }
}

impl DisplayCfg {
    /// 缩放倍数，限制在合理范围（填 0 或负数按 1.0 处理）。
    pub fn zoom_factor(&self) -> f32 {
        if self.zoom.is_finite() && self.zoom > 0.0 { self.zoom.clamp(0.5, 3.0) } else { 1.0 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaudeCfg {
    pub enabled: bool,
}
impl Default for ClaudeCfg {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CodexCfg {
    pub enabled: bool,
}
impl Default for CodexCfg {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeminiCfg {
    pub enabled: bool,
}
impl Default for GeminiCfg {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// 通用的「API Key + 站点」配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct KeySiteCfg {
    pub enabled: bool,
    pub api_key: String,
    /// cn / en
    pub site: String,
}
impl Default for KeySiteCfg {
    fn default() -> Self {
        Self { enabled: false, api_key: String::new(), site: "cn".to_string() }
    }
}

impl KeySiteCfg {
    pub fn has_key(&self) -> bool {
        !self.api_key.trim().is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ZhipuCfg {
    pub enabled: bool,
    pub api_key: String,
    /// cn = open.bigmodel.cn（国内），en = api.z.ai（国际）
    pub site: String,
    /// 团队版才需要：组织 / 项目 id（作为请求头发送）。个人版留空。
    pub team_organization: String,
    pub team_project: String,
}
impl Default for ZhipuCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            api_key: String::new(),
            site: "cn".to_string(),
            team_organization: String::new(),
            team_project: String::new(),
        }
    }
}

impl ZhipuCfg {
    pub fn has_key(&self) -> bool {
        !self.api_key.trim().is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VolcCfg {
    pub enabled: bool,
    /// 火山引擎控制台的 AccessKey ID / Secret（不是推理 API Key）。
    pub access_key_id: String,
    pub secret_access_key: String,
    pub region: String,
}
impl Default for VolcCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            access_key_id: String::new(),
            secret_access_key: String::new(),
            region: "cn-beijing".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct Config {
    pub display: DisplayCfg,
    pub claude: ClaudeCfg,
    pub codex: CodexCfg,
    pub gemini: GeminiCfg,
    pub zhipu: ZhipuCfg,
    pub kimi: KeySiteCfg,
    pub minimax: KeySiteCfg,
    pub volcengine: VolcCfg,
    pub bailian: VolcCfg,
    pub siliconflow: KeySiteCfg,
    pub openrouter: KeySiteCfg,
    pub stepfun: KeySiteCfg,
    pub novita: KeySiteCfg,
    pub mimo: KeySiteCfg,
    pub mistral: KeySiteCfg,
    pub deepseek: KeySiteCfg,
}


impl Config {
    pub fn provider_enabled(&self, id: &str) -> bool {
        match id {
            crate::model::CLAUDE => self.claude.enabled,
            crate::model::CODEX => self.codex.enabled,
            crate::model::GEMINI => self.gemini.enabled,
            crate::model::ZHIPU => self.zhipu.enabled && self.zhipu.has_key(),
            crate::model::KIMI => self.kimi.enabled && self.kimi.has_key(),
            crate::model::MINIMAX => self.minimax.enabled && self.minimax.has_key(),
            crate::model::VOLCENGINE => {
                self.volcengine.enabled
                    && !self.volcengine.access_key_id.trim().is_empty()
                    && !self.volcengine.secret_access_key.trim().is_empty()
            }
            crate::model::BAILIAN => {
                self.bailian.enabled
                    && !self.bailian.access_key_id.trim().is_empty()
                    && !self.bailian.secret_access_key.trim().is_empty()
            }
            crate::model::SILICONFLOW => self.siliconflow.enabled && self.siliconflow.has_key(),
            crate::model::OPENROUTER => self.openrouter.enabled && self.openrouter.has_key(),
            crate::model::STEPFUN => self.stepfun.enabled && self.stepfun.has_key(),
            crate::model::NOVITA => self.novita.enabled && self.novita.has_key(),
            crate::model::MIMO => self.mimo.enabled && self.mimo.has_key(),
            crate::model::MISTRAL => self.mistral.enabled && self.mistral.has_key(),
            crate::model::DEEPSEEK => self.deepseek.enabled && self.deepseek.has_key(),
            _ => false,
        }
    }

    /// 要展示的供应商 id（按顺序）。display.show 优先，否则全部 enabled 的。
    pub fn shown_providers(&self) -> Vec<String> {
        if !self.display.show.is_empty() {
            return self.display.show.iter().map(|s| s.trim().to_lowercase()).collect();
        }
        crate::model::ALL_PROVIDERS
            .iter()
            .filter(|id| self.provider_enabled(id))
            .map(|s| s.to_string())
            .collect()
    }
}

/// 首次运行时写入的带注释配置模板。
pub const CONFIG_TEMPLATE: &str = r#"# Agent-Quota-Display 配置
# 所有 Key 只存在这个文件里，程序不会去读其他应用里保存的 Key。
# 改完保存即可，小组件几秒内自动生效。

[display]
# 每行几个单元格；0 = 自动（≤5 家单行，更多每行 4 个）
columns = 0
# 固定显示哪些供应商（按此顺序），例如 ["zhipu", "codex"]；留空 = 全部启用的都显示
show = []
# 整体大小；1.0 = 跟随系统缩放。屏幕分辨率高、觉得字小时可以调大，例如 1.25
zoom = 1.0
# 主题：auto = 随时间切换白天/黑夜（6:00–18:00 白天）；dark / light 强制
theme = "auto"


# ── 官方 CLI 账号（不用填 Key，程序自己读 Claude Code / Codex / Antigravity 的登录）──

[claude]
enabled = true
[codex]
enabled = true
[gemini]
enabled = true

# ── 国内 Coding Plan / 余额（把你的 API Key 填到引号里）──

# 智谱 GLM Coding Plan：Key 形如 "xxxxxxxx.yyyyyyyy"，在 https://open.bigmodel.cn → 账户 → API Keys 创建
[zhipu]
enabled = false
api_key = ""
site = "cn"          # cn = 国内站 open.bigmodel.cn；en = 国际站 api.z.ai
team_organization = ""   # 团队版才填（管理控制台里的组织 ID）
team_project = ""        # 团队版才填（项目 ID）

# Kimi For Coding（月之暗面）：https://platform.moonshot.cnconsole 里创建 Key
[kimi]
enabled = false
api_key = ""
site = "cn"          # cn = api.kimi.com；en = api.kimi.ai

# MiniMax Coding Plan：https://platform.minimaxi.com 创建 Key
[minimax]
enabled = false
api_key = ""
site = "cn"          # cn = api.minimaxi.com；en = api.minimax.io

# 火山方舟 Coding / Agent Plan：注意这里填的是火山引擎控制台「API 访问密钥」
# （AccessKey ID + Secret Access Key， volcano 控制台右上角 → 密钥管理），不是推理 Key
[volcengine]
enabled = false
access_key_id = ""
secret_access_key = ""
region = "cn-beijing"

# 阿里云百炼 Token Plan（个人版）：填控制台 AccessKey ID / Secret（不是推理 Key）。
# RAM 子账号需主账号额外授权 modelstudio:GenerateCLIAccessToken 与 Token Plan 只读权限
[bailian]
enabled = false
access_key_id = ""
secret_access_key = ""
region = "cn-beijing"   # cn-beijing 国内；ap-southeast-1 新加坡

# 硅基流动 SiliconFlow（余额）：https://cloud.siliconflow.cn 创建 Key
[siliconflow]
enabled = false
api_key = ""
site = "cn"          # cn = api.siliconflow.cn；en = api.siliconflow.com

# OpenRouter（余额 = total_credits - total_usage）：https://openrouter.ai 创建 Key
[openrouter]
enabled = false
api_key = ""

# 阶跃 StepFun（余额）：https://platform.stepfun.com 创建 Key
[stepfun]
enabled = false
api_key = ""
site = "cn"          # cn = api.stepfun.com；en = api.stepfun.ai

# Novita AI（余额）：https://novita.ai 创建 Key
[novita]
enabled = false
api_key = ""

# 小米 MiMo：sk- Key 查余额；tp- Key 查 Token Plan 积分包（自动识别）
[mimo]
enabled = false
api_key = ""

# Mistral（Vibe / API 预算套餐）：https://console.mistral.ai 创建 Key
[mistral]
enabled = false
api_key = ""

# DeepSeek（按量付费余额）：https://platform.deepseek.com 创建 Key
[deepseek]
enabled = false
api_key = ""
"#;

impl Config {
    /// 读取配置；文件不存在时写模板再读。文件损坏时回退默认值。
    pub fn load_or_create() -> (Self, String) {
        let path = config_path();
        if !path.exists() {
            let _ = std::fs::create_dir_all(data_dir());
            let _ = std::fs::write(&path, CONFIG_TEMPLATE);
        }
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str(&text) {
                Ok(cfg) => (cfg, String::new()),
                Err(e) => (Self::default(), format!("config.toml 解析失败：{e}")),
            },
            Err(e) => (Self::default(), format!("config.toml 读取失败：{e}")),
        }
    }
}

/// UI / 调度线程共享的配置。
#[allow(dead_code)]
pub type SharedConfig = std::sync::Arc<RwLock<Config>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses_and_defaults_enabled_official_only() {
        let cfg: Config = toml::from_str(CONFIG_TEMPLATE).expect("模板必须能解析");
        assert!(cfg.claude.enabled && cfg.codex.enabled && cfg.gemini.enabled);
        assert!(!cfg.zhipu.enabled);
        assert_eq!(cfg.shown_providers(), vec!["claude", "codex", "gemini"]);
    }

    #[test]
    fn mainland_requires_key() {
        let text = r#"
[zhipu]
enabled = true
api_key = ""
[deepseek]
enabled = true
api_key = "sk-1"
"#;
        let cfg: Config = toml::from_str(text).unwrap();
        assert!(!cfg.provider_enabled("zhipu"), "没填 Key 不应显示");
        assert!(cfg.provider_enabled("deepseek"));
        assert_eq!(cfg.shown_providers(), vec!["claude", "codex", "gemini", "deepseek"]);
    }

    #[test]
    fn show_overrides_order() {
        let text = r#"
[display]
show = ["zhipu", "codex"]
[zhipu]
enabled = true
api_key = "k"
"#;
        let cfg: Config = toml::from_str(text).unwrap();
        assert_eq!(cfg.shown_providers(), vec!["zhipu", "codex"]);
    }

    #[test]
    fn old_config_without_new_sections_still_loads() {
        // 老版本的 config.toml 没有 display.zoom，必须还能用
        let text = r#"
[display]
columns = 0
[zhipu]
enabled = true
api_key = "k"
"#;
        let cfg: Config = toml::from_str(text).unwrap();
        assert!((cfg.display.zoom - 1.0).abs() < 1e-6);
    }
}
