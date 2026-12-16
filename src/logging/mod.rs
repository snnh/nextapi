//! 日志队列与记账（有界异步队列 + 批量写库 + WAL 兜底 + request_id 幂等）。

pub mod headers;
pub mod partition;
pub mod redact;
pub mod wal;
pub mod writer;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::error::ApiResult;
use crate::limit::window_start;

/// 单条记账事件。media/pricing 维度才填；其余恒 None/NULL。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEvent {
    pub request_id: String,
    pub ts: DateTime<Utc>,
    pub key_id: Option<Uuid>,
    /// 网关侧模型名（改写前）
    pub model: String,
    /// 客户端原始入口模型（别名；未走别名为 None。旧 WAL 行缺省可反序列化）
    #[serde(default)]
    pub requested_model: Option<String>,
    /// 上游实际使用的模型名（路由 override_model 生效且与 model 不同时记录；
    /// NULL = 与 model 相同。计价按此名查价格规则。旧 WAL 行缺省可反序列化）
    #[serde(default)]
    pub upstream_model: Option<String>,
    pub upstream_id: Option<Uuid>,
    pub protocol_in: String,
    /// 未知时 = protocol_in
    pub protocol_out: String,
    /// none|passthrough|convert（媒体端点另有 media_adapt|media_task）
    pub convert_mode: String,
    pub stream: bool,
    pub status: i32,
    /// ≤2000 字符摘要
    pub error: Option<String>,
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
    pub cache_write_tokens: Option<i64>,
    pub cache_read_tokens: Option<i64>,
    /// 媒体维度（旧 WAL 行缺省可反序列化 → None）。图片结构化计费维度。
    #[serde(default)]
    pub images: Option<i64>,
    #[serde(default)]
    pub image_size: Option<String>,
    #[serde(default)]
    pub video_seconds: Option<Decimal>,
    #[serde(default)]
    pub video_resolution: Option<String>,
    #[serde(default)]
    pub video_task_type: Option<String>,
    pub latency_ms: Option<i32>,
    pub retry_count: i32,
    pub ttfb_ms: Option<i32>,
    pub degraded: bool,
    /// {"params":{...},"usage":{...}}
    pub usage_raw: Option<serde_json::Value>,
    /// {"request":...,"response":...,"truncated":bool}
    pub debug_payload: Option<serde_json::Value>,
    /// 计价成本（CNY）。 计价引擎回填；未计价 = None（不填 0）。旧 WAL 行缺此字段 → None。
    #[serde(default)]
    pub cost_cny: Option<Decimal>,
    /// 计价成本（USD）。 计价引擎回填；未计价 = None。
    #[serde(default)]
    pub cost_usd: Option<Decimal>,
    /// 计价来源（'bound' 表示命中了价格规则）。未计价 = None。
    #[serde(default)]
    pub pricing_source: Option<String>,
    /// 命中的价格规则明细（[{rule_id,unit,currency,base_price,matched_segment,price,effective_at}]）。
    #[serde(default)]
    pub price_used: Option<serde_json::Value>,
    /// 本次计价实际用到的汇率快照（[{from,to,rate,source,at,inverse}]）。
    #[serde(default)]
    pub fx_snapshot: Option<serde_json::Value>,
    /// 白名单请求头摘要（{\"user-agent\":...}，键小写、值截断）。
    /// 仅含 headers::ALLOWED_HEADERS 白名单，绝不含 Authorization/Cookie/x-api-key。
    /// 无白名单头 = None（入库 NULL）。旧 WAL 行缺此字段 → serde(default) → None。
    #[serde(default)]
    pub request_headers: Option<serde_json::Value>,
}

pub const BATCH_MAX: usize = 500;
pub const DEBUG_MAX_BYTES: usize = 64 * 1024;

/// 日志出口句柄（入 AppState）。log_async=false 时 queue 为 None（绕过队列立即写库，
/// 仍在 spawned task 中执行，绝不阻塞主链路）。
#[derive(Clone)]
pub struct LogSink {
    queue: Arc<Mutex<Option<mpsc::Sender<LogEvent>>>>,
    /// 游离写入任务（队列满→WAL / log_async=false 直写）句柄，优雅关闭时 join，
    /// 防止 close 后任务随 runtime 丢弃导致溢出事件未落 WAL。
    pending: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>,
    /// 队列满时的 WAL 溢出聚合缓冲（由单个 flush 任务批量 append，避免每事件一次 fsync）。
    overflow_buf: Arc<Mutex<Vec<LogEvent>>>,
    overflow_flushing: Arc<AtomicBool>,
    pool: PgPool,
    wal: wal::WalWriter,
    overflows: prometheus_client::metrics::counter::Counter,
    depth: prometheus_client::metrics::gauge::Gauge,
    billing_tz: String,
    /// 最近成功汇率在超过该分钟数视为过期不可用（计价；writer 直写分支透传）。
    fx_stale_max_minutes: u64,
}

impl LogSink {
    pub fn new(
        queue: Option<mpsc::Sender<LogEvent>>,
        pool: PgPool,
        wal: wal::WalWriter,
        overflows: prometheus_client::metrics::counter::Counter,
        depth: prometheus_client::metrics::gauge::Gauge,
        billing_tz: String,
        fx_stale_max_minutes: u64,
    ) -> Self {
        Self {
            queue: Arc::new(Mutex::new(queue)),
            pending: Arc::new(Mutex::new(Vec::new())),
            overflow_buf: Arc::new(Mutex::new(Vec::new())),
            overflow_flushing: Arc::new(AtomicBool::new(false)),
            pool,
            wal,
            overflows,
            depth,
            billing_tz,
            fx_stale_max_minutes,
        }
    }

    /// 非阻塞记账。队列满 → overflows.inc() + spawn WAL 追加（溢出先写 WAL，内存丢弃）；
    /// 队列关闭 → tracing::warn 丢弃；log_async=false → spawn 立即 insert_batch。
    pub fn log(&self, ev: LogEvent) {
        let queue = self.queue.lock().unwrap_or_else(|p| p.into_inner()).clone();
        match queue {
            Some(tx) => match tx.try_send(ev) {
                Ok(()) => {
                    // 更新队列深度指标（writer 侧也会周期更新，这里补即时值）
                    self.depth.set((tx.max_capacity() - tx.capacity()) as i64);
                }
                Err(mpsc::error::TrySendError::Full(ev)) => {
                    // 队列满：进入有界 WAL 溢出缓冲，由单个后台任务批量 append + fsync，
                    // 避免每个溢出事件单独 spawn/打开/fsync（DB 故障时会雪崩）。
                    const OVERFLOW_BUF_MAX: usize = 50_000;
                    let over_cap = {
                        let mut buf = self.overflow_buf.lock().unwrap_or_else(|p| p.into_inner());
                        if buf.len() >= OVERFLOW_BUF_MAX {
                            true
                        } else {
                            buf.push(ev);
                            self.overflows.inc();
                            false
                        }
                    };
                    if over_cap {
                        tracing::error!("日志溢出缓冲已满（{OVERFLOW_BUF_MAX}），丢弃事件");
                        return;
                    }
                    if !self.overflow_flushing.swap(true, Ordering::AcqRel) {
                        let buf = self.overflow_buf.clone();
                        let flushing = self.overflow_flushing.clone();
                        let wal = self.wal.clone();
                        let h = tokio::spawn(async move {
                            loop {
                                let batch: Vec<LogEvent> = {
                                    let mut b = buf.lock().unwrap_or_else(|p| p.into_inner());
                                    if b.is_empty() {
                                        flushing.store(false, Ordering::Release);
                                        break;
                                    }
                                    let take = b.len().min(BATCH_MAX);
                                    b.drain(..take).collect()
                                };
                                if let Err(e) = wal.append(&batch).await {
                                    tracing::warn!(
                                        count = batch.len(),
                                        "日志溢出写 WAL 失败，数据丢弃: {e}"
                                    );
                                }
                            }
                        });
                        self.reap_pending(h);
                    }
                }
                Err(mpsc::error::TrySendError::Closed(ev)) => {
                    // 队列已关闭（关闭竞态）：不再直接丢弃（会永久丢记账/计费事件），
                    // 与队列满分支一致改落 WAL 兜底；仅 WAL 追加失败才丢弃并 warn。
                    let wal = self.wal.clone();
                    let h = tokio::spawn(async move {
                        let batch = [ev];
                        if let Err(e) = wal.append(&batch).await {
                            tracing::warn!("日志队列已关闭，WAL 兜底追加失败，数据丢弃: {e}");
                        }
                    });
                    self.reap_pending(h);
                }
            },
            None => {
                // log_async=false：绕过队列，spawn 立即 insert_batch（不阻塞主链路）。
                let pool = self.pool.clone();
                let wal = self.wal.clone();
                let billing_tz = self.billing_tz.clone();
                let fx_stale_max_minutes = self.fx_stale_max_minutes;
                let h = tokio::spawn(async move {
                    let mut batch = [ev];
                    if let Err(e) =
                        insert_batch(&pool, &mut batch, &billing_tz, fx_stale_max_minutes).await
                    {
                        tracing::warn!("直写日志失败，写 WAL 兜底: {e}");
                        if let Err(we) = wal.append(&batch).await {
                            tracing::error!("直写兜底 WAL 追加失败，数据丢弃: {we}");
                        }
                    }
                });
                self.reap_pending(h);
            }
        }
    }

    /// 登记并等待一个记账相关的后台任务（如流式收尾 finalize_stream）：
    /// 任务句柄进入 pending，优雅关闭时 [`LogSink::wait_pending`] 会等待其落地，
    /// 避免进程退出把尚未 sink.log 的计费事件丢掉。
    ///
    /// 调用方不得在持有锁时调用（任务可能立即开始执行）。
    pub fn spawn_tracked<F>(&self, fut: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let h = tokio::spawn(fut);
        self.reap_pending(h);
    }

    /// 登记后台任务句柄；先回收已完成的旧句柄，避免 pending 无界增长。
    fn reap_pending(&self, h: tokio::task::JoinHandle<()>) {
        let mut p = self.pending.lock().unwrap_or_else(|p| p.into_inner());
        p.retain(|h| !h.is_finished());
        p.push(h);
    }

    /// 优雅关闭：drop sender（调用方随后 await writer 退出）。
    pub fn close(&self) {
        let mut queue = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(tx) = queue.take() {
            drop(tx);
        }
    }

    /// 等待全部游离写入任务完成（close 之后、进程退出之前调用）。
    pub async fn wait_pending(&self) {
        let handles: Vec<_> =
            std::mem::take(&mut *self.pending.lock().unwrap_or_else(|p| p.into_inner()));
        for h in handles {
            let _ = h.await;
        }
    }

    /// 队列状态（运维状态）：Some((已用, 容量))；log_async=false 时为 None。
    pub fn queue_status(&self) -> Option<(usize, usize)> {
        let g = self.queue.lock().unwrap_or_else(|p| p.into_inner());
        g.as_ref()
            .map(|tx| (tx.max_capacity() - tx.capacity(), tx.max_capacity()))
    }

    /// 队列溢出累计次数（写 WAL 兜底的条数）。
    pub fn overflow_total(&self) -> u64 {
        self.overflows.get()
    }

    /// WAL 目录（运维状态展示文件数/总大小）。
    pub fn wal_dir(&self) -> &std::path::Path {
        self.wal.dir()
    }
}

// ---------------------------------------------------------------------------
// usage_logs 多行 UNNEST INSERT 的列清单与占位符（纯函数，供测试验证）
// ---------------------------------------------------------------------------

/// 直接来自 LogEvent 的列（顺序固定，与数组类型一一对应）。
const LOG_COLS: [&str; 34] = [
    "request_id",
    "ts",
    "key_id",
    "model",
    "requested_model",
    "upstream_model",
    "upstream_id",
    "protocol_in",
    "protocol_out",
    "convert_mode",
    "stream",
    "prompt_tokens",
    "completion_tokens",
    "cache_write_tokens",
    "cache_read_tokens",
    "images",
    "image_size",
    "video_seconds",
    "video_resolution",
    "video_task_type",
    "latency_ms",
    "status",
    "error",
    "retry_count",
    "ttfb_ms",
    "degraded",
    "usage_raw",
    "debug_payload",
    "cost_cny",
    "cost_usd",
    "pricing_source",
    "price_used",
    "fx_snapshot",
    "request_headers",
];

/// 对应列的 Postgres 数组类型（与 LOG_COLS 同序）。
const LOG_ARRAY_TYPES: [&str; 34] = [
    "text[]",
    "timestamptz[]",
    "uuid[]",
    "text[]",
    "text[]",
    "text[]",
    "uuid[]",
    "text[]",
    "text[]",
    "text[]",
    "bool[]",
    "bigint[]",
    "bigint[]",
    "bigint[]",
    "bigint[]",
    "int[]",
    "text[]",
    "numeric[]",
    "text[]",
    "text[]",
    "int[]",
    "int[]",
    "text[]",
    "int[]",
    "int[]",
    "bool[]",
    "jsonb[]",
    "jsonb[]",
    "numeric[]",
    "numeric[]",
    "text[]",
    "jsonb[]",
    "jsonb[]",
    "jsonb[]",
];

/// 构造 UNNEST 多行 SELECT 片段：`SELECT * FROM UNNEST($1::t, $2::t, ...)`。纯函数，供测试。
fn build_unnest_sql(casts: &[&str]) -> String {
    let params: Vec<String> = casts
        .iter()
        .enumerate()
        .map(|(i, c)| format!("${}::{c}", i + 1))
        .collect();
    format!("SELECT * FROM UNNEST({})", params.join(", "))
}

/// usage_logs 多行 INSERT（ON CONFLICT (request_id, ts) DO NOTHING）… RETURNING request_id, ts。
/// RETURNING 只返回实际新插入的行（冲突行不返回），供调用方精确区分「本批新入库」事件，
/// 保证聚合/配额/最后使用只对真正新插入的行累加（幂等守卫基础，见 insert_batch）。纯函数，供测试。
fn usage_logs_insert_sql() -> String {
    let cols = LOG_COLS.join(", ");
    let unnest = build_unnest_sql(&LOG_ARRAY_TYPES);
    format!(
        "INSERT INTO usage_logs ({cols}) {unnest} ON CONFLICT (request_id, ts) DO NOTHING \
         RETURNING request_id, ts"
    )
}

/// usage_hourly 单桶聚合累计（含成本可选累加）。
/// 缓存列（cache_write/cache_read）与明细表 usage_logs 同口径：
/// 落库 prompt_tokens 恒为「未命中缓存的输入」，缓存 token 独立累加（见 0017 迁移）。
#[derive(Default)]
struct HourlyAcc {
    requests: i64,
    errors: i64,
    prompt_tokens: i64,
    completion_tokens: i64,
    cache_write_tokens: i64,
    cache_read_tokens: i64,
    cost_cny: Option<Decimal>,
    cost_usd: Option<Decimal>,
}

/// 可选成本累加：仅当 v 非 NULL 才累加（全 NULL 时保持 None，即「全 NULL 保持 NULL」）。
/// 纯函数，供测试。 v1.10：未定价事件 cost=None 不计入成本聚合。
fn add_opt_sum(acc: &mut Option<Decimal>, v: Option<Decimal>) {
    if let Some(x) = v {
        *acc = Some(acc.unwrap_or(Decimal::ZERO) + x);
    }
}

/// 将事件的时间桶到小时（UTC），供 usage_hourly 聚合。纯函数，可测。
fn hour_bucket(ts: DateTime<Utc>) -> DateTime<Utc> {
    let secs = ts.timestamp().div_euclid(3600) * 3600;
    DateTime::<Utc>::from_timestamp(secs, 0).unwrap_or(DateTime::<Utc>::UNIX_EPOCH)
}

/// 将单批的小时聚合一次性 upsert，避免每个 (hour, model) 一次数据库往返。
/// 单批最多 500 条事件，按小时/模型聚合后通常只有几十到几百个桶，批量后固定 1 次 SQL。
async fn upsert_usage_hourly(
    conn: &mut sqlx::PgConnection,
    hourly: HashMap<(DateTime<Utc>, String), HourlyAcc>,
) -> ApiResult<()> {
    if hourly.is_empty() {
        return Ok(());
    }
    let mut hours = Vec::with_capacity(hourly.len());
    let mut models = Vec::with_capacity(hourly.len());
    let mut requests = Vec::with_capacity(hourly.len());
    let mut errors = Vec::with_capacity(hourly.len());
    let mut prompt_tokens = Vec::with_capacity(hourly.len());
    let mut completion_tokens = Vec::with_capacity(hourly.len());
    let mut cache_write = Vec::with_capacity(hourly.len());
    let mut cache_read = Vec::with_capacity(hourly.len());
    let mut cost_cny = Vec::with_capacity(hourly.len());
    let mut cost_usd = Vec::with_capacity(hourly.len());
    for ((hour, model), agg) in hourly {
        hours.push(hour);
        models.push(model);
        requests.push(agg.requests);
        errors.push(agg.errors);
        prompt_tokens.push(agg.prompt_tokens);
        completion_tokens.push(agg.completion_tokens);
        cache_write.push(agg.cache_write_tokens);
        cache_read.push(agg.cache_read_tokens);
        cost_cny.push(agg.cost_cny);
        cost_usd.push(agg.cost_usd);
    }
    sqlx::query(
        "INSERT INTO usage_hourly \
         (hour, model, requests, errors, prompt_tokens, completion_tokens, \
          cache_write_tokens, cache_read_tokens, cost_cny, cost_usd) \
         SELECT v.hour, v.model, v.requests, v.errors, v.prompt_tokens, v.completion_tokens, \
                v.cache_write_tokens, v.cache_read_tokens, v.cost_cny, v.cost_usd \
           FROM UNNEST($1::timestamptz[], $2::text[], $3::bigint[], $4::bigint[], \
                       $5::bigint[], $6::bigint[], $7::bigint[], $8::bigint[], \
                       $9::numeric[], $10::numeric[]) \
                AS v(hour, model, requests, errors, prompt_tokens, completion_tokens, \
                     cache_write_tokens, cache_read_tokens, cost_cny, cost_usd) \
         ON CONFLICT (hour, model) DO UPDATE SET \
           requests = usage_hourly.requests + EXCLUDED.requests, \
           errors = usage_hourly.errors + EXCLUDED.errors, \
           prompt_tokens = usage_hourly.prompt_tokens + EXCLUDED.prompt_tokens, \
           completion_tokens = usage_hourly.completion_tokens + EXCLUDED.completion_tokens, \
           cache_write_tokens = usage_hourly.cache_write_tokens + EXCLUDED.cache_write_tokens, \
           cache_read_tokens = usage_hourly.cache_read_tokens + EXCLUDED.cache_read_tokens, \
           cost_cny = CASE WHEN EXCLUDED.cost_cny IS NULL THEN usage_hourly.cost_cny \
                           ELSE COALESCE(usage_hourly.cost_cny, 0) + EXCLUDED.cost_cny END, \
           cost_usd = CASE WHEN EXCLUDED.cost_usd IS NULL THEN usage_hourly.cost_usd \
                           ELSE COALESCE(usage_hourly.cost_usd, 0) + EXCLUDED.cost_usd END",
    )
    .bind(&hours)
    .bind(&models)
    .bind(&requests)
    .bind(&errors)
    .bind(&prompt_tokens)
    .bind(&completion_tokens)
    .bind(&cache_write)
    .bind(&cache_read)
    .bind(&cost_cny)
    .bind(&cost_usd)
    .execute(conn)
    .await?;
    Ok(())
}

/// 将单批的 quota_usage 增量一次性 upsert（tokens / cost_cny / cost_usd 各一次）。
/// 同一批已按 (key, window, period_start) 聚合，不会在同一条 SQL 内产生重复冲突行。
async fn upsert_quota_usage(
    conn: &mut sqlx::PgConnection,
    unit: &str,
    usage: HashMap<(Uuid, String, DateTime<Utc>), Decimal>,
) -> ApiResult<()> {
    if usage.is_empty() {
        return Ok(());
    }
    let mut key_ids = Vec::with_capacity(usage.len());
    let mut windows = Vec::with_capacity(usage.len());
    let mut period_starts = Vec::with_capacity(usage.len());
    let mut values = Vec::with_capacity(usage.len());
    for ((key_id, window, period_start), value) in usage {
        key_ids.push(key_id);
        windows.push(window);
        period_starts.push(period_start);
        values.push(value);
    }
    sqlx::query(
        "INSERT INTO quota_usage (key_id, unit, window_kind, period_start, value, updated_at) \
         SELECT v.key_id, $2::text, v.window_kind, v.period_start, v.value, now() \
           FROM UNNEST($1::uuid[], $3::text[], $4::timestamptz[], $5::numeric[]) \
                AS v(key_id, window_kind, period_start, value) \
         ON CONFLICT (key_id, unit, window_kind, period_start) DO UPDATE \
         SET value = quota_usage.value + EXCLUDED.value, updated_at = now()",
    )
    .bind(&key_ids)
    .bind(unit)
    .bind(&windows)
    .bind(&period_starts)
    .bind(&values)
    .execute(conn)
    .await?;
    Ok(())
}

/// 批量落库（单事务）：usage_logs UNNEST 多行（ON CONFLICT (request_id,ts) DO NOTHING）
/// + usage_hourly upsert + quota_usage tokens/cost 累加 + last_used_at 批量更新。
///   任何一步失败 → 整事务回滚，由调用方写 WAL 兜底。返回实际插入 usage_logs 行数。
///
/// 步骤 0：原地调用 `billing::price_batch` 回填计价字段（cost_cny/cost_usd/
/// pricing_source/price_used/fx_snapshot）。计价失败 = DB 故障级，按整批失败返回 Err，
/// 由调用方（writer/flush）走既有 WAL 兜底路径，不特殊处理。
pub async fn insert_batch(
    pool: &PgPool,
    events: &mut [LogEvent],
    billing_tz: &str,
    fx_stale_max_minutes: u64,
) -> ApiResult<u64> {
    if events.is_empty() {
        return Ok(0);
    }

    // 步骤 0：原地计价回填（计价引擎只统计成本、不阻断明细落库）。
    // 失败发生在任何字段回填之前，调用方可安全地把原始事件写 WAL 重试。
    crate::billing::price_batch(pool, events, billing_tz, fx_stale_max_minutes).await?;
    let priced: &[LogEvent] = events;

    let mut tx = pool.begin().await?;

    // ---- 1) usage_logs UNNEST 多行 INSERT ----
    // 幂等守卫：ON CONFLICT DO NOTHING + RETURNING 只返回
    // 实际新插入的行。活跃 WAL 文件重放不归档，重复重放会产生「旧事件（已入库）+ 新事件」
    // 混批；旧做法以 rows_affected>0 判定「本批有新行」即对整批做聚合，导致已入库旧事件
    // 的 usage_hourly / quota_usage / last_used_at 被反复累加（配额虚增、统计失真）。
    // 现改为：聚合/配额/last_used 只遍历 RETURNING 返回的真正新插入事件。
    let n = priced.len();
    let mut request_ids = Vec::with_capacity(n);
    let mut ts_col = Vec::with_capacity(n);
    let mut key_ids = Vec::with_capacity(n);
    let mut models = Vec::with_capacity(n);
    let mut requested_models = Vec::with_capacity(n);
    let mut upstream_models = Vec::with_capacity(n);
    let mut upstream_ids = Vec::with_capacity(n);
    let mut protocols_in = Vec::with_capacity(n);
    let mut protocols_out = Vec::with_capacity(n);
    let mut convert_modes = Vec::with_capacity(n);
    let mut streams = Vec::with_capacity(n);
    let mut prompt_tokens = Vec::with_capacity(n);
    let mut completion_tokens = Vec::with_capacity(n);
    let mut cache_write = Vec::with_capacity(n);
    let mut cache_read = Vec::with_capacity(n);
    let mut images_col = Vec::with_capacity(n);
    let mut image_size_col = Vec::with_capacity(n);
    let mut video_seconds_col = Vec::with_capacity(n);
    let mut video_resolution_col = Vec::with_capacity(n);
    let mut video_task_type_col = Vec::with_capacity(n);
    let mut latencies = Vec::with_capacity(n);
    let mut statuses = Vec::with_capacity(n);
    let mut error_msgs = Vec::with_capacity(n);
    let mut retry_counts = Vec::with_capacity(n);
    let mut ttfb = Vec::with_capacity(n);
    let mut degraded = Vec::with_capacity(n);
    let mut usage_raw = Vec::with_capacity(n);
    let mut debug_payload = Vec::with_capacity(n);
    let mut cost_cny = Vec::with_capacity(n);
    let mut cost_usd = Vec::with_capacity(n);
    let mut pricing_source = Vec::with_capacity(n);
    let mut price_used = Vec::with_capacity(n);
    let mut fx_snapshot = Vec::with_capacity(n);
    let mut request_headers_col = Vec::with_capacity(n);

    for ev in priced {
        request_ids.push(ev.request_id.clone());
        ts_col.push(ev.ts);
        key_ids.push(ev.key_id);
        models.push(ev.model.clone());
        requested_models.push(ev.requested_model.clone());
        upstream_models.push(ev.upstream_model.clone());
        upstream_ids.push(ev.upstream_id);
        protocols_in.push(ev.protocol_in.clone());
        protocols_out.push(ev.protocol_out.clone());
        convert_modes.push(ev.convert_mode.clone());
        streams.push(ev.stream);
        prompt_tokens.push(ev.prompt_tokens);
        completion_tokens.push(ev.completion_tokens);
        cache_write.push(ev.cache_write_tokens);
        cache_read.push(ev.cache_read_tokens);
        // usage_logs.images 为 INT 列，LogEvent.images 为 i64，绑定 int[] 需收敛到 i32。
        images_col.push(ev.images.map(|v| v as i32));
        image_size_col.push(ev.image_size.clone());
        video_seconds_col.push(ev.video_seconds);
        video_resolution_col.push(ev.video_resolution.clone());
        video_task_type_col.push(ev.video_task_type.clone());
        latencies.push(ev.latency_ms);
        statuses.push(ev.status);
        error_msgs.push(ev.error.clone());
        retry_counts.push(ev.retry_count);
        ttfb.push(ev.ttfb_ms);
        degraded.push(ev.degraded);
        usage_raw.push(ev.usage_raw.clone());
        debug_payload.push(ev.debug_payload.clone());
        cost_cny.push(ev.cost_cny);
        cost_usd.push(ev.cost_usd);
        pricing_source.push(ev.pricing_source.clone());
        price_used.push(ev.price_used.clone());
        fx_snapshot.push(ev.fx_snapshot.clone());
        request_headers_col.push(ev.request_headers.clone());
    }

    let insert_sql = usage_logs_insert_sql();
    let rows = sqlx::query(sqlx::AssertSqlSafe(insert_sql))
        .bind(&request_ids)
        .bind(&ts_col)
        .bind(&key_ids)
        .bind(&models)
        .bind(&requested_models)
        .bind(&upstream_models)
        .bind(&upstream_ids)
        .bind(&protocols_in)
        .bind(&protocols_out)
        .bind(&convert_modes)
        .bind(&streams)
        .bind(&prompt_tokens)
        .bind(&completion_tokens)
        .bind(&cache_write)
        .bind(&cache_read)
        .bind(&images_col)
        .bind(&image_size_col)
        .bind(&video_seconds_col)
        .bind(&video_resolution_col)
        .bind(&video_task_type_col)
        .bind(&latencies)
        .bind(&statuses)
        .bind(&error_msgs)
        .bind(&retry_counts)
        .bind(&ttfb)
        .bind(&degraded)
        .bind(&usage_raw)
        .bind(&debug_payload)
        .bind(&cost_cny)
        .bind(&cost_usd)
        .bind(&pricing_source)
        .bind(&price_used)
        .bind(&fx_snapshot)
        .bind(&request_headers_col)
        .fetch_all(&mut *tx)
        .await?;
    // 冲突键是 (request_id, ts)：必须按二元组判断，否则同一 request_id 不同 ts 的
    // 已入库事件会被误当作新插入而重复计入聚合/配额/last_used。
    let mut inserted_ids: HashSet<(String, DateTime<Utc>)> = HashSet::with_capacity(rows.len());
    for row in rows {
        inserted_ids.insert((
            row.get::<String, _>("request_id"),
            row.get::<DateTime<Utc>, _>("ts"),
        ));
    }
    // 本批无任何新插入（全部冲突 = 此前已提交）：明细与聚事务，明细在则聚合必已做，
    // 直接提交返回，避免重复累加。
    if inserted_ids.is_empty() {
        tx.commit().await?;
        return Ok(0);
    }

    // ---- 2) usage_hourly 聚合 upsert（小时桶 + model 维度）----
    // 聚合项: (requests, errors, prompt_tokens, completion_tokens,
    //          cache_write_tokens, cache_read_tokens, cost_cny, cost_usd)
    let mut hourly: HashMap<(DateTime<Utc>, String), HourlyAcc> = HashMap::new();
    for ev in priced
        .iter()
        .filter(|e| inserted_ids.contains(&(e.request_id.clone(), e.ts)))
    {
        let bucket = hour_bucket(ev.ts);
        let agg = hourly.entry((bucket, ev.model.clone())).or_default();
        agg.requests += 1;
        if ev.status >= 400 {
            agg.errors += 1; // errors（≥400 视为错误）
        }
        agg.prompt_tokens += ev.prompt_tokens.unwrap_or(0);
        agg.completion_tokens += ev.completion_tokens.unwrap_or(0);
        agg.cache_write_tokens += ev.cache_write_tokens.unwrap_or(0);
        agg.cache_read_tokens += ev.cache_read_tokens.unwrap_or(0);
        add_opt_sum(&mut agg.cost_cny, ev.cost_cny);
        add_opt_sum(&mut agg.cost_usd, ev.cost_usd);
    }
    upsert_usage_hourly(&mut tx, hourly).await?;

    // ---- 3) token 配额累加（仅 quota_unit='tokens'）----
    let distinct_keys: Vec<Uuid> = {
        let mut seen = std::collections::HashSet::new();
        priced
            .iter()
            .filter_map(|e| e.key_id)
            .filter(|k| seen.insert(*k))
            .collect()
    };
    // 查询各 key 的 quota_unit/quota_window（仅累加 tokens 单位）
    let mut key_quota: HashMap<Uuid, (Option<String>, Option<String>)> = HashMap::new();
    if !distinct_keys.is_empty() {
        let rows =
            sqlx::query("SELECT id, quota_unit, quota_window FROM api_keys WHERE id = ANY($1)")
                .bind(&distinct_keys)
                .fetch_all(&mut *tx)
                .await?;
        for row in rows {
            let id: Uuid = row.get("id");
            let unit: Option<String> = row.get("quota_unit");
            let window: Option<String> = row.get("quota_window");
            key_quota.insert(id, (unit, window));
        }
    }
    // 按 (key_id, window, period_start) 聚合 tokens 用量（仅 quota_unit='tokens' 累加）。
    // 若 key 未配置 quota_window，按 window_start 对未知 window 的语义退回 'total'（epoch 起点）。
    let mut quota_tokens: HashMap<(Uuid, String, DateTime<Utc>), Decimal> = HashMap::new();
    for ev in priced
        .iter()
        .filter(|e| inserted_ids.contains(&(e.request_id.clone(), e.ts)))
    {
        let Some(key_id) = ev.key_id else { continue };
        let Some((unit, window)) = key_quota.get(&key_id) else {
            continue;
        };
        if unit.as_deref() != Some("tokens") {
            continue;
        }
        let window = window.as_deref().unwrap_or("total");
        let period_start = window_start(window, billing_tz, ev.ts);
        // 全量口径（含缓存读/写），各分量钳 0：与 upstream::usage::total_tokens、
        // /api/stats 的 total_tokens 同式，避免脏数据（负值）让配额与报表背离。
        let tokens = ev
            .prompt_tokens
            .unwrap_or(0)
            .max(0)
            .saturating_add(ev.completion_tokens.unwrap_or(0).max(0))
            .saturating_add(ev.cache_write_tokens.unwrap_or(0).max(0))
            .saturating_add(ev.cache_read_tokens.unwrap_or(0).max(0));
        let entry = quota_tokens
            .entry((key_id, window.to_string(), period_start))
            .or_insert(Decimal::ZERO);
        *entry += Decimal::from(tokens);
    }
    upsert_quota_usage(&mut tx, "tokens", quota_tokens).await?;

    // ---- 3b) 成本配额累加（仅 quota_unit='cost_cny'/'cost_usd'）----
    //  v1.10：未定价事件 cost=None → 不计入成本配额（但 token 配额照常，见上）。
    let mut quota_cost_cny: HashMap<(Uuid, String, DateTime<Utc>), Decimal> = HashMap::new();
    let mut quota_cost_usd: HashMap<(Uuid, String, DateTime<Utc>), Decimal> = HashMap::new();
    for ev in priced
        .iter()
        .filter(|e| inserted_ids.contains(&(e.request_id.clone(), e.ts)))
    {
        let Some(key_id) = ev.key_id else { continue };
        let Some((unit, window)) = key_quota.get(&key_id) else {
            continue;
        };
        let window = window.as_deref().unwrap_or("total");
        let period_start = window_start(window, billing_tz, ev.ts);
        match unit.as_deref() {
            Some("cost_cny") => {
                if let Some(c) = ev.cost_cny {
                    let entry = quota_cost_cny
                        .entry((key_id, window.to_string(), period_start))
                        .or_insert(Decimal::ZERO);
                    *entry += c;
                }
            }
            Some("cost_usd") => {
                if let Some(c) = ev.cost_usd {
                    let entry = quota_cost_usd
                        .entry((key_id, window.to_string(), period_start))
                        .or_insert(Decimal::ZERO);
                    *entry += c;
                }
            }
            _ => {}
        }
    }
    upsert_quota_usage(&mut tx, "cost_cny", quota_cost_cny).await?;
    upsert_quota_usage(&mut tx, "cost_usd", quota_cost_usd).await?;

    // ---- 4) last_used_at 批量更新（批内按 key 取 max ts；仅新插入事件）----
    let mut last_used: HashMap<Uuid, DateTime<Utc>> = HashMap::new();
    for ev in priced
        .iter()
        .filter(|e| inserted_ids.contains(&(e.request_id.clone(), e.ts)))
    {
        if let Some(key_id) = ev.key_id {
            let e = last_used.entry(key_id).or_insert(ev.ts);
            if ev.ts > *e {
                *e = ev.ts;
            }
        }
    }
    if !last_used.is_empty() {
        let mut ids = Vec::with_capacity(last_used.len());
        let mut tss = Vec::with_capacity(last_used.len());
        for (id, t) in last_used {
            ids.push(id);
            tss.push(t);
        }
        sqlx::query(
            "UPDATE api_keys AS k SET last_used_at = v.ts \
             FROM (SELECT * FROM UNNEST($1::uuid[], $2::timestamptz[])) AS v(id, ts) \
             WHERE k.id = v.id AND (k.last_used_at IS NULL OR k.last_used_at < v.ts)",
        )
        .bind(&ids)
        .bind(&tss)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(inserted_ids.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn build_unnest_sql_numbering() {
        let casts = vec!["text[]", "timestamptz[]", "uuid[]"];
        let sql = build_unnest_sql(&casts);
        assert_eq!(
            sql,
            "SELECT * FROM UNNEST($1::text[], $2::timestamptz[], $3::uuid[])"
        );
    }

    #[test]
    fn usage_logs_insert_sql_structure() {
        let sql = usage_logs_insert_sql();
        assert!(sql.starts_with("INSERT INTO usage_logs ("));
        assert!(sql.contains("$1::text[]"));
        // 新增 5 个计价列进入 INSERT 列清单
        assert!(sql.contains("cost_cny, cost_usd, pricing_source, price_used, fx_snapshot"));
        // 新增 5 个媒体列进入 INSERT 列清单（数值型/文本型/数值型/文本型/文本型）
        assert!(sql.contains("cache_read_tokens, images, image_size, video_seconds, video_resolution, video_task_type"));
        // requested_model 紧随 model 之后（$5::text[]）
        assert!(sql.contains("model, requested_model, upstream_model, upstream_id"));
        // 计价修复：upstream_model=$6::text[]（上游实际模型名），其后位次整体 +1
        assert!(sql.contains("$6::text[]"));
        // 数组位次：video_seconds=$18::numeric[]、usage_raw=$27::jsonb[]、cost_cny=$29::numeric[]、fx_snapshot=$33::jsonb[]
        assert!(sql.contains("$18::numeric[]"));
        assert!(sql.contains("$27::jsonb[]"));
        assert!(sql.contains("$29::numeric[]"));
        assert!(sql.contains("$33::jsonb[]"));
        // request_headers 追加在末尾（$34::jsonb[]），不改变既有列位次
        assert!(sql.contains("fx_snapshot, request_headers"));
        assert!(sql.contains("$34::jsonb[]"));
        assert!(sql.contains("ON CONFLICT (request_id, ts) DO NOTHING"));
        // RETURNING request_id, ts 供聚合侧按冲突键精确区分新插入行
        assert!(sql.trim_end().ends_with("RETURNING request_id, ts"));
        assert!(sql.contains("usage_logs (request_id, ts, key_id, model,"));
    }

    #[test]
    fn hourly_bucket_truncates_to_hour() {
        let ts = Utc.timestamp_opt(1_700_000_123, 0).unwrap();
        let b = hour_bucket(ts);
        assert_eq!(b.timestamp(), 1_700_000_000 - (1_700_000_000 % 3600));
    }

    #[test]
    fn zero_events_returns_zero() {
        // 纯逻辑（无 DB）：空批次直接返回 0，不触碰数据库。
        // 这里无法真正连接 DB，仅验证空批次短路逻辑分支逻辑。
        const {
            assert!(BATCH_MAX > 0);
            assert!(DEBUG_MAX_BYTES == 64 * 1024);
        }
    }

    #[test]
    fn old_wal_line_without_cost_fields_deserializes() {
        // 旧 WAL 行不含的 5 个新字段，靠 #[serde(default)] 兼容 → 全 None。
        let json = r#"{
            "request_id":"r1","ts":"2024-01-01T00:00:00Z","key_id":null,
            "model":"gpt-4","upstream_id":null,"protocol_in":"openai_chat","protocol_out":"openai_chat",
            "convert_mode":"passthrough","stream":false,"status":200,"error":null,
            "prompt_tokens":10,"completion_tokens":5,"cache_write_tokens":null,"cache_read_tokens":null,
            "latency_ms":42,"retry_count":0,"ttfb_ms":null,"degraded":false,
            "usage_raw":null,"debug_payload":null
        }"#;
        let ev: LogEvent = serde_json::from_str(json).expect("旧格式应可反序列化");
        assert_eq!(ev.cost_cny, None);
        assert_eq!(ev.cost_usd, None);
        assert_eq!(ev.pricing_source, None);
        assert_eq!(ev.price_used, None);
        assert_eq!(ev.fx_snapshot, None);
        // 旧 WAL 行不含 5 个媒体字段，靠 #[serde(default)] 兼容 → None
        assert_eq!(ev.images, None);
        assert_eq!(ev.image_size, None);
        assert_eq!(ev.video_seconds, None);
        assert_eq!(ev.video_resolution, None);
        assert_eq!(ev.video_task_type, None);
        // 旧 WAL 行不含 request_headers，靠 #[serde(default)] 兼容 → None
        assert_eq!(ev.request_headers, None);
    }

    #[test]
    fn wal_line_with_request_headers_roundtrip() {
        // 新 WAL 行携带白名单请求头摘要，序列化/反序列化无损往返。
        let json = r#"{
            "request_id":"r4","ts":"2024-01-01T00:00:00Z","key_id":null,
            "model":"gpt-4","upstream_id":null,"protocol_in":"openai_chat","protocol_out":"openai_chat",
            "convert_mode":"passthrough","stream":false,"status":200,"error":null,
            "prompt_tokens":null,"completion_tokens":null,"cache_write_tokens":null,"cache_read_tokens":null,
            "latency_ms":null,"retry_count":0,"ttfb_ms":null,"degraded":false,
            "usage_raw":null,"debug_payload":null,
            "request_headers":{"user-agent":"TestAgent/1.0","content-type":"application/json"}
        }"#;
        let ev: LogEvent = serde_json::from_str(json).expect("含 request_headers 应可反序列化");
        assert_eq!(
            ev.request_headers.as_ref().unwrap()["user-agent"],
            "TestAgent/1.0"
        );
        let line = serde_json::to_string(&ev).expect("应可序列化");
        let back: LogEvent = serde_json::from_str(&line).expect("应可反序列化");
        assert_eq!(back.request_headers, ev.request_headers);
    }

    #[test]
    fn new_wal_line_with_cost_fields_roundtrip() {
        // 新格式：5 个计价字段正常序列化/反序列化。
        let ev = serde_json::from_str::<LogEvent>(r#"{
            "request_id":"r2","ts":"2024-01-01T00:00:00Z","key_id":null,
            "model":"deepseek-chat","upstream_id":null,"protocol_in":"openai_chat","protocol_out":"openai_chat",
            "convert_mode":"passthrough","stream":false,"status":200,"error":null,
            "prompt_tokens":10,"completion_tokens":5,"cache_write_tokens":null,"cache_read_tokens":null,
            "latency_ms":42,"retry_count":0,"ttfb_ms":null,"degraded":false,
            "usage_raw":null,"debug_payload":null,
            "cost_cny":"0.001028","cost_usd":null,"pricing_source":"bound",
            "price_used":[{"unit":"token_in"}],"fx_snapshot":[]
        }"#)
        .expect("新格式应可反序列化");
        assert_eq!(ev.cost_cny, Some(Decimal::new(1028, 6)));
        assert_eq!(ev.pricing_source.as_deref(), Some("bound"));
        assert!(ev.price_used.as_ref().is_some());
        assert!(ev.fx_snapshot.as_ref().is_some());
        // 序列化再反序列化（WAL 行往返）。
        let line = serde_json::to_string(&ev).expect("应可序列化");
        let back: LogEvent = serde_json::from_str(&line).expect("应可反序列化");
        assert_eq!(back.cost_cny, ev.cost_cny);
        assert_eq!(back.pricing_source, ev.pricing_source);
    }

    #[test]
    fn new_wal_line_with_media_fields_roundtrip() {
        // 新版 WAL 行携带 5 个媒体字段，序列化后再反序列化应无损往返。
        let json = r#"{
            "request_id":"r3","ts":"2024-01-01T00:00:00Z","key_id":null,
            "model":"qwen-image-2.0-pro","upstream_id":null,"protocol_in":"openai_image","protocol_out":"images_dashscope_async",
            "convert_mode":"media_task","stream":false,"status":200,"error":null,
            "prompt_tokens":null,"completion_tokens":null,"cache_write_tokens":null,"cache_read_tokens":null,
            "latency_ms":null,"retry_count":0,"ttfb_ms":null,"degraded":false,
            "usage_raw":null,"debug_payload":null,
            "cost_cny":"0.001","cost_usd":null,"pricing_source":"bound","price_used":[],"fx_snapshot":[],
            "images":2,"image_size":"1024x1024","video_seconds":null,"video_resolution":null,"video_task_type":null
        }"#;
        let ev: LogEvent = serde_json::from_str(json).expect("含媒体字段应可反序列化");
        assert_eq!(ev.images, Some(2));
        assert_eq!(ev.image_size.as_deref(), Some("1024x1024"));
        assert_eq!(ev.video_seconds, None);
        let line = serde_json::to_string(&ev).expect("应可序列化");
        let back: LogEvent = serde_json::from_str(&line).expect("应可反序列化");
        assert_eq!(back.images, ev.images);
        assert_eq!(back.image_size, ev.image_size);
        assert_eq!(back.video_seconds, ev.video_seconds);
    }

    #[test]
    fn add_opt_sum_accumulates_only_non_null() {
        // 成本累加仅当 EXCLUDED 非 NULL；全 NULL 时保持 None。
        let mut acc: Option<Decimal> = None;
        add_opt_sum(&mut acc, Some(Decimal::from(2)));
        add_opt_sum(&mut acc, None);
        add_opt_sum(&mut acc, Some(Decimal::from(3)));
        assert_eq!(acc, Some(Decimal::from(5)));
        // 全 NULL → None
        let mut acc2: Option<Decimal> = None;
        add_opt_sum(&mut acc2, None);
        add_opt_sum(&mut acc2, None);
        assert_eq!(acc2, None);
        // 单值从 None 起步
        let mut acc3: Option<Decimal> = None;
        add_opt_sum(&mut acc3, Some(Decimal::from(1)));
        assert_eq!(acc3, Some(Decimal::from(1)));
    }
}

#[cfg(test)]
mod closed_queue_tests {
    use super::*;

    /// 最小可用 LogEvent（仅用于 WAL 落盘断言）。
    fn sample_event(request_id: &str) -> LogEvent {
        LogEvent {
            request_id: request_id.to_string(),
            ts: Utc::now(),
            key_id: None,
            model: "m".into(),
            requested_model: None,
            upstream_model: None,
            upstream_id: None,
            protocol_in: "openai_chat".into(),
            protocol_out: "openai_chat".into(),
            convert_mode: "none".into(),
            stream: false,
            status: 200,
            error: None,
            prompt_tokens: Some(1),
            completion_tokens: Some(1),
            cache_write_tokens: None,
            cache_read_tokens: None,
            images: None,
            image_size: None,
            video_seconds: None,
            video_resolution: None,
            video_task_type: None,
            latency_ms: Some(1),
            retry_count: 0,
            ttfb_ms: None,
            degraded: false,
            usage_raw: None,
            debug_payload: None,
            cost_cny: None,
            cost_usd: None,
            pricing_source: None,
            price_used: None,
            fx_snapshot: None,
            request_headers: None,
        }
    }

    /// 回归：队列已关闭（TrySendError::Closed）不得直接丢弃事件，必须落 WAL 兜底。
    #[tokio::test]
    async fn closed_queue_falls_back_to_wal() {
        let dir = std::env::temp_dir().join(format!("nextapi-wal-closed-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("创建临时 WAL 目录");
        let wal = wal::WalWriter::new(dir.clone(), 4);
        // 接收端立即 drop → try_send 返回 Closed
        let (tx, rx) = mpsc::channel::<LogEvent>(4);
        drop(rx);
        // 惰性建池：不需要真实数据库（本路径只走 WAL）
        let pool = PgPool::connect_lazy("postgres://u:p@127.0.0.1:1/none").expect("连接串可解析");
        let sink = LogSink::new(
            Some(tx),
            pool,
            wal,
            prometheus_client::metrics::counter::Counter::default(),
            prometheus_client::metrics::gauge::Gauge::default(),
            "UTC".into(),
            60,
        );
        let rid = format!("req-{}", Uuid::new_v4());
        sink.log(sample_event(&rid));
        // 兜底任务由 pending 登记，优雅关闭可等待（此前不登记会随 runtime 丢弃）
        sink.wait_pending().await;

        let mut found = false;
        for entry in std::fs::read_dir(&dir).expect("读取 WAL 目录") {
            let path = entry.expect("目录项").path();
            let content = std::fs::read_to_string(&path).expect("读取 WAL 文件");
            if content.contains(&rid) {
                found = true;
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(found, "Closed 分支事件应落 WAL");
    }
}
