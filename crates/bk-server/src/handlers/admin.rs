use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use bk_domain::audit::{AuditChainRecord, AuditOutcome};
use bk_domain::policy::{HustRole, PolicyEngine};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::db::{RlsContext, append_audit_in_tx, begin_rls_tx};
use crate::error::ApiError;
use crate::handlers::{
    format_rfc3339, ict_date_min_to_utc, parse_hust_role, parse_iso_date, parse_rfc3339,
};
use crate::middleware::AuthenticatedUser;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct DoorRosterQuery {
    pub building_code: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DoorRosterEntryDto {
    pub allocation_id: Option<Uuid>,
    pub building_id: Uuid,
    pub building_code: String,
    pub room_id: Uuid,
    pub room_code: String,
    pub activity_title: String,
    pub schedule_kind: String,
    pub open_at: String,
    pub close_at: String,
    pub pic_name: String,
    pub pic_email: String,
    pub is_after_hours: bool,
    pub entry_source: String,
    pub latest_check_action: Option<String>,
    pub latest_checked_at: Option<String>,
}

/// `GET /api/v1/security/door-roster` — Backed strictly by `v_security_daily_door_roster` (ZERO PINs!).
pub async fn security_door_roster(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<DoorRosterQuery>,
) -> Result<Json<Value>, ApiError> {
    if !PolicyEngine::can_view_door_roster(&auth.actor, None)
        && !auth.actor.has_role(HustRole::LabManager)
    {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ Tổ Bảo vệ, Ban QLTN, Quản lý Thư viện/Lab hoặc Ban Đào tạo/CSVC mới được xem lịch mở cửa.",
        ));
    }

    let mut tx = begin_rls_tx(&state.pool, &auth.rls_context()).await?;

    let (day_start, day_end) = match q.date.as_deref().and_then(parse_iso_date) {
        Some(d) => (
            Some(ict_date_min_to_utc(d, 0)?),
            Some(ict_date_min_to_utc(d, 1440)?),
        ),
        None => (None, None),
    };

    #[derive(sqlx::FromRow)]
    struct Row {
        allocation_id: Option<Uuid>,
        building_id: Uuid,
        building_code: String,
        room_id: Uuid,
        room_code: String,
        activity_title: String,
        schedule_kind: String,
        open_at: OffsetDateTime,
        close_at: OffsetDateTime,
        pic_name: String,
        pic_email: String,
        is_after_hours: bool,
        entry_source: String,
        latest_check_action: Option<String>,
        latest_checked_at: Option<OffsetDateTime>,
    }

    let rows: Vec<Row> = sqlx::query_as(
        "SELECT allocation_id, building_id, building_code, room_id, room_code, \
                activity_title, schedule_kind, open_at, close_at, pic_name, pic_email, \
                is_after_hours, entry_source, latest_check_action, latest_checked_at \
         FROM public.v_security_daily_door_roster \
         WHERE ($1::text IS NULL OR UPPER(building_code) = UPPER($1)) \
           AND ($2::timestamptz IS NULL OR (close_at > $2 AND open_at < $3)) \
         ORDER BY open_at ASC LIMIT 200",
    )
    .bind(q.building_code.as_deref().filter(|s| !s.trim().is_empty()))
    .bind(day_start)
    .bind(day_end)
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let entries: Vec<DoorRosterEntryDto> = rows
        .into_iter()
        .map(|r| DoorRosterEntryDto {
            allocation_id: r.allocation_id,
            building_id: r.building_id,
            building_code: r.building_code,
            room_id: r.room_id,
            room_code: r.room_code,
            activity_title: r.activity_title,
            schedule_kind: r.schedule_kind,
            open_at: format_rfc3339(r.open_at),
            close_at: format_rfc3339(r.close_at),
            pic_name: r.pic_name,
            pic_email: r.pic_email,
            is_after_hours: r.is_after_hours,
            entry_source: r.entry_source,
            latest_check_action: r.latest_check_action,
            latest_checked_at: r.latest_checked_at.map(format_rfc3339),
        })
        .collect();

    Ok(Json(json!({ "entries": entries })))
}

#[derive(Debug, Deserialize)]
pub struct SecurityDoorCheckPayload {
    pub room_id: Uuid,
    pub allocation_id: Option<Uuid>,
    pub action: String,
    pub note: Option<String>,
}

/// `POST /api/v1/security/door-checks`
pub async fn record_security_door_check(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(payload): Json<SecurityDoorCheckPayload>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    if !PolicyEngine::can_view_door_roster(&auth.actor, None) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ Tổ Bảo vệ hoặc cán bộ quản lý tòa nhà/cơ sở vật chất mới được ghi nhận kiểm tra mở/khóa cửa.",
        ));
    }

    let action = match payload.action.trim().to_ascii_lowercase().as_str() {
        "unlocked" | "opened" => "unlocked",
        "locked" => "locked",
        "patrol" | "patrol_ok" => "patrol_ok",
        "issue_flagged" => "issue_flagged",
        other => {
            return Err(ApiError::bad_request(
                "validation_failed",
                format!("Hành động trực bảo vệ không hợp lệ: '{other}'"),
            ));
        }
    };

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    let building_id: Uuid =
        sqlx::query_scalar("SELECT building_id FROM public.rooms WHERE id = $1")
            .bind(payload.room_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| ApiError::not_found("Không tìm thấy phòng học"))?;

    if !PolicyEngine::can_view_door_roster(&auth.actor, Some(building_id)) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Bạn không có quyền ghi nhận kiểm tra cửa cho tòa nhà này.",
        ));
    }

    if let Some(allocation_id) = payload.allocation_id {
        let room: Option<Uuid> = sqlx::query_scalar(
            "SELECT room_id FROM public.room_allocations WHERE id = $1 FOR UPDATE",
        )
        .bind(allocation_id)
        .fetch_optional(&mut *tx)
        .await?;
        if room != Some(payload.room_id) {
            return Err(ApiError::bad_request(
                "validation_failed",
                "Lịch đặt phòng không thuộc phòng đang được kiểm tra.",
            ));
        }
    }

    let now = OffsetDateTime::now_utc();
    let check_id: Uuid = sqlx::query_scalar(
        "INSERT INTO public.security_door_checks \
         (room_id, building_id, allocation_id, guard_id, action, note, checked_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         RETURNING id",
    )
    .bind(payload.room_id)
    .bind(building_id)
    .bind(payload.allocation_id)
    .bind(auth.user_id)
    .bind(action)
    .bind(payload.note.as_deref())
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "security.door_check",
        "room",
        Some(payload.room_id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({ "check_id": check_id, "action": action, "allocation_id": payload.allocation_id }),
    )
    .await?;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": check_id,
            "room_id": payload.room_id,
            "action": action,
            "checked_at": format_rfc3339(now)
        })),
    ))
}

#[derive(Debug, Serialize)]
pub struct AdminRoleAssignmentDto {
    pub id: Uuid,
    pub user_id: Uuid,
    pub user_name: String,
    pub user_email: String,
    pub role: String,
    pub role_title_vi: &'static str,
    pub role_title_en: &'static str,
    pub building_id: Option<Uuid>,
    pub building_code: Option<String>,
    pub building_tier: Option<String>,
    pub school_code: Option<String>,
    pub lab_code: Option<String>,
    pub club_code: Option<String>,
    pub library_zone: Option<String>,
    pub trade_scope: Option<String>,
    pub grant_source: String,
    pub valid_from: String,
    pub valid_until: Option<String>,
    pub revoked_at: Option<String>,
}

/// `GET /api/v1/admin/roles`
pub async fn list_admin_roles(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<Value>, ApiError> {
    let allowed = auth.actor.has_role(HustRole::SystemAdmin)
        || auth.actor.has_role(HustRole::SchoolOffice)
        || auth.actor.has_role(HustRole::StudentAffairs)
        || auth.actor.has_role(HustRole::UnionOfficer);
    if !allowed {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ Quản trị hệ thống hoặc đơn vị được ủy quyền phạm vi mới được xem phân quyền.",
        ));
    }

    let mut tx = begin_rls_tx(&state.pool, &auth.rls_context()).await?;

    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        user_id: Uuid,
        user_name: String,
        user_email: String,
        role: String,
        building_id: Option<Uuid>,
        building_code: Option<String>,
        building_tier: Option<String>,
        school_code: Option<String>,
        lab_code: Option<String>,
        club_code: Option<String>,
        library_zone: Option<String>,
        trade_scope: Option<String>,
        grant_source: String,
        valid_from: OffsetDateTime,
        valid_until: Option<OffsetDateTime>,
        revoked_at: Option<OffsetDateTime>,
    }

    let rows: Vec<Row> = sqlx::query_as(
        "SELECT ura.id, ura.user_id, u.full_name AS user_name, u.email AS user_email, \
                ura.role::text AS role, ura.building_id, b.code AS building_code, \
                b.governance_tier::text AS building_tier, \
                un.code AS school_code, l.code AS lab_code, c.code AS club_code, \
                ura.library_zone::text AS library_zone, ura.trade_scope::text AS trade_scope, \
                ura.grant_source, ura.valid_from, ura.valid_until, ura.revoked_at \
         FROM public.user_role_assignments ura \
         JOIN public.users u ON u.id = ura.user_id \
         LEFT JOIN public.buildings b ON b.id = ura.building_id \
         LEFT JOIN public.units un ON un.id = ura.school_id \
         LEFT JOIN public.labs l ON l.id = ura.lab_id \
         LEFT JOIN public.student_clubs c ON c.id = ura.club_id \
         ORDER BY (ura.revoked_at IS NOT NULL) ASC, ura.created_at DESC \
         LIMIT 200",
    )
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let assignments: Vec<AdminRoleAssignmentDto> = rows
        .into_iter()
        .map(|r| {
            let parsed = parse_hust_role(&r.role);
            let title = parsed.map(HustRole::vi_title).unwrap_or("Vai trò HUST");
            let title_en = parsed.map(HustRole::en_title).unwrap_or("HUST Role");
            AdminRoleAssignmentDto {
                id: r.id,
                user_id: r.user_id,
                user_name: r.user_name,
                user_email: r.user_email,
                role: r.role,
                role_title_vi: title,
                role_title_en: title_en,
                building_id: r.building_id,
                building_code: r.building_code,
                building_tier: r.building_tier,
                school_code: r.school_code,
                lab_code: r.lab_code,
                club_code: r.club_code,
                library_zone: r.library_zone,
                trade_scope: r.trade_scope,
                grant_source: r.grant_source,
                valid_from: format_rfc3339(r.valid_from),
                valid_until: r.valid_until.map(format_rfc3339),
                revoked_at: r.revoked_at.map(format_rfc3339),
            }
        })
        .collect();

    Ok(Json(json!({ "assignments": assignments })))
}

#[derive(Debug, Deserialize)]
pub struct AssignRolePayload {
    pub user_id: Option<Uuid>,
    pub user_email: Option<String>,
    pub role: String,
    pub building_code: Option<String>,
    pub school_code: Option<String>,
    pub lab_id: Option<Uuid>,
    pub club_id: Option<Uuid>,
    pub library_zone: Option<String>,
    pub trade_scope: Option<String>,
}

/// `POST /api/v1/admin/roles` — Directly executes PostgreSQL `INSERT INTO user_role_assignments`
/// so trigger `enforce_ura_invariants()` (`SQLSTATE 23514`) live-rejects `building_manager` on
/// `D3/D5/D7/D9/TC/TQB` with `422 governance_violation` and SoD conflicts with `422 sod_violation`!
pub async fn assign_admin_role(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(payload): Json<AssignRolePayload>,
) -> Result<(StatusCode, Json<AdminRoleAssignmentDto>), ApiError> {
    let role_enum = parse_hust_role(&payload.role).ok_or_else(|| {
        ApiError::bad_request(
            "validation_failed",
            format!("Vai trò HUST không hợp lệ: '{}'", payload.role),
        )
    })?;

    let can_assign = auth.actor.has_role(HustRole::SystemAdmin)
        || (matches!(role_enum, HustRole::LabManager | HustRole::TaLabAssistant)
            && auth.actor.has_role(HustRole::SchoolOffice))
        || (role_enum == HustRole::ClubOfficer
            && (auth.actor.has_role(HustRole::StudentAffairs)
                || auth.actor.has_role(HustRole::UnionOfficer)));
    if !can_assign {
        return Err(ApiError::forbidden(
            "forbidden",
            "Bạn không có quyền cấp phát vai trò này (yêu cầu system_admin hoặc Văn phòng Trường/CTSV theo phạm vi).",
        ));
    }

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    if matches!(role_enum, HustRole::LabManager | HustRole::TaLabAssistant)
        && !auth.actor.has_role(HustRole::SystemAdmin)
    {
        let in_scope: bool = sqlx::query_scalar("SELECT public.can_manage_lab_role($1)")
            .bind(payload.lab_id)
            .fetch_one(&mut *tx)
            .await?;
        if !in_scope {
            return Err(ApiError::forbidden(
                "forbidden",
                "Bạn chỉ có quyền cấp vai trò Lab trong đơn vị mình quản lý.",
            ));
        }
    }

    // Resolve target user by user_id or user_email
    let target_user: (Uuid, String, String) = if let Some(uid) = payload.user_id {
        sqlx::query_as("SELECT id, full_name, email FROM public.users WHERE id = $1")
            .bind(uid)
            .fetch_optional(&mut *tx)
            .await?
    } else if let Some(ref email) = payload.user_email {
        sqlx::query_as("SELECT id, full_name, email FROM public.users WHERE email = $1")
            .bind(email.trim().to_ascii_lowercase())
            .fetch_optional(&mut *tx)
            .await?
    } else {
        None
    }
    .ok_or_else(|| ApiError::not_found("Không tìm thấy tài khoản người dùng cần phân quyền"))?;

    // Resolve optional building_code -> (id, code, tier, has_bm)
    let building_info: Option<(Uuid, String, String, bool)> = if let Some(ref bcode) =
        payload.building_code
        && !bcode.trim().is_empty()
    {
        let row: (Uuid, String, String, bool) = sqlx::query_as(
            "SELECT id, code, governance_tier::text, has_building_manager \
                 FROM public.buildings WHERE UPPER(code) = UPPER($1)",
        )
        .bind(bcode.trim())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Không tìm thấy tòa nhà '{}'", bcode.trim())))?;
        Some(row)
    } else {
        None
    };

    // Resolve optional school_code -> (id, code)
    let school_info: Option<(Uuid, String)> = if let Some(ref scode) = payload.school_code
        && !scode.trim().is_empty()
    {
        let row: (Uuid, String) =
            sqlx::query_as("SELECT id, code FROM public.units WHERE UPPER(code) = UPPER($1)")
                .bind(scode.trim())
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| {
                    ApiError::not_found(format!("Không tìm thấy đơn vị '{}'", scode.trim()))
                })?;
        Some(row)
    } else {
        None
    };

    let building_id = building_info.as_ref().map(|b| b.0);
    let school_id = school_info.as_ref().map(|s| s.0);
    let lib_zone = payload
        .library_zone
        .as_deref()
        .filter(|s| !s.trim().is_empty());
    let trade_scope = payload
        .trade_scope
        .as_deref()
        .filter(|s| !s.trim().is_empty());

    // Execute directly against PostgreSQL so `trg_enforce_ura_invariants()` (SQLSTATE 23514) enforces invariants!
    let insert_res: Result<(Uuid, OffsetDateTime), sqlx::Error> = sqlx::query_as(
        "INSERT INTO public.user_role_assignments \
         (user_id, role, campus_code, building_id, school_id, lab_id, club_id, \
          library_zone, trade_scope, granted_by, grant_source) \
         VALUES ($1, $2::public.hust_role, 'HUST_MAIN', $3, $4, $5, $6, \
                 $7::public.library_zone, $8::public.maintenance_trade, $9, 'iga_approval') \
         RETURNING id, valid_from",
    )
    .bind(target_user.0)
    .bind(role_enum.as_str())
    .bind(building_id)
    .bind(school_id)
    .bind(payload.lab_id)
    .bind(payload.club_id)
    .bind(lib_zone)
    .bind(trade_scope)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await;

    let (assign_id, valid_from) = match insert_res {
        Ok(res) => res,
        Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23514") => {
            let pg_msg = db_err.message().to_owned();
            drop(tx);

            // Log denied governance/SoD violation in fresh tx so audit trail records the blocked attempt!
            if let Ok(mut audit_tx) = begin_rls_tx(&state.pool, &RlsContext::system_worker()).await
            {
                let _ = append_audit_in_tx(
                    &mut audit_tx,
                    &state.audit_signer,
                    &RlsContext::system_worker(),
                    Some(auth.user_id),
                    auth.primary_role.as_str(),
                    "admin.role_assign_blocked",
                    "user_role_assignment",
                    Some(target_user.0),
                    AuditOutcome::Denied,
                    Some(auth.client_meta.ip_hash),
                    json!({
                        "role": role_enum.as_str(),
                        "building_code": building_info.as_ref().map(|b| &b.1),
                        "pg_sqlstate": "23514",
                        "pg_message": &pg_msg
                    }),
                )
                .await;
                let _ = audit_tx.commit().await;
            }

            if pg_msg.to_ascii_lowercase().contains("sod violation") {
                return Err(ApiError::unprocessable(
                    "sod_violation",
                    format!(
                        "Vi phạm phân tách nhiệm vụ (SoD): Quản trị hệ thống (system_admin) không được kiêm nhiệm vai trò duyệt phòng/quản lý Lab. ({pg_msg})"
                    ),
                )
                .with_sqlstate("23514"));
            }

            if let Some((_, bcode, btier, has_bm)) = building_info {
                return Err(ApiError::unprocessable(
                    "governance_violation",
                    format!(
                        "Không thể gán Ban Quản lý Tòa nhà (building_manager) cho tòa {bcode} (loại '{btier}', has_building_manager={has_bm}). Giảng đường dùng chung chuẩn (D3/D5/D7/D9/TC) và Thư viện TQB được quản lý trực tiếp bởi Ban Đào tạo, Ban CSVC hoặc Thư viện TQB — không có Ban QLTN riêng. [PostgreSQL trigger 23514]"
                    ),
                )
                .with_sqlstate("23514")
                .with_details(json!({
                    "building_code": bcode,
                    "governance_tier": btier,
                    "has_building_manager": has_bm
                })));
            }

            return Err(ApiError::unprocessable(
                "governance_violation",
                format!("Ràng buộc quản trị HUST (PostgreSQL 23514): {pg_msg}"),
            )
            .with_sqlstate("23514"));
        }
        Err(other) => return Err(ApiError::from_sqlx(other)),
    };

    let lab_code: Option<String> = if let Some(lid) = payload.lab_id {
        sqlx::query_scalar("SELECT code FROM public.labs WHERE id = $1")
            .bind(lid)
            .fetch_optional(&mut *tx)
            .await?
    } else {
        None
    };

    let club_code: Option<String> = if let Some(cid) = payload.club_id {
        sqlx::query_scalar("SELECT code FROM public.student_clubs WHERE id = $1")
            .bind(cid)
            .fetch_optional(&mut *tx)
            .await?
    } else {
        None
    };

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "admin.role_assigned",
        "user_role_assignment",
        Some(assign_id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({
            "target_user_id": target_user.0,
            "role": role_enum.as_str(),
            "building_code": building_info.as_ref().map(|b| &b.1),
            "school_code": school_info.as_ref().map(|s| &s.1)
        }),
    )
    .await?;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(AdminRoleAssignmentDto {
            id: assign_id,
            user_id: target_user.0,
            user_name: target_user.1,
            user_email: target_user.2,
            role: role_enum.as_str().to_owned(),
            role_title_vi: role_enum.vi_title(),
            role_title_en: role_enum.en_title(),
            building_id,
            building_code: building_info.as_ref().map(|b| b.1.clone()),
            building_tier: building_info.as_ref().map(|b| b.2.clone()),
            school_code: school_info.map(|s| s.1),
            lab_code,
            club_code,
            library_zone: payload.library_zone,
            trade_scope: payload.trade_scope,
            grant_source: "iga_approval".to_owned(),
            valid_from: format_rfc3339(valid_from),
            valid_until: None,
            revoked_at: None,
        }),
    ))
}

/// `DELETE /api/v1/admin/roles/{id}`
pub async fn revoke_admin_role(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let allowed = auth.actor.has_role(HustRole::SystemAdmin)
        || auth.actor.has_role(HustRole::SchoolOffice)
        || auth.actor.has_role(HustRole::StudentAffairs)
        || auth.actor.has_role(HustRole::UnionOfficer);
    if !allowed {
        return Err(ApiError::forbidden(
            "forbidden",
            "Không có quyền thu hồi phân quyền.",
        ));
    }

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;
    let now = OffsetDateTime::now_utc();

    let res = sqlx::query(
        "UPDATE public.user_role_assignments \
         SET revoked_at = $2, revoked_by = $3 \
         WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(now)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() == 0 {
        return Err(ApiError::not_found(
            "Không tìm thấy phân quyền đang hoạt động để thu hồi",
        ));
    }

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "admin.role_revoked",
        "user_role_assignment",
        Some(id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({ "assignment_id": id }),
    )
    .await?;

    tx.commit().await?;
    Ok(Json(json!({ "revoked": true, "id": id })))
}

#[derive(Debug, Deserialize)]
pub struct AuditQuery {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub action: Option<String>,
    pub resource_type: Option<String>,
}

/// `GET /api/v1/audit`
pub async fn list_audit(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<AuditQuery>,
) -> Result<Json<Value>, ApiError> {
    if !PolicyEngine::can_view_audit(&auth.actor) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ Quản trị hệ thống (system_admin) mới có quyền xem nhật ký hoạt động kiểm toán HMAC.",
        ));
    }

    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 200);
    let offset = (page - 1) * page_size;

    let mut tx = begin_rls_tx(&state.pool, &auth.rls_context()).await?;

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM public.audit_log \
         WHERE ($1::text IS NULL OR action = $1) \
           AND ($2::text IS NULL OR resource_type = $2)",
    )
    .bind(q.action.as_deref().filter(|s| !s.trim().is_empty()))
    .bind(q.resource_type.as_deref().filter(|s| !s.trim().is_empty()))
    .fetch_one(&mut *tx)
    .await?;

    #[derive(sqlx::FromRow)]
    struct Row {
        seq: i64,
        occurred_at: OffsetDateTime,
        actor_id: Option<Uuid>,
        actor_name: Option<String>,
        actor_role: String,
        action: String,
        resource_type: String,
        resource_id: Option<Uuid>,
        outcome: String,
        payload: Value,
        prev_hash: Vec<u8>,
        entry_hash: Vec<u8>,
        key_id: String,
    }

    let rows: Vec<Row> = sqlx::query_as(
        "SELECT a.seq, a.occurred_at, a.actor_id, u.full_name AS actor_name, \
                a.actor_role, a.action, a.resource_type, a.resource_id, \
                a.outcome::text AS outcome, a.payload, a.prev_hash, a.entry_hash, a.key_id \
         FROM public.audit_log a \
         LEFT JOIN public.users u ON u.id = a.actor_id \
         WHERE ($1::text IS NULL OR a.action = $1) \
           AND ($2::text IS NULL OR a.resource_type = $2) \
         ORDER BY a.seq DESC \
         LIMIT $3 OFFSET $4",
    )
    .bind(q.action.as_deref().filter(|s| !s.trim().is_empty()))
    .bind(q.resource_type.as_deref().filter(|s| !s.trim().is_empty()))
    .bind(page_size)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let entries: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "seq": r.seq,
                "occurred_at": format_rfc3339(r.occurred_at),
                "actor_id": r.actor_id,
                "actor_name": r.actor_name,
                "actor_role": r.actor_role,
                "action": r.action,
                "resource_type": r.resource_type,
                "resource_id": r.resource_id,
                "outcome": r.outcome,
                "payload": r.payload,
                "prev_hash_hex": hex::encode(r.prev_hash),
                "entry_hash_hex": hex::encode(r.entry_hash),
                "key_id": r.key_id
            })
        })
        .collect();

    Ok(Json(json!({
        "page": page,
        "page_size": page_size,
        "total": total,
        "entries": entries
    })))
}

/// `GET /api/v1/audit/verify` — Constant-time HMAC-SHA256 verification across all `audit_log` rows!
pub async fn verify_audit_chain(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<Value>, ApiError> {
    if !PolicyEngine::can_view_audit(&auth.actor) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Không có quyền xác minh chuỗi băm kiểm toán HMAC.",
        ));
    }

    let mut tx = begin_rls_tx(&state.pool, &auth.rls_context()).await?;

    #[derive(sqlx::FromRow)]
    struct RawRow {
        seq: i64,
        occurred_at: OffsetDateTime,
        actor_id: Option<Uuid>,
        actor_role: String,
        action: String,
        resource_type: String,
        resource_id: Option<Uuid>,
        outcome: String,
        ip_hash: Option<Vec<u8>>,
        payload: Value,
        prev_hash: Vec<u8>,
        entry_hash: Vec<u8>,
        key_id: String,
    }

    let raw_rows: Vec<RawRow> = sqlx::query_as(
        "SELECT seq, occurred_at, actor_id, actor_role, action, resource_type, resource_id, \
                outcome::text AS outcome, ip_hash, payload, prev_hash, entry_hash, key_id \
         FROM public.audit_log \
         ORDER BY seq ASC",
    )
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let mut records = Vec::with_capacity(raw_rows.len());
    for r in raw_rows {
        let prev_hash: [u8; 32] = r
            .prev_hash
            .try_into()
            .map_err(|_| ApiError::internal("Invalid audit prev_hash length"))?;
        let entry_hash: [u8; 32] = r
            .entry_hash
            .try_into()
            .map_err(|_| ApiError::internal("Invalid audit entry_hash length"))?;
        let ip_hash: Option<[u8; 32]> = match r.ip_hash {
            Some(v) => Some(
                v.try_into()
                    .map_err(|_| ApiError::internal("Invalid audit ip_hash length"))?,
            ),
            None => None,
        };
        records.push(AuditChainRecord {
            seq: r.seq,
            occurred_at: r.occurred_at,
            actor_id: r.actor_id,
            actor_role: r.actor_role,
            action: r.action,
            resource_type: r.resource_type,
            resource_id: r.resource_id,
            outcome: r.outcome,
            ip_hash,
            payload: r.payload,
            prev_hash,
            entry_hash,
            key_id: r.key_id,
        });
    }

    let report = state.audit_signer.verify_chain(&records);
    Ok(Json(json!({
        "valid": report.valid,
        "checked_count": report.checked_count,
        "verified_rows": report.checked_count,
        "head_seq": report.head_seq,
        "head_hash_hex": report.head_hash_hex,
        "head_hash": report.head_hash_hex,
        "tampered_seq": report.tampered_seq,
        "reason": report.reason
    })))
}

fn can_manage_club_auth(auth: &AuthenticatedUser) -> bool {
    auth.actor.has_role(HustRole::UnionOfficer)
        || auth.actor.has_role(HustRole::StudentAffairs)
        || auth.actor.has_role(HustRole::SystemAdmin)
}

#[derive(Debug, Serialize)]
pub struct ClubAuthorizationDto {
    pub id: Uuid,
    pub user_id: Uuid,
    pub user_name: String,
    pub user_email: String,
    pub student_or_staff_id: Option<String>,
    pub club_id: Uuid,
    pub club_code: String,
    pub club_name_vi: String,
    pub club_name_en: Option<String>,
    pub granted_by_name: Option<String>,
    pub valid_from: String,
    pub valid_until: Option<String>,
    pub revoked_at: Option<String>,
}

/// `GET /api/v1/admin/club-authorizations`
pub async fn list_club_authorizations(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<Value>, ApiError> {
    if !can_manage_club_auth(&auth) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ Đoàn Thanh niên, Ban CTSV hoặc Quản trị hệ thống mới được quản lý ủy quyền đại diện CLB.",
        ));
    }

    let mut tx = begin_rls_tx(&state.pool, &auth.rls_context()).await?;

    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        user_id: Uuid,
        user_name: String,
        user_email: String,
        student_or_staff_id: Option<String>,
        club_id: Uuid,
        club_code: String,
        club_name_vi: String,
        club_name_en: Option<String>,
        granted_by_name: Option<String>,
        valid_from: OffsetDateTime,
        valid_until: Option<OffsetDateTime>,
        revoked_at: Option<OffsetDateTime>,
    }

    let rows: Vec<Row> = sqlx::query_as(
        "SELECT ura.id, ura.user_id, u.full_name AS user_name, u.email AS user_email, \
                u.student_or_staff_id, c.id AS club_id, c.code AS club_code, \
                c.name_vi AS club_name_vi, c.name_en AS club_name_en, \
                gb.full_name AS granted_by_name, ura.valid_from, ura.valid_until, ura.revoked_at \
         FROM public.user_role_assignments ura \
         JOIN public.users u ON u.id = ura.user_id \
         JOIN public.student_clubs c ON c.id = ura.club_id \
         LEFT JOIN public.users gb ON gb.id = ura.granted_by \
         WHERE ura.role = 'club_officer' \
         ORDER BY (ura.revoked_at IS NOT NULL) ASC, ura.created_at DESC \
         LIMIT 200",
    )
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let authorizations: Vec<ClubAuthorizationDto> = rows
        .into_iter()
        .map(|r| ClubAuthorizationDto {
            id: r.id,
            user_id: r.user_id,
            user_name: r.user_name,
            user_email: r.user_email,
            student_or_staff_id: r.student_or_staff_id,
            club_id: r.club_id,
            club_code: r.club_code,
            club_name_vi: r.club_name_vi,
            club_name_en: r.club_name_en,
            granted_by_name: r.granted_by_name,
            valid_from: format_rfc3339(r.valid_from),
            valid_until: r.valid_until.map(format_rfc3339),
            revoked_at: r.revoked_at.map(format_rfc3339),
        })
        .collect();

    Ok(Json(json!({ "authorizations": authorizations })))
}

#[derive(Debug, Deserialize)]
pub struct GrantClubAuthPayload {
    pub user_id: Option<Uuid>,
    pub user_email: Option<String>,
    pub student_or_staff_id: Option<String>,
    pub club_id: Option<Uuid>,
    pub club_code: Option<String>,
    pub valid_until: Option<String>,
}

/// `POST /api/v1/admin/club-authorizations`
pub async fn grant_club_authorization(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(payload): Json<GrantClubAuthPayload>,
) -> Result<(StatusCode, Json<ClubAuthorizationDto>), ApiError> {
    if !can_manage_club_auth(&auth) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ Đoàn Thanh niên, Ban CTSV hoặc Quản trị hệ thống mới được phê duyệt đại diện CLB.",
        ));
    }

    let valid_until = match payload.valid_until.as_deref() {
        Some(s) if !s.trim().is_empty() => Some(parse_rfc3339(s)?),
        _ => None,
    };

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;

    let target_user: (Uuid, String, String, Option<String>) = if let Some(uid) = payload.user_id {
        sqlx::query_as(
            "SELECT id, full_name, email, student_or_staff_id FROM public.users WHERE id = $1 AND is_active = TRUE",
        )
        .bind(uid)
        .fetch_optional(&mut *tx)
        .await?
    } else if let Some(ref email) = payload.user_email {
        let norm = email.trim().to_ascii_lowercase();
        sqlx::query_as(
            "SELECT id, full_name, email, student_or_staff_id FROM public.users \
             WHERE (email = $1 OR student_or_staff_id = $2) AND is_active = TRUE",
        )
        .bind(&norm)
        .bind(email.trim())
        .fetch_optional(&mut *tx)
        .await?
    } else if let Some(ref mssv) = payload.student_or_staff_id {
        sqlx::query_as(
            "SELECT id, full_name, email, student_or_staff_id FROM public.users \
             WHERE student_or_staff_id = $1 AND is_active = TRUE",
        )
        .bind(mssv.trim())
        .fetch_optional(&mut *tx)
        .await?
    } else {
        None
    }
    .ok_or_else(|| ApiError::not_found("Không tìm thấy tài khoản sinh viên theo email hoặc MSSV"))?;

    let club: (Uuid, String, String, Option<String>) = if let Some(cid) = payload.club_id {
        sqlx::query_as(
            "SELECT id, code, name_vi, name_en FROM public.student_clubs WHERE id = $1 AND is_active = TRUE",
        )
        .bind(cid)
        .fetch_optional(&mut *tx)
        .await?
    } else if let Some(ref ccode) = payload.club_code {
        sqlx::query_as(
            "SELECT id, code, name_vi, name_en FROM public.student_clubs WHERE UPPER(code) = UPPER($1) AND is_active = TRUE",
        )
        .bind(ccode.trim())
        .fetch_optional(&mut *tx)
        .await?
    } else {
        None
    }
    .ok_or_else(|| ApiError::not_found("Không tìm thấy CLB sinh viên hợp lệ"))?;

    let already_active: bool = sqlx::query_scalar(
        "SELECT EXISTS ( \
            SELECT 1 FROM public.user_role_assignments \
            WHERE user_id = $1 AND role = 'club_officer' AND club_id = $2 AND revoked_at IS NULL \
         )",
    )
    .bind(target_user.0)
    .bind(club.0)
    .fetch_one(&mut *tx)
    .await?;

    if already_active {
        return Err(ApiError::conflict(
            "duplicate_assignment",
            format!(
                "Sinh viên {} đã được phê duyệt quyền đại diện cho CLB {} trước đó.",
                target_user.1, club.1
            ),
        ));
    }

    let (assign_id, valid_from): (Uuid, OffsetDateTime) = sqlx::query_as(
        "INSERT INTO public.user_role_assignments \
         (user_id, role, campus_code, club_id, valid_until, granted_by, grant_source) \
         VALUES ($1, 'club_officer', 'HUST_MAIN', $2, $3, $4, 'ctsv_registry') \
         RETURNING id, valid_from",
    )
    .bind(target_user.0)
    .bind(club.0)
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
        "club_auth.granted",
        "user_role_assignment",
        Some(assign_id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({
            "target_user_id": target_user.0,
            "target_email": &target_user.2,
            "club_id": club.0,
            "club_code": &club.1
        }),
    )
    .await?;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(ClubAuthorizationDto {
            id: assign_id,
            user_id: target_user.0,
            user_name: target_user.1,
            user_email: target_user.2,
            student_or_staff_id: target_user.3,
            club_id: club.0,
            club_code: club.1,
            club_name_vi: club.2,
            club_name_en: club.3,
            granted_by_name: Some(auth.full_name),
            valid_from: format_rfc3339(valid_from),
            valid_until: valid_until.map(format_rfc3339),
            revoked_at: None,
        }),
    ))
}

/// `DELETE /api/v1/admin/club-authorizations/{id}`
pub async fn revoke_club_authorization(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    if !can_manage_club_auth(&auth) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Chỉ Đoàn Thanh niên, Ban CTSV hoặc Quản trị hệ thống mới được thu hồi quyền đại diện CLB.",
        ));
    }

    let rls_ctx = auth.rls_context();
    let mut tx = begin_rls_tx(&state.pool, &rls_ctx).await?;
    let now = OffsetDateTime::now_utc();

    let revoked_info: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "UPDATE public.user_role_assignments \
         SET revoked_at = $2, revoked_by = $3 \
         WHERE id = $1 AND role = 'club_officer' AND revoked_at IS NULL \
         RETURNING user_id, club_id",
    )
    .bind(id)
    .bind(now)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await?;

    let (target_user_id, club_id) = revoked_info.ok_or_else(|| {
        ApiError::not_found("Không tìm thấy ủy quyền đại diện CLB đang hoạt động để thu hồi")
    })?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &rls_ctx,
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "club_auth.revoked",
        "user_role_assignment",
        Some(id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({
            "assignment_id": id,
            "target_user_id": target_user_id,
            "club_id": club_id
        }),
    )
    .await?;

    tx.commit().await?;
    Ok(Json(json!({ "revoked": true, "id": id })))
}
