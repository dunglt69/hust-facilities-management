use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use bk_domain::audit::AuditOutcome;
use bk_domain::policy::{PolicyEngine, route_incident};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::auth::random_bytes;
use crate::db::{
    RlsContext, acquire_room_advisory_locks, append_audit_in_tx, begin_rls_tx, set_rls_context,
};
use crate::error::ApiError;
use crate::handlers::bookings::{RecommendRoomsPayload, run_room_recommender};
use crate::handlers::{
    ICT_OFFSET, format_iso_date, format_rfc3339, incident_handler_tier_str, incident_tier_label_vi,
    maintenance_trade_str, parse_building_tier, parse_incident_category,
    parse_incident_handler_tier, parse_incident_severity, parse_incident_status,
    parse_maintenance_trade, parse_rfc3339, today_ict,
};
use crate::middleware::AuthenticatedUser;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize)]
pub struct IncidentDto {
    pub id: Uuid,
    pub ticket_code: String,
    pub room_id: Uuid,
    pub room_code: String,
    pub building_id: Uuid,
    pub building_code: String,
    pub building_tier: String,
    pub has_building_manager: bool,
    pub lab_id: Option<Uuid>,
    pub reporter_name: String,
    pub category: String,
    pub severity: String,
    pub status: String,
    pub title: String,
    pub description: String,
    pub assigned_tier: String,
    pub assigned_tier_label_vi: &'static str,
    pub assigned_trade: String,
    pub duplicate_count: i32,
    pub sla_due_at: String,
    pub auto_degraded_room: bool,
    pub blocks_room: bool,
    pub reported_via_qr: bool,
    pub resolution_note: Option<String>,
    pub created_at: String,
}

#[derive(sqlx::FromRow)]
struct IncidentFullRow {
    id: Uuid,
    ticket_code: String,
    room_id: Uuid,
    room_code: String,
    building_id: Uuid,
    building_code: String,
    building_tier: String,
    has_building_manager: bool,
    lab_id: Option<Uuid>,
    reporter_name: String,
    category: String,
    severity: String,
    status: String,
    title: String,
    description: String,
    assigned_tier: String,
    assigned_trade: String,
    duplicate_count: i32,
    sla_due_at: OffsetDateTime,
    auto_degraded_room: bool,
    blocks_room: bool,
    reported_via_qr: bool,
    resolution_note: Option<String>,
    created_at: OffsetDateTime,
}

fn map_incident(r: IncidentFullRow) -> IncidentDto {
    let label = incident_tier_label_vi(&r.assigned_tier, r.has_building_manager);
    IncidentDto {
        id: r.id,
        ticket_code: r.ticket_code,
        room_id: r.room_id,
        room_code: r.room_code,
        building_id: r.building_id,
        building_code: r.building_code,
        building_tier: r.building_tier,
        has_building_manager: r.has_building_manager,
        lab_id: r.lab_id,
        reporter_name: r.reporter_name,
        category: r.category,
        severity: r.severity,
        status: r.status,
        title: r.title,
        description: r.description,
        assigned_tier: r.assigned_tier,
        assigned_tier_label_vi: label,
        assigned_trade: r.assigned_trade,
        duplicate_count: r.duplicate_count,
        sla_due_at: format_rfc3339(r.sla_due_at),
        auto_degraded_room: r.auto_degraded_room,
        blocks_room: r.blocks_room,
        reported_via_qr: r.reported_via_qr,
        resolution_note: r.resolution_note,
        created_at: format_rfc3339(r.created_at),
    }
}

const INCIDENT_BY_ID_SQL: &str = "\
SELECT fi.id, fi.ticket_code, fi.room_id, r.code AS room_code, \
       fi.building_id, b.code AS building_code, b.governance_tier::text AS building_tier, \
       b.has_building_manager, fi.lab_id, u.full_name AS reporter_name, \
       fi.category::text AS category, fi.severity::text AS severity, \
       fi.status::text AS status, fi.title, fi.description, \
       fi.assigned_tier::text AS assigned_tier, fi.assigned_trade::text AS assigned_trade, \
       fi.duplicate_count, fi.sla_due_at, fi.auto_degraded_room, fi.blocks_room, \
       fi.reported_via_qr, fi.resolution_note, fi.created_at \
FROM public.facility_incidents fi \
JOIN public.rooms r ON r.id = fi.room_id \
JOIN public.buildings b ON b.id = fi.building_id \
JOIN public.users u ON u.id = fi.reporter_id \
WHERE fi.id = $1";

const INCIDENT_LIST_SQL: &str = "\
SELECT fi.id, fi.ticket_code, fi.room_id, r.code AS room_code, \
       fi.building_id, b.code AS building_code, b.governance_tier::text AS building_tier, \
       b.has_building_manager, fi.lab_id, u.full_name AS reporter_name, \
       fi.category::text AS category, fi.severity::text AS severity, \
       fi.status::text AS status, fi.title, fi.description, \
       fi.assigned_tier::text AS assigned_tier, fi.assigned_trade::text AS assigned_trade, \
       fi.duplicate_count, fi.sla_due_at, fi.auto_degraded_room, fi.blocks_room, \
       fi.reported_via_qr, fi.resolution_note, fi.created_at \
FROM public.facility_incidents fi \
JOIN public.rooms r ON r.id = fi.room_id \
JOIN public.buildings b ON b.id = fi.building_id \
JOIN public.users u ON u.id = fi.reporter_id \
WHERE ($1::text IS NULL OR fi.status::text = $1) \
  AND ($2::text IS NULL OR fi.severity::text = $2) \
  AND ($3::text IS NULL OR fi.category::text = $3) \
  AND ($4::text IS NULL OR UPPER(b.code) = UPPER($4)) \
  AND ($5::text IS NULL OR fi.assigned_tier::text = $5) \
  AND ($6::text IS NULL OR UPPER(r.code) = UPPER($6)) \
ORDER BY (fi.status IN ('open', 'triaged', 'in_progress', 'escalated_csvc')) DESC, \
         fi.created_at DESC \
LIMIT 200";

async fn fetch_incident_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
) -> Result<IncidentDto, ApiError> {
    let row: IncidentFullRow = sqlx::query_as(INCIDENT_BY_ID_SQL)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| ApiError::not_found("Không tìm thấy phiếu sự cố cơ sở vật chất"))?;
    Ok(map_incident(row))
}

// The caller holds the room lock and has authorized an incident state change.
async fn refresh_incident_room_status(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    caller: &RlsContext,
    room_id: Uuid,
    now: OffsetDateTime,
) -> Result<(), ApiError> {
    set_rls_context(tx, &RlsContext::system_worker()).await?;
    sqlx::query(
        "WITH impact AS (
            SELECT COALESCE(bool_or(blocks_room), FALSE) AS blocked,
                   COALESCE(bool_or(auto_degraded_room), FALSE) AS degraded
            FROM public.facility_incidents
            WHERE room_id = $1 AND room_impact_confirmed
              AND status IN ('open', 'triaged', 'in_progress', 'escalated_csvc')
        )
        UPDATE public.rooms AS r
        SET incident_base_status = CASE WHEN (i.blocked OR i.degraded) AND r.status <> 'closed'
                THEN COALESCE(r.incident_base_status, r.status) END,
            status = CASE
                WHEN r.status = 'closed' THEN r.status
                WHEN COALESCE(r.incident_base_status, r.status) = 'maintenance' OR i.blocked
                    THEN 'maintenance'::public.room_status
                WHEN COALESCE(r.incident_base_status, r.status) = 'degraded' OR i.degraded
                    THEN 'degraded'::public.room_status
                ELSE COALESCE(r.incident_base_status, r.status)
            END,
            updated_at = $2
        FROM impact AS i
        WHERE r.id = $1 AND (r.incident_base_status IS NOT NULL OR i.blocked OR i.degraded)",
    )
    .bind(room_id)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    set_rls_context(tx, caller).await?;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct ListIncidentsQuery {
    pub status: Option<String>,
    pub severity: Option<String>,
    pub category: Option<String>,
    pub building: Option<String>,
    pub assigned_tier: Option<String>,
    pub room_code: Option<String>,
}

/// `GET /api/v1/incidents`
pub async fn list_incidents(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<ListIncidentsQuery>,
) -> Result<Json<Value>, ApiError> {
    let mut tx = begin_rls_tx(&state.pool, &auth.rls_context()).await?;

    let rows: Vec<IncidentFullRow> = sqlx::query_as(INCIDENT_LIST_SQL)
        .bind(q.status.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(q.severity.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(q.category.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(q.building.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(q.assigned_tier.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(q.room_code.as_deref().filter(|s| !s.trim().is_empty()))
        .fetch_all(&mut *tx)
        .await?;

    tx.commit().await?;

    let incidents: Vec<IncidentDto> = rows.into_iter().map(map_incident).collect();
    Ok(Json(json!({ "incidents": incidents })))
}

#[derive(Debug, Deserialize)]
pub struct CreateIncidentPayload {
    pub room_code: Option<String>,
    pub qr_token: Option<String>,
    pub category: String,
    pub severity: Option<String>,
    pub title: String,
    #[serde(default)]
    pub description: String,
}

/// `POST /api/v1/incidents` — QR or form report, 24h dedup, 4-tier HUST router, auto-degrade.
pub async fn create_incident(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(payload): Json<CreateIncidentPayload>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let category = parse_incident_category(&payload.category).ok_or_else(|| {
        ApiError::bad_request(
            "validation_failed",
            format!("Danh mục sự cố không hợp lệ: '{}'", payload.category),
        )
    })?;
    let severity = match payload.severity.as_deref() {
        Some(s) if !s.trim().is_empty() => parse_incident_severity(s).ok_or_else(|| {
            ApiError::bad_request(
                "validation_failed",
                format!("Mức độ sự cố không hợp lệ: '{s}'"),
            )
        })?,
        _ => category.default_severity(),
    };
    let title = payload.title.trim();
    if title.len() < 3 {
        return Err(ApiError::bad_request(
            "validation_failed",
            "Tiêu đề phản ánh sự cố phải có ít nhất 3 ký tự.",
        ));
    }

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    #[derive(sqlx::FromRow)]
    struct RoomLookup {
        id: Uuid,
        code: String,
        building_id: Uuid,
        building_code: String,
        building_tier: String,
        has_building_manager: bool,
        lab_id: Option<Uuid>,
    }

    let reported_via_qr = payload
        .qr_token
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty());

    let room: RoomLookup = if let Some(ref qr) = payload.qr_token
        && !qr.trim().is_empty()
    {
        sqlx::query_as(
            "SELECT r.id, r.code, b.id AS building_id, b.code AS building_code, \
                    b.governance_tier::text AS building_tier, b.has_building_manager, \
                    l.id AS lab_id \
             FROM public.rooms r \
             JOIN public.buildings b ON b.id = r.building_id \
             LEFT JOIN public.labs l ON l.room_id = r.id \
             WHERE r.qr_hmac_token = $1",
        )
        .bind(qr.trim())
        .fetch_optional(&mut *tx)
        .await?
    } else if let Some(ref rc) = payload.room_code {
        sqlx::query_as(
            "SELECT r.id, r.code, b.id AS building_id, b.code AS building_code, \
                    b.governance_tier::text AS building_tier, b.has_building_manager, \
                    l.id AS lab_id \
             FROM public.rooms r \
             JOIN public.buildings b ON b.id = r.building_id \
             LEFT JOIN public.labs l ON l.room_id = r.id \
             WHERE UPPER(r.code) = UPPER($1)",
        )
        .bind(rc.trim())
        .fetch_optional(&mut *tx)
        .await?
    } else {
        None
    }
    .ok_or_else(|| ApiError::not_found("Không tìm thấy phòng học theo mã phòng hoặc mã QR"))?;

    let route = route_incident(
        parse_building_tier(&room.building_tier),
        room.has_building_manager,
        room.lab_id.is_some(),
        category,
        severity,
    );

    acquire_room_advisory_locks(&mut tx, &[room.id]).await?;
    let now = OffsetDateTime::now_utc();
    let cutoff = now - Duration::hours(24);

    // Check active duplicate within 24h across all reporters using narrow system_worker lookup
    set_rls_context(&mut tx, &RlsContext::system_worker()).await?;
    let existing_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM public.facility_incidents \
         WHERE room_id = $1 AND category = $2::public.incident_category \
           AND status IN ('open', 'triaged', 'in_progress', 'escalated_csvc') \
           AND created_at >= $3 \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(room.id)
    .bind(&payload.category)
    .bind(cutoff)
    .fetch_optional(&mut *tx)
    .await?;

    if let Some(dup_id) = existing_id {
        sqlx::query(
            "UPDATE public.facility_incidents \
             SET duplicate_count = duplicate_count + 1, updated_at = $2 \
             WHERE id = $1",
        )
        .bind(dup_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        append_audit_in_tx(
            &mut tx,
            &state.audit_signer,
            &rls_ctx,
            Some(auth.user_id),
            auth.primary_role.as_str(),
            "incident.deduplicated",
            "facility_incident",
            Some(dup_id),
            AuditOutcome::Success,
            Some(auth.client_meta.ip_hash),
            json!({ "room_code": &room.code, "category": &payload.category }),
        )
        .await?;

        let inc = sqlx::query_as::<_, IncidentFullRow>(INCIDENT_BY_ID_SQL)
            .bind(dup_id)
            .fetch_optional(&mut *tx)
            .await?
            .map(map_incident);
        tx.commit().await?;
        return Ok((
            StatusCode::OK,
            Json(json!({
                "merged_duplicate": true,
                "route_reason_vi": route.route_reason_vi,
                "incident": inc
            })),
        ));
    }

    // Restore caller RLS for INSERT (fi_insert allows any authenticated reporter)
    set_rls_context(&mut tx, &rls_ctx).await?;

    let ticket_code = format!("INC-2026-{}", hex::encode_upper(random_bytes::<3>()?));
    let sla_due_at = now + Duration::minutes(route.sla_minutes);
    let tier_str = incident_handler_tier_str(route.assigned_tier);
    let trade_str = maintenance_trade_str(route.assigned_trade);
    let sev_str = match severity {
        bk_domain::policy::IncidentSeverity::Low => "low",
        bk_domain::policy::IncidentSeverity::Medium => "medium",
        bk_domain::policy::IncidentSeverity::High => "high",
        bk_domain::policy::IncidentSeverity::Critical => "critical",
    };

    let inc_id: Uuid = sqlx::query_scalar(
        "INSERT INTO public.facility_incidents \
         (ticket_code, room_id, building_id, lab_id, reporter_id, category, severity, status, \
          title, description, assigned_tier, assigned_trade, duplicate_count, sla_due_at, \
          auto_degraded_room, blocks_room, reported_via_qr) \
         VALUES ($1, $2, $3, $4, $5, $6::public.incident_category, $7::public.incident_severity, 'open', \
                 $8, $9, $10::public.incident_handler_tier, $11::public.maintenance_trade, 1, $12, \
                 $13, $14, $15) \
         RETURNING id",
    )
    .bind(&ticket_code)
    .bind(room.id)
    .bind(room.building_id)
    .bind(room.lab_id)
    .bind(auth.user_id)
    .bind(&payload.category)
    .bind(sev_str)
    .bind(title)
    .bind(payload.description.trim())
    .bind(tier_str)
    .bind(trade_str)
    .bind(sla_due_at)
    .bind(route.auto_degrade_room)
    .bind(route.blocks_room)
    .bind(reported_via_qr)
    .fetch_one(&mut *tx)
    .await?;

    // Operational room changes require an authorized triage decision.
    if PolicyEngine::can_triage_incident(
        &auth.actor,
        room.building_id,
        room.lab_id,
        route.assigned_tier,
        route.assigned_trade,
    ) {
        sqlx::query(
            "UPDATE public.facility_incidents SET room_impact_confirmed = TRUE WHERE id = $1",
        )
        .bind(inc_id)
        .execute(&mut *tx)
        .await?;
        refresh_incident_room_status(&mut tx, &rls_ctx, room.id, now).await?;
    }

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "incident.created",
        "facility_incident",
        Some(inc_id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({
            "ticket_code": &ticket_code,
            "room_code": &room.code,
            "building_code": &room.building_code,
            "assigned_tier": tier_str,
            "assigned_trade": trade_str,
            "auto_degraded_room": route.auto_degrade_room,
            "blocks_room": route.blocks_room
        }),
    )
    .await?;

    let inc = fetch_incident_in_tx(&mut tx, inc_id).await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "merged_duplicate": false,
            "route_reason_vi": route.route_reason_vi,
            "incident": inc
        })),
    ))
}

#[derive(Debug, Deserialize)]
pub struct PatchIncidentStatusPayload {
    pub status: String,
    pub resolution_note: Option<String>,
}

/// `PATCH /api/v1/incidents/{id}/status`
pub async fn patch_incident_status(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(payload): Json<PatchIncidentStatusPayload>,
) -> Result<Json<IncidentDto>, ApiError> {
    if parse_incident_status(&payload.status).is_none() {
        return Err(ApiError::bad_request(
            "validation_failed",
            format!("Trạng thái sự cố không hợp lệ: '{}'", payload.status),
        ));
    }

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    let room_id: Uuid =
        sqlx::query_scalar("SELECT room_id FROM public.facility_incidents WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| ApiError::not_found("Không tìm thấy phiếu sự cố"))?;
    acquire_room_advisory_locks(&mut tx, &[room_id]).await?;

    #[derive(sqlx::FromRow)]
    struct Row {
        room_id: Uuid,
        building_id: Uuid,
        lab_id: Option<Uuid>,
        assigned_tier: String,
        assigned_trade: String,
    }
    let cur: Row = sqlx::query_as(
        "SELECT room_id, building_id, lab_id, assigned_tier::text AS assigned_tier, \
                assigned_trade::text AS assigned_trade \
         FROM public.facility_incidents WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("Không tìm thấy phiếu sự cố"))?;

    let tier = parse_incident_handler_tier(&cur.assigned_tier);
    let trade = parse_maintenance_trade(&cur.assigned_trade)
        .unwrap_or(bk_domain::policy::MaintenanceTrade::AllTrades);

    if !PolicyEngine::can_triage_incident(&auth.actor, cur.building_id, cur.lab_id, tier, trade) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Bạn không có thẩm quyền cập nhật xử lý sự cố tại khu vực/chuyên môn này.",
        ));
    }

    let now = OffsetDateTime::now_utc();
    let new_status = payload.status.trim();
    let is_resolved = matches!(new_status, "resolved" | "closed");
    let resolved_at = if is_resolved { Some(now) } else { None };
    let new_tier = if new_status == "escalated_csvc" {
        "facilities_manager"
    } else {
        cur.assigned_tier.as_str()
    };

    sqlx::query(
        "UPDATE public.facility_incidents \
         SET status = $2::public.incident_status, \
             assigned_tier = $3::public.incident_handler_tier, \
             resolution_note = COALESCE($4, resolution_note), \
             resolved_at = CASE WHEN $5::timestamptz IS NULL THEN NULL ELSE COALESCE(resolved_at, $5) END, \
             room_impact_confirmed = TRUE, \
             assigned_to = COALESCE(assigned_to, $6), \
             updated_at = $7 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(new_status)
    .bind(new_tier)
    .bind(payload.resolution_note.as_deref())
    .bind(resolved_at)
    .bind(auth.user_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    refresh_incident_room_status(&mut tx, &rls_ctx, cur.room_id, now).await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "incident.status_updated",
        "facility_incident",
        Some(id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({ "status": new_status, "resolution_note": payload.resolution_note }),
    )
    .await?;

    let dto = fetch_incident_in_tx(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(dto))
}

/// `POST /api/v1/incidents/{id}/relocate-preview`
pub async fn relocate_preview(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let mut tx = begin_rls_tx(&state.pool, &auth.rls_context()).await?;

    #[derive(sqlx::FromRow)]
    struct IncRoom {
        room_id: Uuid,
        room_code: String,
        building_code: String,
        capacity: i32,
    }
    let src: IncRoom = sqlx::query_as(
        "SELECT fi.room_id, r.code AS room_code, b.code AS building_code, r.effective_capacity AS capacity \
         FROM public.facility_incidents fi \
         JOIN public.rooms r ON r.id = fi.room_id \
         JOIN public.buildings b ON b.id = fi.building_id \
         WHERE fi.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("Không tìm thấy phiếu sự cố"))?;

    let now = OffsetDateTime::now_utc();
    #[derive(sqlx::FromRow)]
    struct AllocRow {
        id: Uuid,
        title: String,
        start_at: OffsetDateTime,
        end_at: OffsetDateTime,
        attendees: Option<i32>,
    }
    let allocs: Vec<AllocRow> = sqlx::query_as(
        "SELECT ra.id, ra.title, lower(ra.time_range) AS start_at, upper(ra.time_range) AS end_at, \
                br.attendee_count AS attendees \
         FROM public.room_allocations ra \
         LEFT JOIN public.booking_requests br ON br.id = ra.booking_request_id \
         WHERE ra.room_id = $1 \
           AND ra.status IN ('active', 'checked_in') \
           AND upper(ra.time_range) > $2 \
         ORDER BY lower(ra.time_range) ASC LIMIT 10",
    )
    .bind(src.room_id)
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let (target_date, start_min, end_min, attendees) = if let Some(first) = allocs.first() {
        let s_ict = first.start_at.to_offset(ICT_OFFSET);
        let e_ict = first.end_at.to_offset(ICT_OFFSET);
        let sm = (i16::from(s_ict.hour()) * 60 + i16::from(s_ict.minute())).clamp(0, 1438);
        let em = (i16::from(e_ict.hour()) * 60 + i16::from(e_ict.minute())).clamp(sm + 1, 1440);
        let att = first.attendees.unwrap_or(src.capacity.min(60)).max(10) as u32;
        (format_iso_date(s_ict.date()), sm, em, att)
    } else {
        (
            format_iso_date(today_ict()),
            405,
            550,
            u32::try_from(src.capacity.clamp(10, 80)).unwrap_or(45),
        )
    };

    let rec_val = run_room_recommender(
        &state,
        &RecommendRoomsPayload {
            anchor_building_code: src.building_code.clone(),
            purpose: Some("makeup_class".to_owned()),
            date: Some(target_date),
            week: None,
            start_min,
            end_min,
            attendees,
            required_equipment: vec!["projector".to_owned()],
            preferred_equipment: vec!["ac".to_owned()],
            max_walk_minutes: Some(10.0),
            preset: Some("fault_relocation".to_owned()),
            limit: Some(8),
            exclude_room_id: Some(src.room_id),
        },
    )
    .await?;

    let impacted_allocations: Vec<Value> = allocs
        .into_iter()
        .map(|a| {
            json!({
                "allocation_id": a.id,
                "title": a.title,
                "start_at": format_rfc3339(a.start_at),
                "end_at": format_rfc3339(a.end_at),
                "attendees": a.attendees.unwrap_or(src.capacity)
            })
        })
        .collect();

    Ok(Json(json!({
        "incident_id": id,
        "source_room_code": src.room_code,
        "source_building_code": src.building_code,
        "impacted_allocations": impacted_allocations,
        "suggested_rooms": rec_val.get("ranked").cloned().unwrap_or_else(|| json!([]))
    })))
}

#[derive(Debug, Deserialize)]
pub struct RelocateCommitPayload {
    pub allocation_id: Option<Uuid>,
    pub target_room_id: Uuid,
    pub title: Option<String>,
    pub start_at: Option<String>,
    pub end_at: Option<String>,
}

/// `POST /api/v1/incidents/{id}/relocate-commit`
pub async fn relocate_commit(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(payload): Json<RelocateCommitPayload>,
) -> Result<Json<Value>, ApiError> {
    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    #[derive(sqlx::FromRow)]
    struct IncRow {
        room_id: Uuid,
        room_code: String,
        building_id: Uuid,
        lab_id: Option<Uuid>,
        assigned_tier: String,
        assigned_trade: String,
    }
    let inc: IncRow = sqlx::query_as(
        "SELECT fi.room_id, r.code AS room_code, fi.building_id, fi.lab_id, \
                fi.assigned_tier::text AS assigned_tier, fi.assigned_trade::text AS assigned_trade \
         FROM public.facility_incidents fi \
         JOIN public.rooms r ON r.id = fi.room_id \
         WHERE fi.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("Không tìm thấy phiếu sự cố"))?;

    let tier = parse_incident_handler_tier(&inc.assigned_tier);
    let trade = parse_maintenance_trade(&inc.assigned_trade)
        .unwrap_or(bk_domain::policy::MaintenanceTrade::AllTrades);
    if !PolicyEngine::can_triage_incident(&auth.actor, inc.building_id, inc.lab_id, tier, trade) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Bạn không có quyền xác nhận dời phòng khẩn cấp cho sự cố này.",
        ));
    }

    if inc.room_id == payload.target_room_id {
        return Err(ApiError::bad_request(
            "validation_failed",
            "Phòng thay thế phải khác phòng gặp sự cố.",
        ));
    }
    acquire_room_advisory_locks(&mut tx, &[inc.room_id, payload.target_room_id]).await?;
    // Reread under the lock used by incident status changes.
    let (tier, trade, status): (String, String, String) = sqlx::query_as(
        "SELECT assigned_tier::text, assigned_trade::text, status::text
         FROM public.facility_incidents WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("Không tìm thấy phiếu sự cố"))?;
    let tier = parse_incident_handler_tier(&tier);
    let trade =
        parse_maintenance_trade(&trade).unwrap_or(bk_domain::policy::MaintenanceTrade::AllTrades);
    if !PolicyEngine::can_triage_incident(&auth.actor, inc.building_id, inc.lab_id, tier, trade) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Bạn không có quyền xác nhận dời phòng cho sự cố này.",
        ));
    }
    if matches!(status.as_str(), "resolved" | "closed") {
        return Err(ApiError::conflict(
            "invalid_state_transition",
            "Sự cố đã kết thúc.",
        ));
    }

    let (to_room_code, to_kind, to_bookable, to_status): (String, String, bool, String) =
        sqlx::query_as(
            "SELECT code, kind::text, is_bookable, status::text FROM public.rooms WHERE id = $1",
        )
        .bind(payload.target_room_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ApiError::not_found("Không tìm thấy phòng thay thế"))?;
    if to_kind == "lab" || !to_bookable {
        return Err(ApiError::unprocessable(
            "lab_not_bookable",
            "Phòng này không thể đặt.",
        ));
    }
    if matches!(to_status.as_str(), "maintenance" | "closed") {
        return Err(ApiError::conflict(
            "room_conflict",
            "Phòng thay thế không hoạt động.",
        ));
    }

    let now = OffsetDateTime::now_utc();
    let relocated_allocation_id: Uuid = if let Some(alloc_id) = payload.allocation_id {
        let (start_at, end_at): (OffsetDateTime, OffsetDateTime) = sqlx::query_as(
            "SELECT lower(time_range), upper(time_range) FROM public.room_allocations
             WHERE id = $1 AND room_id = $2 AND status IN ('active', 'checked_in') FOR UPDATE",
        )
        .bind(alloc_id)
        .bind(inc.room_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            ApiError::not_found("Không tìm thấy lịch đang hoạt động của phòng gặp sự cố.")
        })?;
        super::bookings::ensure_timetable_available(
            &mut tx,
            payload.target_room_id,
            start_at,
            end_at,
        )
        .await?;
        let affected = sqlx::query(
            "UPDATE public.room_allocations \
             SET room_id = $2, relocated_from_room_id = $3, relocation_incident_id = $4, updated_at = $5 \
             WHERE id = $1 AND room_id = $3 AND status IN ('active', 'checked_in')",
        )
        .bind(alloc_id)
        .bind(payload.target_room_id)
        .bind(inc.room_id)
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        if affected.rows_affected() != 1 {
            return Err(ApiError::conflict(
                "room_conflict",
                "Lịch phòng đã thay đổi.",
            ));
        }
        alloc_id
    } else {
        let start_at = match payload.start_at.as_deref() {
            Some(s) => parse_rfc3339(s)?,
            None => now,
        };
        let end_at = match payload.end_at.as_deref() {
            Some(e) => parse_rfc3339(e)?,
            None => start_at + Duration::hours(2),
        };
        super::bookings::ensure_timetable_available(
            &mut tx,
            payload.target_room_id,
            start_at,
            end_at,
        )
        .await?;
        let title = payload
            .title
            .as_deref()
            .filter(|s| s.trim().len() >= 2)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Dời phòng sự cố {} -> {to_room_code}", inc.room_code));

        sqlx::query_scalar(
            "INSERT INTO public.room_allocations \
             (room_id, owner_id, purpose, title, time_range, priority_rank, status, \
              relocated_from_room_id, relocation_incident_id) \
             VALUES ($1, $2, 'makeup_class', $3, tstzrange($4, $5, '[)'), 2, 'active', $6, $7) \
             RETURNING id",
        )
        .bind(payload.target_room_id)
        .bind(auth.user_id)
        .bind(&title)
        .bind(start_at)
        .bind(end_at)
        .bind(inc.room_id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?
    };

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "incident.room_relocated",
        "facility_incident",
        Some(id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({
            "relocated_allocation_id": relocated_allocation_id,
            "from_room_code": &inc.room_code,
            "to_room_code": &to_room_code
        }),
    )
    .await?;

    tx.commit().await?;

    Ok(Json(json!({
        "relocated_allocation_id": relocated_allocation_id,
        "from_room_code": inc.room_code,
        "to_room_code": to_room_code,
        "incident_id": id
    })))
}
