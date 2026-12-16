//! Prometheus 指标（/metrics 正式暴露）。

use axum::{extract::State, response::IntoResponse};
use prometheus_client::{
    encoding::{text::encode, EncodeLabelSet},
    metrics::{counter::Counter, family::Family, gauge::Gauge, histogram::Histogram},
    registry::Registry,
};
use std::borrow::Cow;
use std::sync::{Arc, Mutex};

use crate::state::AppState;

/// 空上游标签共享值（无上游阶段不打点分配）。
pub fn empty_label() -> Arc<str> {
    static EMPTY: std::sync::OnceLock<Arc<str>> = std::sync::OnceLock::new();
    EMPTY.get_or_init(|| Arc::from("")).clone()
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
pub struct RequestLabels {
    /// 网关 Key 前 8 位前缀（不暴露完整 Key）；快照共享 Arc，构造标签零分配
    pub key_prefix: Arc<str>,
    /// 上游名（空 = 未路由/鉴权失败等无上游阶段）
    pub upstream: Arc<str>,
    pub protocol: Cow<'static, str>,
}

pub struct Metrics {
    registry: Mutex<Registry>,
    /// 网关请求数
    pub gateway_requests: Family<RequestLabels, Counter>,
    /// 网关错误数
    pub gateway_errors: Family<RequestLabels, Counter>,
    /// 请求延迟直方图（秒）
    pub gateway_latency: Family<RequestLabels, Histogram>,
    /// token 计数
    pub gateway_tokens: Family<RequestLabels, Counter>,
    /// 异步日志队列 / WAL 溢出计数
    pub log_overflows: Counter,
    /// 当前异步日志队列深度
    pub log_queue_depth: Gauge,
}

impl Metrics {
    pub fn new() -> Self {
        let mut registry = Registry::default();
        let gateway_requests = Family::<RequestLabels, Counter>::default();
        let gateway_errors = Family::<RequestLabels, Counter>::default();
        let gateway_latency = Family::<RequestLabels, Histogram>::new_with_constructor(|| {
            Histogram::new(prometheus_client::metrics::histogram::exponential_buckets(
                0.005, 2.0, 12,
            ))
        });
        let gateway_tokens = Family::<RequestLabels, Counter>::default();
        let log_overflows = Counter::default();
        let log_queue_depth = Gauge::default();

        registry.register(
            "nextapi_gateway_requests",
            "网关请求数",
            gateway_requests.clone(),
        );
        registry.register(
            "nextapi_gateway_errors",
            "网关错误数",
            gateway_errors.clone(),
        );
        registry.register(
            "nextapi_gateway_latency_seconds",
            "请求延迟",
            gateway_latency.clone(),
        );
        registry.register(
            "nextapi_gateway_tokens",
            "总 token 计数（含缓存读/写：prompt+completion+cache_read+cache_write，与 /api/stats 同口径）",
            gateway_tokens.clone(),
        );
        registry.register(
            "nextapi_log_overflows",
            "日志队列/WAL 溢出计数",
            log_overflows.clone(),
        );
        registry.register(
            "nextapi_log_queue_depth",
            "异步日志队列深度",
            log_queue_depth.clone(),
        );

        Metrics {
            registry: Mutex::new(registry),
            gateway_requests,
            gateway_errors,
            gateway_latency,
            gateway_tokens,
            log_overflows,
            log_queue_depth,
        }
    }

    fn remove_labels(&self, labels: &RequestLabels) {
        self.gateway_requests.remove(labels);
        self.gateway_errors.remove(labels);
        self.gateway_latency.remove(labels);
        self.gateway_tokens.remove(labels);
    }

    /// Key 删除/轮换时清理该前缀在各上游/协议下的时间序列（防标签基数无限增长）。
    pub fn remove_key_prefix(&self, prefix: &str, upstream_names: &[String]) {
        const PROTOCOLS: [&str; 5] = [
            "openai_chat",
            "openai_responses",
            "anthropic",
            "gemini",
            "openai_image",
        ];
        let key_prefix: Arc<str> = Arc::from(prefix);
        for up in std::iter::once("").chain(upstream_names.iter().map(String::as_str)) {
            let upstream: Arc<str> = Arc::from(up);
            for protocol in PROTOCOLS {
                self.remove_labels(&RequestLabels {
                    key_prefix: key_prefix.clone(),
                    upstream: upstream.clone(),
                    protocol: Cow::Borrowed(protocol),
                });
            }
        }
    }

    /// 上游删除时清理该上游在各 Key/协议下的时间序列。
    pub fn remove_upstream(&self, upstream_name: &str, key_prefixes: &[String]) {
        const PROTOCOLS: [&str; 5] = [
            "openai_chat",
            "openai_responses",
            "anthropic",
            "gemini",
            "openai_image",
        ];
        let upstream: Arc<str> = Arc::from(upstream_name);
        for prefix in key_prefixes {
            let key_prefix: Arc<str> = Arc::from(prefix.as_str());
            for protocol in PROTOCOLS {
                self.remove_labels(&RequestLabels {
                    key_prefix: key_prefix.clone(),
                    upstream: upstream.clone(),
                    protocol: Cow::Borrowed(protocol),
                });
            }
        }
    }

    pub fn render(&self) -> String {
        let registry = self
            .registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut buf = String::new();
        let _ = encode(&mut buf, &registry);
        buf
    }
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

/// GET /metrics
pub async fn handle(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    (
        [(
            "content-type",
            "application/openmetrics-text; version=1.0.0; charset=utf-8",
        )],
        state.metrics.render(),
    )
}
