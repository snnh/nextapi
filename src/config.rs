//! 配置中心：YAML 文件加载 + hot/seed/derived 分类 + 热加载。
//!
//! 约定：
//! - `hot`（热加载项）：gateway / fx_auto_fetch / price_import / media_download /
//!   proxy / update_check / media_poller —— 文件变化即生效；
//! - `seed`（种子项）：admin / fx_rates / proxies —— 仅首次初始化写入 DB；
//! - 启动类参数：server.listen / database.url / server.admin_jwt_secret，
//!   优先级 env > UI > YAML（见 settings.rs）；
//! - `NEXTAPI_SECRET_KEY` 为唯一 env-only 例外，不落 DB/YAML。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 需重启才生效的启动类配置键（UI 标注用）。
pub const RESTART_REQUIRED_KEYS: &[&str] = &[
    "server.listen",
    "database.url",
    "server.admin_jwt_secret",
    // 连接池大小：池先于设置引擎建立（自举矛盾），UI 保存后**下次启动**生效
    "database.max_connections",
];

/// hot 键空间中实际仅在进程启动时读取/固化的键（保存后下次启动生效）。
/// 这类键仍在 HotConfig 中（便于 YAML/UI 统一存储），但 settings API 需标记
/// restart_required，避免 UI 误以为保存即生效。
///
/// 注：`gateway.log_partition_days` 的分区跨度在首次启动时固化到 `app_meta`，
/// 周期维护任务也在启动时捕获该值，运行期修改不会重建/迁移既有分区，故仍按
/// 「下次启动生效」处理。
pub const HOT_RESTART_REQUIRED_KEYS: &[&str] = &[
    "gateway.max_body_mb",
    "gateway.log_async",
    "gateway.log_queue_capacity",
    "gateway.log_wal_dir",
    "gateway.log_wal_file_max_mb",
    "gateway.log_partition_days",
];

/// 文件级（YAML / `/api/config` 视图）中在进程启动时读取并固化的键：
/// 不在 hot 键空间（不经 `/api/settings` 暴露，因此无法用 `restart_required`
/// 标记），但经 `/api/config` 修改后需重启才生效，API 需显式提示。
/// - `server.cors_origins`：启动时构建 CORS 层（main.rs）；
/// - `server.cookie_same_site`：启动时固化到 `AppState.cookie_same_site`。
pub const RESTART_REQUIRED_FILE_KEYS: &[&str] = &["server.cors_origins", "server.cookie_same_site"];

/// 已知占位密钥（docker-compose.yml / config.example.yaml 中的 CHANGE_ME 等）——
/// 公开仓库的固定占位串等同公开密钥，不可用于签名/加密。
pub const KNOWN_PLACEHOLDERS: &[&str] = &["change_me", "changeme"];

/// 是否命中已知占位密钥（大小写不敏感：避免 CHANGE_ME / change_me / ChangeMe 变体绕过）。
pub fn is_placeholder_secret(v: &str) -> bool {
    let lower = v.to_ascii_lowercase();
    KNOWN_PLACEHOLDERS.iter().any(|p| lower.contains(p))
}

/// JWT 密钥强度校验（与启动校验同源，供 `/api/config`、`/api/settings` 复用）。
///
/// 空值一律放行：空密钥的语义由启动流程决定（可由 `NEXTAPI_ADMIN_JWT_SECRET`
/// 提供、或 debug 模式生成临时密钥），写入端点不应据此误拒。
pub fn validate_jwt_secret(secret: &str, debug: bool) -> Result<(), String> {
    if secret.is_empty() {
        return Ok(());
    }
    if is_placeholder_secret(secret) {
        return Err(
            "server.admin_jwt_secret 仍是占位值，请替换为随机密钥（openssl rand -base64 48）"
                .into(),
        );
    }
    // HS256 密钥长度直接决定离线爆破成本：非 debug 模式要求至少 32 字节。
    if !debug && secret.len() < 32 {
        return Err(
            "server.admin_jwt_secret 太短（至少 32 字节），请用 `openssl rand -base64 48` 重新生成"
                .into(),
        );
    }
    Ok(())
}

/// 监听地址校验：空值放行（可由 `NEXTAPI_LISTEN` 提供），非空必须能解析为
/// `SocketAddr`（与启动时的 `listen.parse::<SocketAddr>()` 完全一致，不支持域名）。
pub fn validate_listen_addr(listen: &str) -> Result<(), String> {
    let v = listen.trim();
    if v.is_empty() {
        return Ok(());
    }
    v.parse::<std::net::SocketAddr>()
        .map(|_| ())
        .map_err(|e| format!("server.listen 非法（需 IP:端口，如 0.0.0.0:3220）: {e}"))
}

/// 启动类配置键 → 环境变量映射（env 仅启动时读取，UI 只读展示）。
pub const STARTUP_ENV_MAP: &[(&str, &str)] = &[
    ("server.listen", "NEXTAPI_LISTEN"),
    ("database.url", "DATABASE_URL"),
    ("server.admin_jwt_secret", "NEXTAPI_ADMIN_JWT_SECRET"),
    ("database.max_connections", "NEXTAPI_DB_MAX_CONNECTIONS"),
];

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("配置文件读取失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("配置文件解析失败: {0}")]
    Parse(#[from] serde_yaml::Error),
    #[error("配置键不存在或不可写: {0}")]
    UnknownKey(String),
    #[error("配置值类型不匹配: {key} = {value}")]
    BadValue { key: String, value: String },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigFile {
    pub server: ServerCfg,
    pub database: DatabaseCfg,
    pub gateway: GatewayCfg,
    pub admin: AdminCfg,
    /// seed 类：手动汇率
    pub fx_rates: Vec<FxRateSeed>,
    pub fx_auto_fetch: FxAutoFetchCfg,
    pub price_import: PriceImportCfg,
    pub media_download: MediaDownloadCfg,
    pub proxy: ProxyCfg,
    /// seed 类：初始代理配置
    pub proxies: Vec<ProxySeed>,
    pub update_check: UpdateCheckCfg,
    pub media_poller: MediaPollerCfg,
    pub model_sync: ModelSyncCfg,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerCfg {
    pub listen: String,
    /// 生产必填；为空且非 debug 模式则拒绝启动
    pub admin_jwt_secret: String,
    /// 调试模式：放宽启动检查。仅本地开发使用。
    pub debug: bool,
    /// 可信反向代理 CIDR/裸 IP；为空或 TCP 对端不在列表内时不信任
    /// X-Forwarded-For/X-Real-IP（按 ConnectInfo 对端判定）。
    pub trusted_proxies: Vec<String>,
    /// 允许跨域访问 API 的来源（精确匹配，如 `https://console.example.com`）。
    /// 为空表示不启用 CORS（默认同源部署）。可用环境变量
    /// `NEXTAPI_CORS_ORIGINS`（逗号分隔）追加。
    pub cors_origins: Vec<String>,
    /// 管理会话 Cookie 的 SameSite 策略：strict（默认）/ lax / none。
    /// 跨站前端使用 none，且必须配合 HTTPS；也可用 `NEXTAPI_COOKIE_SAME_SITE` 覆盖。
    pub cookie_same_site: String,
}

impl Default for ServerCfg {
    fn default() -> Self {
        Self {
            listen: "0.0.0.0:3220".into(),
            admin_jwt_secret: String::new(),
            debug: false,
            trusted_proxies: Vec::new(),
            cors_origins: Vec::new(),
            cookie_same_site: "strict".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DatabaseCfg {
    pub url: String,
    /// 数据库连接池上限（默认 16）。启动类参数：env `NEXTAPI_DB_MAX_CONNECTIONS` > YAML；
    /// 不提供 UI 编辑（连接池在设置引擎之前建立，与 database.url 同属自举矛盾）。
    /// 钳制到 1–256。
    pub max_connections: u32,
}

impl Default for DatabaseCfg {
    fn default() -> Self {
        Self {
            url: String::new(),
            max_connections: 16,
        }
    }
}

/// hot 类：网关运行参数（全部 UI 可配、热生效）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GatewayCfg {
    pub default_rate_limit_rpm: u32,
    pub default_timeout_secs: u64,
    pub stream_timeout_secs: u64,
    pub billing_timezone: String,
    /// 混合统计默认展示币种（CNY|USD）
    pub display_currency: String,
    /// 金额展示舍入小数位（DB 仍 NUMERIC(20,10)）
    pub display_precision: u32,
    /// 最近成功汇率超过该时长视为过期不可用
    pub fx_stale_max_minutes: u64,
    pub log_async: bool,
    /// 有界队列容量；溢出先写 WAL 再丢弃内存条目
    pub log_queue_capacity: usize,
    pub log_wal_dir: String,
    pub log_wal_file_max_mb: u64,
    /// usage_logs 每分区覆盖天数
    pub log_partition_days: u32,
    /// 按 Key debug 模式最长开启时长（分钟），到时自动关闭
    pub log_debug_ttl_minutes: u64,
    /// 登录接口防爆破限速（次/分钟）
    pub admin_login_rate_limit_per_min: u32,
    /// 管理端登录 JWT 有效期（分钟，1–43200）；仅影响新签发 token
    pub admin_login_expire_minutes: u64,
    /// 转 Anthropic 缺省 max_tokens
    pub anthropic_default_max_tokens: u64,
    /// Anthropic API 版本头（`anthropic-version`）；官方按日期发版，可随文档更新，
    /// 渠道也可用 extra.anthropic_version 单独覆盖
    pub anthropic_version: String,
    pub batch_insert_interval_ms: u64,
    /// 用量上限聚合结果缓存秒数
    pub quota_check_cache_secs: u64,
    /// block=429 硬阻断 | warn=仅日志告警
    pub quota_exceed_action: String,
    ///  Key 级粘性路由：同 Key 同模型固定落到同优先级组内最近成功的上游
    /// （便于利用上游缓存）；pinned 上游不可用（禁用/熔断/缺能力）自动回落加权随机。
    pub sticky_routing: bool,
    /// 渠道自动禁用（熔断）总开关：**默认 false**（不自动禁用任何渠道，失败只记日志并照常
    /// 重试/故障转移）；置 true 后才按 breaker_threshold 自动禁用 + 冷却 + 半开探活，
    /// 且单个渠道仍可用 extra.auto_disable=false 单独排除。手动禁用不受本开关影响。
    pub auto_disable_upstreams: bool,
    /// 单请求体上限（MiB，默认 100）。网关把请求体整体读入内存再解析，
    /// 调低可显著压低大 body（多图 base64 等）请求的内存峰值。
    /// ⚠️ 仅启动时生效（改动需重启）；钳制到 1–1024。
    pub max_body_mb: u64,
    /// 管理员密码 argon2 的内存成本（KiB，默认 19456 = 19 MiB）。
    /// 只影响**新生成**的哈希（改密 / 首次种子）——登录校验按库里哈希自带的参数分配，
    /// 因此调低后需改一次密码才会让登录峰值下降。钳制到 8192–1048576（安全性下限）。
    pub argon2_memory_kib: u32,
}

impl Default for GatewayCfg {
    fn default() -> Self {
        Self {
            default_rate_limit_rpm: 600,
            default_timeout_secs: 300,
            stream_timeout_secs: 600,
            billing_timezone: "Asia/Shanghai".into(),
            display_currency: "CNY".into(),
            display_precision: 6,
            fx_stale_max_minutes: 1440,
            log_async: true,
            log_queue_capacity: 10_000,
            log_wal_dir: "/data/wal".into(),
            log_wal_file_max_mb: 128,
            log_partition_days: 30,
            log_debug_ttl_minutes: 60,
            admin_login_rate_limit_per_min: 10,
            admin_login_expire_minutes: 1440,
            anthropic_default_max_tokens: 65536,
            anthropic_version: "2023-06-01".into(),
            batch_insert_interval_ms: 500,
            quota_check_cache_secs: 3,
            quota_exceed_action: "block".into(),
            sticky_routing: false,
            auto_disable_upstreams: false,
            max_body_mb: 100,
            argon2_memory_kib: 19_456,
        }
    }
}

/// seed 类：管理员账号（仅首次初始化写入 DB）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AdminCfg {
    pub username: String,
    /// 首次启动若为空则生成随机密码并写入 0600 文件（不再写日志）
    pub initial_password: String,
    /// 已存在则忽略 initial_password（argon2 哈希）
    pub password_hash: String,
}

impl Default for AdminCfg {
    fn default() -> Self {
        Self {
            username: "admin".into(),
            initial_password: String::new(),
            password_hash: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FxRateSeed {
    pub from: String,
    pub to: String,
    pub rate: rust_decimal::Decimal,
    #[serde(default = "default_manual")]
    pub source: String,
}

fn default_manual() -> String {
    "manual".into()
}

/// hot 类：联网拉取汇率。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FxAutoFetchCfg {
    pub enabled: bool,
    /// frankfurter | ecb | custom
    pub provider: String,
    pub base: String,
    pub symbols: Vec<String>,
    pub refresh_interval_minutes: u64,
    pub timeout_secs: u64,
    pub use_proxy: bool,
    /// 空 + use_proxy=true → 跟随 proxy.default_proxy_id
    pub proxy_id: String,
}

impl Default for FxAutoFetchCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            provider: "frankfurter".into(),
            base: "USD".into(),
            symbols: vec!["CNY".into()],
            refresh_interval_minutes: 60,
            timeout_secs: 10,
            use_proxy: false,
            proxy_id: String::new(),
        }
    }
}

/// hot 类：价格表 URL 导入。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PriceImportCfg {
    pub allow_url: bool,
    pub max_size_mb: u64,
    pub timeout_secs: u64,
    pub use_proxy: bool,
    pub proxy_id: String,
}

impl Default for PriceImportCfg {
    fn default() -> Self {
        Self {
            allow_url: true,
            max_size_mb: 1,
            timeout_secs: 10,
            use_proxy: false,
            proxy_id: String::new(),
        }
    }
}

/// hot 类：媒体 URL 下载转内联（默认关闭，SSRF 防护）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaDownloadCfg {
    pub enabled: bool,
    pub max_size_mb: u64,
    pub timeout_secs: u64,
    pub use_proxy: bool,
    pub proxy_id: String,
}

impl Default for MediaDownloadCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            max_size_mb: 10,
            timeout_secs: 30,
            use_proxy: false,
            proxy_id: String::new(),
        }
    }
}

/// hot 类：系统默认代理与全局直连名单。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProxyCfg {
    /// 空 = 直连；各外联场景 use_proxy=true 且未指定 proxy_id 时跟随此值
    pub default_proxy_id: String,
    /// 全局直连名单（与所选代理自身 no_proxy 取并集；CIDR/域名，支持 * 后缀通配）
    pub no_proxy: Vec<String>,
    /// 代理连通性测试固定探测地址（白名单，防 SSRF）
    pub probe_url: String,
}

impl Default for ProxyCfg {
    fn default() -> Self {
        Self {
            default_proxy_id: String::new(),
            no_proxy: Vec::new(),
            probe_url: "https://api.github.com".into(),
        }
    }
}

/// seed 类：初始代理配置（密码导入即加密，导出仅掩码）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProxySeed {
    pub name: String,
    /// http | https | socks5
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub no_proxy: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl Default for ProxySeed {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: "http".into(),
            host: String::new(),
            port: 8080,
            username: None,
            password: None,
            no_proxy: Vec::new(),
            enabled: true,
        }
    }
}

/// hot 类：GitHub 更新检查。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateCheckCfg {
    pub enabled: bool,
    /// 如 owner/nextapi
    pub repo: String,
    /// 0 = 关闭定时，仅手动检查
    pub interval_hours: u64,
    pub use_proxy: bool,
    pub proxy_id: String,
}

impl Default for UpdateCheckCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            repo: String::new(),
            interval_hours: 24,
            use_proxy: false,
            proxy_id: String::new(),
        }
    }
}

/// hot 类：图片/视频异步任务轮询。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaPollerCfg {
    pub interval_secs: u64,
    pub max_age_hours: u64,
}

impl Default for MediaPollerCfg {
    fn default() -> Self {
        Self {
            interval_secs: 5,
            max_age_hours: 24,
        }
    }
}

/// hot 类：渠道模型自动同步（model_sync='auto' 的上游定时拉取模型列表并对账托管路由）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelSyncCfg {
    pub enabled: bool,
    /// 同步间隔（分钟）；0 = 仅手动触发
    pub interval_minutes: u64,
}

impl Default for ModelSyncCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_minutes: 30,
        }
    }
}

/// hot 类运行参数全集（热加载原子替换的单位）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HotConfig {
    pub gateway: GatewayCfg,
    pub fx_auto_fetch: FxAutoFetchCfg,
    pub price_import: PriceImportCfg,
    pub media_download: MediaDownloadCfg,
    pub proxy: ProxyCfg,
    pub update_check: UpdateCheckCfg,
    pub media_poller: MediaPollerCfg,
    pub model_sync: ModelSyncCfg,
}

impl ConfigFile {
    /// 从完整配置中提取 hot 部分。
    pub fn hot(&self) -> HotConfig {
        HotConfig {
            gateway: self.gateway.clone(),
            fx_auto_fetch: self.fx_auto_fetch.clone(),
            price_import: self.price_import.clone(),
            media_download: self.media_download.clone(),
            proxy: self.proxy.clone(),
            update_check: self.update_check.clone(),
            media_poller: self.media_poller.clone(),
            model_sync: self.model_sync.clone(),
        }
    }
}

/// 加载 YAML 配置文件；文件不存在时返回默认值并记 warning（允许纯 env/DB 启动）。
pub fn load_file(path: &str) -> Result<ConfigFile, ConfigError> {
    match std::fs::read_to_string(Path::new(path)) {
        Ok(content) => Ok(serde_yaml::from_str(&content)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::warn!(path, "配置文件不存在，使用内置默认值");
            Ok(ConfigFile::default())
        }
        Err(e) => Err(e.into()),
    }
}

/// 将 JSON 值递归扁平化为点分键列表（对象展开，数组/标量为叶子）。
fn flatten_json(
    value: &serde_json::Value,
    prefix: &str,
    out: &mut Vec<(String, serde_json::Value)>,
) {
    match value {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                let key = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten_json(v, &key, out);
            }
        }
        _ => out.push((prefix.to_string(), value.clone())),
    }
}

/// 将 HotConfig 扁平化为点分键值列表，如 ("gateway.display_currency", "CNY")。
/// 用于 system_settings 的键空间（UI 全配置）。输出按键名排序，保证确定性。
pub fn hot_flat(hot: &HotConfig) -> Vec<(String, serde_json::Value)> {
    let value = serde_json::to_value(hot).expect("HotConfig 序列化失败");
    let mut out = Vec::new();
    flatten_json(&value, "", &mut out);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// 归一化 Cookie SameSite 策略：仅 strict/lax/none 有效，其它值回落 strict。
pub fn normalize_cookie_same_site(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" => "none".into(),
        "lax" => "lax".into(),
        _ => "strict".into(),
    }
}

/// 合并 YAML 与 env 的 CORS 来源：去空白、去重；`*` 与空项跳过
/// （带 Cookie 的 CORS 不允许通配来源）。
pub fn merge_cors_origins(yaml: &[String], env: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in yaml
        .iter()
        .map(String::as_str)
        .chain(env.into_iter().flat_map(|s| s.split(',')))
    {
        let origin = raw.trim();
        if origin.is_empty() || origin == "*" {
            continue;
        }
        if !out.iter().any(|v| v == origin) {
            out.push(origin.to_string());
        }
    }
    out
}

/// 单请求体上限字节数（1–1024 MiB，越界钳制；默认 100 MiB 与旧行为一致）。
pub fn body_limit_bytes(max_body_mb: u64) -> usize {
    (max_body_mb.clamp(1, 1024) as usize) * 1024 * 1024
}

/// argon2 内存成本钳制（KiB，8192–1048576）。
pub fn clamp_argon2_memory_kib(v: u32) -> u32 {
    v.clamp(8 * 1024, 1024 * 1024)
}

/// 数据库连接池上限钳制（1–256）。
pub fn clamp_pool_max_connections(v: u32) -> u32 {
    v.clamp(1, 256)
}

/// 连接池上限取值优先级：env > UI > YAML。三者逐个尝试解析（空串/非法值跳过），
/// 都不可用时用 YAML 值，最终钳制到 1–256。
pub fn resolve_pool_max_connections(env: Option<&str>, ui: Option<&str>, yaml: u32) -> u32 {
    let parse = |v: Option<&str>| v.and_then(|s| s.trim().parse::<u32>().ok());
    clamp_pool_max_connections(parse(env).or_else(|| parse(ui)).unwrap_or(yaml))
}

/// 沿点分路径写入新值；路径段为空、中间键缺失或中间值非对象 → UnknownKey。
fn set_json_path(
    value: &mut serde_json::Value,
    path: &str,
    new_value: &serde_json::Value,
) -> Result<(), ConfigError> {
    let parts: Vec<&str> = path.split('.').collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Err(ConfigError::UnknownKey(path.to_string()));
    }
    let mut cur = value;
    for (i, part) in parts.iter().enumerate() {
        let obj = cur
            .as_object_mut()
            .ok_or_else(|| ConfigError::UnknownKey(path.to_string()))?;
        if i == parts.len() - 1 {
            if !obj.contains_key(*part) {
                return Err(ConfigError::UnknownKey(path.to_string()));
            }
            obj.insert(part.to_string(), new_value.clone());
            return Ok(());
        }
        cur = obj
            .get_mut(*part)
            .ok_or_else(|| ConfigError::UnknownKey(path.to_string()))?;
    }
    unreachable!()
}

/// 在 base 上应用点分键覆盖，返回新的 HotConfig。
/// 键不存在或值类型不匹配时返回 ConfigError。
pub fn apply_overrides(
    base: &HotConfig,
    overrides: &[(String, serde_json::Value)],
) -> Result<HotConfig, ConfigError> {
    let mut value = serde_json::to_value(base).expect("HotConfig 序列化失败");
    for (key, val) in overrides {
        set_json_path(&mut value, key, val)?;
        // 每写一个键立即反序列化校验，精确定位类型不匹配的键
        serde_json::from_value::<HotConfig>(value.clone()).map_err(|_| ConfigError::BadValue {
            key: key.clone(),
            value: val.to_string(),
        })?;
    }
    serde_json::from_value(value).map_err(|_| ConfigError::BadValue {
        key: "<整体>".into(),
        value: String::new(),
    })
}

/// 仅当值为非空字符串时替换为 "***"；空串、null、非字符串保持原样。
fn mask_string_field(v: &mut serde_json::Value) {
    if let serde_json::Value::String(s) = v {
        if !s.is_empty() {
            *v = serde_json::Value::String("***".into());
        }
    }
}

/// 递归 JSON merge：以 `base` 为底，按 `patch` 覆盖（原地修改 `base`）。
///
/// - 两侧都是对象 → 逐键递归合并（`patch` 未出现的键保留 `base` 原值）；
/// - 其它情况（标量、数组、null，或类型不一致）→ `patch` 整体替换 `base`。
///
/// 用途：`PUT /api/config` 支持**部分提交**——未提交的字段（含 `server.admin_jwt_secret`、
/// `admin.password_hash`、`database.url` 等启动必需项）必须保留旧值，否则 `ConfigFile`
/// 的 `serde(default)` 会把它们清空并落盘，导致服务重启后无法启动。
pub fn merge_config_json(base: &mut serde_json::Value, patch: &serde_json::Value) {
    match (base, patch) {
        (serde_json::Value::Object(base_map), serde_json::Value::Object(patch_map)) => {
            for (k, v) in patch_map {
                match base_map.get_mut(k) {
                    Some(slot) => merge_config_json(slot, v),
                    None => {
                        base_map.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (slot, other) => *slot = other.clone(),
    }
}

/// 导出配置时对敏感字段掩码（上游 api_key、admin_jwt_secret、database.url、代理密码等）。
/// 输入为 ConfigFile 序列化后的 JSON，原地修改。
pub fn mask_config_json(v: &mut serde_json::Value) {
    if let Some(server) = v.get_mut("server").and_then(|s| s.as_object_mut()) {
        if let Some(sec) = server.get_mut("admin_jwt_secret") {
            mask_string_field(sec);
        }
    }
    if let Some(db) = v.get_mut("database").and_then(|d| d.as_object_mut()) {
        if let Some(url) = db.get_mut("url") {
            mask_string_field(url);
        }
    }
    if let Some(admin) = v.get_mut("admin").and_then(|a| a.as_object_mut()) {
        for k in ["password_hash", "initial_password"] {
            if let Some(p) = admin.get_mut(k) {
                mask_string_field(p);
            }
        }
    }
    if let Some(proxies) = v.get_mut("proxies").and_then(|p| p.as_array_mut()) {
        for item in proxies.iter_mut() {
            if let Some(o) = item.as_object_mut() {
                if let Some(pw) = o.get_mut("password") {
                    mask_string_field(pw);
                }
            }
        }
    }
}

/// 监听配置文件变化（debounce 后通过 tx 通知）。返回的 watcher 必须保持存活。
pub fn watch(
    path: &str,
    tx: tokio::sync::mpsc::UnboundedSender<()>,
) -> notify::Result<notify::RecommendedWatcher> {
    use notify::{RecommendedWatcher, Watcher};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    // 监听父目录而非文件本身，避免编辑器原子重命名导致监听丢失
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    let dir = target
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    let (event_tx, event_rx) = mpsc::channel::<Result<notify::Event, notify::Error>>();
    let mut watcher = RecommendedWatcher::new(
        move |res: Result<notify::Event, notify::Error>| {
            let _ = event_tx.send(res);
        },
        notify::Config::default(),
    )?;
    watcher.watch(&dir, notify::RecursiveMode::NonRecursive)?;

    // 后台线程做 500ms 尾沿 debounce：仅当事件涉及目标文件时通知一次
    std::thread::spawn(move || {
        const DEBOUNCE: Duration = Duration::from_millis(500);
        let is_target =
            |p: &PathBuf| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()) == target;
        let mut pending = false;
        let mut last: Option<Instant> = None;
        loop {
            let wait = match last {
                Some(t) => DEBOUNCE.saturating_sub(t.elapsed()),
                None => DEBOUNCE,
            };
            match event_rx.recv_timeout(wait) {
                Ok(Ok(event)) => {
                    if event.paths.iter().any(is_target) {
                        pending = true;
                        last = Some(Instant::now());
                    }
                }
                Ok(Err(_)) => {} // 忽略单个事件错误
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if pending && last.map(|t| t.elapsed() >= DEBOUNCE).unwrap_or(false) {
                        let _ = tx.send(());
                        pending = false;
                        last = None;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if pending {
                        let _ = tx.send(());
                    }
                    break;
                }
            }
        }
    });

    Ok(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_disable_off_by_default() {
        // 渠道自动禁用默认关闭：默认不自动禁用任何渠道（需手动在系统设置打开）；
        // 同时保证新键进入 hot 键空间（UI 可读可写）
        let flat = hot_flat(&HotConfig::default());
        let map: std::collections::BTreeMap<_, _> = flat.into_iter().collect();
        assert_eq!(
            map.get("gateway.auto_disable_upstreams").unwrap(),
            &serde_json::json!(false)
        );
    }

    #[test]
    fn memory_knobs_defaults_and_clamps() {
        // 默认值与旧行为一致：请求体 100 MiB、argon2 内存 19456 KiB、连接池 16
        let map: std::collections::BTreeMap<_, _> =
            hot_flat(&HotConfig::default()).into_iter().collect();
        assert_eq!(
            map.get("gateway.max_body_mb").unwrap(),
            &serde_json::json!(100)
        );
        assert_eq!(
            map.get("gateway.argon2_memory_kib").unwrap(),
            &serde_json::json!(19_456)
        );
        assert_eq!(DatabaseCfg::default().max_connections, 16);

        // 钳制：请求体 1–1024 MiB
        assert_eq!(body_limit_bytes(0), 1024 * 1024);
        assert_eq!(body_limit_bytes(100), 100 * 1024 * 1024);
        assert_eq!(body_limit_bytes(u64::MAX), 1024 * 1024 * 1024);
        // 钳制：argon2 8192–1048576 KiB、连接池 1–256
        assert_eq!(clamp_argon2_memory_kib(1), 8 * 1024);
        assert_eq!(clamp_argon2_memory_kib(19_456), 19_456);
        assert_eq!(clamp_argon2_memory_kib(u32::MAX), 1024 * 1024);
        assert_eq!(clamp_pool_max_connections(0), 1);
        assert_eq!(clamp_pool_max_connections(16), 16);
        assert_eq!(clamp_pool_max_connections(9_999), 256);
    }

    #[test]
    fn pool_max_connections_precedence_env_ui_yaml() {
        // env > UI > YAML
        assert_eq!(resolve_pool_max_connections(Some("4"), Some("8"), 16), 4);
        assert_eq!(resolve_pool_max_connections(None, Some("8"), 16), 8);
        assert_eq!(resolve_pool_max_connections(None, None, 16), 16);
        // 非法/空值逐级回落，最终结果钳制
        assert_eq!(resolve_pool_max_connections(Some("x"), Some("8"), 16), 8);
        assert_eq!(resolve_pool_max_connections(Some(" "), Some(""), 16), 16);
        assert_eq!(resolve_pool_max_connections(Some("9999"), None, 16), 256);
        assert_eq!(resolve_pool_max_connections(Some("0"), None, 16), 1);
    }

    #[test]
    fn hot_flat_keys_and_values() {
        let mut hot = HotConfig::default();
        hot.gateway.display_currency = "USD".into();
        hot.proxy.no_proxy = vec!["a.com".into(), "b.com".into()];

        let flat = hot_flat(&hot);
        let map: std::collections::BTreeMap<_, _> = flat.clone().into_iter().collect();

        assert_eq!(
            map.get("gateway.display_currency").unwrap(),
            &serde_json::json!("USD")
        );
        assert_eq!(
            map.get("gateway.default_rate_limit_rpm").unwrap(),
            &serde_json::json!(600)
        );
        assert_eq!(
            map.get("proxy.no_proxy").unwrap(),
            &serde_json::json!(["a.com", "b.com"])
        );

        // 输出按键名确定性排序
        let keys: Vec<&String> = flat.iter().map(|(k, _)| k).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
    }

    #[test]
    fn apply_overrides_normal_and_immutable_base() {
        let base = HotConfig::default();
        let out = apply_overrides(
            &base,
            &[
                ("gateway.display_currency".into(), serde_json::json!("EUR")),
                ("proxy.default_proxy_id".into(), serde_json::json!("p1")),
            ],
        )
        .unwrap();
        assert_eq!(out.gateway.display_currency, "EUR");
        assert_eq!(out.proxy.default_proxy_id, "p1");
        assert_eq!(base.gateway.display_currency, "CNY"); // 不修改 base
    }

    #[test]
    fn apply_overrides_unknown_key_errors() {
        let base = HotConfig::default();
        let res = apply_overrides(&base, &[("unknown.path".into(), serde_json::json!(1))]);
        assert!(matches!(res, Err(ConfigError::UnknownKey(ref k)) if k == "unknown.path"));
    }

    #[test]
    fn apply_overrides_bad_value_errors() {
        let base = HotConfig::default();
        let res = apply_overrides(
            &base,
            &[("gateway.display_currency".into(), serde_json::json!(123))],
        );
        match res {
            Err(ConfigError::BadValue { key, value }) => {
                assert_eq!(key, "gateway.display_currency");
                assert_eq!(value, "123");
            }
            other => panic!("期望 BadValue，得到 {other:?}"),
        }
    }

    #[test]
    fn mask_sensitive_fields() {
        let mut v = serde_json::json!({
            "server": { "listen": "0.0.0.0:3220", "admin_jwt_secret": "s3cret", "debug": false },
            "database": { "url": "postgres://user:pw@db/nextapi" },
            "admin": { "username": "admin", "initial_password": "init123", "password_hash": "$argon2$..." },
            "proxies": [
                { "name": "p1", "password": "pw1" },
                { "name": "p2", "password": "" }
            ]
        });
        mask_config_json(&mut v);

        assert_eq!(v["server"]["admin_jwt_secret"], "***");
        assert_eq!(v["database"]["url"], "***");
        assert_eq!(v["admin"]["initial_password"], "***");
        assert_eq!(v["admin"]["password_hash"], "***");
        assert_eq!(v["proxies"][0]["password"], "***");
        assert_eq!(v["proxies"][1]["password"], ""); // 空字符串保持原样
        assert_eq!(v["server"]["listen"], "0.0.0.0:3220"); // 非敏感字段不受影响
    }

    #[test]
    fn hot_restart_keys_include_startup_only_keys() {
        // 分区天数在首次启动固化到 app_meta，周期任务也使用启动期捕获值，
        // 运行期修改需重启才生效（与前端 STARTUP_ONLY_KEYS 口径一致）。
        assert!(HOT_RESTART_REQUIRED_KEYS.contains(&"gateway.log_partition_days"));
        // 该键仍在 hot 键空间（UI 可读可写）
        let flat: std::collections::BTreeMap<_, _> =
            hot_flat(&HotConfig::default()).into_iter().collect();
        assert!(flat.contains_key("gateway.log_partition_days"));
        // 仍需重启的固化键保留
        assert!(HOT_RESTART_REQUIRED_KEYS.contains(&"gateway.max_body_mb"));
        assert!(HOT_RESTART_REQUIRED_KEYS.contains(&"gateway.log_wal_dir"));
        // 文件级固化键（不在 hot 键空间，仅 /api/config 可见）
        for key in RESTART_REQUIRED_FILE_KEYS {
            assert!(!flat.contains_key(*key), "{key} 不应在 hot 键空间");
            assert!(!HOT_RESTART_REQUIRED_KEYS.contains(key));
        }
        assert!(RESTART_REQUIRED_FILE_KEYS.contains(&"server.cors_origins"));
        assert!(RESTART_REQUIRED_FILE_KEYS.contains(&"server.cookie_same_site"));
    }

    #[test]
    fn merge_config_json_partial_patch_keeps_old_fields() {
        // 部分提交：未提交字段（启动必需项）必须保留旧值
        let mut base = serde_json::json!({
            "server": { "listen": "0.0.0.0:3220", "admin_jwt_secret": "real-secret", "debug": false },
            "database": { "url": "postgres://u:p@h/db", "max_connections": 16 },
            "admin": { "username": "admin", "password_hash": "$argon2$xxx" },
            "gateway": { "log_partition_days": 30, "max_body_mb": 100 }
        });
        let patch = serde_json::json!({
            "gateway": { "log_partition_days": 7 },
            "proxies": [{ "name": "p1", "password": "***" }]
        });
        merge_config_json(&mut base, &patch);
        assert_eq!(base["gateway"]["log_partition_days"], 7);
        assert_eq!(base["gateway"]["max_body_mb"], 100); // 同层未提交键保留
        assert_eq!(base["server"]["admin_jwt_secret"], "real-secret"); // 启动必需项保留
        assert_eq!(base["database"]["url"], "postgres://u:p@h/db");
        assert_eq!(base["admin"]["password_hash"], "$argon2$xxx");
        // 新键（base 中不存在）直接写入
        assert_eq!(base["proxies"][0]["name"], "p1");
    }

    #[test]
    fn merge_config_json_replaces_arrays_and_scalars() {
        let mut base = serde_json::json!({
            "server": { "cors_origins": ["https://a.example", "https://b.example"] },
            "proxies": [{ "name": "p1" }, { "name": "p2" }],
            "gateway": { "max_body_mb": 100 }
        });
        let patch = serde_json::json!({
            // 数组整体替换（不做元素级合并）
            "server": { "cors_origins": ["https://c.example"] },
            "proxies": [{ "name": "p3" }],
            // 显式空串/零值覆盖旧值（清空语义由提交方负责）
            "gateway": { "max_body_mb": 0 }
        });
        merge_config_json(&mut base, &patch);
        assert_eq!(
            base["server"]["cors_origins"],
            serde_json::json!(["https://c.example"])
        );
        assert_eq!(base["proxies"], serde_json::json!([{ "name": "p3" }]));
        assert_eq!(base["gateway"]["max_body_mb"], 0);
    }

    #[test]
    fn jwt_secret_and_listen_validation() {
        // 占位值（大小写不敏感）一律拒绝
        for v in ["change_me", "CHANGE_ME", "ChangeMe", "my-changeme-key"] {
            assert!(validate_jwt_secret(v, true).is_err(), "{v} 应被拒绝");
        }
        // 空值放行（可由 env 提供）
        assert!(validate_jwt_secret("", false).is_ok());
        // 非 debug：至少 32 字节
        let short = "a".repeat(31);
        let long = "a".repeat(32);
        assert!(validate_jwt_secret(&short, false).is_err());
        assert!(validate_jwt_secret(&long, false).is_ok());
        // debug：允许短密钥
        assert!(validate_jwt_secret(&short, true).is_ok());

        // 监听地址：空放行（env 可提供），非空必须是 SocketAddr
        assert!(validate_listen_addr("").is_ok());
        assert!(validate_listen_addr("  ").is_ok());
        assert!(validate_listen_addr("0.0.0.0:3220").is_ok());
        assert!(validate_listen_addr("[::]:3220").is_ok());
        assert!(validate_listen_addr("127.0.0.1:9000").is_ok());
        assert!(validate_listen_addr("3220").is_err());
        assert!(validate_listen_addr("0.0.0.0").is_err());
        assert!(validate_listen_addr("example.com:3220").is_err());
        assert!(validate_listen_addr("0.0.0.0:99999").is_err());
    }

    #[test]
    fn example_config_parses() {
        let cfg: ConfigFile = serde_yaml::from_str(include_str!("../config.example.yaml"))
            .expect("config.example.yaml 必须能解析");
        assert_eq!(cfg.server.cookie_same_site, "strict");
        assert!(cfg.server.cors_origins.is_empty());
    }

    #[test]
    fn cors_and_cookie_config_normalization() {
        assert_eq!(normalize_cookie_same_site("NONE"), "none");
        assert_eq!(normalize_cookie_same_site(" lax "), "lax");
        assert_eq!(normalize_cookie_same_site("weird"), "strict");
        let got = merge_cors_origins(
            &["https://a.example".into(), " https://a.example ".into()],
            Some("https://b.example,*, ,https://a.example"),
        );
        assert_eq!(got, vec!["https://a.example", "https://b.example"]);
    }

    #[tokio::test]
    async fn watch_notifies_on_change() {
        let dir = std::env::temp_dir().join(format!(
            "nextapi_cfg_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.yaml");
        std::fs::write(&file, "a: 1\n").unwrap();

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let _watcher = watch(file.to_str().unwrap(), tx).unwrap();

        std::thread::sleep(std::time::Duration::from_millis(200));
        std::fs::write(&file, "a: 2\n").unwrap();

        let got = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv()).await;
        assert!(got.is_ok(), "应在超时前收到配置变更通知");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
