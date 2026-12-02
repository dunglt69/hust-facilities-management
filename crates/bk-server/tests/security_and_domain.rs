use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, COOKIE, REFERRER_POLICY, SET_COOKIE,
    X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{Method, Request, StatusCode};
use bk_server::auth::BoundedArgon2Hasher;
use bk_server::build_router;
use bk_server::config::AppConfig;
use bk_server::db::connect_pool;
use bk_server::middleware::{OUFM_CSP, PERMISSIONS_POLICY};
use bk_server::realtime::EventBus;
use bk_server::state::AppState;
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tokio::sync::Mutex;
use tower::ServiceExt as _;

static DB_TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn db_lock() -> &'static Mutex<()> {
    DB_TEST_LOCK.get_or_init(|| Mutex::new(()))
}

async fn build_test_app() -> Router {
    let mut config = AppConfig::from_env().expect("valid AppConfig");
    config.is_production = false;
    let pool = connect_pool(&config.database_url, 8)
        .await
        .expect("PostgreSQL 18.7 on 127.0.0.1:5440 must be running");
    let vault_cipher = config.build_vault_cipher().expect("vault cipher");
    let audit_signer = config.build_audit_signer().expect("audit signer");
    let hasher = BoundedArgon2Hasher::new(19_456, 2, 1, 6).expect("hasher");
    let event_bus = EventBus::new(128);
    let geojson_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/hust_campus_map.geojson");
    let base_geojson: Option<Value> = std::fs::read_to_string(geojson_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    config.data_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let state = AppState::new(
        pool,
        config,
        vault_cipher,
        audit_signer,
        hasher,
        event_bus,
        base_geojson,
    );
    build_router(state)
}

async fn body_json(resp: axum::response::Response) -> Value {
    let bytes = to_bytes(resp.into_body(), 16 * 1024 * 1024)
        .await
        .expect("read body");
    if bytes.is_empty() {
        return Value::Null;
    }
    serde_json::from_slice(&bytes).expect("valid json body")
}

struct Session {
    cookie: String,
    csrf: String,
    me: Value,
}

fn seeded_password() -> String {
    std::env::var("OUFM_DEMO_PASSWORD")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "BKSpace@2026".to_owned())
}

fn seeded_email_for_role(role: &str) -> &'static str {
    match role {
        "student" => "sv01@student.oufm.demo",
        "club_officer" => "clb01@student.oufm.demo",
        "union_officer" => "doanhoi01@student.oufm.demo",
        "lecturer" => "giangvien@oufm.demo",
        "ta_lab_assistant" => "trogiang01@student.oufm.demo",
        "lab_manager" => "truonglab@oufm.demo",
        "school_office" => "vanphongkhoa@oufm.demo",
        "library_manager" => "thuvien.tqb@oufm.demo",
        "building_manager" => "qltn.c7b1d8@oufm.demo",
        "facilities_tech" => "kythuat.csvc@oufm.demo",
        "facilities_manager" => "bancsvc@oufm.demo",
        "academic_affairs" => "bandaotao@oufm.demo",
        "student_affairs" => "banctsv@oufm.demo",
        "security_guard" => "baove@oufm.demo",
        "system_admin" => "quantri@oufm.demo",
        other => panic!("no seeded account mapped for primary_role={other}"),
    }
}

async fn login_with_password(app: &Router, email: &str, password: &str) -> Session {
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/auth/login")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "email": email, "password": password }).to_string(),
        ))
        .expect("login req");
    let resp = app.clone().oneshot(req).await.expect("login resp");
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "Argon2id login failed for {email}"
    );
    let set_cookie = resp
        .headers()
        .get(SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("Set-Cookie header present")
        .to_owned();
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Strict"));
    assert!(set_cookie.contains("Path=/"));

    let cookie = set_cookie
        .split(';')
        .next()
        .expect("cookie kv")
        .trim()
        .to_owned();
    let body = body_json(resp).await;
    let csrf = body["csrf_token"].as_str().expect("csrf_token").to_owned();
    assert!(!csrf.is_empty());
    Session {
        cookie,
        csrf,
        me: body,
    }
}

async fn api_get(app: &Router, uri: &str, sess: Option<&Session>) -> axum::response::Response {
    let mut builder = Request::builder().method(Method::GET).uri(uri);
    if let Some(s) = sess {
        builder = builder.header(COOKIE, &s.cookie);
    }
    app.clone()
        .oneshot(builder.body(Body::empty()).expect("req"))
        .await
        .expect("resp")
}

async fn api_json(
    app: &Router,
    method: Method,
    uri: &str,
    sess: &Session,
    payload: Value,
) -> axum::response::Response {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(CONTENT_TYPE, "application/json")
        .header(COOKIE, &sess.cookie)
        .header("x-csrf-token", &sess.csrf)
        .body(Body::from(payload.to_string()))
        .expect("req");
    app.clone().oneshot(req).await.expect("resp")
}

fn build_synthetic_xlsx(rows: &[&[&str]]) -> Vec<u8> {
    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }
    fn col_letters(mut col: usize) -> String {
        let mut chars = Vec::new();
        loop {
            chars.push((b'A' + (col % 26) as u8) as char);
            if col < 26 {
                break;
            }
            col = col / 26 - 1;
        }
        chars.into_iter().rev().collect()
    }

    let mut sheet_xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    for (r_idx, row) in rows.iter().enumerate() {
        let rnum = r_idx + 1;
        sheet_xml.push_str(&format!(r#"<row r="{rnum}">"#));
        for (c_idx, val) in row.iter().enumerate() {
            let cref = format!("{}{}", col_letters(c_idx), rnum);
            sheet_xml.push_str(&format!(
                r#"<c r="{cref}" t="inlineStr"><is><t>{}</t></is></c>"#,
                xml_escape(val)
            ));
        }
        sheet_xml.push_str("</row>");
    }
    sheet_xml.push_str("</sheetData></worksheet>");

    let files: [(&str, &[u8]); 3] = [
        (
            "xl/workbook.xml",
            br#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        ("xl/worksheets/sheet1.xml", sheet_xml.as_bytes()),
    ];

    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, content) in files {
        let name_b = name.as_bytes();
        let offset = out.len() as u32;
        let len = content.len() as u32;
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name_b);
        out.extend_from_slice(content);

        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20_u16.to_le_bytes());
        cd.extend_from_slice(&20_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u32.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u32.to_le_bytes());
        cd.extend_from_slice(&offset.to_le_bytes());
        cd.extend_from_slice(name_b);
    }

    let cd_offset = out.len() as u32;
    let cd_size = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

#[tokio::test]
async fn unauthenticated_endpoints_fail_closed_and_security_headers_present() {
    let _guard = db_lock().lock().await;
    let app = build_test_app().await;

    // 1. Pre-login public endpoints return 200 cleanly
    let health = api_get(&app, "/health", None).await;
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(
        health
            .headers()
            .get(CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok()),
        Some(OUFM_CSP)
    );
    assert_eq!(
        health
            .headers()
            .get(X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        health
            .headers()
            .get(X_FRAME_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("DENY")
    );
    assert_eq!(
        health
            .headers()
            .get(REFERRER_POLICY)
            .and_then(|v| v.to_str().ok()),
        Some("no-referrer")
    );
    assert_eq!(
        health
            .headers()
            .get("permissions-policy")
            .and_then(|v| v.to_str().ok()),
        Some(PERMISSIONS_POLICY)
    );
    assert_eq!(
        health
            .headers()
            .get("cross-origin-opener-policy")
            .and_then(|v| v.to_str().ok()),
        Some("same-origin")
    );
    assert_eq!(
        health
            .headers()
            .get("cross-origin-resource-policy")
            .and_then(|v| v.to_str().ok()),
        Some("same-origin")
    );

    let term = api_get(&app, "/api/v1/system/active-term", None).await;
    assert_eq!(term.status(), StatusCode::OK);
    assert_eq!(
        term.headers()
            .get(CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store, private")
    );
    let term_json = body_json(term).await;
    assert!(!term_json["term_code"].as_str().unwrap_or("").is_empty());

    // /api/v1/auth/me returns 200 { authenticated: false } (zero 401 console spam)
    let me = api_get(&app, "/api/v1/auth/me", None).await;
    assert_eq!(me.status(), StatusCode::OK);
    let me_json = body_json(me).await;
    assert_eq!(me_json["authenticated"], Value::Bool(false));

    // Removed passwordless demo-account / role-switch endpoints MUST return 404
    let demo_list = api_get(&app, "/api/v1/auth/demo-accounts", None).await;
    assert_eq!(demo_list.status(), StatusCode::NOT_FOUND);
    let demo_switch = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/demo-switch")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "role": "system_admin" }).to_string()))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(demo_switch.status(), StatusCode::NOT_FOUND);

    // 2. All operational API endpoints MUST fail closed with 401 when unauthenticated
    let protected_paths = [
        "/api/v1/campus/overview",
        "/api/v1/map/campus.geojson",
        "/api/v1/buildings",
        "/api/v1/buildings/C7",
        "/api/v1/units",
        "/api/v1/majors",
        "/api/v1/clubs",
        "/api/v1/lecturers",
        "/api/v1/rooms/availability",
        "/api/v1/rooms/C7-205/schedule",
        "/api/v1/tkb",
        "/api/v1/labs",
        "/api/v1/incidents",
        "/api/v1/bookings",
        "/api/v1/admin/roles",
        "/api/v1/admin/club-authorizations",
        "/api/v1/audit",
        "/api/v1/security/door-roster",
    ];
    for path in protected_paths {
        let resp = api_get(&app, path, None).await;
        assert_eq!(
            resp.status(),
            StatusCode::UNAUTHORIZED,
            "endpoint {path} leaked without auth!"
        );
    }
}

#[tokio::test]
async fn real_argon2id_login_csrf_logout_and_replay_rejected() {
    let _guard = db_lock().lock().await;
    let app = build_test_app().await;
    let pw = seeded_password();
    let student_email = seeded_email_for_role("student");

    // Wrong password & unknown email rejected cleanly with 401
    let bad_pw = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/login")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "email": &student_email, "password": "WrongPassword999!" }).to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(bad_pw.status(), StatusCode::UNAUTHORIZED);

    let unknown = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/login")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "email": "nobody@oufm.demo", "password": &pw }).to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);

    // Real Argon2id login succeeds with SameSite=Strict cookie + CSRF + capabilities
    let sess = login_with_password(&app, student_email, &pw).await;
    assert_eq!(sess.me["authenticated"], Value::Bool(true));
    let workspaces = sess.me["capabilities"]["allowed_workspaces"]
        .as_array()
        .expect("allowed_workspaces");
    assert!(!workspaces.iter().any(|w| w.as_str() == Some("timetable")));
    assert_eq!(
        sess.me["capabilities"]["allowed_booking_purposes"],
        json!(["tqb_group_study"])
    );

    // Protected route works while logged in
    let rooms_ok = api_get(&app, "/api/v1/rooms/availability?building=C7", Some(&sess)).await;
    assert_eq!(rooms_ok.status(), StatusCode::OK);

    // Mutating request without CSRF token rejected 403
    let no_csrf = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/logout")
                .header(COOKIE, &sess.cookie)
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

    // Mutating request with invalid CSRF token rejected 403
    let bad_csrf = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/logout")
                .header(COOKIE, &sess.cookie)
                .header("x-csrf-token", "0000deadbeef")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(bad_csrf.status(), StatusCode::FORBIDDEN);

    // Logout with valid CSRF token revokes DB session and clears cookie
    let logout = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/logout")
                .header(COOKIE, &sess.cookie)
                .header("x-csrf-token", &sess.csrf)
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);
    let clear_hdr = logout
        .headers()
        .get(SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(clear_hdr.contains("Max-Age=0"));
    assert!(clear_hdr.contains("SameSite=Strict"));

    // Post-logout replay of revoked session cookie MUST return 401!
    let replay = api_get(&app, "/api/v1/rooms/availability?building=C7", Some(&sess)).await;
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);

    let me_after = api_get(&app, "/api/v1/auth/me", Some(&sess)).await;
    assert_eq!(me_after.status(), StatusCode::OK);
    assert_eq!(
        body_json(me_after).await["authenticated"],
        Value::Bool(false)
    );
}

#[tokio::test]
async fn binary_room_availability_has_zero_free_partial_and_labs_not_bookable() {
    let _guard = db_lock().lock().await;
    let app = build_test_app().await;
    let pw = seeded_password();
    let student_email = seeded_email_for_role("student");
    let sess = login_with_password(&app, student_email, &pw).await;

    let resp = api_get(
        &app,
        "/api/v1/rooms/availability?date=2026-09-21&week=5&day_of_week=2&start_min=405&end_min=1050",
        Some(&sess),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let data = body_json(resp).await;
    let summary = &data["summary"];
    assert_eq!(summary["free_partial"].as_u64(), Some(0));
    assert_eq!(summary["free"].as_u64(), summary["free_full"].as_u64());
    let total = summary["total_matching"].as_u64().unwrap_or(0);
    assert!(total > 100);
    assert_eq!(
        total,
        summary["free"].as_u64().unwrap_or(0)
            + summary["occupied"].as_u64().unwrap_or(0)
            + summary["maintenance_or_degraded"].as_u64().unwrap_or(0)
    );

    let rooms = data["rooms"].as_array().expect("rooms array");
    let mut saw_lab = false;
    for r in rooms {
        let state = r["availability_state"].as_str().unwrap_or("");
        assert!(
            matches!(state, "free" | "occupied" | "maintenance"),
            "unexpected availability_state={state}"
        );
        if r["kind"].as_str() == Some("lab") {
            saw_lab = true;
            assert_eq!(
                r["is_bookable"],
                Value::Bool(false),
                "lab room must not be bookable"
            );
        }
    }
    assert!(
        saw_lab,
        "expected at least one lab room in availability response"
    );

    // Filtering by removed state "free_partial" returns 0 rooms
    let partial_resp = api_get(
        &app,
        "/api/v1/rooms/availability?availability=free_partial",
        Some(&sess),
    )
    .await;
    assert_eq!(partial_resp.status(), StatusCode::OK);
    assert_eq!(
        body_json(partial_resp).await["rooms"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
}

#[tokio::test]
async fn lab_booking_rejected_422_and_labs_excluded_from_recommender() {
    let _guard = db_lock().lock().await;
    let app = build_test_app().await;
    let pw = seeded_password();
    let lecturer_email = seeded_email_for_role("lecturer");
    let sess = login_with_password(&app, lecturer_email, &pw).await;

    // Locate a real lab room
    let labs_resp = api_get(&app, "/api/v1/labs", Some(&sess)).await;
    assert_eq!(labs_resp.status(), StatusCode::OK);
    let labs_json = body_json(labs_resp).await;
    let lab_room_code = labs_json["labs"][0]["room_code"]
        .as_str()
        .expect("lab room_code")
        .to_owned();

    let start = (OffsetDateTime::now_utc() + Duration::days(3))
        .format(&Rfc3339)
        .expect("fmt");
    let end = (OffsetDateTime::now_utc() + Duration::days(3) + Duration::hours(2))
        .format(&Rfc3339)
        .expect("fmt");

    // Lecturer trying to book a lab room as makeup_class -> strictly 422!
    let resp = api_json(
        &app,
        Method::POST,
        "/api/v1/bookings",
        &sess,
        json!({
            "room_code": lab_room_code,
            "purpose": "makeup_class",
            "title": "Học bù thử nghiệm trong Lab",
            "start_at": start,
            "end_at": end,
            "attendee_count": 30
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let err = body_json(resp).await;
    assert_eq!(err["error"]["code"].as_str(), Some("lab_not_bookable"));

    // Recommender must NEVER suggest a lab room
    let rec_resp = api_json(
        &app,
        Method::POST,
        "/api/v1/recommendations/rooms",
        &sess,
        json!({
            "anchor_building_code": "B1",
            "purpose": "makeup_class",
            "date": "2026-09-21",
            "week": 5,
            "start_min": 405,
            "end_min": 550,
            "attendees": 35,
            "limit": 30
        }),
    )
    .await;
    assert_eq!(rec_resp.status(), StatusCode::OK);
    let rec_json = body_json(rec_resp).await;
    let lab_codes: Vec<String> = labs_json["labs"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .filter_map(|l| l["room_code"].as_str().map(str::to_owned))
        .collect();
    for item in rec_json["ranked"].as_array().unwrap_or(&Vec::new()) {
        let rc = item["room_code"].as_str().unwrap_or("");
        assert!(
            !lab_codes.iter().any(|lc| lc == rc),
            "lab {rc} leaked into recommender!"
        );
    }
}

#[tokio::test]
async fn student_library_only_and_union_club_authorization_lifecycle() {
    let _guard = db_lock().lock().await;
    let app = build_test_app().await;
    let pw = seeded_password();
    let student_email = seeded_email_for_role("student");
    let club_email = seeded_email_for_role("club_officer");
    let union_email = seeded_email_for_role("union_officer");

    let student = login_with_password(&app, student_email, &pw).await;
    let club_rep = login_with_password(&app, club_email, &pw).await;
    let union_sess = login_with_password(&app, union_email, &pw).await;

    // Fetch clubs
    let clubs_json = body_json(api_get(&app, "/api/v1/clubs", Some(&student)).await).await;
    let clubs = clubs_json["clubs"].as_array().expect("clubs");
    let bksec_id = clubs
        .iter()
        .find(|c| c["code"].as_str() == Some("BKSEC"))
        .unwrap_or(&clubs[0])["id"]
        .as_str()
        .expect("club id")
        .to_owned();
    let other_club_id = clubs
        .iter()
        .find(|c| c["id"].as_str() != Some(bksec_id.as_str()))
        .expect("second club")["id"]
        .as_str()
        .expect("other club id")
        .to_owned();

    let start = (OffsetDateTime::now_utc() + Duration::days(5))
        .format(&Rfc3339)
        .expect("fmt");
    let end = (OffsetDateTime::now_utc() + Duration::days(5) + Duration::hours(2))
        .format(&Rfc3339)
        .expect("fmt");

    // 1. Regular student attempting club_event or makeup_class -> strictly 403!
    let stu_club = api_json(
        &app,
        Method::POST,
        "/api/v1/bookings",
        &student,
        json!({
            "room_code": "D5-201",
            "purpose": "club_event",
            "title": "Sinh hoạt CLB không có ủy quyền",
            "club_id": bksec_id,
            "start_at": start,
            "end_at": end,
            "attendee_count": 30
        }),
    )
    .await;
    assert_eq!(stu_club.status(), StatusCode::FORBIDDEN);

    let stu_makeup = api_json(
        &app,
        Method::POST,
        "/api/v1/bookings",
        &student,
        json!({
            "room_code": "D5-201",
            "purpose": "makeup_class",
            "title": "Sinh viên không thể đặt học bù",
            "start_at": start,
            "end_at": end,
            "attendee_count": 40
        }),
    )
    .await;
    assert_eq!(stu_makeup.status(), StatusCode::FORBIDDEN);

    // 2. Authorized club_officer can book for their club, but NOT another club!
    let club_wrong = api_json(
        &app,
        Method::POST,
        "/api/v1/bookings",
        &club_rep,
        json!({
            "room_code": "D5-201",
            "purpose": "club_event",
            "title": "Đặt sai CLB",
            "club_id": other_club_id,
            "start_at": start,
            "end_at": end,
            "attendee_count": 30
        }),
    )
    .await;
    assert_eq!(club_wrong.status(), StatusCode::FORBIDDEN);

    let club_ok = api_json(
        &app,
        Method::POST,
        "/api/v1/bookings",
        &club_rep,
        json!({
            "room_code": "D5-201",
            "purpose": "club_event",
            "title": "Workshop An toàn thông tin CLB",
            "club_id": bksec_id,
            "start_at": start,
            "end_at": end,
            "attendee_count": 35
        }),
    )
    .await;
    assert_eq!(club_ok.status(), StatusCode::CREATED);
    let created_club_booking = body_json(club_ok).await;
    assert_eq!(
        created_club_booking["status"].as_str(),
        Some("pending_endorsement")
    );
    let club_bid = created_club_booking["id"].as_str().expect("booking id");
    let cancel_res = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/bookings/{club_bid}/cancel"),
        &club_rep,
        json!({ "reason": "integration test cleanup" }),
    )
    .await;
    assert_eq!(cancel_res.status(), StatusCode::OK);

    // 3. union_officer grants & revokes club_officer authorization for student
    assert_eq!(
        union_sess.me["capabilities"]["allowed_admin_tabs"],
        json!(["club_auth"])
    );
    assert_eq!(
        api_get(&app, "/api/v1/audit", Some(&union_sess))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );

    let grant_resp = api_json(
        &app,
        Method::POST,
        "/api/v1/admin/club-authorizations",
        &union_sess,
        json!({
            "user_email": student_email,
            "club_id": other_club_id
        }),
    )
    .await;
    assert_eq!(grant_resp.status(), StatusCode::CREATED);
    let grant_body = body_json(grant_resp).await;
    let grant_id = grant_body["id"].as_str().expect("grant id").to_owned();

    // Student can now book for that exact granted club!
    let stu_granted = api_json(
        &app,
        Method::POST,
        "/api/v1/bookings",
        &student,
        json!({
            "room_code": "D5-201",
            "purpose": "club_event",
            "title": "Sinh hoạt CLB sau khi được Đoàn duyệt",
            "club_id": other_club_id,
            "start_at": start,
            "end_at": end,
            "attendee_count": 25
        }),
    )
    .await;
    assert_eq!(stu_granted.status(), StatusCode::CREATED);
    let sb_id = body_json(stu_granted).await["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let _ = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/bookings/{sb_id}/cancel"),
        &student,
        json!({ "reason": "cleanup" }),
    )
    .await;

    // Revoke grant -> student is immediately blocked again (403)!
    let revoke_req = Request::builder()
        .method(Method::DELETE)
        .uri(format!("/api/v1/admin/club-authorizations/{grant_id}"))
        .header(COOKIE, &union_sess.cookie)
        .header("x-csrf-token", &union_sess.csrf)
        .body(Body::empty())
        .expect("revoke req");
    let revoke_resp = app.clone().oneshot(revoke_req).await.expect("revoke resp");
    assert_eq!(revoke_resp.status(), StatusCode::OK);

    let stu_after_revoke = api_json(
        &app,
        Method::POST,
        "/api/v1/bookings",
        &student,
        json!({
            "room_code": "D5-201",
            "purpose": "club_event",
            "title": "Thử lại sau khi bị thu hồi quyền",
            "club_id": other_club_id,
            "start_at": start,
            "end_at": end,
            "attendee_count": 25
        }),
    )
    .await;
    assert_eq!(stu_after_revoke.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn lecturer_approves_lab_without_safety_briefing_and_guard_blocked_403() {
    let _guard = db_lock().lock().await;
    let app = build_test_app().await;
    let pw = seeded_password();

    let guard_email = seeded_email_for_role("security_guard");
    let student_email = seeded_email_for_role("student");
    let lecturer_email = seeded_email_for_role("lecturer");

    let guard = login_with_password(&app, guard_email, &pw).await;
    let student = login_with_password(&app, student_email, &pw).await;
    let lecturer = login_with_password(&app, lecturer_email, &pw).await;

    // 1. Security guard strictly blocked from /api/v1/labs (403)
    assert_eq!(
        api_get(&app, "/api/v1/labs", Some(&guard)).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        api_get(&app, "/api/v1/security/door-roster", Some(&guard))
            .await
            .status(),
        StatusCode::OK
    );

    // 2. Lecturer lists labs -> finds lab in their unit (e.g. SME) with can_manage_lab = true & requires_safety_briefing = false
    let lec_labs = body_json(api_get(&app, "/api/v1/labs", Some(&lecturer)).await).await;
    let managed_lab = lec_labs["labs"]
        .as_array()
        .expect("labs")
        .iter()
        .find(|l| l["can_manage_lab"] == Value::Bool(true))
        .expect("lecturer must manage at least one lab in their school/unit");
    assert_eq!(managed_lab["requires_safety_briefing"], Value::Bool(false));
    let lab_id = managed_lab["id"].as_str().expect("lab_id").to_owned();

    // Guard attempting PIN reveal -> 403!
    let guard_pin = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/labs/{lab_id}/credentials/reveal"),
        &guard,
        json!({}),
    )
    .await;
    assert_eq!(guard_pin.status(), StatusCode::FORBIDDEN);

    // Student submits lab exception with safety_briefed_ack = false for an active window [now-10m, now+2h]
    let now = OffsetDateTime::now_utc();
    let start_at = (now - Duration::minutes(10)).format(&Rfc3339).expect("fmt");
    let end_at = (now + Duration::hours(2)).format(&Rfc3339).expect("fmt");
    let exc_create = api_json(
        &app,
        Method::POST,
        "/api/v1/lab-exceptions",
        &student,
        json!({
            "lab_id": lab_id,
            "justification": "Thực hành đo đạc đồ án môn học dưới hướng dẫn giảng viên",
            "start_at": start_at,
            "end_at": end_at,
            "safety_briefed_ack": false
        }),
    )
    .await;
    assert_eq!(exc_create.status(), StatusCode::CREATED);
    let exc_id = body_json(exc_create).await["id"]
        .as_str()
        .expect("exc_id")
        .to_owned();

    // Lecturer approves lab exception WITHOUT any safety briefing gate!
    let decide_resp = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/lab-exceptions/{exc_id}/decide"),
        &lecturer,
        json!({ "decision": "approve", "note": "Giảng viên duyệt vào phòng thí nghiệm" }),
    )
    .await;
    assert_eq!(decide_resp.status(), StatusCode::OK);
    assert_eq!(
        body_json(decide_resp).await["status"].as_str(),
        Some("approved")
    );

    // Student can now reveal lab PIN immediately (no safety briefing block!)
    let pin_resp = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/labs/{lab_id}/credentials/reveal"),
        &student,
        json!({}),
    )
    .await;
    assert_eq!(pin_resp.status(), StatusCode::OK);
    let pin_json = body_json(pin_resp).await;
    assert!(pin_json["pin"].as_str().is_some_and(|p| p.len() >= 6));

    // Lecturer can view reveal audit log; student cannot (403)
    assert_eq!(
        api_get(
            &app,
            &format!("/api/v1/labs/{lab_id}/reveal-audit"),
            Some(&lecturer)
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        api_get(
            &app,
            &format!("/api/v1/labs/{lab_id}/reveal-audit"),
            Some(&student)
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn building_manager_on_d5_blocked_422_by_postgres_trigger() {
    let _guard = db_lock().lock().await;
    let app = build_test_app().await;
    let pw = seeded_password();
    let sysadmin_email = seeded_email_for_role("system_admin");
    let student_email = seeded_email_for_role("student");

    let sysadmin = login_with_password(&app, sysadmin_email, &pw).await;
    assert_eq!(
        sysadmin.me["capabilities"]["allowed_admin_tabs"],
        json!(["rbac", "club_auth", "timetable_import", "audit"])
    );

    let resp = api_json(
        &app,
        Method::POST,
        "/api/v1/admin/roles",
        &sysadmin,
        json!({
            "user_email": student_email,
            "role": "building_manager",
            "building_code": "D5"
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let err = body_json(resp).await;
    assert_eq!(err["error"]["code"].as_str(), Some("governance_violation"));
    assert_eq!(err["error"]["pg_sqlstate"].as_str(), Some("23514"));

    // Verify HMAC audit chain remains intact
    let audit_verify = api_get(&app, "/api/v1/audit/verify", Some(&sysadmin)).await;
    assert_eq!(audit_verify.status(), StatusCode::OK);
    assert_eq!(body_json(audit_verify).await["valid"], Value::Bool(true));
}

#[tokio::test]
async fn timetable_import_enforces_rbac_validates_xlsx_and_syncs_atomically() {
    let _guard = db_lock().lock().await;
    let app = build_test_app().await;
    let pw = seeded_password();
    let student_email = seeded_email_for_role("student");
    let aa_email = seeded_email_for_role("academic_affairs");
    let sysadmin_email = seeded_email_for_role("system_admin");

    let student = login_with_password(&app, student_email, &pw).await;
    let aa = login_with_password(&app, aa_email, &pw).await;
    let sysadmin = login_with_password(&app, sysadmin_email, &pw).await;

    assert_eq!(
        aa.me["capabilities"]["allowed_admin_tabs"],
        json!(["timetable_import"])
    );
    assert_eq!(
        api_get(&app, "/api/v1/audit", Some(&aa)).await.status(),
        StatusCode::FORBIDDEN
    );

    // 1. Non-admin (student) rejected with 403
    let non_admin = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/admin/timetable/import")
                .header(CONTENT_TYPE, "application/octet-stream")
                .header("x-filename", "bad.xlsx")
                .header(COOKIE, &student.cookie)
                .header("x-csrf-token", &student.csrf)
                .body(Body::from(b"not an xlsx".to_vec()))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(non_admin.status(), StatusCode::FORBIDDEN);

    // 2. Malformed non-ZIP file rejected with 422
    let malformed = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/admin/timetable/import")
                .header(CONTENT_TYPE, "application/octet-stream")
                .header("x-filename", "corrupt.xlsx")
                .header(COOKIE, &aa.cookie)
                .header("x-csrf-token", &aa.csrf)
                .body(Body::from(b"garbage bytes".to_vec()))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert!(matches!(
        malformed.status(),
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY
    ));

    // 3. Valid ZIP missing required HUST columns rejected with 422
    let wrong_schema_xlsx = build_synthetic_xlsx(&[&["Foo", "Bar"], &["1", "2"]]);
    let bad_schema = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/admin/timetable/import")
                .header(CONTENT_TYPE, "application/octet-stream")
                .header("x-filename", "wrong_schema.xlsx")
                .header(COOKIE, &aa.cookie)
                .header("x-csrf-token", &aa.csrf)
                .body(Body::from(wrong_schema_xlsx))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(bad_schema.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // 4. Valid synthetic HUST XLSX uploaded via multipart/form-data atomically updates active term
    let header: &[&str] = &[
        "Kỳ",
        "Trường_Viện_Khoa",
        "Mã_lớp",
        "Mã_HP",
        "Tên_HP",
        "Thứ",
        "Thời_gian",
        "Kíp",
        "Tuần",
        "Phòng",
        "SLĐK",
        "SL_Max",
        "Trạng_thái",
    ];
    let r_active: &[&str] = &[
        "20262",
        "TCNTT",
        "190001",
        "IT4409",
        "Công nghệ Web và dịch vụ trực tuyến",
        "2",
        "0645-0910",
        "Sáng",
        "2-9,11-18",
        "C7-205",
        "68",
        "70",
        "Điều chỉnh ĐK",
    ];
    let r_cancelled: &[&str] = &[
        "20262",
        "TCNTT",
        "190002",
        "IT4409",
        "Lớp bị hủy",
        "3",
        "0645-0910",
        "Sáng",
        "2-9",
        "D5-201",
        "0",
        "60",
        "Huỷ lớp",
    ];
    let synthetic_xlsx =
        build_synthetic_xlsx(&[&["THỜI KHÓA BIỂU KỲ 20262"], header, r_active, r_cancelled]);
    let boundary = "----OUFMTestBoundary98765";
    let mut mp_body = Vec::new();
    mp_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"TKB20262-TEST.xlsx\"\r\nContent-Type: application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\r\n\r\n"
        )
        .as_bytes(),
    );
    mp_body.extend_from_slice(&synthetic_xlsx);
    mp_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let import_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/admin/timetable/import")
                .header(
                    CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .header(COOKIE, &aa.cookie)
                .header("x-csrf-token", &aa.csrf)
                .body(Body::from(mp_body))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(import_ok.status(), StatusCode::OK);
    let res_json = body_json(import_ok).await;
    assert_eq!(res_json["ok"], Value::Bool(true));
    assert_eq!(res_json["term_code"].as_str(), Some("20262"));
    assert_eq!(res_json["imported_rows"].as_u64(), Some(1));
    assert_eq!(res_json["skipped_rows"].as_u64(), Some(1));
    assert_eq!(res_json["rooms_matched"].as_u64(), Some(1));

    let term_after = body_json(api_get(&app, "/api/v1/system/active-term", None).await).await;
    assert_eq!(term_after["term_code"].as_str(), Some("20262"));
    assert_eq!(term_after["row_count"].as_i64(), Some(1));

    // 5. Restore real 14,733-row TKB20261-FULL.xlsx via raw octet-stream upload (when present locally)
    let real_xlsx_path = std::env::var("OUFM_TKB_XLSX_PATH")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../TKB20261-FULL.xlsx")
        });
    if real_xlsx_path.exists() {
        let real_bytes = std::fs::read(&real_xlsx_path).expect("read TKB20261-FULL.xlsx");
        let restore = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/admin/timetable/import")
                    .header(CONTENT_TYPE, "application/octet-stream")
                    .header("x-filename", "TKB20261-FULL.xlsx")
                    .header(COOKIE, &aa.cookie)
                    .header("x-csrf-token", &aa.csrf)
                    .body(Body::from(real_bytes))
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(restore.status(), StatusCode::OK);
        let restore_json = body_json(restore).await;
        assert_eq!(restore_json["ok"], Value::Bool(true));
        assert_eq!(restore_json["term_code"].as_str(), Some("20261"));
        assert_eq!(restore_json["imported_rows"].as_u64(), Some(14_106));
        assert_eq!(restore_json["skipped_rows"].as_u64(), Some(627));
        assert!(restore_json["rooms_matched"].as_u64().unwrap_or(0) >= 500);

        let term_restored =
            body_json(api_get(&app, "/api/v1/system/active-term", None).await).await;
        assert_eq!(term_restored["term_code"].as_str(), Some("20261"));
        assert_eq!(term_restored["row_count"].as_i64(), Some(14_106));
    }

    // Audit chain remains 100% cryptographically valid after all operations
    let audit_verify = api_get(&app, "/api/v1/audit/verify", Some(&sysadmin)).await;
    assert_eq!(audit_verify.status(), StatusCode::OK);
    assert_eq!(body_json(audit_verify).await["valid"], Value::Bool(true));
}

#[tokio::test]
async fn two_stage_club_sod_and_facilities_manager_d5_approval() {
    let _guard = db_lock().lock().await;
    let app = build_test_app().await;
    let pw = seeded_password();

    let club_email = seeded_email_for_role("club_officer");
    let union_email = seeded_email_for_role("union_officer");
    let fm_email = seeded_email_for_role("facilities_manager");
    let bm_email = seeded_email_for_role("building_manager");

    let club_rep = login_with_password(&app, club_email, &pw).await;
    let union_sess = login_with_password(&app, union_email, &pw).await;
    let fm = login_with_password(&app, fm_email, &pw).await;
    let bm = login_with_password(&app, bm_email, &pw).await;

    assert_eq!(
        fm.me["capabilities"]["allowed_workspaces"],
        json!(["incidents", "bookings", "map", "rooms", "security"])
    );
    assert_eq!(
        fm.me["capabilities"]["can_view_audit_log"],
        Value::Bool(false)
    );

    let clubs_json = body_json(api_get(&app, "/api/v1/clubs", Some(&club_rep)).await).await;
    let bksec_id = clubs_json["clubs"]
        .as_array()
        .expect("clubs")
        .iter()
        .find(|c| c["code"].as_str() == Some("BKSEC"))
        .expect("BKSEC")["id"]
        .as_str()
        .expect("id")
        .to_owned();

    // Pick a far-future window on D5-201 so it never conflicts with existing allocations
    let start = (OffsetDateTime::now_utc() + Duration::days(30))
        .format(&Rfc3339)
        .expect("fmt");
    let end = (OffsetDateTime::now_utc() + Duration::days(30) + Duration::hours(2))
        .format(&Rfc3339)
        .expect("fmt");

    // Stage 0: club_officer creates club_event on D5-201 -> pending_endorsement
    let create = api_json(
        &app,
        Method::POST,
        "/api/v1/bookings",
        &club_rep,
        json!({
            "room_code": "D5-201",
            "purpose": "club_event",
            "title": "Hội thảo học thuật CLB tại D5",
            "club_id": bksec_id,
            "start_at": start,
            "end_at": end,
            "attendee_count": 45
        }),
    )
    .await;
    assert_eq!(create.status(), StatusCode::CREATED);
    let bid = body_json(create).await["id"]
        .as_str()
        .expect("booking id")
        .to_owned();

    // Unendorsed approval by facilities_manager MUST fail (422 endorsement_required)
    let unendorsed = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/bookings/{bid}/approve"),
        &fm,
        json!({ "note": "Thử duyệt trước khi Đoàn xác nhận" }),
    )
    .await;
    assert_eq!(unendorsed.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Stage 1: union_officer endorses -> pending_approval
    let endorse = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/bookings/{bid}/endorse"),
        &union_sess,
        json!({ "note": "Đoàn Thanh niên xác nhận kế hoạch" }),
    )
    .await;
    assert_eq!(endorse.status(), StatusCode::OK);
    assert_eq!(
        body_json(endorse).await["status"].as_str(),
        Some("pending_approval")
    );

    // SoD: union_officer CANNOT stage-2 approve!
    let union_approve = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/bookings/{bid}/approve"),
        &union_sess,
        json!({ "note": "Thử tự duyệt bước 2" }),
    )
    .await;
    assert_eq!(union_approve.status(), StatusCode::FORBIDDEN);

    // Governance: building_manager (C7/B1/D8 only) CANNOT approve on D5 (404 via RLS or 403)!
    let bm_approve = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/bookings/{bid}/approve"),
        &bm,
        json!({ "note": "Ban QLTN không quản lý D5" }),
    )
    .await;
    assert!(matches!(
        bm_approve.status(),
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));

    // Stage 2: facilities_manager (Ban CSVC) approves D5-201 cleanly!
    let fm_approve = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/bookings/{bid}/approve"),
        &fm,
        json!({ "note": "Ban CSVC phê duyệt phòng giảng đường D5-201" }),
    )
    .await;
    assert_eq!(fm_approve.status(), StatusCode::OK);
    assert_eq!(
        body_json(fm_approve).await["status"].as_str(),
        Some("approved")
    );

    // Clean up test booking & allocation
    let cancel = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/bookings/{bid}/cancel"),
        &club_rep,
        json!({ "reason": "integration test cleanup" }),
    )
    .await;
    assert_eq!(cancel.status(), StatusCode::OK);
}

#[tokio::test]
async fn lecturer_can_rotate_lab_pin_and_building_manager_denied_pin() {
    let _guard = db_lock().lock().await;
    let app = build_test_app().await;
    let pw = seeded_password();

    let lec_email = seeded_email_for_role("lecturer");
    let bm_email = seeded_email_for_role("building_manager");

    let lecturer = login_with_password(&app, lec_email, &pw).await;
    let bm = login_with_password(&app, bm_email, &pw).await;

    let lec_labs = body_json(api_get(&app, "/api/v1/labs", Some(&lecturer)).await).await;
    let managed_lab = lec_labs["labs"]
        .as_array()
        .expect("labs")
        .iter()
        .find(|l| l["can_manage_lab"] == Value::Bool(true))
        .expect("lecturer manages lab");
    let lab_id = managed_lab["id"].as_str().expect("lab_id");

    // Lecturer can rotate door PIN for their assigned lab
    let rot = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/labs/{lab_id}/credentials/rotate"),
        &lecturer,
        json!({ "rotation_reason": "lecturer_test_rotation", "valid_days": 30 }),
    )
    .await;
    assert_eq!(rot.status(), StatusCode::OK);

    // Building manager is strictly denied lab PIN reveal (403)
    let bm_pin = api_json(
        &app,
        Method::POST,
        &format!("/api/v1/labs/{lab_id}/credentials/reveal"),
        &bm,
        json!({}),
    )
    .await;
    assert_eq!(bm_pin.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn additive_english_i18n_fields_and_search_present() {
    let _guard = db_lock().lock().await;
    let app = build_test_app().await;
    let pw = seeded_password();

    // 1. auth/me exposes user.unit_name_en & role_assignments[*].role_title_en
    let admin_email = seeded_email_for_role("system_admin");
    let admin = login_with_password(&app, admin_email, &pw).await;
    assert_eq!(
        admin.me["role_assignments"][0]["role_title_en"].as_str(),
        Some("System Administrator")
    );
    assert!(admin.me["user"].get("unit_name_en").is_some());

    let me_resp = api_get(&app, "/api/v1/auth/me", Some(&admin)).await;
    assert_eq!(me_resp.status(), StatusCode::OK);
    let me_body = body_json(me_resp).await;
    assert_eq!(
        me_body["role_assignments"][0]["role_title_en"].as_str(),
        Some("System Administrator")
    );
    assert!(me_body["user"].get("unit_name_en").is_some());

    // 3. labs exposes name_en & searches against name_en
    let labs_resp = body_json(api_get(&app, "/api/v1/labs", Some(&admin)).await).await;
    let labs = labs_resp["labs"].as_array().expect("labs");
    assert!(!labs.is_empty());
    assert!(labs[0].get("name_en").is_some());
    if let Some(en_sample) = labs.iter().find_map(|l| l["name_en"].as_str()) {
        let token = en_sample.split_whitespace().next().unwrap_or("Lab");
        let en_search =
            body_json(api_get(&app, &format!("/api/v1/labs?q={token}"), Some(&admin)).await).await;
        assert!(
            !en_search["labs"]
                .as_array()
                .expect("filtered labs")
                .is_empty(),
            "English lab search should match name_en token {token}"
        );
    }

    // 4. buildings/C7 exposes walk times to_building_name_en & building labs name_en
    let c7 = body_json(api_get(&app, "/api/v1/buildings/C7", Some(&admin)).await).await;
    let walks = c7["nearby_walk_times"].as_array().expect("walk times");
    assert!(!walks.is_empty());
    assert!(walks[0].get("to_building_name_en").is_some());
    if let Some(lab0) = c7["labs"].as_array().and_then(|arr| arr.first()) {
        assert!(lab0.get("name_en").is_some());
    }

    // 5. majors & lecturers expose unit_name_en; clubs exposes name_en & supports EN search
    let majors = body_json(api_get(&app, "/api/v1/majors", Some(&admin)).await).await;
    assert!(
        majors["majors"].as_array().expect("majors")[0]
            .get("unit_name_en")
            .is_some()
    );
    let lecturers = body_json(api_get(&app, "/api/v1/lecturers", Some(&admin)).await).await;
    assert!(
        lecturers["lecturers"].as_array().expect("lecturers")[0]
            .get("unit_name_en")
            .is_some()
    );
    let clubs = body_json(api_get(&app, "/api/v1/clubs", Some(&admin)).await).await;
    let clubs_arr = clubs["clubs"].as_array().expect("clubs");
    assert!(!clubs_arr.is_empty());
    if let Some(en_club) = clubs_arr.iter().find_map(|c| c["name_en"].as_str()) {
        let token = en_club.split_whitespace().next().unwrap_or("Club");
        let club_search =
            body_json(api_get(&app, &format!("/api/v1/clubs?q={token}"), Some(&admin)).await).await;
        assert!(
            !club_search["clubs"]
                .as_array()
                .expect("filtered clubs")
                .is_empty()
        );
    }

    // 6. admin/roles exposes role_title_en & admin/club-authorizations exposes club_name_en
    let roles = body_json(api_get(&app, "/api/v1/admin/roles", Some(&admin)).await).await;
    let roles_arr = roles["assignments"].as_array().expect("assignments");
    assert!(!roles_arr.is_empty());
    assert!(
        roles_arr[0]["role_title_en"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );

    let club_auths =
        body_json(api_get(&app, "/api/v1/admin/club-authorizations", Some(&admin)).await).await;
    if let Some(first_ca) = club_auths["authorizations"]
        .as_array()
        .and_then(|arr| arr.first())
    {
        assert!(first_ca.get("club_name_en").is_some());
    }

    // 7. bookings exposes club_name_en key on BookingDto
    let bookings = body_json(api_get(&app, "/api/v1/bookings", Some(&admin)).await).await;
    if let Some(first_b) = bookings["bookings"].as_array().and_then(|arr| arr.first()) {
        assert!(first_b.get("club_name_en").is_some());
    }

    // 8. rooms/availability matches building name_en in search query
    let buildings = body_json(api_get(&app, "/api/v1/buildings", Some(&admin)).await).await;
    if let Some(en_bldg) = buildings["buildings"]
        .as_array()
        .and_then(|arr| arr.iter().find_map(|b| b["name_en"].as_str()))
    {
        let token = en_bldg
            .split_whitespace()
            .find(|w| w.len() >= 4 && w.chars().all(|c| c.is_ascii_alphabetic()))
            .unwrap_or("Library");
        let room_search = body_json(
            api_get(
                &app,
                &format!("/api/v1/rooms/availability?q={token}"),
                Some(&admin),
            )
            .await,
        )
        .await;
        assert!(
            room_search["summary"]["total_matching"]
                .as_u64()
                .unwrap_or(0)
                > 0,
            "English building name search should return matching rooms for token {token}"
        );
    }
}
