//! 种子初始化（seed 类配置，仅首次初始化写入 DB）。
//!
//! 以 `app_meta.seeded_at` 为标记，不采用"表空才写入"，
//! 避免管理员清空实体后重启被种子复活。
//!
//! 全部 SQL 使用运行时校验（sqlx::query），不使用 query! 宏（无编译期数据库）。

use std::io::Write;

use crate::config::ConfigFile;
use crate::crypto::Crypto;
use rand::RngExt;
use sqlx::{PgPool, Postgres, Transaction};

/// 若 app_meta.seeded_at 不存在，则执行种子写入并设置标记；否则直接返回。
/// 种子内容（M1 范围）：
/// - admin_users：admin.username + （password_hash 优先，其次 initial_password /
///   env NEXTAPI_ADMIN_INITIAL_PASSWORD，皆空则生成随机密码写入仅属主可读的文件，
///   不再写入日志）；
/// - proxy_configs：cfg.proxies（密码经 Crypto 加密；有密码但无密钥时报错）；
/// - fx_rates：cfg.fx_rates（source=manual 等）。
pub async fn seed_if_needed(
    pool: &PgPool,
    cfg: &ConfigFile,
    crypto: &Crypto,
) -> anyhow::Result<()> {
    // 已有 seeded_at 标记 → 直接返回，防止种子复活
    let seeded = sqlx::query("SELECT key FROM app_meta WHERE key = 'seeded_at'")
        .fetch_optional(pool)
        .await?;
    if seeded.is_some() {
        return Ok(());
    }

    let mut tx: Transaction<'_, Postgres> = pool.begin().await?;

    seed_admin(&mut tx, cfg).await?;
    seed_proxies(&mut tx, cfg, crypto).await?;
    seed_fx_rates(&mut tx, cfg).await?;

    sqlx::query(
        "INSERT INTO app_meta (key, value) VALUES ('seeded_at', to_jsonb(now())) \
         ON CONFLICT (key) DO UPDATE SET value = to_jsonb(now()), updated_at = now()",
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    tracing::info!("种子初始化完成（app_meta.seeded_at 已标记）");
    Ok(())
}

/// 管理员账号：仅当 username 不存在时插入（避免覆盖管理员后续修改）。
async fn seed_admin(tx: &mut Transaction<'_, Postgres>, cfg: &ConfigFile) -> anyhow::Result<()> {
    let exists = sqlx::query("SELECT username FROM admin_users WHERE username = $1")
        .bind(&cfg.admin.username)
        .fetch_optional(&mut **tx)
        .await?;
    if exists.is_some() {
        return Ok(());
    }
    let password_hash = resolve_admin_password_hash(cfg)?;
    sqlx::query("INSERT INTO admin_users (username, password_hash) VALUES ($1, $2)")
        .bind(&cfg.admin.username)
        .bind(&password_hash)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// 密码哈希优先级：password_hash（已是 argon2）> initial_password >
/// env NEXTAPI_ADMIN_INITIAL_PASSWORD > 生成随机密码（写入 0600 文件）。
fn resolve_admin_password_hash(cfg: &ConfigFile) -> anyhow::Result<String> {
    // 种子发生在设置引擎之前，这里只能看到 YAML/文件配置（UI 覆盖此时读不到）；
    // 之后改密走 gateway.argon2_memory_kib 的生效值。
    let memory_kib = cfg.hot().gateway.argon2_memory_kib;
    if !cfg.admin.password_hash.is_empty() {
        return Ok(cfg.admin.password_hash.clone());
    }
    if !cfg.admin.initial_password.is_empty() {
        return argon2_hash(&cfg.admin.initial_password, memory_kib);
    }
    if let Ok(p) = std::env::var("NEXTAPI_ADMIN_INITIAL_PASSWORD") {
        if !p.is_empty() {
            return argon2_hash(&p, memory_kib);
        }
    }
    // 随机密码只落盘（0600），绝不写入日志：日志常被集中采集，明文密码会扩大泄露面。
    let password = generate_random_password();
    let path = initial_password_path();
    write_private_file(&path, &format!("{password}\n")).map_err(|e| {
        anyhow::anyhow!(
            "未配置管理员初始密码，且无法写入 {}: {e}；请设置 NEXTAPI_ADMIN_INITIAL_PASSWORD \
             或 admin.initial_password，或通过 NEXTAPI_INITIAL_PASSWORD_FILE 指定可写文件",
            path.display()
        )
    })?;
    tracing::warn!(
        username = %cfg.admin.username,
        path = %path.display(),
        "未配置管理员初始密码：已生成随机密码并写入该文件（权限 600）。请读取后立即登录修改；\
         密码不会写入日志"
    );
    argon2_hash(&password, memory_kib)
}

/// 初始管理员密码文件路径：显式 env > Docker 持久卷 /data > 当前目录。
pub(crate) fn initial_password_path() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("NEXTAPI_INITIAL_PASSWORD_FILE") {
        let p = p.trim();
        if !p.is_empty() {
            return std::path::PathBuf::from(p);
        }
    }
    let data = std::path::Path::new("/data");
    if data.is_dir() {
        data.join("initial-admin-password.txt")
    } else {
        std::path::PathBuf::from("initial-admin-password.txt")
    }
}

/// 写入仅属主可读写（0600）的文件；非 Unix 平台退回普通写入。
fn write_private_file(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // 不跟随符号链接：避免 cwd/数据卷中的软链把写入重定向到其他文件。
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let mut f = opts.open(path)?;
    f.write_all(content.as_bytes())?;
    f.sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// 首次成功登录后删除初始密码文件：明文口令不应长期停留在磁盘上。
/// 只处理默认路径；`NEXTAPI_INITIAL_PASSWORD_FILE` 自定义路径由管理员自行管理，
/// 避免环境变量指向任意文件时被误删。文件不存在（显式配置了密码）时静默跳过。
pub(crate) fn remove_initial_password_file() {
    if std::env::var("NEXTAPI_INITIAL_PASSWORD_FILE")
        .map(|p| !p.trim().is_empty())
        .unwrap_or(false)
    {
        return;
    }
    let path = initial_password_path();
    if path.file_name().and_then(|s| s.to_str()) != Some("initial-admin-password.txt") {
        return;
    }
    if !path.exists() {
        return;
    }
    match std::fs::remove_file(&path) {
        Ok(()) => tracing::info!(path = %path.display(), "已删除初始管理员密码文件"),
        Err(e) => tracing::warn!(
            path = %path.display(),
            error = %e,
            "删除初始管理员密码文件失败，请手动删除"
        ),
    }
}

/// argon2（默认参数）计算 PHC 字符串。
/// argon2 哈希（内存成本可配：`gateway.argon2_memory_kib`，默认 19 MiB；越界钳制）。
fn argon2_hash(password: &str, memory_kib: u32) -> anyhow::Result<String> {
    use argon2::password_hash::PasswordHasher;
    use argon2::Argon2;
    let m = crate::config::clamp_argon2_memory_kib(memory_kib);
    let params = argon2::Params::new(m, 2, 1, None).unwrap_or_default();
    // password-hash 0.6：hash_password 内部生成随机盐
    let hash = Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
        .hash_password(password.as_bytes())
        .map_err(|e| anyhow::anyhow!("argon2 哈希失败: {e}"))?;
    Ok(hash.to_string())
}

/// 生成 16 位随机字母数字密码。
fn generate_random_password() -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::rng();
    (0..16)
        .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
        .collect()
}

/// 代理配置：按 name 幂等；password 非空时必须经 Crypto 加密，密钥缺失则报错。
async fn seed_proxies(
    tx: &mut Transaction<'_, Postgres>,
    cfg: &ConfigFile,
    crypto: &Crypto,
) -> anyhow::Result<()> {
    for p in &cfg.proxies {
        let password_enc = match &p.password {
            Some(pw) if !pw.is_empty() => Some(crypto.encrypt(pw).map_err(|_| {
                anyhow::anyhow!(
                    "代理 `{}` 配置了密码，但 {} 未设置，无法加密存储",
                    p.name,
                    crate::crypto::ENV_SECRET_KEY
                )
            })?),
            _ => None,
        };
        sqlx::query(
            "INSERT INTO proxy_configs (name, kind, host, port, username, password_enc, no_proxy, enabled) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (name) DO NOTHING",
        )
        .bind(&p.name)
        .bind(&p.kind)
        .bind(&p.host)
        .bind(p.port as i32)
        .bind(&p.username)
        .bind(&password_enc)
        .bind(&p.no_proxy)
        .bind(p.enabled)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// 汇率：按 (from,to,source) 幂等；manual 的 fetched_at 为 NULL。
async fn seed_fx_rates(tx: &mut Transaction<'_, Postgres>, cfg: &ConfigFile) -> anyhow::Result<()> {
    for f in &cfg.fx_rates {
        let fetched_at: Option<chrono::DateTime<chrono::Utc>> = if f.source == "manual" {
            None
        } else {
            Some(chrono::Utc::now())
        };
        sqlx::query(
            "INSERT INTO fx_rates (currency_from, currency_to, rate, source, fetched_at) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (currency_from, currency_to, source) DO NOTHING",
        )
        .bind(&f.from)
        .bind(&f.to)
        .bind(f.rate)
        .bind(&f.source)
        .bind(fetched_at)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_password_format() {
        let p = generate_random_password();
        assert_eq!(p.len(), 16);
        assert!(p.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn argon2_hash_verifiable() {
        use argon2::password_hash::{phc::PasswordHash, PasswordVerifier};
        use argon2::Argon2;
        let h = argon2_hash("test-password", 19_456).unwrap();
        let parsed = PasswordHash::new(&h).unwrap();
        assert!(Argon2::default()
            .verify_password(b"test-password", &parsed)
            .is_ok());
        assert!(Argon2::default()
            .verify_password(b"wrong", &parsed)
            .is_err());
    }

    #[test]
    fn generated_password_file_is_private() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("nextapi-seed-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("initial-admin-password.txt");
        write_private_file(&path, "s3cret\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "s3cret\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn password_priority_password_hash_first() {
        let cfg = ConfigFile {
            admin: crate::config::AdminCfg {
                username: "admin".into(),
                initial_password: "plain".into(),
                password_hash: "$argon2$pre-hashed".into(),
            },
            ..Default::default()
        };
        assert_eq!(
            resolve_admin_password_hash(&cfg).unwrap(),
            "$argon2$pre-hashed"
        );
    }
}
