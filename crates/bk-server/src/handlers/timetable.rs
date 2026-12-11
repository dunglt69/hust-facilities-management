use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::header::CONTENT_TYPE;
use bk_domain::audit::AuditOutcome;
use bk_domain::policy::HustRole;
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::db::{RlsContext, append_audit_in_tx, begin_rls_tx};
use crate::error::ApiError;
use crate::handlers::format_rfc3339;
use crate::middleware::AuthenticatedUser;
use crate::state::AppState;
use crate::xlsx::{XlsxError, parse_timetable_xlsx};

pub(crate) const TIMETABLE_LOCK_NAMESPACE: i32 = 4;

#[derive(Debug, Serialize)]
pub struct ActiveTermResponse {
    pub term_code: String,
    pub source_filename: Option<String>,
    pub row_count: i32,
    pub updated_at: String,
}

/// `GET /api/v1/system/active-term` — Public pre-login endpoint returning the single active HUST term.
pub async fn get_active_term(
    State(state): State<AppState>,
) -> Result<Json<ActiveTermResponse>, ApiError> {
    #[derive(sqlx::FromRow)]
    struct TermRow {
        term_code: String,
        source_filename: Option<String>,
        row_count: i32,
        updated_at: OffsetDateTime,
    }

    let row: Option<TermRow> = sqlx::query_as(
        "SELECT term_code, source_filename, row_count, updated_at \
         FROM public.system_active_term WHERE id = TRUE",
    )
    .fetch_optional(&state.pool)
    .await?;

    match row {
        Some(r) => Ok(Json(ActiveTermResponse {
            term_code: r.term_code,
            source_filename: r.source_filename,
            row_count: r.row_count,
            updated_at: format_rfc3339(r.updated_at),
        })),
        None => Ok(Json(ActiveTermResponse {
            term_code: "20261".to_owned(),
            source_filename: Some("TKB20261-FULL.xlsx".to_owned()),
            row_count: 0,
            updated_at: format_rfc3339(OffsetDateTime::now_utc()),
        })),
    }
}

fn sanitize_filename(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("timetable.xlsx")
        .trim();
    let clean: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' '))
        .take(120)
        .collect();
    if clean.trim().is_empty() {
        "timetable.xlsx".to_owned()
    } else {
        clean.trim().to_owned()
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn extract_multipart_file(content_type: &str, body: &[u8]) -> Result<(String, Vec<u8>), ApiError> {
    let boundary = content_type
        .split(';')
        .skip(1)
        .find_map(|part| {
            let trimmed = part.trim();
            let (k, v) = trimmed.split_once('=')?;
            if k.trim().eq_ignore_ascii_case("boundary") {
                Some(v.trim().trim_matches('"').to_owned())
            } else {
                None
            }
        })
        .filter(|b| !b.is_empty())
        .ok_or_else(|| {
            ApiError::bad_request(
                "invalid_multipart",
                "Thiếu tham số boundary trong yêu cầu multipart/form-data.",
            )
        })?;

    let delim = format!("--{boundary}").into_bytes();
    let mut pos = find_bytes(body, &delim).ok_or_else(|| {
        ApiError::bad_request("invalid_multipart", "Dữ liệu multipart không hợp lệ.")
    })?;

    while pos < body.len() {
        pos += delim.len();
        if body.get(pos..pos + 2) == Some(b"--") {
            break;
        }
        if body.get(pos..pos + 2) == Some(b"\r\n") {
            pos += 2;
        } else if body.get(pos) == Some(&b'\n') {
            pos += 1;
        }

        let Some(hdr_end_rel) = find_bytes(&body[pos..], b"\r\n\r\n") else {
            break;
        };
        let hdr_bytes = &body[pos..pos + hdr_end_rel];
        let data_start = pos + hdr_end_rel + 4;
        let next_delim_rel = find_bytes(&body[data_start..], &delim).ok_or_else(|| {
            ApiError::bad_request("invalid_multipart", "Thiếu ranh giới kết thúc tệp tải lên.")
        })?;
        let mut data_end = data_start + next_delim_rel;
        if data_end >= 2 && body.get(data_end - 2..data_end) == Some(b"\r\n") {
            data_end -= 2;
        } else if data_end >= 1 && body.get(data_end - 1) == Some(&b'\n') {
            data_end -= 1;
        }

        let hdr_str = String::from_utf8_lossy(hdr_bytes);
        let mut is_file_field = false;
        let mut filename: Option<String> = None;
        for line in hdr_str.lines() {
            if line
                .to_ascii_lowercase()
                .starts_with("content-disposition:")
            {
                if line.contains("name=\"file\"") || line.contains("name=file") {
                    is_file_field = true;
                }
                if let Some(idx) = line.find("filename=\"") {
                    let rest = &line[idx + "filename=\"".len()..];
                    if let Some(end_q) = rest.find('"') {
                        filename = Some(rest[..end_q].to_owned());
                    }
                }
            }
        }

        if is_file_field || filename.is_some() {
            let fname = sanitize_filename(filename.as_deref().unwrap_or("timetable.xlsx"));
            return Ok((fname, body[data_start..data_end].to_vec()));
        }

        pos = data_start + next_delim_rel;
    }

    Err(ApiError::bad_request(
        "missing_file",
        "Không tìm thấy trường tệp 'file' trong yêu cầu tải lên.",
    ))
}

fn round_up_capacity(target: i32, is_lab: bool) -> i32 {
    let min_cap = if is_lab { 40 } else { 60 };
    let t = target.max(min_cap);
    if t <= 100 {
        ((t + 9) / 10) * 10
    } else {
        ((t + 19) / 20) * 20
    }
}

/// `POST /api/v1/admin/timetable/import` — Atomic single-term HUST `.xlsx` upload & DB sync.
pub async fn import_timetable(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let allowed = auth.actor.has_role(HustRole::AcademicAffairs)
        || auth.actor.has_role(HustRole::SystemAdmin);
    if !allowed {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ Ban Đào tạo (academic_affairs) hoặc Quản trị hệ thống mới có quyền đồng bộ thời khóa biểu Excel.",
        ));
    }

    if body.is_empty() {
        return Err(ApiError::bad_request(
            "empty_upload",
            "Tệp Excel tải lên đang trống.",
        ));
    }

    let content_type = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream");

    let (source_filename, xlsx_bytes) = if content_type
        .to_ascii_lowercase()
        .starts_with("multipart/form-data")
    {
        extract_multipart_file(content_type, &body)?
    } else {
        let raw_name = headers
            .get("x-filename")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("timetable.xlsx");
        (sanitize_filename(raw_name), body.to_vec())
    };

    if xlsx_bytes.len() < 22 || !xlsx_bytes.starts_with(b"PK") {
        return Err(ApiError::unprocessable(
            "invalid_xlsx",
            "Tệp tải lên không phải tệp Excel .xlsx hợp lệ.",
        ));
    }

    let parsed = tokio::task::spawn_blocking(move || parse_timetable_xlsx(&xlsx_bytes))
        .await
        .map_err(|e| ApiError::internal(format!("XLSX parser worker error: {e}")))?
        .map_err(|err| match err {
            XlsxError::InvalidZipFormat => ApiError::bad_request("invalid_xlsx", err.to_string()),
            other => ApiError::unprocessable("invalid_xlsx_schema", other.to_string()),
        })?;

    let worker_ctx = RlsContext::system_worker();
    let mut tx = begin_rls_tx(&state.pool, &worker_ctx).await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1, 0)")
        .bind(TIMETABLE_LOCK_NAMESPACE)
        .execute(&mut *tx)
        .await?;

    // Resolve lookup maps for units, buildings, and rooms
    let unit_rows: Vec<(Uuid, String, Option<String>)> =
        sqlx::query_as("SELECT id, code, tkb_unit_name FROM public.units")
            .fetch_all(&mut *tx)
            .await?;
    let mut unit_ids: HashMap<String, Uuid> = HashMap::with_capacity(unit_rows.len() * 2);
    for (uid, code, tkb_name) in unit_rows {
        unit_ids.insert(code.to_ascii_uppercase(), uid);
        if let Some(tn) = tkb_name {
            unit_ids.insert(tn.to_ascii_uppercase(), uid);
        }
    }

    let bld_rows: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, code FROM public.buildings")
        .fetch_all(&mut *tx)
        .await?;
    let building_ids: HashMap<String, Uuid> = bld_rows
        .into_iter()
        .map(|(id, code)| (code.to_ascii_uppercase(), id))
        .collect();

    #[derive(sqlx::FromRow)]
    struct RoomMeta {
        id: Uuid,
        code: String,
        building_id: Uuid,
        building_code: String,
        kind: String,
        capacity: i32,
    }
    let room_rows: Vec<RoomMeta> = sqlx::query_as(
        "SELECT r.id, r.code, r.building_id, b.code AS building_code, r.kind::text AS kind, r.capacity \
         FROM public.rooms r \
         JOIN public.buildings b ON b.id = r.building_id",
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut rooms_by_code: HashMap<String, RoomMeta> = HashMap::with_capacity(room_rows.len());
    for rm in room_rows {
        rooms_by_code.insert(rm.code.to_ascii_uppercase(), rm);
    }

    // Track matched rooms & peak enrollment for automatic upward capacity upgrade
    let mut matched_room_ids: HashSet<Uuid> = HashSet::new();
    let mut peak_enroll_by_room: HashMap<Uuid, (i32, bool, i32)> = HashMap::new();
    for r in &parsed.rows {
        if let Some(rm) = rooms_by_code.get(&r.room_code.to_ascii_uppercase()) {
            matched_room_ids.insert(rm.id);
            let peak = r.sl_dk.max(r.sl_max);
            if peak > rm.capacity {
                let entry = peak_enroll_by_room.entry(rm.id).or_insert((
                    peak,
                    rm.kind == "lab",
                    rm.capacity,
                ));
                if peak > entry.0 {
                    entry.0 = peak;
                }
            }
        }
    }

    let mut rooms_capacity_upgraded = 0_usize;
    for (rid, (peak, is_lab, cur_cap)) in peak_enroll_by_room {
        let new_cap = round_up_capacity(peak, is_lab);
        if new_cap > cur_cap {
            sqlx::query(
                "UPDATE public.rooms \
                 SET capacity = $2, effective_capacity = GREATEST(effective_capacity, $2), updated_at = now() \
                 WHERE id = $1",
            )
            .bind(rid)
            .bind(new_cap)
            .execute(&mut *tx)
            .await?;
            rooms_capacity_upgraded += 1;
        }
    }

    // Atomically replace tkb_schedules with the single active term from this workbook
    sqlx::query("DELETE FROM public.tkb_schedules")
        .execute(&mut *tx)
        .await?;

    for chunk in parsed.rows.chunks(1000) {
        let n = chunk.len();
        let mut term_codes = Vec::with_capacity(n);
        let mut class_codes = Vec::with_capacity(n);
        let mut parent_codes: Vec<Option<String>> = Vec::with_capacity(n);
        let mut course_codes = Vec::with_capacity(n);
        let mut course_names = Vec::with_capacity(n);
        let mut class_types = Vec::with_capacity(n);
        let mut unit_id_col: Vec<Option<Uuid>> = Vec::with_capacity(n);
        let mut unit_code_col: Vec<Option<String>> = Vec::with_capacity(n);
        let mut room_id_col: Vec<Option<Uuid>> = Vec::with_capacity(n);
        let mut room_code_col = Vec::with_capacity(n);
        let mut bld_id_col: Vec<Option<Uuid>> = Vec::with_capacity(n);
        let mut bld_code_col = Vec::with_capacity(n);
        let mut dow_col = Vec::with_capacity(n);
        let mut shift_col = Vec::with_capacity(n);
        let mut start_col = Vec::with_capacity(n);
        let mut end_col = Vec::with_capacity(n);
        let mut time_text_col = Vec::with_capacity(n);
        let mut weeks_csv_col = Vec::with_capacity(n);
        let mut weeks_raw_col: Vec<Option<String>> = Vec::with_capacity(n);
        let mut sl_dk_col = Vec::with_capacity(n);
        let mut sl_max_col = Vec::with_capacity(n);
        let mut status_col = Vec::with_capacity(n);

        for r in chunk {
            let room_match = rooms_by_code.get(&r.room_code.to_ascii_uppercase());
            let resolved_bcode = room_match
                .map(|m| m.building_code.clone())
                .unwrap_or_else(|| r.building_code.clone());
            let resolved_bid = room_match.map(|m| m.building_id).or_else(|| {
                building_ids
                    .get(&resolved_bcode.to_ascii_uppercase())
                    .copied()
            });
            let resolved_uid = r
                .unit_code
                .as_deref()
                .and_then(|uc| unit_ids.get(&uc.to_ascii_uppercase()).copied());

            term_codes.push(r.term_code.as_str());
            class_codes.push(r.class_code.as_str());
            parent_codes.push(r.parent_class_code.clone());
            course_codes.push(r.course_code.as_str());
            course_names.push(r.course_name.as_str());
            class_types.push(r.class_type.as_str());
            unit_id_col.push(resolved_uid);
            unit_code_col.push(r.unit_code.clone());
            room_id_col.push(room_match.map(|m| m.id));
            room_code_col.push(r.room_code.as_str());
            bld_id_col.push(resolved_bid);
            bld_code_col.push(resolved_bcode);
            dow_col.push(r.day_of_week);
            shift_col.push(r.shift.as_str());
            start_col.push(r.start_min);
            end_col.push(r.end_min);
            time_text_col.push(r.time_text.as_str());
            let csv = r
                .weeks
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",");
            weeks_csv_col.push(csv);
            weeks_raw_col.push(r.weeks_raw.clone());
            sl_dk_col.push(r.sl_dk);
            sl_max_col.push(r.sl_max);
            status_col.push(r.status.as_str());
        }

        sqlx::query(
            "INSERT INTO public.tkb_schedules \
             (term_code, class_code, parent_class_code, course_code, course_name, class_type, \
              unit_id, unit_code, room_id, room_code, building_id, building_code, \
              day_of_week, shift, start_min, end_min, time_text, weeks, weeks_raw, \
              sl_dk, sl_max, status) \
             SELECT u.term_code, u.class_code, u.parent_class_code, u.course_code, u.course_name, u.class_type, \
                    u.unit_id, u.unit_code, u.room_id, u.room_code, u.building_id, u.building_code, \
                    u.day_of_week, u.shift, u.start_min, u.end_min, u.time_text, \
                    CASE WHEN u.weeks_csv = '' THEN '{}'::smallint[] ELSE string_to_array(u.weeks_csv, ',')::smallint[] END, \
                    u.weeks_raw, u.sl_dk, u.sl_max, u.status \
             FROM UNNEST( \
               $1::text[], $2::text[], $3::text[], $4::text[], $5::text[], $6::text[], \
               $7::uuid[], $8::text[], $9::uuid[], $10::text[], $11::uuid[], $12::text[], \
               $13::smallint[], $14::text[], $15::smallint[], $16::smallint[], $17::text[], \
               $18::text[], $19::text[], $20::int[], $21::int[], $22::text[] \
             ) AS u( \
               term_code, class_code, parent_class_code, course_code, course_name, class_type, \
               unit_id, unit_code, room_id, room_code, building_id, building_code, \
               day_of_week, shift, start_min, end_min, time_text, \
               weeks_csv, weeks_raw, sl_dk, sl_max, status \
             )",
        )
        .bind(&term_codes)
        .bind(&class_codes)
        .bind(&parent_codes)
        .bind(&course_codes)
        .bind(&course_names)
        .bind(&class_types)
        .bind(&unit_id_col)
        .bind(&unit_code_col)
        .bind(&room_id_col)
        .bind(&room_code_col)
        .bind(&bld_id_col)
        .bind(&bld_code_col)
        .bind(&dow_col)
        .bind(&shift_col)
        .bind(&start_col)
        .bind(&end_col)
        .bind(&time_text_col)
        .bind(&weeks_csv_col)
        .bind(&weeks_raw_col)
        .bind(&sl_dk_col)
        .bind(&sl_max_col)
        .bind(&status_col)
        .execute(&mut *tx)
        .await?;
    }

    let imported_rows = parsed.rows.len();
    let imported_i32 = i32::try_from(imported_rows).unwrap_or(i32::MAX);
    let rooms_matched = matched_room_ids.len();

    sqlx::query(
        "INSERT INTO public.system_active_term (id, term_code, source_filename, row_count, imported_by, updated_at) \
         VALUES (TRUE, $1, $2, $3, $4, now()) \
         ON CONFLICT (id) DO UPDATE SET \
           term_code = EXCLUDED.term_code, \
           source_filename = EXCLUDED.source_filename, \
           row_count = EXCLUDED.row_count, \
           imported_by = EXCLUDED.imported_by, \
           updated_at = now()",
    )
    .bind(&parsed.term_code)
    .bind(&source_filename)
    .bind(imported_i32)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &worker_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "timetable.imported",
        "timetable",
        None,
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({
            "term_code": &parsed.term_code,
            "source_filename": &source_filename,
            "imported_rows": imported_rows,
            "skipped_rows": parsed.skipped_rows,
            "rooms_matched": rooms_matched,
            "rooms_capacity_upgraded": rooms_capacity_upgraded
        }),
    )
    .await?;

    tx.commit().await?;

    Ok(Json(json!({
        "ok": true,
        "term_code": parsed.term_code,
        "source_filename": source_filename,
        "imported_rows": imported_rows,
        "skipped_rows": parsed.skipped_rows,
        "rooms_matched": rooms_matched,
        "rooms_capacity_upgraded": rooms_capacity_upgraded
    })))
}
