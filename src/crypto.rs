//! 敏感字段应用层加密：AES-256-GCM。
//!
//! 密钥来自环境变量 `NEXTAPI_SECRET_KEY`（env-only，不落 DB/YAML，不可 UI 设置）。
//! 主密钥经 **HKDF-SHA256**（RFC 5869，固定 salt + 用途标签 info）派生 32 字节，
//! 不再直接使用裸 `SHA-256(secret)`——HKDF 把「口令/密钥」与「字段加密密钥」解耦，
//! 并带用途域分离（同一 secret 复用于其它场景时派生出不同密钥）。
//!
//! 存储格式（v2）：`v2:base64(12B nonce || ciphertext+tag)`，带版本前缀便于后续演进。
//! 兼容：无前缀的历史密文（`base64(nonce||ct)`）仍可用旧派生方式
//! `SHA-256(secret)` 解密，保证存量数据可读；`encrypt` 只产出 v2。
//! 未设置密钥时 `is_available() == false`，涉及敏感字段的写入应被拒绝。

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use hmac::Mac;
use rand::Rng;
use sha2::{Digest, Sha256};

pub const ENV_SECRET_KEY: &str = "NEXTAPI_SECRET_KEY";

/// 新密文的版本前缀（v2 = HKDF-SHA256 派生密钥）。
pub const V2_PREFIX: &str = "v2:";

/// HKDF 固定 salt（用途域分离的一部分；非机密，仅需稳定）。
const HKDF_SALT: &[u8] = b"nextapi/field-enc/salt/v2";
/// HKDF info：用途标签，防止同一主密钥在其它场景被复用。
const HKDF_INFO: &[u8] = b"nextapi/field-enc/v2";

type HmacSha256 = hmac::Hmac<Sha256>;

/// HKDF-SHA256（RFC 5869）extract + expand。
///
/// - Extract：`PRK = HMAC-SHA256(salt, ikm)`；
/// - Expand：`T(i) = HMAC-SHA256(PRK, T(i-1) || info || i)`，输出截断到 `out_len`。
fn hkdf_sha256(ikm: &[u8], salt: &[u8], info: &[u8], out_len: usize) -> Vec<u8> {
    // HMAC 对任意长度密钥都成立，new_from_slice 不会失败。
    let mut extract =
        <HmacSha256 as Mac>::new_from_slice(salt).expect("HMAC-SHA256 接受任意长度密钥");
    extract.update(ikm);
    let prk = extract.finalize().into_bytes();

    let mut out: Vec<u8> = Vec::with_capacity(out_len);
    let mut prev: Vec<u8> = Vec::new();
    let mut counter: u8 = 1;
    while out.len() < out_len {
        let mut expand =
            <HmacSha256 as Mac>::new_from_slice(&prk).expect("HMAC-SHA256 接受任意长度密钥");
        expand.update(&prev);
        expand.update(info);
        expand.update(&[counter]);
        prev = expand.finalize().into_bytes().to_vec();
        out.extend_from_slice(&prev);
        counter = counter.wrapping_add(1);
    }
    out.truncate(out_len);
    out
}

/// 字段加密主密钥集合：v2（HKDF 派生）+ legacy（裸 SHA-256，仅解密存量密文）。
#[derive(Clone)]
struct Keys {
    v2: Aes256Gcm,
    legacy: Aes256Gcm,
}

#[derive(Clone)]
pub struct Crypto(Option<Keys>);

fn cipher_from_key(key: &[u8]) -> Aes256Gcm {
    Aes256Gcm::new_from_slice(key).expect("32 字节密钥")
}

impl Crypto {
    pub fn from_env() -> Self {
        match std::env::var(ENV_SECRET_KEY) {
            Ok(s) if !s.is_empty() => Self::from_secret(&s),
            _ => Self(None),
        }
    }

    pub(crate) fn from_secret(secret: &str) -> Self {
        let v2_key = hkdf_sha256(secret.as_bytes(), HKDF_SALT, HKDF_INFO, 32);
        // 旧派生方式：裸 SHA-256(secret)，只用于读存量密文。
        let legacy_key = Sha256::digest(secret.as_bytes());
        Self(Some(Keys {
            v2: cipher_from_key(&v2_key),
            legacy: cipher_from_key(&legacy_key),
        }))
    }

    pub fn is_available(&self) -> bool {
        self.0.is_some()
    }

    /// 加密（始终产出带 `v2:` 前缀的密文）。
    pub fn encrypt(&self, plain: &str) -> anyhow::Result<String> {
        let keys = self
            .0
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("{ENV_SECRET_KEY} 未设置，无法加密敏感字段"))?;
        let mut nonce_bytes = [0u8; 12];
        rand::rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::try_from(&nonce_bytes[..]).expect("12 字节 nonce");
        let ct = keys
            .v2
            .encrypt(&nonce, plain.as_bytes())
            .map_err(|_| anyhow::anyhow!("AES-256-GCM 加密失败"))?;
        let mut buf = Vec::with_capacity(12 + ct.len());
        buf.extend_from_slice(&nonce_bytes);
        buf.extend_from_slice(&ct);
        Ok(format!("{V2_PREFIX}{}", B64.encode(buf)))
    }

    /// 解密：`v2:` 前缀走 HKDF 派生密钥；无前缀视为旧版密文走裸 SHA-256 派生密钥。
    pub fn decrypt(&self, enc: &str) -> anyhow::Result<String> {
        let keys = self
            .0
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("{ENV_SECRET_KEY} 未设置，无法解密敏感字段"))?;
        let (cipher, body) = match enc.strip_prefix(V2_PREFIX) {
            Some(rest) => (&keys.v2, rest),
            // 存量数据兼容：旧版密文无版本前缀（base64 字符集不含 ':'，不会与 v2 冲突）
            None => (&keys.legacy, enc),
        };
        let buf = B64
            .decode(body)
            .map_err(|e| anyhow::anyhow!("密文 base64 解码失败: {e}"))?;
        if buf.len() < 13 {
            anyhow::bail!("密文长度非法");
        }
        let (nonce, ct) = buf.split_at(12);
        let nonce = Nonce::try_from(nonce).expect("12 字节 nonce");
        let pt = cipher
            .decrypt(&nonce, ct)
            .map_err(|_| anyhow::anyhow!("AES-256-GCM 解密失败（密钥错误或密文损坏）"))?;
        Ok(String::from_utf8(pt)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 生成旧版格式密文（裸 SHA-256(secret) 派生 + 无前缀 base64），用于兼容性测试。
    fn legacy_encrypt(secret: &str, plain: &str) -> String {
        let key = Sha256::digest(secret.as_bytes());
        let cipher = cipher_from_key(&key);
        let mut nonce_bytes = [0u8; 12];
        rand::rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::try_from(&nonce_bytes[..]).expect("12 字节 nonce");
        let ct = cipher.encrypt(&nonce, plain.as_bytes()).unwrap();
        let mut buf = Vec::with_capacity(12 + ct.len());
        buf.extend_from_slice(&nonce_bytes);
        buf.extend_from_slice(&ct);
        B64.encode(buf)
    }

    #[test]
    fn roundtrip() {
        let c = Crypto::from_secret("test-secret");
        assert!(c.is_available());
        let enc = c.encrypt("proxy-password-123").unwrap();
        assert_ne!(enc, "proxy-password-123");
        assert_eq!(c.decrypt(&enc).unwrap(), "proxy-password-123");
    }

    #[test]
    fn v2_ciphertext_has_version_prefix() {
        let c = Crypto::from_secret("test-secret");
        let enc = c.encrypt("hello").unwrap();
        assert!(enc.starts_with(V2_PREFIX), "新密文必须带 v2: 前缀");
        // 前缀之后的体可被标准 base64 解码（nonce 12 + ct ≥ 1 + tag 16）
        let raw = B64.decode(enc.strip_prefix(V2_PREFIX).unwrap()).unwrap();
        assert!(raw.len() >= 29);
    }

    #[test]
    fn hkdf_matches_rfc5869_test_vector_case1() {
        // RFC 5869 Test Case 1（SHA-256，L=42）
        let ikm = [0x0bu8; 22];
        let salt: Vec<u8> = (0x00u8..=0x0c).collect();
        let info: Vec<u8> = (0xf0u8..=0xf9).collect();
        let okm = hkdf_sha256(&ikm, &salt, &info, 42);
        assert_eq!(
            okm,
            vec![
                0x3c, 0xb2, 0x5f, 0x25, 0xfa, 0xac, 0xd5, 0x7a, 0x90, 0x43, 0x4f, 0x64, 0xd0, 0x36,
                0x2f, 0x2a, 0x2d, 0x2d, 0x0a, 0x90, 0xcf, 0x1a, 0x5a, 0x4c, 0x5d, 0xb0, 0x2d, 0x56,
                0xec, 0xc4, 0xc5, 0xbf, 0x34, 0x00, 0x72, 0x08, 0xd5, 0xb8, 0x87, 0x18, 0x58, 0x65
            ]
        );
    }

    #[test]
    fn legacy_ciphertext_still_decryptable() {
        // 存量数据：旧版无前缀密文必须仍可解密（同一 secret）
        let secret = "legacy-secret";
        let legacy = legacy_encrypt(secret, "old-proxy-password");
        assert!(!legacy.starts_with(V2_PREFIX));
        let c = Crypto::from_secret(secret);
        assert_eq!(c.decrypt(&legacy).unwrap(), "old-proxy-password");
        // 新密文与旧密文互不干扰（同 secret 下派生密钥不同）
        let new_enc = c.encrypt("old-proxy-password").unwrap();
        assert_ne!(new_enc, legacy);
        assert_eq!(c.decrypt(&new_enc).unwrap(), "old-proxy-password");
    }

    #[test]
    fn wrong_key_fails() {
        let a = Crypto::from_secret("key-a");
        let b = Crypto::from_secret("key-b");
        let enc = a.encrypt("hello").unwrap();
        assert!(b.decrypt(&enc).is_err());
        // 旧格式密文在错误密钥下同样失败
        let legacy = legacy_encrypt("key-a", "hello");
        assert!(b.decrypt(&legacy).is_err());
    }

    #[test]
    fn v2_key_differs_from_legacy_key() {
        // HKDF 派生保证 v2 密钥与裸 SHA-256 不同（否则「换派生方式」形同虚设）
        let secret = "same-secret";
        let v2 = hkdf_sha256(secret.as_bytes(), HKDF_SALT, HKDF_INFO, 32);
        let legacy = Sha256::digest(secret.as_bytes()).to_vec();
        assert_ne!(v2, legacy);
        // 不同用途标签 → 不同密钥（域分离）
        let other = hkdf_sha256(secret.as_bytes(), HKDF_SALT, b"nextapi/other", 32);
        assert_ne!(v2, other);
    }

    #[test]
    fn unavailable() {
        let c = Crypto(None);
        assert!(!c.is_available());
        assert!(c.encrypt("x").is_err());
        assert!(c.decrypt("x").is_err());
    }
}
