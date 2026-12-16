//! 限流与用量上限。
//!
//! - RPM：内存滑动窗口计数（单实例），请求进入即计数，强一致；
//! - TPM：60s 滑动窗口；请求前按 max_tokens 预占，完成后按实际 usage 回填（未传
//!   max_tokens 时无法预估，只能按窗口已用量拦截；回填后后续请求立即生效）；
//! - 用量上限：基于 quota_usage 独立计数器（最终一致），判定结果缓存 1–5s（可配），
//!   超限动作 block（429）/ warn（仅告警）。

use chrono::{DateTime, Datelike, TimeZone, Utc};
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use uuid::Uuid;

use crate::entities::ApiKeyRow;
use crate::error::ApiError;

/// RPM / TPM 滑动窗口长度（秒）。
const RPM_WINDOW: Duration = Duration::from_secs(60);
/// TPM 窗口独立命名，避免把 RPM 的窗口语义混用；当前同为 60s。
const TPM_WINDOW: Duration = Duration::from_secs(60);

/// TPM 预留条目的全局序号（每个 Key 的队列内唯一）。
static NEXT_TPM_ENTRY_ID: AtomicU64 = AtomicU64::new(1);

/// 一条 TPM 记账：tokens=0 表示「已占位但尚未拿到实际用量」。
#[derive(Debug, Clone, Copy)]
struct TpmEntry {
    id: u64,
    at: Instant,
    tokens: u64,
}

/// 分片数量：降低所有 Key 争抢同一把全局锁的串行点。
const LIMITER_SHARDS: usize = 16;

fn shard_index(id: Uuid) -> usize {
    id.as_bytes()[0] as usize & (LIMITER_SHARDS - 1)
}

type TpmBuckets = Arc<Mutex<HashMap<Uuid, VecDeque<TpmEntry>>>>;

/// TPM 滑窗存储（Arc 共享给预留句柄，按 Key 分片）。
struct TpmLimiter {
    shards: Vec<TpmBuckets>,
}

impl Default for TpmLimiter {
    fn default() -> Self {
        Self {
            shards: (0..LIMITER_SHARDS)
                .map(|_| Arc::new(Mutex::new(HashMap::new())))
                .collect(),
        }
    }
}

/// TPM 预留句柄：请求开始前占位，完成后按实际 usage 结算。
///
/// - 未结算就 drop（请求失败/客户端断开/上游异常）→ 自动移除占位，不污染窗口；
/// - 结算传入 0 → 保留一条 0 记录，避免同一请求被重复计入；
/// - 预留条目过期后再结算 → 按当前时间重新插入实际用量。
pub struct TpmReservation {
    buckets: Option<TpmBuckets>,
    key_id: Uuid,
    id: u64,
    active: bool,
}

impl TpmReservation {
    /// 按实际 token 数结算；consumes self，防止重复结算。
    pub fn settle(mut self, actual_tokens: u64) {
        if !self.active {
            return;
        }
        self.active = false;
        let Some(buckets) = self.buckets.take() else {
            return;
        };
        let now = Instant::now();
        let mut map = buckets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(queue) = map.get_mut(&self.key_id) {
            prune_tpm(queue, now);
            if let Some(entry) = queue.iter_mut().find(|e| e.id == self.id) {
                entry.tokens = actual_tokens;
                return;
            }
        }
        if actual_tokens > 0 {
            map.entry(self.key_id).or_default().push_back(TpmEntry {
                id: self.id,
                at: now,
                tokens: actual_tokens,
            });
        }
    }
}

impl Drop for TpmReservation {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        let Some(buckets) = self.buckets.take() else {
            return;
        };
        let mut map = buckets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(queue) = map.get_mut(&self.key_id) {
            queue.retain(|e| e.id != self.id);
        }
    }
}

/// 剔除 TPM 窗口外的条目并返回窗口内 token 总数。
fn prune_tpm(queue: &mut VecDeque<TpmEntry>, now: Instant) -> u64 {
    while let Some(entry) = queue.front() {
        if now.duration_since(entry.at) > TPM_WINDOW {
            queue.pop_front();
        } else {
            break;
        }
    }
    queue
        .iter()
        .fold(0u64, |sum, e| sum.saturating_add(e.tokens))
}

/// RPM 滑动窗口限流器（内存，单实例，按 Key 分片）。
pub struct RateLimiter {
    windows: Vec<Mutex<HashMap<Uuid, VecDeque<Instant>>>>,
    tpm: TpmLimiter,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self {
            windows: (0..LIMITER_SHARDS)
                .map(|_| Mutex::new(HashMap::new()))
                .collect(),
            tpm: TpmLimiter::default(),
        }
    }
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// RPM 检查：key.rpm 为 None 时用 default_rpm；超限返回 ApiError::RateLimited。
    ///
    /// 有效上限 <= 0 表示不限（直接放行，不计数）。
    pub fn check_rpm(&self, key: &ApiKeyRow, default_rpm: u32) -> Result<(), ApiError> {
        let limit = match key.rpm {
            // 显式配置：<=0 为不限；>0 用实际值
            Some(r) if r <= 0 => return Ok(()),
            Some(r) => r as u32,
            // 未配置：用系统默认，0 表示不限
            None => default_rpm,
        };
        if limit == 0 {
            return Ok(());
        }
        let now = Instant::now();
        let mut map = self.windows[shard_index(key.id)]
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let queue = map.entry(key.id).or_default();
        if window_allow(queue, now, limit, RPM_WINDOW) {
            Ok(())
        } else {
            Err(ApiError::RateLimited)
        }
    }

    /// 读取当前 RPM 窗口状态（只读不变更， rate-limit 响应头）：
    /// None = 不限流；Some((limit, remaining))。
    pub fn rpm_status(&self, key: &ApiKeyRow, default_rpm: u32) -> Option<(u32, u32)> {
        let limit = match key.rpm {
            Some(r) if r <= 0 => return None,
            Some(r) => r as u32,
            None => default_rpm,
        };
        if limit == 0 {
            return None;
        }
        let now = Instant::now();
        let map = self.windows[shard_index(key.id)]
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let used = map
            .get(&key.id)
            .map(|q| {
                q.iter()
                    .filter(|t| now.duration_since(**t) < RPM_WINDOW)
                    .count() as u32
            })
            .unwrap_or(0);
        Some((limit, limit.saturating_sub(used)))
    }

    /// TPM 检查并预占额度。
    ///
    /// - key.tpm 未配置/<=0：不限制，返回 None；
    /// - 预估量取请求 max_tokens（未传按 0 计），超出单请求上限或窗口余量 → RateLimited；
    /// - 返回句柄必须持有到拿到实际 usage 后 `settle`；失败路径直接 drop 即释放占位。
    /// - 未传 max_tokens 时无法预判输出长度，只能按窗口已有用量拦截；完成后按实际
    ///   usage 回填，后续请求会立即看到该用量。
    pub fn check_tpm(
        &self,
        key: &ApiKeyRow,
        estimate_tokens: Option<u64>,
    ) -> Result<Option<TpmReservation>, ApiError> {
        let Some(limit) = key.tpm else {
            return Ok(None);
        };
        if limit <= 0 {
            return Ok(None);
        }
        let limit = limit as u64;
        let estimate = estimate_tokens.unwrap_or(0);
        if estimate > limit {
            return Err(ApiError::RateLimited);
        }
        let now = Instant::now();
        let shard = &self.tpm.shards[shard_index(key.id)];
        let mut buckets = shard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let queue = buckets.entry(key.id).or_default();
        let used = prune_tpm(queue, now);
        // 已用满时即使本次没有预估（未传 max_tokens）也不能再放行；
        // 否则会在窗口内继续累加实际用量。
        if used >= limit || used.saturating_add(estimate) > limit {
            return Err(ApiError::RateLimited);
        }
        let id = NEXT_TPM_ENTRY_ID.fetch_add(1, Ordering::Relaxed);
        queue.push_back(TpmEntry {
            id,
            at: now,
            tokens: estimate,
        });
        Ok(Some(TpmReservation {
            buckets: Some(shard.clone()),
            key_id: key.id,
            id,
            active: true,
        }))
    }

    /// 移除某 Key 的滑动窗口（删除 Key 时调用，防残留）。
    pub fn remove_key(&self, key_id: Uuid) {
        for win in &self.windows {
            win.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&key_id);
        }
        for shard in &self.tpm.shards {
            shard
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&key_id);
        }
    }
}

/// 滑动窗口纯逻辑（60s）：先剔除过期事件，再判断能否容纳新事件。
/// 放行时把 `now` 压入队列；超限返回 false 且不压入。
/// `limit == 0` 视为不限（直接放行、不记录）。
pub fn window_allow(
    queue: &mut VecDeque<Instant>,
    now: Instant,
    limit: u32,
    window: Duration,
) -> bool {
    if limit == 0 {
        return true;
    }
    // 剔除过期事件（队列按时间递增，从头部开始；严格大于窗口即过期）
    while let Some(&t) = queue.front() {
        if now.duration_since(t) > window {
            queue.pop_front();
        } else {
            break;
        }
    }
    if queue.len() as u32 >= limit {
        return false;
    }
    queue.push_back(now);
    true
}

/// 用量上限检查（quota_usage 计数器，最终一致 + 结果缓存）。
///
/// - key 未配置 quota_limit/quota_unit/quota_window → 放行；
/// - 窗口起点按 billing_timezone 计算（daily/monthly；total 固定 epoch）；
/// - 超限：action=block → ApiError::RateLimited；action=warn → tracing::warn 后放行。
pub async fn check_quota(
    pool: &PgPool,
    key: &ApiKeyRow,
    billing_timezone: &str,
    action: &str,
) -> Result<(), ApiError> {
    let (Some(limit), Some(unit), Some(window)) =
        (&key.quota_limit, &key.quota_unit, &key.quota_window)
    else {
        return Ok(());
    };

    let period_start = window_start(window, billing_timezone, Utc::now());

    // 成本类配额：把「成本缺失 fail-closed 核查」与 quota_usage 查询合并为一次 DB 往返。
    // 窗口内存在已计价但该币种成本缺失（汇率不可换算）的事件时计数被低估——block 模式
    // 按超限阻断，warn 模式仅告警。缺汇率仅在其它币种对触发。
    let usage: Option<Decimal> = if matches!(unit.as_str(), "cost_cny" | "cost_usd") {
        let cost_col = unit.as_str(); // 列名与 unit 值同名（白名单枚举，无注入面）
        let sql = format!(
            "SELECT \
             (SELECT value FROM quota_usage WHERE key_id = $1 AND unit = $2 AND window_kind = $3 AND period_start = $4), \
             (SELECT count(*) FROM usage_logs WHERE key_id = $1 AND ts >= $4 AND pricing_source IS NOT NULL AND {cost_col} IS NULL)"
        );
        match sqlx::query_as::<_, (Option<Decimal>, i64)>(sqlx::AssertSqlSafe(sql))
            .bind(key.id)
            .bind(unit.as_str())
            .bind(window.as_str())
            .bind(period_start)
            .fetch_one(pool)
            .await
        {
            Ok((val, na)) => {
                if na > 0 {
                    tracing::warn!(
                        "成本配额 fail-closed: key={} unit={} 窗口内有 {na} 条已计价但成本缺失事件",
                        key.id,
                        unit
                    );
                    if action != "warn" {
                        return Err(ApiError::RateLimited);
                    }
                }
                val
            }
            Err(e) => {
                tracing::warn!("查询用量上限失败: key={} err={e}", key.id);
                if action == "warn" {
                    return Ok(());
                }
                return Err(ApiError::Internal("无法确认用量上限状态".to_string()));
            }
        }
    } else {
        match sqlx::query_scalar::<_, Decimal>(
            "SELECT value FROM quota_usage WHERE key_id = $1 AND unit = $2 AND window_kind = $3 AND period_start = $4",
        )
        .bind(key.id)
        .bind(unit.as_str())
        .bind(window.as_str())
        .bind(period_start)
        .fetch_optional(pool)
        .await
        {
            Ok(row) => row,
            Err(e) => {
                // 阻断模式下查询失败必须 fail-closed，避免数据库故障绕过用量上限；
                // warn 模式仍允许请求继续，但明确记录告警。
                tracing::warn!("查询用量上限失败: key={} err={e}", key.id);
                if action == "warn" {
                    return Ok(());
                }
                return Err(ApiError::Internal("无法确认用量上限状态".to_string()));
            }
        }
    };

    let value = usage.unwrap_or_default(); // 无行 = 用量 0
    if value >= *limit {
        if action == "warn" {
            tracing::warn!(
                "用量上限预警: key={} unit={} window={} usage={} limit={}",
                key.id,
                unit,
                window,
                value,
                limit
            );
            return Ok(());
        }
        return Err(ApiError::RateLimited);
    }
    Ok(())
}

/// 计算窗口起点（daily/monthly 按计费时区；total 固定 1970-01-01）。纯函数，供测试。
/// 非法 window 按 total 处理；非法 tz 回退 UTC。
pub fn window_start(window: &str, tz: &str, now: DateTime<Utc>) -> DateTime<Utc> {
    // total 与未知 window：固定 epoch
    if window != "daily" && window != "monthly" {
        return Utc
            .with_ymd_and_hms(1970, 1, 1, 0, 0, 0)
            .single()
            .expect("epoch");
    }

    // 非法时区回退 UTC
    let tz: chrono_tz::Tz = tz.parse().unwrap_or_else(|_| "UTC".parse().expect("UTC"));

    let local = now.with_timezone(&tz);
    let day = if window == "monthly" {
        local.date_naive().with_day(1).expect("月份首日有效")
    } else {
        local.date_naive()
    };
    let naive = day.and_hms_opt(0, 0, 0).expect("当地 00:00 有效");

    // 当地 00:00 → 回 UTC。DST 边缘取最早候选；极端无映射直接按 UTC 解释。
    match naive.and_local_timezone(tz) {
        chrono::LocalResult::Single(dt) => dt.with_timezone(&Utc),
        chrono::LocalResult::Ambiguous(dt, _) => dt.with_timezone(&Utc),
        chrono::LocalResult::None => naive.and_utc(),
    }
}

/// 用量上限判定缓存（key_id → (结果, 缓存时间)），避免每请求聚合查询。
#[derive(Default)]
pub struct QuotaCache {
    inner: Mutex<HashMap<Uuid, (bool, Instant)>>, // (是否超限, 判定时间)
    /// 每 Key 单飞锁（Weak 引用，调用结束自动清理），避免缓存过期瞬间并发打 DB。
    inflight: Mutex<HashMap<Uuid, Weak<tokio::sync::Mutex<()>>>>,
}

impl QuotaCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// 缓存未过期（< ttl）返回 Some(超限判定)；过期或未命中返回 None。
    pub fn get(&self, key_id: Uuid, ttl_secs: u64) -> Option<bool> {
        let map = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        match map.get(&key_id) {
            Some(&(exceeded, at)) if at.elapsed() < Duration::from_secs(ttl_secs) => Some(exceeded),
            _ => None,
        }
    }

    pub fn put(&self, key_id: Uuid, exceeded: bool) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(key_id, (exceeded, Instant::now()));
    }

    /// 移除某 Key 的判定缓存（删除 Key 时调用，防残留）。
    pub fn remove(&self, key_id: Uuid) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&key_id);
    }

    fn key_lock(&self, key_id: Uuid) -> Arc<tokio::sync::Mutex<()>> {
        let mut map = self.inflight.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(lock) = map.get(&key_id).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        map.insert(key_id, Arc::downgrade(&lock));
        if map.len() > 1024 {
            map.retain(|_, w| w.strong_count() > 0);
        }
        lock
    }
}

/// 带缓存的用量上限检查（带 per-key single-flight）：
/// 返回 `Ok(true)` 表示超限；检查失败原样返回错误（由调用方按 fail-closed 语义处理）。
pub async fn check_quota_cached(
    cache: &QuotaCache,
    pool: &PgPool,
    key: &ApiKeyRow,
    ttl_secs: u64,
    billing_timezone: &str,
    action: &str,
) -> Result<bool, ApiError> {
    if let Some(exceeded) = cache.get(key.id, ttl_secs) {
        return Ok(exceeded);
    }
    let lock = cache.key_lock(key.id);
    let _guard = lock.lock().await;
    if let Some(exceeded) = cache.get(key.id, ttl_secs) {
        return Ok(exceeded);
    }
    match check_quota(pool, key, billing_timezone, action).await {
        Ok(()) => {
            cache.put(key.id, false);
            Ok(false)
        }
        Err(ApiError::RateLimited) => {
            cache.put(key.id, true);
            Ok(true)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // check_quota 依赖 PgPool（quota_usage 表），无 DB 环境无法单测；其窗口起点逻辑
    // 已抽成 window_start 纯函数并在下方覆盖。DB 交互部分留给集成测试。

    /// 构造测试 Key。
    fn mk_key(rpm: Option<i32>, tpm: Option<i32>) -> ApiKeyRow {
        ApiKeyRow {
            id: Uuid::new_v4(),
            name: "test".into(),
            key_hash: "hash".into(),
            prefix: "sk-nx-".into(),
            enabled: true,
            models: None,
            rpm,
            tpm,
            quota_limit: None,
            quota_unit: None,
            quota_window: None,
            allow_upstream_passthrough: false,
            passthrough_upstreams: None,
            debug_enabled: false,
            debug_expires_at: None,
            expires_at: None,
            created_at: Utc::now(),
            last_used_at: None,
            prefix_shared: Default::default(),
        }
    }

    /// 构造 UTC 时刻（单值无歧义）。
    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, s)
            .single()
            .expect("构建 UTC")
    }

    /// RPM 窗口余量只读：不限流 → None；限流 → (limit, remaining) 随计数递减。
    #[test]
    fn rpm_status_readonly() {
        let lim = RateLimiter::new();
        // 不限流：rpm=0 / 默认 0
        assert!(lim.rpm_status(&mk_key(Some(0), None), 600).is_none());
        assert!(lim.rpm_status(&mk_key(None, None), 0).is_none());
        // 限流：初始余量 = 上限；check_rpm 计数后递减
        let k = mk_key(Some(3), None);
        assert_eq!(lim.rpm_status(&k, 600), Some((3, 3)));
        assert!(lim.check_rpm(&k, 600).is_ok());
        assert_eq!(lim.rpm_status(&k, 600), Some((3, 2)));
        // 只读不消耗
        assert_eq!(lim.rpm_status(&k, 600), Some((3, 2)));
        // 默认上限生效
        let k2 = mk_key(None, None);
        assert_eq!(lim.rpm_status(&k2, 100), Some((100, 100)));
    }

    /// TPM：预占、拒绝、drop 释放、settle 回填；未传 max_tokens 时按已用量拦截。
    #[test]
    fn tpm_reserve_settle_and_release() {
        let lim = RateLimiter::new();
        let k = mk_key(None, Some(100));
        // 未配置/关闭 → 不限制
        assert!(lim
            .check_tpm(&mk_key(None, None), Some(1))
            .unwrap()
            .is_none());
        assert!(lim
            .check_tpm(&mk_key(None, Some(0)), Some(1))
            .unwrap()
            .is_none());
        // 单请求预估超上限 → 拒绝
        assert!(lim.check_tpm(&k, Some(101)).is_err());

        // 80 预占；30 被拒；drop 后释放
        let guard = lim.check_tpm(&k, Some(80)).unwrap();
        assert!(lim.check_tpm(&k, Some(30)).is_err());
        drop(guard);
        assert!(lim.check_tpm(&k, Some(80)).is_ok());

        // 未传 max_tokens：先放行，完成后按实际 usage 回填
        let lim2 = RateLimiter::new();
        let k2 = mk_key(None, Some(100));
        let guard = lim2.check_tpm(&k2, None).unwrap().unwrap();
        guard.settle(70);
        assert!(lim2.check_tpm(&k2, Some(40)).is_err());
        assert!(lim2.check_tpm(&k2, Some(30)).is_ok());

        // 已用满时，无 max_tokens 的请求也不能再放行。
        let guard = lim2.check_tpm(&k2, Some(30)).unwrap().unwrap();
        guard.settle(30);
        assert!(lim2.check_tpm(&k2, None).is_err());
    }

    // ---- 滑窗 window_allow ----

    #[test]
    fn window_allow_allow_reject_expire() {
        let mut q = VecDeque::new();
        let start = Instant::now();
        // 放行前 3 个
        assert!(window_allow(&mut q, start, 3, RPM_WINDOW));
        assert!(window_allow(
            &mut q,
            start + Duration::from_secs(1),
            3,
            RPM_WINDOW
        ));
        assert!(window_allow(
            &mut q,
            start + Duration::from_secs(2),
            3,
            RPM_WINDOW
        ));
        assert_eq!(q.len(), 3);
        // 第 4 个超限（不压入、不增长）
        assert!(!window_allow(
            &mut q,
            start + Duration::from_secs(3),
            3,
            RPM_WINDOW
        ));
        assert_eq!(q.len(), 3);
        // 跳至 far future：全部过期，重新放行且只剩新压入的 1 个
        assert!(window_allow(
            &mut q,
            start + Duration::from_secs(100),
            3,
            RPM_WINDOW
        ));
        assert_eq!(q.len(), 1);
    }

    #[test]
    fn window_allow_boundary_count() {
        let mut q = VecDeque::new();
        let start = Instant::now();
        let limit = 1;
        // 恰在 60s 边界的旧事件仍算在窗口内 → 拒绝
        assert!(window_allow(&mut q, start, limit, RPM_WINDOW));
        assert!(!window_allow(
            &mut q,
            start + Duration::from_secs(60),
            limit,
            RPM_WINDOW
        ));
        assert_eq!(q.len(), 1);
        // 61s：过期 → 放行
        assert!(window_allow(
            &mut q,
            start + Duration::from_secs(61),
            limit,
            RPM_WINDOW
        ));
        assert_eq!(q.len(), 1);
    }

    #[test]
    fn window_allow_limit_zero_unlimited() {
        let mut q = VecDeque::new();
        // limit=0 视为不限：直接放行且不记录
        assert!(window_allow(&mut q, Instant::now(), 0, RPM_WINDOW));
        assert!(q.is_empty());
    }

    // ---- check_rpm（上限解析 + 计数） ----

    #[test]
    fn check_rpm_at_limit_rate_limited() {
        let limiter = RateLimiter::new();
        let key = mk_key(Some(2), None);
        assert!(matches!(limiter.check_rpm(&key, 0), Ok(())));
        assert!(matches!(limiter.check_rpm(&key, 0), Ok(())));
        // 第 3 个超限
        assert!(matches!(
            limiter.check_rpm(&key, 0),
            Err(ApiError::RateLimited)
        ));
    }

    #[test]
    fn check_rpm_unlimited_when_zero_or_negative() {
        let limiter = RateLimiter::new();
        // rpm None + default 0 → 不限
        let key_none = mk_key(None, None);
        for _ in 0..5 {
            assert!(matches!(limiter.check_rpm(&key_none, 0), Ok(())));
        }
        // rpm Some(<=0)（key.tpm 无关，此处设 None）
        let key_neg = mk_key(Some(-1), None);
        for _ in 0..5 {
            assert!(matches!(limiter.check_rpm(&key_neg, 0), Ok(())));
        }
    }

    #[test]
    fn check_rpm_uses_default_rpm() {
        let limiter = RateLimiter::new();
        let key = mk_key(None, None); // rpm 未配置
                                      // default_rpm = 1：第 1 个放行，第 2 个超限
        assert!(matches!(limiter.check_rpm(&key, 1), Ok(())));
        assert!(matches!(
            limiter.check_rpm(&key, 1),
            Err(ApiError::RateLimited)
        ));
    }

    // ---- TPM 预检 ----

    #[test]
    fn tpm_precheck_branches() {
        let lim = RateLimiter::new();
        let k = mk_key(Some(1), Some(100));
        // max > tpm → 拒
        assert!(lim.check_tpm(&k, Some(200)).is_err());
        // max == tpm → 放行（边界，m > t 才拒）
        assert!(lim.check_tpm(&k, Some(100)).unwrap().is_some());
        // max < tpm → 放行
        assert!(lim.check_tpm(&k, Some(99)).unwrap().is_some());
        // max 未传 → 放行（后续按实际 usage 回填）
        assert!(lim.check_tpm(&k, None).unwrap().is_some());
        // tpm 未配置 → 不限
        assert!(lim
            .check_tpm(&mk_key(Some(1), None), Some(9999))
            .unwrap()
            .is_none());
        // tpm Some(0) / 负数 → 不限
        assert!(lim
            .check_tpm(&mk_key(Some(1), Some(0)), Some(9999))
            .unwrap()
            .is_none());
        assert!(lim
            .check_tpm(&mk_key(Some(1), Some(-5)), Some(9999))
            .unwrap()
            .is_none());
    }

    // ---- window_start ----

    /// 固定 now：2024-03-14 18:00:00 UTC（Asia/Shanghai 此刻为 2024-03-15 02:00）。
    fn fixed_now() -> DateTime<Utc> {
        utc(2024, 3, 14, 18, 0, 0)
    }

    #[test]
    fn window_start_daily_utc_offset() {
        // Shanghai 当日 00:00 = UTC 前一日 16:00
        let start = window_start("daily", "Asia/Shanghai", fixed_now());
        assert_eq!(start, utc(2024, 3, 14, 16, 0, 0));
    }

    #[test]
    fn window_start_monthly_utc_offset() {
        // Shanghai 当月 1 日 00:00 = UTC 前月最后一日 16:00
        let start = window_start("monthly", "Asia/Shanghai", fixed_now());
        assert_eq!(start, utc(2024, 2, 29, 16, 0, 0));
    }

    #[test]
    fn window_start_total_fixed_epoch() {
        let start = window_start("total", "Asia/Shanghai", fixed_now());
        assert_eq!(start, utc(1970, 1, 1, 0, 0, 0));
    }

    #[test]
    fn window_start_unknown_window_total() {
        let start = window_start("hourly", "Asia/Shanghai", fixed_now());
        assert_eq!(start, utc(1970, 1, 1, 0, 0, 0));
    }

    #[test]
    fn window_start_invalid_tz_fallback_utc() {
        // 回退后按 UTC 计算当日/当月起点
        let daily = window_start("daily", "Not/AZone", fixed_now());
        assert_eq!(daily, utc(2024, 3, 14, 0, 0, 0));
        let monthly = window_start("monthly", "Not/AZone", fixed_now());
        assert_eq!(monthly, utc(2024, 3, 1, 0, 0, 0));
    }

    // ---- QuotaCache ----

    #[test]
    fn quota_cache_ttl() {
        let cache = QuotaCache::new();
        let id = Uuid::new_v4();
        // 未命中
        assert_eq!(cache.get(id, 10), None);
        // put 后未过期命中
        cache.put(id, true);
        assert_eq!(cache.get(id, 10), Some(true));
        // ttl=0 立即过期（永不缓存）
        assert_eq!(cache.get(id, 0), None);
        // 过期：ttl=1，睡 1.1s 后未命中
        cache.put(id, false);
        std::thread::sleep(Duration::from_millis(1100));
        assert_eq!(cache.get(id, 1), None);
    }
}
