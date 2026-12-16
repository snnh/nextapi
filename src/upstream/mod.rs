//! 上游执行层：reqwest 连接池（按代理/直连分池）、透传改写、SSE 流处理。
//!
//! - 透传默认原样转发；仅做模型名重写、鉴权头替换、用户配置的请求头/体 add/set 覆盖；
//! - SSE 透传边转发边按行解析，改写 chunk 的 model/id；单行解析失败该行原样放行；
//! - 敏感头（Host/Cookie/Proxy-*）不透传；其余头按白名单默认放行（仅转发 content-type/accept）。

pub mod balance;
pub mod codex;
pub mod codex_ws;
pub mod cred;
pub mod devin;
pub mod params;
pub mod quota;
pub mod usage;

use bytes::Bytes;
use futures::{stream, Stream, StreamExt};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use std::{
    net::IpAddr,
    pin::Pin,
    sync::{OnceLock, RwLock},
};

use uuid::Uuid;

use crate::cache::Snapshot;
use crate::entities::{Overrides, UpstreamRow};
use crate::protocol::ir::Protocol;
use crate::protocol::sse::{encode_typed_event, encode_typed_event_with_type, SseParser};
use crate::protocol::{chunk_from_ir, chunk_to_ir, stream_end, AnyStreamState, ConvCtx};

/// 上游调用错误。
#[derive(Debug, thiserror::Error)]
pub enum UpstreamError {
    #[error("上游超时")]
    Timeout,
    #[error("连接失败: {0}")]
    Connect(String),
    /// 上游返回非 2xx（status, body 原文截断 2KB）
    #[error("上游错误 {0}: {1}")]
    Status(u16, String),
    /// 上游凭证失效（token 过期/无效）：独立变体以便网关改判为 502
    /// `upstream_auth_failed`（不透出上游 401 原文）并触发 credential 守卫。
    #[error("上游凭证失效({0}): {1}")]
    AuthFailed(u16, String),
    #[error("响应读取失败: {0}")]
    BodyRead(String),
}

impl UpstreamError {
    /// 是否可重试（429/5xx/超时/连接失败；状态码列表来自 model_routes.retry_status_codes）。
    pub fn retryable(&self, codes: &[i32]) -> bool {
        match self {
            UpstreamError::Timeout | UpstreamError::Connect(_) => true,
            UpstreamError::Status(s, _) => codes.contains(&(*s as i32)),
            // 凭证失效重试同一上游必然同样失败（换凭证才有用），只做候选级转移
            UpstreamError::AuthFailed(..) => false,
            UpstreamError::BodyRead(_) => false,
        }
    }

    /// 客户端成因的 4xx（参数/资源错误）：换上游重打同样的 body 只会得到同样的
    /// 错误，还会在每个候选上产生计费——此类错误不故障转移。
    /// 注意 401/403 可能是候选级 Key 问题，仍可转移。
    pub fn client_causal(&self) -> bool {
        matches!(
            self,
            UpstreamError::Status(s, _) if matches!(s, 400 | 404 | 405 | 413 | 422)
        )
    }

    /// 凭证失效判定（token 失效四项之①）：返回 (状态码, 归一化错误码, 上游原文)。
    ///
    /// - 上游层已判定的 [`UpstreamError::AuthFailed`] 直接命中（devin 200+end 帧形态）；
    /// - 任意渠道的 401/403 视为**候选级**凭证问题（Key 失效/过期）；
    /// - 其余状态码再按错误文本兜底识别（如 400 体里带 `invalid_api_key`）。
    pub fn auth_failure(&self) -> Option<(u16, &'static str, &str)> {
        match self {
            UpstreamError::AuthFailed(s, msg) => Some((
                *s,
                crate::upstream::cred::classify(msg).unwrap_or("unauthenticated"),
                msg.as_str(),
            )),
            UpstreamError::Status(s, msg) => {
                if matches!(s, 401 | 403) {
                    return Some((
                        *s,
                        crate::upstream::cred::classify(msg).unwrap_or("unauthenticated"),
                        msg.as_str(),
                    ));
                }
                crate::upstream::cred::classify(msg).map(|code| (*s, code, msg.as_str()))
            }
            _ => None,
        }
    }
}

/// reqwest 连接池：按「代理/直连」组合分池（避免不同代理连接串用）。
pub struct ClientPools {
    /// 代理连接池（key 含代理配置摘要）；直连单独放 OnceLock，热路径免锁。
    inner: RwLock<HashMap<String, reqwest::Client>>,
    /// 直连客户端：成功与失败结果一并缓存（构建失败后每次请求都复用同一错误，
    /// 不再重复重建，也绝不 panic）。
    direct: OnceLock<Result<reqwest::Client, String>>,
}

impl ClientPools {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(HashMap::new()),
            direct: OnceLock::new(),
        }
    }

    /// 取上游对应的客户端：
    /// - use_proxy=false → 直连池；
    /// - use_proxy=true 且 proxy_id 指定 → 该代理池；
    /// - use_proxy=true 且 proxy_id 为空 → 跟随系统默认代理 default_proxy_id（空 = 直连）。
    ///
    /// 缓存键使用加载快照时预计算的代理 URL 摘要（代理修改后自动命中新键，不会沿用旧连接池）；
    /// 代理不存在/已禁用/URL 非法时直接返回直连客户端，不把直连结果缓存在代理键下。
    /// 客户端构建失败（TLS 后端/代理配置异常等）以 `Err(原因)` 返回，由调用方转成
    /// 上游错误或 ApiError——此前 build 用 `expect`，失败会让每个请求都 panic。
    pub fn client_for(
        &self,
        up: &UpstreamRow,
        snap: &Snapshot,
        default_proxy_id: &str,
    ) -> Result<reqwest::Client, String> {
        let proxy_row = if !up.use_proxy {
            None
        } else if let Some(pid) = up.proxy_id {
            snap.proxies.get(&pid)
        } else if !default_proxy_id.is_empty() {
            match Uuid::parse_str(default_proxy_id) {
                Ok(pid) => snap.proxies.get(&pid),
                Err(_) => {
                    tracing::warn!("无效默认代理 id `{default_proxy_id}`；回退直连");
                    None
                }
            }
        } else {
            None
        };

        let proxy = match proxy_row {
            Some(proxy) if proxy.enabled => proxy,
            Some(proxy) => {
                tracing::warn!("代理 `{}` 已禁用；回退直连", proxy.name);
                return self.direct_client();
            }
            None => {
                if up.use_proxy && up.proxy_id.is_some() {
                    tracing::warn!("代理未找到；回退直连");
                }
                return self.direct_client();
            }
        };

        let key = proxy.cache_key();
        if let Some(client) = self
            .inner
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .get(&key)
        {
            return Ok(client.clone());
        }
        let url = proxy.proxy_url();
        let built = match reqwest::Proxy::all(&url) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!("代理 `{}` URL 解析失败: {e}；回退直连", proxy.name);
                return self.direct_client();
            }
        };
        self.get_or_build(&key, Some(built))
    }

    /// 直连客户端（no_proxy 命中或代理不可用时使用），构建一次后无锁复用；
    /// 构建失败结果同样缓存（不会每次请求重复尝试构建）。
    pub fn direct_client(&self) -> Result<reqwest::Client, String> {
        self.direct.get_or_init(|| Self::build_client(None)).clone()
    }

    fn get_or_build(
        &self,
        key: &str,
        proxy: Option<reqwest::Proxy>,
    ) -> Result<reqwest::Client, String> {
        if let Some(c) = self
            .inner
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .get(key)
        {
            return Ok(c.clone());
        }
        let client = Self::build_client(proxy)?;
        let mut inner = self.inner.write().unwrap_or_else(|p| p.into_inner());
        Ok(inner
            .entry(key.to_string())
            .or_insert_with(|| client.clone())
            .clone())
    }

    fn build_client(proxy: Option<reqwest::Proxy>) -> Result<reqwest::Client, String> {
        crate::tls::ensure_crypto_provider();
        let mut b = reqwest::Client::builder()
            .pool_max_idle_per_host(32)
            .tcp_keepalive(Duration::from_secs(60))
            // 上游 API 不应依赖 3xx 跳转；禁跟随可避免重定向目标绕过地址校验。
            .redirect(reqwest::redirect::Policy::none())
            // 连接建立也必须有上限；请求级 timeout 只覆盖 send 后整体请求。
            .connect_timeout(Duration::from_secs(10));
        if let Some(p) = proxy {
            b = b.proxy(p);
        }
        b.build().map_err(|e| {
            let msg = format!("构建 reqwest Client 失败: {e}");
            tracing::error!("{msg}");
            msg
        })
    }
}

impl Default for ClientPools {
    fn default() -> Self {
        Self::new()
    }
}

/// `no_proxy` 匹配：命中 `lists` 中任一列表的任一规则（CIDR/域名/`*` 后缀通配）→ 返回 true（应直连）。
pub fn no_proxy_match<L: AsRef<[String]>>(lists: &[L], url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let host = parsed.host_str().unwrap_or_default();
    if host.is_empty() {
        return false;
    }
    lists.iter().any(|list| {
        list.as_ref()
            .iter()
            .any(|pat| no_proxy_pattern_match(pat, host))
    })
}

fn no_proxy_pattern_match(pattern: &str, host: &str) -> bool {
    let pat = pattern.trim();
    if pat.is_empty() {
        return false;
    }
    if pat.contains('/') {
        return cidr_match(host, pat);
    }
    if pat.contains('*') {
        return crate::routing::pattern_matches(pat, host);
    }
    // 域名：精确或子域
    let domain = pat.strip_prefix('.').unwrap_or(pat);
    let h = host.to_ascii_lowercase();
    let d = domain.to_ascii_lowercase();
    h == d || h.ends_with(&format!(".{d}"))
}

fn cidr_match(host: &str, cidr: &str) -> bool {
    let Ok(host_ip) = host.parse::<IpAddr>() else {
        return false;
    };
    let Some((net_str, prefix_str)) = cidr.split_once('/') else {
        return false;
    };
    let Ok(prefix) = prefix_str.parse::<u32>() else {
        return false;
    };
    let Ok(net_ip) = net_str.parse::<IpAddr>() else {
        return false;
    };
    match (host_ip, net_ip) {
        (IpAddr::V4(h), IpAddr::V4(n)) => {
            if prefix > 32 {
                return false;
            }
            let mask = if prefix == 0 {
                0u32
            } else {
                u32::MAX << (32 - prefix)
            };
            (u32::from(h) & mask) == (u32::from(n) & mask)
        }
        (IpAddr::V6(h), IpAddr::V6(n)) => {
            if prefix > 128 {
                return false;
            }
            ipv6_prefix_match(&h.octets(), &n.octets(), prefix)
        }
        _ => false,
    }
}

fn ipv6_prefix_match(h: &[u8; 16], n: &[u8; 16], prefix: u32) -> bool {
    let full_bytes = (prefix / 8) as usize;
    let rem_bits = prefix % 8;
    if h[..full_bytes] != n[..full_bytes] {
        return false;
    }
    if rem_bits > 0 {
        let mask = (0xffu8) << (8 - rem_bits);
        if h[full_bytes] & mask != n[full_bytes] & mask {
            return false;
        }
    }
    true
}

/// 协议 → 请求路径（相对 base_url，base_url 末尾斜杠已去除）。
/// gemini：/models/{model}:generateContent 或 :streamGenerateContent?alt=sse（model 用上游模型名）。
pub fn endpoint_path(p: Protocol, model: &str, stream: bool) -> String {
    match p {
        Protocol::OpenaiChat => "/chat/completions".to_string(),
        Protocol::OpenaiResponses => "/responses".to_string(),
        Protocol::Anthropic => "/messages".to_string(),
        Protocol::Gemini => {
            // 模型名作路径段需 URL 编码，防自定义模型名含 ?/&/# 污染查询串
            let enc = encode_path_segment(model);
            if stream {
                format!("/models/{enc}:streamGenerateContent?alt=sse")
            } else {
                format!("/models/{enc}:generateContent")
            }
        }
    }
}

/// URL 路径段百分号编码（media 图片端点复用）。
pub fn encode_path_segment_pub(s: &str) -> String {
    encode_path_segment(s)
}

/// URL 路径段百分号编码：保留 unreserved 与安全字符，其余 %XX。
fn encode_path_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b':' => {
                out.push(b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

/// Anthropic API 版本头的内置默认（官方按日期发版，可用 `gateway.anthropic_version`
/// 或渠道 `extra.anthropic_version` 覆盖，无需改代码）。
pub const ANTHROPIC_VERSION_FALLBACK: &str = "2023-06-01";

/// 应用协议鉴权头：
/// - openai_chat/openai_responses：Authorization: Bearer {key}
/// - anthropic：x-api-key + anthropic-version（取值见 `anthropic_version`，缺省用兜底常量）
/// - gemini：x-goog-api-key
///   api_key 为 None 时不设置（部分自建上游无需鉴权）。
pub fn apply_auth(
    headers: &mut reqwest::header::HeaderMap,
    p: Protocol,
    api_key: Option<&str>,
    anthropic_version: Option<&str>,
) {
    let Some(key) = api_key else { return };
    let set = |headers: &mut reqwest::header::HeaderMap, name: &'static str, value: &str| {
        match reqwest::header::HeaderValue::from_str(value) {
            Ok(v) => {
                headers.insert(name, v);
            }
            Err(e) => {
                // 不记录 key 原文，只提示非法凭证头，避免后续 401 被误判为凭证失效。
                tracing::warn!("上游凭证头 `{name}` 非法，未发送: {e}");
            }
        }
    };
    match p {
        Protocol::OpenaiChat | Protocol::OpenaiResponses => {
            set(headers, "authorization", &format!("Bearer {key}"));
        }
        Protocol::Anthropic => {
            set(headers, "x-api-key", key);
            let ver = anthropic_version
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(ANTHROPIC_VERSION_FALLBACK);
            set(headers, "anthropic-version", ver);
        }
        Protocol::Gemini => {
            set(headers, "x-goog-api-key", key);
        }
    }
}

/// 把客户端协议特性头带到目标上游。
///
/// 目前只处理 Anthropic 的 `anthropic-beta`（prompt caching、context editing 等能力
/// 由该头开启）；默认转发，渠道可用 `extra.forward_anthropic_beta=false` 关闭。
/// 管理员配置的 `extra.overrides.headers` 在调用方之后应用，仍可覆盖此值。
pub fn apply_client_feature_headers(
    headers: &mut reqwest::header::HeaderMap,
    inbound: &reqwest::header::HeaderMap,
    protocol: Protocol,
    forward_anthropic_beta: bool,
    forward_openai_beta: bool,
) {
    let (allowed, beta_header, forward) = match protocol {
        Protocol::Anthropic => (true, "anthropic-beta", forward_anthropic_beta),
        Protocol::OpenaiChat | Protocol::OpenaiResponses => {
            (true, "openai-beta", forward_openai_beta)
        }
        Protocol::Gemini => (false, "", false),
    };
    if !allowed || !forward {
        return;
    }
    if let Some(v) = inbound.get(beta_header) {
        headers.insert(beta_header, v.clone());
    }
}

/// 透传改写（就地修改 body）：
/// 1. 模型名重写（Gemini 在 URL 不在 body，跳过）；
/// 2. 请求体 add/set 覆盖（支持嵌套路径 "a.b.c"；set 覆盖已有、add 仅缺失时写入）。
pub fn rewrite_body(
    body: &mut serde_json::Value,
    upstream_model: Option<&str>,
    overrides: Option<&Overrides>,
) {
    if let Some(m) = upstream_model {
        body["model"] = serde_json::Value::String(m.to_string());
    }
    let Some(o) = overrides else { return };
    for (k, v) in &o.body.set {
        set_nested(body, k, v.clone());
    }
    for (k, v) in &o.body.add {
        add_nested(body, k, v.clone());
    }
}

fn set_nested(root: &mut serde_json::Value, path: &str, value: serde_json::Value) {
    let segs: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        return;
    }
    set_nested_segs(root, &segs, value);
}

fn set_nested_segs(cur: &mut serde_json::Value, segs: &[&str], value: serde_json::Value) {
    if segs.is_empty() {
        return;
    }
    // 数字路径段 = 数组索引（原实现把数组强转对象破坏请求结构）
    let next_is_index = segs.get(1).is_some_and(|s| s.parse::<usize>().is_ok());

    if segs.len() == 1 {
        match cur {
            serde_json::Value::Object(obj) => {
                obj.insert(segs[0].to_string(), value);
            }
            serde_json::Value::Array(arr) => {
                if let Ok(i) = segs[0].parse::<usize>() {
                    if i < arr.len() {
                        arr[i] = value;
                    } else {
                        tracing::warn!("body 覆盖路径 {segs:?} 数组越界，忽略该键");
                    }
                }
            }
            _ => {}
        }
        return;
    }

    match cur {
        serde_json::Value::Object(obj) => {
            let child = match obj.entry(segs[0].to_string()) {
                serde_json::map::Entry::Occupied(o) => o.into_mut(),
                serde_json::map::Entry::Vacant(v) => v.insert(if next_is_index {
                    serde_json::Value::Array(Default::default())
                } else {
                    serde_json::Value::Object(Default::default())
                }),
            };
            if child.is_array() && !next_is_index {
                // 现存数组上无法用非索引键写入 → 忽略，绝不把数组转成对象
                tracing::warn!("body 覆盖路径 `{}` 落在数组上且非索引段，忽略该键", segs[0]);
                return;
            }
            // 容器类型与下一段语义对齐（标量 → 容器只在确有路径时替换）
            if next_is_index && !child.is_array() {
                *child = serde_json::Value::Array(Default::default());
            } else if !next_is_index && !child.is_object() && !child.is_array() {
                *child = serde_json::Value::Object(Default::default());
            }
            set_nested_segs(child, &segs[1..], value);
        }
        serde_json::Value::Array(arr) => {
            // 路径落在数组上：首段必须是索引，否则语义不明 → 忽略不破坏
            if let Ok(i) = segs[0].parse::<usize>() {
                if i >= 4096 {
                    tracing::warn!("body 覆盖路径 `{}` 数组索引过大，忽略该键", segs[0]);
                    return;
                }
                if i >= arr.len() {
                    // 扩容到索引位；新元素用与下一段语义一致的默认容器（保证数组元素同构）
                    let fill = if next_is_index {
                        serde_json::Value::Array(Default::default())
                    } else {
                        serde_json::Value::Object(Default::default())
                    };
                    arr.resize_with(i + 1, || fill.clone());
                }
                set_nested_segs(&mut arr[i], &segs[1..], value);
            } else {
                tracing::warn!("body 覆盖路径 `{}` 落在数组上且非索引段，忽略该键", segs[0]);
            }
        }
        _ => {}
    }
}

fn add_nested(root: &mut serde_json::Value, path: &str, value: serde_json::Value) {
    let segs: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() || path_exists(root, &segs) {
        return;
    }
    set_nested_segs(root, &segs, value);
}

fn path_exists(cur: &serde_json::Value, segs: &[&str]) -> bool {
    if segs.is_empty() {
        return true;
    }
    let Some(next) = cur.get(segs[0]) else {
        return false;
    };
    path_exists(next, &segs[1..])
}

/// 请求头 add/set 覆盖（headers 为即将发往上游的头）。
pub fn apply_header_overrides(
    headers: &mut reqwest::header::HeaderMap,
    overrides: Option<&Overrides>,
) {
    let Some(o) = overrides else { return };
    for (k, v) in &o.headers.set {
        apply_header_one(headers, k, v, true);
    }
    for (k, v) in &o.headers.add {
        apply_header_one(headers, k, v, false);
    }
}

fn apply_header_one(
    headers: &mut reqwest::header::HeaderMap,
    name: &str,
    value: &serde_json::Value,
    overwrite: bool,
) {
    let Ok(hname) = reqwest::header::HeaderName::from_bytes(name.as_bytes()) else {
        tracing::warn!("无效请求头名 `{name}` 跳过覆盖");
        return;
    };
    // 禁止管理员配置覆盖 hop-by-hop 头，避免请求走私及连接语义混淆。
    // `Host` 由 reqwest/目标 URL 管理，Content-Length 由客户端根据 body 重算。
    const FORBIDDEN: &[&str] = &[
        "connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "host",
        "content-length",
    ];
    if FORBIDDEN
        .iter()
        .any(|&n| hname.as_str().eq_ignore_ascii_case(n))
    {
        tracing::warn!("禁止覆盖 hop-by-hop 请求头 `{name}`");
        return;
    }
    let value_str = header_value_str(value);
    let Ok(hval) = reqwest::header::HeaderValue::from_str(&value_str) else {
        tracing::warn!("无效请求头值 `{name}` 跳过覆盖");
        return;
    };
    if overwrite || !headers.contains_key(&hname) {
        headers.insert(hname, hval);
    }
}

fn header_value_str(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// 非流式上游响应体上限：防止异常/恶意上游用超大 JSON 打爆内存。
/// 请求侧已有 `gateway.max_body_mb`；响应侧独立取固定上限，超过即按 BodyRead 失败。
const MAX_NONSTREAM_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

/// 非 2xx 错误体只需展示片段；单独限制 2KB，避免错误响应本身消耗 64MiB。
const MAX_ERROR_BODY_BYTES: usize = 2048;

/// 读取错误响应体前缀：最多 2KB，不因上游声明超大 Content-Length 而失败。
async fn read_error_body(resp: reqwest::Response) -> Result<Vec<u8>, UpstreamError> {
    let mut stream = resp.bytes_stream();
    let mut out = Vec::with_capacity(MAX_ERROR_BODY_BYTES);
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| UpstreamError::BodyRead(e.to_string()))?;
        let remain = MAX_ERROR_BODY_BYTES.saturating_sub(out.len());
        if remain == 0 {
            break;
        }
        let take = remain.min(chunk.len());
        out.extend_from_slice(&chunk[..take]);
        if out.len() >= MAX_ERROR_BODY_BYTES {
            break;
        }
    }
    Ok(out)
}

/// 读取非流式响应体，边读边计数，绝不先 `bytes()` 全量读入。
async fn read_body_limited(resp: reqwest::Response) -> Result<Vec<u8>, UpstreamError> {
    read_response_bytes_limited(resp, MAX_NONSTREAM_RESPONSE_BYTES).await
}

/// 带字节上限读取任意响应体（流式累计，超出立即失败），供 unary/任务查询等共享。
pub(crate) async fn read_response_bytes_limited(
    resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, UpstreamError> {
    if let Some(len) = resp.content_length() {
        if len > max_bytes as u64 {
            return Err(UpstreamError::BodyRead(format!(
                "上游响应体超过上限 {} 字节（Content-Length={len}）",
                max_bytes
            )));
        }
    }
    let mut stream = resp.bytes_stream();
    let mut out: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| UpstreamError::BodyRead(e.to_string()))?;
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(UpstreamError::BodyRead(format!(
                "上游响应体超过上限 {} 字节",
                max_bytes
            )));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// 请求体形态：普通 Value，或纯透传时保留的原始 JSON 字节（零拷贝、免二次序列化）。
#[derive(Clone, Copy)]
pub enum RequestPayload<'a> {
    Json(&'a serde_json::Value),
    Raw(&'a Bytes),
}

/// 非流式上游调用：返回 (status, body JSON)。非 2xx → Err(Status)。
pub async fn execute_nonstream(
    client: &reqwest::Client,
    url: &str,
    headers: reqwest::header::HeaderMap,
    body: &serde_json::Value,
    timeout_ms: i32,
) -> Result<serde_json::Value, UpstreamError> {
    execute_nonstream_with_headers(client, url, headers, body, timeout_ms)
        .await
        .map(|(_, v)| v)
}

/// 同 [`execute_nonstream`]，同时返回上游响应头，供透传限流/请求 ID 等安全头。
pub async fn execute_nonstream_with_headers(
    client: &reqwest::Client,
    url: &str,
    headers: reqwest::header::HeaderMap,
    body: &serde_json::Value,
    timeout_ms: i32,
) -> Result<(reqwest::header::HeaderMap, serde_json::Value), UpstreamError> {
    execute_nonstream_with_headers_payload(
        client,
        url,
        headers,
        RequestPayload::Json(body),
        timeout_ms,
    )
    .await
}

/// 支持原始字节请求体的非流式执行版本。
pub async fn execute_nonstream_with_headers_payload(
    client: &reqwest::Client,
    url: &str,
    headers: reqwest::header::HeaderMap,
    payload: RequestPayload<'_>,
    timeout_ms: i32,
) -> Result<(reqwest::header::HeaderMap, serde_json::Value), UpstreamError> {
    let resp = post_payload(client, url, headers, payload, timeout_ms).await?;
    let status = resp.status();
    let resp_headers = resp.headers().clone();
    let bytes = if status.is_success() {
        read_body_limited(resp).await?
    } else {
        read_error_body(resp).await?
    };
    if !status.is_success() {
        return Err(UpstreamError::Status(
            status.as_u16(),
            crate::text::truncate_bytes_lossy(&bytes, 2048),
        ));
    }
    let value =
        serde_json::from_slice(&bytes).map_err(|e| UpstreamError::BodyRead(e.to_string()))?;
    Ok((resp_headers, value))
}

/// 连通性测试统一返回体（预设接入、上游 test、代理 test 共用）：
/// 有响应 → `{ok: status<500, status, latency_ms}`；连不上 → `{ok:false, latency_ms, error}`。
pub fn probe_ok_json(status: u16, latency_ms: u64) -> serde_json::Value {
    serde_json::json!({ "ok": status < 500, "status": status, "latency_ms": latency_ms })
}

/// 见 [`probe_ok_json`]：连接层失败（超时/DNS/代理错误）。
pub fn probe_err_json(latency_ms: u64, error: impl std::fmt::Display) -> serde_json::Value {
    serde_json::json!({ "ok": false, "latency_ms": latency_ms, "error": error.to_string() })
}

/// 流式上游调用：建立 SSE 连接，返回响应（调用方随后消费 body bytes_stream）。
/// 首字节前的失败表现为返回 Err（可重试/故障转移）；首字节后的失败由流自然断流表达。
/// 支持原始字节请求体（纯透传零拷贝）或 JSON Value。
///
/// `timeout_ms`（>0）只约束「建连 + 等待响应头」阶段，**不是**整条流的总超时：
/// reqwest 的请求级 timeout 覆盖响应体读取，会把正常长流硬切断（默认 600s 即断）。
/// 流建立后的读空闲超时由调用方用 [`StreamSource::with_idle_timeout`] 施加。
pub async fn execute_stream_payload(
    client: &reqwest::Client,
    url: &str,
    headers: reqwest::header::HeaderMap,
    payload: RequestPayload<'_>,
    timeout_ms: i32,
    on_headers: Option<&(dyn Fn(&reqwest::header::HeaderMap) + Send + Sync)>,
) -> Result<reqwest::Response, UpstreamError> {
    let resp = post_stream_payload(client, url, headers, payload, timeout_ms).await?;
    let status = resp.status();
    if let Some(cb) = on_headers {
        cb(resp.headers());
    }
    if !status.is_success() {
        let bytes = read_error_body(resp).await?;
        return Err(UpstreamError::Status(
            status.as_u16(),
            crate::text::truncate_bytes_lossy(&bytes, 2048),
        ));
    }
    Ok(resp)
}

async fn post_payload(
    client: &reqwest::Client,
    url: &str,
    headers: reqwest::header::HeaderMap,
    payload: RequestPayload<'_>,
    timeout_ms: i32,
) -> Result<reqwest::Response, UpstreamError> {
    let has_content_type = headers.contains_key(reqwest::header::CONTENT_TYPE);
    let mut req = client.post(url).headers(headers);
    req = match payload {
        RequestPayload::Json(body) => req.json(body),
        RequestPayload::Raw(bytes) => {
            let mut r = req;
            if !has_content_type {
                r = r.header(reqwest::header::CONTENT_TYPE, "application/json");
            }
            r.body(bytes.clone())
        }
    };
    if timeout_ms > 0 {
        req = req.timeout(Duration::from_millis(timeout_ms as u64));
    }
    match req.send().await {
        Ok(resp) => Ok(resp),
        Err(e) if e.is_timeout() => Err(UpstreamError::Timeout),
        Err(e) if e.is_connect() => Err(UpstreamError::Connect(e.to_string())),
        Err(e) => Err(UpstreamError::Connect(e.to_string())),
    }
}

/// 流式请求发送：`header_timeout_ms` 只覆盖「建连 + 响应头」阶段（超时取消请求），
/// 不给 reqwest 设请求级 timeout——否则响应体读取被总超时连带掐断，长流无法完成。
async fn post_stream_payload(
    client: &reqwest::Client,
    url: &str,
    headers: reqwest::header::HeaderMap,
    payload: RequestPayload<'_>,
    header_timeout_ms: i32,
) -> Result<reqwest::Response, UpstreamError> {
    // timeout_ms=0：reqwest 侧不设总超时
    let fut = post_payload(client, url, headers, payload, 0);
    if header_timeout_ms > 0 {
        match tokio::time::timeout(Duration::from_millis(header_timeout_ms as u64), fut).await {
            Ok(r) => r,
            // 超时取消请求，与 reqwest 超时同一语义（可重试/故障转移）
            Err(_) => Err(UpstreamError::Timeout),
        }
    } else {
        fut.await
    }
}

/// 改写单条 SSE data 载荷并重新编码为 SSE 事件。
/// - "[DONE]" 原样放行；JSON 解析成功则改写顶层 `model`（存在才改，回写网关模型名）；
/// - `id` 不改写（策略固化：透传/转换一律保真上游 id——非流式与转换路径
///   本来就不改 id，且 Anthropic/Responses 的 id 嵌套在 message/response 对象内够不到；
///   请求关联走 X-Request-Id 头，无需改写载荷 id）；
/// - 解析失败原样放行。
pub fn rewrite_sse_payload(data: &str, model: &str) -> String {
    if data.trim() == "[DONE]" {
        return encode_typed_event(data);
    }
    match serde_json::from_str::<serde_json::Value>(data) {
        Ok(mut v) => {
            let mut changed = false;
            if let Some(obj) = v.as_object_mut() {
                if let Some(cur) = obj.get("model") {
                    if cur.as_str() != Some(model) {
                        obj.insert(
                            "model".to_string(),
                            serde_json::Value::String(model.to_string()),
                        );
                        changed = true;
                    }
                }
                // 嵌套改写：Anthropic 事件 model 在 message 内、
                // Responses 在 response 内——顶层够不到会泄漏上游模型名。
                for key in ["message", "response"] {
                    if let Some(inner) = obj.get_mut(key).and_then(|m| m.as_object_mut()) {
                        if let Some(cur) = inner.get("model") {
                            if cur.as_str() != Some(model) {
                                inner.insert(
                                    "model".to_string(),
                                    serde_json::Value::String(model.to_string()),
                                );
                                changed = true;
                            }
                        }
                    }
                }
            }
            let event = v.get("type").and_then(|t| t.as_str());
            if changed {
                encode_typed_event_with_type(&v.to_string(), event)
            } else {
                // 上游回传模型名已与网关模型一致：直接用原始 data 重编码，避免整条 JSON 重新序列化。
                encode_typed_event_with_type(data, event)
            }
        }
        Err(_) => encode_typed_event(data),
    }
}

/// 上游流式响应体：HTTP SSE 或 WS 事件转 SSE 字节流（codex 渠道）。
pub enum StreamSource {
    Http(reqwest::Response),
    Bytes(ByteStream),
}

/// 上游字节流（错误以 `String` 表达，便于 HTTP/WS 两条来源统一）。
pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, String>> + Send + 'static>>;

impl StreamSource {
    /// 统一为字节流：HTTP 响应体错误转字符串，保持 SSE 解析入口单一。
    pub fn into_byte_stream(self) -> ByteStream {
        match self {
            StreamSource::Http(resp) => {
                Box::pin(resp.bytes_stream().map(|r| r.map_err(|e| e.to_string())))
            }
            StreamSource::Bytes(s) => s,
        }
    }

    /// 附加「读空闲超时」：每次等待下一块数据超过 `idle` 即报错断流（总时长不限，
    /// 长流不会被硬切）。`idle = None` 时原样返回（不设超时）。
    pub fn with_idle_timeout(self, idle: Option<Duration>) -> StreamSource {
        match idle {
            Some(d) => StreamSource::Bytes(idle_timeout_stream(self.into_byte_stream(), d)),
            None => self,
        }
    }
}

/// 给字节流套一层读空闲超时：单次 `next()` 超过 `idle` 无数据即产出一个 `Err`
/// 并结束流（上游卡死不再无限等待；正常长流每有数据就重置计时，不受影响）。
pub fn idle_timeout_stream(inner: ByteStream, idle: Duration) -> ByteStream {
    struct St {
        inner: ByteStream,
        idle: Duration,
        done: bool,
    }
    Box::pin(stream::unfold(
        St {
            inner,
            idle,
            done: false,
        },
        |mut st| async move {
            if st.done {
                return None;
            }
            match tokio::time::timeout(st.idle, st.inner.next()).await {
                Ok(Some(item)) => Some((item, st)),
                Ok(None) => None,
                Err(_) => {
                    st.done = true;
                    Some((
                        Err(format!(
                            "上游流读取空闲超时（{}s 无数据）",
                            st.idle.as_secs()
                        )),
                        st,
                    ))
                }
            }
        },
    ))
}

/// 透传 SSE 改写流：把上游字节流解析为 SSE 事件，改写每个 chunk JSON 的
/// `model`（回写网关模型名），`id` 及其余字段原样透传；
/// 单行解析失败该行原样放行，不中断流。
pub fn sse_passthrough_stream(
    src: StreamSource,
    gateway_model: String,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static {
    let state = PassthroughState {
        stream: src.into_byte_stream(),
        parser: SseParser::new(),
        queue: VecDeque::new(),
        done: false,
        gateway_model,
    };
    stream::unfold(state, |mut st| async move {
        while st.queue.is_empty() && !st.done {
            match st.stream.next().await {
                Some(Ok(bytes)) => {
                    for ev in st.parser.feed(&bytes) {
                        let out = rewrite_sse_payload(&ev, &st.gateway_model);
                        st.queue.push_back(Ok(Bytes::from(out.into_bytes())));
                    }
                }
                Some(Err(e)) => {
                    st.done = true;
                    for ev in st.parser.finish() {
                        let out = rewrite_sse_payload(&ev, &st.gateway_model);
                        st.queue.push_back(Ok(Bytes::from(out.into_bytes())));
                    }
                    st.queue
                        .push_back(Err(std::io::Error::other(e.to_string())));
                }
                None => {
                    st.done = true;
                    for ev in st.parser.finish() {
                        let out = rewrite_sse_payload(&ev, &st.gateway_model);
                        st.queue.push_back(Ok(Bytes::from(out.into_bytes())));
                    }
                }
            }
        }
        st.queue.pop_front().map(|item| (item, st))
    })
}

struct PassthroughState {
    stream: ByteStream,
    parser: SseParser,
    queue: VecDeque<Result<Bytes, std::io::Error>>,
    done: bool,
    gateway_model: String,
}

/// 转换 SSE 流：上游协议事件 → IR chunk → 入口协议事件编码。
/// 降级项无法跨流回传响应头（首字节已发），只记 warning 日志。
pub fn sse_convert_stream(
    src: StreamSource,
    from: Protocol,
    to: Protocol,
    gateway_model: String,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static {
    let state = ConvertState {
        stream: src.into_byte_stream(),
        parser: SseParser::new(),
        queue: VecDeque::new(),
        done: false,
        from,
        to,
        gateway_model,
        from_state: AnyStreamState::new(from),
        to_state: AnyStreamState::new(to),
        ctx: ConvCtx::new(),
    };
    stream::unfold(state, |mut st| async move {
        while st.queue.is_empty() && !st.done {
            match st.stream.next().await {
                Some(Ok(bytes)) => {
                    for ev in st.parser.feed(&bytes) {
                        process_convert_frame(&mut st, &ev);
                    }
                }
                Some(Err(e)) => {
                    st.done = true;
                    for ev in st.parser.finish() {
                        process_convert_frame(&mut st, &ev);
                    }
                    // 先补协议内失败终止帧再断流（此前客户端只见截断，
                    // 与 Anthropic/Responses 带内错误帧语义不一致）。
                    match crate::protocol::stream_fail_end(st.to, &mut st.to_state, &mut st.ctx) {
                        Ok(events) => {
                            for ev in events {
                                st.queue.push_back(Ok(Bytes::from(
                                    encode_typed_event(&ev).into_bytes(),
                                )));
                            }
                        }
                        Err(fe) => tracing::warn!("失败终止帧生成失败: {fe}"),
                    }
                    log_degraded(&st.ctx);
                    st.queue
                        .push_back(Err(std::io::Error::other(e.to_string())));
                }
                None => {
                    st.done = true;
                    for ev in st.parser.finish() {
                        process_convert_frame(&mut st, &ev);
                    }
                    // 终止事件（OpenAI [DONE] / Anthropic message_stop / Responses completed / Gemini 无）
                    match stream_end(st.to, &mut st.to_state, &mut st.ctx) {
                        Ok(events) => {
                            for ev in events {
                                st.queue.push_back(Ok(Bytes::from(
                                    encode_typed_event(&ev).into_bytes(),
                                )));
                            }
                        }
                        Err(e) => tracing::warn!("转换终止事件失败: {e}"),
                    }
                    log_degraded(&st.ctx);
                }
            }
        }
        st.queue.pop_front().map(|item| (item, st))
    })
}

struct ConvertState {
    stream: ByteStream,
    parser: SseParser,
    queue: VecDeque<Result<Bytes, std::io::Error>>,
    done: bool,
    from: Protocol,
    to: Protocol,
    gateway_model: String,
    from_state: AnyStreamState,
    to_state: AnyStreamState,
    /// 跨帧累积降级项，流结束统一记一次日志（避免每帧刷 warn）。
    ctx: ConvCtx,
}

fn process_convert_frame(st: &mut ConvertState, data: &str) {
    match chunk_to_ir(st.from, data, &mut st.from_state, &mut st.ctx) {
        Ok(Some(mut chunk)) => {
            // 回写网关模型名（上游模型名泄漏 / Gemini 源空 model）
            chunk.model = st.gateway_model.clone();
            match chunk_from_ir(st.to, &chunk, &mut st.to_state, &mut st.ctx) {
                Ok(events) => {
                    for ev in events {
                        st.queue
                            .push_back(Ok(Bytes::from(encode_typed_event(&ev).into_bytes())));
                    }
                }
                Err(e) => tracing::warn!("转换帧写 IR→输出失败: {e}"),
            }
        }
        Ok(None) => {}
        Err(e) => tracing::warn!("转换帧解析失败: {e}"),
    }
}

fn log_degraded(ctx: &ConvCtx) {
    if !ctx.degraded.is_empty() {
        tracing::warn!(
            "转换降级字段: {}",
            ctx.degraded_header().unwrap_or_default()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{Overrides, ProxyRow};
    use crate::protocol::ir::Protocol;
    use reqwest::header::HeaderMap;
    use serde_json::json;

    #[test]
    fn cidr_rejects_private_and_handles_boundaries() {
        assert!(cidr_match("127.0.0.1", "127.0.0.0/8"));
        assert!(cidr_match("10.255.255.255", "10.0.0.0/8"));
        assert!(!cidr_match("192.168.1.1", "10.0.0.0/8"));
        assert!(cidr_match("::1", "::1/128"));
        assert!(cidr_match("2001:db8::1", "2001:db8::/32"));
        assert!(!cidr_match("2001:db9::1", "2001:db8::/32"));
        assert!(!cidr_match("127.0.0.1", "127.0.0.0/33"));
        assert!(!cidr_match("127.0.0.1", "127.0.0.0/not-a-prefix"));
    }

    #[test]
    fn retryable_timeout_connect_always_true() {
        assert!(UpstreamError::Timeout.retryable(&[]));
        assert!(UpstreamError::Connect("x".into()).retryable(&[]));
    }

    #[test]
    fn retryable_status_uses_codes() {
        let codes = [429, 500, 502, 503];
        assert!(UpstreamError::Status(429, "".into()).retryable(&codes));
        assert!(UpstreamError::Status(503, "".into()).retryable(&codes));
        assert!(!UpstreamError::Status(400, "".into()).retryable(&codes));
        assert!(!UpstreamError::BodyRead("x".into()).retryable(&codes));
    }

    #[test]
    fn endpoint_path_variant() {
        assert_eq!(
            endpoint_path(Protocol::OpenaiChat, "m", false),
            "/chat/completions"
        );
        assert_eq!(
            endpoint_path(Protocol::OpenaiResponses, "m", false),
            "/responses"
        );
        assert_eq!(endpoint_path(Protocol::Anthropic, "m", false), "/messages");
        assert_eq!(
            endpoint_path(Protocol::Gemini, "m", false),
            "/models/m:generateContent"
        );
        assert_eq!(
            endpoint_path(Protocol::Gemini, "m", true),
            "/models/m:streamGenerateContent?alt=sse"
        );
    }

    #[test]
    fn set_nested_preserves_arrays_by_index() {
        // 数组索引路径不再把数组强转对象
        let mut body = serde_json::json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "ok"}
            ],
            "temperature": 1.0
        });
        set_nested(&mut body, "messages.0.content", serde_json::json!("hello"));
        assert_eq!(body["messages"][0]["content"], "hello");
        assert!(body["messages"].is_array());
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);

        // 数组不存在时按索引创建（元素用对象容器）
        let mut body2 = serde_json::json!({});
        set_nested(&mut body2, "items.2.name", serde_json::json!("x"));
        assert_eq!(body2["items"].as_array().unwrap().len(), 3);
        assert_eq!(body2["items"][2]["name"], "x");
        assert!(body2["items"][0].is_object());

        // 现存数组上使用非索引键 → 忽略且不破坏
        let mut body3 = serde_json::json!({ "messages": [{ "role": "user" }] });
        set_nested(&mut body3, "messages.role", serde_json::json!("system"));
        assert!(body3["messages"].is_array());
        assert_eq!(body3["messages"][0]["role"], "user");

        // 深层：数组中元素内嵌数组
        let mut body4 = serde_json::json!({ "list": [[1, 2], [3]] });
        set_nested(&mut body4, "list.1.0", serde_json::json!(9));
        assert_eq!(body4["list"][1][0], 9);
    }

    #[test]
    fn apply_auth_openai() {
        let mut h = HeaderMap::new();
        apply_auth(&mut h, Protocol::OpenaiChat, Some("sk-1"), None);
        assert_eq!(
            h.get("authorization").unwrap().to_str().unwrap(),
            "Bearer sk-1"
        );
        apply_auth(&mut h, Protocol::OpenaiResponses, Some("sk-2"), None);
        assert_eq!(
            h.get("authorization").unwrap().to_str().unwrap(),
            "Bearer sk-2"
        );
    }

    #[test]
    fn apply_auth_anthropic() {
        let mut h = HeaderMap::new();
        apply_auth(&mut h, Protocol::Anthropic, Some("key"), None);
        assert_eq!(h.get("x-api-key").unwrap().to_str().unwrap(), "key");
        assert_eq!(
            h.get("anthropic-version").unwrap().to_str().unwrap(),
            ANTHROPIC_VERSION_FALLBACK
        );
        // 可配置版本（全局设置或渠道 extra）覆盖兜底值
        apply_auth(&mut h, Protocol::Anthropic, Some("key"), Some("2026-10-21"));
        assert_eq!(
            h.get("anthropic-version").unwrap().to_str().unwrap(),
            "2026-10-21"
        );
        // 空串视为未配置，回退兜底值
        apply_auth(&mut h, Protocol::Anthropic, Some("key"), Some("  "));
        assert_eq!(
            h.get("anthropic-version").unwrap().to_str().unwrap(),
            ANTHROPIC_VERSION_FALLBACK
        );
    }

    #[test]
    fn apply_auth_gemini() {
        let mut h = HeaderMap::new();
        apply_auth(&mut h, Protocol::Gemini, Some("gkey"), None);
        assert_eq!(h.get("x-goog-api-key").unwrap().to_str().unwrap(), "gkey");
    }

    #[test]
    fn client_anthropic_beta_is_forwarded_and_can_be_disabled() {
        let mut inbound = reqwest::header::HeaderMap::new();
        inbound.insert(
            "anthropic-beta",
            "prompt-caching-2024-07-31".parse().unwrap(),
        );
        let mut out = reqwest::header::HeaderMap::new();
        apply_client_feature_headers(&mut out, &inbound, Protocol::Anthropic, true, true);
        assert_eq!(
            out.get("anthropic-beta").unwrap(),
            "prompt-caching-2024-07-31"
        );
        // 非 Anthropic 目标不转发
        let mut out = reqwest::header::HeaderMap::new();
        apply_client_feature_headers(&mut out, &inbound, Protocol::OpenaiChat, true, true);
        assert!(out.get("anthropic-beta").is_none());
        // 渠道可关闭
        let mut out = reqwest::header::HeaderMap::new();
        apply_client_feature_headers(&mut out, &inbound, Protocol::Anthropic, false, true);
        assert!(out.get("anthropic-beta").is_none());

        // OpenAI 目标转发 openai-beta，不转发 anthropic-beta
        let mut inbound = reqwest::header::HeaderMap::new();
        inbound.insert("openai-beta", "responses=experimental".parse().unwrap());
        inbound.insert("anthropic-beta", "prompt-caching".parse().unwrap());
        let mut out = reqwest::header::HeaderMap::new();
        apply_client_feature_headers(&mut out, &inbound, Protocol::OpenaiResponses, true, true);
        assert_eq!(out.get("openai-beta").unwrap(), "responses=experimental");
        assert!(out.get("anthropic-beta").is_none());
    }

    #[test]
    fn apply_auth_none_key_skips() {
        let mut h = HeaderMap::new();
        apply_auth(&mut h, Protocol::OpenaiChat, None, None);
        apply_auth(&mut h, Protocol::Gemini, None, None);
        assert!(h.is_empty());
    }

    #[test]
    fn rewrite_body_model_and_set() {
        let mut b = json!({ "model": "old", "temperature": 0 });
        let overrides: Overrides = serde_json::from_value(json!({
            "body": { "set": { "a": 1, "b.c": "x", "d.e.f": [1, 2] } }
        }))
        .unwrap();
        rewrite_body(&mut b, Some("new-model"), Some(&overrides));
        assert_eq!(b["model"], json!("new-model"));
        assert_eq!(b["a"], json!(1));
        assert_eq!(b["b"]["c"], json!("x"));
        assert_eq!(b["d"]["e"]["f"], json!([1, 2]));
    }

    #[test]
    fn rewrite_body_set_overwrites_nested() {
        let mut b = json!({ "b": { "c": "old" } });
        let overrides: Overrides = serde_json::from_value(json!({
            "body": { "set": { "b.c": "new" } }
        }))
        .unwrap();
        rewrite_body(&mut b, None, Some(&overrides));
        assert_eq!(b["b"]["c"], json!("new"));
    }

    #[test]
    fn rewrite_body_add_only_when_missing() {
        let mut b = json!({ "a": 1, "b": { "c": 2 } });
        let overrides: Overrides = serde_json::from_value(json!({
            "body": { "add": { "a": 99, "b.c": 99, "x.y": 5 } }
        }))
        .unwrap();
        rewrite_body(&mut b, None, Some(&overrides));
        // 已存在 → 不改
        assert_eq!(b["a"], json!(1));
        assert_eq!(b["b"]["c"], json!(2));
        // 缺失 → 写
        assert_eq!(b["x"]["y"], json!(5));
    }

    #[test]
    fn auth_failure_classification() {
        // 上游层已判定（devin 200+end 帧）→ 直接命中，错误码归一化
        let e = UpstreamError::AuthFailed(200, "unauthenticated: Invalid token".into());
        assert_eq!(
            e.auth_failure().map(|(s, c, _)| (s, c)),
            Some((200, "unauthenticated"))
        );
        assert!(!e.retryable(&[401, 429]));
        assert!(!e.client_causal());
        // 任意渠道 401/403 → 候选级凭证问题
        let e = UpstreamError::Status(403, "forbidden".into());
        assert_eq!(
            e.auth_failure().map(|(s, c, _)| (s, c)),
            Some((403, "unauthenticated"))
        );
        // 4xx 体里的鉴权错误码兜底识别
        let e = UpstreamError::Status(400, r#"{"error":{"code":"invalid_api_key"}}"#.into());
        assert_eq!(e.auth_failure().map(|(_, c, _)| c), Some("invalid_api_key"));
        // 普通上游错误不误判
        assert!(UpstreamError::Status(500, "internal error".into())
            .auth_failure()
            .is_none());
        assert!(UpstreamError::Timeout.auth_failure().is_none());
    }

    #[test]
    fn apply_header_overrides_set_and_add() {
        let mut h = HeaderMap::new();
        h.insert("x-existing", "v".parse().unwrap());
        let overrides: Overrides = serde_json::from_value(json!({
            "headers": {
                "set": { "x-existing": "n", "x-new": "y" },
                "add": { "x-existing": "ignored", "x-only-add": "z" }
            }
        }))
        .unwrap();
        apply_header_overrides(&mut h, Some(&overrides));
        assert_eq!(h.get("x-existing").unwrap().to_str().unwrap(), "n");
        assert_eq!(h.get("x-new").unwrap().to_str().unwrap(), "y");
        assert_eq!(h.get("x-only-add").unwrap().to_str().unwrap(), "z");
    }

    #[test]
    fn apply_header_overrides_bad_name_skipped() {
        let mut h = HeaderMap::new();
        let overrides: Overrides = serde_json::from_value(json!({
            "headers": { "set": { "bad name": "x", "ok": "1" } }
        }))
        .unwrap();
        apply_header_overrides(&mut h, Some(&overrides));
        assert!(h.get("bad name").is_none());
        assert_eq!(h.get("ok").unwrap().to_str().unwrap(), "1");
    }

    #[test]
    fn no_proxy_match_forms() {
        // CIDR
        assert!(no_proxy_match(
            &[vec!["10.0.0.0/8".into()]],
            "http://10.1.2.3/x"
        ));
        assert!(!no_proxy_match(
            &[vec!["10.0.0.0/8".into()]],
            "http://192.168.1.1/x"
        ));
        // 域名（含子域）
        assert!(no_proxy_match(
            &[vec!["example.com".into()]],
            "https://api.example.com/x"
        ));
        assert!(no_proxy_match(
            &[vec!["example.com".into()]],
            "https://example.com/x"
        ));
        assert!(!no_proxy_match(
            &[vec!["example.com".into()]],
            "https://badexample.com/x"
        ));
        // * 后缀通配
        assert!(no_proxy_match(
            &[vec!["*.example.com".into()]],
            "https://a.example.com/x"
        ));
        assert!(!no_proxy_match(
            &[vec!["*.example.com".into()]],
            "https://example.com/x"
        ));
        // 多列表取并集
        assert!(no_proxy_match(
            &[vec!["a.com".into()], vec!["b.com".into()]],
            "https://sub.b.com/x"
        ));
    }

    #[test]
    fn rewrite_sse_payload_core() {
        // 模型存在 → 改写为网关模型名；id 保真不改写（策略固化）
        let out = rewrite_sse_payload(r#"{"model":"m1","id":"r1","choices":[]}"#, "gm");
        assert!(out.starts_with("data: "));
        let v: serde_json::Value =
            serde_json::from_str(out.trim_start_matches("data: ").trim_end()).unwrap();
        assert_eq!(v["model"], json!("gm"));
        assert_eq!(v["id"], json!("r1"));
        // 无 model/id → 不改
        let out2 = rewrite_sse_payload(r#"{"choices":[]}"#, "gm");
        let v2: serde_json::Value =
            serde_json::from_str(out2.trim_start_matches("data: ").trim_end()).unwrap();
        assert!(v2.get("model").is_none());
        assert!(v2.get("id").is_none());
        // [DONE] 原样
        assert_eq!(rewrite_sse_payload("[DONE]", "gm"), "data: [DONE]\n\n");
        // 解析失败原样放行
        assert_eq!(rewrite_sse_payload("not-json", "gm"), "data: not-json\n\n");
    }

    #[test]
    fn sse_rewrite_preserves_official_tool_events() {
        let data = r#"{"type":"response.output_item.added","response":{"model":"up"},"item":{"type":"web_search_call","id":"ws_1","action":{"type":"search","query":"nextapi"}}}"#;
        let out = rewrite_sse_payload(data, "gateway-model");
        let payload = out
            .lines()
            .find_map(|l| l.strip_prefix("data: "))
            .expect("应有 data 行");
        let v: serde_json::Value = serde_json::from_str(payload).unwrap();
        assert_eq!(v["response"]["model"], json!("gateway-model"));
        assert_eq!(v["item"]["type"], json!("web_search_call"));
        assert_eq!(v["item"]["action"]["query"], json!("nextapi"));
    }

    #[test]
    fn client_for_direct_without_proxy() {
        let pools = ClientPools::new();
        let mut up = make_upstream();
        up.use_proxy = false;
        let snap = Snapshot::default();
        let c = pools
            .client_for(&up, &snap, "")
            .expect("直连客户端应构建成功");
        // 直连：无代理也能构建
        drop(c.post("http://127.0.0.1:1").send());
    }

    #[test]
    fn client_for_proxy_by_id() {
        let pools = ClientPools::new();
        let pid = Uuid::new_v4();
        let proxy = ProxyRow {
            id: pid,
            name: "p".into(),
            kind: "http".into(),
            host: "127.0.0.1".into(),
            port: 8080,
            username: None,
            password_plain: None,
            no_proxy: vec![],
            enabled: true,
            derived: Default::default(),
        };
        let mut proxies = HashMap::new();
        proxies.insert(pid, std::sync::Arc::new(proxy));
        let snap = Snapshot {
            proxies: std::sync::Arc::new(proxies),
            ..Default::default()
        };
        let mut up = make_upstream();
        up.use_proxy = true;
        up.proxy_id = Some(pid);
        let c = pools
            .client_for(&up, &snap, "")
            .expect("代理客户端应构建成功");
        drop(c.post("http://127.0.0.1:1").send());
    }

    #[test]
    fn client_for_proxy_fallback_direct() {
        let pools = ClientPools::new();
        let mut up = make_upstream();
        up.use_proxy = true;
        up.proxy_id = Some(Uuid::new_v4()); // 不存在
        let snap = Snapshot::default();
        let c = pools
            .client_for(&up, &snap, "")
            .expect("代理缺失时回退直连，应构建成功");
        // 构建直连客户端（关键是不 panic）
        drop(c.post("http://127.0.0.1:1").send());
    }

    /// 读空闲超时：有数据照常转发，静默超过 idle 即产出一个 Err 并结束流
    /// （上游卡死不再无限等待；长流只要持续有数据就不会被切）。
    #[tokio::test]
    async fn idle_timeout_stream_errors_when_silent() {
        let inner: ByteStream = Box::pin(stream::unfold(0usize, |n| async move {
            if n == 0 {
                return Some((Ok(Bytes::from_static(b"a")), 1usize));
            }
            // 之后永不产出数据：模拟上游卡死
            std::future::pending::<()>().await;
            None
        }));
        let mut s = idle_timeout_stream(inner, Duration::from_millis(30));
        assert_eq!(
            s.next().await.expect("首块应有数据").expect("首块应成功"),
            Bytes::from_static(b"a")
        );
        let err = s
            .next()
            .await
            .expect("应有一个错误项")
            .expect_err("应为 Err");
        assert!(err.contains("空闲超时"), "错误信息应说明空闲超时: {err}");
        assert!(s.next().await.is_none(), "错误后流应结束");
    }

    /// idle = None 时不包装（不设读空闲超时）。
    #[tokio::test]
    async fn with_idle_timeout_none_keeps_stream() {
        let inner: ByteStream = Box::pin(stream::iter(vec![Ok(Bytes::from_static(b"x"))]));
        let src = StreamSource::Bytes(inner).with_idle_timeout(None);
        let mut s = src.into_byte_stream();
        assert_eq!(
            s.next().await.expect("应有数据").expect("应成功"),
            Bytes::from_static(b"x")
        );
        assert!(s.next().await.is_none());
    }

    fn make_upstream() -> UpstreamRow {
        UpstreamRow {
            id: Uuid::new_v4(),
            name: "up".into(),
            kind: "openai".into(),
            base_url: "http://127.0.0.1".into(),
            api_key_plain: None,
            oauth_plain: None,
            balance_key_plain: None,
            protocols: vec!["openai_chat".into()],
            enabled: true,
            timeout_ms: 30000,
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
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        }
        .with_derived()
    }
}
