//! 路由决策：模型通配匹配、优先级/加权轮询、熔断与自动禁用。
//!
//! 重试参数只在 model_routes 目标级维护；熔断连续失败自动禁用 + 冷却 + 半开探活；
//! 手动禁用（disabled_by='manual'）优先于一切自动逻辑。**自动禁用可整体关闭**：
//! 全局热配置 `gateway.auto_disable_upstreams` + 渠道级 `extra.auto_disable=false`
//! （两者都开启才生效），关闭后熔断不计数、不冷却、不写 disabled_by='auto'。

use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::sync::Mutex;
use uuid::Uuid;

use crate::entities::{ModelRouteRow, UpstreamRow};
use std::sync::Arc;

/// 冷却期默认 60s（冷却到期后半开探活恢复）。
pub const DEFAULT_COOLDOWN_SECS: i64 = 60;

/// 半开探测冷却的指数退避上限：60s × 2^n 封顶 30 分钟。
pub const MAX_COOLDOWN_SECS: i64 = 30 * 60;

/// 半开状态的死锁防护：探测在飞（HalfOpen）超过该时长仍无结果则重置计时并再放行一个。
pub const HALFOPEN_TIMEOUT_SECS: i64 = 120;

/// 粘性条目 TTL：10 分钟滑动（每次命中续期）。
const STICKY_TTL: std::time::Duration = std::time::Duration::from_secs(600);
/// 粘性表容量上限（防内存膨胀；满时先清过期，再逐最旧）。
const STICKY_CAP: usize = 10_000;

/// Key 级粘性路由表：(key_id, model) → (upstream_id, 最近使用时间)。
/// 纯内存优化提示（重启失效可接受，非正确性依赖）；仅在「成功」时写入，
/// pinned 上游不可用（禁用/熔断/缺能力/不在最优优先级组）自动回落加权随机。
#[derive(Default)]
pub struct StickyMap {
    inner: Mutex<StickyInner>,
}

#[derive(Default)]
struct StickyInner {
    map: HashMap<Uuid, HashMap<String, (Uuid, std::time::Instant)>>,
    len: usize,
}

impl StickyMap {
    /// 读取粘性上游（命中即滑动续期）。
    pub fn get(&self, key_id: Uuid, model: &str) -> Option<Uuid> {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let (upstream_id, expired) = {
            let entry = inner.map.get_mut(&key_id)?.get_mut(model)?;
            if entry.1.elapsed() > STICKY_TTL {
                (entry.0, true)
            } else {
                entry.1 = std::time::Instant::now();
                (entry.0, false)
            }
        };
        if expired {
            let empty = match inner.map.get_mut(&key_id) {
                Some(models) => {
                    models.remove(model);
                    models.is_empty()
                }
                None => false,
            };
            if empty {
                inner.map.remove(&key_id);
            }
            inner.len = inner.len.saturating_sub(1);
            return None;
        }
        Some(upstream_id)
    }

    /// 记录/更新粘性（成功路径调用）。满时先清过期，仍满则逐最旧一条。
    pub fn pin(&self, key_id: Uuid, model: &str, upstream_id: Uuid) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if inner.len >= STICKY_CAP {
            inner.map.retain(|_, models| {
                models.retain(|_, (_, ts)| ts.elapsed() <= STICKY_TTL);
                !models.is_empty()
            });
            inner.len = inner.map.values().map(HashMap::len).sum();
            if inner.len >= STICKY_CAP {
                let oldest = inner
                    .map
                    .iter()
                    .flat_map(|(kid, models)| {
                        models
                            .iter()
                            .map(move |(m, (_, ts))| ((*kid, m.clone()), ts.elapsed()))
                    })
                    .max_by_key(|(_, age)| *age)
                    .map(|(k, _)| k);
                if let Some((kid, m)) = oldest {
                    let (removed, empty) = match inner.map.get_mut(&kid) {
                        Some(models) => {
                            let removed = models.remove(&m).is_some();
                            (removed, models.is_empty())
                        }
                        None => (false, false),
                    };
                    if removed {
                        inner.len = inner.len.saturating_sub(1);
                    }
                    if empty {
                        inner.map.remove(&kid);
                    }
                }
            }
        }
        let models = inner.map.entry(key_id).or_default();
        if models
            .insert(model.to_string(), (upstream_id, std::time::Instant::now()))
            .is_none()
        {
            inner.len += 1;
        }
    }
}

/// 模型通配符匹配（仅支持 `*` 通配任意字符序列）。
///
/// 采用贪心回退算法：遇到 `*` 记录回溯点，失配时让最近的 `*` 多吃一个字符再试。
/// 仅将 `*` 视为元字符，`?`、`[` 等其它 glob 元字符一律按字面量匹配。最坏 O(n·m)。
pub fn pattern_matches(pattern: &str, model: &str) -> bool {
    if pattern.is_ascii() && model.is_ascii() {
        return pattern_matches_bytes(pattern.as_bytes(), model.as_bytes());
    }
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = model.chars().collect();
    let (mut p, mut t) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_match: usize = 0;

    while t < txt.len() {
        if p < pat.len() {
            if pat[p] == '*' {
                star = Some(p);
                star_match = t;
                p += 1;
                continue;
            }
            if pat[p] == txt[t] {
                p += 1;
                t += 1;
                continue;
            }
        }
        if let Some(sp) = star {
            star_match += 1;
            t = star_match;
            p = sp + 1;
        } else {
            return false;
        }
    }
    while p < pat.len() && pat[p] == '*' {
        p += 1;
    }
    p == pat.len()
}

/// ASCII 模型名/通配符匹配快路径：不分配临时 Vec，算法与 Unicode 路径一致。
fn pattern_matches_bytes(pat: &[u8], txt: &[u8]) -> bool {
    let (mut p, mut t) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_match: usize = 0;
    while t < txt.len() {
        if p < pat.len() {
            if pat[p] == b'*' {
                star = Some(p);
                star_match = t;
                p += 1;
                continue;
            }
            if pat[p] == txt[t] {
                p += 1;
                t += 1;
                continue;
            }
        }
        if let Some(sp) = star {
            star_match += 1;
            t = star_match;
            p = sp + 1;
        } else {
            return false;
        }
    }
    while p < pat.len() && pat[p] == b'*' {
        p += 1;
    }
    p == pat.len()
}

/// 预构建的路由索引：精确 pattern 走 O(1) 哈希查找，仅通配 pattern 需要逐条扫描。
/// 在快照加载/路由刷新时构建一次，避免每请求遍历全部路由。
#[derive(Debug, Clone, Default)]
pub struct RouteIndex {
    exact: HashMap<String, Vec<(usize, Arc<ModelRouteRow>)>>,
    wildcard: Vec<(usize, Arc<ModelRouteRow>)>,
}

impl RouteIndex {
    pub fn build(routes: &[Arc<ModelRouteRow>]) -> Self {
        let mut exact: HashMap<String, Vec<(usize, Arc<ModelRouteRow>)>> = HashMap::new();
        let mut wildcard = Vec::new();
        for (order, r) in routes.iter().enumerate() {
            if !r.enabled {
                continue;
            }
            if r.model_pattern.contains('*') {
                wildcard.push((order, r.clone()));
            } else {
                exact
                    .entry(r.model_pattern.clone())
                    .or_default()
                    .push((order, r.clone()));
            }
        }
        Self { exact, wildcard }
    }

    /// 枚举所有可能匹配给定模型的路由（精确 + 通配），附带原始快照顺序用于
    /// 保持与全量稳定排序一致的同优先级/同 sort_order 相对顺序。
    fn candidates<'a>(
        &'a self,
        model: &'a str,
    ) -> impl Iterator<Item = (usize, &'a Arc<ModelRouteRow>)> + 'a {
        let exact = self
            .exact
            .get(model)
            .into_iter()
            .flat_map(|v| v.iter().map(|(order, r)| (*order, r)));
        let wildcard = self
            .wildcard
            .iter()
            .filter(move |(_, r)| pattern_matches(&r.model_pattern, model))
            .map(|(order, r)| (*order, r));
        exact.chain(wildcard)
    }
}

/// 基于快照路由索引匹配（请求热路径）：O(1) 取精确路由 + 扫描通配路由，
/// 排序与同上游去重语义同 [`match_routes`]。
pub fn match_routes_indexed(model: &str, index: &RouteIndex) -> Vec<Arc<ModelRouteRow>> {
    let mut matched: Vec<(usize, Arc<ModelRouteRow>)> = index
        .candidates(model)
        .map(|(order, r)| (order, r.clone()))
        .collect();
    matched.sort_by(|a, b| {
        a.1.priority
            .cmp(&b.1.priority)
            .then(a.1.sort_order.cmp(&b.1.sort_order))
            .then(a.0.cmp(&b.0))
    });
    let mut seen_upstreams = std::collections::HashSet::new();
    matched
        .into_iter()
        .filter(|(_, r)| seen_upstreams.insert(r.upstream_id))
        .map(|(_, r)| r)
        .collect()
}

/// 匹配某模型的启用路由，按 (priority 升序, sort_order 升序) 排序返回（测试参考实现）。
#[cfg(test)]
pub fn match_routes(model: &str, routes: &[Arc<ModelRouteRow>]) -> Vec<Arc<ModelRouteRow>> {
    let mut matched: Vec<Arc<ModelRouteRow>> = routes
        .iter()
        .filter(|r| r.enabled && pattern_matches(&r.model_pattern, model))
        .cloned()
        .collect();
    matched.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then(a.sort_order.cmp(&b.sort_order))
    });
    // 同一上游配置了多条都能命中当前模型的路由时，只保留排序最靠前的一条：
    // 重复候选会把同一个上游重试两次（首次已可能在上游侧计费），也会重复消耗熔断计数。
    let mut seen_upstreams = std::collections::HashSet::new();
    matched.retain(|r| seen_upstreams.insert(r.upstream_id));
    matched
}

/// 同优先级组内按权重加权随机选择（weight <= 0 视为 1）。
pub fn weighted_pick(routes: &[Arc<ModelRouteRow>]) -> Option<Arc<ModelRouteRow>> {
    if routes.is_empty() {
        return None;
    }
    use rand::RngExt;
    let weight_of = |r: &Arc<ModelRouteRow>| if r.weight <= 0 { 1u64 } else { r.weight as u64 };
    let total: u64 = routes.iter().map(weight_of).sum();
    let mut rng = rand::rng();
    let mut draw: u64 = rng.random_range(0..total);
    for r in routes {
        let w = weight_of(r);
        if draw < w {
            return Some(r.clone());
        }
        draw -= w;
    }
    // 理论上不会走到这里（total >= 1），兜底返回末项。
    routes.last().cloned()
}

/// 熔断器状态。
#[derive(Debug, Clone)]
pub enum BreakerState {
    /// 正常（记录连续失败数）
    Closed { failures: u32 },
    /// 熔断打开（冷却中，until 前拒绝请求；consecutive_opens 用于半开失败指数退避）
    Open {
        until: DateTime<Utc>,
        consecutive_opens: u32,
    },
    /// 半开（冷却到期，放行 1 个探测请求）
    HalfOpen { consecutive_opens: u32 },
}

/// 冷却时长计算（纯函数）。
///
/// `opens` 为「进入本次打开之前」的连续打开次数（Closed→Open 时为 0，HalfOpen{n}→Open 时为 n）。
/// 返回 `DEFAULT_COOLDOWN_SECS × 2^opens`，封顶 `MAX_COOLDOWN_SECS`（30 分钟）。
pub fn cooldown_secs(opens: u32) -> i64 {
    let secs = DEFAULT_COOLDOWN_SECS.saturating_mul(1i64 << opens.min(62));
    secs.min(MAX_COOLDOWN_SECS)
}

/// 熔断状态迁移（纯函数）。
///
/// 入参 `state` 为当前状态、`threshold` 为连续失败阈值、`now` 为当前时间。
/// 返回 `(新状态, 是否需回写 DB)`。回写内容由调用方基于新旧状态推导：
/// - Closed 连续失败未达阈值 → 仅内存计数，不回写；
/// - Closed 达到阈值 → Open（默认冷却 60s，consecutive_opens=1），需回写；
/// - HalfOpen 探测失败 → Open（冷却指数退避 60s×2^n，consecutive_opens+1），需回写；
/// - Open 中再次失败 → 保持 Open 不变，仅需回写 DB consecutive_failures。
pub fn next_on_failure(
    state: &BreakerState,
    threshold: u32,
    now: DateTime<Utc>,
) -> (BreakerState, bool) {
    match state {
        BreakerState::Closed { failures } => {
            let f = failures + 1;
            if f >= threshold {
                let until = now + chrono::Duration::seconds(cooldown_secs(0));
                (
                    BreakerState::Open {
                        until,
                        consecutive_opens: 1,
                    },
                    true,
                )
            } else {
                (BreakerState::Closed { failures: f }, false)
            }
        }
        BreakerState::Open { .. } => (state.clone(), true),
        BreakerState::HalfOpen { consecutive_opens } => {
            let opens = *consecutive_opens;
            let until = now + chrono::Duration::seconds(cooldown_secs(opens));
            (
                BreakerState::Open {
                    until,
                    consecutive_opens: opens + 1,
                },
                true,
            )
        }
    }
}

/// DB 回写动作（仅 on_failure 内部使用）。
enum DbUpdate {
    /// 打开冷却：写 disabled_by='auto' + cooldown_until + consecutive_failures
    Open { until: DateTime<Utc>, failures: i32 },
    /// 已是 Open 再失败：只更新 consecutive_failures
    FailuresOnly { failures: i32 },
}

/// 熔断器：内存状态机；自动禁用时回写 DB（disabled_by='auto' + cooldown_until）。
/// 手动禁用（DB 行 disabled_by='manual'）优先于一切自动逻辑；
/// 「自动禁用」被关闭（全局 / 渠道级）时本状态机对该上游整体旁路。
#[derive(Default)]
pub struct Breaker {
    states: Mutex<HashMap<Uuid, BreakerState>>,
    /// 进入 HalfOpen 的时间，用于探测超时未收敛时的死锁防护重置。
    halfopen_since: Mutex<HashMap<Uuid, DateTime<Utc>>>,
}

impl Breaker {
    pub fn new() -> Self {
        Self::default()
    }

    /// 是否放行该上游的请求。手动禁用/自动冷却中的上游返回 false；
    /// 冷却到期自动进入半开，放行一个探测请求。
    ///
    /// `auto_disable` 为「自动禁用」是否对该上游生效（全局总开关 + 渠道 extra，
    /// 由 [`crate::state::AppState::auto_disable_active`] 计算）。为 false 时熔断完全旁路：
    /// 忽略 DB 冷却与内存状态直接放行（手动禁用仍然拦截）。
    pub fn allow(&self, up: &UpstreamRow, auto_disable: bool) -> bool {
        if !up.enabled || up.disabled_by.as_deref() == Some("manual") {
            return false;
        }
        let id = up.id;
        // 自动禁用被关闭：连残留状态一并清掉，避免开关重新打开后旧冷却继续拦流量
        // （渠道被自动禁用期间关闭开关 → 下一个请求立即回到候选池）。
        if !auto_disable {
            self.reset(id);
            return true;
        }
        let now = Utc::now();
        // 重启恢复：熔断自动禁用会回写 DB（disabled_by='auto' + cooldown_until），
        // 而内存状态机重启即空。冷启动后若 DB 行仍处于冷却期，把状态导入 Open 并拒绝放行，
        // 避免重启/滚动更新绕过冷却直接把流量打向已知故障上游；冷却已过期的 auto 行不拦截
        // （走下方 None → Closed 正常放行，成功后续 on_success 会清 DB 状态）。
        if up.disabled_by.as_deref() == Some("auto") {
            if let Some(until) = up.cooldown_until {
                if until > now {
                    let mut states = self
                        .states
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    states.entry(id).or_insert_with(|| BreakerState::Open {
                        until,
                        consecutive_opens: up.consecutive_failures.max(1) as u32,
                    });
                    return false;
                }
            }
        }
        let mut states = self
            .states
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match states.get(&id).cloned() {
            None => {
                states.insert(id, BreakerState::Closed { failures: 0 });
                true
            }
            Some(BreakerState::Closed { .. }) => true,
            Some(BreakerState::Open {
                until,
                consecutive_opens,
            }) => {
                if now < until {
                    false
                } else {
                    states.insert(id, BreakerState::HalfOpen { consecutive_opens });
                    self.halfopen_since
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .insert(id, now);
                    true
                }
            }
            Some(BreakerState::HalfOpen { .. }) => {
                // 已有探测在飞，默认拒绝；仅当半开状态持续超时未收敛时重置放行，防死锁。
                let stuck = self
                    .halfopen_since
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .get(&id)
                    .cloned()
                    .map(|since| (now - since).num_seconds() >= HALFOPEN_TIMEOUT_SECS)
                    .unwrap_or(false);
                if stuck {
                    self.halfopen_since
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .insert(id, now);
                    true
                } else {
                    false
                }
            }
        }
    }

    /// 记录成功：清零失败计数；半开 → 关闭；若 DB 行为 auto 禁用则恢复
    /// （清除 disabled_by/cooldown_until，写回 consecutive_failures=0）。
    pub async fn on_success(&self, pool: &sqlx::PgPool, up: &UpstreamRow) {
        let id = up.id;
        {
            let mut states = self
                .states
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            states.insert(id, BreakerState::Closed { failures: 0 });
        }
        self.halfopen_since
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&id);

        if up.disabled_by.as_deref() == Some("auto") {
            let res = sqlx::query(
                "UPDATE upstreams SET disabled_by=NULL, cooldown_until=NULL, consecutive_failures=0 \
                 WHERE id=$1 AND disabled_by='auto'",
            )
            .bind(id)
            .execute(pool)
            .await;
            if let Err(e) = res {
                tracing::warn!(upstream = %up.name, error = %e, "熔断恢复写库失败");
            }
        }
    }

    /// 记录失败：连续失败 ≥ breaker_threshold → 自动禁用 + 冷却（默认 60s）
    /// 并回写 DB（disabled_by='auto', cooldown_until, consecutive_failures）；
    /// 半开探测失败 → 重新冷却，连续打开次数 +1，冷却时长指数退避（×2，上限 30min）。
    ///
    /// `auto_disable` 为 false（全局关闭 / 渠道 extra.auto_disable=false）时完全不计：
    /// 内存不累计连续失败、不冷却、不写 DB（失败仍由调用方照常记日志与故障转移）。
    pub async fn on_failure(&self, pool: &sqlx::PgPool, up: &UpstreamRow, auto_disable: bool) {
        if up.disabled_by.as_deref() == Some("manual") || !auto_disable {
            return;
        }
        let id = up.id;
        let now = Utc::now();
        let threshold = up.breaker_threshold.max(1) as u32;

        // 在锁内完成状态迁移（读→计算→**立即写回**，杜绝并发失败计数丢失）与 DB
        // 回写内容的推导；`await` 放在锁外，避免持有 std Mutex 跨 await。
        // DB 回写基于旧状态推导：并发下 FailuresOnly 可能略滞后于内存计数，
        // 但 Open 边界回写准确（重启恢复用，允许近似）。
        let (next, db) = {
            let mut states = self
                .states
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let state = states
                .get(&id)
                .cloned()
                .unwrap_or(BreakerState::Closed { failures: 0 });
            let (next, _) = next_on_failure(&state, threshold, now);
            states.insert(id, next.clone());

            // 离开 HalfOpen 时清理探测计时，避免残留。
            if matches!(state, BreakerState::HalfOpen { .. })
                && !matches!(next, BreakerState::HalfOpen { .. })
            {
                self.halfopen_since
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .remove(&id);
            }

            let db = match (&state, &next) {
                (BreakerState::Open { .. }, BreakerState::Open { .. }) => {
                    Some(DbUpdate::FailuresOnly {
                        failures: up.consecutive_failures.saturating_add(1),
                    })
                }
                (_, BreakerState::Open { until, .. }) => Some(DbUpdate::Open {
                    until: *until,
                    failures: match &state {
                        BreakerState::Closed { failures } => *failures as i32,
                        _ => threshold as i32,
                    },
                }),
                _ => None,
            };
            (next, db)
        };
        debug_assert_eq!(
            db.is_some(),
            matches!(next, BreakerState::Open { .. }),
            "DB 回写与开闸状态应一致"
        );

        if let Some(db) = db {
            let res = match db {
                DbUpdate::Open { until, failures } => {
                    sqlx::query(
                        "UPDATE upstreams SET disabled_by='auto', cooldown_until=$1, consecutive_failures=$2 \
                         WHERE id=$3 AND disabled_by IS DISTINCT FROM 'manual'",
                    )
                    .bind(until)
                    .bind(failures)
                    .bind(id)
                    .execute(pool)
                    .await
                }
                DbUpdate::FailuresOnly { failures } => {
                    sqlx::query("UPDATE upstreams SET consecutive_failures=$1 WHERE id=$2 AND disabled_by IS DISTINCT FROM 'manual'")
                        .bind(failures)
                        .bind(id)
                        .execute(pool)
                        .await
                }
            };
            if let Err(e) = res {
                tracing::warn!(upstream = %up.name, error = %e, "熔断失败回写 DB 失败");
            }
        }
        // 内存状态已在锁内推进，无需此处回写（见上）。
    }

    /// 手动启停后清除内存状态（由管理 API 调用）。
    pub fn reset(&self, upstream_id: Uuid) {
        self.states
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&upstream_id);
        self.halfopen_since
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&upstream_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn route(
        tag: &str,
        pattern: &str,
        priority: i32,
        weight: i32,
        enabled: bool,
        sort_order: i32,
    ) -> Arc<ModelRouteRow> {
        let now = Utc::now();
        Arc::new(ModelRouteRow {
            id: Uuid::new_v4(),
            model_pattern: pattern.into(),
            upstream_id: Uuid::new_v4(),
            override_model: Some(tag.into()),
            priority,
            weight,
            enabled,
            retries: 2,
            retry_status_codes: vec![429, 500],
            lock_upstream: false,
            sort_order,
            managed_by: None,
            created_at: now,
            updated_at: now,
        })
    }

    fn upstream(threshold: i32, disabled_by: Option<&str>) -> UpstreamRow {
        let now = Utc::now();
        UpstreamRow {
            id: Uuid::new_v4(),
            name: "up".into(),
            kind: "openai".into(),
            base_url: "http://localhost".into(),
            api_key_plain: None,
            oauth_plain: None,
            balance_key_plain: None,
            protocols: vec!["openai_chat".into()],
            enabled: true,
            timeout_ms: 300_000,
            breaker_threshold: threshold,
            probe_model: None,
            consecutive_failures: 0,
            disabled_by: disabled_by.map(String::from),
            cooldown_until: None,
            use_proxy: false,
            proxy_id: None,
            extra: serde_json::json!({}),
            derived: Default::default(),
            model_sync: "manual".into(),
            model_exclude: vec![],
            models_cache: serde_json::json!([]),
            models_fetched_at: None,
            created_at: now,
            updated_at: now,
        }
        .with_derived()
    }

    /// 用于测试的懒连接池：仅用于 on_success/on_failure 的 DB 写（连不上时仅记 warn，不影响状态机）。
    /// 使用极短 acquire_timeout 让连接失败快速返回，避免测试被默认 30s 超时拖慢。
    fn lazy_pool() -> sqlx::PgPool {
        sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(300))
            .connect_lazy("postgres://u:p@127.0.0.1:1/db")
            .unwrap()
    }

    #[test]
    fn pattern_matches_forms() {
        // "*" 匹配一切（含空串）
        assert!(pattern_matches("*", ""));
        assert!(pattern_matches("*", "gpt-4o"));
        assert!(pattern_matches("*", "anything"));

        // 前缀
        assert!(pattern_matches("gpt-*", "gpt-4o"));
        assert!(pattern_matches("gpt-*", "gpt-"));
        assert!(!pattern_matches("gpt-*", "gpt"));
        assert!(!pattern_matches("gpt-*", "claude-4o"));

        // 后缀
        assert!(pattern_matches("*-preview", "gpt-4o-preview"));
        assert!(pattern_matches("*-preview", "-preview"));
        assert!(!pattern_matches("*-preview", "gpt-4o"));

        // 多段
        assert!(pattern_matches("a*b*c", "axxbyyc"));
        assert!(pattern_matches("a*b*c", "abc"));
        assert!(pattern_matches("a*b*c", "aXbXc"));
        assert!(!pattern_matches("a*b*c", "aXb"));
        assert!(!pattern_matches("a*b*c", "bc"));

        // 无通配符的字面匹配
        assert!(pattern_matches("gpt-4o", "gpt-4o"));
        assert!(!pattern_matches("gpt-4o", "gpt-4o-mini"));

        // 空 pattern 只匹配空串
        assert!(pattern_matches("", ""));
        assert!(!pattern_matches("", "x"));

        // 其它 glob 元字符按字面量处理（不支持 ? / [）
        assert!(pattern_matches("a?c", "a?c"));
        assert!(!pattern_matches("a?c", "abc"));

        // 前后/星号与字面量交错
        assert!(pattern_matches("*x*", "axb"));
        assert!(!pattern_matches("*x*", "abc"));
        assert!(pattern_matches("x*", "xyz"));
        assert!(pattern_matches("*x", "zyx"));
        assert!(pattern_matches("*", "*"));
    }

    #[test]
    fn match_routes_indexed_matches_reference() {
        let routes: Vec<Arc<ModelRouteRow>> = vec![
            route("exact-a", "gpt-4o", 10, 1, true, 0),
            route("wild-a", "gpt-*", 10, 1, true, 1),
            route("wild-b", "*", 20, 1, true, 0),
            route("disabled", "gpt-4o", 5, 1, false, 0),
            route("other", "claude-*", 10, 1, true, 0),
        ];
        let index = RouteIndex::build(&routes);
        for model in ["gpt-4o", "gpt-4o-mini", "claude-3", "unknown"] {
            let a: Vec<Uuid> = match_routes(model, &routes).iter().map(|r| r.id).collect();
            let b: Vec<Uuid> = match_routes_indexed(model, &index)
                .iter()
                .map(|r| r.id)
                .collect();
            assert_eq!(a, b, "{model}");
        }
    }

    #[test]
    fn match_routes_filters_and_sorts() {
        let routes = vec![
            route("late-p10-s2", "gpt-*", 10, 1, true, 2),
            route("late-p20", "gpt-*", 20, 1, true, 0),
            route("disabled", "gpt-*", 5, 1, false, 0),
            route("nomatch", "claude-*", 5, 1, true, 0),
            route("early-p10-s0", "gpt-*", 10, 1, true, 0),
            route("early-p10-s1", "*", 10, 1, true, 1),
        ];
        let out = match_routes("gpt-4o", &routes);
        let tags: Vec<&str> = out
            .iter()
            .map(|r| r.override_model.as_deref().unwrap())
            .collect();
        assert_eq!(
            tags,
            vec!["early-p10-s0", "early-p10-s1", "late-p10-s2", "late-p20"]
        );
        assert!(out.iter().all(|r| r.enabled));
    }

    #[test]
    fn match_routes_dedups_same_upstream() {
        let first = route("first", "gpt-*", 10, 1, true, 0);
        let mut second = route("second", "*", 20, 1, true, 0);
        Arc::make_mut(&mut second).upstream_id = first.upstream_id;
        let out = match_routes("gpt-4o", &[second, first.clone()]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, first.id);
    }

    #[test]
    fn weighted_pick_distribution() {
        let routes = vec![
            route("w1", "a", 1, 1, true, 0),
            route("w3", "b", 1, 3, true, 0),
        ];
        let first_id = routes[0].id;
        let n = 1000;
        let mut hits = 0;
        for _ in 0..n {
            if let Some(r) = weighted_pick(&routes) {
                if r.id == first_id {
                    hits += 1;
                }
            }
        }
        let frac = hits as f64 / n as f64;
        // 期望约 0.25；容忍一定统计波动
        assert!(
            frac > 0.18 && frac < 0.32,
            "first-weight fraction observed {frac}"
        );
    }

    #[test]
    fn weighted_pick_edge_cases() {
        assert!(weighted_pick(&[]).is_none());
        let single = vec![route("s", "a", 1, 0, true, 0)]; // weight 0 → 视为 1
        assert_eq!(weighted_pick(&single).unwrap().id, single[0].id);
    }

    #[test]
    fn cooldown_secs_values() {
        assert_eq!(cooldown_secs(0), 60);
        assert_eq!(cooldown_secs(1), 120);
        assert_eq!(cooldown_secs(2), 240);
        assert_eq!(cooldown_secs(3), 480);
        assert_eq!(cooldown_secs(10), MAX_COOLDOWN_SECS);
        assert_eq!(cooldown_secs(1000), MAX_COOLDOWN_SECS);
    }

    #[test]
    fn next_on_failure_closed_state() {
        let now = Utc::now();
        // 未达阈值（failures=0 → 1）：仅内存计数，不回写
        let (s, wb) = next_on_failure(&BreakerState::Closed { failures: 0 }, 2, now);
        assert!(!wb);
        assert!(matches!(s, BreakerState::Closed { failures: 1 }));

        // 达到阈值（failures=1 → 2）：打开，默认冷却 60s，consecutive_opens=1
        let (s, wb) = next_on_failure(&BreakerState::Closed { failures: 1 }, 2, now);
        assert!(wb);
        match s {
            BreakerState::Open {
                until,
                consecutive_opens,
            } => {
                assert_eq!(consecutive_opens, 1);
                assert_eq!(until, now + Duration::seconds(60));
            }
            _ => panic!("期望 Open"),
        }
    }

    #[test]
    fn next_on_failure_halfopen_backoff() {
        let now = Utc::now();
        let (s, wb) = next_on_failure(
            &BreakerState::HalfOpen {
                consecutive_opens: 1,
            },
            5,
            now,
        );
        assert!(wb);
        match s {
            BreakerState::Open {
                until,
                consecutive_opens,
            } => {
                assert_eq!(consecutive_opens, 2);
                // 60s × 2^1 = 120s
                assert_eq!(until, now + Duration::seconds(120));
            }
            _ => panic!("期望 Open"),
        }
        // 连续打开次数再 +1 → 240s
        let (s2, _) = next_on_failure(
            &BreakerState::HalfOpen {
                consecutive_opens: 2,
            },
            5,
            now,
        );
        match s2 {
            BreakerState::Open {
                until,
                consecutive_opens,
            } => {
                assert_eq!(consecutive_opens, 3);
                assert_eq!(until, now + Duration::seconds(240));
            }
            _ => panic!("期望 Open"),
        }
    }

    #[test]
    fn next_on_failure_open_stays_open() {
        let now = Utc::now();
        let until = now + Duration::seconds(500);
        let (s, wb) = next_on_failure(
            &BreakerState::Open {
                until,
                consecutive_opens: 3,
            },
            5,
            now,
        );
        assert!(wb); // 仅需回写 DB consecutive_failures
        match s {
            BreakerState::Open {
                until: u,
                consecutive_opens,
            } => {
                assert_eq!(consecutive_opens, 3);
                assert_eq!(u, until); // until 不变
            }
            _ => panic!("期望仍为 Open"),
        }
    }

    #[tokio::test]
    async fn breaker_full_lifecycle() {
        let pool = lazy_pool();
        let br = Breaker::new();
        let up = upstream(2, None);
        let id = up.id;

        // 初始（无记录）→ 初始化 Closed 并放行
        assert!(br.allow(&up, true));

        // 一次失败（threshold=2，未达阈值）→ 仍在 Closed，放行
        br.on_failure(&pool, &up, true).await;
        assert!(br.allow(&up, true));
        assert!(matches!(
            br.states.lock().unwrap().get(&id).unwrap(),
            BreakerState::Closed { failures: 1 }
        ));

        // 第二次失败达到阈值 → Open，拒绝
        br.on_failure(&pool, &up, true).await;
        assert!(!br.allow(&up, true));
        assert!(matches!(
            br.states.lock().unwrap().get(&id).unwrap(),
            BreakerState::Open { .. }
        ));

        // 冷却到期：注入已过期的 Open → allow 转 HalfOpen 并放行一个探测
        br.states.lock().unwrap().insert(
            id,
            BreakerState::Open {
                until: Utc::now() - Duration::seconds(1),
                consecutive_opens: 1,
            },
        );
        assert!(br.allow(&up, true));
        // 探测在飞，再次 allow 应被拒绝
        assert!(!br.allow(&up, true));
        assert!(matches!(
            br.states.lock().unwrap().get(&id).unwrap(),
            BreakerState::HalfOpen { .. }
        ));

        // 半开探测成功 → 关闭，计数清零
        br.on_success(&pool, &up).await;
        assert!(matches!(
            br.states.lock().unwrap().get(&id).unwrap(),
            BreakerState::Closed { failures: 0 }
        ));
        assert!(br.allow(&up, true));
    }

    #[tokio::test]
    async fn breaker_halfopen_probe_failure_backoff() {
        let pool = lazy_pool();
        let br = Breaker::new();
        let up = upstream(2, None);
        let id = up.id;

        // 半开探测失败：consecutive_opens=1 → Open{opens:2, until≈now+120s}
        br.states.lock().unwrap().insert(
            id,
            BreakerState::HalfOpen {
                consecutive_opens: 1,
            },
        );
        let before = Utc::now();
        br.on_failure(&pool, &up, true).await;
        let after = Utc::now();
        let guard = br.states.lock().unwrap();
        match guard.get(&id).unwrap() {
            BreakerState::Open {
                until,
                consecutive_opens,
            } => {
                assert_eq!(*consecutive_opens, 2);
                let secs = (*until - before).num_seconds();
                assert!(
                    (115..=125).contains(&secs),
                    "cooldown should be ~120s, got {secs}s"
                );
                assert!(*until > after);
            }
            other => panic!("期望 Open，得到 {other:?}"),
        }
    }

    #[tokio::test]
    async fn breaker_halfopen_timeout_reset() {
        let br = Breaker::new();
        let up = upstream(2, None);
        let id = up.id;

        // 刚进入 HalfOpen（<120s）→ 拒绝
        br.states.lock().unwrap().insert(
            id,
            BreakerState::HalfOpen {
                consecutive_opens: 1,
            },
        );
        br.halfopen_since.lock().unwrap().insert(id, Utc::now());
        assert!(!br.allow(&up, true));

        // 持续超 120s 未收敛 → 重置计时并再放行一个
        br.halfopen_since
            .lock()
            .unwrap()
            .insert(id, Utc::now() - Duration::seconds(121));
        assert!(br.allow(&up, true));
    }

    #[tokio::test]
    async fn breaker_manual_disable_shortcircuit() {
        let pool = lazy_pool();
        let br = Breaker::new();
        let mut up = upstream(2, None);
        up.disabled_by = Some("manual".into());

        // manual 禁用：allow 恒为 false
        assert!(!br.allow(&up, true));

        // on_failure 遇到 manual 直接返回，不改变内存状态
        br.states
            .lock()
            .unwrap()
            .insert(up.id, BreakerState::Closed { failures: 0 });
        br.on_failure(&pool, &up, true).await;
        assert!(matches!(
            br.states.lock().unwrap().get(&up.id).unwrap(),
            BreakerState::Closed { failures: 0 }
        ));

        // reset 清除内存状态
        br.reset(up.id);
        assert!(br.states.lock().unwrap().get(&up.id).is_none());
    }

    #[tokio::test]
    async fn breaker_success_recovers_auto_disabled() {
        let pool = lazy_pool();
        let br = Breaker::new();
        let mut up = upstream(2, Some("auto"));
        up.consecutive_failures = 5;
        // DB 行为 auto 禁用：on_success 应清零计数并恢复
        br.on_success(&pool, &up).await;
        assert!(matches!(
            br.states.lock().unwrap().get(&up.id).unwrap(),
            BreakerState::Closed { failures: 0 }
        ));
    }

    #[tokio::test]
    async fn breaker_auto_disable_off_bypasses_state_and_db() {
        let pool = lazy_pool();
        let br = Breaker::new();
        let mut up = upstream(2, Some("auto"));
        up.consecutive_failures = 4;
        up.cooldown_until = Some(Utc::now() + Duration::seconds(120));

        // 关闭自动禁用：DB 冷却与内存状态一律旁路 → 放行，且残留状态被清掉
        assert!(br.allow(&up, false));
        assert!(br.states.lock().unwrap().get(&up.id).is_none());

        // 已 Open（内存冷却中）同样旁路
        br.states.lock().unwrap().insert(
            up.id,
            BreakerState::Open {
                until: Utc::now() + Duration::seconds(600),
                consecutive_opens: 5,
            },
        );
        assert!(br.allow(&up, false));
        assert!(br.states.lock().unwrap().get(&up.id).is_none());

        // on_failure 关闭时不计：内存不累计、不进入 Open（DB 回写同样跳过）
        br.on_failure(&pool, &up, false).await;
        assert!(br.states.lock().unwrap().get(&up.id).is_none());

        // 手动禁用仍然优先（关闭自动禁用不等于解除手动禁用）
        up.disabled_by = Some("manual".into());
        assert!(!br.allow(&up, false));

        // 开关重新打开：从干净状态开始正常熔断
        up.disabled_by = None;
        up.cooldown_until = None;
        up.consecutive_failures = 0;
        assert!(br.allow(&up, true));
        br.on_failure(&pool, &up, true).await;
        br.on_failure(&pool, &up, true).await;
        assert!(!br.allow(&up, true));
    }

    #[test]
    fn breaker_effective_from_global_and_channel_flags() {
        // 生效条件 = 全局开启 && 渠道未显式关闭
        let cases = [
            (true, None, true),
            (true, Some(true), true),
            (true, Some(false), false),
            (false, None, false),
            (false, Some(true), false),
            (false, Some(false), false),
        ];
        for (global, channel, want) in cases {
            let mut up = upstream(5, None);
            if let Some(v) = channel {
                up.extra = serde_json::json!({ crate::entities::AUTO_DISABLE_EXTRA_KEY: v });
                up.rebuild_derived();
            }
            assert_eq!(
                global && up.auto_disable_allowed(),
                want,
                "global={global} channel={channel:?}"
            );
        }
        // 非布尔值（字符串/数字/null）不视为关闭
        for extra in [
            serde_json::json!({ crate::entities::AUTO_DISABLE_EXTRA_KEY: "false" }),
            serde_json::json!({ crate::entities::AUTO_DISABLE_EXTRA_KEY: 0 }),
            serde_json::json!({ crate::entities::AUTO_DISABLE_EXTRA_KEY: null }),
            serde_json::json!({}),
        ] {
            assert!(crate::entities::auto_disable_allowed_in(&extra), "{extra}");
        }
    }

    #[tokio::test]
    async fn breaker_db_cooldown_blocks_after_restart() {
        // 进程重启后内存状态为空，但 DB 行 disabled_by='auto' 且冷却未到期 →
        // allow() 应拒绝放行并导入 Open 状态（冷却期内的流量不得直击故障上游）。
        let _pool = lazy_pool();
        let br = Breaker::new();
        let mut up = upstream(2, Some("auto"));
        up.consecutive_failures = 4;
        up.cooldown_until = Some(Utc::now() + Duration::seconds(120));
        assert!(!br.allow(&up, true));
        assert!(matches!(
            br.states.lock().unwrap().get(&up.id).unwrap(),
            BreakerState::Open {
                consecutive_opens: 4,
                ..
            }
        ));
        // 冷却已过期（如重放刚过期的半开窗口）：放行探测，且不导入 Open
        br.reset(up.id);
        up.cooldown_until = Some(Utc::now() - Duration::seconds(1));
        assert!(br.allow(&up, true));
        assert!(matches!(
            br.states.lock().unwrap().get(&up.id).unwrap(),
            BreakerState::Closed { failures: 0 }
        ));
        // 内存已有状态时 DB 冷却不覆盖内存判定（仍在 Open 窗口内 → 拒绝）
        br.states.lock().unwrap().insert(
            up.id,
            BreakerState::Open {
                until: Utc::now() + Duration::seconds(30),
                consecutive_opens: 1,
            },
        );
        assert!(!br.allow(&up, true));
    }
}

#[cfg(test)]
mod sticky_tests {
    use super::*;

    #[test]
    fn sticky_map_pin_get_update() {
        let m = StickyMap::default();
        let k = Uuid::new_v4();
        // 未 pin → None
        assert!(m.get(k, "m").is_none());
        let up1 = Uuid::new_v4();
        m.pin(k, "m", up1);
        assert_eq!(m.get(k, "m"), Some(up1));
        // 不同模型互不粘
        assert!(m.get(k, "other").is_none());
        // 不同 Key 互不粘
        assert!(m.get(Uuid::new_v4(), "m").is_none());
        // 覆盖更新
        let up2 = Uuid::new_v4();
        m.pin(k, "m", up2);
        assert_eq!(m.get(k, "m"), Some(up2));
    }
}
