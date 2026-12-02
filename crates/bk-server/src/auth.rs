use std::sync::Arc;
use std::time::Duration;

use argon2::password_hash::phc::PasswordHash;
use argon2::{Algorithm, Argon2, Params, PasswordHasher as _, PasswordVerifier as _, Version};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::error::ApiError;

type HmacSha256 = Hmac<Sha256>;

/// Valid precomputed Argon2id PHC hash (`m=19456, t=2, p=1`) used strictly for
/// constant-time dummy verification when a login email does not exist.
const DUMMY_PHC_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHRzYWx0c2FsdA$2b6sA4v9K2g7m4qL0hP2R8jK3nF5xV1cW9eB7tY4uIo";

const ARGON2_ACQUIRE_TIMEOUT_MS: u64 = 500;

pub fn random_bytes<const N: usize>() -> Result<[u8; N], ApiError> {
    let mut buf = [0_u8; N];
    getrandom::fill(&mut buf).map_err(|e| ApiError::internal(format!("CSPRNG error: {e}")))?;
    Ok(buf)
}

#[must_use]
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let out = hasher.finalize();
    let mut arr = [0_u8; 32];
    arr.copy_from_slice(&out);
    arr
}

#[must_use]
pub fn hash_identifier(value: &str) -> [u8; 32] {
    sha256_bytes(value.as_bytes())
}

#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

#[derive(Debug, Clone)]
pub struct BoundedArgon2Hasher {
    memory_kib: u32,
    time_cost: u32,
    parallelism: u32,
    semaphore: Arc<Semaphore>,
}

impl BoundedArgon2Hasher {
    pub fn new(
        memory_kib: u32,
        time_cost: u32,
        parallelism: u32,
        max_concurrent: usize,
    ) -> anyhow::Result<Self> {
        let _ = Params::new(memory_kib, time_cost, parallelism, None)
            .map_err(|e| anyhow::anyhow!("Invalid Argon2id params: {e}"))?;
        Ok(Self {
            memory_kib,
            time_cost,
            parallelism,
            semaphore: Arc::new(Semaphore::new(max_concurrent.max(2))),
        })
    }

    pub async fn hash_password(&self, plaintext: &str) -> Result<String, ApiError> {
        let permit = tokio::time::timeout(
            Duration::from_millis(ARGON2_ACQUIRE_TIMEOUT_MS),
            self.semaphore.clone().acquire_owned(),
        )
        .await
        .map_err(|_| ApiError::rate_limited("Hệ thống xác thực đang bận, vui lòng thử lại", 2))?
        .map_err(|_| ApiError::internal("Argon2 semaphore closed"))?;

        let secret = plaintext.as_bytes().to_vec();
        let m = self.memory_kib;
        let t = self.time_cost;
        let p = self.parallelism;

        tokio::task::spawn_blocking(move || {
            let _guard = permit;
            let params = Params::new(m, t, p, None)
                .map_err(|e| ApiError::internal(format!("Argon2 params error: {e}")))?;
            let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
            argon2
                .hash_password(&secret)
                .map(|h| h.to_string())
                .map_err(|e| ApiError::internal(format!("Argon2 hash failure: {e}")))
        })
        .await
        .map_err(|e| ApiError::internal(format!("Argon2 task failed: {e}")))?
    }

    pub async fn verify_password(
        &self,
        plaintext: &str,
        stored_phc: Option<&str>,
    ) -> Result<bool, ApiError> {
        let permit = tokio::time::timeout(
            Duration::from_millis(ARGON2_ACQUIRE_TIMEOUT_MS),
            self.semaphore.clone().acquire_owned(),
        )
        .await
        .map_err(|_| ApiError::rate_limited("Hệ thống xác thực đang bận, vui lòng thử lại", 2))?
        .map_err(|_| ApiError::internal("Argon2 semaphore closed"))?;

        let secret = plaintext.as_bytes().to_vec();
        let is_real = stored_phc.is_some();
        let phc_owned = stored_phc.unwrap_or(DUMMY_PHC_HASH).to_owned();
        let m = self.memory_kib;
        let t = self.time_cost;
        let p = self.parallelism;

        tokio::task::spawn_blocking(move || {
            let _guard = permit;
            let params = Params::new(m, t, p, None)
                .map_err(|e| ApiError::internal(format!("Argon2 params error: {e}")))?;
            let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
            let verified = match PasswordHash::new(&phc_owned) {
                Ok(parsed) => argon2.verify_password(&secret, &parsed).is_ok(),
                Err(_) => false,
            };
            Ok::<bool, ApiError>(is_real && verified)
        })
        .await
        .map_err(|e| ApiError::internal(format!("Argon2 task failed: {e}")))?
    }
}

/// Generates a 256-bit opaque session token (base64url), its SHA-256 digest
/// for PostgreSQL storage, and a 64-char hex per-session CSRF secret.
pub fn generate_session_material() -> Result<(String, [u8; 32], String), ApiError> {
    let raw_token = random_bytes::<32>()?;
    let token_encoded = URL_SAFE_NO_PAD.encode(raw_token);
    let token_sha256 = sha256_bytes(token_encoded.as_bytes());
    let csrf_raw = random_bytes::<32>()?;
    let csrf_secret = hex::encode(csrf_raw);
    Ok((token_encoded, token_sha256, csrf_secret))
}

#[must_use]
pub fn hash_session_token(raw_token: &str) -> [u8; 32] {
    sha256_bytes(raw_token.as_bytes())
}

pub fn derive_csrf_token(
    global_csrf_secret: &[u8],
    session_csrf_secret: &str,
    session_id: Uuid,
) -> Result<String, ApiError> {
    let mut mac = HmacSha256::new_from_slice(global_csrf_secret)
        .map_err(|_| ApiError::internal("Invalid global CSRF HMAC key"))?;
    mac.update(b"bkspace-csrf-v1:");
    mac.update(session_id.as_bytes());
    mac.update(session_csrf_secret.as_bytes());
    Ok(hex::encode(mac.finalize().into_bytes()))
}

pub fn verify_csrf_token(
    global_csrf_secret: &[u8],
    session_csrf_secret: &str,
    session_id: Uuid,
    provided_token: &str,
) -> Result<bool, ApiError> {
    let expected = derive_csrf_token(global_csrf_secret, session_csrf_secret, session_id)?;
    Ok(constant_time_eq(
        expected.as_bytes(),
        provided_token.trim().as_bytes(),
    ))
}

#[must_use]
pub fn build_session_cookie(raw_token: &str, is_https: bool, max_age_secs: i64) -> String {
    if is_https {
        format!(
            "bkspace_sid={raw_token}; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age={max_age_secs}"
        )
    } else {
        format!(
            "bkspace_sid={raw_token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={max_age_secs}"
        )
    }
}

#[must_use]
pub fn build_clear_session_cookie(is_https: bool) -> String {
    if is_https {
        "bkspace_sid=; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=0".to_owned()
    } else {
        "bkspace_sid=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0".to_owned()
    }
}

#[must_use]
pub fn extract_session_cookie(cookie_header: &str) -> Option<String> {
    for part in cookie_header.split(';') {
        let trimmed = part.trim();
        if let Some((name, val)) = trimmed.split_once('=')
            && name.trim() == "bkspace_sid"
        {
            let clean = val.trim();
            if !clean.is_empty() {
                return Some(clean.to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn argon2id_roundtrip_and_dummy_rejection() {
        let hasher = BoundedArgon2Hasher::new(19_456, 2, 1, 2).expect("valid params");
        let hash = hasher.hash_password("BKSpace@2026").await.expect("hash ok");
        assert!(hash.starts_with("$argon2id$"));
        assert!(
            hasher
                .verify_password("BKSpace@2026", Some(&hash))
                .await
                .expect("verify ok")
        );
        assert!(
            !hasher
                .verify_password("wrong_password", Some(&hash))
                .await
                .expect("verify wrong")
        );
        assert!(
            !hasher
                .verify_password("BKSpace@2026", None)
                .await
                .expect("dummy verify")
        );
    }

    #[test]
    fn csrf_token_and_session_cookie_extraction() {
        let sid = Uuid::new_v4();
        let tok = derive_csrf_token(b"global-secret", "sess-secret", sid).expect("csrf");
        assert!(verify_csrf_token(b"global-secret", "sess-secret", sid, &tok).expect("verify"));
        assert!(
            !verify_csrf_token(b"global-secret", "sess-secret", sid, "bad-token").expect("verify")
        );
        assert_eq!(
            extract_session_cookie("theme=dark; bkspace_sid=abc123; other=1"),
            Some("abc123".to_owned())
        );
        assert_eq!(extract_session_cookie("theme=dark"), None);
        assert!(PasswordHash::new(DUMMY_PHC_HASH).is_ok());
        assert!(build_session_cookie("tok", false, 3600).contains("SameSite=Strict"));
        assert!(build_session_cookie("tok", true, 3600).contains("Secure; SameSite=Strict"));
        assert!(build_clear_session_cookie(false).contains("SameSite=Strict; Path=/; Max-Age=0"));
    }
}
