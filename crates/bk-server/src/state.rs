use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use bk_domain::audit::AuditChainSigner;
use bk_domain::vault::LabVaultCipher;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::BoundedArgon2Hasher;
use crate::config::AppConfig;
use crate::gcra::GcraRateLimiter;
use crate::realtime::EventBus;

const MAX_SSE_PER_USER: usize = 8;

#[derive(Clone, Default)]
pub struct SseConnectionTracker {
    counts: Arc<Mutex<HashMap<Uuid, usize>>>,
}

pub struct SseConnectionGuard {
    user_id: Uuid,
    counts: Arc<Mutex<HashMap<Uuid, usize>>>,
}

impl Drop for SseConnectionGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.counts.lock()
            && let Some(c) = guard.get_mut(&self.user_id)
        {
            if *c <= 1 {
                guard.remove(&self.user_id);
            } else {
                *c -= 1;
            }
        }
    }
}

impl SseConnectionTracker {
    pub fn try_acquire(&self, user_id: Uuid) -> Option<SseConnectionGuard> {
        let mut guard = self.counts.lock().ok()?;
        let entry = guard.entry(user_id).or_insert(0);
        if *entry >= MAX_SSE_PER_USER {
            return None;
        }
        *entry += 1;
        Some(SseConnectionGuard {
            user_id,
            counts: self.counts.clone(),
        })
    }
}

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<AppConfig>,
    pub vault_cipher: Arc<LabVaultCipher>,
    pub audit_signer: Arc<AuditChainSigner>,
    pub hasher: BoundedArgon2Hasher,
    pub event_bus: EventBus,
    pub sse_tracker: SseConnectionTracker,
    /// GCRA rate limiter for `POST /api/v1/labs/{id}/credentials/reveal`: 3 reveals / 15 min per `(user, lab)`.
    pub lab_reveal_limiter: GcraRateLimiter,
    /// Per-peer login budget, shared across submitted email addresses.
    pub login_peer_limiter: GcraRateLimiter,
    /// GCRA rate limiter for `POST /api/v1/auth/login`: 10 attempts / min per IP/email.
    pub login_limiter: GcraRateLimiter,
    /// Cached base HUST campus GeoJSON (`data/hust_campus_map.geojson`).
    pub base_campus_geojson: Arc<Option<Value>>,
}

impl AppState {
    pub fn new(
        pool: PgPool,
        config: AppConfig,
        vault_cipher: LabVaultCipher,
        audit_signer: AuditChainSigner,
        hasher: BoundedArgon2Hasher,
        event_bus: EventBus,
        base_campus_geojson: Option<Value>,
    ) -> Self {
        // 3 reveals / 15 min => 900_000 ms / 3 = 300_000 ms emission interval, burst 3
        let lab_reveal_limiter = GcraRateLimiter::new(300_000, 3, 16_384);
        // 10 login attempts / min => 6_000 ms emission interval, burst 10
        let login_limiter = GcraRateLimiter::new(6_000, 10, 16_384);

        Self {
            pool,
            config: Arc::new(config),
            vault_cipher: Arc::new(vault_cipher),
            audit_signer: Arc::new(audit_signer),
            hasher,
            event_bus,
            sse_tracker: SseConnectionTracker::default(),
            lab_reveal_limiter,
            login_peer_limiter: GcraRateLimiter::new(500, 60, 16_384),
            login_limiter,
            base_campus_geojson: Arc::new(base_campus_geojson),
        }
    }
}
