//! 全局应用状态。

use arc_swap::ArcSwap;
use sqlx::PgPool;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::auth::JwtService;
use crate::auth::TrustedProxyNets;
use crate::cache::EntityCache;
use crate::config::{ConfigFile, HotConfig};
use crate::crypto::Crypto;
use crate::limit::{QuotaCache, RateLimiter};
use crate::metrics::Metrics;
use crate::routing::Breaker;
use crate::settings::SettingsEngine;
use crate::upstream::ClientPools;

/// 管理会话 session_version 短缓存：减少每个管理请求一次 DB 查询；
/// 本地改密/登出/TOTP 变更时主动失效，外部变更最长 5 秒生效。
pub struct SessionVersionCache {
    inner: Mutex<std::collections::HashMap<String, (i32, Instant)>>,
}

impl SessionVersionCache {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(std::collections::HashMap::new()),
        }
    }

    pub fn get(&self, username: &str, ttl: Duration) -> Option<i32> {
        let map = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        map.get(username)
            .filter(|(_, at)| at.elapsed() < ttl)
            .map(|(v, _)| *v)
    }

    pub fn put(&self, username: &str, version: i32) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(username.to_string(), (version, Instant::now()));
    }

    pub fn remove(&self, username: &str) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(username);
    }
}

impl Default for SessionVersionCache {
    fn default() -> Self {
        Self::new()
    }
}

pub struct AppState {
    pub db: PgPool,
    /// 热配置（ArcSwap 无锁读；YAML 热加载或 UI 保存后原子替换）
    pub hot: Arc<ArcSwap<HotConfig>>,
    /// system_settings 持久化与优先级引擎
    pub settings: SettingsEngine,
    /// 业务实体内存快照（api_keys/upstreams/routes/proxies；请求路径零 DB 查询）
    pub cache: EntityCache,
    /// RPM 滑窗限流器
    pub limiter: RateLimiter,
    /// 用量上限判定缓存
    pub quota_cache: QuotaCache,
    /// 上游熔断器
    pub breaker: Breaker,
    /// 上游凭证失效守卫（token 失效：内存隔离 + 后台可见，见 upstream::cred）
    pub cred_guard: crate::upstream::cred::AuthGuard,
    /// Key 级粘性路由表（gateway.sticky_routing 开启时生效）
    pub sticky: crate::routing::StickyMap,
    /// 上游 HTTP 客户端池（按代理/直连分池）
    pub client_pools: ClientPools,
    /// Codex token 刷新 single-flight 锁表（per-upstream）
    pub codex_locks: crate::upstream::codex::CodexLockTable,
    /// 额度快照写入节流表（per-upstream：最近写入时间 + 内容指纹）
    pub quota_last: crate::upstream::quota::QuotaThrottle,
    /// 最近一次加载的 YAML 配置（供 /api/config 导出）
    pub file_config: std::sync::RwLock<ConfigFile>,
    /// 预解析后的可信代理网段（配置更新时同步刷新，避免每请求解析 CIDR）
    pub trusted_nets: ArcSwap<TrustedProxyNets>,
    /// 管理会话版本短缓存
    pub session_versions: SessionVersionCache,
    pub config_path: PathBuf,
    /// 管理会话 Cookie 的 SameSite 策略（启动时从配置固化）
    pub cookie_same_site: String,
    pub crypto: Crypto,
    pub jwt: JwtService,
    pub metrics: Metrics,
    ///  日志统计出口句柄（非阻塞记账）。
    pub log_sink: crate::logging::LogSink,
    pub version: &'static str,
    pub started_at: chrono::DateTime<chrono::Utc>,
}

impl AppState {
    /// 原子更新内存中的文件配置并同步刷新派生的可信代理网段缓存。
    pub fn set_file_config(&self, cfg: ConfigFile) {
        self.trusted_nets.store(Arc::new(TrustedProxyNets::parse(
            &cfg.server.trusted_proxies,
        )));
        *self.file_config.write().unwrap_or_else(|p| p.into_inner()) = cfg;
    }

    /// 「自动禁用」（熔断）当前是否对某上游生效：全局总开关
    /// `gateway.auto_disable_upstreams` 开启 **且** 渠道未显式关闭
    /// （`extra.auto_disable=false`）。为 false 时该渠道失败不计连续失败、不冷却、
    /// 不写 `disabled_by='auto'`（手动禁用仍优先）。
    pub fn auto_disable_active(&self, up: &crate::entities::UpstreamRow) -> bool {
        self.hot.load().gateway.auto_disable_upstreams && up.auto_disable_allowed()
    }

    /// 「渠道自动禁用」总开关由开转关时的联动清理：立即解除全部历史自动禁用
    /// （`disabled_by='auto'` → NULL，清冷却与连续失败计数）并清内存熔断状态，
    /// 这些渠道随即回到候选池；否则要等各自首个成功请求才刷新状态与标签。
    /// 返回解除的渠道数。
    pub async fn clear_auto_disabled_upstreams(&self) -> Result<u64, sqlx::Error> {
        let ids: Vec<uuid::Uuid> = sqlx::query_scalar(
            "UPDATE upstreams SET disabled_by=NULL, cooldown_until=NULL, consecutive_failures=0, \
             updated_at=now() WHERE disabled_by='auto' RETURNING id",
        )
        .fetch_all(&self.db)
        .await?;
        for id in &ids {
            self.breaker.reset(*id);
        }
        if !ids.is_empty() {
            if let Err(e) = self.cache.reload_upstreams(&self.db, &self.crypto).await {
                tracing::warn!(error = %e, "解除自动禁用后刷新实体快照失败");
            }
        }
        Ok(ids.len() as u64)
    }

    /// 记录上游凭证失效（token 失效四项之②③）：内存守卫立即生效（后续请求跳过该上游），
    /// 内容有变化时异步把详情写入 `upstreams.extra.auth_state`（同一次失效期内不重复写库）。
    pub fn mark_auth_failure(&self, id: uuid::Uuid, failure: crate::upstream::cred::AuthFailure) {
        if !self.cred_guard.mark(id, failure.clone()) {
            return;
        }
        let db = self.db.clone();
        tokio::spawn(async move {
            if let Err(e) = crate::upstream::cred::store(&db, id, &failure).await {
                tracing::debug!(upstream = %id, error = %e, "写入凭证失效状态失败（不影响主链路）");
            }
        });
    }

    /// 清除凭证失效标记（凭证更新 / 请求或探测成功）：内存立即清，库里异步清。
    ///
    /// 返回内存中此前是否存在标记；库清理按需触发（无标记则不动 DB）。
    pub fn clear_auth_failure(&self, id: uuid::Uuid) -> bool {
        let had_live = self.cred_guard.clear(&id);
        if !had_live {
            return false;
        }
        let db = self.db.clone();
        tokio::spawn(async move {
            if let Err(e) = crate::upstream::cred::clear_stored(&db, id).await {
                tracing::debug!(upstream = %id, error = %e, "清除凭证失效状态失败");
            }
        });
        true
    }
}
