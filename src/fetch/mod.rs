//! 查询层：调度线程 + 各供应商的额度查询。
//!
//! 一个后台线程自带 tokio runtime，每秒醒来看哪些供应商到期，逐个查询。
//! 成功 → 更新快照；失败 → 保留上次成功的内容，记录原因；401/403/429/网络错误多退避 10 分钟。

pub mod claude;
pub mod codex;
pub mod deepseek;
pub mod gemini;
pub mod kimi;
pub mod minimax;
pub mod sysproxy;
pub mod volcengine;
pub mod zhipu;

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::model::{
    FetchError, ProviderSnapshot, ProviderUpdate, CLAUDE, CODEX, DEEPSEEK, GEMINI, KIMI,
    MINIMAX, VOLCENGINE, ZHIPU,
};
use crate::store::QuotaCache;
use crate::model::now as unix_now;

/// 各家查询频率（秒）。
pub fn interval_for(id: &str) -> u64 {
    match id {
        CLAUDE | CODEX => 120,
        GEMINI => 60,
        _ => 300, // 国内接口默认 5 分钟
    }
}

/// 出错后的退避（秒）。
const BACKOFF: u64 = 600;

/// 两个共享的 HTTP 客户端：
/// - `http`：正常请求，rustls + gzip，自动跟随代理（环境变量 / 系统代理）。
/// - `local`：仅用于 127.0.0.1 的 Antigravity 本地服务——自签证书 + 明文 HTTP/2。
pub struct Clients {
    pub http: reqwest::Client,
    pub local: reqwest::Client,
}

impl Clients {
    pub fn new() -> Result<Self, String> {
        let mut http = reqwest::Client::builder()
            .user_agent("agent-quota-display/0.1")
            .timeout(Duration::from_secs(15));
        // 系统代理（老版 Python 靠 urllib 自动读取；reqwest 不读 macOS 系统代理，这里补齐）
        if let Some(proxy) = sysproxy::system_proxy() {
            let p = reqwest::Proxy::all(&proxy).map_err(|e| format!("代理地址无效 {proxy}：{e}"))?;
            http = http.proxy(p);
        }
        let http = http.build().map_err(|e| e.to_string())?;
        let local = reqwest::Client::builder()
            .danger_accept_invalid_certs(true) // Antigravity 本地服务用自签证书；只对 127.0.0.1 使用（见 try_conn）
            .http2_prior_knowledge()           // 明文端口只接受 HTTP/2
            .no_proxy()                        // 本机服务绝不能走代理
            .timeout(Duration::from_secs(6))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { http, local })
    }
}

/// Gemini 本地服务连接缓存：上次成功的 (端口, 是否 TLS, 令牌)。
#[derive(Clone)]
pub struct GeminiConn {
    pub port: u16,
    pub tls: bool,
    pub token: String,
}

/// 调度器共享状态：快照 + 强制刷新集合。
pub struct Bus {
    pub snapshots: Mutex<BTreeMap<String, ProviderSnapshot>>,
    pub force: Mutex<HashSet<String>>,
}

impl Bus {
    pub fn new(cache: QuotaCache) -> Self {
        Self { snapshots: Mutex::new(cache.snapshots), force: Mutex::new(HashSet::new()) }
    }

    pub fn force_all(&self) {
        let mut f = self.force.lock().unwrap();
        for id in crate::model::ALL_PROVIDERS {
            f.insert(id.to_string());
        }
    }

    /// 单独刷新某一家（当前右键菜单是全量刷新，保留给未来按格刷新用）。
    #[allow(dead_code)]
    pub fn force_one(&self, id: &str) {
        self.force.lock().unwrap().insert(id.to_string());
    }

    pub fn snapshot_of(&self, id: &str) -> Option<ProviderSnapshot> {
        self.snapshots.lock().unwrap().get(id).cloned()
    }

    fn store(&self, snapshot: ProviderSnapshot) -> ProviderSnapshot {
        self.snapshots.lock().unwrap().insert(snapshot.provider.clone(), snapshot.clone());
        snapshot
    }
}

/// 查询单个供应商（--once 模式与调度线程共用）。
pub async fn fetch_one(
    id: &str,
    cfg: &Config,
    clients: &Clients,
    gemini_conn: &mut Option<GeminiConn>,
) -> Result<ProviderUpdate, FetchError> {
    match id {
        CLAUDE => claude::fetch(cfg, clients).await,
        CODEX => codex::fetch(cfg, clients).await,
        GEMINI => gemini::fetch(cfg, clients, gemini_conn).await,
        ZHIPU => zhipu::fetch(cfg, clients).await,
        KIMI => kimi::fetch(cfg, clients).await,
        MINIMAX => minimax::fetch(cfg, clients).await,
        VOLCENGINE => volcengine::fetch(cfg, clients).await,
        DEEPSEEK => deepseek::fetch(cfg, clients).await,
        other => Err(FetchError::other(format!("未知供应商 {other}"))),
    }
}

/// 启动调度线程。`cfg` 里的配置变化会在几秒内生效（每次循环前重读文件）。
pub fn spawn_scheduler(cfg: Arc<Mutex<Config>>, bus: Arc<Bus>) {
    std::thread::Builder::new()
        .name("quota-fetcher".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("无法启动 tokio runtime：{e}");
                    return;
                }
            };
            let clients = match Clients::new() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("无法创建 HTTP 客户端：{e}");
                    return;
                }
            };
            let mut gemini_conn: Option<GeminiConn> = None;
            let mut next_due: BTreeMap<String, Instant> = BTreeMap::new();
            let mut first = true;

            loop {
                let config = cfg.lock().unwrap().clone();
                // 首轮全部立刻查；之后到期的才查。启动时错开 200ms，避免一窝蜂。
                let mut delay = 0u64;
                for id in crate::model::ALL_PROVIDERS {
                    if !config.provider_enabled(id) {
                        continue;
                    }
                    let forced = bus.force.lock().unwrap().remove(*id);
                    let due = first
                        || forced
                        || next_due
                            .get(*id)
                            .map(|t| Instant::now() >= *t)
                            .unwrap_or(true);
                    if !due {
                        continue;
                    }
                    std::thread::sleep(Duration::from_millis(delay.min(2000)));
                    delay += 200;

                    let started = Instant::now();
                    let result =
                        rt.block_on(fetch_one(id, &config, &clients, &mut gemini_conn));
                    let elapsed = started.elapsed();

                    let interval = interval_for(id);
                    let snapshot = bus
                        .snapshot_of(id)
                        .unwrap_or_else(|| ProviderSnapshot::new(id));
                    let snapshot = match result {
                        Ok(update) => {
                            let mut s = snapshot;
                            s.apply(update.plan, update.content, unix_now());
                            next_due.insert(id.to_string(), Instant::now() + Duration::from_secs(interval));
                            s
                        }
                        Err(e) => {
                            let mut s = snapshot;
                            s.fail(e.msg);
                            let wait = if e.backoff { BACKOFF } else { interval };
                            next_due
                                .insert(id.to_string(), Instant::now() + Duration::from_secs(wait));
                            s
                        }
                    };
                    let _ = elapsed;
                    bus.store(snapshot);
                }
                if first {
                    first = false;
                }
                save_cache(&bus);
                std::thread::sleep(Duration::from_millis(1000));
            }
        })
        .expect("启动查询线程失败");
}

/// 把快照存盘（每次循环一次）。
fn save_cache(bus: &Bus) {
    let map = bus.snapshots.lock().unwrap().clone();
    QuotaCache { snapshots: map }.save();
}

/// 通用 GET + 解析：非 2xx 返回 HTTP 错误（正文截断做提示）。
pub(crate) async fn get_json(
    client: &reqwest::Client,
    url: &str,
    headers: &[(&str, String)],
) -> Result<serde_json::Value, FetchError> {
    let mut req = client.get(url);
    for (k, v) in headers {
        req = req.header(*k, v);
    }
    let resp = req.send().await.map_err(|e| FetchError::network(&e))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(FetchError::http(status.as_u16(), &body));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| FetchError::other(format!("读取响应失败：{e}")))?;
    serde_json::from_str(&text).map_err(|e| FetchError::other(format!("响应不是 JSON：{e}")))
}
