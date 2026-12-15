//! 云厂商余额/额度适配器（AK/SK 签名）。
//!
//! 仅覆盖已有内置预设的云厂商：
//! - 阿里云百炼：BSS 账户余额（RPC HMAC-SHA1）+ Token Plan 订阅统计（ACS3）
//! - 百度千帆：财务中心现金余额（BCE v1）
//! - 腾讯云 TokenHub：账户余额 + Token Plan 个人版套餐（TC3）
//! - 火山方舟：费用中心账户余额（HMAC-SHA256 V4）

use std::collections::BTreeMap;

use base64::Engine as _;
use chrono::{TimeZone, Utc};
use hmac::{Hmac, Mac};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, CONTENT_TYPE};
use reqwest::Method;
use rust_decimal::Decimal;
use serde_json::Value;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{
    client_for_url, decimal_from, fetch_ok_request, push_balance, push_detail, push_detail_text,
    snapshot, BalanceAdapter, BalanceConfig, RequestSpec,
};
use crate::entities::UpstreamRow;
use crate::state::AppState;

type HmacSha256 = Hmac<Sha256>;
type HmacSha1 = Hmac<Sha1>;

const ALIYUN_BSS_HOST: &str = "business.aliyuncs.com";
const ALIYUN_MODELSTUDIO_HOST: &str = "modelstudio.cn-beijing.aliyuncs.com";
const ALIYUN_MODELSTUDIO_STATS_PATH: &str = "/tokenplan/subscription/stats";
const BAIDU_BILLING_HOST: &str = "billing.baidubce.com";
const BAIDU_BALANCE_PATH: &str = "/v1/finance/cash/balance";
const VOLC_HOST: &str = "open.volcengineapi.com";
const VOLC_QUERY: &str = "Action=QueryBalanceAcct&Version=2022-01-01";
const TENCENT_REGION_DEFAULT: &str = "ap-guangzhou";

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC-SHA256 密钥长度任意");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn hmac_sha1(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha1::new_from_slice(key).expect("HMAC-SHA1 密钥长度任意");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// RFC3986 百分号编码（大写 hex）；`encode_slash=false` 时保留 `/`。
fn percent_encode(input: &str, encode_slash: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if unreserved || (!encode_slash && b == b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn set_header(headers: &mut HeaderMap, name: &str, value: &str) -> Result<(), String> {
    let name =
        HeaderName::from_bytes(name.as_bytes()).map_err(|_| format!("非法 Header 名 `{name}`"))?;
    let value = HeaderValue::from_str(value).map_err(|_| "Header 值非法".to_string())?;
    headers.insert(name, value);
    Ok(())
}

fn cloud_credential(up: &UpstreamRow, cfg: &BalanceConfig) -> Result<(String, String), String> {
    let ak = cfg
        .access_key_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少 AccessKey ID / SecretId（请在渠道编辑的余额/额度中填写）".to_string())?
        .to_string();
    let secret = up
        .balance_key_plain
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少 AccessKey Secret / SecretKey（请在余额查询凭证中填写）".to_string())?
        .to_string();
    Ok((ak, secret))
}

fn empty_sha256() -> String {
    sha256_hex(b"")
}

// ============================================================================
// 阿里云
// ============================================================================

/// 阿里云 BSS RPC 签名（HMAC-SHA1）：返回带 Signature 查询串的请求。
fn aliyun_bss_request(ak: &str, secret: &str, timestamp: &str, nonce: &str) -> RequestSpec {
    let mut params: Vec<(&str, String)> = vec![
        ("AccessKeyId", ak.to_string()),
        ("Action", "QueryAccountBalance".to_string()),
        ("Format", "JSON".to_string()),
        ("SignatureMethod", "HMAC-SHA1".to_string()),
        ("SignatureNonce", nonce.to_string()),
        ("SignatureVersion", "1.0".to_string()),
        ("Timestamp", timestamp.to_string()),
        ("Version", "2017-12-14".to_string()),
    ];
    params.sort_by(|a, b| a.0.cmp(b.0));
    let canonical = params
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k, true), percent_encode(v, true)))
        .collect::<Vec<_>>()
        .join("&");
    let string_to_sign = format!("GET&%2F&{}", percent_encode(&canonical, true));
    let key = format!("{secret}&");
    let sig = base64::engine::general_purpose::STANDARD
        .encode(hmac_sha1(key.as_bytes(), string_to_sign.as_bytes()));
    let url = format!(
        "https://{ALIYUN_BSS_HOST}/?{canonical}&Signature={}",
        percent_encode(&sig, true)
    );
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    RequestSpec {
        method: Method::GET,
        url,
        headers,
        body: None,
    }
}

fn aliyun_bss_request_now(ak: &str, secret: &str) -> RequestSpec {
    let now = Utc::now();
    let timestamp = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let nonce = Uuid::new_v4().to_string();
    aliyun_bss_request(ak, secret, &timestamp, &nonce)
}

/// 阿里云 ACS3-HMAC-SHA256 签名头（ROA GET，空 body）。
fn aliyun_acs3_get_request(
    host: &str,
    path: &str,
    action: &str,
    version: &str,
    ak: &str,
    secret: &str,
    date: &str,
    nonce: &str,
) -> Result<RequestSpec, String> {
    let payload_hash = empty_sha256();
    let mut signed: BTreeMap<&str, String> = BTreeMap::new();
    signed.insert("host", host.to_string());
    signed.insert("x-acs-action", action.to_string());
    signed.insert("x-acs-content-sha256", payload_hash.clone());
    signed.insert("x-acs-date", date.to_string());
    signed.insert("x-acs-signature-nonce", nonce.to_string());
    signed.insert("x-acs-version", version.to_string());
    let canonical_headers: String = signed.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let signed_headers = signed.keys().copied().collect::<Vec<_>>().join(";");
    let canonical_request =
        format!("GET\n{path}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}");
    let string_to_sign = format!(
        "ACS3-HMAC-SHA256\n{}",
        sha256_hex(canonical_request.as_bytes())
    );
    let signature = hex(&hmac_sha256(secret.as_bytes(), string_to_sign.as_bytes()));
    let auth = format!(
        "ACS3-HMAC-SHA256 Credential={ak},SignedHeaders={signed_headers},Signature={signature}"
    );
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    for (k, v) in &signed {
        set_header(&mut headers, k, v)?;
    }
    set_header(&mut headers, "authorization", &auth)?;
    Ok(RequestSpec {
        method: Method::GET,
        url: format!("https://{host}{path}"),
        headers,
        body: None,
    })
}

fn aliyun_tokenplan_request(ak: &str, secret: &str) -> Result<RequestSpec, String> {
    let date = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let nonce = Uuid::new_v4().to_string();
    aliyun_acs3_get_request(
        ALIYUN_MODELSTUDIO_HOST,
        ALIYUN_MODELSTUDIO_STATS_PATH,
        "GetSubscriptionStats",
        "2026-02-10",
        ak,
        secret,
        &date,
        &nonce,
    )
}

pub(super) fn parse_aliyun_balance(body: &Value) -> Result<Value, String> {
    if body.get("Success").and_then(Value::as_bool) == Some(false) {
        let msg = body
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        let code = body.get("Code").and_then(Value::as_str).unwrap_or("");
        return Err(if code.is_empty() {
            format!("阿里云: {msg}")
        } else {
            format!("阿里云: {msg}（{code}）")
        });
    }
    let data = body
        .get("Data")
        .ok_or_else(|| "阿里云响应缺少 Data".to_string())?;
    let available = data
        .get("AvailableAmount")
        .and_then(decimal_from)
        .ok_or_else(|| "阿里云响应缺少 AvailableAmount".to_string())?;
    let currency = data
        .get("Currency")
        .and_then(Value::as_str)
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "CNY".to_string());
    let mut balances = Vec::new();
    push_balance(&mut balances, &currency, available, None, None);
    let mut details = Vec::new();
    for (field, label) in [
        ("AvailableCashAmount", "现金余额"),
        ("CreditAmount", "信控额度"),
        ("MybankCreditAmount", "网商银行信用额度"),
        ("QuotaLimit", "生态客户 Quota 限额"),
    ] {
        if let Some(v) = data.get(field).and_then(decimal_from) {
            push_detail(&mut details, label, v, &currency);
        }
    }
    Ok(snapshot(
        BalanceAdapter::Aliyun,
        serde_json::json!({ "balances": balances, "details": details }),
    ))
}

pub(super) fn parse_aliyun_tokenplan(body: &Value) -> Result<Value, String> {
    if body.get("Success").and_then(Value::as_bool) == Some(false) {
        let msg = body
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        let code = body.get("Code").and_then(Value::as_str).unwrap_or("");
        return Err(if code.is_empty() {
            format!("阿里云 Token Plan: {msg}")
        } else {
            format!("阿里云 Token Plan: {msg}（{code}）")
        });
    }
    let data = body
        .get("Data")
        .ok_or_else(|| "阿里云 Token Plan 响应缺少 Data".to_string())?;
    let items = data
        .get("Items")
        .and_then(Value::as_array)
        .ok_or_else(|| "阿里云 Token Plan 响应缺少 Items".to_string())?;
    if items.is_empty() {
        return Err("阿里云 Token Plan 未返回订阅席位（可能未订阅）".into());
    }
    let mut total_credits = Decimal::ZERO;
    let mut remaining_credits = Decimal::ZERO;
    let mut has_credits = false;
    let mut details = Vec::new();
    for item in items {
        let seat_type = item
            .get("SeatType")
            .and_then(Value::as_str)
            .unwrap_or("seat");
        let seat_label = match seat_type {
            "standard" => "标准席位",
            "pro" => "高级席位",
            "max" => "尊享席位",
            other => other,
        };
        let total = item.get("TotalSeats").and_then(Value::as_i64);
        let assigned = item.get("AssignedSeats").and_then(Value::as_i64);
        if let (Some(t), Some(a)) = (total, assigned) {
            push_detail_text(
                &mut details,
                &format!("{seat_label}（已分配/总数）"),
                &format!("{a} / {t}"),
            );
        }
        if let Some(v) = item.get("SeatCredits").and_then(decimal_from) {
            total_credits += v;
            has_credits = true;
        }
        if let Some(v) = item.get("SeatRemainingCredits").and_then(decimal_from) {
            remaining_credits += v;
            has_credits = true;
            push_detail(
                &mut details,
                &format!("{seat_label}剩余 Credits"),
                v,
                "Credits",
            );
        }
        if let Some(ms) = item.get("SeatRefreshTime").and_then(Value::as_i64) {
            if let Some(dt) = Utc.timestamp_millis_opt(ms).single() {
                push_detail_text(
                    &mut details,
                    "本周期刷新时间",
                    &dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                );
            }
        }
    }
    if let Some(e) = data.get("SubscriptionEndTime").and_then(Value::as_i64) {
        if let Some(dt) = Utc.timestamp_millis_opt(e).single() {
            push_detail_text(
                &mut details,
                "订阅到期",
                &dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            );
        }
    }
    let mut balances = Vec::new();
    if has_credits {
        let used = (total_credits - remaining_credits).max(Decimal::ZERO);
        push_balance(
            &mut balances,
            "Credits",
            remaining_credits,
            Some(total_credits),
            Some(used),
        );
    }
    if balances.is_empty() && details.is_empty() {
        return Err("阿里云 Token Plan 未返回可展示的额度".into());
    }
    Ok(snapshot(
        BalanceAdapter::AliyunTokenplan,
        serde_json::json!({ "plan": "Token Plan", "balances": balances, "details": details }),
    ))
}

// ============================================================================
// 百度智能云（BCE v1）
// ============================================================================

fn baidu_bce_request(ak: &str, secret: &str, timestamp: &str) -> RequestSpec {
    let host = BAIDU_BILLING_HOST;
    let content_type = "application/json; charset=utf-8";
    let sign_key_info = format!("bce-auth-v1/{ak}/{timestamp}/1800");
    let signing_key = hex(&hmac_sha256(secret.as_bytes(), sign_key_info.as_bytes()));
    let canonical_headers = format!(
        "content-type:{}\nhost:{}\nx-bce-date:{}",
        percent_encode(content_type, true),
        percent_encode(host, true),
        percent_encode(timestamp, true)
    );
    let canonical_request = format!("POST\n{BAIDU_BALANCE_PATH}\n\n{canonical_headers}");
    let signature = hex(&hmac_sha256(
        signing_key.as_bytes(),
        canonical_request.as_bytes(),
    ));
    let signed_headers = "content-type;host;x-bce-date";
    let auth = format!("{sign_key_info}/{signed_headers}/{signature}");
    let mut headers = HeaderMap::new();
    let _ = set_header(&mut headers, "content-type", content_type);
    let _ = set_header(&mut headers, "host", host);
    let _ = set_header(&mut headers, "x-bce-date", timestamp);
    let _ = set_header(&mut headers, "authorization", &auth);
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    RequestSpec {
        method: Method::POST,
        url: format!("https://{host}{BAIDU_BALANCE_PATH}"),
        headers,
        body: None,
    }
}

fn baidu_request(ak: &str, secret: &str) -> RequestSpec {
    let timestamp = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    baidu_bce_request(ak, secret, &timestamp)
}

pub(super) fn parse_baidu(body: &Value) -> Result<Value, String> {
    let cash = body
        .get("cashBalance")
        .and_then(decimal_from)
        .ok_or_else(|| "百度智能云响应缺少 cashBalance".to_string())?;
    let mut balances = Vec::new();
    push_balance(&mut balances, "CNY", cash, None, None);
    Ok(snapshot(
        BalanceAdapter::Baidu,
        serde_json::json!({ "balances": balances }),
    ))
}

// ============================================================================
// 腾讯云（TC3-HMAC-SHA256）
// ============================================================================

fn tencent_authorization(
    service: &str,
    action: &str,
    payload: &str,
    ak: &str,
    secret: &str,
    timestamp: i64,
) -> String {
    let date = Utc
        .timestamp_opt(timestamp, 0)
        .single()
        .unwrap_or_else(Utc::now)
        .format("%Y-%m-%d")
        .to_string();
    let host = format!("{service}.tencentcloudapi.com");
    let content_type = "application/json; charset=utf-8";
    let canonical_headers = format!(
        "content-type:{}\nhost:{}\nx-tc-action:{}\n",
        content_type.to_lowercase(),
        host,
        action.to_lowercase()
    );
    let signed_headers = "content-type;host;x-tc-action";
    let payload_hash = sha256_hex(payload.as_bytes());
    let canonical_request =
        format!("POST\n/\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}");
    let credential_scope = format!("{date}/{service}/tc3_request");
    let string_to_sign = format!(
        "TC3-HMAC-SHA256\n{timestamp}\n{credential_scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );
    let secret_date = hmac_sha256(format!("TC3{secret}").as_bytes(), date.as_bytes());
    let secret_service = hmac_sha256(&secret_date, service.as_bytes());
    let secret_signing = hmac_sha256(&secret_service, b"tc3_request");
    let signature = hex(&hmac_sha256(&secret_signing, string_to_sign.as_bytes()));
    format!(
        "TC3-HMAC-SHA256 Credential={ak}/{credential_scope}, SignedHeaders={signed_headers}, Signature={signature}"
    )
}

fn tencent_request(
    service: &str,
    action: &str,
    version: &str,
    region: Option<&str>,
    payload: &str,
    ak: &str,
    secret: &str,
) -> Result<RequestSpec, String> {
    let timestamp = Utc::now().timestamp();
    let auth = tencent_authorization(service, action, payload, ak, secret, timestamp);
    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    set_header(
        &mut headers,
        "host",
        &format!("{service}.tencentcloudapi.com"),
    )?;
    set_header(&mut headers, "x-tc-action", action)?;
    set_header(&mut headers, "x-tc-version", version)?;
    set_header(&mut headers, "x-tc-timestamp", &timestamp.to_string())?;
    if let Some(region) = region {
        set_header(&mut headers, "x-tc-region", region)?;
    }
    set_header(&mut headers, "authorization", &auth)?;
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    Ok(RequestSpec {
        method: Method::POST,
        url: format!("https://{service}.tencentcloudapi.com/"),
        headers,
        body: Some(payload.to_string()),
    })
}

fn tencent_response(body: &Value) -> Result<&serde_json::Map<String, Value>, String> {
    let resp = body
        .get("Response")
        .and_then(Value::as_object)
        .ok_or_else(|| "腾讯云响应缺少 Response".to_string())?;
    if let Some(err) = resp.get("Error") {
        let code = err.get("Code").and_then(Value::as_str).unwrap_or("");
        let msg = err
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        return Err(if code.is_empty() {
            format!("腾讯云: {msg}")
        } else {
            format!("腾讯云: {msg}（{code}）")
        });
    }
    Ok(resp)
}

fn cents_to_yuan(v: Decimal) -> Decimal {
    v / Decimal::from(100)
}

pub(super) fn parse_tencent_balance(body: &Value) -> Result<Value, String> {
    let resp = tencent_response(body)?;
    let available = resp
        .get("RealBalance")
        .and_then(decimal_from)
        .or_else(|| resp.get("Balance").and_then(decimal_from))
        .ok_or_else(|| "腾讯云响应缺少 RealBalance".to_string())?;
    let available = cents_to_yuan(available);
    let mut balances = Vec::new();
    push_balance(&mut balances, "CNY", available, None, None);
    let mut details = Vec::new();
    for (field, label) in [
        ("CashAccountBalance", "现金账户余额"),
        ("IncomeIntoAccountBalance", "收益转入账户余额"),
        ("PresentAccountBalance", "赠送账户余额"),
        ("FreezeAmount", "冻结金额"),
        ("OweAmount", "欠费金额"),
        ("CreditAmount", "信用额度"),
        ("CreditBalance", "可用信用额度"),
    ] {
        if let Some(v) = resp.get(field).and_then(decimal_from) {
            push_detail(&mut details, label, cents_to_yuan(v), "CNY");
        }
    }
    Ok(snapshot(
        BalanceAdapter::Tencent,
        serde_json::json!({ "balances": balances, "details": details }),
    ))
}

pub(super) fn parse_tencent_tokenplan(body: &Value) -> Result<Value, String> {
    let resp = tencent_response(body)?;
    let status = resp
        .get("PackageStatus")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    if status == "unpurchased" {
        return Err("未购买个人版 Token Plan".into());
    }
    let total = resp
        .get("TotalCredits")
        .and_then(decimal_from)
        .ok_or_else(|| "腾讯云 Token Plan 响应缺少 TotalCredits".to_string())?;
    let used = resp
        .get("TotalUsed")
        .and_then(decimal_from)
        .unwrap_or(Decimal::ZERO);
    let available = (total - used).max(Decimal::ZERO);
    let mut balances = Vec::new();
    push_balance(&mut balances, "Credits", available, Some(total), Some(used));
    let mut details = Vec::new();
    if let Some(v) = resp.get("CycleCredits").and_then(decimal_from) {
        push_detail(&mut details, "单周期额度", v, "Credits");
    }
    if let (Some(cur), Some(all)) = (
        resp.get("CurrentCycle").and_then(Value::as_i64),
        resp.get("TotalCycles").and_then(Value::as_i64),
    ) {
        push_detail_text(&mut details, "当前周期", &format!("{cur} / {all}"));
    }
    if let Some(v) = resp.get("RemainCycles").and_then(Value::as_i64) {
        push_detail_text(&mut details, "剩余周期", &v.to_string());
    }
    if let Some(v) = resp.get("ExpireTime").and_then(Value::as_str) {
        push_detail_text(&mut details, "套餐到期", v);
    }
    if let Some(v) = resp.get("PeriodEndDate").and_then(Value::as_str) {
        push_detail_text(&mut details, "本周期到期", v);
    }
    let product = resp
        .get("ProductType")
        .and_then(Value::as_str)
        .unwrap_or("personal");
    let plan = format!("{product} · {status}");
    Ok(snapshot(
        BalanceAdapter::TencentTokenplan,
        serde_json::json!({ "plan": plan, "balances": balances, "details": details }),
    ))
}

// ============================================================================
// 火山引擎（HMAC-SHA256 V4）
// ============================================================================

fn volc_authorization(
    payload: &str,
    ak: &str,
    secret: &str,
    format_date: &str,
) -> (String, String) {
    let date = &format_date[..8];
    let region = "cn-beijing";
    let service = "billing";
    let body_hash = sha256_hex(payload.as_bytes());
    let canonical_headers = format!(
        "content-type:application/json\nhost:{VOLC_HOST}\nx-content-sha256:{body_hash}\nx-date:{format_date}\n"
    );
    let signed_headers = "content-type;host;x-content-sha256;x-date";
    let canonical_request =
        format!("POST\n/\n{VOLC_QUERY}\n{canonical_headers}\n{signed_headers}\n{body_hash}");
    let credential_scope = format!("{date}/{region}/{service}/request");
    let string_to_sign = format!(
        "HMAC-SHA256\n{format_date}\n{credential_scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );
    let k_date = hmac_sha256(secret.as_bytes(), date.as_bytes());
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, service.as_bytes());
    let k_signing = hmac_sha256(&k_service, b"request");
    let signature = hex(&hmac_sha256(&k_signing, string_to_sign.as_bytes()));
    let auth = format!(
        "HMAC-SHA256 Credential={ak}/{credential_scope}, SignedHeaders={signed_headers}, Signature={signature}"
    );
    (auth, body_hash)
}

fn volc_request(ak: &str, secret: &str) -> RequestSpec {
    let payload = "{}";
    let format_date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let (auth, body_hash) = volc_authorization(payload, ak, secret, &format_date);
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let _ = set_header(&mut headers, "host", VOLC_HOST);
    let _ = set_header(&mut headers, "x-date", &format_date);
    let _ = set_header(&mut headers, "x-content-sha256", &body_hash);
    let _ = set_header(&mut headers, "authorization", &auth);
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    RequestSpec {
        method: Method::POST,
        url: format!("https://{VOLC_HOST}/?{VOLC_QUERY}"),
        headers,
        body: Some(payload.to_string()),
    }
}

pub(super) fn parse_volc_balance(body: &Value) -> Result<Value, String> {
    if let Some(err) = body.get("ResponseMetadata").and_then(|m| m.get("Error")) {
        let code = err.get("Code").and_then(Value::as_str).unwrap_or("");
        let msg = err
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        return Err(if code.is_empty() {
            format!("火山引擎: {msg}")
        } else {
            format!("火山引擎: {msg}（{code}）")
        });
    }
    let result = body
        .get("Result")
        .ok_or_else(|| "火山引擎响应缺少 Result".to_string())?;
    let available = result
        .get("AvailableBalance")
        .and_then(decimal_from)
        .ok_or_else(|| "火山引擎响应缺少 AvailableBalance".to_string())?;
    let currency = result
        .get("Currency")
        .and_then(Value::as_str)
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "CNY".to_string());
    let mut balances = Vec::new();
    push_balance(&mut balances, &currency, available, None, None);
    let mut details = Vec::new();
    for (field, label) in [
        ("CashBalance", "现金余额"),
        ("CreditLimit", "信控额度"),
        ("FreezeAmount", "冻结金额"),
        ("ArrearsBalance", "欠费金额"),
    ] {
        if let Some(v) = result.get(field).and_then(decimal_from) {
            push_detail(&mut details, label, v, &currency);
        }
    }
    Ok(snapshot(
        BalanceAdapter::Volcengine,
        serde_json::json!({ "balances": balances, "details": details }),
    ))
}

// ============================================================================
// 入口
// ============================================================================

async fn send(state: &AppState, up: &UpstreamRow, req: &RequestSpec) -> Result<Value, String> {
    let client = client_for_url(state, up, &req.url).await?;
    fetch_ok_request(&client, req).await
}

pub(super) async fn probe(
    state: &AppState,
    up: &UpstreamRow,
    adapter: BalanceAdapter,
    cfg: &BalanceConfig,
) -> Result<Value, String> {
    let (ak, secret) = cloud_credential(up, cfg)?;
    match adapter {
        BalanceAdapter::Aliyun => {
            let req = aliyun_bss_request_now(&ak, &secret);
            let body = send(state, up, &req).await?;
            parse_aliyun_balance(&body)
        }
        BalanceAdapter::AliyunTokenplan => {
            let req = aliyun_tokenplan_request(&ak, &secret)?;
            let body = send(state, up, &req).await?;
            parse_aliyun_tokenplan(&body)
        }
        BalanceAdapter::Baidu => {
            let req = baidu_request(&ak, &secret);
            let body = send(state, up, &req).await?;
            parse_baidu(&body)
        }
        BalanceAdapter::Tencent => {
            let req = tencent_request(
                "billing",
                "DescribeAccountBalance",
                "2018-07-09",
                None,
                "{}",
                &ak,
                &secret,
            )?;
            let body = send(state, up, &req).await?;
            parse_tencent_balance(&body)
        }
        BalanceAdapter::TencentTokenplan => {
            let region = cfg
                .region
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(TENCENT_REGION_DEFAULT);
            let mut errors = Vec::new();
            for product in ["personal", "personal-hunyuan"] {
                let payload = format!("{{\"ProductType\":\"{product}\"}}");
                let req = tencent_request(
                    "tokenhub",
                    "DescribeTokenPlanPersonalPackage",
                    "2026-03-22",
                    Some(region),
                    &payload,
                    &ak,
                    &secret,
                )?;
                match send(state, up, &req).await {
                    Ok(body) => match parse_tencent_tokenplan(&body) {
                        Ok(v) => return Ok(v),
                        Err(e) => errors.push(format!("{product}: {e}")),
                    },
                    Err(e) => errors.push(format!("{product}: {e}")),
                }
            }
            Err(format!("腾讯云 Token Plan 查询失败：{}", errors.join("；")))
        }
        BalanceAdapter::Volcengine => {
            let req = volc_request(&ak, &secret);
            let body = send(state, up, &req).await?;
            parse_volc_balance(&body)
        }
        _ => Err("非云厂商余额适配器".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encode_rfc3986() {
        assert_eq!(percent_encode("a b/c~*", true), "a%20b%2Fc~%2A");
        assert_eq!(percent_encode("a/b", false), "a/b");
    }

    #[test]
    fn baidu_signature_matches_doc_vector() {
        // 百度智能云文档示例：PUT BOS（同 BCE v1 算法）
        let sign_key_info =
            "bce-auth-v1/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/2015-04-27T08:23:49Z/1800";
        let signing_key = hex(&hmac_sha256(
            b"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            sign_key_info.as_bytes(),
        ));
        assert_eq!(
            signing_key,
            "1d5ce5f464064cbee060330d973218821825ac6952368a482a592e6615aef479"
        );
        let canonical = "PUT\n/v1/test/myfolder/readme.txt\npartNumber=9&uploadId=a44cc9bab11cbd156984767aad637851\ncontent-length:8\ncontent-md5:NFzcPqhviddjRNnSOGo4rw%3D%3D\ncontent-type:text%2Fplain\nhost:bj.bcebos.com\nx-bce-date:2015-04-27T08%3A23%3A49Z";
        let sig = hex(&hmac_sha256(signing_key.as_bytes(), canonical.as_bytes()));
        assert_eq!(
            sig,
            "d74a04362e6a848f5b39b15421cb449427f419c95a480fd6b8cf9fc783e2999e"
        );
    }

    #[test]
    fn tencent_tc3_matches_reference_vector() {
        let auth = tencent_authorization(
            "cvm",
            "DescribeInstances",
            "{\"Limit\": 1}",
            "AKIDtest",
            "secret",
            1551113065,
        );
        assert!(auth.starts_with("TC3-HMAC-SHA256 Credential=AKIDtest/2019-02-25/cvm/tc3_request, SignedHeaders=content-type;host;x-tc-action, Signature="));
    }

    #[test]
    fn aliyun_bss_request_contains_signature() {
        let req = aliyun_bss_request("test-ak", "test-secret", "2023-10-26T09:01:01Z", "nonce-1");
        assert!(req.url.starts_with("https://business.aliyuncs.com/?"));
        assert!(req.url.contains("Action=QueryAccountBalance"));
        assert!(req.url.contains("Signature="));
        assert!(req.url.contains("Format=JSON"));
    }

    #[test]
    fn aliyun_acs3_signs_required_headers() {
        let req = aliyun_acs3_get_request(
            ALIYUN_MODELSTUDIO_HOST,
            ALIYUN_MODELSTUDIO_STATS_PATH,
            "GetSubscriptionStats",
            "2026-02-10",
            "test-ak",
            "test-secret",
            "2026-01-01T12:00:00Z",
            "nonce-1",
        )
        .unwrap();
        let auth = req
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap();
        assert!(auth.starts_with("ACS3-HMAC-SHA256 Credential=test-ak,"));
        assert!(auth.contains("SignedHeaders=host;x-acs-action;x-acs-content-sha256;x-acs-date;x-acs-signature-nonce;x-acs-version"));
    }

    #[test]
    fn parse_aliyun_balance_fields() {
        let body = serde_json::json!({
            "Success": true,
            "Data": {
                "AvailableAmount": "10000.00",
                "AvailableCashAmount": "9000.00",
                "CreditAmount": "1000.00",
                "Currency": "CNY"
            }
        });
        let s = parse_aliyun_balance(&body).unwrap();
        assert_eq!(s["adapter"], "aliyun");
        assert_eq!(s["balances"][0]["currency"], "CNY");
        assert_eq!(s["balances"][0]["available"], "10000.00");
        assert_eq!(s["details"][0]["label"], "现金余额");
    }

    #[test]
    fn parse_aliyun_tokenplan_credits() {
        let body = serde_json::json!({
            "Success": true,
            "Data": {
                "SubscriptionStartTime": 1788328800000i64,
                "SubscriptionEndTime": 1790920800000i64,
                "Items": [{
                    "SeatType": "standard",
                    "SeatRefreshTime": 1790920800000i64,
                    "TotalSeats": 2,
                    "AssignedSeats": 1,
                    "SeatCredits": 100,
                    "SeatRemainingCredits": 40
                }]
            }
        });
        let s = parse_aliyun_tokenplan(&body).unwrap();
        assert_eq!(s["adapter"], "aliyun_tokenplan");
        assert_eq!(s["balances"][0]["currency"], "Credits");
        assert_eq!(s["balances"][0]["available"], "40");
        assert_eq!(s["balances"][0]["total"], "100");
        assert_eq!(s["balances"][0]["used"], "60");
    }

    #[test]
    fn parse_baidu_balance() {
        let body = serde_json::json!({ "cashBalance": 850.0000 });
        let s = parse_baidu(&body).unwrap();
        assert_eq!(s["adapter"], "baidu");
        assert_eq!(s["balances"][0]["available"], "850.0");
    }

    #[test]
    fn parse_tencent_balance_converts_cents() {
        let body = serde_json::json!({
            "Response": {
                "RealBalance": 10000,
                "CashAccountBalance": 8000,
                "PresentAccountBalance": 2000,
                "FreezeAmount": 0,
                "OweAmount": 0
            }
        });
        let s = parse_tencent_balance(&body).unwrap();
        assert_eq!(s["adapter"], "tencent");
        assert_eq!(s["balances"][0]["available"], "100");
        assert_eq!(s["details"][0]["value"], "80");
    }

    #[test]
    fn parse_tencent_tokenplan_credits() {
        let body = serde_json::json!({
            "Response": {
                "ProductType": "personal",
                "PackageStatus": "active",
                "TotalCredits": "50000000",
                "TotalUsed": "8362150",
                "CycleCredits": "5000000",
                "TotalCycles": 12,
                "CurrentCycle": 3,
                "RemainCycles": 9
            }
        });
        let s = parse_tencent_tokenplan(&body).unwrap();
        assert_eq!(s["adapter"], "tencent_tokenplan");
        assert_eq!(s["plan"], "personal · active");
        assert_eq!(s["balances"][0]["currency"], "Credits");
        assert_eq!(s["balances"][0]["available"], "41637850");
    }

    #[test]
    fn parse_tencent_error_envelope() {
        let body = serde_json::json!({
            "Response": {
                "Error": { "Code": "UnauthorizedOperation", "Message": "no auth" }
            }
        });
        let err = parse_tencent_balance(&body).unwrap_err();
        assert!(err.contains("no auth"));
    }

    #[test]
    fn volc_balance_parses() {
        let body = serde_json::json!({
            "ResponseMetadata": {
                "Action": "QueryBalanceAcct",
                "Version": "2022-01-01",
                "Service": "billing",
                "Region": "cn-beijing"
            },
            "Result": {
                "AvailableBalance": "35.55",
                "CashBalance": "35.55",
                "ArrearsBalance": "0",
                "CreditLimit": "0",
                "FreezeAmount": "0",
                "Currency": "CNY"
            }
        });
        let s = parse_volc_balance(&body).unwrap();
        assert_eq!(s["adapter"], "volcengine");
        assert_eq!(s["balances"][0]["available"], "35.55");
        assert_eq!(s["details"][0]["label"], "现金余额");
    }

    #[test]
    fn volc_error_envelope() {
        let body = serde_json::json!({
            "ResponseMetadata": {
                "Error": { "Code": "AccessDenied", "Message": "not authorized" }
            }
        });
        assert!(parse_volc_balance(&body)
            .unwrap_err()
            .contains("not authorized"));
    }
}
