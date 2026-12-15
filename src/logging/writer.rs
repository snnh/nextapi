//! 后台批量写者。
//!
//! 从 rx 收事件，按 `batch_insert_interval_ms`（每次 flush 前读 hot 配置）或攒满 BATCH_MAX
//! 触发 flush → insert_batch。失败 → wal.append(整批) + 指数退避 1s→30s。
//! 每轮更新 depth gauge（rx.len()）。rx 关闭后排空做最后 flush 再退出。

use std::sync::Arc;
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use prometheus_client::metrics::gauge::Gauge;
use sqlx::PgPool;
use tokio::sync::mpsc;

use crate::config::HotConfig;
use crate::logging::{insert_batch, wal::WalWriter, LogEvent, BATCH_MAX};

/// 下次退避值：指数翻倍，上限 30s。纯函数，供测试。
fn next_backoff(cur: u64) -> u64 {
    cur.saturating_mul(2).min(30)
}

/// 尝试写库一批；失败则 WAL 兜底并指数退避。billing_tz 每次从 hot 热读。
async fn flush(
    pool: &PgPool,
    batch: &mut Vec<LogEvent>,
    hot: &Arc<ArcSwap<HotConfig>>,
    wal: &WalWriter,
    backoff: &mut u64,
) {
    if batch.is_empty() {
        return;
    }
    // billing_tz 与 fx_stale_max_minutes 每次从 hot 热读（run_writer 签名不变）。
    let gw = hot.load().gateway.clone();
    let billing_tz = gw.billing_timezone.clone();
    let fx_stale_max_minutes = gw.fx_stale_max_minutes;
    match insert_batch(
        pool,
        batch.as_mut_slice(),
        &billing_tz,
        fx_stale_max_minutes,
    )
    .await
    {
        Ok(_) => {
            batch.clear();
            *backoff = 1;
        }
        Err(e) => {
            tracing::warn!("批量写库失败，写 WAL 兜底: {e}");
            match wal.append(batch).await {
                Ok(_) => {
                    // WAL 兜底成功：批次已持久化，由重放负责落库（幂等守卫防重复）
                    batch.clear();
                }
                Err(we) => {
                    // WAL 也失败（如磁盘故障）：保留批次在内存等待下次 flush 重试，
                    // 防止静默丢弃（批次有界 ≤ BATCH_MAX；新事件继续走 rx 溢出语义）。
                    tracing::error!(
                        "WAL 兜底追加失败，批次保留待重试（最多 {} 条）: {we}",
                        batch.len()
                    );
                }
            }
            // 指数退避 1s→30s（先休眠，再加大下次退避值）
            tokio::time::sleep(Duration::from_secs((*backoff).min(30))).await;
            *backoff = next_backoff(*backoff);
        }
    }
}

/// 后台批量写者：攒批（batch_insert_interval_ms 或 BATCH_MAX）→ insert_batch；
/// 失败 → wal.append(整批) + 指数退避 1s→30s；rx 关闭后排空做最后 flush 再退出。
pub async fn run_writer(
    pool: PgPool,
    mut rx: mpsc::Receiver<LogEvent>,
    hot: Arc<ArcSwap<HotConfig>>,
    wal: WalWriter,
    depth: Gauge,
) {
    let mut batch: Vec<LogEvent> = Vec::with_capacity(BATCH_MAX);
    let mut batch_started: Option<Instant> = None;
    let mut backoff: u64 = 1;

    loop {
        let interval_ms = hot.load().gateway.batch_insert_interval_ms.max(1);
        let interval = Duration::from_millis(interval_ms);
        // 距本批首个事件的 flush 截止时间；无批时先等待首个事件。
        let wait = match batch_started {
            Some(start) => {
                let elapsed = start.elapsed();
                if elapsed >= interval {
                    Duration::ZERO
                } else {
                    interval - elapsed
                }
            }
            None => interval,
        };

        tokio::select! {
            maybe = rx.recv() => {
                match maybe {
                    Some(ev) => {
                        if batch.is_empty() {
                            batch_started = Some(Instant::now());
                        }
                        batch.push(ev);
                        depth.set(rx.len() as i64);
                        if batch.len() >= BATCH_MAX {
                            flush(&pool, &mut batch, &hot, &wal, &mut backoff).await;
                            batch_started = None;
                            depth.set(rx.len() as i64);
                        }
                    }
                    None => break,
                }
            }
            _ = tokio::time::sleep(wait) => {
                if !batch.is_empty() {
                    flush(&pool, &mut batch, &hot, &wal, &mut backoff).await;
                    batch_started = None;
                    depth.set(rx.len() as i64);
                }
            }
        }
    }

    // rx 关闭：排空剩余批做最后 flush 再退出（关闭流程）。
    // flush 双失败（DB+WAL 均不可写）时批次保留在内存——此处重试 3 轮
    // （退避由 flush 内部负责，1+2+4≈7s，落在主流程 10s 等待窗口内），
    // 仍失败才报错丢弃（此前单轮即静默丢批）。
    let mut drain_attempts = 0;
    while !batch.is_empty() && drain_attempts < 3 {
        drain_attempts += 1;
        flush(&pool, &mut batch, &hot, &wal, &mut backoff).await;
    }
    if !batch.is_empty() {
        tracing::error!(
            "优雅关闭排空失败，丢弃 {} 条日志（DB 与 WAL 均不可写）",
            batch.len()
        );
        batch.clear();
    }
    depth.set(rx.len() as i64);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_ramps_and_caps() {
        assert_eq!(next_backoff(1), 2);
        assert_eq!(next_backoff(2), 4);
        assert_eq!(next_backoff(4), 8);
        assert_eq!(next_backoff(8), 16);
        assert_eq!(next_backoff(16), 30); // 上限 30s
        assert_eq!(next_backoff(30), 30);
    }
}
