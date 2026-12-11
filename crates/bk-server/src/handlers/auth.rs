use axum::Json;
use axum::extract::State;
use axum::http::header::SET_COOKIE;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bk_domain::audit::AuditOutcome;
use bk_domain::policy::{ActorContext, HustRole, ScopedRoleGrant};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::auth::{
    build_clear_session_cookie, build_session_cookie, derive_csrf_token, generate_session_material,
};
use crate::db::{RlsContext, append_audit_in_tx, begin_rls_tx};
use crate::error::ApiError;
use crate::handlers::{
    AuthCapabilitiesDto, compute_capabilities, parse_hust_role, parse_library_zone,
    parse_maintenance_trade,
};
use crate::middleware::{AuthenticatedUser, ClientMeta, OptionalUser, RoleAssignmentDto};
use crate::state::AppState;

#[derive(Debug, Serialize)]
pub struct AuthUserDto {
    pub id: Uuid,
    pub email: String,
    pub full_name: String,
    pub student_or_staff_id: Option<String>,
    pub primary_role: String,
    pub unit_id: Option<Uuid>,
    pub unit_code: Option<String>,
    pub unit_name_vi: Option<String>,
    pub unit_name_en: Option<String>,
    pub reliability_score: f64,
}

#[derive(Debug, Serialize)]
pub struct AuthSessionResponse {
    pub authenticated: bool,
    pub csrf_token: String,
    pub user: AuthUserDto,
    pub role_assignments: Vec<RoleAssignmentDto>,
    pub capabilities: AuthCapabilitiesDto,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

/// `POST /api/v1/auth/login`
pub async fn login(
    State(state): State<AppState>,
    ext_meta: Option<axum::Extension<ClientMeta>>,
    Json(req): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    let email_norm = req.email.trim().to_ascii_lowercase();
    if email_norm.is_empty() || email_norm.len() > 254 || req.password.is_empty() {
        return Err(ApiError::bad_request(
            "validation_failed",
            "Vui lòng nhập đầy đủ email và mật khẩu.",
        ));
    }

    let ip_key = ext_meta
        .as_ref()
        .map(|m| m.0.client_ip.as_str())
        .unwrap_or("127.0.0.1");
    let peer_decision = state.login_peer_limiter.check(ip_key);
    let decision = if peer_decision.allowed {
        state.login_limiter.check(&format!("{ip_key}:{email_norm}"))
    } else {
        peer_decision
    };
    if !decision.allowed {
        return Err(ApiError::rate_limited(
            "Quá nhiều lần đăng nhập liên tiếp. Vui lòng thử lại sau.",
            decision.retry_after_secs,
        ));
    }

    #[derive(sqlx::FromRow)]
    struct UserAuthRow {
        id: Uuid,
        password_hash: String,
        is_active: bool,
    }

    let user: Option<UserAuthRow> =
        sqlx::query_as("SELECT id, password_hash, is_active FROM public.users WHERE email = $1")
            .bind(&email_norm)
            .fetch_optional(&state.pool)
            .await?;

    let stored_hash = user
        .as_ref()
        .filter(|u| u.is_active)
        .map(|u| u.password_hash.as_str());
    let verified = state
        .hasher
        .verify_password(&req.password, stored_hash)
        .await?;
    if !verified {
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Email hoặc mật khẩu không chính xác.",
        ));
    }

    let user_id = user
        .map(|u| u.id)
        .ok_or_else(|| ApiError::unauthorized("invalid_credentials", "Tài khoản không hợp lệ"))?;

    issue_session_response(&state, user_id, ext_meta.map(|e| e.0), "auth.login").await
}

/// `POST /api/v1/auth/logout`
pub async fn logout(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Response, ApiError> {
    let now = OffsetDateTime::now_utc();
    let mut tx = begin_rls_tx(&state.pool, &RlsContext::auth_system()).await?;

    sqlx::query("UPDATE public.user_sessions SET revoked_at = $1 WHERE id = $2")
        .bind(now)
        .bind(auth.session_id)
        .execute(&mut *tx)
        .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &RlsContext::auth_system(),
        Some(auth.user_id),
        auth.primary_role.as_str(),
        "auth.logout",
        "user_session",
        Some(auth.session_id),
        AuditOutcome::Success,
        Some(auth.client_meta.ip_hash),
        json!({ "email": &auth.email }),
    )
    .await?;

    tx.commit().await?;

    state.event_bus.revoke_session(auth.session_id);

    let clear_cookie = build_clear_session_cookie(state.config.is_https);
    let mut headers = HeaderMap::new();
    if let Ok(hv) = HeaderValue::from_str(&clear_cookie) {
        headers.insert(SET_COOKIE, hv);
    }
    Ok((StatusCode::NO_CONTENT, headers).into_response())
}

/// `GET /api/v1/auth/me`
/// Always returns `200 {"authenticated": false, ...}` when logged out (zero 401 console spam)
/// and full session + authoritative server-computed `capabilities` when authenticated.
pub async fn me(OptionalUser(maybe_auth): OptionalUser) -> Result<Response, ApiError> {
    if let Some(auth) = maybe_auth {
        let capabilities = compute_capabilities(&auth.actor, auth.primary_role);
        let resp = AuthSessionResponse {
            authenticated: true,
            csrf_token: auth.csrf_token,
            user: AuthUserDto {
                id: auth.user_id,
                email: auth.email,
                full_name: auth.full_name,
                student_or_staff_id: auth.student_or_staff_id,
                primary_role: auth.primary_role.as_str().to_owned(),
                unit_id: auth.unit_id,
                unit_code: auth.unit_code,
                unit_name_vi: auth.unit_name_vi,
                unit_name_en: auth.unit_name_en,
                reliability_score: auth.reliability_score,
            },
            role_assignments: auth.role_assignments,
            capabilities,
        };
        return Ok((StatusCode::OK, Json(resp)).into_response());
    }

    Ok((
        StatusCode::OK,
        Json(json!({
            "authenticated": false,
            "csrf_token": "",
            "user": null,
            "role_assignments": [],
            "capabilities": null
        })),
    )
        .into_response())
}

async fn issue_session_response(
    state: &AppState,
    user_id: Uuid,
    client_meta: Option<ClientMeta>,
    audit_action: &str,
) -> Result<Response, ApiError> {
    let (raw_token, token_sha256, csrf_secret) = generate_session_material()?;
    let now = OffsetDateTime::now_utc();
    let expires_at = now + Duration::seconds(state.config.session_ttl_secs);

    let mut tx = begin_rls_tx(&state.pool, &RlsContext::auth_system()).await?;

    #[derive(sqlx::FromRow)]
    struct UserInfoRow {
        id: Uuid,
        email: String,
        full_name: String,
        student_or_staff_id: Option<String>,
        primary_role: String,
        unit_id: Option<Uuid>,
        unit_code: Option<String>,
        unit_name_vi: Option<String>,
        unit_name_en: Option<String>,
        reliability_score: f64,
    }

    let user: UserInfoRow = sqlx::query_as(
        "SELECT u.id, u.email, u.full_name, u.student_or_staff_id, \
                u.primary_role::text AS primary_role, u.unit_id, \
                un.code AS unit_code, un.name_vi AS unit_name_vi, un.name_en AS unit_name_en, \
                u.reliability_score \
         FROM public.users u \
         LEFT JOIN public.units un ON un.id = u.unit_id \
         WHERE u.id = $1 AND u.is_active = TRUE",
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;

    let ip_hash = client_meta.as_ref().map(|m| m.ip_hash);
    let ua_hash = client_meta.as_ref().map(|m| m.ua_hash);

    let session_id: Uuid = sqlx::query_scalar(
        "INSERT INTO public.user_sessions \
         (user_id, token_sha256, csrf_secret, active_role, ip_hash, user_agent_hash, expires_at) \
         VALUES ($1, $2, $3, $4::public.hust_role, $5, $6, $7) \
         RETURNING id",
    )
    .bind(user.id)
    .bind(token_sha256.as_slice())
    .bind(&csrf_secret)
    .bind(&user.primary_role)
    .bind(ip_hash.map(|h| h.to_vec()))
    .bind(ua_hash.map(|h| h.to_vec()))
    .bind(expires_at)
    .fetch_one(&mut *tx)
    .await?;

    #[derive(sqlx::FromRow)]
    struct AssignmentRow {
        id: Uuid,
        role: String,
        school_id: Option<Uuid>,
        school_code: Option<String>,
        building_id: Option<Uuid>,
        building_code: Option<String>,
        lab_id: Option<Uuid>,
        lab_code: Option<String>,
        club_id: Option<Uuid>,
        club_code: Option<String>,
        library_zone: Option<String>,
        trade_scope: Option<String>,
    }

    let rows: Vec<AssignmentRow> = sqlx::query_as(
        "SELECT ura.id, ura.role::text AS role, \
                ura.school_id, un.code AS school_code, \
                ura.building_id, b.code AS building_code, \
                ura.lab_id, l.code AS lab_code, \
                ura.club_id, c.code AS club_code, \
                ura.library_zone::text AS library_zone, \
                ura.trade_scope::text AS trade_scope \
         FROM public.user_role_assignments ura \
         LEFT JOIN public.units un ON un.id = ura.school_id \
         LEFT JOIN public.buildings b ON b.id = ura.building_id \
         LEFT JOIN public.labs l ON l.id = ura.lab_id \
         LEFT JOIN public.student_clubs c ON c.id = ura.club_id \
         WHERE ura.user_id = $1 \
           AND ura.revoked_at IS NULL \
           AND ura.valid_from <= $2 \
           AND (ura.valid_until IS NULL OR ura.valid_until > $2) \
         ORDER BY ura.created_at ASC",
    )
    .bind(user.id)
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;

    append_audit_in_tx(
        &mut tx,
        &state.audit_signer,
        &RlsContext::auth_system(),
        Some(user.id),
        &user.primary_role,
        audit_action,
        "user_session",
        Some(session_id),
        AuditOutcome::Success,
        ip_hash,
        json!({ "email": &user.email, "primary_role": &user.primary_role }),
    )
    .await?;

    tx.commit().await?;

    let mut grants = Vec::with_capacity(rows.len());
    let mut role_assignments = Vec::with_capacity(rows.len());
    for r in rows {
        if let Some(parsed_role) = parse_hust_role(&r.role) {
            grants.push(ScopedRoleGrant {
                role: parsed_role,
                building_id: r.building_id,
                school_id: r.school_id,
                lab_id: r.lab_id,
                club_id: r.club_id,
                library_zone: r.library_zone.as_deref().and_then(parse_library_zone),
                trade_scope: r.trade_scope.as_deref().and_then(parse_maintenance_trade),
            });
            role_assignments.push(RoleAssignmentDto {
                id: r.id,
                role: r.role,
                role_title_vi: parsed_role.vi_title(),
                role_title_en: parsed_role.en_title(),
                school_id: r.school_id,
                school_code: r.school_code,
                building_id: r.building_id,
                building_code: r.building_code,
                lab_id: r.lab_id,
                lab_code: r.lab_code,
                club_id: r.club_id,
                club_code: r.club_code,
                library_zone: r.library_zone,
                trade_scope: r.trade_scope,
            });
        }
    }

    let primary_role_enum = parse_hust_role(&user.primary_role).unwrap_or(HustRole::Student);
    let actor = ActorContext {
        user_id: user.id,
        grants,
    };
    let capabilities = compute_capabilities(&actor, primary_role_enum);
    let csrf_token = derive_csrf_token(&state.config.csrf_secret, &csrf_secret, session_id)?;
    let cookie = build_session_cookie(
        &raw_token,
        state.config.is_https,
        state.config.session_ttl_secs,
    );

    let body = AuthSessionResponse {
        authenticated: true,
        csrf_token,
        user: AuthUserDto {
            id: user.id,
            email: user.email,
            full_name: user.full_name,
            student_or_staff_id: user.student_or_staff_id,
            primary_role: user.primary_role,
            unit_id: user.unit_id,
            unit_code: user.unit_code,
            unit_name_vi: user.unit_name_vi,
            unit_name_en: user.unit_name_en,
            reliability_score: user.reliability_score,
        },
        role_assignments,
        capabilities,
    };

    let mut resp = (StatusCode::OK, Json(body)).into_response();
    if let Ok(hv) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(SET_COOKIE, hv);
    }
    Ok(resp)
}
