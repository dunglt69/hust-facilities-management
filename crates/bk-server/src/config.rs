use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;

use anyhow::{Context, Result};
use bk_domain::audit::AuditChainSigner;
use bk_domain::vault::LabVaultCipher;
use zeroize::Zeroizing;

/// Default development-only 32-byte KEK (64 hex chars).
/// Overridden in production via `LAB_VAULT_KEK_RING`.
const DEFAULT_DEV_KEK_ID: &str = "kek-2026-q1";
const DEFAULT_DEV_KEK_HEX: &str =
    "626b73706163652d687573742d6c61622d7661756c742d6b656b2d3230323621";

/// Default development-only audit HMAC key.
const DEFAULT_DEV_AUDIT_KEY_ID: &str = "audit-v1";
const DEFAULT_DEV_AUDIT_KEY_HEX: &str =
    "626b73706163652d687573742d61756469742d686d61632d6b65792d32303236";

/// Default development-only CSRF secret.
const DEFAULT_DEV_CSRF_SECRET: &str = "bkspace-hust-dev-csrf-secret-key-2026-do-not-use-in-prod";

/// Default development-only PIN dedup HMAC key.
const DEFAULT_DEV_DEDUP_KEY: &str = "bkspace-hust-dev-pin-dedup-hmac-key-2026";

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub database_url: String,
    pub bind_addr: String,
    pub is_production: bool,
    pub is_https: bool,
    pub web_dist_dir: PathBuf,
    pub data_dir: PathBuf,
    pub session_ttl_secs: i64,
    pub max_db_connections: u32,
    pub csrf_secret: Zeroizing<Vec<u8>>,
    pub pin_dedup_key: Zeroizing<Vec<u8>>,
    pub allowed_origins: Vec<String>,
}

impl AppConfig {
    pub fn from_env() -> Result<Self> {
        let database_url = env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgres://bkspace_app:bkspace_local_dev@127.0.0.1:5440/bkspace_dev".to_owned()
        });
        let bind_addr = env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".to_owned());
        let app_env = env::var("BKSPACE_ENV")
            .unwrap_or_else(|_| "development".to_owned())
            .to_ascii_lowercase();
        let is_production = app_env == "production" || app_env == "prod";
        let is_https = parse_bool_env("BKSPACE_HTTPS", is_production);

        let web_dist_dir = env::var("BKSPACE_WEB_DIST")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("web/dist"));
        let data_dir = env::var("BKSPACE_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("data"));

        let session_ttl_secs = env::var("BKSPACE_SESSION_TTL_SECS")
            .ok()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(12 * 3600)
            .clamp(900, 7 * 86_400);

        let max_db_connections = env::var("BKSPACE_DB_MAX_CONNS")
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(24)
            .clamp(4, 100);

        let csrf_secret_str =
            env::var("BKSPACE_CSRF_SECRET").unwrap_or_else(|_| DEFAULT_DEV_CSRF_SECRET.to_owned());
        if is_production && csrf_secret_str == DEFAULT_DEV_CSRF_SECRET {
            anyhow::bail!("BKSPACE_CSRF_SECRET must be explicitly configured in production");
        }

        let pin_dedup_str =
            env::var("BKSPACE_PIN_DEDUP_KEY").unwrap_or_else(|_| DEFAULT_DEV_DEDUP_KEY.to_owned());

        let scheme = if is_https { "https" } else { "http" };
        let mut allowed_origins = vec![
            format!("{scheme}://{bind_addr}"),
            format!("{scheme}://{}", bind_addr.replace("127.0.0.1", "localhost")),
        ];
        if !is_production {
            allowed_origins.push("http://127.0.0.1:5173".to_owned());
            allowed_origins.push("http://localhost:5173".to_owned());
            allowed_origins.push("http://127.0.0.1:4173".to_owned());
            allowed_origins.push("http://localhost:4173".to_owned());
            allowed_origins.push("http://127.0.0.1:8080".to_owned());
            allowed_origins.push("http://localhost:8080".to_owned());
        }
        if let Ok(extra) = env::var("BKSPACE_ALLOWED_ORIGINS") {
            for item in extra.split(',') {
                let norm = item.trim().trim_end_matches('/').to_ascii_lowercase();
                if !norm.is_empty() && !allowed_origins.contains(&norm) {
                    allowed_origins.push(norm);
                }
            }
        }

        Ok(Self {
            database_url,
            bind_addr,
            is_production,
            is_https,
            web_dist_dir,
            data_dir,
            session_ttl_secs,
            max_db_connections,
            csrf_secret: Zeroizing::new(csrf_secret_str.into_bytes()),
            pin_dedup_key: Zeroizing::new(pin_dedup_str.into_bytes()),
            allowed_origins,
        })
    }

    pub fn build_vault_cipher(&self) -> Result<LabVaultCipher> {
        let active_kek_id =
            env::var("LAB_VAULT_ACTIVE_KEK_ID").unwrap_or_else(|_| DEFAULT_DEV_KEK_ID.to_owned());
        let ring_raw = env::var("LAB_VAULT_KEK_RING")
            .unwrap_or_else(|_| format!("{DEFAULT_DEV_KEK_ID}:{DEFAULT_DEV_KEK_HEX}"));

        if self.is_production && ring_raw.contains(DEFAULT_DEV_KEK_HEX) {
            anyhow::bail!("LAB_VAULT_KEK_RING must not use the default dev key in production");
        }

        let mut entries = Vec::new();
        for pair in ring_raw.split(',') {
            let trimmed = pair.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (kid, hex_val) = trimmed
                .split_once(':')
                .with_context(|| format!("Invalid LAB_VAULT_KEK_RING entry '{trimmed}'"))?;
            entries.push((kid.trim().to_owned(), hex_val.trim().to_owned()));
        }

        LabVaultCipher::from_hex_ring(active_kek_id, entries)
            .context("Failed to initialize 2-layer AES-256-GCM LabVaultCipher")
    }

    pub fn build_audit_signer(&self) -> Result<AuditChainSigner> {
        let active_key_id =
            env::var("AUDIT_ACTIVE_KEY_ID").unwrap_or_else(|_| DEFAULT_DEV_AUDIT_KEY_ID.to_owned());
        let ring_raw = env::var("AUDIT_HMAC_KEY_RING")
            .unwrap_or_else(|_| format!("{DEFAULT_DEV_AUDIT_KEY_ID}:{DEFAULT_DEV_AUDIT_KEY_HEX}"));

        if self.is_production && ring_raw.contains(DEFAULT_DEV_AUDIT_KEY_HEX) {
            anyhow::bail!("AUDIT_HMAC_KEY_RING must not use the default dev key in production");
        }

        let mut ring = BTreeMap::new();
        for pair in ring_raw.split(',') {
            let trimmed = pair.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (kid, raw_val) = trimmed
                .split_once(':')
                .with_context(|| format!("Invalid AUDIT_HMAC_KEY_RING entry '{trimmed}'"))?;
            let key_bytes =
                hex::decode(raw_val.trim()).unwrap_or_else(|_| raw_val.trim().as_bytes().to_vec());
            ring.insert(kid.trim().to_owned(), key_bytes);
        }

        AuditChainSigner::new(active_key_id, ring)
            .context("Failed to initialize HMAC-SHA256 AuditChainSigner")
    }

    #[must_use]
    pub fn is_origin_allowed(&self, origin: &str) -> bool {
        let norm = origin.trim().trim_end_matches('/').to_ascii_lowercase();
        self.allowed_origins
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(&norm))
    }
}

fn parse_bool_env(name: &str, default: bool) -> bool {
    match env::var(name) {
        Ok(v) => matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        Err(_) => default,
    }
}
