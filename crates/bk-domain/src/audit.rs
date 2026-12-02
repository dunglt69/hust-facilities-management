//! Keyed **HMAC-SHA256** Append-Only Audit Chain Generator & Constant-Time Verifier.
//!
//! Guarantees tamper-evidence across `public.audit_log`:
//! - JSONB key-order-invariant canonicalization (`canonicalize_json`).
//! - Key-ID rotation ring (`BTreeMap<String, Vec<u8>>`).
//! - Constant-time verification via `subtle::ConstantTimeEq`.

use std::collections::BTreeMap;

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use thiserror::Error;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

/// Deterministic 32-byte genesis `prev_hash` for `seq = 1`.
pub const GENESIS_PREV_HASH: [u8; 32] = [0_u8; 32];

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AuditError {
    #[error("active audit HMAC key id '{0}' not found in key ring")]
    MissingActiveKey(String),
    #[error("invalid HMAC key")]
    InvalidKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AuditOutcome {
    Success,
    Denied,
    Conflict,
    Error,
}

impl AuditOutcome {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Denied => "denied",
            Self::Conflict => "conflict",
            Self::Error => "error",
        }
    }
}

/// Complete audit row fields used for computing or verifying one HMAC chain link.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditChainRecord {
    pub seq: i64,
    pub occurred_at: OffsetDateTime,
    pub actor_id: Option<Uuid>,
    pub actor_role: String,
    pub action: String,
    pub resource_type: String,
    pub resource_id: Option<Uuid>,
    pub outcome: String,
    pub ip_hash: Option<[u8; 32]>,
    pub payload: serde_json::Value,
    pub prev_hash: [u8; 32],
    pub entry_hash: [u8; 32],
    pub key_id: String,
}

/// Result of verifying the entire HMAC-SHA256 audit chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct AuditVerificationReport {
    pub valid: bool,
    pub checked_count: u64,
    pub head_seq: Option<i64>,
    pub head_hash_hex: Option<String>,
    pub tampered_seq: Option<i64>,
    pub reason: Option<String>,
}

/// Key-ring-backed HMAC-SHA256 audit chain signer and verifier.
#[derive(Clone)]
pub struct AuditChainSigner {
    active_key_id: String,
    key_ring: BTreeMap<String, Vec<u8>>,
}

impl std::fmt::Debug for AuditChainSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuditChainSigner")
            .field("active_key_id", &self.active_key_id)
            .field("key_ids", &self.key_ring.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl AuditChainSigner {
    pub fn new(
        active_key_id: impl Into<String>,
        key_ring: BTreeMap<String, Vec<u8>>,
    ) -> Result<Self, AuditError> {
        let active_key_id = active_key_id.into();
        if !key_ring.contains_key(&active_key_id) {
            return Err(AuditError::MissingActiveKey(active_key_id));
        }
        Ok(Self {
            active_key_id,
            key_ring,
        })
    }

    #[must_use]
    pub fn active_key_id(&self) -> &str {
        &self.active_key_id
    }

    pub fn active_key(&self) -> Result<&[u8], AuditError> {
        self.key_ring
            .get(&self.active_key_id)
            .map(Vec::as_slice)
            .ok_or_else(|| AuditError::MissingActiveKey(self.active_key_id.clone()))
    }

    #[must_use]
    pub fn key_for(&self, key_id: &str) -> Option<&[u8]> {
        self.key_ring.get(key_id).map(Vec::as_slice)
    }

    /// Computes keyed HMAC-SHA256 over the canonical preimage:
    /// `seq|occurred_us|actor_id|actor_role|action|resource_type|resource_id|outcome|ip_hash|canonical_json(payload)|prev_hash`.
    #[allow(clippy::too_many_arguments)]
    pub fn compute_entry_hash(
        key: &[u8],
        seq: i64,
        occurred_at: OffsetDateTime,
        actor_id: Option<Uuid>,
        actor_role: &str,
        action: &str,
        resource_type: &str,
        resource_id: Option<Uuid>,
        outcome: &str,
        ip_hash: Option<&[u8]>,
        payload: &serde_json::Value,
        prev_hash: &[u8],
    ) -> Result<[u8; 32], AuditError> {
        let mut mac = HmacSha256::new_from_slice(key).map_err(|_| AuditError::InvalidKey)?;
        let occurred_us = occurred_at.unix_timestamp_nanos() / 1_000;
        let canonical = canonicalize_json(payload);

        mac.update(&seq.to_be_bytes());
        mac.update(b"|");
        mac.update(&occurred_us.to_be_bytes());
        mac.update(b"|");
        match actor_id {
            Some(uid) => mac.update(uid.as_bytes()),
            None => mac.update(b"none"),
        }
        mac.update(b"|");
        mac.update(actor_role.as_bytes());
        mac.update(b"|");
        mac.update(action.as_bytes());
        mac.update(b"|");
        mac.update(resource_type.as_bytes());
        mac.update(b"|");
        match resource_id {
            Some(rid) => mac.update(rid.as_bytes()),
            None => mac.update(b"none"),
        }
        mac.update(b"|");
        mac.update(outcome.as_bytes());
        mac.update(b"|");
        match ip_hash {
            Some(ip) => mac.update(ip),
            None => mac.update(b"none"),
        }
        mac.update(b"|");
        mac.update(canonical.as_bytes());
        mac.update(b"|");
        mac.update(prev_hash);

        let mut out = [0_u8; 32];
        out.copy_from_slice(&mac.finalize().into_bytes());
        Ok(out)
    }

    /// Signs a new record using the active HMAC key.
    #[allow(clippy::too_many_arguments)]
    pub fn sign_record(
        &self,
        seq: i64,
        occurred_at: OffsetDateTime,
        actor_id: Option<Uuid>,
        actor_role: impl Into<String>,
        action: impl Into<String>,
        resource_type: impl Into<String>,
        resource_id: Option<Uuid>,
        outcome: AuditOutcome,
        ip_hash: Option<[u8; 32]>,
        payload: serde_json::Value,
        prev_hash: [u8; 32],
    ) -> Result<AuditChainRecord, AuditError> {
        let actor_role = actor_role.into();
        let action = action.into();
        let resource_type = resource_type.into();
        let outcome_str = outcome.as_str().to_owned();
        let key = self.active_key()?;
        let entry_hash = Self::compute_entry_hash(
            key,
            seq,
            occurred_at,
            actor_id,
            &actor_role,
            &action,
            &resource_type,
            resource_id,
            &outcome_str,
            ip_hash.as_ref().map(|h| h.as_slice()),
            &payload,
            &prev_hash,
        )?;
        Ok(AuditChainRecord {
            seq,
            occurred_at,
            actor_id,
            actor_role,
            action,
            resource_type,
            resource_id,
            outcome: outcome_str,
            ip_hash,
            payload,
            prev_hash,
            entry_hash,
            key_id: self.active_key_id.clone(),
        })
    }

    /// Verifies an ordered (`seq ASC`) slice of audit chain records in constant time.
    #[must_use]
    pub fn verify_chain(&self, records: &[AuditChainRecord]) -> AuditVerificationReport {
        if records.is_empty() {
            return AuditVerificationReport {
                valid: true,
                checked_count: 0,
                head_seq: None,
                head_hash_hex: None,
                tampered_seq: None,
                reason: None,
            };
        }

        let mut expected_prev = GENESIS_PREV_HASH;
        let mut expected_seq = records[0].seq;
        let mut head_seq = None;
        let mut head_hash = None;

        for (idx, rec) in records.iter().enumerate() {
            if idx > 0 && rec.seq != expected_seq {
                return AuditVerificationReport {
                    valid: false,
                    checked_count: idx as u64,
                    head_seq,
                    head_hash_hex: head_hash.map(hex::encode),
                    tampered_seq: Some(rec.seq),
                    reason: Some(format!(
                        "non-contiguous sequence number: expected {expected_seq}, found {}",
                        rec.seq
                    )),
                };
            }

            if idx == 0 {
                // Allow genesis row starting at GENESIS_PREV_HASH (or verify prev_hash continuity from idx>=1)
                if rec.seq == 1 && !bool::from(rec.prev_hash.ct_eq(&GENESIS_PREV_HASH)) {
                    return AuditVerificationReport {
                        valid: false,
                        checked_count: 0,
                        head_seq: None,
                        head_hash_hex: None,
                        tampered_seq: Some(rec.seq),
                        reason: Some(
                            "genesis record prev_hash does not match zero seed".to_owned(),
                        ),
                    };
                }
            } else if !bool::from(rec.prev_hash.ct_eq(&expected_prev)) {
                return AuditVerificationReport {
                    valid: false,
                    checked_count: idx as u64,
                    head_seq,
                    head_hash_hex: head_hash.map(hex::encode),
                    tampered_seq: Some(rec.seq),
                    reason: Some(format!("broken hash-chain prev_hash at seq={}", rec.seq)),
                };
            }

            let Some(key) = self.key_for(&rec.key_id) else {
                return AuditVerificationReport {
                    valid: false,
                    checked_count: idx as u64,
                    head_seq,
                    head_hash_hex: head_hash.map(hex::encode),
                    tampered_seq: Some(rec.seq),
                    reason: Some(format!(
                        "unknown audit key_id '{}' at seq={}",
                        rec.key_id, rec.seq
                    )),
                };
            };

            let computed = match Self::compute_entry_hash(
                key,
                rec.seq,
                rec.occurred_at,
                rec.actor_id,
                &rec.actor_role,
                &rec.action,
                &rec.resource_type,
                rec.resource_id,
                &rec.outcome,
                rec.ip_hash.as_ref().map(|h| h.as_slice()),
                &rec.payload,
                &rec.prev_hash,
            ) {
                Ok(h) => h,
                Err(e) => {
                    return AuditVerificationReport {
                        valid: false,
                        checked_count: idx as u64,
                        head_seq,
                        head_hash_hex: head_hash.map(hex::encode),
                        tampered_seq: Some(rec.seq),
                        reason: Some(e.to_string()),
                    };
                }
            };

            if !bool::from(computed.ct_eq(&rec.entry_hash)) {
                return AuditVerificationReport {
                    valid: false,
                    checked_count: idx as u64,
                    head_seq,
                    head_hash_hex: head_hash.map(hex::encode),
                    tampered_seq: Some(rec.seq),
                    reason: Some(format!("HMAC-SHA256 mismatch at seq={}", rec.seq)),
                };
            }

            expected_prev = rec.entry_hash;
            expected_seq = rec.seq + 1;
            head_seq = Some(rec.seq);
            head_hash = Some(rec.entry_hash);
        }

        AuditVerificationReport {
            valid: true,
            checked_count: records.len() as u64,
            head_seq,
            head_hash_hex: head_hash.map(hex::encode),
            tampered_seq: None,
            reason: None,
        }
    }
}

/// Deterministic JSON canonicalization sorting all object keys lexicographically so
/// PostgreSQL `JSONB` key reordering never breaks HMAC verification.
#[must_use]
pub fn canonicalize_json(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "null".to_owned(),
        serde_json::Value::Bool(b) => {
            if *b {
                "true".to_owned()
            } else {
                "false".to_owned()
            }
        }
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => serde_json::to_string(s).unwrap_or_default(),
        serde_json::Value::Array(arr) => {
            let items: Vec<String> = arr.iter().map(canonicalize_json).collect();
            format!("[{}]", items.join(","))
        }
        serde_json::Value::Object(map) => {
            let mut sorted: BTreeMap<&String, &serde_json::Value> = BTreeMap::new();
            for (k, v) in map {
                sorted.insert(k, v);
            }
            let pairs: Vec<String> = sorted
                .into_iter()
                .map(|(k, v)| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap_or_default(),
                        canonicalize_json(v)
                    )
                })
                .collect();
            format!("{{{}}}", pairs.join(","))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn signer() -> AuditChainSigner {
        let mut ring = BTreeMap::new();
        ring.insert(
            "audit-v1".to_owned(),
            b"bkspace-test-hmac-key-v1-32bytes".to_vec(),
        );
        AuditChainSigner::new("audit-v1", ring).expect("signer ok")
    }

    #[test]
    fn valid_multi_entry_chain_passes_and_json_key_order_is_invariant() {
        let s = signer();
        let t1 = OffsetDateTime::from_unix_timestamp(1_790_000_000).unwrap();
        let t2 = OffsetDateTime::from_unix_timestamp(1_790_000_060).unwrap();

        let r1 = s
            .sign_record(
                1,
                t1,
                Some(Uuid::new_v4()),
                "academic_affairs",
                "booking.approved",
                "booking_request",
                Some(Uuid::new_v4()),
                AuditOutcome::Success,
                None,
                json!({"b": 2, "a": "D5-201"}),
                GENESIS_PREV_HASH,
            )
            .unwrap();
        let mut r2 = s
            .sign_record(
                2,
                t2,
                Some(Uuid::new_v4()),
                "lab_manager",
                "lab.pin_rotated",
                "lab",
                Some(Uuid::new_v4()),
                AuditOutcome::Success,
                Some([7_u8; 32]),
                json!({"reason": "roster_revoked", "lab": "B1-405"}),
                r1.entry_hash,
            )
            .unwrap();

        // Simulate PostgreSQL JSONB reordering keys
        r2.payload = json!({"lab": "B1-405", "reason": "roster_revoked"});

        let report = s.verify_chain(&[r1, r2]);
        assert!(report.valid);
        assert_eq!(report.checked_count, 2);
        assert_eq!(report.head_seq, Some(2));
        assert!(report.tampered_seq.is_none());
    }

    #[test]
    fn tampered_payload_or_broken_link_is_detected() {
        let s = signer();
        let t = OffsetDateTime::from_unix_timestamp(1_790_000_000).unwrap();
        let r1 = s
            .sign_record(
                1,
                t,
                None,
                "system_worker",
                "system.genesis",
                "system",
                None,
                AuditOutcome::Success,
                None,
                json!({"ok": true}),
                GENESIS_PREV_HASH,
            )
            .unwrap();
        let mut r2 = s
            .sign_record(
                2,
                t,
                None,
                "lab_manager",
                "lab.pin_revealed",
                "lab",
                None,
                AuditOutcome::Success,
                None,
                json!({"lab": "B1-405"}),
                r1.entry_hash,
            )
            .unwrap();

        // Tamper payload on seq 2
        r2.payload = json!({"lab": "C7-E403"});
        let report = s.verify_chain(&[r1, r2]);
        assert!(!report.valid);
        assert_eq!(report.tampered_seq, Some(2));
    }
}
