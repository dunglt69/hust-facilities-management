use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, COOKIE, ORIGIN, REFERRER_POLICY,
    STRICT_TRANSPORT_SECURITY, USER_AGENT, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::request::Parts;
use axum::http::{HeaderName, HeaderValue, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use bk_domain::policy::{ActorContext, HustRole, ScopedRoleGrant};
use serde::Serialize;
use std::net::{IpAddr, SocketAddr};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::auth::{
    derive_csrf_token, extract_session_cookie, hash_identifier, hash_session_token,
    verify_csrf_token,
};
use crate::db::{RlsContext, begin_rls_tx};
use crate::error::ApiError;
use crate::handlers::{parse_hust_role, parse_library_zone, parse_maintenance_trade};
use crate::state::AppState;

/// Strict CSP supporting self-hosted SPA, self-hosted fonts, AND MapLibre GL JS WebGL workers/blobs.
pub const OUFM_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; worker-src 'self' blob:; connect-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'; form-action 'self'";
pub const PERMISSIONS_POLICY: &str = "camera=(), microphone=(), geolocation=(), payment=()";

static HEADER_PERMISSIONS_POLICY: HeaderName = HeaderName::from_static("permissions-policy");
static HEADER_COOP: HeaderName = HeaderName::from_static("cross-origin-opener-policy");
static HEADER_CORP: HeaderName = HeaderName::from_static("cross-origin-resource-policy");
static HEADER_SEC_FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");
static HEADER_X_CSRF_TOKEN: HeaderName = HeaderName::from_static("x-csrf-token");

#[derive(Debug, Clone)]
pub struct ClientMeta {
    pub client_ip: String,
    pub ip_hash: [u8; 32],
    pub ua_hash: [u8; 32],
}

#[derive(Debug, Clone, Serialize)]
pub struct RoleAssignmentDto {
    pub id: Uuid,
    pub role: String,
    pub role_title_vi: &'static str,
    pub role_title_en: &'static str,
    pub school_id: Option<Uuid>,
    pub school_code: Option<String>,
    pub building_id: Option<Uuid>,
    pub building_code: Option<String>,
    pub lab_id: Option<Uuid>,
    pub lab_code: Option<String>,
    pub club_id: Option<Uuid>,
    pub club_code: Option<String>,
    pub library_zone: Option<String>,
    pub trade_scope: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuthenticatedUser {
    pub session_id: Uuid,
    pub session_expires_at: OffsetDateTime,
    pub user_id: Uuid,
    pub email: String,
    pub full_name: String,
    pub student_or_staff_id: Option<String>,
    pub primary_role: HustRole,
    pub unit_id: Option<Uuid>,
    pub unit_code: Option<String>,
    pub unit_name_vi: Option<String>,
    pub unit_name_en: Option<String>,
    pub reliability_score: f64,
    pub csrf_token: String,
    pub actor: ActorContext,
    pub role_assignments: Vec<RoleAssignmentDto>,
    pub client_meta: ClientMeta,
}

impl AuthenticatedUser {
    #[must_use]
    pub fn rls_context(&self) -> RlsContext {
        RlsContext::user(self.user_id, self.primary_role.as_str())
    }
}

/// Optional authenticated user extractor for public campus browsing endpoints.
#[derive(Debug, Clone)]
pub struct OptionalUser(pub Option<AuthenticatedUser>);

fn is_safe_method(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// Middleware 1: Client IP/UA hashing + security headers (`CSP`, `X-Frame-Options: DENY`,
/// `X-Content-Type-Options: nosniff`, `Referrer-Policy: strict-origin-when-cross-origin`,
/// `Cache-Control: no-store` on `/api/*`).
pub async fn security_headers_and_meta_middleware(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let is_api = req.uri().path().starts_with("/api/");

    let peer_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip())
        .unwrap_or_else(|| IpAddr::from([127, 0, 0, 1]));
    let client_ip = peer_ip.to_string();
    let ua_hash = {
        let ua = req
            .headers()
            .get(USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("unknown");
        hash_identifier(ua)
    };
    let ip_hash = hash_identifier(&client_ip);

    req.extensions_mut().insert(ClientMeta {
        ip_hash,
        ua_hash,
        client_ip,
    });

    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();

    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(OUFM_CSP));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(
        HEADER_PERMISSIONS_POLICY.clone(),
        HeaderValue::from_static(PERMISSIONS_POLICY),
    );
    headers.insert(HEADER_COOP.clone(), HeaderValue::from_static("same-origin"));
    headers.insert(HEADER_CORP.clone(), HeaderValue::from_static("same-origin"));

    if state.config.is_https {
        headers.insert(
            STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=63072000; includeSubDomains"),
        );
    }

    if is_api && !headers.contains_key(CACHE_CONTROL) {
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store, private"));
    }

    resp
}

/// Middleware 2: Origin/Sec-Fetch-Site validation + CSRF header pre-check on mutating `/api/v1/*` routes.
pub async fn csrf_boundary_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    if !path.starts_with("/api/v1/") || is_safe_method(req.method()) {
        return next.run(req).await;
    }

    if let Some(sfs) = req
        .headers()
        .get(&HEADER_SEC_FETCH_SITE)
        .and_then(|v| v.to_str().ok())
    {
        let norm = sfs.trim().to_ascii_lowercase();
        if norm != "same-origin" && norm != "same-site" && norm != "none" {
            return ApiError::forbidden(
                "csrf_invalid",
                "Yêu cầu xuyên trang bị từ chối bởi chính sách Sec-Fetch-Site.",
            )
            .into_response();
        }
    }

    if let Some(origin) = req.headers().get(ORIGIN).and_then(|v| v.to_str().ok())
        && !state.config.is_origin_allowed(origin)
    {
        return ApiError::forbidden(
            "csrf_invalid",
            "Origin header does not match trusted origin.",
        )
        .into_response();
    }

    let is_exempt = path == "/api/v1/auth/login";
    if !is_exempt {
        let has_cookie = req
            .headers()
            .get(COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(extract_session_cookie)
            .is_some();
        let has_csrf = req
            .headers()
            .get(&HEADER_X_CSRF_TOKEN)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| !v.trim().is_empty());
        if has_cookie && !has_csrf {
            return ApiError::forbidden(
                "csrf_invalid",
                "Thiếu header X-CSRF-Token cho yêu cầu thay đổi dữ liệu.",
            )
            .into_response();
        }
    }

    next.run(req).await
}

async fn resolve_session_from_parts(
    parts: &Parts,
    state: &AppState,
    enforce_csrf: bool,
) -> Result<Option<AuthenticatedUser>, ApiError> {
    let Some(cookie_hdr) = parts.headers.get(COOKIE).and_then(|v| v.to_str().ok()) else {
        return Ok(None);
    };
    let Some(raw_token) = extract_session_cookie(cookie_hdr) else {
        return Ok(None);
    };

    let token_sha256 = hash_session_token(&raw_token);
    let now = OffsetDateTime::now_utc();

    let mut tx = begin_rls_tx(&state.pool, &RlsContext::auth_system()).await?;

    #[derive(sqlx::FromRow)]
    struct SessionRow {
        session_id: Uuid,
        session_expires_at: OffsetDateTime,
        csrf_secret: String,
        last_seen_at: OffsetDateTime,
        user_id: Uuid,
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

    let sess: Option<SessionRow> = sqlx::query_as(
        "SELECT s.id AS session_id, s.expires_at AS session_expires_at, s.csrf_secret, s.last_seen_at, \
                u.id AS user_id, u.email, u.full_name, u.student_or_staff_id, \
                u.primary_role::text AS primary_role, u.unit_id, \
                un.code AS unit_code, un.name_vi AS unit_name_vi, un.name_en AS unit_name_en, \
                u.reliability_score \
         FROM public.user_sessions s \
         JOIN public.users u ON u.id = s.user_id \
         LEFT JOIN public.units un ON un.id = u.unit_id \
         WHERE s.token_sha256 = $1 \
           AND s.revoked_at IS NULL \
           AND s.expires_at > $2 \
           AND u.is_active = TRUE",
    )
    .bind(token_sha256.as_slice())
    .bind(now)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(sess) = sess else {
        return Ok(None);
    };

    // Debounce last_seen_at touch (every 60s)
    if (now - sess.last_seen_at).whole_seconds() >= 60 {
        let _ = sqlx::query("UPDATE public.user_sessions SET last_seen_at = $1 WHERE id = $2")
            .bind(now)
            .bind(sess.session_id)
            .execute(&mut *tx)
            .await;
    }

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
    .bind(sess.user_id)
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;

    let expected_csrf = derive_csrf_token(
        &state.config.csrf_secret,
        &sess.csrf_secret,
        sess.session_id,
    )?;

    if enforce_csrf && !is_safe_method(&parts.method) {
        let provided = parts
            .headers
            .get(&HEADER_X_CSRF_TOKEN)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if provided.trim().is_empty()
            || !verify_csrf_token(
                &state.config.csrf_secret,
                &sess.csrf_secret,
                sess.session_id,
                provided,
            )?
        {
            return Err(ApiError::forbidden(
                "csrf_invalid",
                "X-CSRF-Token không hợp lệ hoặc đã hết hạn.",
            ));
        }
    }

    let primary_role = parse_hust_role(&sess.primary_role).unwrap_or(HustRole::Student);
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

    let client_meta = parts
        .extensions
        .get::<ClientMeta>()
        .cloned()
        .unwrap_or_else(|| ClientMeta {
            client_ip: "127.0.0.1".to_owned(),
            ip_hash: hash_identifier("127.0.0.1"),
            ua_hash: hash_identifier("unknown"),
        });

    Ok(Some(AuthenticatedUser {
        session_id: sess.session_id,
        session_expires_at: sess.session_expires_at,
        user_id: sess.user_id,
        email: sess.email,
        full_name: sess.full_name,
        student_or_staff_id: sess.student_or_staff_id,
        primary_role,
        unit_id: sess.unit_id,
        unit_code: sess.unit_code,
        unit_name_vi: sess.unit_name_vi,
        unit_name_en: sess.unit_name_en,
        reliability_score: sess.reliability_score,
        csrf_token: expected_csrf,
        actor: ActorContext {
            user_id: sess.user_id,
            grants,
        },
        role_assignments,
        client_meta,
    }))
}

impl FromRequestParts<AppState> for AuthenticatedUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        match resolve_session_from_parts(parts, state, true).await? {
            Some(user) => Ok(user),
            None => Err(ApiError::unauthorized(
                "unauthenticated",
                "Phiên đăng nhập không tồn tại hoặc đã hết hạn. Vui lòng đăng nhập lại.",
            )),
        }
    }
}

impl FromRequestParts<AppState> for OptionalUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let user = resolve_session_from_parts(parts, state, false).await?;
        Ok(Self(user))
    }
}
