use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, PRAGMA};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bk_domain::audit::AuditOutcome;
use bk_domain::policy::{HustRole, PolicyEngine};
use bk_domain::vault::{
    AES_GCM_NONCE_LEN, EncryptedPinEnvelope, compute_pin_dedup_hmac, generate_numeric_pin,
    generate_watermark_nonce,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::auth::random_bytes;
use crate::db::{
    RlsContext, acquire_lab_advisory_lock, append_audit_in_tx, begin_rls_tx, set_rls_context,
};
use crate::error::ApiError;
use crate::handlers::{ICT_OFFSET, format_rfc3339, parse_rfc3339};
use crate::middleware::AuthenticatedUser;
use crate::state::AppState;

fn reject_security_guard_from_labs(auth: &AuthenticatedUser) -> Result<(), ApiError> {
    if auth.actor.has_role(HustRole::SecurityGuard) && !auth.actor.has_role(HustRole::LabManager) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Tổ Bảo vệ chỉ xem lịch mở cửa tổng hợp và không có quyền truy cập hệ thống phòng thí nghiệm.",
        ));
    }
    Ok(())
}

async fn lookup_lab_unit_id(state: &AppState, lab_id: Uuid) -> Result<Uuid, ApiError> {
    sqlx::query_scalar("SELECT unit_id FROM public.labs WHERE id = $1")
        .bind(lab_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| ApiError::not_found("Không tìm thấy phòng Lab"))
}

#[derive(Debug, Deserialize)]
pub struct LabsQuery {
    pub building: Option<String>,
    pub unit: Option<String>,
    pub security_level: Option<String>,
    pub q: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LabItemDto {
    pub id: Uuid,
    pub code: String,
    pub name_vi: String,
    pub name_en: Option<String>,
    pub room_id: Uuid,
    pub room_code: String,
    pub building_code: String,
    pub unit_code: String,
    pub security_level: String,
    pub smart_lock_provider: String,
    pub requires_safety_briefing: bool,
    pub workstation_count: i32,
    pub working_workstations: i32,
    pub equipment_summary: Option<String>,
    pub has_active_credential: bool,
    pub active_credential_valid_until: Option<String>,
    pub active_credential_kek_id: Option<String>,
    pub my_access_status: &'static str,
    pub my_safety_briefed: bool,
    pub can_reveal_pin: bool,
    pub can_manage_lab: bool,
    pub roster_count: i64,
    pub pending_exceptions_count: i64,
}

/// `GET /api/v1/labs` — Requires authentication, blocks `security_guard`, NEVER returns PINs or safety-briefing gates.
pub async fn list_labs(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<LabsQuery>,
) -> Result<Json<Value>, ApiError> {
    reject_security_guard_from_labs(&auth)?;

    let now = OffsetDateTime::now_utc();
    let search =
        q.q.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));

    let mut tx = begin_rls_tx(&state.pool, &RlsContext::system_worker()).await?;

    #[derive(sqlx::FromRow)]
    struct LabRow {
        id: Uuid,
        code: String,
        name_vi: String,
        name_en: Option<String>,
        room_id: Uuid,
        room_code: String,
        building_code: String,
        unit_id: Uuid,
        unit_code: String,
        security_level: String,
        smart_lock_provider: String,
        workstation_count: i32,
        working_workstations: i32,
        equipment_summary: Option<String>,
        cred_valid_until: Option<OffsetDateTime>,
        cred_kek_id: Option<String>,
        roster_count: i64,
        pending_exceptions_count: i64,
    }

    let rows: Vec<LabRow> = sqlx::query_as(
        "SELECT l.id, l.code, l.name_vi, l.name_en, l.room_id, r.code AS room_code, \
                b.code AS building_code, l.unit_id, u.code AS unit_code, \
                l.security_level::text AS security_level, \
                l.smart_lock_provider::text AS smart_lock_provider, \
                l.workstation_count, l.working_workstations, \
                l.equipment_summary, \
                cred.valid_until AS cred_valid_until, \
                cred.kek_id AS cred_kek_id, \
                (SELECT COUNT(*)::bigint FROM public.lab_access_roster lar \
                 WHERE lar.lab_id = l.id AND lar.revoked_at IS NULL \
                   AND (lar.valid_until IS NULL OR lar.valid_until > $5)) AS roster_count, \
                (SELECT COUNT(*)::bigint FROM public.lab_exception_requests lex \
                 WHERE lex.lab_id = l.id AND lex.status IN ('pending_sponsor', 'pending_lab_manager')) AS pending_exceptions_count \
         FROM public.labs l \
         JOIN public.rooms r ON r.id = l.room_id \
         JOIN public.buildings b ON b.id = r.building_id \
         JOIN public.units u ON u.id = l.unit_id \
         LEFT JOIN LATERAL ( \
             SELECT c.valid_until, c.kek_id \
             FROM public.lab_door_credentials c \
             WHERE c.lab_id = l.id AND c.is_active = TRUE AND c.valid_until > $5 \
             ORDER BY c.created_at DESC LIMIT 1 \
         ) cred ON TRUE \
         WHERE ($1::text IS NULL OR UPPER(b.code) = UPPER($1)) \
           AND ($2::text IS NULL OR UPPER(u.code) = UPPER($2)) \
           AND ($3::text IS NULL OR l.security_level::text = $3) \
           AND ($4::text IS NULL OR l.code ILIKE $4 OR l.name_vi ILIKE $4 OR COALESCE(l.name_en, '') ILIKE $4 OR r.code ILIKE $4 OR b.code ILIKE $4 OR u.code ILIKE $4) \
         ORDER BY b.code ASC, r.code ASC",
    )
    .bind(q.building.as_deref().filter(|s| !s.trim().is_empty()))
    .bind(q.unit.as_deref().filter(|s| !s.trim().is_empty()))
    .bind(q.security_level.as_deref().filter(|s| !s.trim().is_empty()))
    .bind(&search)
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;

    let mut my_roster: HashMap<Uuid, String> = HashMap::new();
    let roster_rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT lab_id, access_source \
         FROM public.lab_access_roster \
         WHERE user_id = $1 AND revoked_at IS NULL \
           AND valid_from <= $2 AND (valid_until IS NULL OR valid_until > $2)",
    )
    .bind(auth.user_id)
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;
    for (lid, src) in roster_rows {
        my_roster.insert(lid, src);
    }

    tx.commit().await?;

    let labs: Vec<LabItemDto> = rows
        .into_iter()
        .map(|r| {
            let has_active_credential = r.cred_kek_id.is_some();
            let is_lab_staff = auth.actor.has_lab_role(HustRole::LabManager, r.id)
                || auth.actor.has_lab_role(HustRole::TaLabAssistant, r.id)
                || PolicyEngine::is_lecturer_for_lab(
                    &auth.actor,
                    auth.unit_id,
                    r.id,
                    Some(r.unit_id),
                );
            let can_manage_lab = PolicyEngine::can_manage_lab_roster(
                &auth.actor,
                auth.unit_id,
                r.id,
                Some(r.unit_id),
            );
            let roster_info = my_roster.get(&r.id);
            let has_roster = roster_info.is_some();
            let can_reveal_pin = has_active_credential
                && PolicyEngine::can_reveal_lab_pin(
                    &auth.actor,
                    auth.unit_id,
                    r.id,
                    Some(r.unit_id),
                    has_roster,
                    true,
                )
                .is_ok();
            let my_access_status = if is_lab_staff {
                "manager"
            } else if let Some(src) = roster_info {
                if src == "approved_exception" {
                    "exception_approved"
                } else {
                    "authorized"
                }
            } else {
                "none"
            };

            LabItemDto {
                id: r.id,
                code: r.code,
                name_vi: r.name_vi,
                name_en: r.name_en,
                room_id: r.room_id,
                room_code: r.room_code,
                building_code: r.building_code,
                unit_code: r.unit_code,
                security_level: r.security_level,
                smart_lock_provider: r.smart_lock_provider,
                requires_safety_briefing: false,
                workstation_count: r.workstation_count,
                working_workstations: r.working_workstations,
                equipment_summary: r.equipment_summary,
                has_active_credential,
                active_credential_valid_until: r.cred_valid_until.map(format_rfc3339),
                active_credential_kek_id: r.cred_kek_id,
                my_access_status,
                my_safety_briefed: true,
                can_reveal_pin,
                can_manage_lab,
                roster_count: r.roster_count,
                pending_exceptions_count: r.pending_exceptions_count,
            }
        })
        .collect();

    Ok(Json(json!({ "labs": labs })))
}

#[derive(Debug, Serialize)]
pub struct LabRosterEntryDto {
    pub id: Uuid,
    pub user_id: Uuid,
    pub full_name: String,
    pub email: String,
    pub student_or_staff_id: Option<String>,
    pub access_source: String,
    pub safety_briefed: bool,
    pub safety_briefed_at: Option<String>,
    pub valid_from: String,
    pub valid_until: Option<String>,
    pub revoked_at: Option<String>,
}

/// `GET /api/v1/labs/{id}/roster`
pub async fn get_lab_roster(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(lab_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    reject_security_guard_from_labs(&auth)?;
    let mut tx = begin_rls_tx(&state.pool, &auth.rls_context()).await?;

    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        user_id: Uuid,
        full_name: String,
        email: String,
        student_or_staff_id: Option<String>,
        access_source: String,
        safety_briefed: bool,
        safety_briefed_at: Option<OffsetDateTime>,
        valid_from: OffsetDateTime,
        valid_until: Option<OffsetDateTime>,
        revoked_at: Option<OffsetDateTime>,
    }

    let rows: Vec<Row> = sqlx::query_as(
        "SELECT lar.id, lar.user_id, u.full_name, u.email, u.student_or_staff_id, \
                lar.access_source, lar.safety_briefed, lar.safety_briefed_at, \
                lar.valid_from, lar.valid_until, lar.revoked_at \
         FROM public.lab_access_roster lar \
         JOIN public.users u ON u.id = lar.user_id \
         WHERE lar.lab_id = $1 \
         ORDER BY (lar.revoked_at IS NOT NULL) ASC, lar.created_at DESC",
    )
    .bind(lab_id)
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let entries: Vec<LabRosterEntryDto> = rows
        .into_iter()
        .map(|r| LabRosterEntryDto {
            id: r.id,
            user_id: r.user_id,
            full_name: r.full_name,
            email: r.email,
            student_or_staff_id: r.student_or_staff_id,
            access_source: r.access_source,
            safety_briefed: r.safety_briefed,
            safety_briefed_at: r.safety_briefed_at.map(format_rfc3339),
            valid_from: format_rfc3339(r.valid_from),
            valid_until: r.valid_until.map(format_rfc3339),
            revoked_at: r.revoked_at.map(format_rfc3339),
        })
        .collect();

    Ok(Json(json!({ "lab_id": lab_id, "entries": entries })))
}

#[derive(Debug, Deserialize)]
pub struct AddLabRosterPayload {
    pub user_id: Option<Uuid>,
    pub email: Option<String>,
    pub student_or_staff_id: Option<String>,
    pub access_source: Option<String>,
    #[serde(default = "default_true")]
    pub safety_briefed: bool,
    pub valid_until: Option<String>,
}

fn default_true() -> bool {
    true
}

/// `POST /api/v1/labs/{id}/roster`
pub async fn add_lab_roster(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(lab_id): Path<Uuid>,
    Json(payload): Json<AddLabRosterPayload>,
) -> Result<(StatusCode, Json<LabRosterEntryDto>), ApiError> {
    reject_security_guard_from_labs(&auth)?;
    let lab_unit_id = lookup_lab_unit_id(&state, lab_id).await?;
    if !PolicyEngine::can_manage_lab_roster(&auth.actor, auth.unit_id, lab_id, Some(lab_unit_id)) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ Trưởng phòng Lab, Giảng viên phụ trách, Trợ giảng Lab hoặc Văn phòng Trường mới được thêm thành viên vào danh sách Lab.",
        ));
    }

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    #[derive(sqlx::FromRow)]
    struct TargetUser {
        id: Uuid,
        full_name: String,
        email: String,
        student_or_staff_id: Option<String>,
    }

    let target: TargetUser = if let Some(uid) = payload.user_id {
        sqlx::query_as(
            "SELECT id, full_name, email, student_or_staff_id FROM public.users WHERE id = $1",
        )
        .bind(uid)
        .fetch_optional(&mut *tx)
        .await?
    } else if let Some(ref email) = payload.email {
        let norm = email.trim().to_ascii_lowercase();
        sqlx::query_as(
            "SELECT id, full_name, email, student_or_staff_id FROM public.users \
             WHERE email = $1 OR student_or_staff_id = $2",
        )
        .bind(&norm)
        .bind(email.trim())
        .fetch_optional(&mut *tx)
        .await?
    } else if let Some(ref sid) = payload.student_or_staff_id {
        sqlx::query_as(
            "SELECT id, full_name, email, student_or_staff_id FROM public.users \
             WHERE student_or_staff_id = $1",
        )
        .bind(sid.trim())
        .fetch_optional(&mut *tx)
        .await?
    } else {
        None
    }
    .ok_or_else(|| {
        ApiError::not_found("Không tìm thấy sinh viên/cán bộ tương ứng theo email hoặc MSSV")
    })?;

    let access_source = match payload.access_source.as_deref() {
        Some("course_enrollment") => "course_enrollment",
        Some("approved_exception") => "approved_exception",
        Some("lab_staff") => "lab_staff",
        _ => "research_member",
    };

    let now = OffsetDateTime::now_utc();
    let valid_until = match payload.valid_until.as_deref() {
        Some(s) if !s.trim().is_empty() => Some(parse_rfc3339(s)?),
        _ => Some(now + Duration::days(120)),
    };
    let briefed_at = if payload.safety_briefed {
        Some(now)
    } else {
        None
    };

    let entry_id: Uuid = sqlx::query_scalar(
        "INSERT INTO public.lab_access_roster \
         (lab_id, user_id, access_source, safety_briefed, safety_briefed_at, valid_from, valid_until, granted_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         RETURNING id",
    )
    .bind(lab_id)
    .bind(target.id)
    .bind(access_source)
    .bind(payload.safety_briefed)
    .bind(briefed_at)
    .bind(now)
    .bind(valid_until)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "lab.roster_added",
        "lab",
        Some(lab_id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({
            "entry_id": entry_id,
            "target_user_id": target.id,
            "access_source": access_source,
            "safety_briefed": payload.safety_briefed
        }),
    )
    .await?;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(LabRosterEntryDto {
            id: entry_id,
            user_id: target.id,
            full_name: target.full_name,
            email: target.email,
            student_or_staff_id: target.student_or_staff_id,
            access_source: access_source.to_owned(),
            safety_briefed: payload.safety_briefed,
            safety_briefed_at: briefed_at.map(format_rfc3339),
            valid_from: format_rfc3339(now),
            valid_until: valid_until.map(format_rfc3339),
            revoked_at: None,
        }),
    ))
}

#[derive(Debug, Deserialize)]
pub struct PatchRosterPayload {
    pub safety_briefed: bool,
}

/// `PATCH /api/v1/labs/{id}/roster/{entry_id}`
pub async fn patch_lab_roster(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path((lab_id, entry_id)): Path<(Uuid, Uuid)>,
    Json(payload): Json<PatchRosterPayload>,
) -> Result<Json<LabRosterEntryDto>, ApiError> {
    reject_security_guard_from_labs(&auth)?;
    let lab_unit_id = lookup_lab_unit_id(&state, lab_id).await?;
    if !PolicyEngine::can_manage_lab_roster(&auth.actor, auth.unit_id, lab_id, Some(lab_unit_id)) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Không có quyền cập nhật danh sách thành viên Lab.",
        ));
    }

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;
    let now = OffsetDateTime::now_utc();
    let briefed_at = if payload.safety_briefed {
        Some(now)
    } else {
        None
    };

    let updated = sqlx::query(
        "UPDATE public.lab_access_roster \
         SET safety_briefed = $3, safety_briefed_at = $4 \
         WHERE id = $1 AND lab_id = $2 AND revoked_at IS NULL",
    )
    .bind(entry_id)
    .bind(lab_id)
    .bind(payload.safety_briefed)
    .bind(briefed_at)
    .execute(&mut *tx)
    .await?;

    if updated.rows_affected() == 0 {
        return Err(ApiError::not_found(
            "Không tìm thấy mục danh sách Lab đang hoạt động",
        ));
    }

    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        user_id: Uuid,
        full_name: String,
        email: String,
        student_or_staff_id: Option<String>,
        access_source: String,
        safety_briefed: bool,
        safety_briefed_at: Option<OffsetDateTime>,
        valid_from: OffsetDateTime,
        valid_until: Option<OffsetDateTime>,
        revoked_at: Option<OffsetDateTime>,
    }

    let r: Row = sqlx::query_as(
        "SELECT lar.id, lar.user_id, u.full_name, u.email, u.student_or_staff_id, \
                lar.access_source, lar.safety_briefed, lar.safety_briefed_at, \
                lar.valid_from, lar.valid_until, lar.revoked_at \
         FROM public.lab_access_roster lar \
         JOIN public.users u ON u.id = lar.user_id \
         WHERE lar.id = $1",
    )
    .bind(entry_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Json(LabRosterEntryDto {
        id: r.id,
        user_id: r.user_id,
        full_name: r.full_name,
        email: r.email,
        student_or_staff_id: r.student_or_staff_id,
        access_source: r.access_source,
        safety_briefed: r.safety_briefed,
        safety_briefed_at: r.safety_briefed_at.map(format_rfc3339),
        valid_from: format_rfc3339(r.valid_from),
        valid_until: r.valid_until.map(format_rfc3339),
        revoked_at: r.revoked_at.map(format_rfc3339),
    }))
}

/// Helper: Atomically revokes any active primary door credential for `lab_id` and mints
/// a fresh CSPRNG 6/8-digit PIN encrypted with 2-layer AES-256-GCM (`LabVaultCipher`).
async fn rotate_lab_credential_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    state: &AppState,
    restore_ctx: &RlsContext,
    lab_id: Uuid,
    actor_id: Uuid,
    rotation_reason: &str,
    valid_days: i64,
) -> Result<(Uuid, String, String, OffsetDateTime, OffsetDateTime), ApiError> {
    acquire_lab_advisory_lock(tx, lab_id).await?;

    let lab_info: (String, String) = sqlx::query_as(
        "SELECT security_level::text, smart_lock_provider::text FROM public.labs WHERE id = $1",
    )
    .bind(lab_id)
    .fetch_one(&mut **tx)
    .await?;

    let pin_digits =
        if lab_info.0 == "restricted_research_lab" || lab_info.0 == "hazmat_electrical_lab" {
            8
        } else {
            6
        };
    let new_pin = generate_numeric_pin(pin_digits)
        .map_err(|e| ApiError::internal(format!("CSPRNG PIN error: {e}")))?;
    let new_cred_id = Uuid::new_v4();
    let envelope = state
        .vault_cipher
        .encrypt_pin(lab_id, new_cred_id, &new_pin)
        .map_err(|e| ApiError::internal(format!("AES-256-GCM vault encrypt error: {e}")))?;
    let dedup_hmac = compute_pin_dedup_hmac(&state.config.pin_dedup_key, lab_id, &new_pin)
        .map_err(|e| ApiError::internal(format!("PIN dedup HMAC error: {e}")))?;

    let now = OffsetDateTime::now_utc();
    let valid_until = now + Duration::days(valid_days.clamp(1, 180));

    // Narrow system_worker elevation when called via auto-rotation from school_office/TA revocation
    set_rls_context(tx, &RlsContext::system_worker()).await?;

    sqlx::query(
        "UPDATE public.lab_door_credentials \
         SET is_active = FALSE, revoked_by = $2, revoked_at = $3, hardware_sync_status = 'revoked' \
         WHERE lab_id = $1 AND is_active = TRUE AND credential_kind = 'primary'",
    )
    .bind(lab_id)
    .bind(actor_id)
    .bind(now)
    .execute(&mut **tx)
    .await?;

    let hw_status = if lab_info.1 == "manual_keypad" {
        "manual_pending_entry"
    } else {
        "synced"
    };

    sqlx::query(
        "INSERT INTO public.lab_door_credentials \
         (id, lab_id, credential_kind, encrypted_dek, dek_nonce, encrypted_pin, pin_nonce, \
          kek_id, pin_dedup_hmac, valid_from, valid_until, is_active, rotation_reason, \
          smart_lock_provider, hardware_sync_status, created_by) \
         VALUES ($1, $2, 'primary', $3, $4, $5, $6, $7, $8, $9, $10, TRUE, $11, \
                 $12::public.smart_lock_provider, $13, $14)",
    )
    .bind(new_cred_id)
    .bind(lab_id)
    .bind(&envelope.encrypted_dek)
    .bind(envelope.dek_nonce.as_slice())
    .bind(&envelope.encrypted_pin)
    .bind(envelope.pin_nonce.as_slice())
    .bind(&envelope.kek_id)
    .bind(dedup_hmac.as_slice())
    .bind(now)
    .bind(valid_until)
    .bind(rotation_reason)
    .bind(&lab_info.1)
    .bind(hw_status)
    .bind(actor_id)
    .execute(&mut **tx)
    .await?;

    set_rls_context(tx, restore_ctx).await?;

    Ok((new_cred_id, envelope.kek_id, lab_info.1, now, valid_until))
}

/// `DELETE /api/v1/labs/{id}/roster/{entry_id}` — Revokes access AND auto-rotates active lab PIN!
pub async fn delete_lab_roster(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path((lab_id, entry_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    reject_security_guard_from_labs(&auth)?;
    let lab_unit_id = lookup_lab_unit_id(&state, lab_id).await?;
    if !PolicyEngine::can_manage_lab_roster(&auth.actor, auth.unit_id, lab_id, Some(lab_unit_id)) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Không có quyền thu hồi thành viên khỏi danh sách phòng Lab này.",
        ));
    }

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;
    let now = OffsetDateTime::now_utc();

    let revoked_user_id: Option<Uuid> = sqlx::query_scalar(
        "UPDATE public.lab_access_roster \
         SET revoked_at = $3, revoked_by = $4, revoke_reason = 'revoked_by_lab_staff' \
         WHERE id = $1 AND lab_id = $2 AND revoked_at IS NULL \
         RETURNING user_id",
    )
    .bind(entry_id)
    .bind(lab_id)
    .bind(now)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await?;

    let revoked_user_id = revoked_user_id
        .ok_or_else(|| ApiError::not_found("Không tìm thấy mục danh sách Lab đang hoạt động"))?;

    let auto_rotate: bool =
        sqlx::query_scalar("SELECT auto_rotate_on_revocation FROM public.labs WHERE id = $1")
            .bind(lab_id)
            .fetch_one(&mut *tx)
            .await?;

    let revealed_before: bool = sqlx::query_scalar(
        "SELECT EXISTS ( \
             SELECT 1 FROM public.lab_credential_reveal_audit \
             WHERE lab_id = $1 AND user_id = $2 AND outcome IN ('revealed', 'breakglass_revealed') \
         )",
    )
    .bind(lab_id)
    .bind(revoked_user_id)
    .fetch_one(&mut *tx)
    .await?;

    let mut new_credential_id: Option<Uuid> = None;
    let mut pin_auto_rotated = false;

    if auto_rotate {
        let reason = if revealed_before {
            "auto_rotated_post_revocation_after_reveal"
        } else {
            "auto_rotated_on_roster_revocation"
        };
        let (cred_id, kek_id, _, _, _) = rotate_lab_credential_in_tx(
            &mut tx,
            &state,
            &rls_ctx,
            lab_id,
            auth.user_id,
            reason,
            14,
        )
        .await?;
        new_credential_id = Some(cred_id);
        pin_auto_rotated = true;

        append_audit_in_tx(
            &mut tx,
            &state.audit_signer,
            &rls_ctx,
            Some(auth.user_id),
            auth.primary_role.as_str(),
            "lab.pin_auto_rotated",
            "lab",
            Some(lab_id),
            AuditOutcome::Success,
            Some(auth.client_meta.ip_hash),
            json!({
                "revoked_entry_id": entry_id,
                "revoked_user_id": revoked_user_id,
                "revealed_before": revealed_before,
                "new_credential_id": cred_id,
                "kek_id": kek_id
            }),
        )
        .await?;
    } else {
        append_audit_in_tx(
            &mut tx,
            &state.audit_signer,
            &rls_ctx,
            Some(auth.user_id),
            auth.primary_role.as_str(),
            "lab.roster_revoked",
            "lab",
            Some(lab_id),
            AuditOutcome::Success,
            Some(auth.client_meta.ip_hash),
            json!({ "revoked_entry_id": entry_id, "revoked_user_id": revoked_user_id }),
        )
        .await?;
    }

    tx.commit().await?;

    let message_vi = if pin_auto_rotated {
        "Đã thu hồi quyền vào lab và tự động xoay mã PIN cửa mới (AES-256-GCM) để đảm bảo an toàn."
    } else {
        "Đã thu hồi quyền vào lab thành công."
    };

    Ok(Json(json!({
        "revoked_entry_id": entry_id,
        "pin_auto_rotated": pin_auto_rotated,
        "new_credential_id": new_credential_id,
        "message_vi": message_vi
    })))
}

#[derive(Debug, Deserialize, Default)]
pub struct RotatePinPayload {
    pub rotation_reason: Option<String>,
    pub valid_days: Option<i64>,
}

/// `POST /api/v1/labs/{id}/credentials/rotate`
pub async fn rotate_lab_pin(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(lab_id): Path<Uuid>,
    body: Option<Json<RotatePinPayload>>,
) -> Result<Json<Value>, ApiError> {
    reject_security_guard_from_labs(&auth)?;
    let lab_unit_id = lookup_lab_unit_id(&state, lab_id).await?;
    if !PolicyEngine::can_rotate_lab_pin(&auth.actor, auth.unit_id, lab_id, Some(lab_unit_id)) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ Trưởng phòng Lab hoặc Giảng viên phụ trách mới có quyền xoay mã PIN cửa Lab.",
        ));
    }

    let reason = body
        .as_ref()
        .and_then(|b| b.rotation_reason.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("manual_security_rotation");
    let valid_days = body.as_ref().and_then(|b| b.valid_days).unwrap_or(14);

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    let (cred_id, kek_id, provider, valid_from, valid_until) = rotate_lab_credential_in_tx(
        &mut tx,
        &state,
        &rls_ctx,
        lab_id,
        auth.user_id,
        reason,
        valid_days,
    )
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "lab.pin_rotated",
        "lab",
        Some(lab_id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({
            "credential_id": cred_id,
            "kek_id": &kek_id,
            "reason": reason
        }),
    )
    .await?;

    tx.commit().await?;

    let hw_status = if provider == "manual_keypad" {
        "manual_pending_entry"
    } else {
        "synced"
    };

    Ok(Json(json!({
        "credential_id": cred_id,
        "lab_id": lab_id,
        "kek_id": kek_id,
        "smart_lock_provider": provider,
        "hardware_sync_status": hw_status,
        "valid_from": format_rfc3339(valid_from),
        "valid_until": format_rfc3339(valid_until),
        "rotation_reason": reason
    })))
}

async fn log_reveal_denial(
    state: &AppState,
    auth: &AuthenticatedUser,
    lab_id: Uuid,
    outcome: &str,
    reason: &str,
) -> Result<(), ApiError> {
    let nonce = generate_watermark_nonce().unwrap_or_else(|_| "DENIED0000000000".to_owned());
    let mut tx = begin_rls_tx(&state.pool, &RlsContext::system_worker()).await?;
    sqlx::query(
        "INSERT INTO public.lab_credential_reveal_audit \
         (credential_id, lab_id, user_id, outcome, watermark_nonce, ip_hash, reason) \
         VALUES (NULL, $1, $2, $3, $4, $5, $6)",
    )
    .bind(lab_id)
    .bind(auth.user_id)
    .bind(outcome)
    .bind(&nonce)
    .bind(auth.client_meta.ip_hash.as_slice())
    .bind(reason)
    .execute(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &RlsContext::system_worker(),
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "lab.pin_reveal_denied",
        "lab",
        Some(lab_id),
        AuditOutcome::Denied,
        Some(auth.client_meta.ip_hash),
        json!({ "outcome": outcome, "reason": reason }),
    )
    .await?;

    tx.commit().await?;
    Ok(())
}

/// `POST /api/v1/labs/{id}/credentials/reveal`
pub async fn reveal_lab_pin(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(lab_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    // 0. Check lab exists
    #[derive(sqlx::FromRow)]
    struct LabMeta {
        code: String,
        unit_id: Uuid,
        pin_reveal_lead_minutes: i16,
        pin_reveal_trail_minutes: i16,
    }
    let lab: LabMeta = sqlx::query_as(
        "SELECT code, unit_id, pin_reveal_lead_minutes, pin_reveal_trail_minutes \
         FROM public.labs WHERE id = $1",
    )
    .bind(lab_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ApiError::not_found("Không tìm thấy phòng Lab"))?;

    // 1. Hard role denials: security_guard, system_admin & unrostered building_manager NEVER see lab PINs
    if auth.actor.has_role(HustRole::SecurityGuard)
        && !auth.actor.has_lab_role(HustRole::LabManager, lab_id)
    {
        let _ = log_reveal_denial(
            &state,
            &auth,
            lab_id,
            "denied_no_roster",
            "security_guard strictly barred from lab PIN vault",
        )
        .await;
        return Err(ApiError::forbidden(
            "forbidden",
            "Tổ Bảo vệ chỉ được xem lịch mở/đóng cửa tổng hợp và tuyệt đối không có quyền xem mã PIN phòng Lab.",
        ));
    }
    if auth.actor.has_role(HustRole::SystemAdmin) {
        let _ = log_reveal_denial(
            &state,
            &auth,
            lab_id,
            "denied_no_roster",
            "system_admin SoD-barred from lab PIN reveal",
        )
        .await;
        return Err(ApiError::forbidden(
            "sod_violation",
            "Quản trị hệ thống (system_admin) bị phân tách nhiệm vụ và không được xem mã PIN cửa phòng Lab.",
        ));
    }
    let is_lab_staff = auth.actor.has_lab_role(HustRole::LabManager, lab_id)
        || auth.actor.has_lab_role(HustRole::TaLabAssistant, lab_id)
        || PolicyEngine::is_lecturer_for_lab(&auth.actor, auth.unit_id, lab_id, Some(lab.unit_id));

    if auth.actor.has_role(HustRole::BuildingManager) && !is_lab_staff {
        let _ = log_reveal_denial(
            &state,
            &auth,
            lab_id,
            "denied_no_roster",
            "building_manager strictly barred from lab PIN vault",
        )
        .await;
        return Err(ApiError::forbidden(
            "forbidden",
            "Ban Quản lý Tòa nhà không có quyền xem mã PIN cửa phòng thí nghiệm.",
        ));
    }

    // 2. GCRA Rate Limit: 3 reveals / 15 min per (user, lab)
    let rl_key = format!("{}:{}", auth.user_id, lab_id);
    let rl = state.lab_reveal_limiter.check(&rl_key);
    if !rl.allowed {
        let _ = log_reveal_denial(
            &state,
            &auth,
            lab_id,
            "denied_rate_limited",
            "Exceeded 3 lab PIN reveals per 15 minutes",
        )
        .await;
        return Err(ApiError::rate_limited(
            "Đã vượt giới hạn 3 lần xem mã PIN cửa Lab trong 15 phút. Vui lòng thử lại sau.",
            rl.retry_after_secs,
        ));
    }

    let now = OffsetDateTime::now_utc();
    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    let (has_active_roster, inside_window) = if is_lab_staff {
        (true, true)
    } else {
        #[derive(sqlx::FromRow)]
        struct RosterRow {
            access_source: String,
            valid_from: OffsetDateTime,
            valid_until: Option<OffsetDateTime>,
            revoked_at: Option<OffsetDateTime>,
        }
        let entries: Vec<RosterRow> = sqlx::query_as(
            "SELECT access_source, valid_from, valid_until, revoked_at \
             FROM public.lab_access_roster \
             WHERE lab_id = $1 AND user_id = $2 \
             ORDER BY (revoked_at IS NULL) DESC, created_at DESC LIMIT 2",
        )
        .bind(lab_id)
        .bind(auth.user_id)
        .fetch_all(&mut *tx)
        .await?;

        let lead = Duration::minutes(i64::from(lab.pin_reveal_lead_minutes));
        let trail = Duration::minutes(i64::from(lab.pin_reveal_trail_minutes));

        if let Some(active) = entries.iter().find(|e| e.revoked_at.is_none()) {
            let in_win = if active.access_source == "approved_exception" {
                let start_ok = now >= active.valid_from - lead;
                let end_ok = active.valid_until.is_none_or(|vu| now <= vu + trail);
                start_ok && end_ok
            } else {
                now >= active.valid_from && active.valid_until.is_none_or(|vu| now < vu)
            };
            (true, in_win)
        } else {
            let exc: Option<(OffsetDateTime, OffsetDateTime)> = sqlx::query_as(
                "SELECT lower(time_range), upper(time_range) \
                 FROM public.lab_exception_requests \
                 WHERE lab_id = $1 AND requester_id = $2 AND status = 'approved' \
                 ORDER BY created_at DESC LIMIT 1",
            )
            .bind(lab_id)
            .bind(auth.user_id)
            .fetch_optional(&mut *tx)
            .await?;

            if let Some((s, e)) = exc {
                let in_win = now >= s - lead && now <= e + trail;
                (true, in_win)
            } else {
                let was_revoked = entries.iter().any(|e| e.revoked_at.is_some());
                drop(tx);
                let outcome = if was_revoked {
                    "denied_revoked"
                } else {
                    "denied_no_roster"
                };
                let _ = log_reveal_denial(
                    &state,
                    &auth,
                    lab_id,
                    outcome,
                    "User has no active roster or approved exception for this lab",
                )
                .await;
                return Err(ApiError::forbidden(
                    "forbidden",
                    if was_revoked {
                        "Quyền truy cập phòng Lab của bạn đã bị thu hồi."
                    } else {
                        "Bạn không nằm trong danh sách được cấp quyền vào phòng Lab này."
                    },
                ));
            }
        }
    };

    if !is_lab_staff && !inside_window {
        drop(tx);
        let _ = log_reveal_denial(
            &state,
            &auth,
            lab_id,
            "denied_outside_window",
            "Outside authorized PIN reveal time window",
        )
        .await;
        return Err(ApiError::forbidden(
            "outside_pin_window",
            "Hiện đang ngoài khung giờ được phép xem mã PIN cửa Lab (chỉ mở trước/sau ca học hoặc ngoại lệ được duyệt).",
        ));
    }

    // Defense-in-depth domain policy check (ZERO safety-briefing gate)
    PolicyEngine::can_reveal_lab_pin(
        &auth.actor,
        auth.unit_id,
        lab_id,
        Some(lab.unit_id),
        has_active_roster,
        inside_window,
    )?;

    // Narrow system_worker elevation strictly to fetch active encrypted envelope for decryption
    set_rls_context(&mut tx, &RlsContext::system_worker()).await?;

    #[derive(sqlx::FromRow)]
    struct CredRow {
        id: Uuid,
        encrypted_dek: Vec<u8>,
        dek_nonce: Vec<u8>,
        encrypted_pin: Vec<u8>,
        pin_nonce: Vec<u8>,
        kek_id: String,
        valid_until: OffsetDateTime,
    }

    let cred: CredRow = sqlx::query_as(
        "SELECT id, encrypted_dek, dek_nonce, encrypted_pin, pin_nonce, kek_id, valid_until \
         FROM public.lab_door_credentials \
         WHERE lab_id = $1 AND is_active = TRUE AND valid_until > $2 \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(lab_id)
    .bind(now)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("Phòng Lab chưa có mã PIN cửa đang hoạt động"))?;

    let dek_nonce: [u8; AES_GCM_NONCE_LEN] = cred
        .dek_nonce
        .try_into()
        .map_err(|_| ApiError::internal("Corrupt DEK nonce length"))?;
    let pin_nonce: [u8; AES_GCM_NONCE_LEN] = cred
        .pin_nonce
        .try_into()
        .map_err(|_| ApiError::internal("Corrupt PIN nonce length"))?;

    let envelope = EncryptedPinEnvelope {
        encrypted_dek: cred.encrypted_dek,
        dek_nonce,
        encrypted_pin: cred.encrypted_pin,
        pin_nonce,
        kek_id: cred.kek_id.clone(),
    };

    let decrypted_pin = state
        .vault_cipher
        .decrypt_pin(lab_id, cred.id, &envelope)
        .map_err(|e| ApiError::internal(format!("Giải mã AES-256-GCM thất bại: {e}")))?;

    let watermark_nonce = generate_watermark_nonce()
        .map_err(|e| ApiError::internal(format!("Watermark CSPRNG error: {e}")))?;
    let now_ict = now.to_offset(ICT_OFFSET);
    let id_tag = auth.student_or_staff_id.as_deref().unwrap_or(&auth.email);
    let watermark_label = format!(
        "{id_tag} · {:02}:{:02} · {watermark_nonce}",
        now_ict.hour(),
        now_ict.minute()
    );

    let audit_id: Uuid = sqlx::query_scalar(
        "INSERT INTO public.lab_credential_reveal_audit \
         (credential_id, lab_id, user_id, outcome, watermark_nonce, ip_hash, reason) \
         VALUES ($1, $2, $3, 'revealed', $4, $5, 'authorized_reveal') \
         RETURNING id",
    )
    .bind(cred.id)
    .bind(lab_id)
    .bind(auth.user_id)
    .bind(&watermark_nonce)
    .bind(auth.client_meta.ip_hash.as_slice())
    .fetch_one(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "lab.pin_revealed",
        "lab",
        Some(lab_id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({
            "lab_code": &lab.code,
            "credential_id": cred.id,
            "reveal_audit_id": audit_id,
            "watermark_nonce": &watermark_nonce
        }),
    )
    .await?;

    tx.commit().await?;

    let body = json!({
        "lab_id": lab_id,
        "lab_code": lab.code,
        "credential_id": cred.id,
        "pin": &*decrypted_pin,
        "display_ttl_secs": 30,
        "expires_display_in_sec": 30,
        "revealed_at": format_rfc3339(now),
        "valid_until": format_rfc3339(cred.valid_until),
        "kek_id": cred.kek_id,
        "watermark_nonce": watermark_nonce,
        "watermark_label": watermark_label,
        "audit_id": audit_id
    });

    let mut resp = (StatusCode::OK, Json(body)).into_response();
    resp.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static("no-store, private, max-age=0"),
    );
    resp.headers_mut()
        .insert(PRAGMA, HeaderValue::from_static("no-cache"));
    Ok(resp)
}

/// `GET /api/v1/labs/{id}/reveal-audit`
pub async fn get_lab_reveal_audit(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(lab_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    reject_security_guard_from_labs(&auth)?;
    let lab_unit_id = lookup_lab_unit_id(&state, lab_id).await?;
    let allowed =
        PolicyEngine::can_manage_lab_roster(&auth.actor, auth.unit_id, lab_id, Some(lab_unit_id))
            || auth.actor.has_role(HustRole::SystemAdmin);
    if !allowed {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ Trưởng phòng Lab, Giảng viên phụ trách hoặc Quản trị hệ thống mới có quyền xem nhật ký truy xuất mã PIN.",
        ));
    }

    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        lab_id: Uuid,
        user_name: String,
        user_email: String,
        primary_role: String,
        outcome: String,
        reason: Option<String>,
        watermark_nonce: String,
        revealed_at: OffsetDateTime,
    }

    let rows: Vec<Row> = sqlx::query_as(
        "SELECT a.id, a.lab_id, u.full_name AS user_name, u.email AS user_email, \
                u.primary_role::text AS primary_role, a.outcome, a.reason, \
                a.watermark_nonce, a.revealed_at \
         FROM public.lab_credential_reveal_audit a \
         JOIN public.users u ON u.id = a.user_id \
         WHERE a.lab_id = $1 \
         ORDER BY a.revealed_at DESC LIMIT 100",
    )
    .bind(lab_id)
    .fetch_all(&state.pool)
    .await?;

    let entries: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let ts = format_rfc3339(r.revealed_at);
            json!({
                "id": r.id,
                "lab_id": r.lab_id,
                "user_name": r.user_name,
                "actor_name": r.user_name,
                "actor_email": r.user_email,
                "actor_role": r.primary_role,
                "role": r.primary_role,
                "outcome": r.outcome,
                "denial_reason": r.reason,
                "watermark_nonce": r.watermark_nonce,
                "revealed_at": ts,
                "occurred_at": ts
            })
        })
        .collect();

    Ok(Json(json!({ "lab_id": lab_id, "entries": entries })))
}

#[derive(Debug, Deserialize)]
pub struct LabExceptionsQuery {
    pub lab_id: Option<Uuid>,
    pub status: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LabExceptionDto {
    pub id: Uuid,
    pub request_code: String,
    pub lab_id: Uuid,
    pub lab_code: String,
    pub lab_name_vi: String,
    pub lab_name_en: Option<String>,
    pub room_code: String,
    pub requester_id: Uuid,
    pub requester_name: String,
    pub requester_email: String,
    pub student_or_staff_id: Option<String>,
    pub sponsor_lecturer_name: Option<String>,
    pub justification: String,
    pub start_at: String,
    pub end_at: String,
    pub is_after_hours: bool,
    pub safety_briefed_ack: bool,
    pub status: String,
    pub decision_note: Option<String>,
    pub created_at: String,
}

/// `GET /api/v1/lab-exceptions`
pub async fn list_lab_exceptions(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<LabExceptionsQuery>,
) -> Result<Json<Value>, ApiError> {
    reject_security_guard_from_labs(&auth)?;
    let mut tx = begin_rls_tx(&state.pool, &auth.rls_context()).await?;

    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        request_code: String,
        lab_id: Uuid,
        lab_code: String,
        lab_name_vi: String,
        lab_name_en: Option<String>,
        room_code: String,
        requester_id: Uuid,
        requester_name: String,
        requester_email: String,
        student_or_staff_id: Option<String>,
        sponsor_lecturer_name: Option<String>,
        justification: String,
        start_at: OffsetDateTime,
        end_at: OffsetDateTime,
        is_after_hours: bool,
        safety_briefed_ack: bool,
        status: String,
        decision_note: Option<String>,
        created_at: OffsetDateTime,
    }

    let rows: Vec<Row> = sqlx::query_as(
        "SELECT lex.id, lex.request_code, lex.lab_id, l.code AS lab_code, \
                l.name_vi AS lab_name_vi, l.name_en AS lab_name_en, \
                r.code AS room_code, lex.requester_id, u.full_name AS requester_name, \
                u.email AS requester_email, u.student_or_staff_id, \
                sp.full_name AS sponsor_lecturer_name, lex.justification, \
                lower(lex.time_range) AS start_at, upper(lex.time_range) AS end_at, \
                lex.is_after_hours, lex.safety_briefed_ack, lex.status::text AS status, \
                lex.decision_note, lex.created_at \
         FROM public.lab_exception_requests lex \
         JOIN public.labs l ON l.id = lex.lab_id \
         JOIN public.rooms r ON r.id = l.room_id \
         JOIN public.users u ON u.id = lex.requester_id \
         LEFT JOIN public.users sp ON sp.id = lex.sponsor_lecturer_id \
         WHERE ($1::uuid IS NULL OR lex.lab_id = $1) \
           AND ($2::text IS NULL OR lex.status::text = $2) \
         ORDER BY lex.created_at DESC LIMIT 100",
    )
    .bind(q.lab_id)
    .bind(q.status.as_deref().filter(|s| !s.trim().is_empty()))
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let exceptions: Vec<LabExceptionDto> = rows
        .into_iter()
        .map(|r| LabExceptionDto {
            id: r.id,
            request_code: r.request_code,
            lab_id: r.lab_id,
            lab_code: r.lab_code,
            lab_name_vi: r.lab_name_vi,
            lab_name_en: r.lab_name_en,
            room_code: r.room_code,
            requester_id: r.requester_id,
            requester_name: r.requester_name,
            requester_email: r.requester_email,
            student_or_staff_id: r.student_or_staff_id,
            sponsor_lecturer_name: r.sponsor_lecturer_name,
            justification: r.justification,
            start_at: format_rfc3339(r.start_at),
            end_at: format_rfc3339(r.end_at),
            is_after_hours: r.is_after_hours,
            safety_briefed_ack: r.safety_briefed_ack,
            status: r.status,
            decision_note: r.decision_note,
            created_at: format_rfc3339(r.created_at),
        })
        .collect();

    Ok(Json(json!({ "exceptions": exceptions })))
}

#[derive(Debug, Deserialize)]
pub struct CreateLabExceptionPayload {
    pub lab_id: Uuid,
    pub justification: String,
    pub start_at: String,
    pub end_at: String,
    pub sponsor_lecturer_id: Option<Uuid>,
    #[serde(default)]
    pub safety_briefed_ack: bool,
}

/// `POST /api/v1/lab-exceptions`
pub async fn create_lab_exception(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(payload): Json<CreateLabExceptionPayload>,
) -> Result<(StatusCode, Json<LabExceptionDto>), ApiError> {
    reject_security_guard_from_labs(&auth)?;
    if payload.justification.trim().len() < 8 {
        return Err(ApiError::bad_request(
            "validation_failed",
            "Lý do đăng ký ngoại lệ phòng Lab phải có ít nhất 8 ký tự.",
        ));
    }
    let start_at = parse_rfc3339(&payload.start_at)?;
    let end_at = parse_rfc3339(&payload.end_at)?;
    if end_at <= start_at {
        return Err(ApiError::bad_request(
            "invalid_time_range",
            "Thời điểm kết thúc phải sau thời điểm bắt đầu.",
        ));
    }

    let start_ict = start_at.to_offset(ICT_OFFSET);
    let end_ict = end_at.to_offset(ICT_OFFSET);
    let after_hours = start_ict.hour() >= 18
        || end_ict.hour() > 18
        || matches!(
            start_ict.weekday(),
            time::Weekday::Saturday | time::Weekday::Sunday
        );

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    let rand_hex = hex::encode_upper(random_bytes::<3>()?);
    let request_code = format!("LEX-2026-{rand_hex}");

    let exc_id: Uuid = sqlx::query_scalar(
        "INSERT INTO public.lab_exception_requests \
         (request_code, lab_id, requester_id, sponsor_lecturer_id, justification, \
          time_range, is_after_hours, safety_briefed_ack, status) \
         VALUES ($1, $2, $3, $4, $5, tstzrange($6, $7, '[)'), $8, $9, 'pending_lab_manager') \
         RETURNING id",
    )
    .bind(&request_code)
    .bind(payload.lab_id)
    .bind(auth.user_id)
    .bind(payload.sponsor_lecturer_id)
    .bind(payload.justification.trim())
    .bind(start_at)
    .bind(end_at)
    .bind(after_hours)
    .bind(payload.safety_briefed_ack)
    .fetch_one(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "lab.exception_requested",
        "lab_exception",
        Some(exc_id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({ "lab_id": payload.lab_id, "request_code": &request_code }),
    )
    .await?;

    let dto = fetch_exception_dto(&mut tx, exc_id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(dto)))
}

#[derive(Debug, Deserialize)]
pub struct DecideLabExceptionPayload {
    pub decision: String,
    pub note: Option<String>,
}

/// `POST /api/v1/lab-exceptions/{id}/decide`
pub async fn decide_lab_exception(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(payload): Json<DecideLabExceptionPayload>,
) -> Result<Json<LabExceptionDto>, ApiError> {
    reject_security_guard_from_labs(&auth)?;
    let approve = match payload.decision.trim().to_ascii_lowercase().as_str() {
        "approve" | "approved" => true,
        "reject" | "rejected" => false,
        _ => {
            return Err(ApiError::bad_request(
                "validation_failed",
                "Trường decision phải là 'approve' hoặc 'reject'.",
            ));
        }
    };

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    #[derive(sqlx::FromRow)]
    struct ExcRow {
        lab_id: Uuid,
        lab_unit_id: Uuid,
        requester_id: Uuid,
        sponsor_lecturer_id: Option<Uuid>,
        start_at: OffsetDateTime,
        end_at: OffsetDateTime,
        status: String,
    }
    let exc: ExcRow = sqlx::query_as(
        "SELECT lex.lab_id, l.unit_id AS lab_unit_id, lex.requester_id, lex.sponsor_lecturer_id, \
                lower(lex.time_range) AS start_at, upper(lex.time_range) AS end_at, \
                lex.status::text AS status \
         FROM public.lab_exception_requests lex \
         JOIN public.labs l ON l.id = lex.lab_id \
         WHERE lex.id = $1 FOR UPDATE OF lex",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("Không tìm thấy đơn ngoại lệ phòng Lab"))?;

    PolicyEngine::can_decide_lab_exception(
        &auth.actor,
        auth.unit_id,
        exc.lab_id,
        Some(exc.lab_unit_id),
        exc.requester_id,
        exc.sponsor_lecturer_id,
    )?;

    if !matches!(
        exc.status.as_str(),
        "pending_sponsor" | "pending_lab_manager"
    ) {
        return Err(ApiError::conflict(
            "invalid_state_transition",
            "Đơn ngoại lệ này đã được xử lý trước đó.",
        ));
    }

    let new_status = if approve { "approved" } else { "rejected" };
    let now = OffsetDateTime::now_utc();

    sqlx::query(
        "UPDATE public.lab_exception_requests \
         SET status = $2::public.lab_exception_status, reviewed_by = $3, reviewed_at = $4, \
             decision_note = $5, updated_at = $4 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(new_status)
    .bind(auth.user_id)
    .bind(now)
    .bind(payload.note.as_deref())
    .execute(&mut *tx)
    .await?;

    // On approval: upsert an active `lab_access_roster` entry immediately (no safety-briefing gate)
    if approve {
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM public.lab_access_roster \
             WHERE lab_id = $1 AND user_id = $2 AND revoked_at IS NULL",
        )
        .bind(exc.lab_id)
        .bind(exc.requester_id)
        .fetch_optional(&mut *tx)
        .await?;

        if let Some(eid) = existing {
            sqlx::query(
                "UPDATE public.lab_access_roster \
                 SET valid_from = LEAST(valid_from, $2), \
                     valid_until = GREATEST(COALESCE(valid_until, $3), $3), \
                     safety_briefed = TRUE, \
                     safety_briefed_at = COALESCE(safety_briefed_at, $4) \
                 WHERE id = $1",
            )
            .bind(eid)
            .bind(exc.start_at)
            .bind(exc.end_at)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query(
                "INSERT INTO public.lab_access_roster \
                 (lab_id, user_id, access_source, safety_briefed, safety_briefed_at, \
                  valid_from, valid_until, granted_by) \
                 VALUES ($1, $2, 'approved_exception', TRUE, $3, $4, $5, $6)",
            )
            .bind(exc.lab_id)
            .bind(exc.requester_id)
            .bind(now)
            .bind(exc.start_at)
            .bind(exc.end_at)
            .bind(auth.user_id)
            .execute(&mut *tx)
            .await?;
        }
    }

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        if approve {
            "lab.exception_approved"
        } else {
            "lab.exception_rejected"
        },
        "lab_exception",
        Some(id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({ "lab_id": exc.lab_id, "decision": new_status, "note": payload.note }),
    )
    .await?;

    let dto = fetch_exception_dto(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(dto))
}

async fn fetch_exception_dto(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
) -> Result<LabExceptionDto, ApiError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        request_code: String,
        lab_id: Uuid,
        lab_code: String,
        lab_name_vi: String,
        lab_name_en: Option<String>,
        room_code: String,
        requester_id: Uuid,
        requester_name: String,
        requester_email: String,
        student_or_staff_id: Option<String>,
        sponsor_lecturer_name: Option<String>,
        justification: String,
        start_at: OffsetDateTime,
        end_at: OffsetDateTime,
        is_after_hours: bool,
        safety_briefed_ack: bool,
        status: String,
        decision_note: Option<String>,
        created_at: OffsetDateTime,
    }

    let r: Row = sqlx::query_as(
        "SELECT lex.id, lex.request_code, lex.lab_id, l.code AS lab_code, \
                l.name_vi AS lab_name_vi, l.name_en AS lab_name_en, \
                r.code AS room_code, lex.requester_id, u.full_name AS requester_name, \
                u.email AS requester_email, u.student_or_staff_id, \
                sp.full_name AS sponsor_lecturer_name, lex.justification, \
                lower(lex.time_range) AS start_at, upper(lex.time_range) AS end_at, \
                lex.is_after_hours, lex.safety_briefed_ack, lex.status::text AS status, \
                lex.decision_note, lex.created_at \
         FROM public.lab_exception_requests lex \
         JOIN public.labs l ON l.id = lex.lab_id \
         JOIN public.rooms r ON r.id = l.room_id \
         JOIN public.users u ON u.id = lex.requester_id \
         LEFT JOIN public.users sp ON sp.id = lex.sponsor_lecturer_id \
         WHERE lex.id = $1",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;

    Ok(LabExceptionDto {
        id: r.id,
        request_code: r.request_code,
        lab_id: r.lab_id,
        lab_code: r.lab_code,
        lab_name_vi: r.lab_name_vi,
        lab_name_en: r.lab_name_en,
        room_code: r.room_code,
        requester_id: r.requester_id,
        requester_name: r.requester_name,
        requester_email: r.requester_email,
        student_or_staff_id: r.student_or_staff_id,
        sponsor_lecturer_name: r.sponsor_lecturer_name,
        justification: r.justification,
        start_at: format_rfc3339(r.start_at),
        end_at: format_rfc3339(r.end_at),
        is_after_hours: r.is_after_hours,
        safety_briefed_ack: r.safety_briefed_ack,
        status: r.status,
        decision_note: r.decision_note,
        created_at: format_rfc3339(r.created_at),
    })
}
