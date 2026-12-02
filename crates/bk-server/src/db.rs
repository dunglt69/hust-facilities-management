use std::collections::BTreeSet;
use std::time::Duration;

use bk_domain::audit::{AuditChainSigner, AuditOutcome, GENESIS_PREV_HASH};
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::ApiError;

#[derive(Debug, Clone)]
pub struct RlsContext {
    pub user_id: String,
    pub user_role: String,
}

impl RlsContext {
    #[must_use]
    pub fn user(user_id: Uuid, primary_role: &str) -> Self {
        Self {
            user_id: user_id.to_string(),
            user_role: primary_role.to_owned(),
        }
    }

    #[must_use]
    pub fn auth_system() -> Self {
        Self {
            user_id: String::new(),
            user_role: "auth_system".to_owned(),
        }
    }

    #[must_use]
    pub fn system_worker() -> Self {
        Self {
            user_id: String::new(),
            user_role: "system_worker".to_owned(),
        }
    }

    #[must_use]
    pub fn anonymous() -> Self {
        Self {
            user_id: String::new(),
            user_role: String::new(),
        }
    }
}

pub async fn connect_pool(database_url: &str, max_connections: u32) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(max_connections)
        .min_connections(2.min(max_connections))
        .acquire_timeout(Duration::from_secs(10))
        .idle_timeout(Duration::from_secs(300))
        .test_before_acquire(true)
        .connect(database_url)
        .await
}

/// Verifies that the PostgreSQL connection uses a non-superuser `NOBYPASSRLS` role
/// (`bkspace_app`) so `FORCE ROW LEVEL SECURITY` actually enforces every query.
pub async fn verify_rls_role(pool: &PgPool) -> anyhow::Result<()> {
    let row: (String, bool, bool) = sqlx::query_as(
        "SELECT current_user::text, r.rolsuper, r.rolbypassrls \
         FROM pg_roles r WHERE r.rolname = current_user",
    )
    .fetch_one(pool)
    .await?;

    if row.1 || row.2 {
        anyhow::bail!(
            "Runtime database role '{}' must be NOSUPERUSER and NOBYPASSRLS for PostgreSQL FORCE RLS",
            row.0
        );
    }
    tracing::info!(db_role = %row.0, "Verified PostgreSQL NOBYPASSRLS role");
    Ok(())
}

/// Begins a transaction and sets transaction-local (`is_local = true`) PostgreSQL
/// session variables `app.user_id` and `app.user_role` so connection pooling never
/// leaks user context across requests.
pub async fn begin_rls_tx<'a>(
    pool: &'a PgPool,
    ctx: &RlsContext,
) -> Result<Transaction<'a, Postgres>, ApiError> {
    let mut tx = pool.begin().await?;
    set_rls_context(&mut tx, ctx).await?;
    Ok(tx)
}

pub async fn set_rls_context(
    tx: &mut Transaction<'_, Postgres>,
    ctx: &RlsContext,
) -> Result<(), ApiError> {
    sqlx::query(
        "SELECT set_config('app.user_id', $1, true), set_config('app.user_role', $2, true)",
    )
    .bind(&ctx.user_id)
    .bind(&ctx.user_role)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Acquires PostgreSQL transaction-scoped advisory locks `pg_advisory_xact_lock(1, lock_key)`
/// in strictly ascending `lock_key` order before mutating `room_allocations`.
pub async fn acquire_room_advisory_locks(
    tx: &mut Transaction<'_, Postgres>,
    room_ids: &[Uuid],
) -> Result<Vec<i64>, ApiError> {
    if room_ids.is_empty() {
        return Ok(Vec::new());
    }
    let unique_ids: Vec<Uuid> = room_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let lock_keys: Vec<i64> = sqlx::query_scalar(
        "SELECT lock_key FROM public.rooms WHERE id = ANY($1) ORDER BY lock_key ASC",
    )
    .bind(&unique_ids)
    .fetch_all(&mut **tx)
    .await?;

    if lock_keys.len() != unique_ids.len() {
        return Err(ApiError::not_found("Không tìm thấy phòng học mục tiêu"));
    }

    for &lk in &lock_keys {
        let lk_i32 = i32::try_from(lk)
            .map_err(|_| ApiError::internal("Room lock_key exceeded 32-bit advisory lock range"))?;
        sqlx::query("SELECT pg_advisory_xact_lock(1, $1)")
            .bind(lk_i32)
            .execute(&mut **tx)
            .await?;
    }

    Ok(lock_keys)
}

/// Acquires the lab advisory lock `pg_advisory_xact_lock(3, lab.lock_key)` before
/// rotating encrypted lab door credentials.
pub async fn acquire_lab_advisory_lock(
    tx: &mut Transaction<'_, Postgres>,
    lab_id: Uuid,
) -> Result<(), ApiError> {
    let lk: Option<i64> = sqlx::query_scalar("SELECT lock_key FROM public.labs WHERE id = $1")
        .bind(lab_id)
        .fetch_optional(&mut **tx)
        .await?;
    let lk = lk.ok_or_else(|| ApiError::not_found("Không tìm thấy phòng Lab"))?;
    let lk_i32 = i32::try_from(lk)
        .map_err(|_| ApiError::internal("Lab lock_key exceeded 32-bit advisory lock range"))?;
    sqlx::query("SELECT pg_advisory_xact_lock(3, $1)")
        .bind(lk_i32)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Acquires the global audit tail advisory lock (`pg_advisory_xact_lock(2, 0)`),
/// temporarily elevates to `system_worker` strictly for inserting into `public.audit_log`,
/// computes the HMAC-SHA256 chain link via `bk_domain::audit::AuditChainSigner`,
/// inserts the row, and immediately restores `restore_ctx`.
#[allow(clippy::too_many_arguments)]
pub async fn append_audit_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    signer: &AuditChainSigner,
    restore_ctx: &RlsContext,
    actor_id: Option<Uuid>,
    actor_role: &str,
    action: &str,
    resource_type: &str,
    resource_id: Option<Uuid>,
    outcome: AuditOutcome,
    ip_hash: Option<[u8; 32]>,
    payload: Value,
) -> Result<i64, ApiError> {
    // 1. Serialize audit chain head writes
    sqlx::query("SELECT pg_advisory_xact_lock(2, 0)")
        .execute(&mut **tx)
        .await?;

    // 2. Narrow elevation solely for audit_log SELECT/INSERT under RLS
    set_rls_context(tx, &RlsContext::system_worker()).await?;

    let prev: Option<(i64, Vec<u8>)> =
        sqlx::query_as("SELECT seq, entry_hash FROM public.audit_log ORDER BY seq DESC LIMIT 1")
            .fetch_optional(&mut **tx)
            .await?;

    let (next_seq, prev_hash): (i64, [u8; 32]) = match prev {
        Some((last_seq, bytes)) => {
            let h: [u8; 32] = bytes
                .try_into()
                .map_err(|_| ApiError::internal("Corrupt audit prev_hash length"))?;
            (last_seq + 1, h)
        }
        None => (1, GENESIS_PREV_HASH),
    };

    // Truncate occurred_at to microsecond precision to match PostgreSQL TIMESTAMPTZ storage exactly!
    let now = OffsetDateTime::now_utc();
    let now_us = (now.unix_timestamp_nanos() / 1_000) * 1_000;
    let occurred_at = OffsetDateTime::from_unix_timestamp_nanos(now_us)
        .map_err(|_| ApiError::internal("Failed to construct microsecond timestamp"))?;

    let rec = signer
        .sign_record(
            next_seq,
            occurred_at,
            actor_id,
            actor_role,
            action,
            resource_type,
            resource_id,
            outcome,
            ip_hash,
            payload,
            prev_hash,
        )
        .map_err(|e| ApiError::internal(format!("Audit signing error: {e}")))?;

    sqlx::query(
        "INSERT INTO public.audit_log \
         (seq, occurred_at, actor_id, actor_role, action, resource_type, resource_id, \
          outcome, ip_hash, payload, prev_hash, entry_hash, key_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8::public.audit_outcome, $9, $10, $11, $12, $13)",
    )
    .bind(rec.seq)
    .bind(rec.occurred_at)
    .bind(rec.actor_id)
    .bind(&rec.actor_role)
    .bind(&rec.action)
    .bind(&rec.resource_type)
    .bind(rec.resource_id)
    .bind(&rec.outcome)
    .bind(rec.ip_hash.map(|h| h.to_vec()))
    .bind(&rec.payload)
    .bind(rec.prev_hash.to_vec())
    .bind(rec.entry_hash.to_vec())
    .bind(&rec.key_id)
    .execute(&mut **tx)
    .await?;

    // 3. Immediately restore caller RLS context
    set_rls_context(tx, restore_ctx).await?;

    Ok(rec.seq)
}
