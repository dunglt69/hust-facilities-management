use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use bk_domain::time_slots::{MinuteRange, format_minutes, free_gaps};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::db::{RlsContext, begin_rls_tx};
use crate::error::ApiError;
use crate::handlers::incidents::IncidentDto;
use crate::handlers::{
    clip_utc_range_to_ict_day, format_iso_date, format_rfc3339, ict_date_min_to_utc,
    incident_tier_label_vi, resolve_query_window,
};
use crate::middleware::AuthenticatedUser;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct RoomAvailabilityQuery {
    pub date: Option<String>,
    pub week: Option<i16>,
    pub day_of_week: Option<i16>,
    pub start_min: Option<i16>,
    pub end_min: Option<i16>,
    pub building: Option<String>,
    pub kind: Option<String>,
    pub min_cap: Option<i32>,
    pub q: Option<String>,
    pub only_free: Option<bool>,
    pub availability: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct NextClassDto {
    pub course_code: String,
    pub course_name: String,
    pub start_min: i16,
    pub end_min: i16,
    pub time_text: String,
}

#[derive(Debug, Serialize)]
pub struct FreeGapDto {
    pub start_min: i16,
    pub end_min: i16,
}

#[derive(Debug, Serialize)]
pub struct RoomAvailabilityItemDto {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub building_id: Uuid,
    pub building_code: String,
    pub building_tier: String,
    pub has_building_manager: bool,
    pub floor: i16,
    pub wing: Option<String>,
    pub kind: String,
    pub capacity: i32,
    pub effective_capacity: i32,
    pub status: String,
    pub is_bookable: bool,
    pub equipment: Value,
    pub qr_hmac_token: String,
    pub availability_state: String,
    pub free_until_min: Option<i16>,
    pub free_until_text: Option<String>,
    pub next_class: Option<NextClassDto>,
    pub free_gaps: Vec<FreeGapDto>,
    pub open_incident_count: i64,
    pub lab_id: Option<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct RoomAvailabilityQueryEcho {
    pub date: String,
    pub week: i16,
    pub day_of_week: i16,
    pub start_min: i16,
    pub end_min: i16,
}

#[derive(Debug, Serialize)]
pub struct RoomAvailabilitySummary {
    pub total_matching: usize,
    pub free: usize,
    pub free_full: usize,
    pub free_partial: usize,
    pub occupied: usize,
    pub maintenance_or_degraded: usize,
}

#[derive(Debug, Serialize)]
pub struct RoomAvailabilityResponse {
    pub query: RoomAvailabilityQueryEcho,
    pub summary: RoomAvailabilitySummary,
    pub rooms: Vec<RoomAvailabilityItemDto>,
}

struct OccupiedSlot {
    range: MinuteRange,
    course_code: String,
    course_name: String,
}

/// Flagship HUST campus building display priority for `/api/v1/rooms/availability`.
///
/// Core academic & flagship buildings (`C7`, `B1`, `D3..D9`, `TQB`, `TC`, `C1..C10`, `T`)
/// surface first in canonical campus order, followed by other main campus buildings, with
/// off-campus/annex venues (`15B-TQBuu`, `NO3-15-TQB`, `No5-40TQB`, etc.) ordered last.
#[must_use]
pub(crate) fn building_display_priority(building_code: &str) -> (u16, u8) {
    let upper = building_code.trim().to_ascii_uppercase();
    let core_rank = match upper.as_str() {
        "C7" => 1,
        "B1" => 2,
        "D3" => 3,
        "D3-5" => 4,
        "D5" => 5,
        "D6" => 6,
        "D7" => 7,
        "D8" => 8,
        "D9" => 9,
        "TQB" => 10,
        "TC" => 11,
        "C1" => 12,
        "C2" => 13,
        "C3" => 14,
        "C4" => 15,
        "C5" => 16,
        "C9" => 17,
        "C10" => 18,
        "T" => 19,
        _ => 100,
    };
    let annex_tier = if upper.starts_with("15B") || upper.starts_with("NO") {
        2
    } else {
        1
    };
    (core_rank, annex_tier)
}

pub async fn compute_rooms_availability(
    state: &AppState,
    q: &RoomAvailabilityQuery,
) -> Result<RoomAvailabilityResponse, ApiError> {
    let win = resolve_query_window(
        q.date.as_deref(),
        q.week,
        q.day_of_week,
        q.start_min,
        q.end_min,
    )?;
    let window = MinuteRange::new(win.start_min, win.end_min)
        .map_err(|e| ApiError::bad_request("invalid_time_range", e.to_string()))?;

    let day_start_utc = ict_date_min_to_utc(win.date, 0)?;
    let day_end_utc = ict_date_min_to_utc(win.date, 1440)?;

    let building_filter = q.building.as_deref().filter(|s| !s.trim().is_empty());
    let kind_filter = q.kind.as_deref().filter(|s| !s.trim().is_empty());
    let search_filter =
        q.q.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));

    let mut tx = begin_rls_tx(&state.pool, &RlsContext::system_worker()).await?;

    #[derive(sqlx::FromRow)]
    struct RoomRow {
        id: Uuid,
        code: String,
        name: String,
        building_id: Uuid,
        building_code: String,
        building_tier: String,
        has_building_manager: bool,
        floor: i16,
        wing: Option<String>,
        kind: String,
        capacity: i32,
        effective_capacity: i32,
        status: String,
        is_bookable: bool,
        equipment: Value,
        qr_hmac_token: String,
        lab_id: Option<Uuid>,
    }

    let mut rooms: Vec<RoomRow> = sqlx::query_as(
        "SELECT r.id, r.code, r.name, r.building_id, b.code AS building_code, \
                b.governance_tier::text AS building_tier, b.has_building_manager, \
                r.floor, r.wing, r.kind::text AS kind, r.capacity, r.effective_capacity, \
                r.status::text AS status, r.is_bookable, r.equipment, r.qr_hmac_token, l.id AS lab_id \
         FROM public.rooms r \
         JOIN public.buildings b ON b.id = r.building_id \
         LEFT JOIN public.labs l ON l.room_id = r.id \
         WHERE ($1::text IS NULL OR UPPER(b.code) = UPPER($1)) \
           AND ($2::text IS NULL OR r.kind::text = $2) \
           AND ($3::int IS NULL OR r.effective_capacity >= $3) \
           AND ($4::text IS NULL OR r.code ILIKE $4 OR r.name ILIKE $4 OR b.code ILIKE $4 OR b.name_vi ILIKE $4 OR COALESCE(b.name_en, '') ILIKE $4 OR r.equipment::text ILIKE $4) \
         ORDER BY CASE UPPER(b.code) \
                    WHEN 'C7' THEN 1 \
                    WHEN 'B1' THEN 2 \
                    WHEN 'D3' THEN 3 \
                    WHEN 'D3-5' THEN 4 \
                    WHEN 'D5' THEN 5 \
                    WHEN 'D6' THEN 6 \
                    WHEN 'D7' THEN 7 \
                    WHEN 'D8' THEN 8 \
                    WHEN 'D9' THEN 9 \
                    WHEN 'TQB' THEN 10 \
                    WHEN 'TC' THEN 11 \
                    WHEN 'C1' THEN 12 \
                    WHEN 'C2' THEN 13 \
                    WHEN 'C3' THEN 14 \
                    WHEN 'C4' THEN 15 \
                    WHEN 'C5' THEN 16 \
                    WHEN 'C9' THEN 17 \
                    WHEN 'C10' THEN 18 \
                    WHEN 'T' THEN 19 \
                    ELSE 100 \
                  END ASC, \
                  CASE WHEN UPPER(b.code) LIKE '15B%' OR UPPER(b.code) LIKE 'NO%' THEN 2 ELSE 1 END ASC, \
                  b.code ASC, \
                  r.code ASC",
    )
    .bind(building_filter)
    .bind(kind_filter)
    .bind(q.min_cap)
    .bind(&search_filter)
    .fetch_all(&mut *tx)
    .await?;

    rooms.sort_by(|a, b| {
        building_display_priority(&a.building_code)
            .cmp(&building_display_priority(&b.building_code))
            .then_with(|| a.building_code.cmp(&b.building_code))
            .then_with(|| a.code.cmp(&b.code))
    });

    let room_ids: Vec<Uuid> = rooms.iter().map(|r| r.id).collect();

    // Fetch all timetable entries on (week, day_of_week) for matched rooms
    #[derive(sqlx::FromRow)]
    struct TimetableBusyRow {
        room_id: Uuid,
        course_code: String,
        course_name: String,
        start_min: i16,
        end_min: i16,
    }
    let timetable_rows: Vec<TimetableBusyRow> = if room_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            "SELECT room_id, course_code, course_name, start_min, end_min \
             FROM public.tkb_schedules \
             WHERE room_id = ANY($1) \
               AND day_of_week = $2 \
               AND $3 = ANY(weeks) \
             ORDER BY start_min ASC",
        )
        .bind(&room_ids)
        .bind(win.day_of_week)
        .bind(win.week)
        .fetch_all(&mut *tx)
        .await?
    };

    // Fetch active room allocations overlapping that ICT calendar day
    #[derive(sqlx::FromRow)]
    struct AllocBusyRow {
        room_id: Uuid,
        purpose: String,
        title: String,
        start_at: OffsetDateTime,
        end_at: OffsetDateTime,
    }
    let alloc_rows: Vec<AllocBusyRow> = if room_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            "SELECT room_id, purpose::text AS purpose, title, \
                    lower(time_range) AS start_at, upper(time_range) AS end_at \
             FROM public.room_allocations \
             WHERE room_id = ANY($1) \
               AND status IN ('active', 'checked_in') \
               AND time_range && tstzrange($2, $3, '[)') \
             ORDER BY lower(time_range) ASC",
        )
        .bind(&room_ids)
        .bind(day_start_utc)
        .bind(day_end_utc)
        .fetch_all(&mut *tx)
        .await?
    };

    // Fetch open incident counts per room
    let inc_rows: Vec<(Uuid, i64)> = if room_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            "SELECT room_id, COUNT(*)::bigint \
             FROM public.facility_incidents \
             WHERE room_id = ANY($1) \
               AND status IN ('open', 'triaged', 'in_progress', 'escalated_csvc') \
             GROUP BY room_id",
        )
        .bind(&room_ids)
        .fetch_all(&mut *tx)
        .await?
    };

    tx.commit().await?;

    let mut slots_by_room: HashMap<Uuid, Vec<OccupiedSlot>> = HashMap::new();
    for t in timetable_rows {
        if let Ok(range) = MinuteRange::new(t.start_min, t.end_min) {
            slots_by_room
                .entry(t.room_id)
                .or_default()
                .push(OccupiedSlot {
                    range,
                    course_code: t.course_code,
                    course_name: t.course_name,
                });
        }
    }
    for a in alloc_rows {
        if let Some((s, e)) = clip_utc_range_to_ict_day(win.date, a.start_at, a.end_at)
            && let Ok(range) = MinuteRange::new(s, e)
        {
            slots_by_room
                .entry(a.room_id)
                .or_default()
                .push(OccupiedSlot {
                    range,
                    course_code: a.purpose.to_ascii_uppercase(),
                    course_name: a.title,
                });
        }
    }

    let inc_map: HashMap<Uuid, i64> = inc_rows.into_iter().collect();

    let mut out_rooms = Vec::with_capacity(rooms.len());
    let mut free = 0_usize;
    let mut occupied = 0_usize;
    let mut maintenance_or_degraded = 0_usize;

    for r in rooms {
        let open_incident_count = inc_map.get(&r.id).copied().unwrap_or(0);
        let room_slots = slots_by_room.get(&r.id).map(Vec::as_slice).unwrap_or(&[]);
        let occupied_ranges: Vec<MinuteRange> = room_slots.iter().map(|s| s.range).collect();
        let gaps = free_gaps(&occupied_ranges, window);

        let is_maint_or_degraded =
            matches!(r.status.as_str(), "maintenance" | "closed" | "degraded");
        let has_overlap = room_slots.iter().any(|s| s.range.overlaps(window));

        // Strict binary availability model: "maintenance", "occupied", or "free" (zero "free_partial")
        let availability_state = if is_maint_or_degraded {
            "maintenance".to_owned()
        } else if has_overlap {
            "occupied".to_owned()
        } else {
            "free".to_owned()
        };

        let next_event = if availability_state == "occupied" {
            room_slots
                .iter()
                .filter(|s| s.range.overlaps(window))
                .min_by_key(|s| (s.range.start_min, s.range.end_min))
                .or_else(|| {
                    room_slots
                        .iter()
                        .filter(|s| s.range.start_min >= win.start_min)
                        .min_by_key(|s| (s.range.start_min, s.range.end_min))
                })
        } else {
            room_slots
                .iter()
                .filter(|s| s.range.start_min >= win.start_min)
                .min_by_key(|s| (s.range.start_min, s.range.end_min))
        };

        let next_class = next_event.map(|s| NextClassDto {
            course_code: s.course_code.clone(),
            course_name: s.course_name.clone(),
            start_min: s.range.start_min,
            end_min: s.range.end_min,
            time_text: s.range.format_hhmm_colon(),
        });

        let free_until_min = if availability_state == "free" {
            next_event.map(|s| s.range.start_min)
        } else {
            None
        };
        let free_until_text = free_until_min.map(format_minutes);

        if q.only_free == Some(true) && availability_state != "free" {
            continue;
        }
        if let Some(ref want) = q.availability {
            let w = want.trim();
            if !w.is_empty() && w != "all" {
                let matches_filter = match w {
                    "free" | "free_full" => availability_state == "free",
                    "maintenance" | "degraded" => availability_state == "maintenance",
                    other => availability_state == other,
                };
                if !matches_filter {
                    continue;
                }
            }
        }

        match availability_state.as_str() {
            "free" => free += 1,
            "occupied" => occupied += 1,
            "maintenance" => maintenance_or_degraded += 1,
            _ => {}
        }

        let is_bookable = r.is_bookable && r.kind != "lab";

        out_rooms.push(RoomAvailabilityItemDto {
            id: r.id,
            code: r.code,
            name: r.name,
            building_id: r.building_id,
            building_code: r.building_code,
            building_tier: r.building_tier,
            has_building_manager: r.has_building_manager,
            floor: r.floor,
            wing: r.wing,
            kind: r.kind,
            capacity: r.capacity,
            effective_capacity: r.effective_capacity,
            status: r.status,
            is_bookable,
            equipment: r.equipment,
            qr_hmac_token: r.qr_hmac_token,
            availability_state,
            free_until_min,
            free_until_text,
            next_class,
            free_gaps: gaps
                .into_iter()
                .map(|g| FreeGapDto {
                    start_min: g.start_min,
                    end_min: g.end_min,
                })
                .collect(),
            open_incident_count,
            lab_id: r.lab_id,
        });
    }

    Ok(RoomAvailabilityResponse {
        query: RoomAvailabilityQueryEcho {
            date: format_iso_date(win.date),
            week: win.week,
            day_of_week: win.day_of_week,
            start_min: win.start_min,
            end_min: win.end_min,
        },
        summary: RoomAvailabilitySummary {
            total_matching: out_rooms.len(),
            free,
            free_full: free,
            free_partial: 0,
            occupied,
            maintenance_or_degraded,
        },
        rooms: out_rooms,
    })
}

/// `GET /api/v1/rooms/availability`
pub async fn room_availability(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
    Query(q): Query<RoomAvailabilityQuery>,
) -> Result<Json<RoomAvailabilityResponse>, ApiError> {
    let resp = compute_rooms_availability(&state, &q).await?;
    Ok(Json(resp))
}

#[derive(Debug, Deserialize)]
pub struct RoomScheduleQuery {
    pub date: Option<String>,
    pub week: Option<i16>,
    pub day_of_week: Option<i16>,
}

/// `GET /api/v1/rooms/{code}/schedule`
pub async fn room_schedule(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(code): Path<String>,
    Query(q): Query<RoomScheduleQuery>,
) -> Result<Json<Value>, ApiError> {
    let win = resolve_query_window(q.date.as_deref(), q.week, q.day_of_week, None, None)?;
    let day_start_utc = ict_date_min_to_utc(win.date, 0)?;
    let day_end_utc = ict_date_min_to_utc(win.date, 1440)?;

    #[derive(sqlx::FromRow, Serialize)]
    struct RoomHeader {
        id: Uuid,
        code: String,
        building_code: String,
        building_tier: String,
        has_building_manager: bool,
        kind: String,
        is_bookable: bool,
        capacity: i32,
        effective_capacity: i32,
        status: String,
        floor: i16,
        wing: Option<String>,
        equipment: Value,
        qr_hmac_token: String,
    }

    let mut room: RoomHeader = sqlx::query_as(
        "SELECT r.id, r.code, b.code AS building_code, b.governance_tier::text AS building_tier, \
                b.has_building_manager, r.kind::text AS kind, r.is_bookable, r.capacity, \
                r.effective_capacity, r.status::text AS status, \
                r.floor, r.wing, r.equipment, r.qr_hmac_token \
         FROM public.rooms r \
         JOIN public.buildings b ON b.id = r.building_id \
         WHERE UPPER(r.code) = UPPER($1)",
    )
    .bind(code.trim())
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ApiError::not_found(format!("Không tìm thấy phòng '{code}'")))?;
    room.is_bookable = room.is_bookable && room.kind != "lab";

    #[derive(sqlx::FromRow, Serialize)]
    struct TimetableEntryDto {
        id: Uuid,
        class_code: String,
        course_code: String,
        course_name: String,
        class_type: String,
        unit_code: Option<String>,
        lecturer_name: Option<String>,
        day_of_week: i16,
        shift: String,
        start_min: i16,
        end_min: i16,
        time_text: String,
        weeks: Vec<i16>,
        sl_dk: i32,
        sl_max: i32,
    }

    let timetable_entries: Vec<TimetableEntryDto> = sqlx::query_as(
        "SELECT ts.id, ts.class_code, ts.course_code, ts.course_name, ts.class_type, \
                ts.unit_code, l.full_name AS lecturer_name, ts.day_of_week, ts.shift, \
                ts.start_min, ts.end_min, ts.time_text, ts.weeks, ts.sl_dk, ts.sl_max \
         FROM public.tkb_schedules ts \
         LEFT JOIN public.lecturers l ON l.id = ts.lecturer_id \
         WHERE ts.room_id = $1 \
           AND ($2::smallint IS NULL OR $2 = ANY(ts.weeks)) \
           AND ($3::smallint IS NULL OR ts.day_of_week = $3) \
         ORDER BY ts.day_of_week ASC, ts.start_min ASC",
    )
    .bind(room.id)
    .bind(q.week.or(Some(win.week)))
    .bind(q.day_of_week)
    .fetch_all(&state.pool)
    .await?;

    #[derive(sqlx::FromRow)]
    struct AllocRow {
        id: Uuid,
        purpose: String,
        title: String,
        owner_name: String,
        start_at: OffsetDateTime,
        end_at: OffsetDateTime,
        status: String,
    }

    let alloc_rows: Vec<AllocRow> = sqlx::query_as(
        "SELECT ra.id, ra.purpose::text AS purpose, ra.title, u.full_name AS owner_name, \
                lower(ra.time_range) AS start_at, upper(ra.time_range) AS end_at, \
                ra.status::text AS status \
         FROM public.room_allocations ra \
         JOIN public.users u ON u.id = ra.owner_id \
         WHERE ra.room_id = $1 \
           AND ra.status IN ('active', 'checked_in') \
           AND ra.time_range && tstzrange($2 - INTERVAL '7 days', $3 + INTERVAL '14 days', '[)') \
         ORDER BY lower(ra.time_range) ASC",
    )
    .bind(room.id)
    .bind(day_start_utc)
    .bind(day_end_utc)
    .fetch_all(&state.pool)
    .await?;

    let allocations: Vec<Value> = alloc_rows
        .into_iter()
        .map(|a| {
            json!({
                "id": a.id,
                "purpose": a.purpose,
                "title": a.title,
                "owner_name": a.owner_name,
                "start_at": format_rfc3339(a.start_at),
                "end_at": format_rfc3339(a.end_at),
                "status": a.status
            })
        })
        .collect();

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
            sla_due_at: OffsetDateTime,
            auto_degraded_room: bool,
            blocks_room: bool,
            reported_via_qr: bool,
            resolution_note: Option<String>,
            created_at: OffsetDateTime,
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
             WHERE fi.room_id = $1 \
               AND fi.status IN ('open', 'triaged', 'in_progress', 'escalated_csvc') \
             ORDER BY fi.created_at DESC",
        )
        .bind(room.id)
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
        "room": room,
        "week": win.week,
        "day_of_week": win.day_of_week,
        "tkb_entries": timetable_entries,
        "allocations": allocations,
        "open_incidents": open_incidents
    })))
}

#[derive(Debug, Deserialize)]
pub struct TimetableQuery {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub unit: Option<String>,
    pub building: Option<String>,
    pub room: Option<String>,
    pub course: Option<String>,
    pub lecturer: Option<String>,
    pub day_of_week: Option<i16>,
    pub shift: Option<String>,
    pub week: Option<i16>,
    pub q: Option<String>,
}

/// `GET /api/v1/tkb`
pub async fn list_timetable(
    State(state): State<AppState>,
    _auth: AuthenticatedUser,
    Query(q): Query<TimetableQuery>,
) -> Result<Json<Value>, ApiError> {
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 200);
    let offset = (page - 1) * page_size;

    let unit = q.unit.as_deref().filter(|s| !s.trim().is_empty());
    let building = q.building.as_deref().filter(|s| !s.trim().is_empty());
    let room = q.room.as_deref().filter(|s| !s.trim().is_empty());
    let course = q.course.as_deref().filter(|s| !s.trim().is_empty());
    let lecturer_pat = q
        .lecturer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{s}%"));
    let shift = q.shift.as_deref().filter(|s| !s.trim().is_empty());
    let search =
        q.q.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint \
         FROM public.tkb_schedules ts \
         LEFT JOIN public.lecturers l ON l.id = ts.lecturer_id \
         WHERE ($1::text IS NULL OR UPPER(COALESCE(ts.unit_code, '')) = UPPER($1)) \
           AND ($2::text IS NULL OR UPPER(ts.building_code) = UPPER($2)) \
           AND ($3::text IS NULL OR UPPER(ts.room_code) = UPPER($3)) \
           AND ($4::text IS NULL OR UPPER(ts.course_code) = UPPER($4)) \
           AND ($5::text IS NULL OR COALESCE(ts.lecturer_code, '') ILIKE $5 OR COALESCE(l.full_name, '') ILIKE $5) \
           AND ($6::smallint IS NULL OR ts.day_of_week = $6) \
           AND ($7::text IS NULL OR ts.shift = $7) \
           AND ($8::smallint IS NULL OR $8 = ANY(ts.weeks)) \
           AND ($9::text IS NULL OR ts.course_code ILIKE $9 OR ts.course_name ILIKE $9 OR ts.class_code ILIKE $9 OR ts.room_code ILIKE $9 OR COALESCE(l.full_name, '') ILIKE $9)",
    )
    .bind(unit)
    .bind(building)
    .bind(room)
    .bind(course)
    .bind(&lecturer_pat)
    .bind(q.day_of_week)
    .bind(shift)
    .bind(q.week)
    .bind(&search)
    .fetch_one(&state.pool)
    .await?;

    #[derive(sqlx::FromRow, Serialize)]
    struct TimetableItemDto {
        id: Uuid,
        term_code: String,
        class_code: String,
        course_code: String,
        course_name: String,
        class_type: String,
        unit_code: Option<String>,
        lecturer_code: Option<String>,
        lecturer_name: Option<String>,
        lecturer_source_kind: Option<String>,
        room_code: String,
        building_code: String,
        day_of_week: i16,
        shift: String,
        start_min: i16,
        end_min: i16,
        time_text: String,
        weeks_raw: Option<String>,
        weeks: Vec<i16>,
        sl_dk: i32,
        sl_max: i32,
        status: String,
    }

    let items: Vec<TimetableItemDto> = sqlx::query_as(
        "SELECT ts.id, ts.term_code, ts.class_code, ts.course_code, ts.course_name, \
                ts.class_type, ts.unit_code, ts.lecturer_code, l.full_name AS lecturer_name, \
                l.source_kind AS lecturer_source_kind, ts.room_code, ts.building_code, \
                ts.day_of_week, ts.shift, ts.start_min, ts.end_min, ts.time_text, \
                ts.weeks_raw, ts.weeks, ts.sl_dk, ts.sl_max, ts.status \
         FROM public.tkb_schedules ts \
         LEFT JOIN public.lecturers l ON l.id = ts.lecturer_id \
         WHERE ($1::text IS NULL OR UPPER(COALESCE(ts.unit_code, '')) = UPPER($1)) \
           AND ($2::text IS NULL OR UPPER(ts.building_code) = UPPER($2)) \
           AND ($3::text IS NULL OR UPPER(ts.room_code) = UPPER($3)) \
           AND ($4::text IS NULL OR UPPER(ts.course_code) = UPPER($4)) \
           AND ($5::text IS NULL OR COALESCE(ts.lecturer_code, '') ILIKE $5 OR COALESCE(l.full_name, '') ILIKE $5) \
           AND ($6::smallint IS NULL OR ts.day_of_week = $6) \
           AND ($7::text IS NULL OR ts.shift = $7) \
           AND ($8::smallint IS NULL OR $8 = ANY(ts.weeks)) \
           AND ($9::text IS NULL OR ts.course_code ILIKE $9 OR ts.course_name ILIKE $9 OR ts.class_code ILIKE $9 OR ts.room_code ILIKE $9 OR COALESCE(l.full_name, '') ILIKE $9) \
         ORDER BY ts.day_of_week ASC, ts.start_min ASC, ts.building_code ASC, ts.room_code ASC \
         LIMIT $10 OFFSET $11",
    )
    .bind(unit)
    .bind(building)
    .bind(room)
    .bind(course)
    .bind(&lecturer_pat)
    .bind(q.day_of_week)
    .bind(shift)
    .bind(q.week)
    .bind(&search)
    .bind(page_size)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(json!({
        "page": page,
        "page_size": page_size,
        "total": total,
        "items": items
    })))
}

#[cfg(test)]
mod tests {
    use super::building_display_priority;

    #[test]
    fn flagship_buildings_sort_before_annexes() {
        let mut sample = vec![
            ("15B-TQBuu", "15B-TQBuu"),
            ("No5-40TQB", "No5-40TQB"),
            ("C10B", "C10B-203"),
            ("T", "T-102"),
            ("D3", "D3-101"),
            ("B1", "B1-106"),
            ("C7", "C7-103"),
            ("C7", "C7-101"),
            ("TQB", "TQB-501"),
        ];
        sample.sort_by(|a, b| {
            building_display_priority(a.0)
                .cmp(&building_display_priority(b.0))
                .then_with(|| a.0.cmp(b.0))
                .then_with(|| a.1.cmp(b.1))
        });
        let ordered_codes: Vec<&str> = sample.iter().map(|(_, r)| *r).collect();
        assert_eq!(
            ordered_codes,
            vec![
                "C7-101",
                "C7-103",
                "B1-106",
                "D3-101",
                "TQB-501",
                "T-102",
                "C10B-203",
                "15B-TQBuu",
                "No5-40TQB",
            ]
        );
    }
}
