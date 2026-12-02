use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bk_domain::policy::HustRole;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::db::{RlsContext, begin_rls_tx};
use crate::error::ApiError;
use crate::handlers::incidents::IncidentDto;
use crate::handlers::rooms::{RoomAvailabilityQuery, compute_rooms_availability};
use crate::handlers::{
    format_rfc3339, governance_label_vi, ict_date_min_to_utc, incident_tier_label_vi,
    resolve_query_window,
};
use crate::middleware::AuthenticatedUser;
use crate::state::AppState;

/// `GET /health`, `/healthz`, `/readyz`
pub async fn health(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let ok: i32 = sqlx::query_scalar("SELECT 1")
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(json!({
        "status": if ok == 1 { "ok" } else { "degraded" },
        "service": "bkspace-server",
        "version": env!("CARGO_PKG_VERSION"),
        "db": "ok"
    })))
}

#[derive(Debug, Deserialize)]
pub struct TimeWindowQuery {
    pub date: Option<String>,
    pub week: Option<i16>,
    pub day_of_week: Option<i16>,
    pub start_min: Option<i16>,
    pub end_min: Option<i16>,
}

#[derive(Debug, Serialize)]
pub struct OverviewTotals {
    pub units: i64,
    pub schools: i64,
    pub faculties: i64,
    pub majors: i64,
    pub buildings: i64,
    pub rooms: i64,
    pub rooms_free_now: i64,
    pub rooms_occupied_now: i64,
    pub rooms_degraded_or_maint: i64,
    pub labs: i64,
    pub clubs: i64,
    pub lecturers: i64,
    pub tkb_active_sessions: i64,
    pub open_incidents: i64,
    pub pending_bookings: i64,
}

#[derive(Debug, Serialize)]
pub struct GovernanceSummary {
    pub standard_lecture_hall_buildings: i64,
    pub governed_smart_buildings: i64,
    pub specialized_lab_buildings: i64,
    pub library_complex_buildings: i64,
}

#[derive(Debug, Serialize)]
pub struct CampusOverviewResponse {
    pub term_code: String,
    pub current_week: i16,
    pub hust_day_of_week: i16,
    pub totals: OverviewTotals,
    pub governance_summary: GovernanceSummary,
}

/// `GET /api/v1/campus/overview`
pub async fn campus_overview(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
    Query(q): Query<TimeWindowQuery>,
) -> Result<Json<CampusOverviewResponse>, ApiError> {
    let win = resolve_query_window(
        q.date.as_deref(),
        q.week,
        q.day_of_week,
        q.start_min,
        q.end_min,
    )?;

    let mut tx = begin_rls_tx(&state.pool, &RlsContext::system_worker()).await?;

    let (units, schools, faculties): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*)::bigint, \
                COUNT(*) FILTER (WHERE kind = 'school')::bigint, \
                COUNT(*) FILTER (WHERE kind = 'faculty')::bigint \
         FROM public.units",
    )
    .fetch_one(&mut *tx)
    .await?;

    let majors: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM public.majors")
        .fetch_one(&mut *tx)
        .await?;

    let (buildings, std_b, gov_b, lab_b, lib_b): (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*)::bigint, \
                COUNT(*) FILTER (WHERE governance_tier = 'standard_lecture_hall')::bigint, \
                COUNT(*) FILTER (WHERE governance_tier = 'governed_smart_building')::bigint, \
                COUNT(*) FILTER (WHERE governance_tier = 'specialized_lab_building')::bigint, \
                COUNT(*) FILTER (WHERE governance_tier = 'library_complex')::bigint \
         FROM public.buildings",
    )
    .fetch_one(&mut *tx)
    .await?;

    let labs: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM public.labs")
        .fetch_one(&mut *tx)
        .await?;

    let clubs: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM public.student_clubs")
        .fetch_one(&mut *tx)
        .await?;

    let lecturers: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM public.lecturers")
        .fetch_one(&mut *tx)
        .await?;

    let tkb_active_sessions: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM public.tkb_schedules")
            .fetch_one(&mut *tx)
            .await?;

    let open_incidents: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM public.facility_incidents \
         WHERE status IN ('open', 'triaged', 'in_progress', 'escalated_csvc')",
    )
    .fetch_one(&mut *tx)
    .await?;

    let pending_bookings: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM public.booking_requests \
         WHERE status IN ('pending_endorsement', 'pending_approval')",
    )
    .fetch_one(&mut *tx)
    .await?;

    let (rooms, rooms_degraded_or_maint): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*)::bigint, \
                COUNT(*) FILTER (WHERE status IN ('degraded', 'maintenance', 'closed'))::bigint \
         FROM public.rooms",
    )
    .fetch_one(&mut *tx)
    .await?;

    // Compute live occupied room count inside the requested time window
    let win_start_utc = ict_date_min_to_utc(win.date, win.start_min)?;
    let win_end_utc = ict_date_min_to_utc(win.date, win.end_min)?;

    let occupied_rooms: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT r.id)::bigint \
         FROM public.rooms r \
         WHERE r.status = 'available' \
           AND ( \
             EXISTS ( \
               SELECT 1 FROM public.tkb_schedules ts \
               WHERE ts.room_id = r.id \
                 AND ts.day_of_week = $1 \
                 AND $2 = ANY(ts.weeks) \
                 AND ts.start_min < $4 AND ts.end_min > $3 \
             ) \
             OR EXISTS ( \
               SELECT 1 FROM public.room_allocations ra \
               WHERE ra.room_id = r.id \
                 AND ra.status IN ('active', 'checked_in') \
                 AND ra.time_range && tstzrange($5, $6, '[)') \
             ) \
           )",
    )
    .bind(win.day_of_week)
    .bind(win.week)
    .bind(win.start_min)
    .bind(win.end_min)
    .bind(win_start_utc)
    .bind(win_end_utc)
    .fetch_one(&mut *tx)
    .await?;

    let active_term_code: String =
        sqlx::query_scalar("SELECT term_code FROM public.system_active_term WHERE id = TRUE")
            .fetch_optional(&mut *tx)
            .await?
            .unwrap_or_else(|| "20261".to_owned());

    tx.commit().await?;

    let rooms_free_now = (rooms - rooms_degraded_or_maint - occupied_rooms).max(0);

    Ok(Json(CampusOverviewResponse {
        term_code: active_term_code,
        current_week: win.week,
        hust_day_of_week: win.day_of_week,
        totals: OverviewTotals {
            units,
            schools,
            faculties,
            majors,
            buildings,
            rooms,
            rooms_free_now,
            rooms_occupied_now: occupied_rooms,
            rooms_degraded_or_maint,
            labs,
            clubs,
            lecturers,
            tkb_active_sessions,
            open_incidents,
            pending_bookings,
        },
        governance_summary: GovernanceSummary {
            standard_lecture_hall_buildings: std_b,
            governed_smart_buildings: gov_b,
            specialized_lab_buildings: lab_b,
            library_complex_buildings: lib_b,
        },
    }))
}

#[derive(Debug, Deserialize)]
pub struct BuildingsQuery {
    pub zone: Option<String>,
    pub governance_tier: Option<String>,
    pub date: Option<String>,
    pub week: Option<i16>,
    pub day_of_week: Option<i16>,
    pub start_min: Option<i16>,
    pub end_min: Option<i16>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BuildingSummaryDto {
    pub id: Uuid,
    pub code: String,
    pub name_vi: String,
    pub name_en: Option<String>,
    pub governance_tier: String,
    pub has_building_manager: bool,
    pub governance_label_vi: &'static str,
    pub zone: String,
    pub lat: f64,
    pub lng: f64,
    pub floors: i16,
    pub has_elevator: bool,
    pub total_rooms: i64,
    pub free_rooms: i64,
    pub occupied_rooms: i64,
    pub degraded_rooms: i64,
    pub occupancy_pct: f64,
    pub open_incidents: i64,
    pub critical_incidents: i64,
}

#[derive(Debug, Serialize)]
pub struct BuildingsResponse {
    pub buildings: Vec<BuildingSummaryDto>,
}

#[allow(clippy::too_many_arguments)]
pub async fn compute_building_summaries(
    state: &AppState,
    zone: Option<&str>,
    governance_tier: Option<&str>,
    date: Option<&str>,
    week: Option<i16>,
    dow: Option<i16>,
    start_min: Option<i16>,
    end_min: Option<i16>,
) -> Result<Vec<BuildingSummaryDto>, ApiError> {
    let win = resolve_query_window(date, week, dow, start_min, end_min)?;
    let win_start_utc = ict_date_min_to_utc(win.date, win.start_min)?;
    let win_end_utc = ict_date_min_to_utc(win.date, win.end_min)?;

    let mut tx = begin_rls_tx(&state.pool, &RlsContext::system_worker()).await?;

    #[derive(sqlx::FromRow)]
    struct BuildingRow {
        id: Uuid,
        code: String,
        name_vi: String,
        name_en: Option<String>,
        governance_tier: String,
        has_building_manager: bool,
        zone: String,
        lat: Option<f64>,
        lng: Option<f64>,
        floors: i16,
        has_elevator: bool,
    }

    let buildings: Vec<BuildingRow> = sqlx::query_as(
        "SELECT id, code, name_vi, name_en, governance_tier::text AS governance_tier, \
                has_building_manager, zone, lat, lng, floors, has_elevator \
         FROM public.buildings \
         WHERE ($1::text IS NULL OR UPPER(zone) = UPPER($1)) \
           AND ($2::text IS NULL OR governance_tier::text = $2) \
         ORDER BY has_building_manager DESC, code ASC",
    )
    .bind(zone.filter(|s| !s.trim().is_empty()))
    .bind(governance_tier.filter(|s| !s.trim().is_empty()))
    .fetch_all(&mut *tx)
    .await?;

    // Per-room status & building mapping
    let rooms_meta: Vec<(Uuid, Uuid, String)> =
        sqlx::query_as("SELECT id, building_id, status::text FROM public.rooms")
            .fetch_all(&mut *tx)
            .await?;

    // Occupied room IDs from timetable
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

    // Occupied room IDs from committed allocations
    let alloc_busy: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT room_id FROM public.room_allocations \
         WHERE status IN ('active', 'checked_in') \
           AND time_range && tstzrange($1, $2, '[)')",
    )
    .bind(win_start_utc)
    .bind(win_end_utc)
    .fetch_all(&mut *tx)
    .await?;

    // Open & critical incident counts per building
    let inc_counts: Vec<(Uuid, i64, i64)> = sqlx::query_as(
        "SELECT building_id, \
                COUNT(*)::bigint, \
                COUNT(*) FILTER (WHERE severity = 'critical')::bigint \
         FROM public.facility_incidents \
         WHERE status IN ('open', 'triaged', 'in_progress', 'escalated_csvc') \
         GROUP BY building_id",
    )
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let mut busy_set: HashSet<Uuid> =
        HashSet::with_capacity(timetable_busy.len() + alloc_busy.len());
    busy_set.extend(timetable_busy);
    busy_set.extend(alloc_busy);

    // (total, free, occupied, degraded)
    let mut room_stats: HashMap<Uuid, (i64, i64, i64, i64)> = HashMap::new();
    for (rid, bid, status) in rooms_meta {
        let entry = room_stats.entry(bid).or_insert((0, 0, 0, 0));
        entry.0 += 1;
        if status != "available" {
            entry.3 += 1;
        } else if busy_set.contains(&rid) {
            entry.2 += 1;
        } else {
            entry.1 += 1;
        }
    }

    let inc_map: HashMap<Uuid, (i64, i64)> = inc_counts
        .into_iter()
        .map(|(bid, total, crit)| (bid, (total, crit)))
        .collect();

    let out = buildings
        .into_iter()
        .map(|b| {
            let (total, free, occupied, degraded) =
                room_stats.get(&b.id).copied().unwrap_or((0, 0, 0, 0));
            let (open_incidents, critical_incidents) =
                inc_map.get(&b.id).copied().unwrap_or((0, 0));
            let occupancy_pct = if total > 0 {
                (((occupied + degraded) as f64 / total as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            let label = governance_label_vi(&b.governance_tier, b.has_building_manager);
            BuildingSummaryDto {
                id: b.id,
                code: b.code,
                name_vi: b.name_vi,
                name_en: b.name_en,
                governance_tier: b.governance_tier,
                has_building_manager: b.has_building_manager,
                governance_label_vi: label,
                zone: b.zone,
                lat: b.lat.unwrap_or(21.0055),
                lng: b.lng.unwrap_or(105.8435),
                floors: b.floors,
                has_elevator: b.has_elevator,
                total_rooms: total,
                free_rooms: free,
                occupied_rooms: occupied,
                degraded_rooms: degraded,
                occupancy_pct,
                open_incidents,
                critical_incidents,
            }
        })
        .collect();

    Ok(out)
}

/// `GET /api/v1/buildings`
pub async fn list_buildings(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
    Query(q): Query<BuildingsQuery>,
) -> Result<Json<BuildingsResponse>, ApiError> {
    let buildings = compute_building_summaries(
        &state,
        q.zone.as_deref(),
        q.governance_tier.as_deref(),
        q.date.as_deref(),
        q.week,
        q.day_of_week,
        q.start_min,
        q.end_min,
    )
    .await?;
    Ok(Json(BuildingsResponse { buildings }))
}

/// `GET /api/v1/map/campus.geojson`
pub async fn campus_geojson(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
    Query(q): Query<TimeWindowQuery>,
) -> Result<Response, ApiError> {
    let base = state.base_campus_geojson.as_ref().as_ref().ok_or_else(|| {
        ApiError::not_found("Không tìm thấy tệp dữ liệu bản đồ HUST (hust_campus_map.geojson)")
    })?;

    let summaries = compute_building_summaries(
        &state,
        None,
        None,
        q.date.as_deref(),
        q.week,
        q.day_of_week,
        q.start_min,
        q.end_min,
    )
    .await?;

    let summary_map: HashMap<String, &BuildingSummaryDto> = summaries
        .iter()
        .map(|b| (b.code.to_ascii_uppercase(), b))
        .collect();

    let mut enriched = base.clone();
    if let Some(features) = enriched.get_mut("features").and_then(Value::as_array_mut) {
        for feat in features {
            if let Some(props) = feat.get_mut("properties").and_then(Value::as_object_mut) {
                // Ensure both `feature_type` and `feature_kind` are present for MapLibre GL JS layers
                if !props.contains_key("feature_kind")
                    && let Some(ft) = props.get("feature_type").cloned()
                {
                    props.insert("feature_kind".to_owned(), ft);
                }
                let kind_str = props
                    .get("feature_kind")
                    .or_else(|| props.get("feature_type"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if kind_str == "building"
                    && let Some(code) = props
                        .get("code")
                        .and_then(Value::as_str)
                        .map(str::to_ascii_uppercase)
                    && let Some(b) = summary_map.get(&code)
                {
                    props.insert("total_rooms".to_owned(), json!(b.total_rooms));
                    props.insert("free_rooms".to_owned(), json!(b.free_rooms));
                    props.insert("occupied_rooms".to_owned(), json!(b.occupied_rooms));
                    props.insert("degraded_rooms".to_owned(), json!(b.degraded_rooms));
                    props.insert("occupancy_pct".to_owned(), json!(b.occupancy_pct));
                    props.insert("open_incidents".to_owned(), json!(b.open_incidents));
                    props.insert("critical_incidents".to_owned(), json!(b.critical_incidents));
                    props.insert("governance_tier".to_owned(), json!(b.governance_tier));
                    props.insert(
                        "has_building_manager".to_owned(),
                        json!(b.has_building_manager),
                    );
                    if let Some(ref name_en) = b.name_en {
                        props.insert("name_en".to_owned(), json!(name_en));
                    }
                }
            }
        }
    }

    let bytes = serde_json::to_vec(&enriched)
        .map_err(|_| ApiError::internal("Không thể mã hóa GeoJSON"))?;
    let mut resp = (StatusCode::OK, bytes).into_response();
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/geo+json; charset=utf-8"),
    );
    Ok(resp)
}

#[derive(Debug, Serialize)]
pub struct WalkTimeEdgeDto {
    pub to_building_code: String,
    pub to_building_name: String,
    pub to_building_name_en: Option<String>,
    pub distance_meters: i32,
    pub walk_minutes: f64,
}

#[derive(Debug, Serialize)]
pub struct BuildingLabBriefDto {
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
}

/// `GET /api/v1/buildings/{code}`
pub async fn building_detail(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(code): Path<String>,
    Query(q): Query<TimeWindowQuery>,
) -> Result<Json<Value>, ApiError> {
    let summaries = compute_building_summaries(
        &state,
        None,
        None,
        q.date.as_deref(),
        q.week,
        q.day_of_week,
        q.start_min,
        q.end_min,
    )
    .await?;

    let building = summaries
        .into_iter()
        .find(|b| b.code.eq_ignore_ascii_case(code.trim()))
        .ok_or_else(|| ApiError::not_found(format!("Không tìm thấy tòa nhà '{code}'")))?;

    let avail = compute_rooms_availability(
        &state,
        &RoomAvailabilityQuery {
            date: q.date,
            week: q.week,
            day_of_week: q.day_of_week,
            start_min: q.start_min,
            end_min: q.end_min,
            building: Some(building.code.clone()),
            kind: None,
            min_cap: None,
            q: None,
            only_free: None,
            availability: None,
        },
    )
    .await?;

    // Nearby walking times from symmetric view
    #[derive(sqlx::FromRow)]
    struct WalkRow {
        to_building_code: String,
        to_building_name: String,
        to_building_name_en: Option<String>,
        distance_meters: i32,
        walk_minutes: f64,
    }
    let walks: Vec<WalkRow> = sqlx::query_as(
        "SELECT b2.code AS to_building_code, b2.name_vi AS to_building_name, \
                b2.name_en AS to_building_name_en, \
                w.distance_meters, w.walk_minutes \
         FROM public.v_building_walk_times_symmetric w \
         JOIN public.buildings b2 ON b2.id = w.to_building_id \
         WHERE w.from_building_id = $1 AND w.to_building_id <> $1 \
         ORDER BY w.walk_minutes ASC \
         LIMIT 12",
    )
    .bind(building.id)
    .fetch_all(&state.pool)
    .await?;

    let nearby_walk_times: Vec<WalkTimeEdgeDto> = walks
        .into_iter()
        .map(|w| WalkTimeEdgeDto {
            to_building_code: w.to_building_code,
            to_building_name: w.to_building_name,
            to_building_name_en: w.to_building_name_en,
            distance_meters: w.distance_meters,
            walk_minutes: w.walk_minutes,
        })
        .collect();

    // Labs inside this building
    #[derive(sqlx::FromRow)]
    struct LabRow {
        id: Uuid,
        code: String,
        name_vi: String,
        name_en: Option<String>,
        room_id: Uuid,
        room_code: String,
        unit_code: String,
        security_level: String,
        smart_lock_provider: String,
        workstation_count: i32,
        working_workstations: i32,
    }
    let lab_rows: Vec<LabRow> = sqlx::query_as(
        "SELECT l.id, l.code, l.name_vi, l.name_en, l.room_id, r.code AS room_code, \
                u.code AS unit_code, l.security_level::text AS security_level, \
                l.smart_lock_provider::text AS smart_lock_provider, \
                l.workstation_count, l.working_workstations \
         FROM public.labs l \
         JOIN public.rooms r ON r.id = l.room_id \
         JOIN public.units u ON u.id = l.unit_id \
         WHERE r.building_id = $1 \
         ORDER BY r.code ASC",
    )
    .bind(building.id)
    .fetch_all(&state.pool)
    .await?;

    let is_guard_only =
        auth.actor.has_role(HustRole::SecurityGuard) && !auth.actor.has_role(HustRole::LabManager);
    let labs: Vec<BuildingLabBriefDto> = if is_guard_only {
        Vec::new()
    } else {
        lab_rows
            .into_iter()
            .map(|l| BuildingLabBriefDto {
                id: l.id,
                code: l.code,
                name_vi: l.name_vi,
                name_en: l.name_en,
                room_id: l.room_id,
                room_code: l.room_code,
                building_code: building.code.clone(),
                unit_code: l.unit_code,
                security_level: l.security_level,
                smart_lock_provider: l.smart_lock_provider,
                requires_safety_briefing: false,
                workstation_count: l.workstation_count,
                working_workstations: l.working_workstations,
            })
            .collect()
    };

    // Open incidents visible to caller (RLS enforced)
    let open_incidents: Vec<IncidentDto> = {
        let mut tx = begin_rls_tx(&state.pool, &auth.rls_context()).await?;
        #[derive(sqlx::FromRow)]
        struct IncRow {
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
            sla_due_at: time::OffsetDateTime,
            auto_degraded_room: bool,
            blocks_room: bool,
            reported_via_qr: bool,
            resolution_note: Option<String>,
            created_at: time::OffsetDateTime,
        }
        let rows: Vec<IncRow> = sqlx::query_as(
            "SELECT fi.id, fi.ticket_code, fi.room_id, r.code AS room_code, \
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
             WHERE fi.building_id = $1 \
               AND fi.status IN ('open', 'triaged', 'in_progress', 'escalated_csvc') \
             ORDER BY fi.created_at DESC",
        )
        .bind(building.id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.into_iter()
            .map(|r| {
                let tier_label = incident_tier_label_vi(&r.assigned_tier, r.has_building_manager);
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
                    assigned_tier_label_vi: tier_label,
                    assigned_trade: r.assigned_trade,
                    duplicate_count: r.duplicate_count,
                    sla_due_at: format_rfc3339(r.sla_due_at),
                    auto_degraded_room: r.auto_degraded_room,
                    blocks_room: r.blocks_room,
                    reported_via_qr: r.reported_via_qr,
                    resolution_note: r.resolution_note,
                    created_at: format_rfc3339(r.created_at),
                }
            })
            .collect()
    };

    Ok(Json(json!({
        "building": building,
        "rooms": avail.rooms,
        "incidents": open_incidents,
        "open_incidents": open_incidents,
        "labs": labs,
        "nearby_walk_times": nearby_walk_times,
        "walking_times": nearby_walk_times
    })))
}

#[derive(Debug, Deserialize)]
pub struct UnitsQuery {
    pub kind: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct UnitDto {
    pub id: Uuid,
    pub code: String,
    pub name_vi: String,
    pub name_en: Option<String>,
    pub kind: String,
    pub office_building: Option<String>,
    pub office_room: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub website: Option<String>,
    pub major_count: i64,
    pub lecturer_count: i64,
}

/// `GET /api/v1/units`
pub async fn list_units(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
    Query(q): Query<UnitsQuery>,
) -> Result<Json<Value>, ApiError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        code: String,
        name_vi: String,
        name_en: Option<String>,
        kind: String,
        office_building: Option<String>,
        office_room: Option<String>,
        email: Option<String>,
        phone: Option<String>,
        website: Option<String>,
        major_count: i64,
        lecturer_count: i64,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT u.id, u.code, u.name_vi, u.name_en, u.kind::text AS kind, \
                u.office_building, u.office_room, u.email, u.phone, u.website, \
                (SELECT COUNT(*)::bigint FROM public.majors m WHERE m.unit_id = u.id) AS major_count, \
                (SELECT COUNT(*)::bigint FROM public.lecturers l WHERE l.unit_id = u.id) AS lecturer_count \
         FROM public.units u \
         WHERE ($1::text IS NULL OR u.kind::text = $1) \
         ORDER BY u.kind ASC, u.code ASC",
    )
    .bind(q.kind.as_deref().filter(|s| !s.trim().is_empty()))
    .fetch_all(&state.pool)
    .await?;

    let units: Vec<UnitDto> = rows
        .into_iter()
        .map(|r| UnitDto {
            id: r.id,
            code: r.code,
            name_vi: r.name_vi,
            name_en: r.name_en,
            kind: r.kind,
            office_building: r.office_building,
            office_room: r.office_room,
            email: r.email,
            phone: r.phone,
            website: r.website,
            major_count: r.major_count,
            lecturer_count: r.lecturer_count,
        })
        .collect();

    Ok(Json(json!({ "units": units })))
}

#[derive(Debug, Deserialize)]
pub struct MajorsQuery {
    pub unit_code: Option<String>,
    pub q: Option<String>,
}

/// `GET /api/v1/majors`
pub async fn list_majors(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
    Query(q): Query<MajorsQuery>,
) -> Result<Json<Value>, ApiError> {
    #[derive(sqlx::FromRow, Serialize)]
    struct MajorDto {
        id: Uuid,
        code: String,
        name_vi: String,
        name_en: Option<String>,
        unit_code: String,
        unit_name_vi: String,
        unit_name_en: Option<String>,
        degree_level: String,
        program_type: String,
    }
    let search =
        q.q.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));

    let majors: Vec<MajorDto> = sqlx::query_as(
        "SELECT m.id, m.code, m.name_vi, m.name_en, \
                u.code AS unit_code, u.name_vi AS unit_name_vi, u.name_en AS unit_name_en, \
                m.degree_level, m.program_type \
         FROM public.majors m \
         JOIN public.units u ON u.id = m.unit_id \
         WHERE ($1::text IS NULL OR UPPER(u.code) = UPPER($1)) \
           AND ($2::text IS NULL OR m.code ILIKE $2 OR m.name_vi ILIKE $2 OR COALESCE(m.name_en, '') ILIKE $2) \
         ORDER BY m.code ASC",
    )
    .bind(q.unit_code.as_deref().filter(|s| !s.trim().is_empty()))
    .bind(search)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(json!({ "majors": majors })))
}

#[derive(Debug, Deserialize)]
pub struct ClubsQuery {
    pub category: Option<String>,
    pub q: Option<String>,
}

/// `GET /api/v1/clubs`
pub async fn list_clubs(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
    Query(q): Query<ClubsQuery>,
) -> Result<Json<Value>, ApiError> {
    #[derive(sqlx::FromRow, Serialize)]
    struct ClubDto {
        id: Uuid,
        code: String,
        name_vi: String,
        name_en: Option<String>,
        category: String,
        parent_union: String,
        unit_code: Option<String>,
        is_university_level: bool,
        is_active: bool,
        standing_score: i16,
    }
    let search =
        q.q.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));

    let clubs: Vec<ClubDto> = sqlx::query_as(
        "SELECT c.id, c.code, c.name_vi, c.name_en, c.category, c.parent_union, \
                u.code AS unit_code, c.is_university_level, c.is_active, c.standing_score \
         FROM public.student_clubs c \
         LEFT JOIN public.units u ON u.id = c.unit_id \
         WHERE ($1::text IS NULL OR c.category = $1) \
           AND ($2::text IS NULL OR c.code ILIKE $2 OR c.name_vi ILIKE $2 OR COALESCE(c.name_en, '') ILIKE $2) \
         ORDER BY c.is_university_level DESC, c.code ASC",
    )
    .bind(q.category.as_deref().filter(|s| !s.trim().is_empty()))
    .bind(search)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(json!({ "clubs": clubs })))
}

#[derive(Debug, Deserialize)]
pub struct LecturersQuery {
    pub unit_code: Option<String>,
    pub source_kind: Option<String>,
    pub q: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

/// `GET /api/v1/lecturers`
pub async fn list_lecturers(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
    Query(q): Query<LecturersQuery>,
) -> Result<Json<Value>, ApiError> {
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 200);
    let offset = (page - 1) * page_size;
    let unit = q.unit_code.as_deref().filter(|s| !s.trim().is_empty());
    let src = q.source_kind.as_deref().filter(|s| !s.trim().is_empty());
    let search =
        q.q.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint \
         FROM public.lecturers l \
         JOIN public.units u ON u.id = l.unit_id \
         WHERE ($1::text IS NULL OR UPPER(u.code) = UPPER($1)) \
           AND ($2::text IS NULL OR l.source_kind = $2) \
           AND ($3::text IS NULL OR l.full_name ILIKE $3 OR l.code ILIKE $3 OR COALESCE(l.email, '') ILIKE $3 OR COALESCE(l.department, '') ILIKE $3)",
    )
    .bind(unit)
    .bind(src)
    .bind(&search)
    .fetch_one(&state.pool)
    .await?;

    let max_named: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(assigned_section_count), 0)::int \
         FROM public.lecturers WHERE source_kind = 'official_portal'",
    )
    .fetch_one(&state.pool)
    .await?;

    #[derive(sqlx::FromRow, Serialize)]
    struct LecturerDto {
        id: Uuid,
        code: String,
        full_name: String,
        academic_title: Option<String>,
        email: Option<String>,
        unit_code: String,
        unit_name_vi: String,
        unit_name_en: Option<String>,
        department: Option<String>,
        research_keywords: Vec<String>,
        source_kind: String,
        assigned_section_count: i32,
    }

    let lecturers: Vec<LecturerDto> = sqlx::query_as(
        "SELECT l.id, l.code, l.full_name, l.academic_title, l.email, \
                u.code AS unit_code, u.name_vi AS unit_name_vi, u.name_en AS unit_name_en, \
                l.department, l.research_keywords, l.source_kind, l.assigned_section_count \
         FROM public.lecturers l \
         JOIN public.units u ON u.id = l.unit_id \
         WHERE ($1::text IS NULL OR UPPER(u.code) = UPPER($1)) \
           AND ($2::text IS NULL OR l.source_kind = $2) \
           AND ($3::text IS NULL OR l.full_name ILIKE $3 OR l.code ILIKE $3 OR COALESCE(l.email, '') ILIKE $3 OR COALESCE(l.department, '') ILIKE $3) \
         ORDER BY (l.source_kind = 'official_portal') DESC, l.assigned_section_count DESC, l.full_name ASC \
         LIMIT $4 OFFSET $5",
    )
    .bind(unit)
    .bind(src)
    .bind(&search)
    .bind(page_size)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(json!({
        "page": page,
        "page_size": page_size,
        "total": total,
        "max_assigned_sections_named": max_named,
        "lecturers": lecturers
    })))
}
