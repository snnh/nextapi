//! 汇率管理 API（/api/fx/*）。
//!
//! - GET /：fx_rates 全量（manual+auto 分行），附 stale 判定；
//! - PUT /：body [{from,to,rate}] 手动 upsert（source='manual'，rate>0，仅 CNY/USD 之间的对）；
//! - POST /refresh：按代理矩阵构建 client 后调用 `billing::fx::fetch_and_store`。
//!
//! 全部 SQL 使用运行时校验（sqlx::query / query_as），不使用 query! 宏。

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderValue, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use rust_decimal::Decimal;
use serde::Deserialize;
use std::sync::Arc;

use crate::auth::{self, AdminUsername};
use crate::billing::fx as billing_fx;
use crate::entities::FxRateRow;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/", get(list_fx).put(put_fx))
        .route("/refresh", post(refresh_fx))
}

/// GET /：全量汇率（manual+auto 分行，附 stale 判定）。
async fn list_fx(
    State(state): State<Arc<AppState>>,
    _admin: AdminUsername,
) -> ApiResult<Json<serde_json::Value>> {
    let stale_minutes = state.hot.load().gateway.fx_stale_max_minutes;
    let now = chrono::Utc::now();

    let rows: Vec<FxRateRow> = sqlx::query_as::<_, FxRateRow>(
        "SELECT currency_from, currency_to, rate, source, fetched_at, updated_at \
         FROM fx_rates ORDER BY currency_from, currency_to, source",
    )
    .fetch_all(&state.db)
    .await?;

    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|row| {
            let stale = row.source == "auto"
                && row
                    .fetched_at
                    .map(|ts| now.signed_duration_since(ts).num_minutes() > stale_minutes as i64)
                    .unwrap_or(true);
            serde_json::json!({
                "currency_from": row.currency_from,
                "currency_to": row.currency_to,
                "rate": row.rate,
                "source": row.source,
                "fetched_at": row.fetched_at,
                "updated_at": row.updated_at,
                "stale": stale,
            })
        })
        .collect();
    Ok(Json(serde_json::json!({ "items": items })))
}

#[derive(Debug, Deserialize)]
struct PutFxItem {
    from: String,
    to: String,
    rate: Decimal,
}

/// PUT /：手动汇率 upsert（source='manual'）。
async fn put_fx(
    State(state): State<Arc<AppState>>,
    admin: AdminUsername,
    Json(body): Json<Vec<PutFxItem>>,
) -> ApiResult<Json<serde_json::Value>> {
    if body.is_empty() {
        return Err(ApiError::bad_request("请求体不能为空"));
    }
    let mut updated = 0usize;
    let mut pairs: Vec<(String, String)> = Vec::new();
    let now = chrono::Utc::now();
    for item in &body {
        let from = item.from.trim().to_ascii_uppercase();
        let to = item.to.trim().to_ascii_uppercase();
        validate_pair(&from, &to)?;
        if item.rate <= Decimal::ZERO {
            return Err(ApiError::bad_request("rate 必须大于 0"));
        }
        sqlx::query(
            "INSERT INTO fx_rates (currency_from, currency_to, rate, source, fetched_at, updated_at) \
             VALUES ($1,$2,$3,'manual',NULL,$4) \
             ON CONFLICT (currency_from, currency_to, source) DO UPDATE SET \
               rate=EXCLUDED.rate, updated_at=now()",
        )
        .bind(&from)
        .bind(&to)
        .bind(item.rate)
        .bind(now)
        .execute(&state.db)
        .await?;
        updated += 1;
        pairs.push((from, to));
    }

    auth::audit(
        &state,
        &admin.0,
        "fx.put",
        "fx_rates",
        None,
        serde_json::json!({ "pairs": pairs, "updated": updated }),
        None,
    )
    .await?;

    Ok(Json(serde_json::json!({ "ok": true, "updated": updated })))
}

/// POST /refresh：立即联网拉取（fetch 内部先成功才 upsert，失败保留旧值）。
/// 失败 → 502 Bad Gateway + 错误消息。
async fn refresh_fx(
    State(state): State<Arc<AppState>>,
    admin: AdminUsername,
) -> ApiResult<Response> {
    let hot = state.hot.load();
    let cfg = hot.fx_auto_fetch.clone();
    let probe_url = fx_probe_url(&cfg);
    let client = build_fx_client(&state, &cfg, &probe_url).await?;

    match billing_fx::fetch_and_store(&state.db, &client, &cfg).await {
        Ok(report) => {
            auth::audit(
                &state,
                &admin.0,
                "fx.refresh",
                "fx_rates",
                None,
                serde_json::json!({ "report": report }),
                None,
            )
            .await?;
            let body = serde_json::json!({ "ok": true, "report": report });
            Ok(json_response(StatusCode::OK, body))
        }
        // 失败：走统一 ApiError（502 + 标准错误体，与其它管理端接口一致）
        Err(e) => Err(ApiError::bad_gateway(e.to_string())),
    }
}

/// 仅允许 CNY/USD 之间的对（from != to）。
fn validate_pair(from: &str, to: &str) -> ApiResult<()> {
    if !matches!(from, "CNY" | "USD") || !matches!(to, "CNY" | "USD") {
        return Err(ApiError::bad_request("仅允许 CNY/USD 之间的汇率对"));
    }
    if from == to {
        return Err(ApiError::bad_request("from 与 to 不能相同"));
    }
    Ok(())
}

/// 供 no_proxy 判定用的代表 URL（与 `billing::fx::fetch_and_store` 内部 URL 推导同源）。
///
/// 直接复用 `billing::fx::fetch_url`：frankfurter 带 `symbols` 参数、custom 用配置的
/// 域名/路径、ecb 用固定 XML 地址，保证探测 URL 与实际拉取 URL 永远一致。
fn fx_probe_url(cfg: &crate::config::FxAutoFetchCfg) -> String {
    billing_fx::fetch_url(cfg)
}

/// 构建汇率拉取 client：统一走 netguard（仅 https、DNS 钉住、禁重定向、禁自动解压），
/// 代理选择沿用 fx_auto_fetch.use_proxy/proxy_id。构建/校验失败返回错误，不降级成
/// 可跟随重定向的默认 client（否则 custom 地址可 302 到内网）。
async fn build_fx_client(
    state: &AppState,
    cfg: &crate::config::FxAutoFetchCfg,
    url: &str,
) -> ApiResult<reqwest::Client> {
    let pinned = crate::netguard::check_outbound_url(url).await?;
    crate::netguard::onetime_client_via_matrix(state, cfg.use_proxy, &cfg.proxy_id, url, &pinned)
}

fn json_response(status: StatusCode, body: serde_json::Value) -> Response {
    let bytes = serde_json::to_vec(&body).unwrap_or_default();
    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = status;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_pairs() {
        assert!(validate_pair("USD", "CNY").is_ok());
        assert!(validate_pair("CNY", "USD").is_ok());
    }

    #[test]
    fn reject_bad_pairs() {
        assert!(validate_pair("EUR", "CNY").is_err());
        assert!(validate_pair("CNY", "EUR").is_err());
        assert!(validate_pair("CNY", "CNY").is_err());
        assert!(validate_pair("", "CNY").is_err());
    }

    #[test]
    fn probe_url_matches_fetch_url() {
        // 探测 URL 与实际拉取 URL 必须一致（frankfurter 需带 symbols 参数）
        let mut cfg = crate::config::FxAutoFetchCfg::default();
        assert_eq!(
            fx_probe_url(&cfg),
            "https://api.frankfurter.app/latest?base=USD&symbols=CNY"
        );
        assert_eq!(fx_probe_url(&cfg), billing_fx::fetch_url(&cfg));
        cfg.provider = "custom".into();
        cfg.base = "fx.example.com/latest".into();
        assert_eq!(fx_probe_url(&cfg), "https://fx.example.com/latest");
        cfg.provider = "ecb".into();
        assert_eq!(
            fx_probe_url(&cfg),
            "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml"
        );
    }
}
