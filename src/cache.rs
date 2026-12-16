//! 业务实体内存快照（DB 为事实源 + ArcSwap<Snapshot> + 写路径失效刷新）。
//!
//! 请求路径只读快照（零 DB 查询）；管理 API 写成功后先提交 DB 再按表刷新快照。
//! 快照内实体与集合均为 Arc 包装：快照复制、单上游额度更新和增量刷新只做引用计数，
//! 不触发全量实体深拷贝。极端竞态下最多读到一次旧值，可接受。

use arc_swap::ArcSwap;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

use crate::crypto::Crypto;
use crate::entities::{ApiKeyRow, ModelAliasRow, ModelRouteRow, ProxyRow, UpstreamRow};
use crate::routing::RouteIndex;

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// key_hash(sha256 hex) → ApiKeyRow
    pub api_keys: Arc<HashMap<String, Arc<ApiKeyRow>>>,
    pub upstreams: Arc<HashMap<Uuid, Arc<UpstreamRow>>>,
    /// name → id 索引
    pub upstream_ids: Arc<HashMap<String, Uuid>>,
    pub routes: Arc<Vec<Arc<ModelRouteRow>>>,
    /// routes 的预构建匹配索引（精确 pattern 哈希 + 通配列表）
    pub route_index: Arc<RouteIndex>,
    pub proxies: Arc<HashMap<Uuid, Arc<ProxyRow>>>,
    /// alias → ModelAliasRow（含禁用项；使用处自行判 enabled）
    pub aliases: Arc<HashMap<String, Arc<ModelAliasRow>>>,
}

pub struct EntityCache {
    inner: ArcSwap<Snapshot>,
    /// 串行化写者（reload/额度更新），避免并发读-改-写覆盖彼此更新；读路径不经过此锁。
    write_lock: Mutex<()>,
}

impl EntityCache {
    pub fn new() -> Self {
        Self {
            inner: ArcSwap::from_pointee(Snapshot::default()),
            write_lock: Mutex::new(()),
        }
    }

    /// 读取当前快照（请求路径用，无锁读）。
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.inner.load_full()
    }

    /// 在写锁保护下基于当前快照做轻量复制（字段均为 Arc）并原子替换。
    fn update_with(&self, f: impl FnOnce(&mut Snapshot)) {
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = self.inner.load_full();
        let mut snap = (*current).clone();
        f(&mut snap);
        self.inner.store(Arc::new(snap));
    }

    /// 更新单个上游的 `extra.quota` 快照（额度探测成功后调用，避免全量 reload）。
    /// 只浅拷贝 upstreams map 和单个 UpstreamRow，其余集合共享原 Arc。
    pub fn update_upstream_quota(&self, id: Uuid, quota: serde_json::Value) {
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = self.inner.load_full();
        let Some(up) = current.upstreams.get(&id) else {
            return;
        };
        let mut new_up = (**up).clone();
        if !new_up.extra.is_object() {
            new_up.extra = serde_json::json!({});
        }
        if let Some(obj) = new_up.extra.as_object_mut() {
            obj.insert("quota".into(), quota);
        }
        new_up.rebuild_derived();
        let mut upstreams = (*current.upstreams).clone();
        upstreams.insert(id, Arc::new(new_up));
        let snap = Snapshot {
            upstreams: Arc::new(upstreams),
            ..(*current).clone()
        };
        self.inner.store(Arc::new(snap));
    }

    /// 从 DB 全量加载并原子替换快照（api_key/代理密码在此解密进内存）。
    pub async fn reload(&self, pool: &PgPool, crypto: &Crypto) -> anyhow::Result<()> {
        let (api_keys, (upstreams, upstream_ids), routes, aliases, proxies) = tokio::try_join!(
            retry_load(|| load_api_keys(pool)),
            retry_load(|| load_upstreams(pool, crypto)),
            retry_load(|| load_routes(pool)),
            retry_load(|| load_aliases(pool)),
            retry_load(|| load_proxies(pool, crypto)),
        )?;
        self.update_with(move |snap| {
            snap.api_keys = Arc::new(api_keys);
            snap.upstreams = Arc::new(upstreams);
            snap.upstream_ids = Arc::new(upstream_ids);
            snap.route_index = Arc::new(RouteIndex::build(&routes));
            snap.routes = Arc::new(routes);
            snap.aliases = Arc::new(aliases);
            snap.proxies = Arc::new(proxies);
        });
        Ok(())
    }

    /// 仅刷新 API Key 表（Key 增删改/轮换）。
    pub async fn reload_keys(&self, pool: &PgPool) -> anyhow::Result<()> {
        let api_keys = retry_load(|| load_api_keys(pool)).await?;
        self.update_with(move |snap| snap.api_keys = Arc::new(api_keys));
        Ok(())
    }

    /// 仅刷新上游表（含 name → id 索引）。
    pub async fn reload_upstreams(&self, pool: &PgPool, crypto: &Crypto) -> anyhow::Result<()> {
        let (upstreams, upstream_ids) = retry_load(|| load_upstreams(pool, crypto)).await?;
        self.update_with(move |snap| {
            snap.upstreams = Arc::new(upstreams);
            snap.upstream_ids = Arc::new(upstream_ids);
        });
        Ok(())
    }

    /// 仅刷新路由表。
    pub async fn reload_routes(&self, pool: &PgPool) -> anyhow::Result<()> {
        let routes = retry_load(|| load_routes(pool)).await?;
        let index = RouteIndex::build(&routes);
        self.update_with(move |snap| {
            snap.routes = Arc::new(routes);
            snap.route_index = Arc::new(index);
        });
        Ok(())
    }

    /// 同时刷新上游与路由（模型同步会同时写 models_cache 与托管路由）。
    pub async fn reload_upstreams_and_routes(
        &self,
        pool: &PgPool,
        crypto: &Crypto,
    ) -> anyhow::Result<()> {
        let ((upstreams, upstream_ids), routes) = tokio::try_join!(
            retry_load(|| load_upstreams(pool, crypto)),
            retry_load(|| load_routes(pool))
        )?;
        let index = RouteIndex::build(&routes);
        self.update_with(move |snap| {
            snap.upstreams = Arc::new(upstreams);
            snap.upstream_ids = Arc::new(upstream_ids);
            snap.routes = Arc::new(routes);
            snap.route_index = Arc::new(index);
        });
        Ok(())
    }

    /// 仅刷新别名表。
    pub async fn reload_aliases(&self, pool: &PgPool) -> anyhow::Result<()> {
        let aliases = retry_load(|| load_aliases(pool)).await?;
        self.update_with(move |snap| snap.aliases = Arc::new(aliases));
        Ok(())
    }

    /// 仅刷新代理配置表（密码重新解密）。
    pub async fn reload_proxies(&self, pool: &PgPool, crypto: &Crypto) -> anyhow::Result<()> {
        let proxies = retry_load(|| load_proxies(pool, crypto)).await?;
        self.update_with(move |snap| snap.proxies = Arc::new(proxies));
        Ok(())
    }
}

impl Default for EntityCache {
    fn default() -> Self {
        Self::new()
    }
}

async fn retry_load<T, F, Fut>(mut f: F) -> Result<T, sqlx::Error>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, sqlx::Error>>,
{
    let mut attempt = 0u32;
    loop {
        match f().await {
            Ok(v) => return Ok(v),
            Err(e) => {
                attempt += 1;
                if attempt >= 3 {
                    return Err(e);
                }
                tokio::time::sleep(std::time::Duration::from_millis(100 * attempt as u64)).await;
            }
        }
    }
}

async fn load_api_keys(pool: &PgPool) -> Result<HashMap<String, Arc<ApiKeyRow>>, sqlx::Error> {
    let api_keys: Vec<ApiKeyRow> = sqlx::query_as::<_, ApiKeyRow>(
        "SELECT id, name, key_hash, prefix, enabled, models, rpm, tpm, quota_limit, \
         quota_unit, quota_window, allow_upstream_passthrough, passthrough_upstreams, \
         debug_enabled, debug_expires_at, expires_at, created_at, last_used_at \
         FROM api_keys",
    )
    .fetch_all(pool)
    .await?;
    let mut out = HashMap::with_capacity(api_keys.len());
    for mut k in api_keys {
        k.prefix_shared = Arc::from(k.prefix.as_str());
        out.insert(k.key_hash.clone(), Arc::new(k));
    }
    Ok(out)
}

async fn load_upstreams(
    pool: &PgPool,
    crypto: &Crypto,
) -> Result<(HashMap<Uuid, Arc<UpstreamRow>>, HashMap<String, Uuid>), sqlx::Error> {
    let upstream_rows: Vec<UpstreamDbRow> = sqlx::query_as::<_, UpstreamDbRow>(
        "SELECT id, name, kind, base_url, api_key_enc, protocols, enabled, timeout_ms, \
         breaker_threshold, probe_model, consecutive_failures, disabled_by, cooldown_until, \
         use_proxy, proxy_id, extra, model_sync, model_exclude, models_cache, models_fetched_at, \
         oauth_enc, balance_key_enc, created_at, updated_at FROM upstreams",
    )
    .fetch_all(pool)
    .await?;
    let mut upstreams = HashMap::with_capacity(upstream_rows.len());
    let mut upstream_ids = HashMap::with_capacity(upstream_rows.len());
    for u in upstream_rows {
        let row = decode_upstream(u, crypto);
        upstream_ids.insert(row.name.clone(), row.id);
        upstreams.insert(row.id, Arc::new(row));
    }
    Ok((upstreams, upstream_ids))
}

async fn load_routes(pool: &PgPool) -> Result<Vec<Arc<ModelRouteRow>>, sqlx::Error> {
    let routes: Vec<ModelRouteRow> = sqlx::query_as::<_, ModelRouteRow>(
        "SELECT id, model_pattern, upstream_id, override_model, priority, weight, enabled, \
         retries, retry_status_codes, lock_upstream, sort_order, managed_by, \
         created_at, updated_at FROM model_routes",
    )
    .fetch_all(pool)
    .await?;
    Ok(routes.into_iter().map(Arc::new).collect())
}

async fn load_aliases(pool: &PgPool) -> Result<HashMap<String, Arc<ModelAliasRow>>, sqlx::Error> {
    let aliases: Vec<ModelAliasRow> = sqlx::query_as::<_, ModelAliasRow>(
        "SELECT id, alias, model, enabled, created_at, updated_at FROM model_aliases",
    )
    .fetch_all(pool)
    .await?;
    let mut out = HashMap::with_capacity(aliases.len());
    for a in aliases {
        out.insert(a.alias.clone(), Arc::new(a));
    }
    Ok(out)
}

async fn load_proxies(
    pool: &PgPool,
    crypto: &Crypto,
) -> Result<HashMap<Uuid, Arc<ProxyRow>>, sqlx::Error> {
    let proxy_rows: Vec<ProxyDbRow> = sqlx::query_as::<_, ProxyDbRow>(
        "SELECT id, name, kind, host, port, username, password_enc, no_proxy, enabled \
         FROM proxy_configs",
    )
    .fetch_all(pool)
    .await?;
    let mut out = HashMap::with_capacity(proxy_rows.len());
    for p in proxy_rows {
        let password_plain = match p.password_enc.as_deref() {
            Some(enc) if !enc.is_empty() => match crypto.decrypt(enc) {
                Ok(v) => Some(v),
                Err(e) => {
                    tracing::warn!("代理 `{}` 的密码解密失败: {e}", p.name);
                    None
                }
            },
            _ => None,
        };
        let row = ProxyRow {
            id: p.id,
            name: p.name,
            kind: p.kind,
            host: p.host,
            port: p.port,
            username: p.username,
            password_plain,
            no_proxy: p.no_proxy,
            enabled: p.enabled,
            derived: Default::default(),
        }
        .with_derived();
        out.insert(row.id, Arc::new(row));
    }
    Ok(out)
}

fn decode_upstream(u: UpstreamDbRow, crypto: &Crypto) -> UpstreamRow {
    // api_key 密文解密进内存（仅内存、不出 API）；解密失败记 warn 并置 None
    let api_key_plain = match u.api_key_enc.as_deref() {
        Some(enc) if !enc.is_empty() => match crypto.decrypt(enc) {
            Ok(v) => Some(v),
            Err(e) => {
                tracing::warn!("上游 `{}` 的 api_key 解密失败: {e}", u.name);
                None
            }
        },
        _ => None,
    };
    // Codex OAuth 凭证解密进内存（同 api_key 语义；解析失败记 warn 置 None）
    let oauth_plain = match u.oauth_enc.as_deref() {
        Some(enc) if !enc.is_empty() => match crypto.decrypt(enc) {
            Ok(json) => match serde_json::from_str(&json) {
                Ok(v) => Some(v),
                Err(e) => {
                    tracing::warn!("上游 `{}` 的 oauth 凭证解析失败: {e}", u.name);
                    None
                }
            },
            Err(e) => {
                tracing::warn!("上游 `{}` 的 oauth 凭证解密失败: {e}", u.name);
                None
            }
        },
        _ => None,
    };
    let balance_key_plain = match u.balance_key_enc.as_deref() {
        Some(enc) if !enc.is_empty() => match crypto.decrypt(enc) {
            Ok(v) => Some(v),
            Err(e) => {
                tracing::warn!("上游 `{}` 的 balance_key 解密失败: {e}", u.name);
                None
            }
        },
        _ => None,
    };
    UpstreamRow {
        id: u.id,
        name: u.name,
        kind: u.kind,
        base_url: u.base_url,
        api_key_plain,
        oauth_plain,
        balance_key_plain,
        protocols: u.protocols,
        enabled: u.enabled,
        timeout_ms: u.timeout_ms,
        breaker_threshold: u.breaker_threshold,
        probe_model: u.probe_model,
        consecutive_failures: u.consecutive_failures,
        disabled_by: u.disabled_by,
        cooldown_until: u.cooldown_until,
        use_proxy: u.use_proxy,
        proxy_id: u.proxy_id,
        extra: u.extra,
        derived: Default::default(),
        model_sync: u.model_sync,
        model_exclude: u.model_exclude,
        models_cache: u.models_cache,
        models_fetched_at: u.models_fetched_at,
        created_at: u.created_at,
        updated_at: u.updated_at,
    }
    .with_derived()
}

/// upstreams 表行（加密列保持密文；内存明文列由加载时解密填充）。
#[derive(sqlx::FromRow)]
struct UpstreamDbRow {
    id: Uuid,
    name: String,
    kind: String,
    base_url: String,
    api_key_enc: Option<String>,
    protocols: Vec<String>,
    enabled: bool,
    timeout_ms: i32,
    breaker_threshold: i32,
    probe_model: Option<String>,
    consecutive_failures: i32,
    disabled_by: Option<String>,
    cooldown_until: Option<DateTime<Utc>>,
    use_proxy: bool,
    proxy_id: Option<Uuid>,
    extra: serde_json::Value,
    model_sync: String,
    model_exclude: Vec<String>,
    models_cache: serde_json::Value,
    models_fetched_at: Option<DateTime<Utc>>,
    oauth_enc: Option<String>,
    balance_key_enc: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

/// proxy_configs 表行（加密密码保持密文；内存明文列由加载时解密填充）。
#[derive(sqlx::FromRow)]
struct ProxyDbRow {
    id: Uuid,
    name: String,
    kind: String,
    host: String,
    port: i32,
    username: Option<String>,
    password_enc: Option<String>,
    no_proxy: Vec<String>,
    enabled: bool,
}
