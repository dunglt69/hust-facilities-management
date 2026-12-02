#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod gcra;
pub mod handlers;
pub mod middleware;
pub mod realtime;
pub mod seed;
pub mod spa;
pub mod state;
pub mod xlsx;

use std::time::Duration;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post};
use tower_http::compression::CompressionLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::handlers::{
    admin, auth as auth_h, bookings, campus, incidents, labs, rooms, sse, timetable,
};
use crate::middleware::{csrf_boundary_middleware, security_headers_and_meta_middleware};
use crate::spa::spa_fallback_handler;
use crate::state::AppState;

const DEFAULT_JSON_BODY_LIMIT: usize = 512 * 1024;
const XLSX_UPLOAD_BODY_LIMIT: usize = 10 * 1024 * 1024;

/// Builds the complete production Axum 0.8.9 router for OUFM (`/api/v1/*`, `/health`,
/// authenticated SSE `/api/v1/events/stream`, security headers, CSRF boundary, and SPA fallback).
pub fn build_router(state: AppState) -> Router {
    let api_and_spa = Router::new()
        // Health & readiness probes + public active term metadata
        .route("/health", get(campus::health))
        .route("/healthz", get(campus::health))
        .route("/readyz", get(campus::health))
        .route(
            "/api/v1/system/active-term",
            get(timetable::get_active_term),
        )
        // 1. Authentication (Argon2id Session + CSRF)
        .route("/api/v1/auth/login", post(auth_h::login))
        .route("/api/v1/auth/logout", post(auth_h::logout))
        .route("/api/v1/auth/me", get(auth_h::me))
        // 2. Campus Overview, Map GeoJSON & HUST Directory
        .route("/api/v1/campus/overview", get(campus::campus_overview))
        .route("/api/v1/map/campus.geojson", get(campus::campus_geojson))
        .route("/api/v1/buildings", get(campus::list_buildings))
        .route("/api/v1/buildings/{code}", get(campus::building_detail))
        .route("/api/v1/units", get(campus::list_units))
        .route("/api/v1/majors", get(campus::list_majors))
        .route("/api/v1/clubs", get(campus::list_clubs))
        .route("/api/v1/lecturers", get(campus::list_lecturers))
        // 3. Live Empty Room Finder & Timetable
        .route("/api/v1/rooms/availability", get(rooms::room_availability))
        .route("/api/v1/rooms/{code}/schedule", get(rooms::room_schedule))
        .route("/api/v1/tkb", get(rooms::list_timetable))
        // 4. Smart Pareto/OSM Recommender & Bookings
        .route(
            "/api/v1/recommendations/rooms",
            post(bookings::recommend_rooms_handler),
        )
        .route(
            "/api/v1/bookings",
            get(bookings::list_bookings).post(bookings::create_booking),
        )
        .route(
            "/api/v1/bookings/{id}/endorse",
            post(bookings::endorse_booking),
        )
        .route(
            "/api/v1/bookings/{id}/approve",
            post(bookings::approve_booking),
        )
        .route(
            "/api/v1/bookings/{id}/reject",
            post(bookings::reject_booking),
        )
        .route(
            "/api/v1/bookings/{id}/cancel",
            post(bookings::cancel_booking),
        )
        .route(
            "/api/v1/bookings/{id}/checkin",
            post(bookings::checkin_booking),
        )
        // 5. Computer & Research Labs + AES-256-GCM Passcode Vault
        .route("/api/v1/labs", get(labs::list_labs))
        .route(
            "/api/v1/labs/{id}/roster",
            get(labs::get_lab_roster).post(labs::add_lab_roster),
        )
        .route(
            "/api/v1/labs/{id}/roster/{entry_id}",
            patch(labs::patch_lab_roster).delete(labs::delete_lab_roster),
        )
        .route(
            "/api/v1/labs/{id}/credentials/rotate",
            post(labs::rotate_lab_pin),
        )
        .route(
            "/api/v1/labs/{id}/credentials/reveal",
            post(labs::reveal_lab_pin),
        )
        .route(
            "/api/v1/labs/{id}/reveal-audit",
            get(labs::get_lab_reveal_audit),
        )
        .route(
            "/api/v1/lab-exceptions",
            get(labs::list_lab_exceptions).post(labs::create_lab_exception),
        )
        .route(
            "/api/v1/lab-exceptions/{id}/decide",
            post(labs::decide_lab_exception),
        )
        // 6. Facility Incidents & Auto-Relocation
        .route(
            "/api/v1/incidents",
            get(incidents::list_incidents).post(incidents::create_incident),
        )
        .route(
            "/api/v1/incidents/{id}/status",
            patch(incidents::patch_incident_status),
        )
        .route(
            "/api/v1/incidents/{id}/relocate-preview",
            post(incidents::relocate_preview),
        )
        .route(
            "/api/v1/incidents/{id}/relocate-commit",
            post(incidents::relocate_commit),
        )
        // 7. Security Watch, Governance RBAC & HMAC Audit
        .route(
            "/api/v1/security/door-roster",
            get(admin::security_door_roster),
        )
        .route(
            "/api/v1/security/door-checks",
            post(admin::record_security_door_check),
        )
        .route(
            "/api/v1/admin/roles",
            get(admin::list_admin_roles).post(admin::assign_admin_role),
        )
        .route("/api/v1/admin/roles/{id}", delete(admin::revoke_admin_role))
        .route(
            "/api/v1/admin/club-authorizations",
            get(admin::list_club_authorizations).post(admin::grant_club_authorization),
        )
        .route(
            "/api/v1/admin/club-authorizations/{id}",
            delete(admin::revoke_club_authorization),
        )
        .route("/api/v1/audit", get(admin::list_audit))
        .route("/api/v1/audit/verify", get(admin::verify_audit_chain))
        // SPA Static Assets & Client Route Fallback
        .fallback(spa_fallback_handler)
        .layer(DefaultBodyLimit::max(DEFAULT_JSON_BODY_LIMIT))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(30),
        ))
        .layer(CompressionLayer::new());

    // 10 MB Excel timetable upload route (outside 512 KB JSON limit, inside CSRF + security headers)
    let upload_routes = Router::new()
        .route(
            "/api/v1/admin/timetable/import",
            post(timetable::import_timetable),
        )
        .layer(DefaultBodyLimit::max(XLSX_UPLOAD_BODY_LIMIT))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(60),
        ));

    // Long-lived authenticated SSE stream sits outside CompressionLayer and TimeoutLayer
    let sse_routes = Router::new().route("/api/v1/events/stream", get(sse::events_stream));

    api_and_spa
        .merge(upload_routes)
        .merge(sse_routes)
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            csrf_boundary_middleware,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            security_headers_and_meta_middleware,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
