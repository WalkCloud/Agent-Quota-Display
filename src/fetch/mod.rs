//! 查询层：调度线程 + 各供应商的额度查询。
//!
//! 一个后台线程自带 tokio runtime，每秒醒来看哪些供应商到期，到期的**并发**查询
//! （慢的一家不会挡住别人）。成功 → 更新快照；失败 → 保留上次成功的内容，记录原因。
//! 网络超时这类临时故障：当场重试两次，仍失败 45 秒后再试；只有 401/403/429 才退避 10 分钟。
//!
//! 程序不做任何代理判断或设置：直连也好、TUN 也好、系统代理也好，都由系统决定。

pub mod bailian;
pub mod claude;
pub mod codex;
pub mod deepseek;
pub mod gemini;
pub mod grok;
pub mod kimi;
pub mod minimax;
pub mod mistral;
pub mod volcengine;
pub mod wallet;
pub mod zhipu;

use crate::i18n::tr;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::model::{
    Content, FetchError, ProviderSnapshot, ProviderUpdate, BAILIAN, CLAUDE, CODEX, DEEPSEEK, GEMINI,
    GROK, KIMI, LOW_REMAINING_PCT, MIMO, MINIMAX, MISTRAL, NOVITA, OPENROUTER, SILICONFLOW, STEPFUN,
    VOLCENGINE, ZHIPU,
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

/// 鉴权失败 / 限流后的退避（秒）。
const BACKOFF: u64 = 600;

/// 临时网络故障后的重试间隔（秒）。
const RETRY_TRANSIENT: u64 = 45;

/// 接近用完时的查询间隔（秒）：额度耗尽后小组件要尽快反映，不能等满常规间隔还显示旧值。
const NEAR_CAP_INTERVAL: u64 = 30;

/// 实际查询间隔：任一窗口剩余 ≤ 告急阈值时加密到 [`NEAR_CAP_INTERVAL`]，否则用常规间隔。
fn poll_interval(id: &str, snap: &ProviderSnapshot) -> u64 {
    let base = interval_for(id);
    let near = match &snap.content {
        Content::Windows { windows } => {
            let now = unix_now();
            windows.iter().any(|w| w.remaining_pct(now) <= LOW_REMAINING_PCT)
        }
        _ => false,
    };
    if near { base.min(NEAR_CAP_INTERVAL) } else { base }
}

/// 两个共享的 HTTP 客户端：
/// - `http`：正常请求，rustls + gzip。
/// - `local`：仅用于 127.0.0.1 的 Antigravity 本地服务——自签证书 + 明文 HTTP/2。
#[derive(Clone)]
pub struct Clients {
    pub http: reqwest::Client,
    pub local: reqwest::Client,
}

impl Clients {
    /// 程序不做任何代理设置：该走代理还是直连由系统决定（TUN 模式下无感）。
    pub fn new() -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("agent-quota-display/", env!("CARGO_PKG_VERSION")))
            // 超时给得宽：ChatGPT / Claude 的接口时快时慢，慢了就等它，另有重试兜底
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        let local = reqwest::Client::builder()
            .danger_accept_invalid_certs(true) // Antigravity 本地服务用自签证书；只对 127.0.0.1 使用（见 try_conn）
            .http2_prior_knowledge()           // 明文端口只接受 HTTP/2
            .no_proxy()                        // 本机服务绝不能绕出去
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

    fn store(&self, snapshot: ProviderSnapshot) {
        self.snapshots
            .lock()
            .unwrap()
            .insert(snapshot.provider.clone(), snapshot);
    }
}

/// 查询单个供应商（--once 模式与调度线程共用）。
pub async fn fetch_one(
    id: &str,
    cfg: &Config,
    clients: &Clients,
    gemini_conn: &Mutex<Option<GeminiConn>>,
) -> Result<ProviderUpdate, FetchError> {
    match id {
        CLAUDE => claude::fetch(cfg, clients).await,
        CODEX => codex::fetch(cfg, clients).await,
        GEMINI => gemini::fetch(cfg, clients, gemini_conn).await,
        GROK => grok::fetch(cfg, clients).await,
        ZHIPU => zhipu::fetch(cfg, clients).await,
        KIMI => kimi::fetch(cfg, clients).await,
        MINIMAX => minimax::fetch(cfg, clients).await,
        VOLCENGINE => volcengine::fetch(cfg, clients).await,
        BAILIAN => bailian::fetch(cfg, clients).await,
        SILICONFLOW => wallet::siliconflow(cfg, clients).await,
        OPENROUTER => wallet::openrouter(cfg, clients).await,
        STEPFUN => wallet::stepfun(cfg, clients).await,
        NOVITA => wallet::novita(cfg, clients).await,
        MIMO => wallet::mimo(cfg, clients).await,
        MISTRAL => mistral::fetch(cfg, clients).await,
        DEEPSEEK => deepseek::fetch(cfg, clients).await,
        other => Err(FetchError::other(format!("{}{other}", tr("未知供应商 ", "Unknown provider ")))),
    }
}

/// 查一次；遇到临时网络故障（超时、连接被重置）隔一下再试，最多共 `ATTEMPTS` 次。
/// 鉴权失败、返回格式不对这类重试也没用的错误直接返回。
pub async fn fetch_with_retry(
    id: &str,
    cfg: &Config,
    clients: &Clients,
    gemini_conn: &Mutex<Option<GeminiConn>>,
) -> Result<ProviderUpdate, FetchError> {
    const ATTEMPTS: usize = 3;
    let mut last: Option<FetchError> = None;
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
        match fetch_one(id, cfg, clients, gemini_conn).await {
            Ok(update) => return Ok(update),
            Err(e) if e.transient => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| FetchError::other(tr("未知错误", "Unknown error"))))
}

/// 并发查完这一批到期的供应商，结果按传入顺序返回。
/// 任何一家卡住（比如代理很慢）都不会拖住其它几家。
async fn fetch_concurrent(
    due: &[&'static str],
    cfg: &Config,
    clients: &Arc<Clients>,
    gemini_conn: &Arc<Mutex<Option<GeminiConn>>>,
) -> Vec<(&'static str, Result<ProviderUpdate, FetchError>)> {
    let mut set = tokio::task::JoinSet::new();
    for id in due {
        let id: &'static str = id;
        let cfg = cfg.clone();
        let clients = Arc::clone(clients);
        let gemini_conn = Arc::clone(gemini_conn);
        set.spawn(async move {
            let result = fetch_with_retry(id, &cfg, &clients, &gemini_conn).await;
            (id, result)
        });
    }
    let mut out = Vec::with_capacity(due.len());
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(item) => out.push(item),
            Err(e) => eprintln!("查询任务异常退出：{e}"),
        }
    }
    out.sort_by_key(|(id, _)| *id);
    out
}

/// 启动调度线程。配置文件改动由界面线程热加载后写回 `cfg`，这里每轮循环都重新取一份，
/// 所以最长一秒后生效。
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
                Ok(c) => Arc::new(c),
                Err(e) => {
                    eprintln!("无法创建 HTTP 客户端：{e}");
                    return;
                }
            };
            let gemini_conn: Arc<Mutex<Option<GeminiConn>>> = Arc::default();
            let mut next_due: BTreeMap<String, Instant> = BTreeMap::new();
            let mut first = true;

            loop {
                let config = cfg.lock().unwrap().clone();

                // 首轮全部立刻查；之后只有到期 / 被手动刷新的才查
                let forced: HashSet<String> = std::mem::take(&mut *bus.force.lock().unwrap());
                let due: Vec<&'static str> = crate::model::ALL_PROVIDERS
                    .iter()
                    .copied()
                    .filter(|id| config.provider_enabled(id))
                    .filter(|id| {
                        first
                            || forced.contains(*id)
                            || next_due.get(*id).is_none_or(|t| Instant::now() >= *t)
                    })
                    .collect();
                first = false;

                if !due.is_empty() {
                    let results =
                        rt.block_on(fetch_concurrent(&due, &config, &clients, &gemini_conn));
                    for (id, result) in results {
                        let (backoff, transient) = match &result {
                            Ok(_) => (false, false),
                            Err(e) => (e.backoff, e.transient),
                        };
                        let snapshot = bus
                            .snapshot_of(id)
                            .unwrap_or_else(|| ProviderSnapshot::new(id));
                        let snapshot = match result {
                            Ok(update) => {
                                let mut s = snapshot;
                                s.apply(update.plan, update.content, unix_now());
                                s
                            }
                            Err(e) => {
                                let mut s = snapshot;
                                s.fail(e.msg);
                                s
                            }
                        };
                        let wait = if backoff {
                            BACKOFF
                        } else if transient {
                            RETRY_TRANSIENT
                        } else {
                            poll_interval(id, &snapshot)
                        };
                        next_due.insert(id.to_string(), Instant::now() + Duration::from_secs(wait));
                        bus.store(snapshot);
                    }
                    save_cache(&bus);
                }
                std::thread::sleep(Duration::from_millis(1000));
            }
        })
        .expect("启动查询线程失败");
}

/// 把快照存盘（每轮查询后一次）。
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
        .map_err(|e| FetchError::other(format!("{}{e}", tr("读取响应失败：", "Failed to read the response: "))))?;
    serde_json::from_str(&text).map_err(|e| FetchError::other(format!("{}{e}", tr("响应不是 JSON：", "Response is not JSON: "))))
}
