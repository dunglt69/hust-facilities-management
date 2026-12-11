use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use bk_domain::audit::AuditOutcome;
use bk_domain::policy::{BookingPurpose, BuildingGovernanceTier, HustRole, PolicyEngine};
use bk_domain::recommender::{RoomCandidateInput, RoomRecommendationRequest, recommend_rooms};
use bk_domain::time_slots::weekday_to_hust_dow;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::{Duration, OffsetDateTime, Time};
use uuid::Uuid;

use crate::auth::random_bytes;
use crate::db::{
    RlsContext, acquire_room_advisory_locks, append_audit_in_tx, begin_rls_tx, set_rls_context,
};
use crate::error::ApiError;
use crate::handlers::timetable::TIMETABLE_LOCK_NAMESPACE;
use crate::handlers::{
    ICT_OFFSET, booking_purpose_str, compute_week_for_date, extract_equipment_tags, format_rfc3339,
    ict_date_min_to_utc, parse_booking_purpose, parse_building_tier, parse_iso_date, parse_rfc3339,
    parse_room_kind, parse_room_status, parse_weight_preset, resolve_query_window,
};
use crate::middleware::AuthenticatedUser;
use crate::state::AppState;

const BOOKING_QUOTA_LOCK_NAMESPACE: i32 = 5;

fn is_booking_after_hours(start_at: OffsetDateTime, end_at: OffsetDateTime) -> bool {
    let start = start_at.to_offset(ICT_OFFSET);
    let end = end_at.to_offset(ICT_OFFSET);
    start.date() != end.date()
        || weekday_to_hust_dow(start.weekday()) >= 7
        || end.time() > time::macros::time!(18:00)
}

fn needs_broader_endorsement(
    attendee_count: i32,
    has_external_guests: bool,
    after_hours: bool,
    start_at: OffsetDateTime,
    end_at: OffsetDateTime,
) -> bool {
    attendee_count >= 100
        || has_external_guests
        || after_hours
        || is_booking_after_hours(start_at, end_at)
}

fn quota_week(start_at: OffsetDateTime) -> (OffsetDateTime, OffsetDateTime) {
    let start = start_at.to_offset(ICT_OFFSET);
    let monday =
        start.date() - Duration::days(i64::from(start.weekday().number_days_from_monday()));
    let opens = monday.with_time(Time::MIDNIGHT).assume_offset(ICT_OFFSET);
    (opens, opens + Duration::weeks(1))
}

/// Check the same timetable used by availability while excluding concurrent timetable replacement.
pub(crate) async fn ensure_timetable_available(
    tx: &mut Transaction<'_, Postgres>,
    room_id: Uuid,
    start_at: OffsetDateTime,
    end_at: OffsetDateTime,
) -> Result<(), ApiError> {
    if end_at <= start_at || end_at - start_at > Duration::weeks(1) {
        return Err(ApiError::bad_request(
            "invalid_time_range",
            "Khoảng thời gian đặt phòng không hợp lệ.",
        ));
    }

    sqlx::query("SELECT pg_advisory_xact_lock_shared($1, 0)")
        .bind(TIMETABLE_LOCK_NAMESPACE)
        .execute(&mut **tx)
        .await?;

    let end_date = end_at.to_offset(ICT_OFFSET).date();
    let mut date = start_at.to_offset(ICT_OFFSET).date();
    loop {
        let day_start = date.with_time(Time::MIDNIGHT).assume_offset(ICT_OFFSET);
        let conflict: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM public.tkb_schedules \
             WHERE room_id = $1 AND day_of_week = $2 AND $3 = ANY(weeks) \
               AND $4::timestamptz + start_min * interval '1 minute' < $6 \
               AND $4::timestamptz + end_min * interval '1 minute' > $5)",
        )
        .bind(room_id)
        .bind(weekday_to_hust_dow(date.weekday()))
        .bind(compute_week_for_date(date))
        .bind(day_start)
        .bind(start_at.max(day_start))
        .bind(end_at.min(day_start + Duration::days(1)))
        .fetch_one(&mut **tx)
        .await?;
        if conflict {
            return Err(ApiError::conflict(
                "room_conflict",
                "Phòng đã có lớp học trong thời gian yêu cầu.",
            ));
        }
        if date == end_date {
            break;
        }
        date = date.next_day().ok_or_else(|| {
            ApiError::bad_request("invalid_time_range", "Ngày đặt phòng ngoài phạm vi.")
        })?;
    }
    Ok(())
}

async fn ensure_bookable_room_state(
    tx: &mut Transaction<'_, Postgres>,
    room_id: Uuid,
) -> Result<(), ApiError> {
    let (kind, bookable, status): (String, bool, String) = sqlx::query_as(
        "SELECT kind::text, is_bookable, status::text FROM public.rooms WHERE id = $1 FOR SHARE",
    )
    .bind(room_id)
    .fetch_one(&mut **tx)
    .await?;
    PolicyEngine::validate_room_bookable(parse_room_kind(&kind), bookable)?;
    if matches!(status.as_str(), "maintenance" | "closed") {
        return Err(ApiError::conflict(
            "room_conflict",
            "Phòng hiện đang bảo trì hoặc đóng cửa.",
        ));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct RecommendRoomsPayload {
    pub anchor_building_code: String,
    pub purpose: Option<String>,
    pub date: Option<String>,
    pub week: Option<i16>,
    pub start_min: i16,
    pub end_min: i16,
    pub attendees: u32,
    #[serde(default)]
    pub required_equipment: Vec<String>,
    #[serde(default)]
    pub preferred_equipment: Vec<String>,
    pub max_walk_minutes: Option<f64>,
    pub preset: Option<String>,
    pub limit: Option<usize>,
    pub exclude_room_id: Option<Uuid>,
}

/// Shared Pareto/OSM recommender runner used by both `POST /api/v1/recommendations/rooms`
/// and `POST /api/v1/incidents/{id}/relocate-preview`.
pub async fn run_room_recommender(
    state: &AppState,
    req: &RecommendRoomsPayload,
) -> Result<Value, ApiError> {
    let win = resolve_query_window(
        req.date.as_deref(),
        req.week,
        None,
        Some(req.start_min),
        Some(req.end_min),
    )?;
    let win_start_utc = ict_date_min_to_utc(win.date, win.start_min)?;
    let win_end_utc = ict_date_min_to_utc(win.date, win.end_min)?;

    let mut tx = begin_rls_tx(&state.pool, &RlsContext::system_worker()).await?;

    let anchor_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM public.buildings WHERE UPPER(code) = UPPER($1)")
            .bind(req.anchor_building_code.trim())
            .fetch_optional(&mut *tx)
            .await?;

    let walk_rows: Vec<(Uuid, f64)> = if let Some(aid) = anchor_id {
        sqlx::query_as(
            "SELECT to_building_id, walk_minutes \
             FROM public.v_building_walk_times_symmetric \
             WHERE from_building_id = $1",
        )
        .bind(aid)
        .fetch_all(&mut *tx)
        .await?
    } else {
        Vec::new()
    };
    let walk_map: HashMap<Uuid, f64> = walk_rows.into_iter().collect();

    #[derive(sqlx::FromRow)]
    struct CandRow {
        id: Uuid,
        code: String,
        building_id: Uuid,
        building_code: String,
        building_tier: String,
        has_elevator: bool,
        kind: String,
        status: String,
        effective_capacity: i32,
        floor: i16,
        equipment: Value,
    }

    let rooms: Vec<CandRow> = sqlx::query_as(
        "SELECT r.id, r.code, r.building_id, b.code AS building_code, \
                b.governance_tier::text AS building_tier, b.has_elevator, \
                r.kind::text AS kind, r.status::text AS status, \
                r.effective_capacity, r.floor, r.equipment \
         FROM public.rooms r \
         JOIN public.buildings b ON b.id = r.building_id \
         WHERE r.is_bookable = TRUE AND r.kind <> 'lab'",
    )
    .fetch_all(&mut *tx)
    .await?;

    let timetable_busy: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT room_id FROM public.tkb_schedules \
         WHERE room_id IS NOT NULL \
           AND day_of_week = $1 \
           AND $2 = ANY(weeks) \
           AND start_min < $4 AND end_min > $3",
    )
    .bind(win.day_of_week)
    .bind(win.week)
    .bind(win.start_min)
    .bind(win.end_min)
    .fetch_all(&mut *tx)
    .await?;

    let alloc_busy: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT room_id FROM public.room_allocations \
         WHERE status IN ('active', 'checked_in') \
           AND time_range && tstzrange($1, $2, '[)')",
    )
    .bind(win_start_utc)
    .bind(win_end_utc)
    .fetch_all(&mut *tx)
    .await?;

    let inc_counts: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT room_id, COUNT(*)::bigint \
         FROM public.facility_incidents \
         WHERE status IN ('open', 'triaged', 'in_progress', 'escalated_csvc') \
         GROUP BY room_id",
    )
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let mut busy_set: HashSet<Uuid> =
        HashSet::with_capacity(timetable_busy.len() + alloc_busy.len());
    busy_set.extend(timetable_busy);
    busy_set.extend(alloc_busy);
    if let Some(ex) = req.exclude_room_id {
        busy_set.insert(ex);
    }
    let inc_map: HashMap<Uuid, u32> = inc_counts
        .into_iter()
        .map(|(rid, c)| (rid, u32::try_from(c.max(0)).unwrap_or(0)))
        .collect();

    let candidates: Vec<RoomCandidateInput> = rooms
        .into_iter()
        .filter(|r| !busy_set.contains(&r.id))
        .map(|r| {
            let walk_minutes = if Some(r.building_id) == anchor_id {
                0.0
            } else {
                walk_map.get(&r.building_id).copied().unwrap_or(6.0)
            };
            RoomCandidateInput {
                room_id: r.id,
                room_code: r.code,
                building_code: r.building_code,
                building_tier: parse_building_tier(&r.building_tier),
                room_kind: parse_room_kind(&r.kind),
                status: parse_room_status(&r.status),
                effective_capacity: u32::try_from(r.effective_capacity.max(0)).unwrap_or(0),
                floor: r.floor,
                has_elevator: r.has_elevator,
                walk_minutes,
                equipment_tags: extract_equipment_tags(&r.equipment),
                open_incident_count: inc_map.get(&r.id).copied().unwrap_or(0),
            }
        })
        .collect();

    let purpose = req
        .purpose
        .as_deref()
        .and_then(parse_booking_purpose)
        .unwrap_or(BookingPurpose::MakeupClass);
    let preset = parse_weight_preset(req.preset.as_deref());
    let domain_req = RoomRecommendationRequest {
        purpose,
        attendees: req.attendees.max(1),
        required_equipment: req.required_equipment.clone(),
        preferred_equipment: req.preferred_equipment.clone(),
        max_walk_minutes: req.max_walk_minutes.unwrap_or(10.0),
        preset,
        ..Default::default()
    };

    let mut out = recommend_rooms(&candidates, &domain_req);
    let limit = req.limit.unwrap_or(10).clamp(1, 50);
    out.ranked.truncate(limit);

    Ok(json!({
        "anchor_building_code": req.anchor_building_code.to_ascii_uppercase(),
        "pareto_shell_1_size": out.pareto_shell_1_size,
        "stability_radius_l1": (out.stability_radius_l1 * 1000.0).round() / 1000.0,
        "vikor_near_tie_top2": out.vikor_near_tie_top2,
        "filtered_out_count": out.filtered_out_count,
        "effective_weights": out.effective_weights,
        "ranked": out.ranked
    }))
}

/// `POST /api/v1/recommendations/rooms`
pub async fn recommend_rooms_handler(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
    Json(payload): Json<RecommendRoomsPayload>,
) -> Result<Json<Value>, ApiError> {
    let resp = run_room_recommender(&state, &payload).await?;
    Ok(Json(resp))
}

#[derive(Debug, Deserialize)]
pub struct ListBookingsQuery {
    pub status: Option<String>,
    pub purpose: Option<String>,
    pub room_code: Option<String>,
    pub mine_only: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct BookingDto {
    pub id: Uuid,
    pub request_code: String,
    pub requester_id: Uuid,
    pub requester_name: String,
    pub requester_email: String,
    pub room_id: Uuid,
    pub room_code: String,
    pub building_code: String,
    pub building_tier: String,
    pub has_building_manager: bool,
    pub purpose: String,
    pub title: String,
    pub description: Option<String>,
    pub start_at: String,
    pub end_at: String,
    pub attendee_count: i32,
    pub member_mssvs: Vec<String>,
    pub club_id: Option<Uuid>,
    pub club_name_vi: Option<String>,
    pub club_name_en: Option<String>,
    pub section_code: Option<String>,
    pub requires_endorsement: bool,
    pub status: String,
    pub endorsed_by_name: Option<String>,
    pub endorsed_at: Option<String>,
    pub reviewed_by_name: Option<String>,
    pub reviewed_at: Option<String>,
    pub decision_reason: Option<String>,
    pub checked_in_at: Option<String>,
    pub checkin_qr_token: Option<String>,
    pub approver_authority_vi: &'static str,
    pub can_endorse: bool,
    pub can_approve: bool,
    pub can_cancel: bool,
    pub can_checkin: bool,
    pub created_at: String,
}

#[derive(sqlx::FromRow)]
struct BookingFullRow {
    id: Uuid,
    request_code: String,
    requester_id: Uuid,
    requester_name: String,
    requester_email: String,
    room_id: Uuid,
    room_code: String,
    building_id: Uuid,
    building_code: String,
    building_tier: String,
    has_building_manager: bool,
    lab_id: Option<Uuid>,
    unit_id: Option<Uuid>,
    purpose: String,
    title: String,
    description: Option<String>,
    start_at: OffsetDateTime,
    end_at: OffsetDateTime,
    attendee_count: i32,
    member_mssvs: Vec<String>,
    club_id: Option<Uuid>,
    club_name_vi: Option<String>,
    club_name_en: Option<String>,
    section_code: Option<String>,
    has_external_guests: bool,
    is_after_hours: bool,
    requires_endorsement: bool,
    status: String,
    endorsed_by: Option<Uuid>,
    endorsed_by_name: Option<String>,
    endorsed_at: Option<OffsetDateTime>,
    reviewed_by_name: Option<String>,
    reviewed_at: Option<OffsetDateTime>,
    decision_reason: Option<String>,
    checked_in_at: Option<OffsetDateTime>,
    checkin_qr_token: Option<String>,
    created_at: OffsetDateTime,
    checkin_building_id: Uuid,
    checkin_is_library: bool,
}

fn approver_authority_label(
    purpose: &str,
    tier: BuildingGovernanceTier,
    has_bm: bool,
    has_lab: bool,
) -> &'static str {
    if purpose == "tqb_group_study" {
        return "Thư viện Tạ Quang Bửu (Tự động duyệt nếu đủ 3–8 MSSV hợp lệ)";
    }
    if has_lab {
        return "Trưởng phòng Lab / Văn phòng Trường";
    }
    match tier {
        BuildingGovernanceTier::StandardLectureHall => {
            "Ban Đào tạo / Ban CSVC (Giảng đường dùng chung chuẩn — không Ban QLTN)"
        }
        BuildingGovernanceTier::GovernedSmartBuilding if has_bm => {
            "Ban QLTN Tòa nhà / Văn phòng Trường / Ban Đào tạo"
        }
        BuildingGovernanceTier::SpecializedLabBuilding if has_bm => {
            "Ban QLTN Tòa nhà / Ban Đào tạo"
        }
        BuildingGovernanceTier::LibraryComplex => "Quản lý Thư viện Tạ Quang Bửu",
        _ => "Ban CSVC / Ban Đào tạo / Văn phòng Trường",
    }
}

fn map_booking_row(r: BookingFullRow, auth: &AuthenticatedUser) -> BookingDto {
    let tier = parse_building_tier(&r.building_tier);
    let authority =
        approver_authority_label(&r.purpose, tier, r.has_building_manager, r.lab_id.is_some());

    let is_large = needs_broader_endorsement(
        r.attendee_count,
        r.has_external_guests,
        r.is_after_hours,
        r.start_at,
        r.end_at,
    );
    let can_endorse = r.status == "pending_endorsement"
        && PolicyEngine::can_endorse_booking(&auth.actor, r.requester_id, r.unit_id, is_large)
            .is_ok();

    let can_approve = r.status == "pending_approval"
        && PolicyEngine::can_approve_booking(
            &auth.actor,
            r.requester_id,
            r.endorsed_by,
            r.requires_endorsement,
            r.building_id,
            tier,
            r.has_building_manager,
            r.lab_id,
            r.unit_id,
        )
        .is_ok();

    let active_status = matches!(
        r.status.as_str(),
        "pending_endorsement" | "pending_approval" | "approved"
    );
    let can_cancel = active_status
        && (r.requester_id == auth.user_id
            || auth.actor.has_role(HustRole::AcademicAffairs)
            || auth.actor.has_role(HustRole::LibraryManager)
            || auth
                .actor
                .has_building_role(HustRole::BuildingManager, r.building_id));

    let can_checkin = r.status == "approved"
        && can_check_in(
            auth,
            r.requester_id,
            r.checkin_building_id,
            r.checkin_is_library,
        );

    let reviewed_by_name = if r.purpose == "tqb_group_study"
        && r.reviewed_by_name.is_none()
        && matches!(r.status.as_str(), "approved" | "checked_in")
    {
        Some("Tự động duyệt TQB".to_owned())
    } else {
        r.reviewed_by_name
    };

    BookingDto {
        id: r.id,
        request_code: r.request_code,
        requester_id: r.requester_id,
        requester_name: r.requester_name,
        requester_email: r.requester_email,
        room_id: r.room_id,
        room_code: r.room_code,
        building_code: r.building_code,
        building_tier: r.building_tier,
        has_building_manager: r.has_building_manager,
        purpose: r.purpose,
        title: r.title,
        description: r.description,
        start_at: format_rfc3339(r.start_at),
        end_at: format_rfc3339(r.end_at),
        attendee_count: r.attendee_count,
        member_mssvs: r.member_mssvs,
        club_id: r.club_id,
        club_name_vi: r.club_name_vi,
        club_name_en: r.club_name_en,
        section_code: r.section_code,
        requires_endorsement: r.requires_endorsement,
        status: r.status,
        endorsed_by_name: r.endorsed_by_name,
        endorsed_at: r.endorsed_at.map(format_rfc3339),
        reviewed_by_name,
        reviewed_at: r.reviewed_at.map(format_rfc3339),
        decision_reason: r.decision_reason,
        checked_in_at: r.checked_in_at.map(format_rfc3339),
        checkin_qr_token: r.checkin_qr_token,
        approver_authority_vi: authority,
        can_endorse,
        can_approve,
        can_cancel,
        can_checkin,
        created_at: format_rfc3339(r.created_at),
    }
}

const BOOKING_BY_ID_SQL: &str = "\
SELECT br.id, br.request_code, br.requester_id, \
       req.full_name AS requester_name, req.email AS requester_email, \
       br.room_id, r.code AS room_code, b.id AS building_id, b.code AS building_code, \
       b.governance_tier::text AS building_tier, b.has_building_manager, l.id AS lab_id, \
       br.unit_id, br.purpose::text AS purpose, br.title, br.description, \
       lower(br.time_range) AS start_at, upper(br.time_range) AS end_at, \
       br.attendee_count, br.member_mssvs, br.club_id, \
       c.name_vi AS club_name_vi, c.name_en AS club_name_en, \
       br.section_code, br.has_external_guests, br.is_after_hours, \
       br.requires_endorsement, br.status::text AS status, \
       br.endorsed_by, endu.full_name AS endorsed_by_name, br.endorsed_at, \
       revu.full_name AS reviewed_by_name, br.reviewed_at, \
       br.decision_reason, br.checked_in_at, br.checkin_qr_token, br.created_at, \
       COALESCE(checkin_building.id, b.id) AS checkin_building_id, \
       COALESCE(checkin_building.governance_tier, b.governance_tier) = 'library_complex' AS checkin_is_library \
FROM public.booking_requests br \
JOIN public.users req ON req.id = br.requester_id \
JOIN public.rooms r ON r.id = br.room_id \
JOIN public.buildings b ON b.id = r.building_id \
LEFT JOIN public.labs l ON l.room_id = r.id \
LEFT JOIN public.student_clubs c ON c.id = br.club_id \
LEFT JOIN public.users endu ON endu.id = br.endorsed_by \
LEFT JOIN public.users revu ON revu.id = br.reviewed_by \
LEFT JOIN public.room_allocations checkin_allocation ON checkin_allocation.booking_request_id = br.id \
LEFT JOIN public.rooms checkin_room ON checkin_room.id = checkin_allocation.room_id \
LEFT JOIN public.buildings checkin_building ON checkin_building.id = checkin_room.building_id \
WHERE br.id = $1";

const BOOKING_LIST_SQL: &str = "\
SELECT br.id, br.request_code, br.requester_id, \
       req.full_name AS requester_name, req.email AS requester_email, \
       br.room_id, r.code AS room_code, b.id AS building_id, b.code AS building_code, \
       b.governance_tier::text AS building_tier, b.has_building_manager, l.id AS lab_id, \
       br.unit_id, br.purpose::text AS purpose, br.title, br.description, \
       lower(br.time_range) AS start_at, upper(br.time_range) AS end_at, \
       br.attendee_count, br.member_mssvs, br.club_id, \
       c.name_vi AS club_name_vi, c.name_en AS club_name_en, \
       br.section_code, br.has_external_guests, br.is_after_hours, \
       br.requires_endorsement, br.status::text AS status, \
       br.endorsed_by, endu.full_name AS endorsed_by_name, br.endorsed_at, \
       revu.full_name AS reviewed_by_name, br.reviewed_at, \
       br.decision_reason, br.checked_in_at, br.checkin_qr_token, br.created_at, \
       COALESCE(checkin_building.id, b.id) AS checkin_building_id, \
       COALESCE(checkin_building.governance_tier, b.governance_tier) = 'library_complex' AS checkin_is_library \
FROM public.booking_requests br \
JOIN public.users req ON req.id = br.requester_id \
JOIN public.rooms r ON r.id = br.room_id \
JOIN public.buildings b ON b.id = r.building_id \
LEFT JOIN public.labs l ON l.room_id = r.id \
LEFT JOIN public.student_clubs c ON c.id = br.club_id \
LEFT JOIN public.users endu ON endu.id = br.endorsed_by \
LEFT JOIN public.users revu ON revu.id = br.reviewed_by \
LEFT JOIN public.room_allocations checkin_allocation ON checkin_allocation.booking_request_id = br.id \
LEFT JOIN public.rooms checkin_room ON checkin_room.id = checkin_allocation.room_id \
LEFT JOIN public.buildings checkin_building ON checkin_building.id = checkin_room.building_id \
WHERE ($1::text IS NULL OR br.status::text = $1) \
  AND ($2::text IS NULL OR br.purpose::text = $2) \
  AND ($3::text IS NULL OR UPPER(r.code) = UPPER($3)) \
  AND ($4::boolean IS NOT TRUE OR br.requester_id = $5) \
ORDER BY br.created_at DESC \
LIMIT 200";

async fn fetch_booking_dto_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    booking_id: Uuid,
    auth: &AuthenticatedUser,
) -> Result<BookingDto, ApiError> {
    let row: BookingFullRow = sqlx::query_as(BOOKING_BY_ID_SQL)
        .bind(booking_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| ApiError::not_found("Không tìm thấy yêu cầu đặt phòng"))?;
    Ok(map_booking_row(row, auth))
}

/// `GET /api/v1/bookings`
pub async fn list_bookings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<ListBookingsQuery>,
) -> Result<Json<Value>, ApiError> {
    let mut tx = begin_rls_tx(&state.pool, &auth.rls_context()).await?;

    let rows: Vec<BookingFullRow> = sqlx::query_as(BOOKING_LIST_SQL)
        .bind(q.status.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(q.purpose.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(q.room_code.as_deref().filter(|s| !s.trim().is_empty()))
        .bind(q.mine_only)
        .bind(auth.user_id)
        .fetch_all(&mut *tx)
        .await?;

    tx.commit().await?;

    let bookings: Vec<BookingDto> = rows
        .into_iter()
        .map(|r| map_booking_row(r, &auth))
        .collect();
    Ok(Json(json!({ "bookings": bookings })))
}

#[derive(Debug, Deserialize)]
pub struct CreateBookingPayload {
    pub room_id: Option<Uuid>,
    pub room_code: Option<String>,
    pub purpose: String,
    pub title: String,
    pub description: Option<String>,
    pub start_at: Option<String>,
    pub end_at: Option<String>,
    pub booking_date: Option<String>,
    pub start_min: Option<i16>,
    pub end_min: Option<i16>,
    pub attendee_count: Option<i32>,
    #[serde(default)]
    pub member_mssvs: Vec<String>,
    pub club_id: Option<Uuid>,
    pub section_code: Option<String>,
    #[serde(default)]
    pub has_external_guests: bool,
}

/// `POST /api/v1/bookings`
pub async fn create_booking(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(payload): Json<CreateBookingPayload>,
) -> Result<(StatusCode, Json<BookingDto>), ApiError> {
    let purpose = parse_booking_purpose(&payload.purpose).ok_or_else(|| {
        ApiError::bad_request(
            "validation_failed",
            format!("Mục đích đặt phòng không hợp lệ: '{}'", payload.purpose),
        )
    })?;

    let title = payload.title.trim();
    if title.len() < 3 {
        return Err(ApiError::bad_request(
            "validation_failed",
            "Tiêu đề yêu cầu đặt phòng phải có ít nhất 3 ký tự.",
        ));
    }

    // Parse start_at / end_at (supports RFC 3339 OR date + start_min/end_min)
    let (start_at, end_at) = match (&payload.start_at, &payload.end_at) {
        (Some(s), Some(e)) => (parse_rfc3339(s)?, parse_rfc3339(e)?),
        _ => {
            let date_str = payload.booking_date.as_deref().ok_or_else(|| {
                ApiError::bad_request("invalid_time_range", "Thiếu start_at và end_at")
            })?;
            let date = parse_iso_date(date_str).ok_or_else(|| {
                ApiError::bad_request("invalid_time_range", "Định dạng booking_date không hợp lệ")
            })?;
            let s_min = payload.start_min.unwrap_or(405);
            let e_min = payload.end_min.unwrap_or(550);
            (
                ict_date_min_to_utc(date, s_min)?,
                ict_date_min_to_utc(date, e_min)?,
            )
        }
    };

    if !(Duration::minutes(15)..=Duration::hours(12)).contains(&(end_at - start_at)) {
        return Err(ApiError::bad_request(
            "invalid_time_range",
            "Thời lượng đặt phòng phải từ 15 phút đến 12 giờ và end_at > start_at.",
        ));
    }

    // Auto-resolve club_id if club_officer holds a single approved club grant and omitted club_id
    let effective_club_id = if purpose == BookingPurpose::ClubEvent {
        if payload.club_id.is_some() {
            payload.club_id
        } else {
            let owned_clubs: Vec<Uuid> = auth
                .actor
                .grants
                .iter()
                .filter(|g| g.role == HustRole::ClubOfficer)
                .filter_map(|g| g.club_id)
                .collect();
            if owned_clubs.len() == 1 {
                Some(owned_clubs[0])
            } else {
                None
            }
        }
    } else {
        payload.club_id
    };

    // Enforce RBAC creation policy via bk_domain::PolicyEngine
    PolicyEngine::can_create_booking(&auth.actor, purpose, effective_club_id)?;

    // Normalize student IDs for TQB group study
    let mut clean_student_ids: Vec<String> = payload
        .member_mssvs
        .iter()
        .map(|m| m.trim().to_owned())
        .filter(|m| !m.is_empty())
        .collect();
    clean_student_ids.sort();
    clean_student_ids.dedup();

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    // Resolve room
    #[derive(sqlx::FromRow)]
    struct RoomTarget {
        id: Uuid,
        code: String,
        unit_id: Option<Uuid>,
        kind: String,
        status: String,
        is_bookable: bool,
    }
    let room: RoomTarget = if let Some(rid) = payload.room_id {
        sqlx::query_as(
            "SELECT id, code, unit_id, kind::text AS kind, status::text AS status, is_bookable \
             FROM public.rooms WHERE id = $1",
        )
        .bind(rid)
        .fetch_optional(&mut *tx)
        .await?
    } else if let Some(ref code) = payload.room_code {
        sqlx::query_as(
            "SELECT id, code, unit_id, kind::text AS kind, status::text AS status, is_bookable \
             FROM public.rooms WHERE UPPER(code) = UPPER($1)",
        )
        .bind(code.trim())
        .fetch_optional(&mut *tx)
        .await?
    } else {
        None
    }
    .ok_or_else(|| ApiError::not_found("Không tìm thấy phòng học yêu cầu"))?;

    // Hard invariant: Laboratories and non-bookable rooms are NEVER bookable (HTTP 422)
    PolicyEngine::validate_room_bookable(parse_room_kind(&room.kind), room.is_bookable)?;

    if purpose == BookingPurpose::TqbGroupStudy && !(3..=8).contains(&clean_student_ids.len()) {
        return Err(ApiError::unprocessable(
            "invalid_group_size",
            "Phòng học nhóm Thư viện Tạ Quang Bửu (P.501–P.508) yêu cầu từ 3 đến 8 MSSV thành viên khác nhau.",
        ));
    }

    if matches!(room.status.as_str(), "maintenance" | "closed") {
        return Err(ApiError::conflict(
            "room_conflict",
            format!("Phòng {} hiện đang bảo trì hoặc đóng cửa.", room.code),
        ));
    }

    // TQB weekly quota check (max 3 bookings / week, strictly tqb_group_study rooms only)
    if purpose == BookingPurpose::TqbGroupStudy {
        if room.kind != "tqb_group_study" {
            return Err(ApiError::unprocessable(
                "validation_failed",
                "Đặt phòng học nhóm TQB chỉ áp dụng cho các phòng học nhóm Thư viện Tạ Quang Bửu (TQB-501..508).",
            ));
        }
        // Serialize quota decisions by requester, including requests for different rooms.
        sqlx::query("SELECT pg_advisory_xact_lock($1, hashtext($2::uuid::text))")
            .bind(BOOKING_QUOTA_LOCK_NAMESPACE)
            .bind(auth.user_id)
            .execute(&mut *tx)
            .await?;
        let (week_start, week_end) = quota_week(start_at);
        let weekly_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM public.booking_requests \
             WHERE requester_id = $1 \
               AND purpose = 'tqb_group_study' \
               AND status IN ('approved', 'checked_in', 'pending_approval') \
               AND lower(time_range) >= $2 AND lower(time_range) < $3",
        )
        .bind(auth.user_id)
        .bind(week_start)
        .bind(week_end)
        .fetch_one(&mut *tx)
        .await?;

        if weekly_count >= 3 {
            return Err(ApiError::unprocessable(
                "quota_exceeded",
                "Bạn đã đạt hạn mức tối đa 3 lượt đặt phòng học nhóm TQB trong tuần này.",
            ));
        }
    }

    let after_hours = is_booking_after_hours(start_at, end_at);

    let requires_endorsement = purpose == BookingPurpose::ClubEvent;
    let initial_status = match purpose {
        BookingPurpose::TqbGroupStudy => "approved",
        BookingPurpose::ClubEvent => "pending_endorsement",
        _ => "pending_approval",
    };

    let rand_code = hex::encode_upper(random_bytes::<3>()?);
    let prefix = match purpose {
        BookingPurpose::TqbGroupStudy => "TQB",
        BookingPurpose::ClubEvent => "CLB",
        BookingPurpose::MakeupClass => "HBU",
        BookingPurpose::LabSession => "LAB",
        _ => "BKS",
    };
    let request_code = format!("{prefix}-2026-{rand_code}");
    let checkin_qr_token = if purpose == BookingPurpose::TqbGroupStudy {
        Some(format!("tqb-qr-{}", hex::encode(random_bytes::<12>()?)))
    } else {
        None
    };

    let attendee_count = payload
        .attendee_count
        .unwrap_or_else(|| i32::try_from(clean_student_ids.len().max(1)).unwrap_or(1))
        .max(1);
    let priority_rank = purpose.default_priority_rank();
    let unit_id = room.unit_id.or(auth.unit_id);

    // If TQB auto-approve, acquire room advisory lock BEFORE insert
    if initial_status == "approved" {
        acquire_room_advisory_locks(&mut tx, &[room.id]).await?;
        ensure_timetable_available(&mut tx, room.id, start_at, end_at).await?;
        ensure_bookable_room_state(&mut tx, room.id).await?;
    }

    let booking_id: Uuid = sqlx::query_scalar(
        "INSERT INTO public.booking_requests \
         (request_code, requester_id, room_id, purpose, title, description, time_range, \
          attendee_count, member_mssvs, club_id, section_code, unit_id, has_external_guests, \
          is_after_hours, priority_rank, status, requires_endorsement, checkin_qr_token) \
         VALUES ($1, $2, $3, $4::public.booking_purpose, $5, $6, tstzrange($7, $8, '[)'), \
                 $9, $10, $11, $12, $13, $14, $15, $16, $17::public.booking_status, $18, $19) \
         RETURNING id",
    )
    .bind(&request_code)
    .bind(auth.user_id)
    .bind(room.id)
    .bind(booking_purpose_str(purpose))
    .bind(title)
    .bind(payload.description.as_deref())
    .bind(start_at)
    .bind(end_at)
    .bind(attendee_count)
    .bind(&clean_student_ids)
    .bind(effective_club_id)
    .bind(payload.section_code.as_deref())
    .bind(unit_id)
    .bind(payload.has_external_guests)
    .bind(after_hours)
    .bind(priority_rank)
    .bind(initial_status)
    .bind(requires_endorsement)
    .bind(checkin_qr_token.as_deref())
    .fetch_one(&mut *tx)
    .await?;

    // Auto-commit room_allocations for TQB group study (GiST exclusion 23P01 -> 409 room_conflict!)
    if initial_status == "approved" {
        sqlx::query(
            "INSERT INTO public.room_allocations \
             (room_id, booking_request_id, owner_id, purpose, title, time_range, priority_rank, status) \
             VALUES ($1, $2, $3, $4::public.booking_purpose, $5, tstzrange($6, $7, '[)'), $8, 'active')",
        )
        .bind(room.id)
        .bind(booking_id)
        .bind(auth.user_id)
        .bind(booking_purpose_str(purpose))
        .bind(title)
        .bind(start_at)
        .bind(end_at)
        .bind(priority_rank)
        .execute(&mut *tx)
        .await?;
    }

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "booking.created",
        "booking_request",
        Some(booking_id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({
            "request_code": &request_code,
            "room_code": &room.code,
            "purpose": booking_purpose_str(purpose),
            "status": initial_status
        }),
    )
    .await?;

    let dto = fetch_booking_dto_in_tx(&mut tx, booking_id, &auth).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(dto)))
}

#[derive(Debug, Deserialize, Default)]
pub struct NoteBody {
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// `POST /api/v1/bookings/{id}/endorse`
pub async fn endorse_booking(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NoteBody>,
) -> Result<Json<BookingDto>, ApiError> {
    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    #[derive(sqlx::FromRow)]
    struct Row {
        requester_id: Uuid,
        unit_id: Option<Uuid>,
        status: String,
        attendee_count: i32,
        has_external_guests: bool,
        is_after_hours: bool,
        start_at: OffsetDateTime,
        end_at: OffsetDateTime,
    }
    let cur: Row = sqlx::query_as(
        "SELECT requester_id, unit_id, status::text AS status, attendee_count, \
                has_external_guests, is_after_hours, \
                lower(time_range) AS start_at, upper(time_range) AS end_at \
         FROM public.booking_requests WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("Không tìm thấy yêu cầu đặt phòng"))?;

    if cur.status != "pending_endorsement" {
        return Err(ApiError::conflict(
            "invalid_state_transition",
            format!(
                "Yêu cầu đang ở trạng thái '{}', không thể xác nhận Đoàn/CTSV.",
                cur.status
            ),
        ));
    }

    let is_large = needs_broader_endorsement(
        cur.attendee_count,
        cur.has_external_guests,
        cur.is_after_hours,
        cur.start_at,
        cur.end_at,
    );
    PolicyEngine::can_endorse_booking(&auth.actor, cur.requester_id, cur.unit_id, is_large)?;

    let now = OffsetDateTime::now_utc();
    sqlx::query(
        "UPDATE public.booking_requests \
         SET status = 'pending_approval', endorsed_by = $2, endorsed_at = $3, \
             endorsement_note = $4, updated_at = $3 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(auth.user_id)
    .bind(now)
    .bind(body.note.as_deref())
    .execute(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "booking.endorsed",
        "booking_request",
        Some(id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({ "note": body.note }),
    )
    .await?;

    let dto = fetch_booking_dto_in_tx(&mut tx, id, &auth).await?;
    tx.commit().await?;
    Ok(Json(dto))
}

/// `POST /api/v1/bookings/{id}/approve`
pub async fn approve_booking(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NoteBody>,
) -> Result<Json<BookingDto>, ApiError> {
    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    #[derive(sqlx::FromRow)]
    struct Row {
        requester_id: Uuid,
        room_id: Uuid,
        building_id: Uuid,
        building_tier: String,
        has_building_manager: bool,
        lab_id: Option<Uuid>,
        unit_id: Option<Uuid>,
        purpose: String,
        title: String,
        start_at: OffsetDateTime,
        end_at: OffsetDateTime,
        priority_rank: i16,
        status: String,
        requires_endorsement: bool,
        endorsed_by: Option<Uuid>,
    }

    let cur: Row = sqlx::query_as(
        "SELECT br.requester_id, br.room_id, b.id AS building_id, \
                b.governance_tier::text AS building_tier, b.has_building_manager, \
                l.id AS lab_id, br.unit_id, br.purpose::text AS purpose, br.title, \
                lower(br.time_range) AS start_at, upper(br.time_range) AS end_at, \
                br.priority_rank, br.status::text AS status, br.requires_endorsement, br.endorsed_by \
         FROM public.booking_requests br \
         JOIN public.rooms r ON r.id = br.room_id \
         JOIN public.buildings b ON b.id = r.building_id \
         LEFT JOIN public.labs l ON l.room_id = r.id \
         WHERE br.id = $1 FOR UPDATE OF br",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("Không tìm thấy yêu cầu đặt phòng"))?;

    PolicyEngine::can_approve_booking(
        &auth.actor,
        cur.requester_id,
        cur.endorsed_by,
        cur.requires_endorsement,
        cur.building_id,
        parse_building_tier(&cur.building_tier),
        cur.has_building_manager,
        cur.lab_id,
        cur.unit_id,
    )?;

    if cur.status != "pending_approval" {
        return Err(ApiError::conflict(
            "invalid_state_transition",
            format!(
                "Yêu cầu đang ở trạng thái '{}', không thể duyệt.",
                cur.status
            ),
        ));
    }

    // Acquire sorted room advisory lock BEFORE mutating allocations
    acquire_room_advisory_locks(&mut tx, &[cur.room_id]).await?;
    ensure_timetable_available(&mut tx, cur.room_id, cur.start_at, cur.end_at).await?;
    ensure_bookable_room_state(&mut tx, cur.room_id).await?;

    let now = OffsetDateTime::now_utc();
    let qr_token = format!("bk-qr-{}", hex::encode(random_bytes::<10>()?));

    sqlx::query(
        "UPDATE public.booking_requests \
         SET status = 'approved', reviewed_by = $2, reviewed_at = $3, \
             decision_reason = $4, checkin_qr_token = COALESCE(checkin_qr_token, $5), updated_at = $3 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(auth.user_id)
    .bind(now)
    .bind(body.note.as_deref())
    .bind(&qr_token)
    .execute(&mut *tx)
    .await?;

    // Atomic allocation insert guarded by PostgreSQL btree_gist EXCLUDE (`23P01 -> 409 room_conflict`)
    sqlx::query(
        "INSERT INTO public.room_allocations \
         (room_id, booking_request_id, owner_id, purpose, title, time_range, priority_rank, status) \
         VALUES ($1, $2, $3, $4::public.booking_purpose, $5, tstzrange($6, $7, '[)'), $8, 'active')",
    )
    .bind(cur.room_id)
    .bind(id)
    .bind(cur.requester_id)
    .bind(&cur.purpose)
    .bind(&cur.title)
    .bind(cur.start_at)
    .bind(cur.end_at)
    .bind(cur.priority_rank)
    .execute(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "booking.approved",
        "booking_request",
        Some(id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({ "note": body.note, "room_id": cur.room_id }),
    )
    .await?;

    let dto = fetch_booking_dto_in_tx(&mut tx, id, &auth).await?;
    tx.commit().await?;
    Ok(Json(dto))
}

/// `POST /api/v1/bookings/{id}/reject`
pub async fn reject_booking(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NoteBody>,
) -> Result<Json<BookingDto>, ApiError> {
    let reason = body
        .reason
        .as_deref()
        .or(body.note.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Không đáp ứng điều kiện sử dụng phòng");

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    #[derive(sqlx::FromRow)]
    struct Row {
        requester_id: Uuid,
        building_id: Uuid,
        building_tier: String,
        has_building_manager: bool,
        lab_id: Option<Uuid>,
        unit_id: Option<Uuid>,
        status: String,
        attendee_count: i32,
        has_external_guests: bool,
        is_after_hours: bool,
        start_at: OffsetDateTime,
        end_at: OffsetDateTime,
        endorsed_by: Option<Uuid>,
        requires_endorsement: bool,
    }
    let cur: Row = sqlx::query_as(
        "SELECT br.requester_id, b.id AS building_id, b.governance_tier::text AS building_tier, \
                b.has_building_manager, l.id AS lab_id, br.unit_id, br.status::text AS status, \
                br.attendee_count, br.has_external_guests, br.is_after_hours, br.endorsed_by, \
                br.requires_endorsement, lower(br.time_range) AS start_at, upper(br.time_range) AS end_at \
         FROM public.booking_requests br \
         JOIN public.rooms r ON r.id = br.room_id \
         JOIN public.buildings b ON b.id = r.building_id \
         LEFT JOIN public.labs l ON l.room_id = r.id \
         WHERE br.id = $1 FOR UPDATE OF br",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("Không tìm thấy yêu cầu đặt phòng"))?;

    let authorization = match cur.status.as_str() {
        "pending_endorsement" => PolicyEngine::can_endorse_booking(
            &auth.actor,
            cur.requester_id,
            cur.unit_id,
            needs_broader_endorsement(
                cur.attendee_count,
                cur.has_external_guests,
                cur.is_after_hours,
                cur.start_at,
                cur.end_at,
            ),
        ),
        "pending_approval" => PolicyEngine::can_approve_booking(
            &auth.actor,
            cur.requester_id,
            cur.endorsed_by,
            cur.requires_endorsement,
            cur.building_id,
            parse_building_tier(&cur.building_tier),
            cur.has_building_manager,
            cur.lab_id,
            cur.unit_id,
        ),
        _ => {
            return Err(ApiError::conflict(
                "invalid_state_transition",
                "Chỉ có thể từ chối các yêu cầu đang chờ duyệt.",
            ));
        }
    };
    if authorization.is_err() {
        return Err(ApiError::forbidden(
            "forbidden",
            "Bạn không có thẩm quyền từ chối yêu cầu đặt phòng này.",
        ));
    }

    let now = OffsetDateTime::now_utc();
    sqlx::query(
        "UPDATE public.booking_requests \
         SET status = 'rejected', reviewed_by = $2, reviewed_at = $3, \
             decision_reason = $4, updated_at = $3 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(auth.user_id)
    .bind(now)
    .bind(reason)
    .execute(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "booking.rejected",
        "booking_request",
        Some(id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({ "reason": reason }),
    )
    .await?;

    let dto = fetch_booking_dto_in_tx(&mut tx, id, &auth).await?;
    tx.commit().await?;
    Ok(Json(dto))
}

/// `POST /api/v1/bookings/{id}/cancel`
pub async fn cancel_booking(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    body: Option<Json<NoteBody>>,
) -> Result<Json<BookingDto>, ApiError> {
    let reason = body
        .as_ref()
        .and_then(|b| b.reason.as_deref().or(b.note.as_deref()))
        .unwrap_or("Người dùng hủy lịch đặt phòng");

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    let cur: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT br.requester_id, r.building_id, br.status::text \
         FROM public.booking_requests br \
         JOIN public.rooms r ON r.id = br.room_id \
         WHERE br.id = $1 FOR UPDATE OF br",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;

    let (requester_id, building_id, status) =
        cur.ok_or_else(|| ApiError::not_found("Không tìm thấy yêu cầu đặt phòng"))?;

    if matches!(
        status.as_str(),
        "cancelled" | "rejected" | "no_show_released"
    ) {
        return Err(ApiError::conflict(
            "invalid_state_transition",
            "Yêu cầu đặt phòng đã được đóng trước đó.",
        ));
    }

    let allowed = requester_id == auth.user_id
        || auth.actor.has_role(HustRole::AcademicAffairs)
        || auth.actor.has_role(HustRole::LibraryManager)
        || auth
            .actor
            .has_building_role(HustRole::BuildingManager, building_id);
    if !allowed {
        return Err(ApiError::forbidden(
            "forbidden",
            "Bạn không có quyền hủy lịch đặt phòng này.",
        ));
    }

    let now = OffsetDateTime::now_utc();
    sqlx::query(
        "UPDATE public.booking_requests \
         SET status = 'cancelled', decision_reason = $2, updated_at = $3 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(reason)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE public.room_allocations \
         SET status = 'cancelled', updated_at = $2 \
         WHERE booking_request_id = $1 AND status IN ('active', 'checked_in')",
    )
    .bind(id)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "booking.cancelled",
        "booking_request",
        Some(id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({ "reason": reason }),
    )
    .await?;

    let dto = fetch_booking_dto_in_tx(&mut tx, id, &auth).await?;
    tx.commit().await?;
    Ok(Json(dto))
}

#[derive(Debug, Deserialize, Default)]
pub struct CheckinPayload {
    pub qr_token: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CheckinReceipt {
    id: Uuid,
    room_code: String,
    status: &'static str,
    checked_in_at: String,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum CheckinResponse {
    Booking(Box<BookingDto>),
    Receipt(CheckinReceipt),
}

fn can_check_in(
    auth: &AuthenticatedUser,
    requester_id: Uuid,
    building_id: Uuid,
    is_library: bool,
) -> bool {
    requester_id == auth.user_id
        || (is_library && auth.actor.has_role(HustRole::LibraryManager))
        || auth
            .actor
            .has_building_role(HustRole::SecurityGuard, building_id)
        || auth
            .actor
            .has_building_role(HustRole::BuildingManager, building_id)
}

/// `POST /api/v1/bookings/{id}/checkin`
pub async fn checkin_booking(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    body: Option<Json<CheckinPayload>>,
) -> Result<Json<CheckinResponse>, ApiError> {
    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    // Security guard may check in approved rooms even without br_select RLS; elevate check safely if guard
    let is_guard = auth.actor.has_role(HustRole::SecurityGuard);
    if is_guard {
        set_rls_context(&mut tx, &RlsContext::system_worker()).await?;
    }

    #[derive(sqlx::FromRow)]
    struct Row {
        requester_id: Uuid,
        room_id: Uuid,
        status: String,
        checkin_qr_token: Option<String>,
    }
    let cur: Row = sqlx::query_as(
        "SELECT requester_id, room_id, status::text AS status, checkin_qr_token \
         FROM public.booking_requests WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::not_found("Không tìm thấy lịch đặt phòng để check-in"))?;

    // Lock the current allocation so a relocation cannot change the scope during check-in.
    let allocated_room_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT room_id FROM public.room_allocations \
         WHERE booking_request_id = $1 AND status IN ('active', 'checked_in') FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (building_id, room_code, is_library): (Uuid, String, bool) = sqlx::query_as(
        "SELECT r.building_id, r.code, b.governance_tier = 'library_complex' \
         FROM public.rooms r JOIN public.buildings b ON b.id = r.building_id WHERE r.id = $1",
    )
    .bind(allocated_room_id.unwrap_or(cur.room_id))
    .fetch_one(&mut *tx)
    .await?;
    if !can_check_in(&auth, cur.requester_id, building_id, is_library) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ người đặt phòng, quản lý thư viện/tòa nhà hoặc bảo vệ mới có thể check-in.",
        ));
    }

    if cur.status != "approved" && cur.status != "checked_in" {
        return Err(ApiError::conflict(
            "invalid_state_transition",
            "Chỉ có thể check-in lịch đặt phòng đã được duyệt.",
        ));
    }

    if let Some(ref provided_qr) = body.as_ref().and_then(|b| b.qr_token.clone())
        && !provided_qr.trim().is_empty()
        && let Some(ref expected_qr) = cur.checkin_qr_token
        && provided_qr.trim() != expected_qr.as_str()
    {
        return Err(ApiError::forbidden(
            "forbidden",
            "Mã QR check-in không khớp với lịch đặt phòng này.",
        ));
    }

    let now = OffsetDateTime::now_utc();
    let checked_in_at: OffsetDateTime = sqlx::query_scalar(
        "UPDATE public.booking_requests \
         SET status = 'checked_in', checked_in_at = COALESCE(checked_in_at, $2), updated_at = $2 \
         WHERE id = $1 RETURNING checked_in_at",
    )
    .bind(id)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE public.room_allocations \
         SET status = 'checked_in', checked_in_at = COALESCE(checked_in_at, $2), updated_at = $2 \
         WHERE booking_request_id = $1 AND status = 'active'",
    )
    .bind(id)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "booking.checked_in",
        "booking_request",
        Some(id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({ "checked_in_at": format_rfc3339(checked_in_at) }),
    )
    .await?;

    // The temporary worker context permits the update, not disclosure of private fields.
    let readable = sqlx::query_as::<_, BookingFullRow>(BOOKING_BY_ID_SQL)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let response = match readable {
        Some(row) => {
            let mut booking = map_booking_row(row, &auth);
            booking.room_code = room_code;
            CheckinResponse::Booking(Box::new(booking))
        }
        None => CheckinResponse::Receipt(CheckinReceipt {
            id,
            room_code,
            status: "checked_in",
            checked_in_at: format_rfc3339(checked_in_at),
        }),
    };
    tx.commit().await?;
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn local_booking_hours_follow_the_whole_interval() {
        let start = datetime!(2026-12-11 16:00 +07:00);
        assert!(!is_booking_after_hours(
            start,
            datetime!(2026-12-11 18:00 +07:00)
        ));
        assert!(is_booking_after_hours(
            start,
            datetime!(2026-12-12 00:00 +07:00)
        ));
        let saturday = datetime!(2026-12-12 10:00 +07:00);
        assert!(is_booking_after_hours(
            saturday,
            saturday + Duration::hours(1)
        ));
    }

    #[test]
    fn group_study_weeks_start_at_monday_midnight_in_ict() {
        let sunday = datetime!(2026-12-13 23:59 +07:00);
        let monday = datetime!(2026-12-14 00:00 +07:00);
        let (opens, closes) = quota_week(sunday.to_offset(time::UtcOffset::UTC));
        assert_eq!(opens, datetime!(2026-12-07 00:00 +07:00));
        assert_eq!(closes, monday);
        assert_eq!(quota_week(monday).0, closes);
    }
}
