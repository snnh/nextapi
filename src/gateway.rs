//! 网关入口与请求主链路。
//!
//! 请求 → 鉴权（网关 Key）→ 限流/用量上限 → 模型白名单 → 协议解析 → 路由决策
//!      → 透传/转换 → 上游调用（重试/熔断/故障转移）→ 响应转换回入口协议 → 客户端。
//! （旁路 usage 提取与记账在接入；本模块每请求生成 request_id 并写 X-Request-Id。）

use axum::{
    body::Body,
    extract::{Path, Query, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use bytes::Bytes;
use futures::Stream;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use uuid::Uuid;

use crate::logging::LogEvent;

use crate::entities::{ApiKeyRow, ModelRouteRow, UpstreamRow};
use crate::error::ApiError;
use crate::limit;
use crate::media::{self, ImageApi, ImageOutcome};
use crate::metrics::{empty_label, RequestLabels};
use crate::protocol;
use crate::protocol::ir::Protocol;
use crate::protocol::server_tools;
use crate::protocol::sse::SseParser;
use crate::protocol::{error_from_ir, error_to_ir, ConvCtx, ConvertError, IrError};
use crate::routing;
use crate::state::AppState;
use crate::upstream::usage::SseUsageAccumulator;
use crate::upstream::{self, UpstreamError};

/// 网关注入的响应头。
pub const HDR_REQUEST_ID: &str = "x-request-id";
pub const HDR_DEGRADED: &str = "x-nextapi-degraded";
/// 服务版本头（标准客户端兼容）
pub const HDR_VERSION: &str = "x-nextapi-version";
/// 限流上限/剩余头（可选）
pub const HDR_RL_LIMIT: &str = "x-ratelimit-limit";
pub const HDR_RL_REMAINING: &str = "x-ratelimit-remaining";
/// 反代缓冲旁路头：SSE/流式响应置 `no`，通知 Nginx 等反向代理关闭**该响应**的缓冲，
/// 避免代理缓冲推迟首 token 与增量帧。仅由 stream_rsp 在流式响应上写入，普通 JSON 响应不受影响。
pub const HDR_ACCEL_BUFFERING: &str = "x-accel-buffering";

/// 网关版本（编译期确定）。
pub const GATEWAY_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 网关入口协议。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    OpenaiChat,
    OpenaiResponses,
    Anthropic,
    Gemini,
}

impl Entry {
    /// 入口对应的 IR 协议。
    fn protocol(self) -> Protocol {
        match self {
            Entry::OpenaiChat => Protocol::OpenaiChat,
            Entry::OpenaiResponses => Protocol::OpenaiResponses,
            Entry::Anthropic => Protocol::Anthropic,
            Entry::Gemini => Protocol::Gemini,
        }
    }

    /// 入口协议的首选鉴权头名。
    fn primary_auth_header(self) -> &'static str {
        match self {
            Entry::OpenaiChat | Entry::OpenaiResponses => "authorization",
            Entry::Anthropic => "x-api-key",
            Entry::Gemini => "x-goog-api-key",
        }
    }
}

/// 协议决策结果（透传 / 转换 / 转换失败回退透传）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Passthrough,
    Convert(Protocol),
}

/// 候选 = 路由 × 上游。
#[derive(Debug, Clone)]
struct Candidate {
    route: Arc<ModelRouteRow>,
    upstream: Arc<UpstreamRow>,
}

/// 已决策的候选：候选 + 本次请求的协议模式。
#[derive(Debug, Clone)]
struct Attempt {
    candidate: Candidate,
    mode: Mode,
}

/// 待发送上游的请求体：普通 JSON Value，或纯透传时复用的原始请求字节。
enum OutboundBody {
    Json(serde_json::Value),
    Raw(Bytes),
}

impl OutboundBody {
    fn as_json(&self) -> Option<&serde_json::Value> {
        match self {
            Self::Json(v) => Some(v),
            Self::Raw(_) => None,
        }
    }

    fn raw_bytes(&self) -> Option<&Bytes> {
        match self {
            Self::Raw(b) => Some(b),
            Self::Json(_) => None,
        }
    }

    fn payload(&self) -> upstream::RequestPayload<'_> {
        match self {
            Self::Json(v) => upstream::RequestPayload::Json(v),
            Self::Raw(b) => upstream::RequestPayload::Raw(b),
        }
    }
}

/// 待发送上游的请求。
struct Outbound {
    body: OutboundBody,
    /// 实际请求协议（透传 = 入口协议；转换 = 目标协议）。
    protocol: Protocol,
    mode: Mode,
    /// 请求侧降级头（URL 图片下载失败丢弃等；随 Outbound 传出，
    /// 合入 X-NextAPI-Degraded 与日志 degraded 字段）。
    req_degraded: Option<String>,
}

/// 执行结果。
enum ExecOutcome {
    Json {
        body: serde_json::Value,
        /// 上游响应头（WS 字节流为空），用于透传限流/请求 ID 等安全头。
        headers: HeaderMap,
    },
    Stream {
        source: upstream::StreamSource,
        headers: HeaderMap,
    },
}

/// Codex 渠道（kind='codex'）请求上下文：OAuth 凭证 + 指纹身份 + 整形后的请求。
struct CodexCtx {
    token: String,
    account: String,
    sim: crate::upstream::codex::SimConfig,
    ident: crate::upstream::codex::Identity,
    /// HTTP 出站头（鉴权 + 实验头 + Accept + 指纹模拟）
    http_headers: reqwest::header::HeaderMap,
    /// 整形后的 Responses 请求体
    body: serde_json::Value,
}

/// Devin 渠道（kind='devin'）请求上下文：session token + CLI 形态 Connect 请求体。
struct DevinCtx {
    token: String,
    /// GetChatMessageRequest 信封帧字节（`convert::build_chat_request` 产物）
    body: bytes::Bytes,
}

/// Codex WS 执行：握手头单独构造（openai-beta 用 responses_websockets 值），
/// 载荷补 `type=response.create`；流式返回 SSE 字节流，非流式读尽聚合。
async fn codex_ws_exec(
    ctx: &CodexCtx,
    ws_url: &str,
    base_headers: &reqwest::header::HeaderMap,
    stream: bool,
    connect_timeout_ms: i32,
    idle_timeout_ms: i32,
) -> Result<ExecOutcome, UpstreamError> {
    use crate::upstream::codex_ws;
    let mut h = base_headers.clone();
    crate::upstream::codex::apply_ws_headers(
        &mut h,
        &ctx.token,
        &ctx.account,
        &ctx.sim,
        &ctx.ident,
    );
    let body = codex_ws::prepare_ws_body(&ctx.body, chrono::Utc::now().timestamp_millis());
    let mut req = codex_ws::WsRequest::new(ws_url.to_string(), h, body);
    // 连接超时取上游超时并封顶 30s：握手阶段挂死不应拖长故障转移时间。
    req.connect_timeout = Some(if connect_timeout_ms > 0 {
        Duration::from_millis(connect_timeout_ms as u64).min(Duration::from_secs(30))
    } else {
        codex_ws::DEFAULT_CONNECT_TIMEOUT
    });
    req.idle_timeout = (idle_timeout_ms > 0).then(|| Duration::from_millis(idle_timeout_ms as u64));
    if stream {
        let bytes = codex_ws::execute_stream(req).await?;
        Ok(ExecOutcome::Stream {
            source: upstream::StreamSource::Bytes(bytes),
            headers: HeaderMap::new(),
        })
    } else {
        codex_ws::execute_nonstream(req)
            .await
            .map(|body| ExecOutcome::Json {
                body,
                headers: HeaderMap::new(),
            })
    }
}

/// HTTP 上游执行：流式直连 SSE；非流式按 `codex_aggregate` 决定「流式收取 + 聚合」或普通 JSON。
async fn exec_http(
    client: &reqwest::Client,
    url: &str,
    headers: reqwest::header::HeaderMap,
    body: upstream::RequestPayload<'_>,
    stream: bool,
    timeout_ms: i32,
    stream_timeout_ms: i32,
    codex_aggregate: bool,
    quota_sink: Option<&QuotaSink<'_>>,
) -> Result<ExecOutcome, UpstreamError> {
    // codex 额度头旁路抓取（成功与 4xx/5xx 都抓——429 才最需要额度信息）。
    // 非 codex 走无回调版本，避免无谓间接层。
    let capture = |h: &reqwest::header::HeaderMap| {
        if let Some(sink) = quota_sink {
            sink.capture(h);
        }
    };
    let on_headers: Option<&(dyn Fn(&reqwest::header::HeaderMap) + Send + Sync)> = match quota_sink
    {
        Some(_) => Some(&capture),
        None => None,
    };
    if stream {
        let resp = match on_headers {
            Some(cb) => {
                upstream::execute_stream_payload(
                    client,
                    url,
                    headers,
                    body,
                    stream_timeout_ms,
                    Some(cb),
                )
                .await?
            }
            None => {
                upstream::execute_stream_payload(
                    client,
                    url,
                    headers,
                    body,
                    stream_timeout_ms,
                    None,
                )
                .await?
            }
        };
        let headers = resp.headers().clone();
        // 流建立后按「读空闲超时」约束：stream_timeout_secs 秒无新数据即断流报错；
        // 总时长不限，长流不再被总超时硬切（建连/响应头阶段已由上面的超时约束）。
        Ok(ExecOutcome::Stream {
            source: upstream::StreamSource::Http(resp)
                .with_idle_timeout(stream_idle_timeout(stream_timeout_ms)),
            headers,
        })
    } else if codex_aggregate {
        // Codex 后端仅流式：非流式入口走流式收取 + 聚合 response.completed 帧。
        let resp = match on_headers {
            Some(cb) => {
                upstream::execute_stream_payload(client, url, headers, body, timeout_ms, Some(cb))
                    .await?
            }
            None => {
                upstream::execute_stream_payload(client, url, headers, body, timeout_ms, None)
                    .await?
            }
        };
        let headers = resp.headers().clone();
        // 聚合整段响应属非流式语义：仍按上游 timeout_ms 总超时兜底
        let agg = crate::upstream::codex::aggregate_stream_to_json(resp);
        let body = if timeout_ms > 0 {
            match tokio::time::timeout(Duration::from_millis(timeout_ms as u64), agg).await {
                Ok(r) => r?,
                Err(_) => return Err(UpstreamError::Timeout),
            }
        } else {
            agg.await?
        };
        Ok(ExecOutcome::Json { body, headers })
    } else {
        upstream::execute_nonstream_with_headers_payload(client, url, headers, body, timeout_ms)
            .await
            .map(|(headers, body)| ExecOutcome::Json { body, headers })
    }
}

/// 流式读空闲超时：`gateway.stream_timeout_secs`（0 = 不设）。
/// 语义为「多久没有新数据就判定上游卡死」，而非整条流的总时长上限。
fn stream_idle_timeout(stream_timeout_ms: i32) -> Option<Duration> {
    (stream_timeout_ms > 0).then(|| Duration::from_millis(stream_timeout_ms as u64))
}

/// 额度抓头回调：把 codex 响应的 `x-codex-*` 头异步写入 `upstreams.extra.quota`。
struct QuotaSink<'a> {
    state: &'a AppState,
    upstream_id: uuid::Uuid,
}

impl QuotaSink<'_> {
    fn capture(&self, headers: &reqwest::header::HeaderMap) {
        crate::upstream::quota::capture_codex_headers(self.state, self.upstream_id, headers);
    }
}

/// 候选失败原因。
enum Fail {
    Upstream(UpstreamError),
    Convert(ConvertError),
}

// ---------------------------------------------------------------------------
// 流式 tee 记账：在输出 Body 外再包一层收集流，
// 逐 chunk 收集文本（上限 256KB）+ 记录 ttfb，流结束（含 Err）时组装 LogEvent 并 sink.log。
// ---------------------------------------------------------------------------

/// 流式收集状态：
/// - parser + usage：增量解析 SSE 并累计 usage，不依赖保留整段文本；
/// - text/head：仅在开启 debug 时保留截断后的响应文本供 debug_payload 使用；
/// - ttfb_ms：首 chunk 毫秒。
struct StreamCollect {
    text: String,
    head: String,
    ttfb_ms: Option<i32>,
    keep_text: bool,
    parser: SseParser,
    usage: SseUsageAccumulator,
}

impl StreamCollect {
    fn new(protocol: Protocol, keep_text: bool) -> Self {
        Self {
            text: String::new(),
            head: String::new(),
            ttfb_ms: None,
            keep_text,
            parser: SseParser::new(),
            usage: SseUsageAccumulator::new(protocol),
        }
    }
}

impl Default for StreamCollect {
    fn default() -> Self {
        Self::new(Protocol::OpenaiChat, true)
    }
}

/// 单次流式响应的收集上限（字节）。
const STREAM_TEXT_MAX: usize = 256 * 1024;
/// 流首保留上限：覆盖 Anthropic message_start 等首帧 usage 信息。
const STREAM_HEAD_MAX: usize = 64 * 1024;

/// 把字节以 UTF-8 安全方式追加到收集缓冲，超限时丢弃**头部**保留**尾部**。
///
/// 设计依据：usage 提取只关心流尾的 usage 帧
/// （OpenAI include_usage 尾帧 / Anthropic message_delta / Gemini usageMetadata），
/// 原「头部截断」会在长流（>256KB）时把这些帧全部丢弃导致计量漏记；
/// 改为尾部滑动保留后，长流的 usage/quota/成本计量不再失真。
fn append_chunk(collect: &Mutex<StreamCollect>, bytes: &[u8], start: Instant) {
    let mut c = collect.lock().unwrap_or_else(|p| p.into_inner());
    if bytes.is_empty() {
        if c.ttfb_ms.is_none() {
            c.ttfb_ms = Some(start.elapsed().as_millis() as i32);
        }
        return;
    }
    // 增量解析 SSE 并累计 usage（不依赖保留整段文本）。
    for ev in c.parser.feed(bytes) {
        c.usage.push_data(&ev);
    }
    if !c.keep_text {
        return;
    }
    // lossy 追加：跨 chunk 的多字节字符边界以 U+FFFD 替换（只影响个别文本字符，
    // usage 帧为 ASCII 结构不受影响；不切断 JSON 结构字符）。
    c.text.push_str(&String::from_utf8_lossy(bytes));
    // 留出 2 倍余量再裁剪，把 O(n) drain 摊薄到每累计 ~256KB 一次，避免长流每 chunk 都 memmove。
    if c.text.len() > STREAM_TEXT_MAX * 2 {
        let excess = c.text.len() - STREAM_TEXT_MAX;
        // 从头部按字符边界移除（drain 需在 char 边界，向前找到第一个边界）
        let mut cut = excess;
        while cut < c.text.len() && !c.text.is_char_boundary(cut) {
            cut += 1;
        }
        // 首次裁剪前保留流首一小段，避免长流丢失 message_start 的输入/缓存 token。
        if c.head.len() < STREAM_HEAD_MAX {
            let room = STREAM_HEAD_MAX - c.head.len();
            let mut take = cut.min(room);
            while take > 0 && !c.text.is_char_boundary(take) {
                take -= 1;
            }
            if take > 0 {
                let chunk = c.text[..take].to_string();
                c.head.push_str(&chunk);
            }
        }
        c.text.drain(..cut);
    }
    if c.ttfb_ms.is_none() {
        c.ttfb_ms = Some(start.elapsed().as_millis() as i32);
    }
}

/// 将 axum::Error 映射为 std::io::Error（供 Body::from_stream 的 Err 类型约束）。
fn to_io_err(e: axum::Error) -> std::io::Error {
    std::io::Error::other(e.into_inner())
}

/// 打包一次流式记账上下文，供 TeeStream 在流结束时 spawn 处理。
struct TeeLogCtx {
    state: Arc<AppState>,
    tmpl: LogEvent,
    labels: RequestLabels,
    params_meta: serde_json::Value,
    debug_req: Option<(serde_json::Value, bool)>,
    retry_count: i32,
    entry_protocol: Protocol,
    /// TPM 预占句柄；流结束/断开时结算或释放。
    tpm: Option<limit::TpmReservation>,
}

/// 包装 Body 的收集流：透传 chunk，结束时（含 Err）按入口协议提取 usage 并记账。
/// Ok 项为 Bytes；Err 项为 io::Error（以匹配 Body::from_stream 的 Into<BoxError> 约束）。
struct TeeStream {
    inner: axum::body::BodyDataStream,
    collect: Arc<Mutex<StreamCollect>>,
    start: Instant,
    ctx: Option<TeeLogCtx>,
    done: bool,
    finalized: bool,
    /// 上游流中途错误；非空时最终日志记为 502，而不是 HTTP 已发出的 200。
    failed: Option<String>,
    /// 上述错误是否属于凭证失效（凭证失效走隔离，不重复计入熔断）。
    failed_auth: bool,
}

impl Stream for TeeStream {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            if self.done {
                if !self.finalized {
                    self.finalized = true;
                    finalize_stream(self.get_mut());
                }
                return Poll::Ready(None);
            }
            match Pin::new(&mut self.inner).poll_next(cx) {
                Poll::Ready(Some(Ok(bytes))) => {
                    append_chunk(&self.collect, &bytes, self.start);
                    return Poll::Ready(Some(Ok(bytes)));
                }
                Poll::Ready(Some(Err(e))) => {
                    self.done = true;
                    // 流中鉴权失效（devin 用 HTTP 200 + end 帧 unauthenticated 表达）：
                    // 状态码已发出无法改判，但凭证守卫要立刻生效，避免后续请求继续白打上游
                    let msg = e.to_string();
                    self.failed_auth = crate::upstream::cred::classify(&msg).is_some();
                    self.failed = Some(crate::text::truncate_chars(
                        &format!("上游流中断: {msg}"),
                        500,
                    ));
                    if let Some(ctx) = self.ctx.as_ref() {
                        if let (Some(uid), Some(code)) =
                            (ctx.tmpl.upstream_id, crate::upstream::cred::classify(&msg))
                        {
                            ctx.state.mark_auth_failure(
                                uid,
                                crate::upstream::cred::AuthFailure::new(200, code, &msg),
                            );
                        }
                    }
                    // 转发错误；下次 poll 会 finalize 一次性记账
                    return Poll::Ready(Some(Err(to_io_err(e))));
                }
                Poll::Ready(None) => {
                    self.done = true;
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

/// 客户端提前断开（Body 被 drop 而流未到尾）时补记账：
/// 正常走完的流在 poll 中已 finalize（finalized=true 或 ctx 已取走），此处仅补漏。
impl Drop for TeeStream {
    fn drop(&mut self) {
        if self.finalized || self.ctx.is_none() {
            return;
        }
        self.finalized = true;
        if tokio::runtime::Handle::try_current().is_ok() {
            finalize_stream(self);
        }
    }
}

/// 流结束（含 Err）：取收集文本，按入口协议提取 usage，组装 LogEvent 并 sink.log
/// （status=200 —— HTTP 响应头已发，即使中途断流，客户端看到的仍是 200）。
fn finalize_stream(stream: &mut TeeStream) {
    let Some(ctx) = stream.ctx.take() else { return };
    let collect = stream.collect.clone();
    let start = stream.start;
    let failed = stream.failed.take();
    let failed_auth = stream.failed_auth;
    // 取 sink 句柄后再离开 stream（必要时可 drop 锁），任务交由 sink 登记：
    // 优雅关闭的 wait_pending() 会等待它落地，避免收尾任务随 runtime 丢弃而丢计费。
    let sink = ctx.state.log_sink.clone();
    sink.spawn_tracked(async move {
        // take 而非 clone：收集缓冲此后即废弃，避免整段拷贝
        let (head, tail, ttfb, usage) = {
            let mut c = collect.lock().unwrap_or_else(|p| p.into_inner());
            for ev in c.parser.finish() {
                c.usage.push_data(&ev);
            }
            let usage =
                std::mem::replace(&mut c.usage, SseUsageAccumulator::new(ctx.entry_protocol))
                    .finish();
            (
                std::mem::take(&mut c.head),
                std::mem::take(&mut c.text),
                c.ttfb_ms,
                usage,
            )
        };
        // 长流裁剪时保留的流首 + 流尾拼接（补换行防止两段残行粘连）。
        let text = if head.is_empty() {
            tail
        } else {
            let mut s = String::with_capacity(head.len() + 1 + tail.len());
            s.push_str(&head);
            s.push('\n');
            s.push_str(&tail);
            s
        };

        let mut ev = ctx.tmpl.clone();
        // 响应头已经发出 200，无法再改 HTTP 状态；但日志必须反映上游中断/失败，
        // 否则统计会把半截流当作成功并掩盖故障。
        ev.status = if failed.is_some() { 502 } else { 200 };
        let had_failure = failed.is_some();
        ev.error = failed;
        // 流式响应头已发出 200，成功路径已经在收到首帧时清零熔断；这里对
        // 中途断流补记失败，避免「半截流 + 熔断器认为健康」的假成功。
        if had_failure {
            // 响应头已经按 200 计入 gateway_requests；断流必须单独计入错误，
            // 否则 Prometheus 上看不到「半截流」故障。
            ctx.state
                .metrics
                .gateway_errors
                .get_or_create(&ctx.labels)
                .inc();
        }
        if had_failure && !failed_auth {
            if let Some(uid) = ev.upstream_id {
                let snap = ctx.state.cache.snapshot();
                if let Some(up) = snap.upstreams.get(&uid).cloned() {
                    ctx.state
                        .breaker
                        .on_failure(&ctx.state.db, &up, ctx.state.auto_disable_active(&up))
                        .await;
                }
            }
        }
        ev.latency_ms = Some(start.elapsed().as_millis() as i32);
        ev.ttfb_ms = ttfb;
        ev.retry_count = ctx.retry_count;
        ev.prompt_tokens = usage.prompt_tokens;
        ev.completion_tokens = usage.completion_tokens;
        ev.cache_write_tokens = usage.cache_write_tokens;
        ev.cache_read_tokens = usage.cache_read_tokens;
        ev.usage_raw = Some(serde_json::json!({
            "params": ctx.params_meta.clone(),
            "usage": usage.raw.clone().unwrap_or(serde_json::Value::Null),
        }));
        if let Some((req, req_trunc)) = &ctx.debug_req {
            let (resp, resp_trunc) = crate::logging::redact::redact_and_truncate(
                text.as_bytes(),
                crate::logging::DEBUG_MAX_BYTES,
            );
            ev.debug_payload = Some(serde_json::json!({
                "request": req.clone(),
                "response": resp,
                "truncated": *req_trunc || resp_trunc,
            }));
        }
        ctx.state.log_sink.log(ev);

        // 全量 token 口径（含缓存读/写）：与 /api/stats、usage_hourly、配额保持一致
        let total = crate::upstream::usage::total_tokens(&usage);
        if let Some(tpm) = ctx.tpm {
            tpm.settle(total.max(0) as u64);
        }
        if total > 0 {
            ctx.state
                .metrics
                .gateway_tokens
                .get_or_create(&ctx.labels)
                .inc_by(total as u64);
        }
    });
}

/// 在输出 Body 外再包一层 tee 收集流。
#[allow(clippy::too_many_arguments)]
fn tee_log_stream(
    inner: Body,
    state: Arc<AppState>,
    tmpl: LogEvent,
    collect: Arc<Mutex<StreamCollect>>,
    start: Instant,
    entry_protocol: Protocol,
    labels: RequestLabels,
    params_meta: serde_json::Value,
    debug_req: Option<(serde_json::Value, bool)>,
    retry_count: i32,
    tpm: Option<limit::TpmReservation>,
) -> Body {
    let stream = TeeStream {
        inner: inner.into_data_stream(),
        collect,
        start,
        ctx: Some(TeeLogCtx {
            state,
            tmpl,
            labels,
            params_meta,
            debug_req,
            retry_count,
            entry_protocol,
            tpm,
        }),
        done: false,
        finalized: false,
        failed: None,
        failed_auth: false,
    };
    Body::from_stream(stream)
}

// ---------------------------------------------------------------------------
// 纯逻辑函数（便于单测）
// ---------------------------------------------------------------------------

/// 按入口协议提取网关 Key：优先入口首选鉴权头，否则回退其它兼容头（三者任一存在即可）。
fn extract_api_key(headers: &HeaderMap, entry: Entry) -> Option<String> {
    let mut order: Vec<&'static str> = vec![entry.primary_auth_header()];
    for h in ["authorization", "x-api-key", "x-goog-api-key"] {
        if !order.contains(&h) {
            order.push(h);
        }
    }
    for name in order {
        if let Some(v) = headers.get(name) {
            if let Ok(s) = v.to_str() {
                if let Some(k) = clean_auth_value(name, s) {
                    return Some(k);
                }
            }
        }
    }
    None
}

fn clean_auth_value(name: &str, raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    if name.eq_ignore_ascii_case("authorization") {
        // scheme 大小写不敏感（Bearer/bearer/BEARER 均接受）
        let val = match t.split_once(char::is_whitespace) {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("bearer") => rest.trim(),
            _ => t,
        };
        if !val.is_empty() {
            Some(val.to_string())
        } else {
            None
        }
    } else {
        Some(t.to_string())
    }
}

/// 调用方传入的 system_info 变量：请求头 `X-System-Info-*` 与请求体 `metadata` 对象
/// （键小写、仅 [a-z0-9_]；值去控制字符并截断 500 字符）。请求头优先于 metadata。
fn system_info_vars(headers: &HeaderMap, body: &serde_json::Value) -> Vec<(String, String)> {
    fn norm_key(k: &str) -> Option<String> {
        let k = k.trim().to_ascii_lowercase();
        (!k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(k)
    }
    fn norm_val(v: &str) -> Option<String> {
        let cleaned: String = v
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let cleaned = cleaned.trim();
        (!cleaned.is_empty()).then(|| crate::text::truncate_chars(cleaned, 500))
    }
    let mut out: Vec<(String, String)> = Vec::new();
    let mut upsert = |key: Option<String>, val: Option<String>| {
        if let (Some(k), Some(v)) = (key, val) {
            match out.iter_mut().find(|(ek, _)| *ek == k) {
                Some(slot) => slot.1 = v,
                None => out.push((k, v)),
            }
        }
    };
    if let Some(m) = body.get("metadata").and_then(|v| v.as_object()) {
        for (k, v) in m {
            let val = if let Some(s) = v.as_str() {
                Some(s.to_string())
            } else if v.is_number() || v.is_boolean() {
                Some(v.to_string())
            } else {
                None
            };
            upsert(norm_key(k), val.as_deref().and_then(norm_val));
        }
    }
    for (name, value) in headers {
        if let Some(suffix) = name.as_str().strip_prefix("x-system-info-") {
            if let Ok(v) = value.to_str() {
                upsert(norm_key(suffix), norm_val(v));
            }
        }
    }
    out
}

/// sha256 hex 化（网关 Key 鉴权）。
fn hash_key(key: &str) -> String {
    let mut h = Sha256::new();
    h.update(key.as_bytes());
    format!("{:x}", h.finalize())
}

/// 网关 Key 鉴权（媒体端点与主链路复用）。
///
/// 以 OpenAI Chat 头序提取网关 Key → sha256 → 内存快照命中 → is_usable()。
/// 任一环节失败返回 401（OpenAI 协议错误体）。request_id 在函数内自产（签名
/// 冻结为 (state, headers)；主链路/媒体端点各自已有独立 request_id，鉴权失败的
/// 401 仅在 X-Request-Id 头中出现，无需与请求日志一致）。
///
/// 媒体端点（images/videos）统一走此函数；run_gateway 步骤 2 亦改用它，行为不变。
pub(crate) fn authenticate_gateway_key(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Arc<ApiKeyRow>, Box<Response>> {
    let request_id = Uuid::new_v4().to_string();
    let Some(raw_key) = extract_api_key(headers, Entry::OpenaiChat) else {
        return Err(Box::new(error_resp(
            Protocol::OpenaiChat,
            &request_id,
            401,
            "未授权",
        )));
    };
    let snap = state.cache.snapshot();
    let Some(key) = snap.api_keys.get(&hash_key(&raw_key)).cloned() else {
        return Err(Box::new(error_resp(
            Protocol::OpenaiChat,
            &request_id,
            401,
            "未授权",
        )));
    };
    if !key.is_usable() {
        return Err(Box::new(error_resp(
            Protocol::OpenaiChat,
            &request_id,
            401,
            "未授权",
        )));
    }
    Ok(key)
}

/// 解析 Gemini action 路径：`model:generateContent` / `model:streamGenerateContent`。
/// 返回 `(model, stream)`；非法 action 返回 None。
fn parse_gemini_action(action: &str) -> Option<(String, bool)> {
    let action = action.trim().trim_start_matches('/');
    let (model, method) = action.split_once(':')?;
    let model = model.trim();
    if model.is_empty() {
        return None;
    }
    match method {
        "generateContent" => Some((model.to_string(), false)),
        "streamGenerateContent" => Some((model.to_string(), true)),
        _ => None,
    }
}

/// 提取请求模型名：Gemini 取路径 model，其余取 body["model"]；缺失返回 BadRequest。
fn extract_model(
    entry: Entry,
    body: &serde_json::Value,
    gemini_model: Option<&str>,
) -> Result<String, ApiError> {
    match entry {
        Entry::Gemini => match gemini_model {
            Some(m) if !m.is_empty() => Ok(m.to_string()),
            _ => Err(ApiError::BadRequest("Gemini 模型缺失".into())),
        },
        _ => match body["model"].as_str() {
            Some(m) if !m.is_empty() => Ok(m.to_string()),
            _ => Err(ApiError::BadRequest("model 缺失".into())),
        },
    }
}

/// 提取 max_tokens / max_completion_tokens（用于 TPM 预检）。
/// TPM 预检的 max_tokens 提取：按入口协议分派字段名——
/// Chat: max_tokens/max_completion_tokens；Responses: max_output_tokens；
/// Anthropic: max_tokens；Gemini: generationConfig.maxOutputTokens。
fn extract_max_tokens(protocol: Protocol, body: &serde_json::Value) -> Option<u64> {
    match protocol {
        Protocol::OpenaiChat => body
            .get("max_tokens")
            .or_else(|| body.get("max_completion_tokens"))
            .and_then(|v| v.as_u64()),
        Protocol::OpenaiResponses => body.get("max_output_tokens").and_then(|v| v.as_u64()),
        Protocol::Anthropic => body.get("max_tokens").and_then(|v| v.as_u64()),
        Protocol::Gemini => body
            .get("generationConfig")
            .and_then(|g| g.get("maxOutputTokens"))
            .and_then(|v| v.as_u64()),
    }
}

/// 别名解析：入口模型命中**启用**的别名 → 返回 (实际模型, Some(入口模型))；
/// 否则原样返回 (model, None)。单跳解析，不链式（管理 API 禁止别名指向别名）。
fn resolve_alias(snap: &crate::cache::Snapshot, model: &str) -> (String, Option<String>) {
    match snap.aliases.get(model) {
        Some(a) if a.enabled && !a.model.trim().is_empty() => {
            (a.model.clone(), Some(model.to_string()))
        }
        _ => (model.to_string(), None),
    }
}

/// 从请求体检测能力需求：tools 参数 / 图片 part / stream。
/// 覆盖四协议形态：chat messages[].content[]（image_url）、responses input[].content[]
/// （input_image）、anthropic messages[].content[]（image）、gemini contents[].parts[]
/// （inline_data/file_data）。
fn required_caps(body: &serde_json::Value, stream: bool) -> crate::entities::RequiredCaps {
    let mut req = crate::entities::RequiredCaps {
        stream,
        ..Default::default()
    };
    // tools：chat tools[] 与 legacy functions[]；responses/anthropic/gemini 均 tools[]
    if body["tools"].as_array().is_some_and(|t| !t.is_empty())
        || body["functions"].as_array().is_some_and(|f| !f.is_empty())
    {
        req.tools = true;
    }
    // vision：消息内容 part 中的图片形态
    let is_image_part = |p: &serde_json::Value| {
        matches!(
            p["type"].as_str(),
            Some("image_url") | Some("input_image") | Some("image")
        ) || p.get("inline_data").is_some()
            || p.get("file_data").is_some()
    };
    'outer: for key in ["messages", "input", "contents"] {
        if let Some(items) = body[key].as_array() {
            for it in items {
                for sub in ["content", "parts"] {
                    if it[sub]
                        .as_array()
                        .is_some_and(|ps| ps.iter().any(is_image_part))
                    {
                        req.vision = true;
                        break 'outer;
                    }
                }
            }
        }
    }
    req
}

/// 是否流式请求：Gemini 以路径 action 判定，其余以 body["stream"] 判定。
fn is_stream(body: &serde_json::Value, gemini_stream: Option<bool>) -> bool {
    match gemini_stream {
        Some(s) => s,
        None => body["stream"].as_bool().unwrap_or(false),
    }
}

/// 协议决策：entry ∈ 上游支持 → 透传；否则按优先级取第一个支持的协议转换；
/// 无任何可服务协议 → None。
fn decide_mode(entry: Protocol, up: &UpstreamRow) -> Option<Mode> {
    let supported = up.protocol_list();
    if supported.contains(&entry) {
        return Some(Mode::Passthrough);
    }
    for target in up.protocol_priority().iter().copied() {
        if supported.contains(&target) {
            return Some(Mode::Convert(target));
        }
    }
    None
}

/// 官方工具透传能力：上游必须原生支持入口协议，且不能是「声明 Responses 但实际
/// 走私有 Connect 协议」的 Devin 渠道（其请求构造只认 function 工具，官方工具会被
/// 静默丢弃）。不具备时交由上层返回 503，而不是让跨协议转换吞掉工具。
fn supports_server_tool_passthrough(up: &UpstreamRow, entry: Protocol) -> bool {
    up.kind != "devin" && up.protocol_list().contains(&entry)
}

/// 候选排序构建：按 priority 升序分组，每组 weighted_pick 得一个主候选，同组其余作为
/// 故障转移后续候选（按权重降序排列）；每组均出现在有序尝试列表中。
fn order_candidates(candidates: Vec<Candidate>) -> Vec<Candidate> {
    let mut groups: std::collections::BTreeMap<i32, Vec<Candidate>> =
        std::collections::BTreeMap::new();
    for c in candidates {
        groups.entry(c.route.priority).or_default().push(c);
    }
    let mut ordered: Vec<Candidate> = Vec::new();
    for (_prio, group) in groups {
        let routes: Vec<Arc<ModelRouteRow>> = group.iter().map(|c| c.route.clone()).collect();
        if let Some(primary) = routing::weighted_pick(&routes) {
            if let Some(p) = group.iter().find(|c| c.route.id == primary.id).cloned() {
                ordered.push(p.clone());
                let mut rest: Vec<Candidate> = group
                    .iter()
                    .filter(|c| c.route.id != p.route.id)
                    .cloned()
                    .collect();
                rest.sort_by(|a, b| {
                    b.route
                        .weight
                        .cmp(&a.route.weight)
                        .then(a.route.sort_order.cmp(&b.route.sort_order))
                });
                ordered.extend(rest);
            }
        }
    }
    ordered
}

/// 异步版请求构建：转换目标为 Gemini 时，若 `media_download.enabled` 开启，
/// 先受控下载 URL 图片转 inlineData（参考 new-api：不用 fileData.fileUri 直传，
/// 兼容旧模型与 Gemini 中转）；关闭时按降级丢弃 URL 图片，不发起外连。
/// 其余情况委托同步 build_outbound。
/// img_cache 由调用方在重试循环外持有，同 URL 跨候选只下载一次。
async fn build_outbound_any(
    state: &AppState,
    entry: Protocol,
    mode: Mode,
    body: &serde_json::Value,
    stream: bool,
    upstream_model: &str,
    upstream: &UpstreamRow,
    img_cache: &mut crate::media::resolve::ResolveCache,
    raw_body: Option<&Bytes>,
    convert_cache: &mut ConvertCache,
) -> Result<Outbound, ConvertError> {
    if let Mode::Passthrough = mode {
        if let Some(raw) = raw_body {
            if can_passthrough_raw(entry, body, stream, upstream_model, upstream) {
                return Ok(Outbound {
                    body: OutboundBody::Raw(raw.clone()),
                    protocol: entry,
                    mode,
                    req_degraded: None,
                });
            }
        }
    }
    if let Mode::Convert(Protocol::Gemini) = mode {
        let (mut ir, mut ctx) = request_to_ir_cached(entry, body, convert_cache)?;
        reject_empty_messages(&ir, &ctx, Protocol::Gemini)?;
        ir.model = upstream_model.to_string();
        ir.stream = stream;
        crate::media::resolve::resolve_url_images(state, &mut ir, img_cache, &mut ctx).await;
        let mut out = protocol::request_from_ir(Protocol::Gemini, &ir, &mut ctx)?;
        upstream::rewrite_body(&mut out, None, upstream.overrides());
        upstream::params::apply_for_model(
            &mut out,
            Protocol::Gemini,
            upstream.param_style(),
            upstream_model,
        );
        return Ok(Outbound {
            body: OutboundBody::Json(out),
            protocol: Protocol::Gemini,
            mode,
            req_degraded: ctx.degraded_header(),
        });
    }
    build_outbound_with_cache(
        entry,
        mode,
        body,
        stream,
        upstream_model,
        upstream,
        convert_cache,
    )
}

/// fail-fast：转换后消息列表为空时拒绝发往上游（上游只会以 400 兜底报错，
/// 如 ernie「messages cannot be empty」，客户端难以定位是哪一层的问题）。
/// 错误信息附带转换降级线索（如 item 类型不识别被丢弃），便于定位客户端组装问题。
fn reject_empty_messages(
    ir: &protocol::ir::IrRequest,
    ctx: &ConvCtx,
    target: Protocol,
) -> Result<(), ConvertError> {
    if !ir.messages.is_empty() {
        return Ok(());
    }
    let has_instructions = ir
        .instructions
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty());
    // Chat 可以把 instructions 落成一条 system 消息，Responses 本身支持 instructions-only；
    // Anthropic/Gemini 没有消息承载不了，继续放行只会让上游以 400 兜底。
    if has_instructions && matches!(target, Protocol::OpenaiChat | Protocol::OpenaiResponses) {
        return Ok(());
    }
    let mut msg = if has_instructions {
        format!("目标 {target} 需要至少一条消息，仅 instructions 的请求无法转换")
    } else {
        "请求不含任何有效消息（Responses 需 input 或 instructions、Chat/Anthropic 需 messages、\
         Gemini 需 contents）；若为 Responses 入口请检查 input item 是否带有正确的 type 字段"
            .to_string()
    };
    if let Some(d) = ctx.degraded_header() {
        msg.push_str(&format!("；转换降级项: {d}"));
    }
    Err(ConvertError::Parse(msg))
}

/// 同一请求跨候选复用入口协议 → IR 解析结果（仅当候选中有多个转换目标时启用，
/// 避免单候选场景为缓存多付一次 IR clone）。
#[derive(Default)]
struct ConvertCache {
    enabled: bool,
    base: Option<(crate::protocol::ir::IrRequest, ConvCtx)>,
}

fn request_to_ir_cached(
    entry: Protocol,
    body: &serde_json::Value,
    cache: &mut ConvertCache,
) -> Result<(crate::protocol::ir::IrRequest, ConvCtx), ConvertError> {
    if let Some((ir, ctx)) = &cache.base {
        return Ok((ir.clone(), ctx.clone()));
    }
    let mut ctx = ConvCtx::new();
    let ir = protocol::request_to_ir(entry, body, &mut ctx)?;
    if cache.enabled {
        cache.base = Some((ir.clone(), ctx.clone()));
    }
    Ok((ir, ctx))
}

/// 纯透传零拷贝条件：请求体无需任何字段改写/参数整形/usage 注入，且上游不是
/// 需要重编码请求体的 codex/devin 专用渠道。满足时直接复用原始请求字节。
fn can_passthrough_raw(
    entry: Protocol,
    body: &serde_json::Value,
    stream: bool,
    upstream_model: &str,
    upstream: &UpstreamRow,
) -> bool {
    if upstream.kind == "codex" || upstream.kind == "devin" {
        return false;
    }
    if upstream
        .overrides()
        .is_some_and(|o| !o.body.set.is_empty() || !o.body.add.is_empty())
    {
        return false;
    }
    if !upstream.param_style().is_noop() {
        return false;
    }
    if body.get("model").and_then(|v| v.as_str()) != Some(upstream_model) {
        return false;
    }
    if stream
        && entry == Protocol::OpenaiChat
        && body
            .pointer("/stream_options/include_usage")
            .and_then(|v| v.as_bool())
            != Some(true)
    {
        return false;
    }
    true
}

/// 构建待发送上游的请求体（单测封装；生产热路径走 build_outbound_with_cache）。
#[cfg(test)]
fn build_outbound(
    entry: Protocol,
    mode: Mode,
    body: &serde_json::Value,
    stream: bool,
    upstream_model: &str,
    upstream: &UpstreamRow,
) -> Result<Outbound, ConvertError> {
    let mut cache = ConvertCache::default();
    build_outbound_with_cache(
        entry,
        mode,
        body,
        stream,
        upstream_model,
        upstream,
        &mut cache,
    )
}

fn build_outbound_with_cache(
    entry: Protocol,
    mode: Mode,
    body: &serde_json::Value,
    stream: bool,
    upstream_model: &str,
    upstream: &UpstreamRow,
    convert_cache: &mut ConvertCache,
) -> Result<Outbound, ConvertError> {
    match mode {
        Mode::Passthrough => {
            let mut b = body.clone();
            let mut ctx = ConvCtx::new();
            if entry == Protocol::Anthropic {
                upstream::params::fold_anthropic_message_systems(
                    &mut b,
                    upstream.param_style(),
                    upstream_model,
                    &mut ctx,
                );
            }
            upstream::rewrite_body(&mut b, Some(upstream_model), upstream.overrides());
            upstream::params::apply_for_model(
                &mut b,
                entry,
                upstream.param_style(),
                upstream_model,
            );
            // OpenAI 系透传流式注入 stream_options.include_usage 用于 usage 采集兜底
            inject_stream_usage_option(&mut b, entry, stream);
            Ok(Outbound {
                body: OutboundBody::Json(b),
                protocol: entry,
                mode,
                req_degraded: ctx.degraded_header(),
            })
        }
        Mode::Convert(target) => {
            let (mut ir, mut ctx) = request_to_ir_cached(entry, body, convert_cache)?;
            reject_empty_messages(&ir, &ctx, target)?;
            ir.model = upstream_model.to_string();
            ir.stream = stream;
            // 流式且目标为 openai 系时注入 stream_options.include_usage
            if stream && matches!(target, Protocol::OpenaiChat | Protocol::OpenaiResponses) {
                ir.stream_include_usage = true;
            }
            let mut out = protocol::request_from_ir(target, &ir, &mut ctx)?;
            // Anthropic 兼容渠道可声明不支持消息级 system，此时折叠到顶层 system。
            if target == Protocol::Anthropic {
                upstream::params::fold_anthropic_message_systems(
                    &mut out,
                    upstream.param_style(),
                    upstream_model,
                    &mut ctx,
                );
            }
            // 转换路径同样应用用户配置的 body 覆盖（此前仅透传生效）
            upstream::rewrite_body(&mut out, None, upstream.overrides());
            upstream::params::apply_for_model(
                &mut out,
                target,
                upstream.param_style(),
                upstream_model,
            );
            Ok(Outbound {
                body: OutboundBody::Json(out),
                protocol: target,
                mode,
                req_degraded: ctx.degraded_header(),
            })
        }
    }
}

/// 若为 OpenAI Chat 流式请求且未带 stream_options.include_usage，则注入该选项。
fn inject_stream_usage_option(body: &mut serde_json::Value, protocol: Protocol, stream: bool) {
    if !stream || protocol != Protocol::OpenaiChat {
        return;
    }
    let Some(obj) = body.as_object_mut() else {
        return;
    };
    let so = obj
        .entry("stream_options")
        .or_insert_with(|| serde_json::json!({}));
    if let Some(m) = so.as_object_mut() {
        m.insert("include_usage".into(), serde_json::Value::Bool(true));
    }
}

// ---------------------------------------------------------------------------
// 响应构建
// ---------------------------------------------------------------------------

/// 构造 JSON 响应（自动写 content-type / X-Request-Id / 可选 X-NextAPI-Degraded）。
fn json_rsp(
    status: StatusCode,
    request_id: &str,
    degraded: Option<&str>,
    body: serde_json::Value,
) -> Response {
    let mut h = HeaderMap::new();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    h.insert(
        HDR_REQUEST_ID,
        request_id
            .parse::<header::HeaderValue>()
            .unwrap_or_else(|_| header::HeaderValue::from_static("")),
    );
    if let Some(d) = degraded {
        if let Ok(dv) = header::HeaderValue::from_str(d) {
            h.insert(HDR_DEGRADED, dv);
        }
    }
    h.insert(
        HDR_VERSION,
        header::HeaderValue::from_static(GATEWAY_VERSION),
    );
    let bytes = serde_json::to_vec(&body).unwrap_or_default();
    (status, h, Body::from(bytes)).into_response()
}

/// 以入口协议（错误结构）构造错误 JSON 响应。
fn error_resp(entry: Protocol, request_id: &str, status: u16, message: &str) -> Response {
    let ir = IrError {
        status,
        message: message.to_string(),
        ..Default::default()
    };
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    json_rsp(code, request_id, None, error_from_ir(entry, &ir))
}

/// 合并请求侧与响应侧降级头（分号连接）。
fn merge_degraded(a: Option<&str>, b: Option<&str>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) => Some(format!("{a};{b}")),
        (Some(a), None) => Some(a.to_string()),
        (None, Some(b)) => Some(b.to_string()),
        (None, None) => None,
    }
}

/// 构造 SSE 流式响应（degraded 可选：请求侧降级头）。
///
/// 统一在此写入 `X-Accel-Buffering: no`（网关所有流式/SSE 出口均经由本函数），
/// 由后端声明该响应不可缓冲；Nginx 见到即对此响应禁用缓冲（与代理层
/// `proxy_buffering off` 双保险），普通 JSON 响应走 json_rsp 不受影响。
fn stream_rsp(request_id: &str, body: Body, degraded: Option<&str>) -> Response {
    let mut h = HeaderMap::new();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    h.insert(
        HDR_REQUEST_ID,
        request_id
            .parse::<header::HeaderValue>()
            .unwrap_or_else(|_| header::HeaderValue::from_static("")),
    );
    h.insert(
        HDR_VERSION,
        header::HeaderValue::from_static(GATEWAY_VERSION),
    );
    h.insert(HDR_ACCEL_BUFFERING, HeaderValue::from_static("no"));
    if let Some(d) = degraded {
        if let Ok(v) = d.parse::<header::HeaderValue>() {
            h.insert(HDR_DEGRADED, v);
        }
    }
    (StatusCode::OK, h, body).into_response()
}

/// 附加速率限制头：Some((limit, remaining)) 时写入；None（不限流）不写。
fn add_ratelimit_headers(resp: &mut Response, rl: Option<(u32, u32)>) {
    if let Some((limit, remaining)) = rl {
        let h = resp.headers_mut();
        if let Ok(v) = header::HeaderValue::from_str(&limit.to_string()) {
            h.insert(HDR_RL_LIMIT, v);
        }
        if let Ok(v) = header::HeaderValue::from_str(&remaining.to_string()) {
            h.insert(HDR_RL_REMAINING, v);
        }
    }
}

/// 透传上游响应头中的安全子集：限流窗口、Retry-After 与上游 request-id。
///
/// 不复制 `content-*` / `transfer-encoding` / `connection` / `set-cookie` 等会改变
/// 网关响应语义或泄露上游会话的头；上游 request-id 改名为 `x-upstream-request-id`，
/// 避免覆盖网关自己的 `x-request-id`。
fn apply_upstream_response_headers(resp: &mut Response, upstream: &HeaderMap) {
    const UPSTREAM_RID: &str = "x-upstream-request-id";
    if !resp.headers().contains_key(UPSTREAM_RID) {
        if let Some(v) = upstream
            .get("x-request-id")
            .or_else(|| upstream.get("request-id"))
        {
            resp.headers_mut().insert(UPSTREAM_RID, v.clone());
        }
    }
    for (name, value) in upstream {
        let n = name.as_str();
        let safe = n == "retry-after"
            || n.starts_with("x-ratelimit-")
            || n.starts_with("anthropic-ratelimit-");
        if safe && !resp.headers().contains_key(name) {
            resp.headers_mut().insert(name.clone(), value.clone());
        }
    }
}

/// 粘性重排：pinned 上游位于**最优优先级组**内才提到首位，否则忽略。
/// 纯函数，供测试。
fn reorder_pinned_first(attempts: &mut Vec<Attempt>, pin: Uuid) {
    let Some(best) = attempts.first().map(|a| a.candidate.route.priority) else {
        return;
    };
    if let Some(pos) = attempts
        .iter()
        .position(|a| a.candidate.upstream.id == pin && a.candidate.route.priority == best)
    {
        let a = attempts.remove(pos);
        attempts.insert(0, a);
    }
}

/// mode 转换后的字符串。
fn mode_str(mode: Mode) -> &'static str {
    match mode {
        Mode::Passthrough => "passthrough",
        Mode::Convert(_) => "convert",
    }
}

/// 是否计入熔断失败：客户端参数错误不计数；凭证失效走独立隔离，避免把
/// 「Key 过期」误判成上游不可用。其余 5xx/超时/连接/读体失败都计数，
/// 即使该状态码未配置在 route.retry_status_codes 中。
fn breaker_counts_failure(e: &UpstreamError) -> bool {
    !e.client_causal() && e.auth_failure().is_none()
}

/// 凭证失效联动（token 失效四项之①→②→③）：命中上游鉴权失败时把该上游临时摘出候选
/// （内存守卫，冷却 [`crate::upstream::cred::AUTH_FAIL_TTL_SECS`] 秒）并异步落库
/// `upstreams.extra.auth_state`（后台可见）。返回是否命中。
fn note_auth_failure(state: &AppState, upstream: &UpstreamRow, e: &UpstreamError) -> bool {
    let Some((status, code, msg)) = e.auth_failure() else {
        return false;
    };
    tracing::warn!(
        upstream = %upstream.name, kind = %upstream.kind, status, code,
        "上游凭证失效：临时跳过该上游（更新凭证或冷却到期后自动恢复）"
    );
    state.mark_auth_failure(
        upstream.id,
        crate::upstream::cred::AuthFailure::new(status, code, msg),
    );
    true
}

fn fail_message(fail: &Fail) -> String {
    match fail {
        Fail::Upstream(e) => match e {
            UpstreamError::Status(_, body) => body.clone(),
            other => other.to_string(),
        },
        Fail::Convert(e) => e.to_string(),
    }
}

/// 构建 debug_payload（req 已脱敏；resp 按字节脱敏 + 截断）。
///
/// `resp_bytes` 走闭包惰性求值：debug 关闭（`req` 为 None）时短路返回，
/// 调用方无需先把响应 JSON 序列化成字节（大响应体下是可观开销）。
fn debug_payload(
    req: &Option<(serde_json::Value, bool)>,
    resp_bytes: impl FnOnce() -> Vec<u8>,
) -> Option<serde_json::Value> {
    let (req, req_trunc) = req.as_ref()?;
    let resp_bytes = resp_bytes();
    let (resp, resp_trunc) =
        crate::logging::redact::redact_and_truncate(&resp_bytes, crate::logging::DEBUG_MAX_BYTES);
    Some(serde_json::json!({
        "request": req.clone(),
        "response": resp,
        "truncated": *req_trunc || resp_trunc,
    }))
}

/// 失败路径的 debug_payload：入口请求 +（可选）实际发往上游的转换后请求体 + 错误内容。
/// 开启调试（req 为 Some）时才生成；upstream_request 让转换错误/上游拒绝可见可查。
fn debug_fail_payload(
    req: &Option<(serde_json::Value, bool)>,
    outbound_body: Option<&serde_json::Value>,
    outbound_raw: Option<&Bytes>,
    response: serde_json::Value,
) -> Option<serde_json::Value> {
    let (req, req_trunc) = req.as_ref()?;
    let mut truncated = *req_trunc;
    let mut obj = serde_json::json!({
        "request": req.clone(),
        "response": response,
    });
    if outbound_body.is_some() || outbound_raw.is_some() {
        let raw: Vec<u8> = match (outbound_body, outbound_raw) {
            (Some(b), _) => serde_json::to_vec(b).unwrap_or_default(),
            (None, Some(bytes)) => bytes.to_vec(),
            _ => Vec::new(),
        };
        let (up, up_trunc) =
            crate::logging::redact::redact_and_truncate(&raw, crate::logging::DEBUG_MAX_BYTES);
        obj["upstream_request"] = up;
        truncated = truncated || up_trunc;
    }
    obj["truncated"] = serde_json::Value::Bool(truncated);
    Some(obj)
}

/// 鉴权后的失败统一记账。token 恒 None，protocol_out 未知 = protocol_in，
/// convert_mode 未决策 = "none"（已在模板初始化时置 "none"，此处兜底）。
fn log_fail(
    state: &AppState,
    tmpl: &LogEvent,
    start: Instant,
    status: u16,
    msg: &str,
    retry_count: i32,
) {
    let mut ev = tmpl.clone();
    ev.status = status as i32;
    ev.error = Some(crate::text::truncate_chars(msg, 2000));
    ev.latency_ms = Some(start.elapsed().as_millis() as i32);
    ev.retry_count = retry_count;
    if ev.protocol_out.is_empty() {
        ev.protocol_out = ev.protocol_in.clone();
    }
    if ev.convert_mode.is_empty() {
        ev.convert_mode = "none".into();
    }
    state.log_sink.log(ev);
}

/// 非流式成功/转换失败结果（供打点使用）。
struct NonstreamOutcome {
    response: Response,
    /// 200 或 502
    status: u16,
    degraded: bool,
    error: Option<String>,
    /// 返回给客户端的最终 JSON（用于 debug_payload）
    final_json: Option<serde_json::Value>,
}

/// 非流式响应：透传改写回网关模型名；转换走 response_to_ir → response_from_ir。
/// 返回响应与打点所需的元数据（status/degraded/error/最终 JSON）。
fn nonstream_success(
    entry: Protocol,
    mode: Mode,
    json: serde_json::Value,
    gateway_model: &str,
    request_id: &str,
    req_degraded: Option<&str>,
) -> NonstreamOutcome {
    match mode {
        Mode::Convert(t) => {
            let mut ctx = ConvCtx::new();
            match protocol::response_to_ir(t, &json, &mut ctx)
                .and_then(|ir| protocol::response_from_ir(entry, &ir, &mut ctx))
            {
                Ok(out) => {
                    // 回写网关模型名（与透传路径一致；转换响应会保留上游 model）
                    let mut out = out;
                    if let Some(obj) = out.as_object_mut() {
                        if obj.contains_key("model") {
                            obj.insert(
                                "model".into(),
                                serde_json::Value::String(gateway_model.to_string()),
                            );
                        }
                    }
                    // 响应头合并请求侧 + 响应侧降级
                    let merged = merge_degraded(req_degraded, ctx.degraded_header().as_deref());
                    NonstreamOutcome {
                        response: json_rsp(
                            StatusCode::OK,
                            request_id,
                            merged.as_deref(),
                            out.clone(),
                        ),
                        status: 200,
                        degraded: merged.is_some(),
                        error: None,
                        final_json: Some(out),
                    }
                }
                Err(e) => {
                    let body = error_from_ir(
                        entry,
                        &IrError {
                            status: 502,
                            message: format!("响应转换失败: {e}"),
                            ..Default::default()
                        },
                    );
                    NonstreamOutcome {
                        response: json_rsp(StatusCode::BAD_GATEWAY, request_id, None, body.clone()),
                        status: 502,
                        degraded: false,
                        error: Some(crate::text::truncate_chars(
                            &format!("响应转换失败: {e}"),
                            2000,
                        )),
                        final_json: Some(body),
                    }
                }
            }
        }
        _ => {
            let mut v = json;
            if let Some(obj) = v.as_object_mut() {
                if obj.contains_key("model") {
                    obj.insert(
                        "model".into(),
                        serde_json::Value::String(gateway_model.to_string()),
                    );
                }
            }
            NonstreamOutcome {
                response: json_rsp(StatusCode::OK, request_id, None, v.clone()),
                status: 200,
                degraded: false,
                error: None,
                final_json: Some(v),
            }
        }
    }
}

/// 全部候选失败时，把最后的错误翻译为入口协议错误体。
fn entry_error(entry: Protocol, fail: &Fail) -> (u16, serde_json::Value) {
    // 凭证失效（token 失效四项之①）：统一改判 502 `upstream_auth_failed`，
    // 不透出上游 401 原文——对调用方而言网关 Key 没问题，问题在上游凭证。
    if let Fail::Upstream(e) = fail {
        if let Some((_, code, _msg)) = e.auth_failure() {
            // 不透出上游错误原文（可能含内部 URL/账号提示/内部错误码），
            // 原文由日志侧记录，调用方只拿到归一化 code 与中性提示。
            let ir = IrError {
                status: 502,
                message: format!("上游凭证失效（{code}），网关已临时跳过该上游，请在后台更新凭证"),
                r#type: Some("upstream_auth_failed".into()),
                code: Some("upstream_auth_failed".into()),
            };
            return (502, error_from_ir(entry, &ir));
        }
    }
    match fail {
        Fail::Upstream(e) => match e {
            UpstreamError::Status(s, body) => {
                let ir = serde_json::from_str::<serde_json::Value>(body)
                    .map(|j| error_to_ir(entry, *s, &j))
                    .unwrap_or_else(|_| IrError {
                        status: *s,
                        message: body.clone(),
                        ..Default::default()
                    });
                (*s, error_from_ir(entry, &ir))
            }
            other => {
                let ir = IrError {
                    status: 502,
                    message: other.to_string(),
                    ..Default::default()
                };
                (502, error_from_ir(entry, &ir))
            }
        },
        Fail::Convert(e) => {
            // 请求解析失败属客户端成因（400）；能力不支持等仍为 502
            let status = match e {
                ConvertError::Parse(_) => 400,
                _ => 502,
            };
            let ir = IrError {
                status,
                message: e.to_string(),
                ..Default::default()
            };
            (status, error_from_ir(entry, &ir))
        }
    }
}

// ---------------------------------------------------------------------------
// 指标
// ---------------------------------------------------------------------------

fn metrics_labels(key: &ApiKeyRow, entry: Entry, upstream: &str) -> RequestLabels {
    RequestLabels {
        key_prefix: key.prefix_shared(),
        upstream: if upstream.is_empty() {
            empty_label()
        } else {
            std::sync::Arc::from(upstream)
        },
        protocol: Cow::Borrowed(entry.protocol().as_str()),
    }
}

fn metrics_labels_up(key: &ApiKeyRow, entry: Entry, upstream: &UpstreamRow) -> RequestLabels {
    RequestLabels {
        key_prefix: key.prefix_shared(),
        upstream: upstream.name_shared(),
        protocol: Cow::Borrowed(entry.protocol().as_str()),
    }
}

/// 鉴权后的失败早退统一打点（requests/errors/latency 全覆盖）。
fn record_fail(
    state: &AppState,
    key: &ApiKeyRow,
    entry: Entry,
    start: Instant,
    resp: Response,
) -> Response {
    let lbl = metrics_labels(key, entry, "");
    record(&state.metrics, &lbl, start, true, resp)
}

/// 直连入口（无 Entry 枚举）的失败早退打点。
fn record_fail_protocol(
    state: &AppState,
    key: &ApiKeyRow,
    protocol: Protocol,
    start: Instant,
    resp: Response,
) -> Response {
    let lbl = RequestLabels {
        key_prefix: key.prefix_shared(),
        upstream: empty_label(),
        protocol: Cow::Borrowed(protocol.as_str()),
    };
    record(&state.metrics, &lbl, start, true, resp)
}

fn record(
    metrics: &crate::metrics::Metrics,
    labels: &RequestLabels,
    start: Instant,
    is_error: bool,
    resp: Response,
) -> Response {
    metrics.gateway_requests.get_or_create(labels).inc();
    if is_error {
        metrics.gateway_errors.get_or_create(labels).inc();
    }
    metrics
        .gateway_latency
        .get_or_create(labels)
        .observe(start.elapsed().as_secs_f64());
    resp
}

// ---------------------------------------------------------------------------
// 主链路
// ---------------------------------------------------------------------------

/// 统一请求主链路。`gemini_action` 仅 Gemini 入口携带（原始路径片段）。
async fn run_gateway(
    state: Arc<AppState>,
    entry: Entry,
    headers: HeaderMap,
    body: Bytes,
    gemini_action: Option<String>,
) -> Response {
    // 1. request_id + 计时
    let request_id = Uuid::new_v4().to_string();
    let start = Instant::now();
    let entry_protocol = entry.protocol();

    // 2. Key 鉴权（复用 authenticate_gateway_key；媒体端点亦走此函数）
    let key = match authenticate_gateway_key(&state, &headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let snap = state.cache.snapshot();

    // 鉴权通过后创建记账事件模板（鉴权前的 401 不记账，避免刷库）。
    // model/stream/params 在解析后填充；上游相关字段（upstream_id/protocol_out/convert_mode）按候选填充。
    let mut tmpl = LogEvent {
        request_id: request_id.clone(),
        ts: chrono::Utc::now(),
        key_id: Some(key.id),
        model: String::new(),
        requested_model: None,
        upstream_model: None,
        upstream_id: None,
        protocol_in: entry_protocol.as_str().to_string(),
        protocol_out: String::new(),
        convert_mode: "none".into(),
        stream: false,
        status: 0,
        error: None,
        prompt_tokens: None,
        completion_tokens: None,
        cache_write_tokens: None,
        cache_read_tokens: None,
        latency_ms: None,
        retry_count: 0,
        ttfb_ms: None,
        degraded: false,
        usage_raw: None,
        debug_payload: None,
        //  计价字段：网关主链路恒 None，由 writer 侧 insert_batch 计价回填。
        cost_cny: None,
        cost_usd: None,
        pricing_source: None,
        price_used: None,
        fx_snapshot: None,
        //  媒体字段：网关主链路（chat/responses/messages/gemini）恒 None，图片端点由 B 填充。
        images: None,
        image_size: None,
        video_seconds: None,
        video_resolution: None,
        video_task_type: None,
        // 白名单请求头摘要（鉴权通过后 headers 仍在作用域内；
        // 仅 user-agent 等调试头，绝不含 Authorization/Cookie/x-api-key）。
        request_headers: crate::logging::headers::summarize_request_headers(&headers),
    };
    let debug_active = key.debug_active();
    // params_meta 在 body 解析后计算（早退路径不引用，故延迟初始化）。

    let mut debug_req: Option<(serde_json::Value, bool)> = None;

    // 预取热配置（避免跨 await 持有 ArcSwap guard）
    let hot = state.hot.load_full();
    let gateway_cfg = &hot.gateway;
    let default_proxy_id = hot.proxy.default_proxy_id.as_str();

    // 3. Gemini action 解析 + body 解析 + 模型提取
    let (gemini_model, gemini_stream) = match entry {
        Entry::Gemini => {
            let action = gemini_action.unwrap_or_default();
            match parse_gemini_action(&action) {
                Some((m, s)) => (Some(m), Some(s)),
                None => {
                    log_fail(&state, &tmpl, start, 400, "无效 Gemini action（应为 model:generateContent 或 model:streamGenerateContent）", 0);
                    return record_fail(&state, &key, entry, start, error_resp(entry_protocol, &request_id, 400, "无效 Gemini action（应为 model:generateContent 或 model:streamGenerateContent）"));
                }
            }
        }
        _ => (None, None),
    };

    let body_value: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            log_fail(&state, &tmpl, start, 400, "请求体不是合法 JSON", 0);
            return record_fail(
                &state,
                &key,
                entry,
                start,
                error_resp(entry_protocol, &request_id, 400, "请求体不是合法 JSON"),
            );
        }
    };

    let model = match extract_model(entry, &body_value, gemini_model.as_deref()) {
        Ok(m) => m,
        Err(e) => {
            let msg = e.to_string();
            log_fail(&state, &tmpl, start, e.status().as_u16(), &msg, 0);
            return record_fail(
                &state,
                &key,
                entry,
                start,
                error_resp(entry_protocol, &request_id, e.status().as_u16(), &msg),
            );
        }
    };
    // 别名解析：入口模型命中启用的别名 → 替换为实际模型（单跳，不链式）。
    // 白名单/路由匹配/计价均按解析后的实际模型；requested_model 保留客户端原始值入账。
    let (model, requested) = resolve_alias(&snap, &model);
    tmpl.requested_model = requested;
    // 模型/stream 确定后填充模板与参数元数据
    tmpl.model = model.clone();
    tmpl.stream = is_stream(&body_value, gemini_stream);
    let stream = tmpl.stream;
    let max_tokens = extract_max_tokens(entry_protocol, &body_value);
    let params_meta: serde_json::Value =
        crate::upstream::usage::request_params_meta(entry_protocol, &body_value);
    tmpl.usage_raw = Some(serde_json::json!({ "params": params_meta.clone() }));
    if debug_active {
        debug_req = Some(crate::logging::redact::redact_and_truncate(
            &body,
            crate::logging::DEBUG_MAX_BYTES,
        ));
    }
    // 原始请求体 Bytes 保留到候选循环：满足纯透传条件时直接作为上游请求体
    // （零拷贝、免 Value clone 与二次序列化）；转换/改写路径仍使用 body_value。

    // 4. 模型白名单
    if !key.model_allowed(&model) {
        log_fail(&state, &tmpl, start, 403, "禁止访问", 0);
        return record_fail(
            &state,
            &key,
            entry,
            start,
            error_resp(entry_protocol, &request_id, 403, "禁止访问"),
        );
    }

    // 5. 限流 + TPM 预检 + 配额
    if let Err(e) = state
        .limiter
        .check_rpm(&key, gateway_cfg.default_rate_limit_rpm)
    {
        let msg = e.to_string();
        log_fail(&state, &tmpl, start, e.status().as_u16(), &msg, 0);
        // RPM 429 附 Retry-After（滑窗 60s； 标准客户端兼容）
        let mut resp = error_resp(entry_protocol, &request_id, e.status().as_u16(), &msg);
        if e.status().as_u16() == 429 {
            resp.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        }
        return record_fail(&state, &key, entry, start, resp);
    }
    // TPM：按 max_tokens 预占，拿到实际 usage 后结算；失败/断开由句柄 Drop 释放。
    let mut tpm_guard = match state.limiter.check_tpm(&key, max_tokens) {
        Ok(g) => g,
        Err(e) => {
            let msg = e.to_string();
            log_fail(&state, &tmpl, start, e.status().as_u16(), &msg, 0);
            let mut resp = error_resp(entry_protocol, &request_id, e.status().as_u16(), &msg);
            if e.status().as_u16() == 429 {
                resp.headers_mut()
                    .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            }
            return record_fail(&state, &key, entry, start, resp);
        }
    };
    // 限流通过后读取窗口余量，成功响应附 X-RateLimit-* 头
    let rl_status = state
        .limiter
        .rpm_status(&key, gateway_cfg.default_rate_limit_rpm);
    {
        let exceeded = match limit::check_quota_cached(
            &state.quota_cache,
            &state.db,
            &key,
            gateway_cfg.quota_check_cache_secs,
            &gateway_cfg.billing_timezone,
            &gateway_cfg.quota_exceed_action,
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                log_fail(&state, &tmpl, start, 503, &format!("配额检查失败: {e}"), 0);
                return record_fail(
                    &state,
                    &key,
                    entry,
                    start,
                    error_resp(entry_protocol, &request_id, 503, "配额检查失败，请稍后重试"),
                );
            }
        };
        if exceeded {
            log_fail(&state, &tmpl, start, 429, "请求过于频繁，请稍后再试", 0);
            return record_fail(
                &state,
                &key,
                entry,
                start,
                error_resp(entry_protocol, &request_id, 429, "请求过于频繁，请稍后再试"),
            );
        }
    }

    // 6. 路由决策
    let matched = routing::match_routes_indexed(&model, &snap.route_index);
    if matched.is_empty() {
        let lbl = metrics_labels(&key, entry, "");
        log_fail(&state, &tmpl, start, 404, "模型未配置路由", 0);
        return record(
            &state.metrics,
            &lbl,
            start,
            true,
            error_resp(entry_protocol, &request_id, 404, "模型未配置路由"),
        );
    }
    //  能力过滤：显式标记不支持所需能力（stream/tools/vision）的上游跳过，
    // 全部被滤掉时错误信息附原因（后台可在日志看到 detail）。
    let req_caps = required_caps(&body_value, stream);
    let server_tool_use = server_tools::detect(entry_protocol, &body_value);
    let mut cap_filtered: Vec<String> = Vec::new();
    let mut candidates: Vec<Candidate> = Vec::new();
    for route in matched {
        if let Some(up) = snap.upstreams.get(&route.upstream_id).cloned() {
            if server_tool_use.requires_passthrough()
                && !supports_server_tool_passthrough(&up, entry_protocol)
            {
                cap_filtered.push(format!(
                    "{} 不支持 {} 官方工具/延迟加载透传",
                    up.name, entry_protocol
                ));
                continue;
            }
            let missing = up.capabilities().missing(req_caps);
            if !missing.is_empty() {
                cap_filtered.push(format!("{} 缺 {}", up.name, missing.join("/")));
                continue;
            }
            // 凭证失效隔离（token 失效四项之②）：冷却期内跳过该候选
            if let Some(f) = state.cred_guard.blocking(&up.id) {
                cap_filtered.push(format!("{} 凭证失效（{}）", up.name, f.code));
                continue;
            }
            if up.enabled && state.breaker.allow(&up, state.auto_disable_active(&up)) {
                candidates.push(Candidate {
                    route,
                    upstream: up,
                });
            }
        }
    }
    if candidates.is_empty() {
        let msg = if cap_filtered.is_empty() {
            "无可用上游".to_string()
        } else {
            format!("无可用上游（跳过：{}）", cap_filtered.join("；"))
        };
        let lbl = metrics_labels(&key, entry, "");
        log_fail(&state, &tmpl, start, 503, &msg, 0);
        return record(
            &state.metrics,
            &lbl,
            start,
            true,
            error_resp(entry_protocol, &request_id, 503, &msg),
        );
    }
    let attempts: Vec<Attempt> = order_candidates(candidates)
        .into_iter()
        .filter_map(|c| {
            decide_mode(entry_protocol, &c.upstream).map(|mode| Attempt { candidate: c, mode })
        })
        .collect();
    if attempts.is_empty() {
        let lbl = metrics_labels(&key, entry, "");
        log_fail(&state, &tmpl, start, 503, "无可用上游", 0);
        return record(
            &state.metrics,
            &lbl,
            start,
            true,
            error_resp(entry_protocol, &request_id, 503, "无可用上游"),
        );
    }

    //  Key 级粘性路由：pinned 上游在最优优先级组内则提到首位；
    // 不在（禁用/熔断/缺能力/组外）则忽略，成功路径会更新 pin。
    let mut attempts = attempts;
    if gateway_cfg.sticky_routing {
        if let Some(pin) = state.sticky.get(key.id, &model) {
            reorder_pinned_first(&mut attempts, pin);
        }
    }

    // 6b. 幂等键：仅非流式；登记点在路由决策之后——限流/无路由等未触达上游的
    // 失败不占键。重放直接返回缓存响应（不重复计费、不写日志、不计 metrics）。
    let mut idem_rec: Option<Uuid> = None;
    if let Some(ik_raw) = headers
        .get(crate::idempotency::IDEM_HEADER)
        .and_then(|v| v.to_str().ok())
    {
        let ik_trim = ik_raw.trim();
        if !ik_trim.is_empty() {
            if stream {
                log_fail(
                    &state,
                    &tmpl,
                    start,
                    400,
                    "流式请求不支持 Idempotency-Key",
                    0,
                );
                return record_fail(
                    &state,
                    &key,
                    entry,
                    start,
                    error_resp(
                        entry_protocol,
                        &request_id,
                        400,
                        "流式请求不支持 Idempotency-Key",
                    ),
                );
            }
            let ik = match crate::idempotency::validate_key(ik_trim) {
                Ok(k) => k,
                Err(msg) => {
                    log_fail(&state, &tmpl, start, 400, msg, 0);
                    return record_fail(
                        &state,
                        &key,
                        entry,
                        start,
                        error_resp(entry_protocol, &request_id, 400, msg),
                    );
                }
            };
            let fp = crate::idempotency::fingerprint(&body_value);
            match crate::idempotency::begin(&state.db, key.id, ik, &fp).await {
                Ok(crate::idempotency::Begin::Proceed(rid)) => idem_rec = Some(rid),
                Ok(crate::idempotency::Begin::Replay { status, response }) => {
                    let code = StatusCode::from_u16(status as u16).unwrap_or(StatusCode::OK);
                    let mut resp = json_rsp(code, &request_id, None, response);
                    resp.headers_mut().insert(
                        crate::idempotency::REPLAYED_HEADER,
                        HeaderValue::from_static("true"),
                    );
                    return resp;
                }
                Ok(crate::idempotency::Begin::Conflict(msg)) => {
                    log_fail(&state, &tmpl, start, 409, msg, 0);
                    return record_fail(
                        &state,
                        &key,
                        entry,
                        start,
                        error_resp(entry_protocol, &request_id, 409, msg),
                    );
                }
                Err(e) => {
                    let msg = format!("幂等键存储失败: {e}");
                    log_fail(&state, &tmpl, start, 500, &msg, 0);
                    return record_fail(
                        &state,
                        &key,
                        entry,
                        start,
                        error_resp(entry_protocol, &request_id, 500, "幂等键存储失败"),
                    );
                }
            }
        }
    }

    // 7-10. 协议决策 → 请求构建 → 执行/重试/故障转移 → 响应
    let mut last_err: Option<Fail> = None;
    let mut last_upstream: Option<String> = None;
    // 失败事件回填：最后尝试的上游 ID / 请求侧降级 / 失败 debug 载荷
    let mut last_upstream_id: Option<Uuid> = None;
    // 失败事件回填：最后尝试候选的上游实际模型名（override_model 生效时；None=与入口同名）
    let mut last_upstream_model: Option<String> = None;
    let mut last_degraded = false;
    let mut last_debug: Option<serde_json::Value> = None;
    // retry_count 定义：本候选内重试次数 idx + 之前彻底失败的候选数。
    let mut failed_candidates: u32 = 0;
    let mut last_idx: u32 = 0;
    let mut last_protocol_out: Option<String> = None;
    let mut last_convert_mode: Option<String> = None;
    // URL 图片下载缓存：跨候选共享，同 URL 只下载一次（含失败结果）。
    let mut img_cache = crate::media::resolve::ResolveCache::new();
    let convert_candidates = attempts
        .iter()
        .filter(|a| matches!(a.mode, Mode::Convert(_)))
        .count();
    let mut convert_cache = ConvertCache {
        enabled: convert_candidates > 1,
        base: None,
    };
    'outer: for attempt in &attempts {
        let route = &attempt.candidate.route;
        let upstream = &attempt.candidate.upstream;
        let mode = attempt.mode;
        let up_model: String = route
            .override_model
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| model.clone());
        let overrides = upstream.overrides();

        let outbound = match build_outbound_any(
            &state,
            entry_protocol,
            mode,
            &body_value,
            stream,
            &up_model,
            upstream,
            &mut img_cache,
            Some(&body),
            &mut convert_cache,
        )
        .await
        {
            Ok(o) => o,
            Err(cvt) => {
                // 注：PassthroughFallback 不可达已移除——
                // Mode::Convert 蕴含入口协议不在该上游支持列表，「转换失败回退透传」
                // 的前提不成立；转换失败只能转移到下一候选。
                last_upstream = Some(upstream.name.clone());
                last_upstream_id = Some(upstream.id);
                last_upstream_model = (up_model != model).then(|| up_model.clone());
                // 失败调试：记录入口请求与转换错误（转换失败无出站请求体）
                last_debug = debug_fail_payload(
                    &debug_req,
                    None,
                    None,
                    serde_json::json!({ "convert_error": cvt.to_string() }),
                );
                // 请求解析失败属客户端成因：同一 body 换候选必然同样失败，不故障转移
                let no_failover = matches!(cvt, ConvertError::Parse(_));
                last_err = Some(Fail::Convert(cvt));
                failed_candidates += 1;
                last_idx = 0;
                if no_failover {
                    break 'outer;
                }
                continue 'outer;
            }
        };
        // 已决策出上游协议：记账时回填 protocol_out / convert_mode。
        last_protocol_out = Some(outbound.protocol.as_str().to_string());
        last_convert_mode = Some(mode_str(outbound.mode).to_string());

        let url = format!(
            "{}{}",
            upstream
                .base_url_for(outbound.protocol)
                .trim_end_matches('/'),
            upstream::endpoint_path(outbound.protocol, &up_model, stream)
        );
        let mut req_headers = reqwest::header::HeaderMap::new();
        req_headers.insert(
            reqwest::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        req_headers.insert(
            reqwest::header::ACCEPT,
            if stream {
                HeaderValue::from_static("text/event-stream")
            } else {
                HeaderValue::from_static("application/json")
            },
        );
        let anthropic_ver = upstream.anthropic_version(&hot.gateway.anthropic_version);
        upstream::apply_auth(
            &mut req_headers,
            outbound.protocol,
            upstream.api_key_plain.as_deref(),
            Some(anthropic_ver),
        );
        upstream::apply_client_feature_headers(
            &mut req_headers,
            &headers,
            outbound.protocol,
            upstream.forward_anthropic_beta(),
            upstream.forward_openai_beta(),
        );
        upstream::apply_header_overrides(&mut req_headers, overrides);
        // no_proxy 合并规则：目标 URL 命中全局 proxy.no_proxy 或所选代理
        // 自身 no_proxy 任一列表 → 直连池。
        // via_proxy：本次请求实际经代理 —— WS 传输 v1 不支持代理，用于传输选择。
        let (client, via_proxy) = {
            let mut lists: Vec<&[String]> = vec![hot.proxy.no_proxy.as_slice()];
            let eff_proxy_id = if upstream.use_proxy {
                upstream
                    .proxy_id
                    .or_else(|| uuid::Uuid::parse_str(default_proxy_id).ok())
            } else {
                None
            };
            if let Some(pid) = eff_proxy_id {
                if let Some(p) = snap.proxies.get(&pid) {
                    lists.push(p.no_proxy.as_slice());
                }
            }
            if upstream.use_proxy && upstream::no_proxy_match(&lists, &url) {
                (state.client_pools.direct_client(), false)
            } else {
                (
                    state
                        .client_pools
                        .client_for(upstream, &snap, default_proxy_id),
                    upstream.use_proxy,
                )
            }
        };
        // 客户端构建失败（TLS/代理异常）：记账后 500 早退，不让请求 panic
        let (client, via_proxy) = match (client, via_proxy) {
            (Ok(c), v) => (c, v),
            (Err(e), _) => {
                let msg = format!("上游客户端构建失败: {e}");
                log_fail(&state, &tmpl, start, 500, &msg, 0);
                return record_fail(
                    &state,
                    &key,
                    entry,
                    start,
                    error_resp(entry_protocol, &request_id, 500, "上游客户端构建失败"),
                );
            }
        };

        let lock = route.lock_upstream;
        let retry_limit = if lock { 0 } else { route.retries.max(0) as u32 };
        // 流式总超时取 gateway.stream_timeout_secs（默认 600s，0=不设）；
        // 非流式仍用 per-upstream timeout_ms（此前流式误用 timeout_ms 且该配置无人引用）。
        let stream_timeout_ms: i32 = {
            let secs = hot.gateway.stream_timeout_secs;
            if secs == 0 {
                0
            } else {
                (secs.saturating_mul(1000)).min(i32::MAX as u64) as i32
            }
        };
        let mut idx: u32 = 0;
        loop {
            // Codex 渠道（kind='codex'）：OAuth token 注入 + 指纹模拟 + 请求整形
            // （恒流式 Responses）；传输可选 WS（预设 auto：WS 失败回落 HTTP）。
            // token 刷新失败 → 构造连接类错误走统一熔断/重试/故障转移路径。
            let is_codex = upstream.kind == "codex";
            // codex 额度头抓取上下文（kind 非 codex 时不建，避免无谓开销）
            let quota_sink = is_codex.then(|| QuotaSink {
                state: &state,
                upstream_id: upstream.id,
            });
            let codex_transport = crate::upstream::codex::transport(&upstream.extra);
            let mut codex_ctx: Option<CodexCtx> = None;
            let mut codex_err: Option<String> = None;
            if is_codex {
                let sim = crate::upstream::codex::sim_config(&upstream.extra);
                match crate::upstream::codex::ensure_token(&state, upstream).await {
                    Ok((tok, acct)) => {
                        // 会话/安装标识：优先入站 client_metadata（真实 Codex CLI 透传），
                        // 否则按 (Key, 入口模型) 确定性派生（粘性路由 + 提示缓存亲和）。
                        let ident = crate::upstream::codex::Identity::resolve(
                            outbound.body.as_json(),
                            upstream.id,
                            &format!("{}:{}", key.id, up_model),
                            key.created_at.timestamp_millis(),
                            &sim,
                        );
                        let mut h = req_headers.clone();
                        crate::upstream::codex::apply_headers(&mut h, &tok, &acct, &sim, &ident);
                        let body = crate::upstream::codex::prepare_body(
                            outbound.body.as_json().unwrap_or(&body_value),
                            &ident,
                            &sim,
                        );
                        codex_ctx = Some(CodexCtx {
                            token: tok,
                            account: acct,
                            sim,
                            ident,
                            http_headers: h,
                            body,
                        });
                    }
                    Err(e) => codex_err = Some(e),
                }
            }
            // Devin 渠道（kind='devin'）：session token + devin CLI 形态 Connect 请求；
            // 出站协议恒为 Responses（上游为 Devin Connect 协议，内部转换为
            // Responses 事件/JSON，透传与转换路径通用）。
            let is_devin = upstream.kind == "devin";
            let mut devin_ctx: Option<DevinCtx> = None;
            let mut devin_err: Option<String> = None;
            let mut devin_emu: Option<crate::upstream::devin::Emulation> = None;
            if is_devin {
                let emu = crate::upstream::devin::emulation_config(&upstream.extra);
                devin_emu = Some(emu);
                match upstream.api_key_plain.as_deref().map(str::trim) {
                    Some(tok) if !tok.is_empty() => {
                        // CLI 环境模拟：头提示词/system_info 模板来自 extra，变量可被
                        // 调用方（请求头 X-System-Info-* / 请求体 metadata）覆盖。
                        let mut opts = crate::upstream::devin::convert::RequestOptions::from_extra(
                            &upstream.extra,
                        );
                        opts.vars = system_info_vars(&headers, &body_value);
                        match crate::upstream::devin::convert::build_chat_request_ex(
                            outbound.body.as_json().unwrap_or(&body_value),
                            &up_model,
                            tok,
                            &opts,
                        ) {
                            Ok(b) => {
                                devin_ctx = Some(DevinCtx {
                                    token: tok.to_string(),
                                    body: b,
                                })
                            }
                            Err(e) => devin_err = Some(e),
                        }
                    }
                    _ => devin_err = Some("devin 渠道缺少 session token（api_key）".into()),
                }
            }
            // WS 可用性：codex + 非 http 传输 + 未走代理 + base_url 可转 ws(s)。
            let codex_ws_url =
                if is_codex && codex_transport != crate::upstream::codex::Transport::Http {
                    if via_proxy {
                        if codex_transport == crate::upstream::codex::Transport::Ws {
                            tracing::warn!(
                                upstream = %upstream.name,
                                "codex WS 传输暂不支持代理，强制回落 HTTP"
                            );
                        }
                        None
                    } else {
                        crate::upstream::codex_ws::ws_url(&url)
                    }
                } else {
                    None
                };

            let exec_res: Result<ExecOutcome, UpstreamError> = if let Some(e) = devin_err {
                Err(UpstreamError::Connect(format!("devin: {e}")))
            } else if let Some(ctx) = devin_ctx.as_ref() {
                // 超时语义对齐 codex：流式取 gateway.stream_timeout_secs，非流式取 per-upstream
                let base = if upstream.base_url.trim().is_empty() {
                    crate::upstream::devin::DEFAULT_BASE_URL
                } else {
                    upstream.base_url.trim()
                };
                let emu = devin_emu.unwrap_or_default();
                if stream {
                    crate::upstream::devin::execute_stream(
                        &client,
                        base,
                        &ctx.token,
                        ctx.body.clone(),
                        &up_model,
                        stream_timeout_ms,
                        emu,
                    )
                    .await
                    .map(|source| ExecOutcome::Stream {
                        // 读空闲超时与 HTTP 流一致（devin 侧仍带总超时的旧行为，见报告）
                        source: upstream::StreamSource::Bytes(source)
                            .with_idle_timeout(stream_idle_timeout(stream_timeout_ms)),
                        headers: HeaderMap::new(),
                    })
                } else {
                    crate::upstream::devin::execute_nonstream(
                        &client,
                        base,
                        &ctx.token,
                        ctx.body.clone(),
                        &up_model,
                        upstream.timeout_ms,
                        emu,
                    )
                    .await
                    .map(|body| ExecOutcome::Json {
                        body,
                        headers: HeaderMap::new(),
                    })
                }
            } else if let Some(e) = codex_err {
                Err(UpstreamError::Connect(format!("codex oauth: {e}")))
            } else if let (Some(ctx), Some(ws_url)) = (codex_ctx.as_ref(), codex_ws_url.as_deref())
            {
                match codex_ws_exec(
                    ctx,
                    ws_url,
                    &req_headers,
                    stream,
                    upstream.timeout_ms,
                    stream_timeout_ms,
                )
                .await
                {
                    Ok(outcome) => Ok(outcome),
                    // auto：WS 失败回落 HTTP（同一候选内，不额外计重试）
                    Err(e) if codex_transport == crate::upstream::codex::Transport::Auto => {
                        tracing::warn!(
                            "codex ws 传输失败（transport={}），回落 HTTP：{e}",
                            codex_transport.as_str()
                        );
                        exec_http(
                            &client,
                            &url,
                            ctx.http_headers.clone(),
                            upstream::RequestPayload::Json(&ctx.body),
                            stream,
                            upstream.timeout_ms,
                            stream_timeout_ms,
                            /*codex_aggregate*/ true,
                            quota_sink.as_ref(),
                        )
                        .await
                    }
                    Err(e) => Err(e),
                }
            } else if let Some(ctx) = codex_ctx.as_ref() {
                exec_http(
                    &client,
                    &url,
                    ctx.http_headers.clone(),
                    upstream::RequestPayload::Json(&ctx.body),
                    stream,
                    upstream.timeout_ms,
                    stream_timeout_ms,
                    /*codex_aggregate*/ true,
                    quota_sink.as_ref(),
                )
                .await
            } else {
                exec_http(
                    &client,
                    &url,
                    req_headers.clone(),
                    outbound.body.payload(),
                    stream,
                    upstream.timeout_ms,
                    stream_timeout_ms,
                    /*codex_aggregate*/ false,
                    None,
                )
                .await
            };

            match exec_res {
                Ok(ExecOutcome::Json {
                    body: json,
                    headers: upstream_headers,
                }) => {
                    state.breaker.on_success(&state.db, upstream).await;
                    state.clear_auth_failure(upstream.id);
                    // 成功即更新粘性 pin（仅开启时；pin 只在成功路径写入）
                    if gateway_cfg.sticky_routing {
                        state.sticky.pin(key.id, &model, upstream.id);
                    }
                    let lbl = metrics_labels_up(&key, entry, upstream);
                    // 用上游原始 JSON 提取 usage；转换前后 usage 语义等价，取原始值最准。
                    let usage =
                        crate::upstream::usage::extract_json_usage(outbound.protocol, &json);
                    let outcome = nonstream_success(
                        entry_protocol,
                        outbound.mode,
                        json,
                        &model,
                        &request_id,
                        outbound.req_degraded.as_deref(),
                    );
                    let retry_count = (idx + failed_candidates) as i32;
                    let mut ev = tmpl.clone();
                    ev.upstream_id = Some(upstream.id);
                    // 计价修复：记录上游实际模型名（override_model 生效时），计价按此名匹配价格。
                    ev.upstream_model = (up_model != model).then(|| up_model.clone());
                    ev.protocol_out = outbound.protocol.as_str().to_string();
                    ev.convert_mode = mode_str(outbound.mode).to_string();
                    ev.latency_ms = Some(start.elapsed().as_millis() as i32);
                    ev.retry_count = retry_count;
                    ev.degraded = outcome.degraded;
                    // 上游已消耗的 token 即使响应转换失败也应计入 TPM；流式路径在 finalize 结算。
                    let total = crate::upstream::usage::total_tokens(&usage);
                    if let Some(tpm) = tpm_guard.take() {
                        tpm.settle(total.max(0) as u64);
                    }
                    if outcome.status == 200 {
                        ev.status = 200;
                        ev.prompt_tokens = usage.prompt_tokens;
                        ev.completion_tokens = usage.completion_tokens;
                        ev.cache_write_tokens = usage.cache_write_tokens;
                        ev.cache_read_tokens = usage.cache_read_tokens;
                        ev.usage_raw = Some(serde_json::json!({
                            "params": params_meta.clone(),
                            "usage": usage.raw.clone().unwrap_or(serde_json::Value::Null),
                        }));
                        // 全量 token 口径（含缓存读/写）
                        if total > 0 {
                            state
                                .metrics
                                .gateway_tokens
                                .get_or_create(&lbl)
                                .inc_by(total as u64);
                        }
                        if let Some(payload) = debug_payload(&debug_req, || {
                            serde_json::to_vec(
                                outcome
                                    .final_json
                                    .as_ref()
                                    .unwrap_or(&serde_json::Value::Null),
                            )
                            .unwrap_or_default()
                        }) {
                            ev.debug_payload = Some(payload);
                        }
                        // 幂等登记完成：缓存响应体；失败仅告警不阻断响应
                        if let (Some(rid), Some(fj)) = (idem_rec, outcome.final_json.as_ref()) {
                            if let Err(e) =
                                crate::idempotency::complete(&state.db, rid, 200, fj, None).await
                            {
                                tracing::warn!("幂等键结果写入失败: {e}");
                            }
                        }
                        state.log_sink.log(ev);
                        let mut resp = outcome.response;
                        apply_upstream_response_headers(&mut resp, &upstream_headers);
                        add_ratelimit_headers(&mut resp, rl_status);
                        return record(&state.metrics, &lbl, start, false, resp);
                    } else {
                        // 转换失败（502）：记为失败事件（token 恒 None）。
                        ev.status = outcome.status as i32;
                        ev.error = outcome.error.clone();
                        if let Some(rid) = idem_rec {
                            let _ = crate::idempotency::fail(&state.db, rid).await;
                        }
                        if let Some(payload) = debug_payload(&debug_req, || {
                            serde_json::to_vec(
                                outcome
                                    .final_json
                                    .as_ref()
                                    .unwrap_or(&serde_json::Value::Null),
                            )
                            .unwrap_or_default()
                        }) {
                            ev.debug_payload = Some(payload);
                        }
                        state.log_sink.log(ev);
                        return record(&state.metrics, &lbl, start, true, outcome.response);
                    }
                }
                Ok(ExecOutcome::Stream {
                    source: src,
                    headers: upstream_headers,
                }) => {
                    state.breaker.on_success(&state.db, upstream).await;
                    state.clear_auth_failure(upstream.id);
                    // 成功即更新粘性 pin（仅开启时；pin 只在成功路径写入）
                    if gateway_cfg.sticky_routing {
                        state.sticky.pin(key.id, &model, upstream.id);
                    }
                    let lbl = metrics_labels_up(&key, entry, upstream);
                    let sbody = if matches!(outbound.mode, Mode::Convert(_)) {
                        Body::from_stream(upstream::sse_convert_stream(
                            src,
                            outbound.protocol,
                            entry_protocol,
                            model.clone(),
                        ))
                    } else {
                        Body::from_stream(upstream::sse_passthrough_stream(src, model.clone()))
                    };
                    let mut ev = tmpl.clone();
                    ev.upstream_id = Some(upstream.id);
                    // 计价修复：记录上游实际模型名（override_model 生效时），计价按此名匹配价格。
                    ev.upstream_model = (up_model != model).then(|| up_model.clone());
                    ev.protocol_out = outbound.protocol.as_str().to_string();
                    ev.convert_mode = mode_str(outbound.mode).to_string();
                    // 请求侧降级已知（修复后随 Outbound 传出）；流内帧级降级
                    // 仍无法在此捕获，但请求侧已能正确记账与透传响应头。
                    ev.degraded = outbound.req_degraded.is_some();
                    let collect = Arc::new(Mutex::new(StreamCollect::new(
                        entry_protocol,
                        debug_req.is_some(),
                    )));
                    let retry_count = (idx + failed_candidates) as i32;
                    let teed = tee_log_stream(
                        sbody,
                        state.clone(),
                        ev,
                        collect,
                        start,
                        entry_protocol,
                        lbl.clone(),
                        params_meta.clone(),
                        debug_req.clone(),
                        retry_count,
                        tpm_guard.take(),
                    );
                    let mut resp = stream_rsp(&request_id, teed, outbound.req_degraded.as_deref());
                    apply_upstream_response_headers(&mut resp, &upstream_headers);
                    add_ratelimit_headers(&mut resp, rl_status);
                    return record(&state.metrics, &lbl, start, false, resp);
                }
                Err(e) => {
                    note_auth_failure(&state, upstream, &e);
                    let retryable = e.retryable(&route.retry_status_codes);
                    if breaker_counts_failure(&e) {
                        state
                            .breaker
                            .on_failure(&state.db, upstream, state.auto_disable_active(upstream))
                            .await;
                    }
                    // 客户端成因的 4xx（400/404/422 等）：同一 body 换候选必然同样失败
                    // 且每个候选都可能计费——不故障转移，直接返回当前错误。
                    let no_failover = e.client_causal();
                    last_upstream = Some(upstream.name.clone());
                    last_upstream_id = Some(upstream.id);
                    last_upstream_model = (up_model != model).then(|| up_model.clone());
                    last_degraded = outbound.req_degraded.is_some();
                    // 失败调试：入口请求 + 实际发往上游的（转换后）请求体 + 上游错误原文
                    {
                        let resp_val = match &e {
                            UpstreamError::Status(s, body) => serde_json::json!({
                                "status": s,
                                "body": serde_json::from_str::<serde_json::Value>(body)
                                    .unwrap_or_else(|_| serde_json::Value::String(body.clone())),
                            }),
                            other => serde_json::json!({ "error": other.to_string() }),
                        };
                        last_debug = debug_fail_payload(
                            &debug_req,
                            outbound.body.as_json(),
                            outbound.body.raw_bytes(),
                            resp_val,
                        );
                    }
                    last_err = Some(Fail::Upstream(e));
                    let can_retry = retryable
                        && !lock
                        && idx < retry_limit
                        && state.cred_guard.blocking(&upstream.id).is_none()
                        && state
                            .breaker
                            .allow(upstream, state.auto_disable_active(upstream));
                    if can_retry {
                        // 指数退避 100ms×2^n（n = 已尝试次数）
                        let backoff_ms = 100u64.saturating_mul(1u64 << idx.min(5)).min(5_000);
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                        idx += 1;
                        continue;
                    }
                    failed_candidates += 1;
                    last_idx = idx;
                    if lock || no_failover {
                        break 'outer;
                    }
                    break; // 转移到下一候选
                }
            }
        }
    }

    // 全部候选失败
    let lbl = metrics_labels(&key, entry, last_upstream.as_deref().unwrap_or(""));
    let (status, msg, jbody) = match &last_err {
        Some(f) => {
            let (s, body) = entry_error(entry_protocol, f);
            (s, fail_message(f), body)
        }
        None => (
            502,
            "无可用上游".to_string(),
            error_from_ir(
                entry_protocol,
                &IrError {
                    status: 502,
                    message: "无可用上游".into(),
                    ..Default::default()
                },
            ),
        ),
    };
    // 失败终点：protocol_out 已知则填，convert_mode 已决策则填，否则兜底（log_fail 内完成）。
    // retry_count = 末候选内重试次数 last_idx + 之前彻底失败的候选数（failed_candidates 包含末候选，故减 1）。
    let mut ev = tmpl.clone();
    ev.protocol_out = last_protocol_out.unwrap_or_else(|| entry_protocol.as_str().to_string());
    ev.convert_mode = last_convert_mode.unwrap_or_else(|| "none".into());
    // 失败终点回填实际尝试的上游与请求侧降级标记（此前恒 NULL/false，日志无法定位上游）
    ev.upstream_id = last_upstream_id;
    ev.upstream_model = last_upstream_model;
    ev.degraded = last_degraded;
    ev.debug_payload = last_debug;
    let retry_count = (last_idx + failed_candidates.saturating_sub(1)) as i32;
    log_fail(&state, &ev, start, status, &msg, retry_count);
    if let Some(rid) = idem_rec {
        let _ = crate::idempotency::fail(&state.db, rid).await;
    }
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    let resp = json_rsp(code, &request_id, None, jbody);
    record(&state.metrics, &lbl, start, true, resp)
}

// ---------------------------------------------------------------------------
// 入口 handlers（薄封装）
// ---------------------------------------------------------------------------

async fn openai_chat(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    run_gateway(state, Entry::OpenaiChat, headers, body, None).await
}

async fn openai_responses(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    run_gateway(state, Entry::OpenaiResponses, headers, body, None).await
}

async fn anthropic(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    run_gateway(state, Entry::Anthropic, headers, body, None).await
}

async fn gemini(
    State(state): State<Arc<AppState>>,
    Path(action): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    run_gateway(state, Entry::Gemini, headers, body, Some(action)).await
}

// ---------------------------------------------------------------------------
// Responses 服务端 compact（Codex 上下文压缩）：直接转发，不走 IR 转换
// ---------------------------------------------------------------------------

/// 候选上游是否能服务 compact：codex 渠道（chatgpt 后端原生支持）
/// 或声明支持 openai_responses 协议的上游（按 /responses/compact 透传）。
///
/// devin 渠道虽然对外声明 openai_responses，但其上游是 Connect 协议（无 compact 端点），
/// 必须排除，否则会白白浪费一次候选（请求必然失败）。
fn compact_capable(up: &UpstreamRow) -> bool {
    if up.kind == "devin" {
        return false;
    }
    up.kind == "codex" || up.protocol_list().contains(&Protocol::OpenaiResponses)
}

/// POST /v1/responses/compact（兼收单数拼写 /v1/response/compact）：
/// Codex 服务端上下文压缩端点的直接转发通道。
///
/// 与 run_gateway 的差异：
/// - 不解析/转换协议：body 原样转发（仅模型名按 override_model 改写 + 用户 overrides），
///   候选限「codex 渠道或支持 openai_responses 的上游」；
/// - compact 无 max_tokens 语义，跳过 tpm_precheck；不支持幂等键；
/// - codex 渠道仅 HTTP 传输（compact 无 WS 形态），指纹头照旧注入，
///   body 只补 client_metadata（不强制 stream/store/instructions）；
/// - 响应按客户端 stream 标志透传：SSE 走 tee 记账，JSON 原样回写模型名；
/// - 上游 404（端点不支持）属候选级问题 → 故障转移到下一候选；其余 4xx 按
///   客户端成因不转移，原样回错，由客户端（Codex CLI）自行回落本地压缩。
async fn openai_responses_compact(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let request_id = Uuid::new_v4().to_string();
    let start = Instant::now();
    let entry_protocol = Protocol::OpenaiResponses;
    let entry = Entry::OpenaiResponses;

    // 1. Key 鉴权
    let key = match authenticate_gateway_key(&state, &headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let snap = state.cache.snapshot();
    let debug_active = key.debug_active();

    // 2. 记账事件模板（protocol_in 独立取值，便于区分普通 responses 调用）
    let mut tmpl = LogEvent {
        request_id: request_id.clone(),
        ts: chrono::Utc::now(),
        key_id: Some(key.id),
        model: String::new(),
        requested_model: None,
        upstream_model: None,
        upstream_id: None,
        protocol_in: "openai_responses_compact".to_string(),
        protocol_out: entry_protocol.as_str().to_string(),
        convert_mode: "none".into(),
        stream: false,
        status: 0,
        error: None,
        prompt_tokens: None,
        completion_tokens: None,
        cache_write_tokens: None,
        cache_read_tokens: None,
        latency_ms: None,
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
        images: None,
        image_size: None,
        video_seconds: None,
        video_resolution: None,
        video_task_type: None,
        request_headers: crate::logging::headers::summarize_request_headers(&headers),
    };

    let hot = state.hot.load_full();
    let gateway_cfg = &hot.gateway;
    let default_proxy_id = hot.proxy.default_proxy_id.as_str();

    // 3. body 解析 + 模型提取
    let body_value: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            log_fail(&state, &tmpl, start, 400, "请求体不是合法 JSON", 0);
            return record_fail(
                &state,
                &key,
                entry,
                start,
                error_resp(entry_protocol, &request_id, 400, "请求体不是合法 JSON"),
            );
        }
    };
    let model = match body_value["model"].as_str() {
        Some(m) if !m.is_empty() => m.to_string(),
        _ => {
            log_fail(&state, &tmpl, start, 400, "model 缺失", 0);
            return record_fail(
                &state,
                &key,
                entry,
                start,
                error_resp(entry_protocol, &request_id, 400, "model 缺失"),
            );
        }
    };
    let (model, requested) = resolve_alias(&snap, &model);
    tmpl.requested_model = requested;
    tmpl.model = model.clone();
    let stream = body_value["stream"].as_bool().unwrap_or(false);
    tmpl.stream = stream;
    let params_meta = crate::upstream::usage::request_params_meta(entry_protocol, &body_value);
    tmpl.usage_raw = Some(serde_json::json!({ "params": params_meta.clone() }));
    let debug_req: Option<(serde_json::Value, bool)> = if debug_active {
        Some(crate::logging::redact::redact_and_truncate(
            &body,
            crate::logging::DEBUG_MAX_BYTES,
        ))
    } else {
        None
    };

    // 4. 模型白名单
    if !key.model_allowed(&model) {
        log_fail(&state, &tmpl, start, 403, "禁止访问", 0);
        return record_fail(
            &state,
            &key,
            entry,
            start,
            error_resp(entry_protocol, &request_id, 403, "禁止访问"),
        );
    }

    // 5. 限流 + TPM + 配额（compact 无 max_tokens 语义，按窗口已用量预检）
    if let Err(e) = state
        .limiter
        .check_rpm(&key, gateway_cfg.default_rate_limit_rpm)
    {
        let msg = e.to_string();
        log_fail(&state, &tmpl, start, e.status().as_u16(), &msg, 0);
        let mut resp = error_resp(entry_protocol, &request_id, e.status().as_u16(), &msg);
        if e.status().as_u16() == 429 {
            resp.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        }
        return record_fail(&state, &key, entry, start, resp);
    }
    // compact 没有 max_tokens 语义：仍按窗口已有 TPM 用量拦截，完成后按实际 usage 回填。
    let mut tpm_guard = match state.limiter.check_tpm(&key, None) {
        Ok(g) => g,
        Err(e) => {
            let msg = e.to_string();
            log_fail(&state, &tmpl, start, e.status().as_u16(), &msg, 0);
            let mut resp = error_resp(entry_protocol, &request_id, e.status().as_u16(), &msg);
            if e.status().as_u16() == 429 {
                resp.headers_mut()
                    .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            }
            return record_fail(&state, &key, entry, start, resp);
        }
    };
    let rl_status = state
        .limiter
        .rpm_status(&key, gateway_cfg.default_rate_limit_rpm);
    {
        let exceeded = match limit::check_quota_cached(
            &state.quota_cache,
            &state.db,
            &key,
            gateway_cfg.quota_check_cache_secs,
            &gateway_cfg.billing_timezone,
            &gateway_cfg.quota_exceed_action,
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                log_fail(&state, &tmpl, start, 503, &format!("配额检查失败: {e}"), 0);
                return record_fail(
                    &state,
                    &key,
                    entry,
                    start,
                    error_resp(entry_protocol, &request_id, 503, "配额检查失败，请稍后重试"),
                );
            }
        };
        if exceeded {
            log_fail(&state, &tmpl, start, 429, "请求过于频繁，请稍后再试", 0);
            return record_fail(
                &state,
                &key,
                entry,
                start,
                error_resp(entry_protocol, &request_id, 429, "请求过于频繁，请稍后再试"),
            );
        }
    }

    // 6. 路由决策：候选限 compact_capable
    let matched = routing::match_routes_indexed(&model, &snap.route_index);
    if matched.is_empty() {
        let lbl = metrics_labels(&key, entry, "");
        log_fail(&state, &tmpl, start, 404, "模型未配置路由", 0);
        return record(
            &state.metrics,
            &lbl,
            start,
            true,
            error_resp(entry_protocol, &request_id, 404, "模型未配置路由"),
        );
    }
    let req_caps = required_caps(&body_value, stream);
    let mut filtered: Vec<String> = Vec::new();
    let mut candidates: Vec<Candidate> = Vec::new();
    for route in matched {
        if let Some(up) = snap.upstreams.get(&route.upstream_id).cloned() {
            if !compact_capable(&up) {
                filtered.push(format!("{} 不支持 compact", up.name));
                continue;
            }
            let missing = up.capabilities().missing(req_caps);
            if !missing.is_empty() {
                filtered.push(format!("{} 缺 {}", up.name, missing.join("/")));
                continue;
            }
            // 凭证失效隔离（token 失效四项之②）：冷却期内跳过该候选
            if let Some(f) = state.cred_guard.blocking(&up.id) {
                filtered.push(format!("{} 凭证失效（{}）", up.name, f.code));
                continue;
            }
            if up.enabled && state.breaker.allow(&up, state.auto_disable_active(&up)) {
                candidates.push(Candidate {
                    route,
                    upstream: up,
                });
            }
        }
    }
    if candidates.is_empty() {
        let msg = if filtered.is_empty() {
            "无可用上游".to_string()
        } else {
            format!("无可用上游（{}）", filtered.join("；"))
        };
        let lbl = metrics_labels(&key, entry, "");
        log_fail(&state, &tmpl, start, 503, &msg, 0);
        return record(
            &state.metrics,
            &lbl,
            start,
            true,
            error_resp(entry_protocol, &request_id, 503, &msg),
        );
    }
    // 排序 + 粘性（复用主链路结构；compact 恒透传，mode 固定 Passthrough）
    let mut attempts: Vec<Attempt> = order_candidates(candidates)
        .into_iter()
        .map(|c| Attempt {
            candidate: c,
            mode: Mode::Passthrough,
        })
        .collect();
    if gateway_cfg.sticky_routing {
        if let Some(pin) = state.sticky.get(key.id, &model) {
            reorder_pinned_first(&mut attempts, pin);
        }
    }

    // 7. 候选循环：直接转发
    let mut last_err: Option<Fail> = None;
    let mut last_upstream: Option<String> = None;
    let mut last_upstream_id: Option<Uuid> = None;
    let mut last_upstream_model: Option<String> = None;
    let mut last_debug: Option<serde_json::Value> = None;
    let mut failed_candidates: u32 = 0;
    let mut last_idx: u32 = 0;
    'outer: for attempt in &attempts {
        let route = &attempt.candidate.route;
        let upstream = &attempt.candidate.upstream;
        let up_model: String = route
            .override_model
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| model.clone());
        let overrides = upstream.overrides();

        // 直接转发：仅模型名改写 + 用户 body 覆盖
        let mut out_body = body_value.clone();
        upstream::rewrite_body(&mut out_body, Some(&up_model), overrides);
        let url = format!(
            "{}/responses/compact",
            upstream.base_url_for(entry_protocol).trim_end_matches('/')
        );
        let mut req_headers = reqwest::header::HeaderMap::new();
        req_headers.insert(
            reqwest::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        req_headers.insert(
            reqwest::header::ACCEPT,
            if stream {
                HeaderValue::from_static("text/event-stream")
            } else {
                HeaderValue::from_static("application/json")
            },
        );
        let anthropic_ver = upstream
            .anthropic_version(&hot.gateway.anthropic_version)
            .to_string();
        upstream::apply_auth(
            &mut req_headers,
            entry_protocol,
            upstream.api_key_plain.as_deref(),
            Some(&anthropic_ver),
        );
        upstream::apply_client_feature_headers(
            &mut req_headers,
            &headers,
            entry_protocol,
            upstream.forward_anthropic_beta(),
            upstream.forward_openai_beta(),
        );
        upstream::apply_header_overrides(&mut req_headers, overrides);

        // Codex 渠道：OAuth token + 指纹头；body 只补 client_metadata（不整形）。
        // token 刷新失败 → 连接类错误走统一熔断/故障转移。
        let mut codex_err: Option<String> = None;
        if upstream.kind == "codex" {
            let sim = crate::upstream::codex::sim_config(&upstream.extra);
            match crate::upstream::codex::ensure_token(&state, upstream).await {
                Ok((tok, acct)) => {
                    let ident = crate::upstream::codex::Identity::resolve(
                        Some(&out_body),
                        upstream.id,
                        &format!("{}:{}", key.id, up_model),
                        key.created_at.timestamp_millis(),
                        &sim,
                    );
                    crate::upstream::codex::apply_headers(
                        &mut req_headers,
                        &tok,
                        &acct,
                        &sim,
                        &ident,
                    );
                    out_body =
                        crate::upstream::codex::prepare_compact_body(&out_body, &ident, &sim);
                }
                Err(e) => codex_err = Some(e),
            }
        }

        let (client, _via_proxy) = {
            let mut lists: Vec<&[String]> = vec![hot.proxy.no_proxy.as_slice()];
            let eff_proxy_id = if upstream.use_proxy {
                upstream
                    .proxy_id
                    .or_else(|| uuid::Uuid::parse_str(default_proxy_id).ok())
            } else {
                None
            };
            if let Some(pid) = eff_proxy_id {
                if let Some(p) = snap.proxies.get(&pid) {
                    lists.push(p.no_proxy.as_slice());
                }
            }
            if upstream.use_proxy && upstream::no_proxy_match(&lists, &url) {
                (state.client_pools.direct_client(), false)
            } else {
                (
                    state
                        .client_pools
                        .client_for(upstream, &snap, default_proxy_id),
                    upstream.use_proxy,
                )
            }
        };
        // 客户端构建失败（TLS/代理异常）：记账后 500 早退，不让请求 panic
        let client = match client {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("上游客户端构建失败: {e}");
                log_fail(&state, &tmpl, start, 500, &msg, 0);
                return record_fail(
                    &state,
                    &key,
                    entry,
                    start,
                    error_resp(entry_protocol, &request_id, 500, "上游客户端构建失败"),
                );
            }
        };

        let lock = route.lock_upstream;
        let retry_limit = if lock { 0 } else { route.retries.max(0) as u32 };
        let stream_timeout_ms: i32 = {
            let secs = hot.gateway.stream_timeout_secs;
            if secs == 0 {
                0
            } else {
                (secs.saturating_mul(1000)).min(i32::MAX as u64) as i32
            }
        };
        // codex 额度头抓取（compact 直连路径同样回带 x-codex-*）
        let quota_sink = (upstream.kind == "codex").then(|| QuotaSink {
            state: &state,
            upstream_id: upstream.id,
        });
        let mut idx: u32 = 0;
        loop {
            let exec_res: Result<ExecOutcome, UpstreamError> = if let Some(e) = &codex_err {
                Err(UpstreamError::Connect(format!("codex oauth: {e}")))
            } else {
                exec_http(
                    &client,
                    &url,
                    req_headers.clone(),
                    upstream::RequestPayload::Json(&out_body),
                    stream,
                    upstream.timeout_ms,
                    stream_timeout_ms,
                    /*codex_aggregate*/ false,
                    quota_sink.as_ref(),
                )
                .await
            };

            match exec_res {
                Ok(ExecOutcome::Json {
                    body: json,
                    headers: upstream_headers,
                }) => {
                    state.breaker.on_success(&state.db, upstream).await;
                    state.clear_auth_failure(upstream.id);
                    if gateway_cfg.sticky_routing {
                        state.sticky.pin(key.id, &model, upstream.id);
                    }
                    let lbl = metrics_labels_up(&key, entry, upstream);
                    let usage = crate::upstream::usage::extract_json_usage(entry_protocol, &json);
                    // 回写网关模型名（与主链路透传一致）
                    let mut out = json;
                    if let Some(obj) = out.as_object_mut() {
                        if obj.contains_key("model") {
                            obj.insert("model".into(), serde_json::Value::String(model.clone()));
                        }
                    }
                    let mut ev = tmpl.clone();
                    ev.upstream_id = Some(upstream.id);
                    ev.upstream_model = (up_model != model).then(|| up_model.clone());
                    ev.latency_ms = Some(start.elapsed().as_millis() as i32);
                    ev.retry_count = (idx + failed_candidates) as i32;
                    ev.status = 200;
                    ev.prompt_tokens = usage.prompt_tokens;
                    ev.completion_tokens = usage.completion_tokens;
                    ev.cache_write_tokens = usage.cache_write_tokens;
                    ev.cache_read_tokens = usage.cache_read_tokens;
                    ev.usage_raw = Some(serde_json::json!({
                        "params": params_meta.clone(),
                        "usage": usage.raw.clone().unwrap_or(serde_json::Value::Null),
                    }));
                    // 全量 token 口径（含缓存读/写）
                    let total = crate::upstream::usage::total_tokens(&usage);
                    if let Some(tpm) = tpm_guard.take() {
                        tpm.settle(total.max(0) as u64);
                    }
                    if total > 0 {
                        state
                            .metrics
                            .gateway_tokens
                            .get_or_create(&lbl)
                            .inc_by(total as u64);
                    }
                    if let Some(payload) =
                        debug_payload(&debug_req, || serde_json::to_vec(&out).unwrap_or_default())
                    {
                        ev.debug_payload = Some(payload);
                    }
                    state.log_sink.log(ev);
                    let mut resp = json_rsp(StatusCode::OK, &request_id, None, out);
                    apply_upstream_response_headers(&mut resp, &upstream_headers);
                    add_ratelimit_headers(&mut resp, rl_status);
                    return record(&state.metrics, &lbl, start, false, resp);
                }
                Ok(ExecOutcome::Stream {
                    source: src,
                    headers: upstream_headers,
                }) => {
                    state.breaker.on_success(&state.db, upstream).await;
                    state.clear_auth_failure(upstream.id);
                    if gateway_cfg.sticky_routing {
                        state.sticky.pin(key.id, &model, upstream.id);
                    }
                    let lbl = metrics_labels_up(&key, entry, upstream);
                    let sbody =
                        Body::from_stream(upstream::sse_passthrough_stream(src, model.clone()));
                    let mut ev = tmpl.clone();
                    ev.upstream_id = Some(upstream.id);
                    ev.upstream_model = (up_model != model).then(|| up_model.clone());
                    let collect = Arc::new(Mutex::new(StreamCollect::new(
                        entry_protocol,
                        debug_req.is_some(),
                    )));
                    let retry_count = (idx + failed_candidates) as i32;
                    let teed = tee_log_stream(
                        sbody,
                        state.clone(),
                        ev,
                        collect,
                        start,
                        entry_protocol,
                        lbl.clone(),
                        params_meta.clone(),
                        debug_req.clone(),
                        retry_count,
                        tpm_guard.take(),
                    );
                    let mut resp = stream_rsp(&request_id, teed, None);
                    apply_upstream_response_headers(&mut resp, &upstream_headers);
                    add_ratelimit_headers(&mut resp, rl_status);
                    return record(&state.metrics, &lbl, start, false, resp);
                }
                Err(e) => {
                    note_auth_failure(&state, upstream, &e);
                    let retryable = e.retryable(&route.retry_status_codes);
                    if breaker_counts_failure(&e) {
                        state
                            .breaker
                            .on_failure(&state.db, upstream, state.auto_disable_active(upstream))
                            .await;
                    }
                    // compact 特判：404 = 端点不支持，属候选级问题 → 故障转移；
                    // 其余客户端成因 4xx 不转移（同 body 换候选必然同样失败）。
                    let no_failover =
                        e.client_causal() && !matches!(e, UpstreamError::Status(404, _));
                    last_upstream = Some(upstream.name.clone());
                    last_upstream_id = Some(upstream.id);
                    last_upstream_model = (up_model != model).then(|| up_model.clone());
                    {
                        let resp_val = match &e {
                            UpstreamError::Status(s, body) => serde_json::json!({
                                "status": s,
                                "body": serde_json::from_str::<serde_json::Value>(body)
                                    .unwrap_or_else(|_| serde_json::Value::String(body.clone())),
                            }),
                            other => serde_json::json!({ "error": other.to_string() }),
                        };
                        last_debug =
                            debug_fail_payload(&debug_req, Some(&out_body), None, resp_val);
                    }
                    last_err = Some(Fail::Upstream(e));
                    let can_retry = retryable
                        && !lock
                        && idx < retry_limit
                        && state.cred_guard.blocking(&upstream.id).is_none()
                        && state
                            .breaker
                            .allow(upstream, state.auto_disable_active(upstream));
                    if can_retry {
                        let backoff_ms = 100u64.saturating_mul(1u64 << idx.min(5)).min(5_000);
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                        idx += 1;
                        continue;
                    }
                    failed_candidates += 1;
                    last_idx = idx;
                    if lock || no_failover {
                        break 'outer;
                    }
                    break;
                }
            }
        }
    }

    // 全部候选失败
    let lbl = metrics_labels(&key, entry, last_upstream.as_deref().unwrap_or(""));
    let (status, msg, jbody) = match &last_err {
        Some(f) => {
            let (s, body) = entry_error(entry_protocol, f);
            (s, fail_message(f), body)
        }
        None => (
            502,
            "无可用上游".to_string(),
            error_from_ir(
                entry_protocol,
                &IrError {
                    status: 502,
                    message: "无可用上游".into(),
                    ..Default::default()
                },
            ),
        ),
    };
    let mut ev = tmpl.clone();
    ev.upstream_id = last_upstream_id;
    ev.upstream_model = last_upstream_model;
    ev.debug_payload = last_debug;
    let retry_count = (last_idx + failed_candidates.saturating_sub(1)) as i32;
    log_fail(&state, &ev, start, status, &msg, retry_count);
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    let resp = json_rsp(code, &request_id, None, jbody);
    record(&state.metrics, &lbl, start, true, resp)
}

// ---------------------------------------------------------------------------
// 图片通道（-media）：图片生成 + 视频占位 + 图片任务查询转发
// ---------------------------------------------------------------------------

/// 图片 API 形状 → 上游协议名（用于 protocol_out / 日志）。
fn image_api_name(api: ImageApi) -> &'static str {
    match api {
        ImageApi::Openai => "images_openai",
        ImageApi::Gemini => "images_gemini",
        ImageApi::DashscopeSync => "images_dashscope_sync",
        ImageApi::DashscopeAsync => "images_dashscope_async",
    }
}

/// 图片请求的指标标签：protocol 维度用 "openai_image"（无 token 语义，不打 gateway_tokens）。
fn image_metrics_labels(key: &ApiKeyRow, upstream: &str) -> RequestLabels {
    RequestLabels {
        key_prefix: key.prefix_shared(),
        upstream: if upstream.is_empty() {
            empty_label()
        } else {
            std::sync::Arc::from(upstream)
        },
        protocol: Cow::Borrowed("openai_image"),
    }
}

fn image_metrics_labels_up(key: &ApiKeyRow, upstream: &UpstreamRow) -> RequestLabels {
    RequestLabels {
        key_prefix: key.prefix_shared(),
        upstream: upstream.name_shared(),
        protocol: Cow::Borrowed("openai_image"),
    }
}

/// `/v1/upstream/{name}` 查询参数：Gemini 没有 body.model，需从 query 指模型。
#[derive(Debug, Default, Deserialize)]
struct UpstreamPassthroughQuery {
    model: Option<String>,
    stream: Option<bool>,
    /// 可选显式协议（openai_chat/openai_responses/anthropic/gemini）；
    /// 省略时按 body 结构推断，给无 anthropic-version 头的 Anthropic 调用留逃生口。
    protocol: Option<String>,
}

/// 从请求体推断直连上游协议。按结构判断，避免要求调用方额外传协议头：
/// - `contents` / `generationConfig` → Gemini
/// - `input` / `instructions` → Responses
/// - 顶层 `system` 或 `anthropic-version` 头 → Anthropic
/// - 其余按 OpenAI Chat
fn infer_passthrough_protocol(body: &serde_json::Value, headers: &HeaderMap) -> Protocol {
    if body.get("contents").is_some() || body.get("generationConfig").is_some() {
        Protocol::Gemini
    } else if body.get("input").is_some() || body.get("instructions").is_some() {
        Protocol::OpenaiResponses
    } else if body.get("system").is_some()
        || body.get("thinking").is_some()
        || body.get("stop_sequences").is_some()
        || headers.contains_key("anthropic-version")
        || body
            .get("messages")
            .and_then(|v| v.as_array())
            .is_some_and(|msgs| {
                msgs.iter().any(|m| {
                    m.get("content")
                        .and_then(|v| v.as_array())
                        .is_some_and(|parts| {
                            parts.iter().any(|p| {
                                matches!(
                                    p.get("type").and_then(|t| t.as_str()),
                                    Some("tool_use")
                                        | Some("tool_result")
                                        | Some("thinking")
                                        | Some("redacted_thinking")
                                )
                            })
                        })
                })
            })
    {
        Protocol::Anthropic
    } else {
        Protocol::OpenaiChat
    }
}

/// Key 是否被授权直连某上游：开关必须打开，且名单必须显式包含该名字。
fn passthrough_allowed(key: &ApiKeyRow, name: &str) -> bool {
    key.allow_upstream_passthrough
        && key
            .passthrough_upstreams
            .as_ref()
            .is_some_and(|list| list.iter().any(|n| n == name))
}

fn entry_for_protocol(p: Protocol) -> Entry {
    match p {
        Protocol::OpenaiChat => Entry::OpenaiChat,
        Protocol::OpenaiResponses => Entry::OpenaiResponses,
        Protocol::Anthropic => Entry::Anthropic,
        Protocol::Gemini => Entry::Gemini,
    }
}

/// POST /v1/upstream/{name}：按 Key 名单直连指定上游。
///
/// - 不做 model_routes 匹配/逐候选故障转移；`model` 原样发往上游；
/// - 协议由 body 结构推断（有歧义时可用 `?protocol=` 显式指定；Gemini 可用 `?model=` 指定路径模型），并要求上游声明支持；
/// - 仍执行 Key 的模型白名单、RPM/TPM、配额、熔断/凭证失效隔离、日志与指标记账；
/// - codex/devin 渠道有专用 OAuth/Connect 形态，不走此通用 JSON 直连入口。
async fn upstream_passthrough(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Query(query): Query<UpstreamPassthroughQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let request_id = Uuid::new_v4().to_string();
    let start = Instant::now();
    let key = match authenticate_gateway_key(&state, &headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let name = name.trim().to_string();
    if !passthrough_allowed(&key, &name) {
        return error_resp(
            Protocol::OpenaiChat,
            &request_id,
            403,
            "该 Key 未授权直连此上游",
        );
    }
    let snap = state.cache.snapshot();
    let Some(upstream_id) = snap.upstream_ids.get(&name).copied() else {
        return error_resp(Protocol::OpenaiChat, &request_id, 404, "上游不存在");
    };
    let Some(upstream) = snap.upstreams.get(&upstream_id).cloned() else {
        return error_resp(Protocol::OpenaiChat, &request_id, 404, "上游不存在");
    };

    // 先解析 body 才能推断协议与模型；解析失败也按 OpenAI 形状返回。
    let body_value: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return error_resp(
                Protocol::OpenaiChat,
                &request_id,
                400,
                "请求体不是合法 JSON",
            )
        }
    };
    let protocol = match query
        .protocol
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => match raw.parse::<Protocol>() {
            Ok(p) => p,
            Err(e) => return error_resp(Protocol::OpenaiChat, &request_id, 400, &e),
        },
        None => infer_passthrough_protocol(&body_value, &headers),
    };
    let model = body_value
        .get("model")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            query
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });
    let Some(model) = model else {
        return error_resp(
            protocol,
            &request_id,
            400,
            "直连请求缺少 model（Gemini 可用 ?model= 指定）",
        );
    };
    let (model, requested_model) = resolve_alias(&snap, &model);
    let stream = query
        .stream
        .or_else(|| body_value.get("stream").and_then(|v| v.as_bool()))
        .unwrap_or(false);

    let params_meta = crate::upstream::usage::request_params_meta(protocol, &body_value);
    let mut tmpl = LogEvent {
        request_id: request_id.clone(),
        ts: chrono::Utc::now(),
        key_id: Some(key.id),
        model: model.clone(),
        requested_model: requested_model.clone(),
        upstream_model: None,
        upstream_id: Some(upstream.id),
        protocol_in: protocol.as_str().to_string(),
        protocol_out: protocol.as_str().to_string(),
        convert_mode: "passthrough".into(),
        stream,
        status: 0,
        error: None,
        prompt_tokens: None,
        completion_tokens: None,
        cache_write_tokens: None,
        cache_read_tokens: None,
        latency_ms: None,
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
        images: None,
        image_size: None,
        video_seconds: None,
        video_resolution: None,
        video_task_type: None,
        request_headers: crate::logging::headers::summarize_request_headers(&headers),
    };
    tmpl.usage_raw = Some(serde_json::json!({ "params": params_meta.clone() }));
    let debug_req = if key.debug_active() {
        Some(crate::logging::redact::redact_and_truncate(
            &body,
            crate::logging::DEBUG_MAX_BYTES,
        ))
    } else {
        None
    };

    if !upstream.enabled {
        log_fail(&state, &tmpl, start, 503, "上游已禁用", 0);
        return record_fail_protocol(
            &state,
            &key,
            protocol,
            start,
            error_resp(protocol, &request_id, 503, "上游已禁用"),
        );
    }
    if let Some(f) = state.cred_guard.blocking(&upstream.id) {
        let msg = format!("上游凭证失效（{}）", f.code);
        log_fail(&state, &tmpl, start, 503, &msg, 0);
        return record_fail_protocol(
            &state,
            &key,
            protocol,
            start,
            error_resp(protocol, &request_id, 503, &msg),
        );
    }
    if !state
        .breaker
        .allow(&upstream, state.auto_disable_active(&upstream))
    {
        log_fail(&state, &tmpl, start, 503, "上游熔断中", 0);
        return record_fail_protocol(
            &state,
            &key,
            protocol,
            start,
            error_resp(protocol, &request_id, 503, "上游熔断中，请稍后重试"),
        );
    }
    if !upstream
        .protocols
        .iter()
        .any(|p| p.eq_ignore_ascii_case(protocol.as_str()))
    {
        let msg = format!("上游 {} 未声明支持 {}", upstream.name, protocol.as_str());
        log_fail(&state, &tmpl, start, 400, &msg, 0);
        return record_fail_protocol(
            &state,
            &key,
            protocol,
            start,
            error_resp(protocol, &request_id, 400, &msg),
        );
    }
    if matches!(upstream.kind.as_str(), "codex" | "devin") {
        log_fail(
            &state,
            &tmpl,
            start,
            400,
            "codex/devin 渠道有专用 OAuth/Connect 形态，不支持通用直连",
            0,
        );
        return record_fail_protocol(
            &state,
            &key,
            protocol,
            start,
            error_resp(
                protocol,
                &request_id,
                400,
                "该上游类型不支持通用直连（codex/devin 请使用标准入口）",
            ),
        );
    }
    if !key.model_allowed(&model) {
        log_fail(&state, &tmpl, start, 403, "禁止访问", 0);
        return record_fail_protocol(
            &state,
            &key,
            protocol,
            start,
            error_resp(protocol, &request_id, 403, "禁止访问"),
        );
    }

    let hot = state.hot.load_full();
    let gateway_cfg = &hot.gateway;
    if let Err(e) = state
        .limiter
        .check_rpm(&key, gateway_cfg.default_rate_limit_rpm)
    {
        let msg = e.to_string();
        log_fail(&state, &tmpl, start, e.status().as_u16(), &msg, 0);
        let mut resp = error_resp(protocol, &request_id, e.status().as_u16(), &msg);
        if e.status().as_u16() == 429 {
            resp.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        }
        return record_fail_protocol(&state, &key, protocol, start, resp);
    }
    let mut tpm_guard = match state
        .limiter
        .check_tpm(&key, extract_max_tokens(protocol, &body_value))
    {
        Ok(g) => g,
        Err(e) => {
            let msg = e.to_string();
            log_fail(&state, &tmpl, start, e.status().as_u16(), &msg, 0);
            let mut resp = error_resp(protocol, &request_id, e.status().as_u16(), &msg);
            if e.status().as_u16() == 429 {
                resp.headers_mut()
                    .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            }
            return record_fail_protocol(&state, &key, protocol, start, resp);
        }
    };
    let rl_status = state
        .limiter
        .rpm_status(&key, gateway_cfg.default_rate_limit_rpm);
    {
        let exceeded = match limit::check_quota_cached(
            &state.quota_cache,
            &state.db,
            &key,
            gateway_cfg.quota_check_cache_secs,
            &gateway_cfg.billing_timezone,
            &gateway_cfg.quota_exceed_action,
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                let msg = format!("配额检查失败: {e}");
                log_fail(&state, &tmpl, start, 503, &msg, 0);
                return record_fail_protocol(
                    &state,
                    &key,
                    protocol,
                    start,
                    error_resp(protocol, &request_id, 503, "配额检查失败，请稍后重试"),
                );
            }
        };
        if exceeded {
            log_fail(&state, &tmpl, start, 429, "请求过于频繁，请稍后再试", 0);
            return record_fail_protocol(
                &state,
                &key,
                protocol,
                start,
                error_resp(protocol, &request_id, 429, "请求过于频繁，请稍后再试"),
            );
        }
    }

    // 出站请求体：保留客户端 model，仅应用渠道 body 覆盖与参数整形。
    let overrides = upstream.overrides();
    let mut out_body = body_value.clone();
    // Gemini 的模型在 URL 路径、流式在 query；body 里的网关侧字段不应发给上游。
    if protocol == Protocol::Gemini {
        if let Some(obj) = out_body.as_object_mut() {
            obj.remove("model");
            obj.remove("stream");
        }
    } else if requested_model.is_some() || out_body.get("model").is_none() {
        // 非 Gemini 的 model 在 body；调用方只给 ?model= 时补进请求体，避免上游 400；
        // 命中别名时改写为实际模型（与主链路别名语义一致）。
        if let Some(obj) = out_body.as_object_mut() {
            obj.insert("model".into(), serde_json::Value::String(model.clone()));
        }
    }
    let mut req_degraded = None;
    if protocol == Protocol::Anthropic {
        let mut ctx = ConvCtx::new();
        upstream::params::fold_anthropic_message_systems(
            &mut out_body,
            upstream.param_style(),
            &model,
            &mut ctx,
        );
        req_degraded = ctx.degraded_header();
    }
    upstream::rewrite_body(&mut out_body, None, overrides);
    upstream::params::apply_for_model(&mut out_body, protocol, upstream.param_style(), &model);
    inject_stream_usage_option(&mut out_body, protocol, stream);

    let url = format!(
        "{}{}",
        upstream.base_url_for(protocol).trim_end_matches('/'),
        upstream::endpoint_path(protocol, &model, stream)
    );
    let mut req_headers = reqwest::header::HeaderMap::new();
    req_headers.insert(
        reqwest::header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    req_headers.insert(
        reqwest::header::ACCEPT,
        if stream {
            HeaderValue::from_static("text/event-stream")
        } else {
            HeaderValue::from_static("application/json")
        },
    );
    let anthropic_ver = upstream
        .anthropic_version(&hot.gateway.anthropic_version)
        .to_string();
    upstream::apply_auth(
        &mut req_headers,
        protocol,
        upstream.api_key_plain.as_deref(),
        Some(&anthropic_ver),
    );
    upstream::apply_client_feature_headers(
        &mut req_headers,
        &headers,
        protocol,
        upstream.forward_anthropic_beta(),
        upstream.forward_openai_beta(),
    );
    upstream::apply_header_overrides(&mut req_headers, overrides);

    let client = {
        let mut lists: Vec<&[String]> = vec![hot.proxy.no_proxy.as_slice()];
        let eff_proxy_id = if upstream.use_proxy {
            upstream
                .proxy_id
                .or_else(|| Uuid::parse_str(hot.proxy.default_proxy_id.as_str()).ok())
        } else {
            None
        };
        if let Some(pid) = eff_proxy_id {
            if let Some(p) = snap.proxies.get(&pid) {
                lists.push(p.no_proxy.as_slice());
            }
        }
        if upstream.use_proxy && upstream::no_proxy_match(&lists, &url) {
            state.client_pools.direct_client()
        } else {
            state
                .client_pools
                .client_for(&upstream, &snap, hot.proxy.default_proxy_id.as_str())
        }
    };
    // 客户端构建失败（TLS/代理异常）：记账后 502 早退，不让请求 panic
    let client = match client {
        Ok(c) => c,
        Err(e) => {
            let msg = format!("上游客户端构建失败: {e}");
            log_fail(&state, &tmpl, start, 502, &msg, 0);
            let lbl = metrics_labels_up(&key, entry_for_protocol(protocol), &upstream);
            return record(
                &state.metrics,
                &lbl,
                start,
                true,
                error_resp(protocol, &request_id, 502, "上游客户端构建失败"),
            );
        }
    };
    let stream_timeout_ms: i32 = {
        let secs = hot.gateway.stream_timeout_secs;
        if secs == 0 {
            0
        } else {
            (secs.saturating_mul(1000)).min(i32::MAX as u64) as i32
        }
    };
    let entry = entry_for_protocol(protocol);
    let lbl = metrics_labels_up(&key, entry, &upstream);
    let exec_res = exec_http(
        &client,
        &url,
        req_headers,
        upstream::RequestPayload::Json(&out_body),
        stream,
        upstream.timeout_ms,
        stream_timeout_ms,
        false,
        None,
    )
    .await;

    match exec_res {
        Ok(ExecOutcome::Json {
            body: json,
            headers: upstream_headers,
        }) => {
            state.breaker.on_success(&state.db, &upstream).await;
            state.clear_auth_failure(upstream.id);
            let usage = crate::upstream::usage::extract_json_usage(protocol, &json);
            let total = crate::upstream::usage::total_tokens(&usage).max(0) as u64;
            if let Some(tpm) = tpm_guard.take() {
                tpm.settle(total);
            }
            let mut ev = tmpl.clone();
            ev.status = 200;
            ev.degraded = req_degraded.is_some();
            ev.latency_ms = Some(start.elapsed().as_millis() as i32);
            ev.prompt_tokens = usage.prompt_tokens;
            ev.completion_tokens = usage.completion_tokens;
            ev.cache_write_tokens = usage.cache_write_tokens;
            ev.cache_read_tokens = usage.cache_read_tokens;
            ev.usage_raw = Some(serde_json::json!({
                "params": params_meta,
                "usage": usage.raw.clone().unwrap_or(serde_json::Value::Null),
            }));
            if let Some(payload) =
                debug_payload(&debug_req, || serde_json::to_vec(&json).unwrap_or_default())
            {
                ev.debug_payload = Some(payload);
            }
            state.log_sink.log(ev);
            if total > 0 {
                state
                    .metrics
                    .gateway_tokens
                    .get_or_create(&lbl)
                    .inc_by(total);
            }
            let mut resp = json_rsp(StatusCode::OK, &request_id, req_degraded.as_deref(), json);
            apply_upstream_response_headers(&mut resp, &upstream_headers);
            add_ratelimit_headers(&mut resp, rl_status);
            record(&state.metrics, &lbl, start, false, resp)
        }
        Ok(ExecOutcome::Stream {
            source,
            headers: upstream_headers,
        }) => {
            state.breaker.on_success(&state.db, &upstream).await;
            state.clear_auth_failure(upstream.id);
            let sbody = Body::from_stream(upstream::sse_passthrough_stream(source, model.clone()));
            let mut ev = tmpl.clone();
            ev.status = 200;
            ev.degraded = req_degraded.is_some();
            let collect = Arc::new(Mutex::new(StreamCollect::new(
                protocol,
                debug_req.is_some(),
            )));
            let teed = tee_log_stream(
                sbody,
                state.clone(),
                ev,
                collect,
                start,
                protocol,
                lbl.clone(),
                params_meta,
                debug_req,
                0,
                tpm_guard.take(),
            );
            let mut resp = stream_rsp(&request_id, teed, req_degraded.as_deref());
            apply_upstream_response_headers(&mut resp, &upstream_headers);
            add_ratelimit_headers(&mut resp, rl_status);
            record(&state.metrics, &lbl, start, false, resp)
        }
        Err(e) => {
            note_auth_failure(&state, &upstream, &e);
            if breaker_counts_failure(&e) {
                state
                    .breaker
                    .on_failure(&state.db, &upstream, state.auto_disable_active(&upstream))
                    .await;
            }
            let fail = Fail::Upstream(e);
            let (status, jbody) = entry_error(protocol, &fail);
            let msg = fail_message(&fail);
            log_fail(&state, &tmpl, start, status, &msg, 0);
            let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
            let resp = json_rsp(code, &request_id, None, jbody);
            record(&state.metrics, &lbl, start, true, resp)
        }
    }
}

/// POST /v1/images/generations：图片生成入口（统一 OpenAI 语义）。
///
/// 与 run_gateway 同款鉴权/限流/候选循环/打点，但差异点：
/// - 无 token、无流式（恒非流式）；
/// - 候选须 `media::image_api_of(up).is_some()`；
/// - tpm_precheck 跳过（图片无 max_tokens 语义）；
/// - 响应/记账含媒体维度（images/image_size）。
async fn images_generations(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let request_id = Uuid::new_v4().to_string();
    let start = Instant::now();

    // 1. Key 鉴权（媒体端点走网关 Key，同主链路）
    let key = match authenticate_gateway_key(&state, &headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let snap = state.cache.snapshot();
    let debug_active = key.debug_active();

    // 2. 记账事件模板（鉴权通过后建立；媒体字段在成功路径回填）
    let mut tmpl = LogEvent {
        request_id: request_id.clone(),
        ts: chrono::Utc::now(),
        key_id: Some(key.id),
        model: String::new(),
        requested_model: None,
        upstream_model: None,
        upstream_id: None,
        protocol_in: "openai_image".to_string(),
        protocol_out: String::new(),
        convert_mode: "none".into(),
        stream: false,
        status: 0,
        error: None,
        prompt_tokens: None,
        completion_tokens: None,
        cache_write_tokens: None,
        cache_read_tokens: None,
        latency_ms: None,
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
        images: None,
        image_size: None,
        video_seconds: None,
        video_resolution: None,
        video_task_type: None,
        // 白名单请求头摘要（鉴权通过后 headers 仍在作用域内；
        // 仅 user-agent 等调试头，绝不含 Authorization/Cookie/x-api-key）。
        request_headers: crate::logging::headers::summarize_request_headers(&headers),
    };
    let mut debug_req: Option<(serde_json::Value, bool)> = None;

    // 预取热配置（避免跨 await 持有 ArcSwap guard）
    let hot = state.hot.load_full();
    let gateway_cfg = &hot.gateway;
    let default_proxy_id = hot.proxy.default_proxy_id.as_str();

    // 3. body 解析 + 统一图片请求 + 模型提取
    let body_value: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            log_fail(&state, &tmpl, start, 400, "请求体不是合法 JSON", 0);
            let lbl = image_metrics_labels(&key, "");
            return record(
                &state.metrics,
                &lbl,
                start,
                true,
                error_resp(
                    Protocol::OpenaiChat,
                    &request_id,
                    400,
                    "请求体不是合法 JSON",
                ),
            );
        }
    };
    let ir = match media::parse_image_request(&body_value) {
        Ok(r) => r,
        Err(e) => {
            let msg = e.to_string();
            log_fail(&state, &tmpl, start, e.status().as_u16(), &msg, 0);
            let lbl = image_metrics_labels(&key, "");
            return record(
                &state.metrics,
                &lbl,
                start,
                true,
                error_resp(Protocol::OpenaiChat, &request_id, e.status().as_u16(), &msg),
            );
        }
    };
    let model = match body_value["model"].as_str() {
        Some(m) if !m.is_empty() => m.to_string(),
        _ => {
            log_fail(&state, &tmpl, start, 400, "model 缺失", 0);
            let lbl = image_metrics_labels(&key, "");
            return record(
                &state.metrics,
                &lbl,
                start,
                true,
                error_resp(Protocol::OpenaiChat, &request_id, 400, "model 缺失"),
            );
        }
    };
    // 别名解析：同主链路——白名单/路由/计价按解析后的实际模型
    let (model, requested) = resolve_alias(&snap, &model);
    tmpl.requested_model = requested;
    tmpl.model = model.clone();
    if debug_active {
        debug_req = Some(crate::logging::redact::redact_and_truncate(
            &body,
            crate::logging::DEBUG_MAX_BYTES,
        ));
    }

    // 4. 模型白名单 + RPM + 配额（跳过 tpm_precheck——图片无 max_tokens 语义）
    if !key.model_allowed(&model) {
        log_fail(&state, &tmpl, start, 403, "禁止访问", 0);
        let lbl = image_metrics_labels(&key, "");
        return record(
            &state.metrics,
            &lbl,
            start,
            true,
            error_resp(Protocol::OpenaiChat, &request_id, 403, "禁止访问"),
        );
    }
    if let Err(e) = state
        .limiter
        .check_rpm(&key, gateway_cfg.default_rate_limit_rpm)
    {
        let msg = e.to_string();
        log_fail(&state, &tmpl, start, e.status().as_u16(), &msg, 0);
        // RPM 429 附 Retry-After（滑窗 60s）
        let mut resp = error_resp(Protocol::OpenaiChat, &request_id, e.status().as_u16(), &msg);
        if e.status().as_u16() == 429 {
            resp.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        }
        let lbl = image_metrics_labels(&key, "");
        return record(&state.metrics, &lbl, start, true, resp);
    }
    // 限流通过后读取窗口余量，成功响应附 X-RateLimit-* 头
    let rl_status = state
        .limiter
        .rpm_status(&key, gateway_cfg.default_rate_limit_rpm);
    {
        let exceeded = match limit::check_quota_cached(
            &state.quota_cache,
            &state.db,
            &key,
            gateway_cfg.quota_check_cache_secs,
            &gateway_cfg.billing_timezone,
            &gateway_cfg.quota_exceed_action,
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                log_fail(&state, &tmpl, start, 503, &format!("配额检查失败: {e}"), 0);
                let lbl = image_metrics_labels(&key, "");
                return record(
                    &state.metrics,
                    &lbl,
                    start,
                    true,
                    error_resp(
                        Protocol::OpenaiChat,
                        &request_id,
                        503,
                        "配额检查失败，请稍后重试",
                    ),
                );
            }
        };
        if exceeded {
            log_fail(&state, &tmpl, start, 429, "请求过于频繁，请稍后再试", 0);
            let lbl = image_metrics_labels(&key, "");
            return record(
                &state.metrics,
                &lbl,
                start,
                true,
                error_resp(
                    Protocol::OpenaiChat,
                    &request_id,
                    429,
                    "请求过于频繁，请稍后再试",
                ),
            );
        }
    }

    // 5. 路由匹配 + 候选收集（候选须具备 image_api 形状，否则跳过）
    let matched = routing::match_routes_indexed(&model, &snap.route_index);
    if matched.is_empty() {
        let lbl = image_metrics_labels(&key, "");
        log_fail(&state, &tmpl, start, 404, "模型未配置路由", 0);
        return record(
            &state.metrics,
            &lbl,
            start,
            true,
            error_resp(Protocol::OpenaiChat, &request_id, 404, "模型未配置路由"),
        );
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    for route in matched {
        if let Some(up) = snap.upstreams.get(&route.upstream_id).cloned() {
            // 凭证失效隔离（token 失效四项之②）：冷却期内跳过该候选
            if state.cred_guard.blocking(&up.id).is_some() {
                continue;
            }
            if up.enabled
                && media::image_api_of(&up).is_some()
                && state.breaker.allow(&up, state.auto_disable_active(&up))
            {
                candidates.push(Candidate {
                    route,
                    upstream: up,
                });
            }
        }
    }
    if candidates.is_empty() {
        let lbl = image_metrics_labels(&key, "");
        log_fail(&state, &tmpl, start, 503, "无可用上游", 0);
        return record(
            &state.metrics,
            &lbl,
            start,
            true,
            error_resp(Protocol::OpenaiChat, &request_id, 503, "无可用上游"),
        );
    }
    let ordered = order_candidates(candidates);

    // 5b. 幂等键：图片恒非流式；登记点在路由决策之后（无路由/限流不占键）。
    // 异步任务完成时缓存 {"task_id":...}，重放返回同一任务。
    let mut idem_rec: Option<Uuid> = None;
    if let Some(ik_raw) = headers
        .get(crate::idempotency::IDEM_HEADER)
        .and_then(|v| v.to_str().ok())
    {
        let ik_trim = ik_raw.trim();
        if !ik_trim.is_empty() {
            let ik = match crate::idempotency::validate_key(ik_trim) {
                Ok(k) => k,
                Err(msg) => {
                    log_fail(&state, &tmpl, start, 400, msg, 0);
                    let lbl = image_metrics_labels(&key, "");
                    return record(
                        &state.metrics,
                        &lbl,
                        start,
                        true,
                        error_resp(Protocol::OpenaiChat, &request_id, 400, msg),
                    );
                }
            };
            let fp = crate::idempotency::fingerprint(&body_value);
            match crate::idempotency::begin(&state.db, key.id, ik, &fp).await {
                Ok(crate::idempotency::Begin::Proceed(rid)) => idem_rec = Some(rid),
                Ok(crate::idempotency::Begin::Replay { status, response }) => {
                    let code = StatusCode::from_u16(status as u16).unwrap_or(StatusCode::OK);
                    let mut resp = json_rsp(code, &request_id, None, response);
                    resp.headers_mut().insert(
                        crate::idempotency::REPLAYED_HEADER,
                        HeaderValue::from_static("true"),
                    );
                    return resp;
                }
                Ok(crate::idempotency::Begin::Conflict(msg)) => {
                    log_fail(&state, &tmpl, start, 409, msg, 0);
                    let lbl = image_metrics_labels(&key, "");
                    return record(
                        &state.metrics,
                        &lbl,
                        start,
                        true,
                        error_resp(Protocol::OpenaiChat, &request_id, 409, msg),
                    );
                }
                Err(e) => {
                    let msg = format!("幂等键存储失败: {e}");
                    log_fail(&state, &tmpl, start, 500, &msg, 0);
                    let lbl = image_metrics_labels(&key, "");
                    return record(
                        &state.metrics,
                        &lbl,
                        start,
                        true,
                        error_resp(Protocol::OpenaiChat, &request_id, 500, "幂等键存储失败"),
                    );
                }
            }
        }
    }

    // 6-7. 执行/重试/故障转移 → 响应（图片恒非流式）
    let mut last_err: Option<UpstreamError> = None;
    let mut last_upstream: Option<String> = None;
    let mut last_idx: u32 = 0;
    let mut failed_candidates: u32 = 0;
    let mut last_protocol_out: Option<String> = None;
    let mut last_convert_mode: Option<String> = None;
    'outer: for cand in &ordered {
        let route = &cand.route;
        let upstream = &cand.upstream;
        // 候选收集时已核实 image_api_of 为 Some，此处再取避免 unwrap
        let Some(image_api) = media::image_api_of(upstream) else {
            continue 'outer;
        };
        let up_model = route
            .override_model
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| model.clone());
        let overrides = upstream.overrides();

        // 构建上游请求：url_path + body（model 已用 override_model 替换）
        let (path, mut req_body) = media::build_image_request(image_api, &up_model, &ir);
        // 请求体 add/set 覆盖（不重写 model——Gemini 的 model 在 URL 中，OpenAI 已内建于 body）
        upstream::rewrite_body(&mut req_body, None, overrides);
        let url = format!(
            "{}{}",
            crate::presets::media_base_url(upstream).trim_end_matches('/'),
            path
        );

        // 请求头：content-type + 鉴权 + 异步头 + 覆盖
        let mut req_headers = reqwest::header::HeaderMap::new();
        req_headers.insert(
            reqwest::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        match image_api {
            ImageApi::Openai | ImageApi::DashscopeSync | ImageApi::DashscopeAsync => {
                // OpenAI / 阿里系鉴权：Authorization Bearer（apply_auth 的 OpenaiChat 形态即 Bearer）
                upstream::apply_auth(
                    &mut req_headers,
                    Protocol::OpenaiChat,
                    upstream.api_key_plain.as_deref(),
                    None,
                );
            }
            ImageApi::Gemini => {
                // Gemini 鉴权：x-goog-api-key
                upstream::apply_auth(
                    &mut req_headers,
                    Protocol::Gemini,
                    upstream.api_key_plain.as_deref(),
                    None,
                );
            }
        }
        if media::needs_async_header(image_api) {
            req_headers.insert("x-dashscope-async", "enable".parse().unwrap());
        }
        upstream::apply_header_overrides(&mut req_headers, overrides);

        // 客户端：no_proxy 并集（全局 + 所选代理）+ client_for（同 run_gateway 写法）
        let client = {
            let mut lists: Vec<&[String]> = vec![hot.proxy.no_proxy.as_slice()];
            let eff_proxy_id = if upstream.use_proxy {
                upstream
                    .proxy_id
                    .or_else(|| uuid::Uuid::parse_str(default_proxy_id).ok())
            } else {
                None
            };
            if let Some(pid) = eff_proxy_id {
                if let Some(p) = snap.proxies.get(&pid) {
                    lists.push(p.no_proxy.as_slice());
                }
            }
            if upstream.use_proxy && upstream::no_proxy_match(&lists, &url) {
                state.client_pools.direct_client()
            } else {
                state
                    .client_pools
                    .client_for(upstream, &snap, default_proxy_id)
            }
        };
        // 客户端构建失败（TLS/代理异常）：记为候选失败并转移到下一个候选（不 panic）。
        // 全部候选失败时由循环后的统一兜底记账（log_fail + record），不会漏指标。
        let client = match client {
            Ok(c) => c,
            Err(e) => {
                last_upstream = Some(upstream.name.clone());
                last_err = Some(UpstreamError::Connect(format!("上游客户端构建失败: {e}")));
                failed_candidates += 1;
                continue 'outer;
            }
        };

        // 记录候选对应的协议/转换模式（供失败兜底记账回填）
        last_protocol_out = Some(image_api_name(image_api).to_string());
        last_convert_mode = Some(
            if image_api == ImageApi::Openai {
                "media_passthrough"
            } else {
                "media_adapt"
            }
            .into(),
        );

        let lock = route.lock_upstream;
        let retry_limit = if lock { 0 } else { route.retries.max(0) as u32 };
        let mut idx: u32 = 0;
        loop {
            let exec = upstream::execute_nonstream(
                &client,
                &url,
                req_headers.clone(),
                &req_body,
                upstream.timeout_ms,
            )
            .await;
            match exec {
                Ok(json) => {
                    state.breaker.on_success(&state.db, upstream).await;
                    state.clear_auth_failure(upstream.id);
                    match media::parse_image_response(image_api, ir.size.as_deref(), &json) {
                        Ok(ImageOutcome::Created {
                            images,
                            image_count,
                            image_size,
                            ..
                        }) => {
                            //  受控下载：media_download.enabled 时把 URL 图片转 b64_json
                            // 回填（防 CDN URL 过期）；失败保留原 URL 不阻断响应。
                            let mut images = images;
                            if hot.media_download.enabled {
                                for img in images.iter_mut() {
                                    if img.b64_json.is_none() {
                                        if let Some(u) = img.url.clone() {
                                            match media::download::download_b64(&state, &u).await {
                                                Ok((b64, _mime)) => img.b64_json = Some(b64),
                                                Err(e) => {
                                                    tracing::warn!(
                                                        "图片受控下载失败（保留 URL）: {e}"
                                                    )
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            // 同步创建 → 200 {created, data, usage:{image_count}}
                            let data: Vec<serde_json::Value> = images
                                .iter()
                                .map(|img| {
                                    let mut m = serde_json::Map::new();
                                    if let Some(u) = &img.url {
                                        m.insert(
                                            "url".to_string(),
                                            serde_json::Value::String(u.clone()),
                                        );
                                    }
                                    if let Some(b) = &img.b64_json {
                                        m.insert(
                                            "b64_json".to_string(),
                                            serde_json::Value::String(b.clone()),
                                        );
                                    }
                                    serde_json::Value::Object(m)
                                })
                                .collect();
                            let body_json = serde_json::json!({
                                "created": chrono::Utc::now().timestamp(),
                                "data": data,
                                "usage": { "image_count": image_count },
                            });
                            let mut ev = tmpl.clone();
                            ev.upstream_id = Some(upstream.id);
                            // 计价修复：记录上游实际模型名（override_model 生效时），计价按此名匹配价格。
                            ev.upstream_model = (up_model != model).then(|| up_model.clone());
                            ev.protocol_out = image_api_name(image_api).to_string();
                            ev.convert_mode = if image_api == ImageApi::Openai {
                                "media_passthrough"
                            } else {
                                "media_adapt"
                            }
                            .into();
                            ev.latency_ms = Some(start.elapsed().as_millis() as i32);
                            ev.retry_count = (idx + failed_candidates) as i32;
                            ev.status = 200;
                            ev.images = Some(image_count);
                            ev.image_size = image_size.clone();
                            if let Some(payload) = debug_payload(&debug_req, || {
                                serde_json::to_vec(&body_json).unwrap_or_default()
                            }) {
                                ev.debug_payload = Some(payload);
                            }
                            // 幂等登记完成：缓存同步图片响应体
                            if let Some(rid) = idem_rec {
                                if let Err(e) = crate::idempotency::complete(
                                    &state.db, rid, 200, &body_json, None,
                                )
                                .await
                                {
                                    tracing::warn!("幂等键结果写入失败: {e}");
                                }
                            }
                            state.log_sink.log(ev);
                            let lbl = image_metrics_labels_up(&key, upstream);
                            let mut resp = json_rsp(StatusCode::OK, &request_id, None, body_json);
                            add_ratelimit_headers(&mut resp, rl_status);
                            return record(&state.metrics, &lbl, start, false, resp);
                        }
                        Ok(ImageOutcome::Task { provider_task_id }) => {
                            // 异步任务 → 202，插入 media_tasks 供闭环
                            let billing_key = format!("{}:{}", upstream.id, provider_task_id);
                            // billing_key 唯一约束兜底防重：冲突则返回已存在任务行 id
                            let task_id: Uuid =
                                match sqlx::query_scalar(
                                    "INSERT INTO media_tasks \
                                     (id, media_type, gateway_key_id, model, upstream_model, upstream_id, provider_task_id, status, billing_key, raw, request_id) \
                                     VALUES ($1, 'image', $2, $3, $9, $4, $5, 'pending', $6, $7, $8) \
                                     ON CONFLICT (billing_key) DO NOTHING RETURNING id",
                                )
                                .bind(Uuid::new_v4())
                                .bind(key.id)
                                .bind(&model)
                                .bind(upstream.id)
                                .bind(&provider_task_id)
                                .bind(&billing_key)
                                .bind(json.clone())
                                .bind(&request_id)
                                .bind((up_model != model).then(|| up_model.clone()))
                                .fetch_optional(&state.db)
                                .await
                                {
                                    Ok(Some(id)) => id,
                                    Ok(None) => match sqlx::query_scalar::<_, Uuid>(
                                        "SELECT id FROM media_tasks WHERE billing_key = $1",
                                    )
                                    .bind(&billing_key)
                                    .fetch_optional(&state.db)
                                    .await
                                    {
                                        Ok(Some(id)) => id,
                                        Ok(None) => {
                                            let msg = "写入媒体任务失败：billing_key 冲突但未找到任务行".to_string();
                                            log_fail(&state, &tmpl, start, 500, &msg, (idx + failed_candidates) as i32);
                                            if let Some(rid) = idem_rec {
                                                let _ = crate::idempotency::fail(&state.db, rid).await;
                                            }
                                            let lbl = image_metrics_labels_up(&key, upstream);
                                            return record(
                                                &state.metrics,
                                                &lbl,
                                                start,
                                                true,
                                                error_resp(Protocol::OpenaiChat, &request_id, 500, &msg),
                                            );
                                        }
                                        Err(e) => {
                                            log_fail(&state, &tmpl, start, 500, &format!("写入媒体任务失败: {e}"), (idx + failed_candidates) as i32);
                                            if let Some(rid) = idem_rec {
                                                let _ = crate::idempotency::fail(&state.db, rid).await;
                                            }
                                            let lbl = image_metrics_labels_up(&key, upstream);
                                            return record(
                                                &state.metrics,
                                                &lbl,
                                                start,
                                                true,
                                                error_resp(Protocol::OpenaiChat, &request_id, 500, "写入媒体任务失败"),
                                            );
                                        }
                                    },
                                    Err(e) => {
                                        log_fail(&state, &tmpl, start, 500, &format!("写入媒体任务失败: {e}"), (idx + failed_candidates) as i32);
                                        if let Some(rid) = idem_rec {
                                            let _ = crate::idempotency::fail(&state.db, rid).await;
                                        }
                                        let lbl = image_metrics_labels_up(&key, upstream);
                                        return record(
                                            &state.metrics,
                                            &lbl,
                                            start,
                                            true,
                                            error_resp(Protocol::OpenaiChat, &request_id, 500, "写入媒体任务失败"),
                                        );
                                    }
                                };
                            let body_json = serde_json::json!({ "task_id": task_id });
                            let mut ev = tmpl.clone();
                            ev.upstream_id = Some(upstream.id);
                            // 计价修复：记录上游实际模型名（override_model 生效时），计价按此名匹配价格。
                            ev.upstream_model = (up_model != model).then(|| up_model.clone());
                            ev.protocol_out = image_api_name(image_api).to_string();
                            ev.convert_mode = "media_adapt".into();
                            ev.latency_ms = Some(start.elapsed().as_millis() as i32);
                            ev.retry_count = (idx + failed_candidates) as i32;
                            ev.status = 202;
                            // 异步任务无即时图片：images/image_size 保持 NULL
                            if let Some(payload) = debug_payload(&debug_req, || {
                                serde_json::to_vec(&body_json).unwrap_or_default()
                            }) {
                                ev.debug_payload = Some(payload);
                            }
                            // 幂等登记完成：异步任务缓存 {"task_id":...}，重放返回同一任务
                            if let Some(rid) = idem_rec {
                                if let Err(e) = crate::idempotency::complete(
                                    &state.db,
                                    rid,
                                    202,
                                    &body_json,
                                    Some(task_id),
                                )
                                .await
                                {
                                    tracing::warn!("幂等键结果写入失败: {e}");
                                }
                            }
                            state.log_sink.log(ev);
                            let lbl = image_metrics_labels_up(&key, upstream);
                            let mut resp =
                                json_rsp(StatusCode::ACCEPTED, &request_id, None, body_json);
                            add_ratelimit_headers(&mut resp, rl_status);
                            return record(&state.metrics, &lbl, start, false, resp);
                        }
                        Err(e) => {
                            // 上游响应虽 2xx 但结构不符合预期：视为该候选失败（BodyRead 不可重试）
                            last_upstream = Some(upstream.name.clone());
                            note_auth_failure(&state, upstream, &e);
                            last_err = Some(e);
                            failed_candidates += 1;
                            last_idx = idx;
                            if lock {
                                break 'outer;
                            }
                            break;
                        }
                    }
                }
                Err(e) => {
                    note_auth_failure(&state, upstream, &e);
                    let retryable = e.retryable(&route.retry_status_codes);
                    if breaker_counts_failure(&e) {
                        state
                            .breaker
                            .on_failure(&state.db, upstream, state.auto_disable_active(upstream))
                            .await;
                    }
                    let no_failover = e.client_causal();
                    last_upstream = Some(upstream.name.clone());
                    last_err = Some(e);
                    let can_retry = retryable
                        && !lock
                        && idx < retry_limit
                        && state.cred_guard.blocking(&upstream.id).is_none()
                        && state
                            .breaker
                            .allow(upstream, state.auto_disable_active(upstream));
                    if can_retry {
                        let backoff_ms = 100u64.saturating_mul(1u64 << idx.min(5)).min(5_000);
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                        idx += 1;
                        continue;
                    }
                    failed_candidates += 1;
                    last_idx = idx;
                    if lock || no_failover {
                        break 'outer;
                    }
                    break;
                }
            }
        }
    }

    // 全部候选失败：log_fail 记账 + OpenAI 错误体
    let lbl = image_metrics_labels(&key, last_upstream.as_deref().unwrap_or(""));
    let (status, msg): (u16, String) = match &last_err {
        Some(UpstreamError::Status(s, body)) => (*s, body.clone()),
        Some(other) => (502, other.to_string()),
        None => (502, "无可用上游".to_string()),
    };
    let mut ev = tmpl.clone();
    ev.protocol_out = last_protocol_out.unwrap_or_else(|| "openai_image".into());
    ev.convert_mode = last_convert_mode.unwrap_or_else(|| "none".into());
    let retry_count = (last_idx + failed_candidates.saturating_sub(1)) as i32;
    log_fail(&state, &ev, start, status, &msg, retry_count);
    if let Some(rid) = idem_rec {
        let _ = crate::idempotency::fail(&state.db, rid).await;
    }
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    let body = error_from_ir(
        Protocol::OpenaiChat,
        &IrError {
            status,
            message: msg,
            ..Default::default()
        },
    );
    let resp = json_rsp(code, &request_id, None, body);
    record(&state.metrics, &lbl, start, true, resp)
}

/// POST /v1/videos/generations：视频占位（v1.18 未接入）。不做鉴权/记账，恒 501。
async fn video_generations_placeholder() -> Response {
    let request_id = Uuid::new_v4().to_string();
    json_rsp(
        StatusCode::NOT_IMPLEMENTED,
        &request_id,
        None,
        serde_json::json!({
            "error": { "message": "视频生成暂未接入（占位）", "type": "not_implemented" }
        }),
    )
}

/// GET /v1/videos/tasks/{*task_id}：视频任务占位，恒 501。
async fn video_tasks_placeholder(_task_id: Path<String>) -> Response {
    let request_id = Uuid::new_v4().to_string();
    json_rsp(
        StatusCode::NOT_IMPLEMENTED,
        &request_id,
        None,
        serde_json::json!({
            "error": { "message": "视频生成暂未接入（占位）", "type": "not_implemented" }
        }),
    )
}

/// GET /v1/models：网关可用模型列表（OpenAI 格式）。与 OpenAI 语义一致，需网关 Key 鉴权
/// （此前公开可枚举模型清单与上游拓扑）。
/// 仅暴露当前 Key 白名单允许、且存在可用路由（非通配 pattern + 上游 enabled）的模型
/// （避免向 Key 泄露其无权访问的模型清单）。通配路由无法枚举具体模型，不列出。
async fn list_models(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let key = match authenticate_gateway_key(&state, &headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let request_id = Uuid::new_v4().to_string();
    let snap = state.cache.snapshot();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut data: Vec<serde_json::Value> = Vec::new();
    for route in snap.routes.iter() {
        // 只收集非通配 model_pattern + Key 白名单允许 + 对应上游 enabled
        let pattern = route.model_pattern.as_str();
        if pattern.is_empty() || pattern.contains('*') {
            continue;
        }
        if !key.model_allowed(pattern) {
            continue;
        }
        let Some(up) = snap.upstreams.get(&route.upstream_id) else {
            continue;
        };
        if !up.enabled {
            continue;
        }
        if seen.insert(pattern.to_string()) {
            data.push(serde_json::json!({
                "id": pattern,
                "object": "model",
                "created": route.created_at.timestamp(),
                "owned_by": "nextapi",
            }));
        }
    }
    // 启用的别名同样对外暴露——要求白名单允许解析后的实际模型，
    // 且实际模型存在可用路由（含通配命中）+ 上游 enabled。
    for alias in snap.aliases.values() {
        if !alias.enabled || !key.model_allowed(&alias.model) {
            continue;
        }
        let routable = snap.routes.iter().any(|r| {
            r.enabled
                && crate::routing::pattern_matches(&r.model_pattern, &alias.model)
                && snap
                    .upstreams
                    .get(&r.upstream_id)
                    .is_some_and(|u| u.enabled)
        });
        if routable && seen.insert(alias.alias.clone()) {
            data.push(serde_json::json!({
                "id": alias.alias,
                "object": "model",
                "created": alias.created_at.timestamp(),
                "owned_by": "nextapi",
            }));
        }
    }
    let body = serde_json::json!({ "object": "list", "data": data });
    json_rsp(StatusCode::OK, &request_id, None, body)
}

/// 网关入口路由（无鉴权中间件；Key 鉴权在各 handler 内完成）。
///
/// 路由清单：
/// - POST /v1/chat/completions        → OpenAI Chat
/// - POST /v1/responses               → OpenAI Responses
/// - POST /v1/responses/compact       → Responses 服务端上下文压缩（直接转发；
///   兼收单数拼写 /v1/response/compact）
/// - POST /v1/messages                → Anthropic Messages
/// - GET  /v1/models                  → 网关可用模型列表（OpenAI 格式）
/// - POST /v1beta/models/{*action}    → Gemini（action 形如 "model:generateContent"
///   或 "model:streamGenerateContent"，手动解析冒号）
/// - POST /v1/upstream/{name}         → 按 Key 名单直连指定上游（协议由 body 推断）
/// - POST /v1/images/generations      → 图片生成（统一 OpenAI 语义）
/// - GET  /v1/images/tasks/{task_id}  → 异步图片任务查询
/// - POST /v1/videos/generations      → 视频占位（501，v1.18 未接入）
/// - GET  /v1/videos/tasks/{*task_id} → 视频任务占位（501）
pub fn router(state: Arc<AppState>) -> Router<Arc<AppState>> {
    // 所有会读取请求体的网关入口先过 Key 中间件：鉴权失败时 handler 的 Bytes/Json
    // 提取器不会执行，避免未认证请求先把 100MiB body 读进内存（纯 DoS 面）。
    // handler 内仍保留同一鉴权调用，便于单测与直接调用，不依赖扩展。
    let protected = routes().route_layer(axum::middleware::from_fn_with_state(
        state,
        require_gateway_key,
    ));
    // 视频占位（v1.18 未接入，恒 501）：无 body 且不触达上游，不强制 Key。
    let videos = Router::new()
        .route(
            "/v1/videos/generations",
            post(video_generations_placeholder),
        )
        .route("/v1/videos/tasks/{*task_id}", get(video_tasks_placeholder));
    protected.merge(videos)
}

/// 需要 Key 的网关路由集合（不挂中间件，便于单独校验通配符路由模式）。
fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/v1/chat/completions", post(openai_chat))
        .route("/v1/responses", post(openai_responses))
        .route("/v1/responses/compact", post(openai_responses_compact))
        // 单数拼写兼容（与官方路径 /v1/responses/compact 同 handler）
        .route("/v1/response/compact", post(openai_responses_compact))
        // 按 Key 名单直连指定上游（协议由 body 推断）
        .route("/v1/upstream/{name}", post(upstream_passthrough))
        .route("/v1/messages", post(anthropic))
        .route("/v1/models", get(list_models))
        .route("/v1beta/models/{*action}", post(gemini))
        // 图片通道
        .route("/v1/images/generations", post(images_generations))
        .route(
            "/v1/images/tasks/{task_id}",
            get(media::tasks::get_image_task),
        )
}

/// 网关 Key 前置中间件：只读请求头，不消费 body。
async fn require_gateway_key(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    match authenticate_gateway_key(&state, req.headers()) {
        Ok(_) => next.run(req).await,
        Err(resp) => *resp,
    }
}

// ---------------------------------------------------------------------------
// 纯逻辑单测
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;
    use chrono::Utc;
    use serde_json::json;

    #[test]
    fn empty_messages_allowed_when_instructions_present() {
        let ctx = ConvCtx::new();
        let mut ir = protocol::ir::IrRequest::default();
        assert!(reject_empty_messages(&ir, &ctx, Protocol::OpenaiChat).is_err());
        ir.instructions = Some("be terse".into());
        assert!(reject_empty_messages(&ir, &ctx, Protocol::OpenaiChat).is_ok());
        assert!(reject_empty_messages(&ir, &ctx, Protocol::OpenaiResponses).is_ok());
        // Anthropic/Gemini 没有消息承载 instructions，不能放行空消息列表。
        assert!(reject_empty_messages(&ir, &ctx, Protocol::Anthropic).is_err());
        assert!(reject_empty_messages(&ir, &ctx, Protocol::Gemini).is_err());
        ir.instructions = Some("   ".into());
        assert!(reject_empty_messages(&ir, &ctx, Protocol::OpenaiChat).is_err());
    }

    /// 凭证失效改判（token 失效四项之①）：502 + upstream_auth_failed，不透出上游 401。
    #[test]
    fn auth_failure_error_shape() {
        let auth = || UpstreamError::AuthFailed(200, "unauthenticated: Invalid token".into());
        for entry in [Protocol::OpenaiResponses, Protocol::OpenaiChat] {
            let (status, body) = entry_error(entry, &Fail::Upstream(auth()));
            assert_eq!(status, 502);
            assert_eq!(body["error"]["code"], "upstream_auth_failed");
            assert_eq!(body["error"]["type"], "upstream_auth_failed");
            assert!(body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("凭证失效"));
            // 非凭证错误维持原判
            let (status, _) = entry_error(
                entry,
                &Fail::Upstream(UpstreamError::Status(500, "boom".into())),
            );
            assert_eq!(status, 500);
        }
        // 401 的普通 Status 也按凭证失效处理（Key 失效/过期）
        let (status, body) = entry_error(
            Protocol::Anthropic,
            &Fail::Upstream(UpstreamError::Status(
                401,
                r#"{"error":{"message":"bad key"}}"#.into(),
            )),
        );
        assert_eq!(status, 502);
        assert_eq!(body["error"]["type"], "upstream_auth_failed");
    }

    #[test]
    fn breaker_failure_classification() {
        assert!(breaker_counts_failure(&UpstreamError::Status(
            500,
            "".into()
        )));
        assert!(breaker_counts_failure(&UpstreamError::Timeout));
        assert!(breaker_counts_failure(&UpstreamError::BodyRead(
            "eof".into()
        )));
        assert!(!breaker_counts_failure(&UpstreamError::Status(
            400,
            "".into()
        )));
        assert!(!breaker_counts_failure(&UpstreamError::AuthFailed(
            401,
            "bad key".into()
        )));
    }

    /// compact 候选判定：codex 渠道或声明 openai_responses 协议的上游可服务。
    #[test]
    fn compact_capable_rules() {
        let mk_up = |kind: &str, protocols: Vec<&str>| {
            UpstreamRow {
                id: Uuid::new_v4(),
                name: "u".into(),
                kind: kind.into(),
                base_url: "http://localhost".into(),
                api_key_plain: None,
                oauth_plain: None,
                balance_key_plain: None,
                protocols: protocols.into_iter().map(str::to_string).collect(),
                enabled: true,
                timeout_ms: 300_000,
                breaker_threshold: 5,
                probe_model: None,
                consecutive_failures: 0,
                disabled_by: None,
                cooldown_until: None,
                use_proxy: false,
                proxy_id: None,
                extra: serde_json::json!({}),
                derived: Default::default(),
                model_sync: "manual".into(),
                model_exclude: vec![],
                models_cache: serde_json::json!([]),
                models_fetched_at: None,
                created_at: Utc::now(),
                updated_at: Utc::now(),
            }
            .with_derived()
        };
        assert!(compact_capable(&mk_up("codex", vec![])));
        assert!(compact_capable(&mk_up("openai", vec!["openai_responses"])));
        assert!(!compact_capable(&mk_up("openai", vec!["openai_chat"])));
        assert!(!compact_capable(&mk_up("anthropic", vec!["anthropic"])));

        // 官方工具：原生声明入口协议的上游才放行；Devin 虽声明 Responses，
        // 实际走 Connect 私有协议，必须排除，避免工具被静默丢弃。
        assert!(supports_server_tool_passthrough(
            &mk_up("openai", vec!["openai_responses"]),
            Protocol::OpenaiResponses
        ));
        assert!(!supports_server_tool_passthrough(
            &mk_up("devin", vec!["openai_responses"]),
            Protocol::OpenaiResponses
        ));
        assert!(!supports_server_tool_passthrough(
            &mk_up("openai", vec!["openai_chat"]),
            Protocol::OpenaiResponses
        ));
    }

    /// 粘性重排：pinned 在最优组 → 提首；跨组/不存在 → 不动。
    #[test]
    fn sticky_reorder_rules() {
        let mk_route = |priority: i32| {
            Arc::new(crate::entities::ModelRouteRow {
                id: Uuid::new_v4(),
                model_pattern: "m".into(),
                upstream_id: Uuid::new_v4(),
                override_model: None,
                priority,
                weight: 1,
                enabled: true,
                retries: 2,
                retry_status_codes: vec![429],
                lock_upstream: false,
                sort_order: 0,
                managed_by: None,
                created_at: Utc::now(),
                updated_at: Utc::now(),
            })
        };
        let mk_up = |name: &str| {
            UpstreamRow {
                id: Uuid::new_v4(),
                name: name.into(),
                kind: "openai".into(),
                base_url: "http://localhost".into(),
                api_key_plain: None,
                oauth_plain: None,
                balance_key_plain: None,
                protocols: vec!["openai_chat".into()],
                enabled: true,
                timeout_ms: 300_000,
                breaker_threshold: 5,
                probe_model: None,
                consecutive_failures: 0,
                disabled_by: None,
                cooldown_until: None,
                use_proxy: false,
                proxy_id: None,
                extra: serde_json::json!({}),
                derived: Default::default(),
                model_sync: "manual".into(),
                model_exclude: vec![],
                models_cache: serde_json::json!([]),
                models_fetched_at: None,
                created_at: Utc::now(),
                updated_at: Utc::now(),
            }
            .with_derived()
        };
        let mk_attempt = |name: &str, priority: i32| Attempt {
            candidate: Candidate {
                route: mk_route(priority),
                upstream: Arc::new(mk_up(name)),
            },
            mode: Mode::Passthrough,
        };
        let a = mk_attempt("a", 10);
        let b = mk_attempt("b", 10);
        let c = mk_attempt("c", 20); // 次优组
        let (id_a, id_b, id_c) = (
            a.candidate.upstream.id,
            b.candidate.upstream.id,
            c.candidate.upstream.id,
        );

        // pinned b 在最优组 → 提到首位
        let mut v = vec![a.clone(), b.clone(), c.clone()];
        reorder_pinned_first(&mut v, id_b);
        assert_eq!(v[0].candidate.upstream.id, id_b);
        assert_eq!(v.len(), 3);
        // pinned c 在次优组 → 不动
        let mut v = vec![a.clone(), b.clone(), c.clone()];
        reorder_pinned_first(&mut v, id_c);
        assert_eq!(v[0].candidate.upstream.id, id_a);
        // pinned 不存在 → 不动
        let mut v = vec![a.clone(), b.clone(), c.clone()];
        reorder_pinned_first(&mut v, Uuid::new_v4());
        assert_eq!(v[0].candidate.upstream.id, id_a);
        // 空表不动
        let mut v: Vec<Attempt> = vec![];
        reorder_pinned_first(&mut v, id_a);
        assert!(v.is_empty());
    }

    /// 能力需求检测：tools 参数、四协议图片 part、stream 标志。
    #[test]
    fn required_caps_detection() {
        // 纯文本非流式 → 无需求
        let body = json!({"model":"m","messages":[{"role":"user","content":"hi"}]});
        let r = required_caps(&body, false);
        assert!(!r.stream && !r.tools && !r.vision);
        // chat tools + image_url part + stream
        let body = json!({
            "model":"m","stream":true,
            "tools":[{"type":"function","function":{"name":"f"}}],
            "messages":[{"role":"user","content":[{"type":"image_url","image_url":{"url":"u"}}]}]
        });
        let r = required_caps(&body, true);
        assert!(r.stream && r.tools && r.vision);
        // responses input_image
        let body = json!({"model":"m","input":[{"role":"user","content":[{"type":"input_image","image_url":"u"}]}]});
        assert!(required_caps(&body, false).vision);
        // anthropic image part
        let body = json!({"model":"m","messages":[{"role":"user","content":[{"type":"image","source":{}}]}]});
        assert!(required_caps(&body, false).vision);
        // gemini inline_data
        let body = json!({"contents":[{"role":"user","parts":[{"inline_data":{"mime_type":"image/png","data":"x"}}]}]});
        assert!(required_caps(&body, false).vision);
        // legacy functions 也视为 tools
        let body = json!({"model":"m","functions":[{"name":"f"}]});
        assert!(required_caps(&body, false).tools);
        // 空 tools 数组不算
        let body = json!({"model":"m","tools":[]});
        assert!(!required_caps(&body, false).tools);
    }

    /// 别名解析：启用别名单跳替换并保留入口名；禁用/未命中原样返回。
    #[test]
    fn resolve_alias_rules() {
        let mk = |alias: &str, model: &str, enabled: bool| crate::entities::ModelAliasRow {
            id: Uuid::new_v4(),
            alias: alias.into(),
            model: model.into(),
            enabled,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let mut aliases = std::collections::HashMap::new();
        let on = mk("fast-gpt", "gpt-4o-mini", true);
        aliases.insert(on.alias.clone(), Arc::new(on));
        let off = mk("off-alias", "gpt-4o", false);
        aliases.insert(off.alias.clone(), Arc::new(off));
        let snap = crate::cache::Snapshot {
            aliases: Arc::new(aliases),
            ..Default::default()
        };

        // 命中启用别名 → 解析 + 保留入口名
        let (m, req) = resolve_alias(&snap, "fast-gpt");
        assert_eq!(m, "gpt-4o-mini");
        assert_eq!(req.as_deref(), Some("fast-gpt"));
        // 禁用别名不解析
        let (m, req) = resolve_alias(&snap, "off-alias");
        assert_eq!(m, "off-alias");
        assert!(req.is_none());
        // 未命中原样
        let (m, req) = resolve_alias(&snap, "gpt-4o");
        assert_eq!(m, "gpt-4o");
        assert!(req.is_none());
    }

    /// tee 收集：验证逐 chunk 文本累积与 ttfb 记录（ctx=None 避免触发 finalize 的 DB 记账）。
    #[tokio::test]
    async fn tee_stream_collects_text_and_ttfb() {
        use futures::StreamExt;
        let inner = Body::from_stream(futures::stream::iter(vec![
            Ok::<Bytes, std::io::Error>(Bytes::from_static(b"data: {\"a\":1}\n\n")),
            Ok::<Bytes, std::io::Error>(Bytes::from_static(b"data: [DONE]\n\n")),
        ]));
        let start = Instant::now();
        let collect = Arc::new(Mutex::new(StreamCollect::default()));
        let mut tee = TeeStream {
            inner: inner.into_data_stream(),
            collect: collect.clone(),
            start,
            ctx: None,
            done: false,
            finalized: false,
            failed: None,
            failed_auth: false,
        };
        let mut n = 0;
        while let Some(Ok(_)) = Pin::new(&mut tee).next().await {
            n += 1;
        }
        assert_eq!(n, 2);
        let c = collect.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(c.text, "data: {\"a\":1}\n\ndata: [DONE]\n\n");
        assert!(c.ttfb_ms.is_some());
    }

    fn make_upstream() -> UpstreamRow {
        UpstreamRow {
            id: Uuid::new_v4(),
            name: "up".into(),
            kind: "openai".into(),
            base_url: "http://localhost".into(),
            api_key_plain: Some("sk-up".into()),
            oauth_plain: None,
            balance_key_plain: None,
            protocols: vec!["openai_chat".into()],
            enabled: true,
            timeout_ms: 30_000,
            breaker_threshold: 5,
            probe_model: None,
            consecutive_failures: 0,
            disabled_by: None,
            cooldown_until: None,
            use_proxy: false,
            proxy_id: None,
            extra: json!({}),
            derived: Default::default(),
            model_sync: "manual".into(),
            model_exclude: vec![],
            models_cache: serde_json::json!([]),
            models_fetched_at: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
        .with_derived()
    }

    fn mk_route(
        tag: &str,
        pattern: &str,
        priority: i32,
        weight: i32,
        enabled: bool,
        sort_order: i32,
    ) -> ModelRouteRow {
        let now = Utc::now();
        ModelRouteRow {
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
        }
    }

    fn cand(up: UpstreamRow, route: ModelRouteRow) -> Candidate {
        Candidate {
            route: Arc::new(route),
            upstream: Arc::new(up),
        }
    }

    #[test]
    fn extract_api_key_forms() {
        let mut h = HeaderMap::new();
        h.insert("authorization", "Bearer sk-a".parse().unwrap());
        assert_eq!(extract_api_key(&h, Entry::OpenaiChat), Some("sk-a".into()));

        let mut h2 = HeaderMap::new();
        h2.insert("x-api-key", "sk-b".parse().unwrap());
        assert_eq!(extract_api_key(&h2, Entry::Anthropic), Some("sk-b".into()));

        let mut h3 = HeaderMap::new();
        h3.insert("x-goog-api-key", "sk-c".parse().unwrap());
        assert_eq!(extract_api_key(&h3, Entry::Gemini), Some("sk-c".into()));

        // 兼容：openai 入口也接受 x-api-key
        let mut h4 = HeaderMap::new();
        h4.insert("x-api-key", "sk-d".parse().unwrap());
        assert_eq!(extract_api_key(&h4, Entry::OpenaiChat), Some("sk-d".into()));

        // 无 header
        assert_eq!(extract_api_key(&HeaderMap::new(), Entry::Anthropic), None);
    }

    #[test]
    fn clean_auth_value_bearer_and_plain() {
        assert_eq!(
            clean_auth_value("authorization", "Bearer xyz"),
            Some("xyz".into())
        );
        assert_eq!(clean_auth_value("authorization", "xyz"), Some("xyz".into()));
        assert_eq!(
            clean_auth_value("x-goog-api-key", "gkey"),
            Some("gkey".into())
        );
        assert_eq!(clean_auth_value("authorization", "   "), None);
    }

    #[test]
    fn hash_key_is_sha256_hex() {
        assert_eq!(
            hash_key("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn gemini_action_parse() {
        assert_eq!(
            parse_gemini_action("gemini-pro:generateContent"),
            Some(("gemini-pro".into(), false))
        );
        assert_eq!(
            parse_gemini_action("gemini-pro:streamGenerateContent"),
            Some(("gemini-pro".into(), true))
        );
        assert_eq!(parse_gemini_action("gemini-pro"), None);
        assert_eq!(parse_gemini_action("gemini-pro:foo"), None);
        assert_eq!(parse_gemini_action(":generateContent"), None);
        // 防御：容忍前导斜杠/空白
        assert_eq!(
            parse_gemini_action("/gemini-pro:generateContent"),
            Some(("gemini-pro".into(), false))
        );
    }

    #[test]
    fn router_builds_without_panic() {
        // 验证通配符路由模式合法（matchit 于构建时校验）；鉴权中间件由 router() 另挂。
        let _ = routes();
    }

    #[tokio::test]
    async fn video_placeholder_returns_501() {
        //   -B：视频占位恒 501（不做鉴权/记账）
        let resp = video_generations_placeholder().await;
        assert_eq!(resp.status(), StatusCode::NOT_IMPLEMENTED);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["error"]["type"], "not_implemented");
        assert_eq!(v["error"]["message"], "视频生成暂未接入（占位）");

        // 视频任务占位同样 501
        let tasks_resp = video_tasks_placeholder(Path("task-abc".to_string())).await;
        assert_eq!(tasks_resp.status(), StatusCode::NOT_IMPLEMENTED);
        let tbytes = axum::body::to_bytes(tasks_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let tv: serde_json::Value = serde_json::from_slice(&tbytes).unwrap();
        assert_eq!(tv["error"]["type"], "not_implemented");
    }

    #[test]
    fn image_api_name_maps_variants() {
        assert_eq!(image_api_name(ImageApi::Openai), "images_openai");
        assert_eq!(image_api_name(ImageApi::Gemini), "images_gemini");
        assert_eq!(
            image_api_name(ImageApi::DashscopeSync),
            "images_dashscope_sync"
        );
        assert_eq!(
            image_api_name(ImageApi::DashscopeAsync),
            "images_dashscope_async"
        );
    }

    #[test]
    fn extract_model_forms() {
        let body = json!({ "model": "gpt-4o" });
        assert_eq!(
            extract_model(Entry::OpenaiChat, &body, None).unwrap(),
            "gpt-4o"
        );
        // Gemini 模型取自路径
        assert_eq!(
            extract_model(Entry::Gemini, &body, Some("gemini-pro")).unwrap(),
            "gemini-pro"
        );
        // 缺失 → 400
        assert!(extract_model(Entry::Anthropic, &json!({}), None).is_err());
        assert!(extract_model(Entry::Gemini, &body, None).is_err());
    }

    #[test]
    fn merge_degraded_combines() {
        assert_eq!(merge_degraded(Some("a"), Some("b")).as_deref(), Some("a;b"));
        assert_eq!(merge_degraded(Some("a"), None).as_deref(), Some("a"));
        assert_eq!(merge_degraded(None, Some("b")).as_deref(), Some("b"));
        assert_eq!(merge_degraded(None, None), None);
    }

    #[test]
    fn upstream_safe_headers_are_passed_through() {
        let mut upstream = HeaderMap::new();
        upstream.insert("retry-after", HeaderValue::from_static("3"));
        upstream.insert(
            "x-ratelimit-limit-requests",
            HeaderValue::from_static("500"),
        );
        upstream.insert(
            "anthropic-ratelimit-tokens-remaining",
            HeaderValue::from_static("1234"),
        );
        upstream.insert("x-request-id", HeaderValue::from_static("req_upstream"));
        upstream.insert("set-cookie", HeaderValue::from_static("secret=1"));
        upstream.insert("content-length", HeaderValue::from_static("999"));

        let mut resp = json_rsp(StatusCode::OK, "gw_request", None, serde_json::json!({}));
        apply_upstream_response_headers(&mut resp, &upstream);

        assert_eq!(resp.headers().get("retry-after").unwrap(), "3");
        assert_eq!(
            resp.headers().get("x-ratelimit-limit-requests").unwrap(),
            "500"
        );
        assert_eq!(
            resp.headers()
                .get("anthropic-ratelimit-tokens-remaining")
                .unwrap(),
            "1234"
        );
        assert_eq!(
            resp.headers().get("x-upstream-request-id").unwrap(),
            "req_upstream"
        );
        // 网关自己的 request id 不被覆盖；敏感/长度头不复制
        assert_eq!(resp.headers().get(HDR_REQUEST_ID).unwrap(), "gw_request");
        assert!(resp.headers().get("set-cookie").is_none());
        assert!(resp.headers().get("content-length").is_none());
    }

    /// SSE 流式响应必须带 X-Accel-Buffering: no；普通 JSON 响应（json_rsp）不写该头。
    #[test]
    fn stream_rsp_sets_accel_buffering_no() {
        let body = serde_json::json!({}).to_string();
        let stream = stream_rsp("rid", Body::from(body), None);
        assert_eq!(
            stream
                .headers()
                .get(HDR_ACCEL_BUFFERING)
                .and_then(|v| v.to_str().ok()),
            Some("no")
        );
        // 普通 JSON 响应不受影响
        let json = json_rsp(StatusCode::OK, "rid", None, serde_json::json!({}));
        assert!(json.headers().get(HDR_ACCEL_BUFFERING).is_none());
    }

    #[test]
    fn extract_max_tokens_forms() {
        let chat = Protocol::OpenaiChat;
        assert_eq!(
            extract_max_tokens(chat, &json!({ "max_tokens": 100 })),
            Some(100)
        );
        assert_eq!(
            extract_max_tokens(chat, &json!({ "max_completion_tokens": 200 })),
            Some(200)
        );
        // max_tokens 优先
        assert_eq!(
            extract_max_tokens(
                chat,
                &json!({ "max_tokens": 1, "max_completion_tokens": 2 })
            ),
            Some(1)
        );
        assert_eq!(
            extract_max_tokens(chat, &json!({ "max_tokens": "x" })),
            None
        );
        assert_eq!(extract_max_tokens(chat, &json!({})), None);
        // 各协议字段分派
        assert_eq!(
            extract_max_tokens(
                Protocol::OpenaiResponses,
                &json!({ "max_output_tokens": 300 })
            ),
            Some(300)
        );
        assert_eq!(
            extract_max_tokens(Protocol::Anthropic, &json!({ "max_tokens": 400 })),
            Some(400)
        );
        assert_eq!(
            extract_max_tokens(
                Protocol::Gemini,
                &json!({ "generationConfig": { "maxOutputTokens": 500 } })
            ),
            Some(500)
        );
        assert_eq!(
            extract_max_tokens(Protocol::Gemini, &json!({ "max_tokens": 1 })),
            None
        );
    }

    #[test]
    fn is_stream_forms() {
        assert!(is_stream(&json!({ "stream": true }), None));
        assert!(!is_stream(&json!({ "stream": false }), None));
        assert!(!is_stream(&json!({}), None));
        // Gemini 以路径为准
        assert!(is_stream(&json!({}), Some(true)));
        assert!(!is_stream(&json!({ "stream": true }), Some(false)));
    }

    #[test]
    fn passthrough_response_preserves_official_tool_items() {
        let json = json!({
            "id": "resp_1",
            "model": "upstream-model",
            "output": [
                {"type": "web_search_call", "id": "ws_1", "status": "completed",
                 "action": {"type": "search", "query": "nextapi"}},
                {"type": "message", "role": "assistant", "content": [
                    {"type": "output_text", "text": "ok", "annotations": []}
                ]}
            ]
        });
        let out = nonstream_success(
            Protocol::OpenaiResponses,
            Mode::Passthrough,
            json,
            "gateway-model",
            "rid",
            None,
        );
        assert_eq!(out.status, 200);
        let body = out.final_json.unwrap();
        assert_eq!(body["model"], "gateway-model");
        assert_eq!(body["output"][0]["type"], "web_search_call");
        assert_eq!(body["output"][0]["action"]["query"], "nextapi");
    }

    #[test]
    fn passthrough_preserves_official_tools_and_tool_choice() {
        let up = make_upstream();
        let cases = [
            (
                Protocol::OpenaiChat,
                json!({
                    "web_search_options": {"search_context_size": "high"},
                    "tools": [{"type": "function", "function": {"name": "f"}}],
                    "tool_choice": "auto"
                }),
            ),
            (
                Protocol::OpenaiResponses,
                json!({
                    "tools": [{"type": "web_search_preview"}],
                    "tool_choice": {"type": "web_search_preview"}
                }),
            ),
            (
                Protocol::Anthropic,
                json!({
                    "tools": [{"type": "web_search_20250305", "name": "web_search"}],
                    "tool_choice": {"type": "auto"}
                }),
            ),
            (
                Protocol::Gemini,
                json!({
                    "tools": [{"googleSearch": {}}],
                    "toolConfig": {"functionCallingConfig": {"mode": "AUTO"}}
                }),
            ),
            (
                // 未登记的新服务端工具也按原样透传，而不是被转换层丢弃。
                Protocol::OpenaiResponses,
                json!({
                    "tools": [{"type": "future_server_tool", "config": {"k": 1}}],
                    "tool_choice": {"type": "future_server_tool"}
                }),
            ),
        ];
        for (protocol, tools) in cases {
            let mut body = json!({
                "model": "orig",
                "messages": [{"role": "user", "content": "hi"}],
            });
            for (k, v) in tools.as_object().unwrap() {
                body.as_object_mut().unwrap().insert(k.clone(), v.clone());
            }
            let ob =
                build_outbound(protocol, Mode::Passthrough, &body, false, "up-model", &up).unwrap();
            assert_eq!(
                ob.body.as_json().unwrap()["tools"],
                body["tools"],
                "{protocol}"
            );
            if let Some(tc) = body.get("tool_choice") {
                assert_eq!(ob.body.as_json().unwrap()["tool_choice"], *tc, "{protocol}");
            }
            if let Some(tcfg) = body.get("toolConfig") {
                assert_eq!(
                    ob.body.as_json().unwrap()["toolConfig"],
                    *tcfg,
                    "{protocol}"
                );
            }
        }
    }

    #[test]
    fn passthrough_preserves_deepseek_tool_addition() {
        // DeepSeek 延迟加载：defer_loading 声明、消息级 tool_addition、tool_result
        // 内的 tool_reference 都是协议私有结构，透传时必须逐字节保留。
        let up = make_upstream();
        let body = json!({
            "model": "deepseek-flash",
            "max_tokens": 1024,
            "tools": [
                {"name": "get_weather", "input_schema": {"type": "object"}, "defer_loading": true}
            ],
            "messages": [
                {"role": "user", "content": "杭州天气怎么样？"},
                {"role": "system", "content": [
                    {"type": "tool_addition", "tool": {"type": "tool_reference", "name": "get_weather"}}
                ]},
                {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "toolu_1", "name": "get_weather", "input": {"city": "Hangzhou"}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "toolu_1", "content": [
                        {"type": "tool_reference", "tool_name": "get_weather"},
                        {"type": "text", "text": "24℃"}
                    ]}
                ]}
            ]
        });
        let ob = build_outbound(
            Protocol::Anthropic,
            Mode::Passthrough,
            &body,
            false,
            "deepseek-flash",
            &up,
        )
        .unwrap();
        assert_eq!(ob.body.as_json().unwrap()["tools"], body["tools"]);
        assert_eq!(ob.body.as_json().unwrap()["messages"], body["messages"]);
    }

    #[test]
    fn decide_mode_prefers_passthrough() {
        let mut up = make_upstream();
        up.protocols = vec!["openai_chat".into(), "anthropic".into()];
        up.extra = json!({});
        assert_eq!(
            decide_mode(Protocol::OpenaiChat, &up),
            Some(Mode::Passthrough)
        );
        // 入口不受支持 → 按优先级取第一个支持协议
        assert_eq!(
            decide_mode(Protocol::Gemini, &up),
            Some(Mode::Convert(Protocol::OpenaiChat))
        );
        // 只支持 gemini 时，openai 入口应转换为 gemini
        let mut up1 = make_upstream();
        up1.protocols = vec!["gemini".into()];
        up1.rebuild_derived();
        assert_eq!(
            decide_mode(Protocol::OpenaiChat, &up1),
            Some(Mode::Convert(Protocol::Gemini))
        );
        // 完全无支持协议 → None
        let mut up2 = make_upstream();
        up2.protocols = vec![];
        up2.rebuild_derived();
        assert_eq!(decide_mode(Protocol::OpenaiChat, &up2), None);
    }

    #[test]
    fn decide_mode_honors_priority_override() {
        let mut up = make_upstream();
        up.protocols = vec!["gemini".into(), "anthropic".into()];
        up.extra = json!({ "protocol_priority": ["anthropic", "gemini"] });
        up.rebuild_derived();
        assert_eq!(
            decide_mode(Protocol::OpenaiChat, &up),
            Some(Mode::Convert(Protocol::Anthropic))
        );
    }

    #[test]
    fn order_candidates_grouped_and_once() {
        let up = make_upstream();
        let a = cand(up.clone(), mk_route("a", "gpt-*", 10, 1, true, 0));
        let b = cand(up.clone(), mk_route("b", "gpt-*", 10, 9, true, 1));
        let c = cand(up.clone(), mk_route("c", "gpt-*", 20, 1, true, 0));
        let out = order_candidates(vec![a.clone(), b.clone(), c.clone()]);
        assert_eq!(out.len(), 3);
        let ids: Vec<Uuid> = out.iter().map(|x| x.route.id).collect();
        for x in [&a, &b, &c] {
            assert_eq!(ids.iter().filter(|&&id| id == x.route.id).count(), 1);
        }
        // 优先级升序分组：两个 priority=10 在前，priority=20 在后
        assert!(
            out[0].route.priority <= out[1].route.priority
                && out[1].route.priority <= out[2].route.priority
        );
    }

    #[test]
    fn build_outbound_passthrough_writes_model_and_usage_option() {
        let up = make_upstream();
        let body = json!({ "model": "orig", "stream": true });
        let ob = build_outbound(
            Protocol::OpenaiChat,
            Mode::Passthrough,
            &body,
            true,
            "up-model",
            &up,
        )
        .unwrap();
        assert_eq!(ob.body.as_json().unwrap()["model"], json!("up-model"));
        assert_eq!(
            ob.body.as_json().unwrap()["stream_options"]["include_usage"],
            json!(true)
        );
        assert_eq!(ob.protocol, Protocol::OpenaiChat);
        // 不注入默认 max token 上限
        assert!(ob.body.as_json().unwrap().get("max_tokens").is_none());
        assert!(ob
            .body
            .as_json()
            .unwrap()
            .get("max_completion_tokens")
            .is_none());
    }

    #[test]
    fn build_outbound_passthrough_folds_anthropic_mid_system_when_disabled() {
        let mut up = make_upstream();
        up.protocols = vec!["anthropic".into()];
        up.extra = json!({"params": {"mid_conversation_system": false}});
        up.rebuild_derived();
        let body = json!({
            "model": "claude-opus-5-5",
            "system": "top",
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "system", "content": "be terse"},
                {"role": "assistant", "content": "ok"}
            ]
        });
        let ob = build_outbound(
            Protocol::Anthropic,
            Mode::Passthrough,
            &body,
            false,
            "claude-opus-5-5",
            &up,
        )
        .unwrap();
        assert_eq!(
            ob.body.as_json().unwrap()["messages"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            ob.body.as_json().unwrap()["system"][1]["text"],
            json!("be terse")
        );
        assert!(ob
            .req_degraded
            .unwrap_or_default()
            .contains("mid_conversation_system"));
    }

    #[test]
    fn build_outbound_convert_folds_anthropic_instructions_when_disabled() {
        let mut up = make_upstream();
        up.protocols = vec!["anthropic".into()];
        up.extra = json!({"params": {"mid_conversation_system": false}});
        up.rebuild_derived();
        let body = json!({
            "model": "gpt-6.2",
            "instructions": "request instruction",
            "input": "hi"
        });
        let ob = build_outbound(
            Protocol::OpenaiResponses,
            Mode::Convert(Protocol::Anthropic),
            &body,
            false,
            "claude-opus-5-5",
            &up,
        )
        .unwrap();
        assert_eq!(
            ob.body.as_json().unwrap()["messages"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            ob.body.as_json().unwrap()["messages"][0]["role"],
            json!("user")
        );
        assert_eq!(
            ob.body.as_json().unwrap()["system"][0]["text"],
            json!("request instruction")
        );
        assert!(ob
            .req_degraded
            .unwrap_or_default()
            .contains("mid_conversation_system"));
    }

    #[test]
    fn build_outbound_convert_uses_ir_model_and_stream() {
        let up = make_upstream();
        let body = json!({ "messages": [{ "role": "user", "content": "hi" }], "stream": true });
        let ob = build_outbound(
            Protocol::Anthropic,
            Mode::Convert(Protocol::OpenaiChat),
            &body,
            true,
            "up-model",
            &up,
        )
        .unwrap();
        assert_eq!(ob.protocol, Protocol::OpenaiChat);
        assert_eq!(ob.body.as_json().unwrap()["model"], json!("up-model"));
        assert_eq!(ob.body.as_json().unwrap()["stream"], json!(true));
        // 目标 openai 系 → 注入 stream_options.include_usage
        assert_eq!(
            ob.body.as_json().unwrap()["stream_options"]["include_usage"],
            json!(true)
        );
    }

    #[test]
    fn infer_passthrough_protocol_shapes() {
        let h = HeaderMap::new();
        assert_eq!(
            infer_passthrough_protocol(&json!({"messages": []}), &h),
            Protocol::OpenaiChat
        );
        assert_eq!(
            infer_passthrough_protocol(&json!({"input": "hi"}), &h),
            Protocol::OpenaiResponses
        );
        assert_eq!(
            infer_passthrough_protocol(&json!({"system": "s", "messages": []}), &h),
            Protocol::Anthropic
        );
        assert_eq!(
            infer_passthrough_protocol(
                &json!({"messages": [{"role": "assistant", "content": [
                    {"type": "tool_use", "id": "t", "name": "f", "input": {}}
                ]}]}),
                &h
            ),
            Protocol::Anthropic
        );
        assert_eq!(
            infer_passthrough_protocol(&json!({"contents": []}), &h),
            Protocol::Gemini
        );
        let mut ah = HeaderMap::new();
        ah.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
        assert_eq!(
            infer_passthrough_protocol(&json!({"messages": []}), &ah),
            Protocol::Anthropic
        );
    }

    fn test_key_for_passthrough() -> ApiKeyRow {
        ApiKeyRow {
            id: Uuid::new_v4(),
            name: "test".into(),
            key_hash: "hash".into(),
            prefix: "sk-nx-".into(),
            enabled: true,
            models: None,
            rpm: None,
            tpm: None,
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

    #[test]
    fn passthrough_raw_only_when_body_unchanged() {
        let up = make_upstream();
        let body = json!({"model": "up", "messages": []});
        assert!(can_passthrough_raw(
            Protocol::OpenaiChat,
            &body,
            false,
            "up",
            &up
        ));
        // 模型需改写 → 不能复用原始 body
        assert!(!can_passthrough_raw(
            Protocol::OpenaiChat,
            &body,
            false,
            "other",
            &up
        ));
        // 流式 Chat 未显式 include_usage → 需要注入 stream_options
        assert!(!can_passthrough_raw(
            Protocol::OpenaiChat,
            &body,
            true,
            "up",
            &up
        ));
        let body_with_usage =
            json!({"model": "up", "messages": [], "stream_options": {"include_usage": true}});
        assert!(can_passthrough_raw(
            Protocol::OpenaiChat,
            &body_with_usage,
            true,
            "up",
            &up
        ));
        // 配置了 body 覆盖 → 必须走 Value 改写
        let mut up_override = make_upstream();
        up_override.extra = json!({"overrides": {"body": {"set": {"temperature": 0}}}});
        up_override.rebuild_derived();
        assert!(!can_passthrough_raw(
            Protocol::OpenaiChat,
            &body,
            false,
            "up",
            &up_override
        ));
        // codex/devin 需要专用重编码
        let mut codex = make_upstream();
        codex.kind = "codex".into();
        assert!(!can_passthrough_raw(
            Protocol::OpenaiChat,
            &body,
            false,
            "up",
            &codex
        ));
    }

    #[test]
    fn passthrough_allowed_requires_switch_and_exact_name() {
        let mut k = test_key_for_passthrough();
        assert!(!passthrough_allowed(&k, "foo"));
        k.allow_upstream_passthrough = true;
        assert!(!passthrough_allowed(&k, "foo"));
        k.passthrough_upstreams = Some(vec!["foo".into()]);
        assert!(passthrough_allowed(&k, "foo"));
        assert!(!passthrough_allowed(&k, "bar"));
    }
}
