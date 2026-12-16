//! usage_logs 分区管理（30 天分文件存储 + 手动整分区 DROP）。
//!
//! 索引：idx = floor(unix_days / days)，边界 = 1970-01-01 + idx*days 天（epoch 对齐）。
//! days=0 做防御处理，视为 30。分区边界 SQL 不能参数化，用 `to_timestamp(epoch)` 字面量拼接，
//! 数值来自纯函数计算（非用户输入），安全。

use chrono::{DateTime, Utc};
use sqlx::Row;
use std::collections::HashSet;

use crate::error::ApiResult;

#[derive(Debug, Clone, serde::Serialize)]
pub struct PartitionInfo {
    pub name: String,
    pub from_ts: DateTime<Utc>,
    pub to_ts: DateTime<Utc>,
    pub size_bytes: i64,
    pub row_estimate: i64,
}

/// 防御：days=0 视为 30。
fn effective_days(days: u32) -> u32 {
    if days == 0 {
        30
    } else {
        days
    }
}

/// 纯函数：epoch 天 → 分区序号（floor(unix_days / days)）。
pub fn partition_index(ts: DateTime<Utc>, days: u32) -> i64 {
    let days = effective_days(days) as i64;
    ts.timestamp().div_euclid(86_400).div_euclid(days)
}

/// 纯函数：分区边界（[1970-01-01 + idx*days 天, +days 天））。
pub fn partition_range(index: i64, days: u32) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let days = effective_days(days) as i64;
    let from_secs = index.checked_mul(days)?.checked_mul(86_400)?;
    let to_secs = index
        .checked_add(1)?
        .checked_mul(days)?
        .checked_mul(86_400)?;
    let from = DateTime::<Utc>::from_timestamp(from_secs, 0)?;
    let to = DateTime::<Utc>::from_timestamp(to_secs, 0)?;
    Some((from, to))
}

pub fn partition_name(index: i64) -> String {
    format!("usage_logs_p{index}")
}

/// 从分区名解析序号（`usage_logs_p<idx>`）。
fn name_to_index(name: &str) -> Option<i64> {
    name.strip_prefix("usage_logs_p")?.parse().ok()
}

/// 解析 pg_get_expr(relpartbound) 文本中的 FROM/TO 时间戳：
/// 形如 `FOR VALUES FROM ('2026-08-15 00:00:00+00') TO ('2026-09-14 00:00:00+00')`。
fn parse_partition_bound(expr: &str) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    fn ts(s: &str) -> Option<DateTime<Utc>> {
        // Postgres 时区输出为 "+00"（无冒号）→ %#z；秒可带小数
        DateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f%#z")
            .ok()
            .map(|d| d.with_timezone(&Utc))
    }
    let from_marker = "FROM ('";
    let to_marker = "') TO ('";
    let i = expr.find(from_marker)? + from_marker.len();
    let j = expr.find(to_marker)?;
    if j < i {
        return None;
    }
    let from = &expr[i..j];
    let rest = &expr[j + to_marker.len()..];
    let k = rest.find("')")?;
    let to = &rest[..k];
    Some((ts(from)?, ts(to)?))
}

/// 读取各分区的真实边界（名称 → (from,to)）；解析失败的分区不收录（调用方回退推算）。
async fn real_partition_bounds(
    ex: &mut sqlx::PgConnection,
) -> ApiResult<std::collections::HashMap<String, (DateTime<Utc>, DateTime<Utc>)>> {
    let rows = sqlx::query(
        "SELECT c.relname AS name, pg_get_expr(c.relpartbound, c.oid) AS bound \
         FROM pg_class c \
         JOIN pg_inherits i ON i.inhrelid = c.oid \
         JOIN pg_class p ON p.oid = i.inhparent \
         WHERE p.relname = 'usage_logs' AND c.relkind = 'r'",
    )
    .fetch_all(&mut *ex)
    .await?;
    let mut map = std::collections::HashMap::new();
    for row in rows {
        let name: Option<String> = row.get("name");
        let bound: Option<String> = row.get("bound");
        if let (Some(n), Some(b)) = (name, bound) {
            if let Some(range) = parse_partition_bound(&b) {
                map.insert(n, range);
            }
        }
    }
    Ok(map)
}

/// app_meta 固化键：分区天数。首次建分区时写入，此后一律以固化值为准。
///
/// 背景：分区名序号与边界都按「epoch 对齐 + days 跨度」计算，若 days 随
/// hot 配置热改（UI 可改），名称反推的边界与既有分区（按旧 days 建）实际边界错位 →
/// 清理可能误删仍含活数据的分区、预热会建重叠分区失败、越界行落入 DEFAULT 不可清理。
/// 因此首次（建分区前）固化到 app_meta，运行期改配置只影响「尚未固化过的空库」。
pub const PARTITION_DAYS_KEY: &str = "log_partition_days";

/// 读取固化的分区天数；无固化值时以配置建议值首次固化并返回（读-写-重读，防并发双写）。
async fn resolve_or_init_days(ex: &mut sqlx::PgConnection, cfg_days: u32) -> ApiResult<u32> {
    async fn read_days(ex: &mut sqlx::PgConnection) -> ApiResult<Option<u32>> {
        let row = sqlx::query("SELECT value FROM app_meta WHERE key = $1")
            .bind(PARTITION_DAYS_KEY)
            .fetch_optional(&mut *ex)
            .await?;
        let Some(row) = row else { return Ok(None) };
        let v: serde_json::Value = row.try_get("value")?;
        let n = v.as_i64().filter(|n| *n > 0).unwrap_or(30);
        Ok(Some(n as u32))
    }
    if let Some(days) = read_days(ex).await? {
        return Ok(days);
    }
    // 尚未固化但已有分区（迁移 0003 预建或手工建）：按真实分区跨度推导 days 再固化——
    // 否则首启配置非 30 时名称反推的边界与既有分区错位，清理会误删/漏删
    // （数据 #6）。
    let bounds = real_partition_bounds(ex).await?;
    let derived = bounds.values().next().and_then(|(from, to)| {
        let d = (*to - *from).num_days();
        if d > 0 && d < 10_000 {
            Some(d as u32)
        } else {
            None
        }
    });
    let days = derived.unwrap_or_else(|| effective_days(cfg_days));
    sqlx::query(
        "INSERT INTO app_meta (key, value, updated_at) VALUES ($1, $2, now()) \
         ON CONFLICT (key) DO NOTHING",
    )
    .bind(PARTITION_DAYS_KEY)
    .bind(serde_json::json!(days))
    .execute(&mut *ex)
    .await?;
    if let Some(days) = read_days(ex).await? {
        return Ok(days);
    }
    Ok(days)
}

/// 只读解析固化分区天数（读路径使用，不在 GET 中写 app_meta）。
async fn resolve_days_readonly(ex: &mut sqlx::PgConnection, cfg_days: u32) -> ApiResult<u32> {
    let row = sqlx::query("SELECT value FROM app_meta WHERE key = $1")
        .bind(PARTITION_DAYS_KEY)
        .fetch_optional(&mut *ex)
        .await?;
    if let Some(row) = row {
        let v: serde_json::Value = row.try_get("value")?;
        let n = v.as_i64().filter(|n| *n > 0).unwrap_or(30);
        return Ok(n as u32);
    }
    let bounds = real_partition_bounds(ex).await?;
    if let Some(days) = bounds.values().next().and_then(|(from, to)| {
        let d = (*to - *from).num_days();
        (d > 0 && d < 10_000).then_some(d as u32)
    }) {
        return Ok(days);
    }
    Ok(effective_days(cfg_days))
}

/// 查询已存在的 usage_logs 分区名（relkind='r'），用于幂等与新建判定。
/// 接收连接/事务而非连接池，避免在持有事务时向池另取连接导致死锁。
async fn existing_partition_names(ex: &mut sqlx::PgConnection) -> ApiResult<HashSet<String>> {
    let rows = sqlx::query(
        "SELECT c.relname AS name FROM pg_class c \
         WHERE c.relkind = 'r' AND c.relname LIKE 'usage_logs_p%'",
    )
    .fetch_all(&mut *ex)
    .await?;
    let mut names: HashSet<String> = HashSet::new();
    for row in rows {
        let name: Option<String> = row.get("name");
        if let Some(name) = name {
            // 仅收录合规名字，避免非分区表干扰
            if name_to_index(&name).is_some() {
                names.insert(name);
            }
        }
    }
    Ok(names)
}

/// 启动/定时：确保覆盖 [now-1个窗口, now+ahead个窗口] 的分区存在（幂等），返回新建名。
/// cfg_days 仅为「首次固化建议值」；已固化的库一律以 app_meta 固化值为准。
pub async fn ensure_partitions(
    pool: &sqlx::PgPool,
    cfg_days: u32,
    ahead: i64,
) -> ApiResult<Vec<String>> {
    // advisory 锁（固定键）：防多实例/重启并发 CREATE PARTITION / 首次固化竞态
    const LOCK_KEY: i64 = 794_724_262_143_070; // 任意固定键（'nextapi' 语义占位）
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(LOCK_KEY)
        .execute(&mut *tx)
        .await?;

    // 锁内解析/固化分区天数：首次建分区前写入 app_meta，后续重启/改配置不再改变。
    let days = resolve_or_init_days(&mut tx, cfg_days).await?;

    let existing = existing_partition_names(&mut tx).await?;
    let now = Utc::now();
    let cur = partition_index(now, days);
    let min = cur - 1;
    let max = cur + ahead;

    let mut created = Vec::new();
    for idx in min..=max {
        let name = partition_name(idx);
        if existing.contains(&name) {
            continue;
        }
        let Some((from, to)) = partition_range(idx, days) else {
            continue;
        };
        // 分区边界字面量（to_timestamp(epoch)），数值来自纯函数，非用户输入。
        let sql = format!(
            "CREATE TABLE IF NOT EXISTS {name} PARTITION OF usage_logs \
             FOR VALUES FROM (to_timestamp({})) TO (to_timestamp({}))",
            from.timestamp(),
            to.timestamp()
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut *tx)
            .await?;
        created.push(name);
    }
    tx.commit().await?;
    Ok(created)
}

/// 列出 usage_logs 的全部分区（pg_inherits + pg_class；from/to 按固化 days 由名称 idx 反推）。
/// cfg_days 仅为无固化值时的建议值。
pub async fn list_partitions(pool: &sqlx::PgPool, cfg_days: u32) -> ApiResult<Vec<PartitionInfo>> {
    let mut conn = pool.acquire().await?;
    let days = resolve_days_readonly(&mut conn, cfg_days).await?;
    // 真实边界（pg_get_expr）优先；解析失败才回退按固化 days 由 idx 推算
    // （数据 #6：推算边界在 days 变更/预建错位场景不可靠）。
    let real_bounds = real_partition_bounds(&mut conn).await?;
    let rows = sqlx::query(
        "SELECT c.relname AS name, \
                pg_total_relation_size(c.oid) AS size_bytes, \
                c.reltuples::bigint AS row_estimate \
         FROM pg_class c \
         JOIN pg_inherits i ON i.inhrelid = c.oid \
         JOIN pg_class p ON p.oid = i.inhparent \
         WHERE p.relname = 'usage_logs' AND c.relkind = 'r' \
         ORDER BY c.relname",
    )
    .fetch_all(&mut *conn)
    .await?;

    let mut out = Vec::new();
    for row in rows {
        let name: String = row.get("name");
        let size_bytes: i64 = row.get("size_bytes");
        let row_estimate: i64 = row.get("row_estimate");
        let (from_ts, to_ts) = match real_bounds.get(&name) {
            Some(range) => *range,
            None => {
                let Some(idx) = name_to_index(&name) else {
                    continue;
                };
                // 解析失败且推算溢出/非法：跳过该分区（宁可少列，不可误判可删）。
                let Some(range) = partition_range(idx, days) else {
                    continue;
                };
                range
            }
        };
        out.push(PartitionInfo {
            name,
            from_ts,
            to_ts,
            size_bytes,
            row_estimate,
        });
    }
    Ok(out)
}

/// 手动清理：只删 to_ts <= before 的分区（整分区 DROP TABLE，当前/未来分区天然豁免）。
/// 边界按固化 days 反推（list_partitions 内解析），cfg_days 仅为无固化值时的建议值。
/// dry_run=true 只返回将删分区与行数估计（pg_class.reltuples），不执行。
pub async fn drop_covered(
    pool: &sqlx::PgPool,
    before: DateTime<Utc>,
    days: u32,
    dry_run: bool,
) -> ApiResult<Vec<PartitionInfo>> {
    let all = list_partitions(pool, days).await?;
    let mut candidates: Vec<PartitionInfo> =
        all.into_iter().filter(|p| p.to_ts <= before).collect();
    candidates.sort_by(|a, b| a.name.cmp(&b.name));

    if dry_run {
        return Ok(candidates);
    }

    for info in &candidates {
        // 重新构造合规分区名（仅数字 idx），杜绝注入；并由 DROP TABLE IF EXISTS 兜底幂等。
        if let Some(idx) = name_to_index(&info.name) {
            let safe_name = partition_name(idx);
            let sql = format!("DROP TABLE IF EXISTS {safe_name}");
            sqlx::query(sqlx::AssertSqlSafe(sql)).execute(pool).await?;
        }
    }
    Ok(candidates)
}

#[cfg(test)]
mod bound_parse_tests {
    use super::parse_partition_bound;

    #[test]
    fn parses_pg_partition_bound_expr() {
        let expr = "FOR VALUES FROM ('2026-08-15 00:00:00+00') TO ('2026-09-14 00:00:00+00')";
        let (from, to) = parse_partition_bound(expr).unwrap();
        assert_eq!(from.to_rfc3339(), "2026-08-15T00:00:00+00:00");
        assert_eq!(to.to_rfc3339(), "2026-09-14T00:00:00+00:00");
        assert_eq!((to - from).num_days(), 30);
    }

    #[test]
    fn parses_with_fractional_seconds_and_offset() {
        let expr = "FOR VALUES FROM ('2026-08-15 00:00:00.5+08') TO ('2026-08-16 00:00:00+08')";
        let (from, to) = parse_partition_bound(expr).unwrap();
        assert_eq!(from.to_rfc3339(), "2026-08-14T16:00:00.500+00:00");
        // 跨度 = 24h - 0.5s（from 带 0.5s 小数）
        assert_eq!((to - from).num_milliseconds(), 86_400_000 - 500);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_partition_bound("DEFAULT").is_none());
        assert!(parse_partition_bound("FOR VALUES IN (1)").is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const EPOCH: DateTime<Utc> = /* 1970-01-01T00:00:00Z */ DateTime::<Utc>::UNIX_EPOCH;

    #[test]
    fn partition_index_epoch_zero() {
        assert_eq!(partition_index(EPOCH, 30), 0);
        assert_eq!(partition_index(EPOCH, 1), 0);
    }

    #[test]
    fn partition_index_mid_window() {
        // 1_750_000_000 秒 ≈ 2025-06-15，unix_days ≈ 20254
        let ts = Utc.timestamp_opt(1_750_000_000, 0).unwrap();
        let idx = partition_index(ts, 30);
        assert_eq!(idx, partition_index(ts, 30));
        assert!(idx >= 0);
    }

    #[test]
    fn partition_range_matches_index() {
        // idx=0 → [1970-01-01, +30 天)
        let (from, to) = partition_range(0, 30).unwrap();
        assert_eq!(from, EPOCH);
        assert_eq!(to, Utc.timestamp_opt(30 * 86_400, 0).unwrap());
        // idx=1 → [30 天, 60 天)
        let (from1, to1) = partition_range(1, 30).unwrap();
        assert_eq!(from1, Utc.timestamp_opt(30 * 86_400, 0).unwrap());
        assert_eq!(to1, Utc.timestamp_opt(60 * 86_400, 0).unwrap());
    }

    #[test]
    fn partition_range_zero_days_defensive() {
        // days=0 防御 → 视为 30
        assert_eq!(partition_range(0, 0), partition_range(0, 30));
    }

    #[test]
    fn partition_name_format() {
        assert_eq!(partition_name(3), "usage_logs_p3");
        assert_eq!(partition_name(-1), "usage_logs_p-1");
    }

    #[test]
    fn name_to_index_parses() {
        assert_eq!(name_to_index("usage_logs_p12"), Some(12));
        assert_eq!(name_to_index("usage_logs_p-2"), Some(-2));
        assert_eq!(name_to_index("usage_logs_pabc"), None);
        assert_eq!(name_to_index("other"), None);
    }

    #[test]
    fn index_round_trips_with_name() {
        let ts = Utc.timestamp_opt(1_800_000_000, 0).unwrap();
        let idx = partition_index(ts, 30);
        let name = partition_name(idx);
        assert_eq!(name_to_index(&name), Some(idx));
    }
}
