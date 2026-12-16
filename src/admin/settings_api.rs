//! 系统设置 / 配置视图 API。
//!
//! - `/api/settings`：运行参数键值视图（UI 全配置读写通道，持久化 system_settings）；
//! - `/api/config`：整文件级 YAML 视图（导出掩码；导入/热加载），
//!   PUT 对掩码值语义 = 保持原值、对**未提交**字段语义 = 保留旧值（部分提交安全），
//!   `/api/config/reload` 只重载 hot 运行参数，永不覆盖 DB 中的业务实体。
//!   两者共享同一配置引擎，禁止各自维护一套默认值。

use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use std::sync::Arc;

use crate::auth;
use crate::config::{self, ConfigFile};
use crate::error::{ApiError, ApiResult};
use crate::settings::PutSettingsReq;
use crate::state::AppState;

/// GET / PUT /api/settings
pub fn settings_router() -> Router<Arc<AppState>> {
    Router::new().route("/", get(get_settings).put(put_settings))
}

/// GET / PUT /api/config，POST /api/config/reload
pub fn config_router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/", get(get_config).put(put_config))
        .route("/reload", post(reload_config))
}

/// GET /api/settings：返回全量键视图（配置值 + 生效值 + 来源）。
async fn get_settings(State(state): State<Arc<AppState>>) -> ApiResult<Json<serde_json::Value>> {
    let items = state.settings.view().await?;
    Ok(Json(serde_json::json!({ "settings": items })))
}

/// PUT /api/settings：按键保存并热生效，返回更新后的视图。
async fn put_settings(
    State(state): State<Arc<AppState>>,
    admin: auth::AdminUsername,
    Json(req): Json<PutSettingsReq>,
) -> ApiResult<Json<serde_json::Value>> {
    let keys: Vec<String> = req.settings.keys().cloned().collect();
    // 本次保存是否把「渠道自动禁用」总开关关掉（幂等：已是关也走一次清理，无行受影响即空转）
    let auto_disable_off = req
        .settings
        .get("gateway.auto_disable_upstreams")
        .and_then(|v| v.as_bool())
        == Some(false);
    state.settings.put(req.settings).await?;
    // 总开关关闭的联动：立即解除全部历史自动禁用（disabled_by='auto'），
    // 让这些渠道马上回到候选池（明细行为不变：失败照常记日志与重试）
    if auto_disable_off {
        match state.clear_auto_disabled_upstreams().await {
            Ok(n) if n > 0 => {
                tracing::info!(count = n, "渠道自动禁用已关闭，解除历史自动禁用状态");
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "解除历史自动禁用状态失败（不影响设置保存）"),
        }
    }
    // 审计只记键名（值可能含敏感项，不落审计）
    auth::audit(
        &state,
        &admin.0,
        "settings.put",
        "system_settings",
        None,
        serde_json::json!({ "keys": keys }),
        None,
    )
    .await?;
    let items = state.settings.view().await?;
    Ok(Json(serde_json::json!({ "settings": items })))
}

/// GET /api/config：整文件级 YAML 视图，敏感字段掩码后返回。
/// `restart_required_keys`：文件级但在启动时固化的键（保存后需重启才生效，
/// 无法通过 `/api/settings` 的 `restart_required` 标记，故随视图返回）。
async fn get_config(State(state): State<Arc<AppState>>) -> ApiResult<Json<serde_json::Value>> {
    let cfg = state.file_config.read().unwrap().clone();
    let mut value = serde_json::to_value(&cfg).map_err(ApiError::internal)?;
    config::mask_config_json(&mut value);
    Ok(Json(serde_json::json!({
        "config": value,
        "restart_required_keys": config::RESTART_REQUIRED_FILE_KEYS,
    })))
}

/// PUT /api/config：写入配置；掩码值（"***"）= 保持原值，未提交字段 = 保留旧值。
/// 写文件后热加载并审计。
async fn put_config(
    State(state): State<Arc<AppState>>,
    admin: auth::AdminUsername,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<Json<serde_json::Value>> {
    // 兼容两种形态：GET 返回的 {config: {...}} 或直接完整配置 JSON
    let value = body.get("config").cloned().unwrap_or(body);

    // 部分提交安全：以当前内存中的 file_config 为基底递归 merge（未提交字段保留
    // 旧值）→ 恢复掩码字段 → 反序列化 → 合法性校验。
    let new_cfg = build_new_config(value, &state.file_config.read().unwrap())?;

    // 写回配置文件（YAML）：临时文件（0600 创建 / 沿用原文件权限位）→ rename 原子替换。
    // 只读挂载（docker-compose `config.yaml:ro`）下写入必失败——前置探测并给出
    // 明确指引，而不是 EROFS 500。
    let yaml_str = serde_yaml::to_string(&new_cfg).map_err(ApiError::internal)?;
    let path = state.config_path.as_path();
    let readonly_hint =
        "配置文件为只读挂载（docker-compose :ro）。请改用「系统设置」页（/api/settings）逐项修改，         或将挂载改为可写后用本端点";
    write_config_file_atomic(path, &yaml_str).map_err(|e| {
        if e.kind() == std::io::ErrorKind::ReadOnlyFilesystem || e.raw_os_error() == Some(30)
        // EROFS
        {
            ApiError::bad_request(readonly_hint)
        } else {
            ApiError::internal(format!("配置写入失败: {e}"))
        }
    })?;

    // 热载 hot 参数 + 更新内存中的 file_config + 审计
    state.settings.on_file_reload(&new_cfg).await?;
    state.set_file_config(new_cfg);
    auth::audit(
        &state,
        &admin.0,
        "config.put",
        "config",
        None,
        serde_json::json!({}),
        None,
    )
    .await?;

    // 返回新的 GET 结果
    let cfg = state.file_config.read().unwrap().clone();
    let mut value = serde_json::to_value(&cfg).map_err(ApiError::internal)?;
    config::mask_config_json(&mut value);
    Ok(Json(serde_json::json!({
        "config": value,
        "restart_required_keys": config::RESTART_REQUIRED_FILE_KEYS,
    })))
}

/// POST /api/config/reload：仅重载 hot 运行参数，不覆盖 DB 业务实体。
async fn reload_config(
    State(state): State<Arc<AppState>>,
    admin: auth::AdminUsername,
) -> ApiResult<Json<serde_json::Value>> {
    let path = state.config_path.as_path();
    // 文件缺失时 `config::load_file` 会回落内置默认值——直接采用会把全部文件级 hot
    // 参数静默重置为默认。故先显式判定并返回 400，内存/DB 一律不动。
    // （与 main.rs 文件监听路径的 last-good 保护逻辑一致。）
    if !path.exists() {
        return Err(ApiError::bad_request(format!(
            "配置文件不存在，未改动当前配置: {}",
            path.display()
        )));
    }
    // 解析错误同样直接失败（400），不改内存/DB。
    let cfg = config::load_file(&path.to_string_lossy())
        .map_err(|e| ApiError::bad_request(format!("配置加载失败: {e}")))?;
    state.settings.on_file_reload(&cfg).await?;
    state.set_file_config(cfg);
    auth::audit(
        &state,
        &admin.0,
        "config.reload",
        "config",
        None,
        serde_json::json!({}),
        None,
    )
    .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// 由提交的 JSON 构建新配置：基底 merge → 掩码恢复 → 反序列化 → 合法性校验。
///
/// 抽成纯函数便于单测（不依赖 AppState / 数据库）。
fn build_new_config(patch: serde_json::Value, old: &ConfigFile) -> ApiResult<ConfigFile> {
    // 基底 = 当前内存中的整份配置（含真实的密钥/口令等），未提交字段自然保留旧值；
    // 显式提交 `""` 才会清空字段。
    let mut merged = serde_json::to_value(old).map_err(ApiError::internal)?;
    config::merge_config_json(&mut merged, &patch);

    // 掩码字段按原值恢复（导出可安全回传）
    restore_masked_fields(&mut merged, old);

    let new_cfg: ConfigFile = serde_json::from_value(merged)
        .map_err(|e| ApiError::bad_request(format!("配置解析失败: {e}")))?;

    // 基本合法性校验：拒绝把服务写成「重启必挂」或密钥可离线爆破的配置。
    // 空值放行——对应值可能由 env（NEXTAPI_LISTEN / NEXTAPI_ADMIN_JWT_SECRET）提供，
    // 且既有调试/测试部署可能就是空值，不应误拒。
    config::validate_listen_addr(&new_cfg.server.listen).map_err(ApiError::bad_request)?;
    config::validate_jwt_secret(&new_cfg.server.admin_jwt_secret, new_cfg.server.debug)
        .map_err(ApiError::bad_request)?;
    Ok(new_cfg)
}

/// 原子写配置文件：同目录临时文件 + rename 替换（防半写损坏）。
///
/// 权限：临时文件按 `0600` 创建（Unix），避免 `std::fs::write` 的默认 0644 在 rename
/// 之后把既有 `0600` 的 config.yaml 放宽；原文件已存在时沿用其权限位（不擅自收紧，
/// 兼容运维既定的 0640 等设置），不存在时用 0600。任何一步失败都清理临时文件。
fn write_config_file_atomic(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("yaml.tmp");
    // 目标权限位：原文件存在取其权限，否则 0600。
    #[cfg(unix)]
    let mode: u32 = {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o7777)
            .unwrap_or(0o600)
    };
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(mode);
    }

    let written = (|| -> std::io::Result<()> {
        let mut file = opts.open(&tmp)?;
        // 旧临时文件已存在时 open 的 mode 参数不生效 → 显式设定权限位。
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(mode))?;
        }
        file.write_all(content.as_bytes())?;
        // 落盘后再 rename，降低断电/崩溃留下空配置的概率（失败不致命）。
        let _ = file.sync_all();
        Ok(())
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }

    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// 恢复掩码字段：值为 "***" 时从旧 file_config 恢复原值。
/// 覆盖：server.admin_jwt_secret、admin.password_hash、admin.initial_password、
///       database.url、proxies[*].password（按 name 匹配）。
fn restore_masked_fields(value: &mut serde_json::Value, old: &ConfigFile) {
    // server.admin_jwt_secret
    if let Some(v) = value.pointer_mut("/server/admin_jwt_secret") {
        if v.as_str() == Some("***") {
            *v = serde_json::Value::String(old.server.admin_jwt_secret.clone());
        }
    }
    // database.url（可能含明文口令，GET 掩码；回传 *** 时保持原值）
    if let Some(v) = value.pointer_mut("/database/url") {
        if v.as_str() == Some("***") {
            *v = serde_json::Value::String(old.database.url.clone());
        }
    }
    // admin.password_hash / admin.initial_password
    for field in ["password_hash", "initial_password"] {
        let path = format!("/admin/{field}");
        if let Some(v) = value.pointer_mut(&path) {
            if v.as_str() == Some("***") {
                let old_val = if field == "password_hash" {
                    old.admin.password_hash.clone()
                } else {
                    old.admin.initial_password.clone()
                };
                *v = serde_json::Value::String(old_val);
            }
        }
    }
    // proxies[*].password（按 name 匹配旧值而非下标）
    if let Some(proxies) = value.get_mut("proxies").and_then(|p| p.as_array_mut()) {
        for item in proxies.iter_mut() {
            let masked = item.get("password").and_then(|v| v.as_str()) == Some("***");
            if masked {
                let name = item
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or_default()
                    .to_string();
                let old_pw = old
                    .proxies
                    .iter()
                    .find(|p| p.name == name)
                    .and_then(|p| p.password.clone())
                    .unwrap_or_default();
                if let Some(pw) = item.get_mut("password") {
                    *pw = serde_json::Value::String(old_pw);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一份「能启动」的旧配置：含启动必需项（JWT 密钥 / DB 连接串 / 管理员哈希）。
    fn base_cfg() -> ConfigFile {
        let mut cfg = ConfigFile::default();
        cfg.server.listen = "0.0.0.0:3220".into();
        cfg.server.admin_jwt_secret = "j".repeat(48);
        cfg.database.url = "postgres://user:pw@db/nextapi".into();
        cfg.database.max_connections = 16;
        cfg.admin.password_hash = "$argon2id$hash".into();
        cfg.proxies = vec![config::ProxySeed {
            name: "p1".into(),
            host: "127.0.0.1".into(),
            password: Some("proxy-pw".into()),
            ..Default::default()
        }];
        cfg
    }

    #[test]
    fn partial_patch_keeps_unsubmitted_startup_fields() {
        // 只提交一个 hot 字段：其余（含启动必需项）必须保留旧值，否则落盘后无法启动
        let old = base_cfg();
        let patch = serde_json::json!({ "gateway": { "log_partition_days": 7 } });
        let new_cfg = build_new_config(patch, &old).unwrap();

        assert_eq!(new_cfg.gateway.log_partition_days, 7);
        assert_eq!(new_cfg.server.admin_jwt_secret, old.server.admin_jwt_secret);
        assert_eq!(new_cfg.database.url, old.database.url);
        assert_eq!(new_cfg.admin.password_hash, old.admin.password_hash);
        assert_eq!(new_cfg.server.listen, old.server.listen);
        assert_eq!(new_cfg.proxies.len(), 1);
        assert_eq!(new_cfg.proxies[0].password.as_deref(), Some("proxy-pw"));
    }

    #[test]
    fn masked_export_roundtrip_keeps_secrets() {
        // GET（掩码）→ PUT 回传：所有敏感字段都保持原值
        let old = base_cfg();
        let mut exported = serde_json::to_value(&old).unwrap();
        config::mask_config_json(&mut exported);
        assert_eq!(exported["server"]["admin_jwt_secret"], "***");
        assert_eq!(exported["database"]["url"], "***");
        assert_eq!(exported["admin"]["password_hash"], "***");
        assert_eq!(exported["proxies"][0]["password"], "***");

        let new_cfg = build_new_config(exported, &old).unwrap();
        assert_eq!(new_cfg.server.admin_jwt_secret, old.server.admin_jwt_secret);
        assert_eq!(new_cfg.database.url, old.database.url);
        assert_eq!(new_cfg.admin.password_hash, old.admin.password_hash);
        assert_eq!(new_cfg.proxies[0].password.as_deref(), Some("proxy-pw"));
    }

    #[test]
    fn masked_fields_restored_after_merge() {
        // 掩码恢复以旧值为准（而非 merge 后的 patch 值），且按 proxy name 匹配
        let old = base_cfg();
        let patch = serde_json::json!({
            "database": { "url": "***" },
            "proxies": [{ "name": "p1", "host": "10.0.0.1", "password": "***" }]
        });
        let new_cfg = build_new_config(patch, &old).unwrap();
        assert_eq!(new_cfg.database.url, old.database.url);
        assert_eq!(new_cfg.proxies[0].host, "10.0.0.1");
        assert_eq!(new_cfg.proxies[0].password.as_deref(), Some("proxy-pw"));
    }

    #[test]
    fn explicit_empty_string_clears_field() {
        // 显式传 ""：确实清空（仅此才清空），且空值校验放行（env 可提供）
        let old = base_cfg();
        let patch = serde_json::json!({ "server": { "admin_jwt_secret": "" } });
        let new_cfg = build_new_config(patch, &old).unwrap();
        assert_eq!(new_cfg.server.admin_jwt_secret, "");
        assert_eq!(new_cfg.database.url, old.database.url); // 其它字段不受影响
    }

    #[test]
    fn rejects_invalid_listen_and_weak_jwt() {
        let old = base_cfg();
        // 非法监听地址（无法解析为 SocketAddr）→ 拒绝写入
        let bad_listen = serde_json::json!({ "server": { "listen": "3220" } });
        assert!(build_new_config(bad_listen, &old).is_err());
        let host_only = serde_json::json!({ "server": { "listen": "example.com:3220" } });
        assert!(build_new_config(host_only, &old).is_err());

        // 占位密钥 → 拒绝（大小写不敏感）
        let placeholder = serde_json::json!({ "server": { "admin_jwt_secret": "CHANGE_ME" } });
        assert!(build_new_config(placeholder, &old).is_err());

        // 非 debug：过短密钥 → 拒绝
        let short = serde_json::json!({ "server": { "admin_jwt_secret": "short-key" } });
        assert!(build_new_config(short, &old).is_err());

        // debug 模式放宽长度限制（但仍拒绝占位值）
        let short_debug = serde_json::json!({
            "server": { "admin_jwt_secret": "short-key", "debug": true }
        });
        assert!(build_new_config(short_debug, &old).is_ok());

        // 合法值可写入
        let ok = serde_json::json!({ "server": { "listen": "127.0.0.1:9000" } });
        assert_eq!(
            build_new_config(ok, &old).unwrap().server.listen,
            "127.0.0.1:9000"
        );
    }

    #[test]
    fn env_provided_secret_not_rejected() {
        // 旧配置本来为空（密钥由 env 提供）→ 提交其它字段不应被误拒
        let mut old = base_cfg();
        old.server.admin_jwt_secret = String::new();
        let patch = serde_json::json!({ "server": { "listen": "0.0.0.0:3220" } });
        assert!(build_new_config(patch, &old).is_ok());
    }

    #[test]
    fn unknown_json_keys_ignored_and_type_errors_rejected() {
        let old = base_cfg();
        // 未知键被 serde 忽略（保持既有行为）
        let patch = serde_json::json!({ "gateway": { "no_such_key": 1 } });
        assert!(build_new_config(patch, &old).is_ok());
        // 类型不匹配 → 400
        let bad_type = serde_json::json!({ "gateway": { "log_partition_days": "abc" } });
        assert!(build_new_config(bad_type, &old).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_creates_0600_and_preserves_existing_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "nextapi_cfgput_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        // 1) 原文件不存在 → 新文件 0600
        let fresh = dir.join("config.yaml");
        write_config_file_atomic(&fresh, "server:\n  listen: 0.0.0.0:3220\n").unwrap();
        let mode = std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "新建配置应为 0600，实际 {mode:o}");
        assert_eq!(
            std::fs::read_to_string(&fresh).unwrap(),
            "server:\n  listen: 0.0.0.0:3220\n"
        );

        // 2) 原文件为 0600 → 替换后仍是 0600（不被默认 0644 放宽）
        write_config_file_atomic(&fresh, "server:\n  listen: 0.0.0.0:3221\n").unwrap();
        let mode = std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "替换后应保留 0600，实际 {mode:o}");

        // 3) 原文件为 0640 → 沿用原权限位（不擅自收紧）
        std::fs::set_permissions(&fresh, std::fs::Permissions::from_mode(0o640)).unwrap();
        write_config_file_atomic(&fresh, "server:\n  listen: 0.0.0.0:3222\n").unwrap();
        let mode = std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640, "替换后应保留 0640，实际 {mode:o}");

        // 4) 不留临时文件
        assert!(!dir.join("config.yaml.tmp").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
