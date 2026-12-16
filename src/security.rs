//! 安全响应头与管理接口缓存策略。
//!
//! 目标是最小且不破坏现有部署：
//! - 所有响应补 `X-Content-Type-Options` / `X-Frame-Options` / `Referrer-Policy`
//!   / `Permissions-Policy` / CSP（禁止嵌入/object/form 外跳，script-src 仅同源
//!   bundle 与首屏主题脚本哈希；连接/样式仍允许跨域部署所需的来源）；
//! - `/api/*` 与健康探针统一 `Cache-Control: no-store`，避免管理数据与登录 token
//!   被浏览器或中间缓存保存；
//! - 反向代理已终止 TLS（`X-Forwarded-Proto: https`）时补 HSTS。HSTS 在 HTTP
//!   响应上会被浏览器忽略，因此这里不额外信任客户端头；直连 HTTP 不会生效。

use axum::{
    extract::{ConnectInfo, Request, State},
    http::{
        header::{
            CACHE_CONTROL, REFERRER_POLICY, STRICT_TRANSPORT_SECURITY, X_CONTENT_TYPE_OPTIONS,
            X_FRAME_OPTIONS,
        },
        HeaderMap, HeaderName, HeaderValue,
    },
    middleware::Next,
    response::Response,
};
use std::net::SocketAddr;
use std::sync::Arc;

use crate::state::AppState;

/// CSP：script-src 只允许同源 bundle 与内嵌 index.html 中首屏主题脚本的 sha256。
/// 哈希在首次请求时从 `web/dist/index.html` 计算，避免页面改动后硬编码哈希失效导致白屏；
/// rust-embed 本身已要求该产物存在。
fn csp() -> &'static str {
    static CSP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CSP.get_or_init(|| {
        let html = include_str!("../web/dist/index.html");
        let hash = html
            .find("<script>")
            .and_then(|start| {
                let body = &html[start + "<script>".len()..];
                body.find("</script>").map(|end| &body[..end])
            })
            .map(|script| {
                use base64::Engine;
                use sha2::{Digest, Sha256};
                let digest = Sha256::digest(script.as_bytes());
                format!(
                    "'sha256-{}'",
                    base64::engine::general_purpose::STANDARD.encode(digest)
                )
            })
            .unwrap_or_default();
        format!(
            "default-src 'self'; script-src 'self' {hash}; \
             style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
             font-src 'self' data:; connect-src 'self'; frame-src 'none'; \
             frame-ancestors 'none'; object-src 'none'; base-uri 'self'; form-action 'self'"
        )
    })
}
const PERMISSIONS_POLICY: &str = "camera=(), microphone=(), geolocation=(), payment=(), usb=()";
const HSTS: &str = "max-age=31536000";

/// 全局安全响应头中间件。
pub async fn headers(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_owned();
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    // 仅采信可信反向代理发来的 X-Forwarded-Proto（与真实客户端 IP 解析策略一致）。
    let https = crate::auth::is_trusted_proxy(&state, peer) && forwarded_https(req.headers());
    let mut resp = next.run(req).await;
    apply_headers(&mut resp, &path, https);
    resp
}

/// 判断反向代理是否已终止 TLS。只看 `X-Forwarded-Proto`，并取逗号分隔的第一段。
fn forwarded_https(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(|v| v.trim().eq_ignore_ascii_case("https"))
        .unwrap_or(false)
}

/// 纯函数：把安全头写入响应。抽出来便于单元测试，不依赖网络或中间件栈。
fn apply_headers(resp: &mut Response, path: &str, https: bool) {
    let headers = resp.headers_mut();
    insert_if_absent(headers, X_CONTENT_TYPE_OPTIONS, "nosniff");
    insert_if_absent(headers, X_FRAME_OPTIONS, "DENY");
    insert_if_absent(headers, REFERRER_POLICY, "strict-origin-when-cross-origin");
    insert_if_absent(
        headers,
        HeaderName::from_static("permissions-policy"),
        PERMISSIONS_POLICY,
    );
    insert_if_absent(
        headers,
        HeaderName::from_static("content-security-policy"),
        csp(),
    );

    // 管理 API 可能包含上游 Key 状态、配置与登录 token；健康探针也不应被缓存。
    // 静态资源的既有缓存策略由 embed 层负责，这里不覆盖。
    if path == "/api" || path.starts_with("/api/") || path == "/healthz" || path == "/readyz" {
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }

    if https {
        insert_if_absent(headers, STRICT_TRANSPORT_SECURITY, HSTS);
    }
}

fn insert_if_absent(headers: &mut HeaderMap, name: HeaderName, value: &'static str) {
    if !headers.contains_key(&name) {
        headers.insert(name, HeaderValue::from_static(value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::StatusCode};

    fn response() -> Response {
        Response::builder()
            .status(StatusCode::OK)
            .body(Body::empty())
            .unwrap()
    }

    fn header<'a>(resp: &'a Response, name: &str) -> Option<&'a str> {
        resp.headers().get(name).and_then(|v| v.to_str().ok())
    }

    #[test]
    fn adds_baseline_headers() {
        let mut resp = response();
        apply_headers(&mut resp, "/", false);
        assert_eq!(header(&resp, "x-content-type-options"), Some("nosniff"));
        assert_eq!(header(&resp, "x-frame-options"), Some("DENY"));
        assert_eq!(
            header(&resp, "referrer-policy"),
            Some("strict-origin-when-cross-origin")
        );
        assert!(header(&resp, "permissions-policy").is_some());
        let csp = header(&resp, "content-security-policy").unwrap();
        assert!(csp.contains("frame-ancestors 'none'"));
        assert!(csp.contains("default-src 'self'"));
        assert!(csp.contains("connect-src 'self'"));
        assert!(csp.contains("frame-src 'none'"));
        // 首屏内联主题脚本的哈希必须与 web/index.html 一致；XSS 注入的内联脚本
        // 没有匹配哈希，会被 script-src 拦截。
        assert!(csp.contains("script-src 'self' 'sha256-"));
        // 非 HTTPS 不下发 HSTS
        assert!(header(&resp, "strict-transport-security").is_none());
        // 非 API / 探针不覆盖缓存策略
        assert!(header(&resp, "cache-control").is_none());
    }

    #[test]
    fn admin_api_and_probes_are_no_store() {
        for path in [
            "/api",
            "/api/auth/login",
            "/api/upstreams",
            "/healthz",
            "/readyz",
        ] {
            let mut resp = response();
            apply_headers(&mut resp, path, false);
            assert_eq!(header(&resp, "cache-control"), Some("no-store"), "{path}");
        }
    }

    #[test]
    fn gateway_and_assets_keep_their_cache_policy() {
        for path in ["/v1/chat/completions", "/assets/index.js", "/"] {
            let mut resp = response();
            apply_headers(&mut resp, path, false);
            assert!(header(&resp, "cache-control").is_none(), "{path}");
        }
    }

    #[test]
    fn https_adds_hsts_without_including_subdomains() {
        let mut resp = response();
        apply_headers(&mut resp, "/", true);
        assert_eq!(
            header(&resp, "strict-transport-security"),
            Some("max-age=31536000")
        );
    }

    #[test]
    fn forwarded_https_reads_first_proto_value() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-proto", "https".parse().unwrap());
        assert!(forwarded_https(&headers));

        headers.insert("x-forwarded-proto", "https, http".parse().unwrap());
        assert!(forwarded_https(&headers));

        headers.insert("x-forwarded-proto", "http".parse().unwrap());
        assert!(!forwarded_https(&headers));

        headers.insert("x-forwarded-proto", "HTTPS".parse().unwrap());
        assert!(forwarded_https(&headers));
    }

    #[test]
    fn does_not_override_upstream_security_headers() {
        let mut resp = response();
        resp.headers_mut()
            .insert("x-frame-options", HeaderValue::from_static("SAMEORIGIN"));
        resp.headers_mut()
            .insert("cache-control", HeaderValue::from_static("private"));
        apply_headers(&mut resp, "/v1/chat/completions", false);
        assert_eq!(header(&resp, "x-frame-options"), Some("SAMEORIGIN"));
        assert_eq!(header(&resp, "cache-control"), Some("private"));
    }
}
