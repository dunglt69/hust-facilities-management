use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result};
use bk_domain::audit::AuditOutcome;
use bk_domain::vault::compute_pin_dedup_hmac;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::auth::BoundedArgon2Hasher;
use crate::config::AppConfig;
use crate::db::{RlsContext, append_audit_in_tx, begin_rls_tx};

#[derive(Debug, Deserialize)]
struct SeedFile {
    metadata: SeedMetadata,
    units: Vec<SeedUnit>,
    majors: Vec<SeedMajor>,
    buildings: Vec<SeedBuilding>,
    walking_times: Vec<SeedWalkTime>,
    rooms: Vec<SeedRoom>,
    labs: Vec<SeedLab>,
    clubs: Vec<SeedClub>,
    lecturers: Vec<SeedLecturer>,
    tkb_schedules: Vec<SeedTimetableRow>,
    demo_users: Vec<SeedDemoUser>,
    demo_workflows: SeedDemoWorkflows,
}

#[derive(Debug, Deserialize)]
struct SeedMetadata {
    #[serde(default = "default_demo_pw")]
    demo_password_plaintext: String,
}

fn default_demo_pw() -> String {
    std::env::var("OUFM_DEMO_PASSWORD")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "BKSpace@2026".to_owned())
}

#[derive(Debug, Deserialize)]
struct SeedUnit {
    code: String,
    name_vi: String,
    name_en: Option<String>,
    kind: String,
    office_building: Option<String>,
    office_room: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    website: Option<String>,
    tkb_unit_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SeedMajor {
    code: String,
    name_vi: String,
    name_en: Option<String>,
    unit_code: String,
    #[serde(default = "default_ug")]
    degree_level: String,
    #[serde(default = "default_std")]
    program_type: String,
}

fn default_ug() -> String {
    "undergraduate".to_owned()
}
fn default_std() -> String {
    "standard".to_owned()
}

#[derive(Debug, Deserialize)]
struct SeedBuilding {
    code: String,
    name_vi: String,
    name_en: Option<String>,
    governance_tier: String,
    has_building_manager: bool,
    primary_unit_code: Option<String>,
    zone: String,
    lat: Option<f64>,
    lng: Option<f64>,
    floors: i16,
    has_elevator: bool,
    osm_way_id: Option<i64>,
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SeedWalkTime {
    from_building_code: String,
    to_building_code: String,
    distance_meters: i32,
    walk_minutes: f64,
}

#[derive(Debug, Deserialize)]
struct SeedRoom {
    code: String,
    name: String,
    building_code: String,
    unit_code: Option<String>,
    floor: i16,
    wing: Option<String>,
    kind: String,
    capacity: i32,
    effective_capacity: i32,
    min_group_size: i16,
    equipment: Value,
    status: String,
    is_bookable: bool,
}

#[derive(Debug, Deserialize)]
struct SeedLab {
    code: String,
    name_vi: String,
    name_en: Option<String>,
    room_code: String,
    unit_code: String,
    security_level: String,
    smart_lock_provider: String,
    lock_device_ref: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    requires_safety_briefing: bool,
    workstation_count: i32,
    working_workstations: i32,
    equipment_summary: Option<String>,
    initial_demo_pin: String,
}

#[derive(Debug, Deserialize)]
struct SeedClub {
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

#[derive(Debug, Deserialize)]
struct SeedLecturer {
    code: String,
    full_name: String,
    academic_title: Option<String>,
    email: Option<String>,
    unit_code: String,
    department: Option<String>,
    #[serde(default)]
    research_keywords: Vec<String>,
    source_kind: String,
    source_url: Option<String>,
    #[serde(default)]
    assigned_section_count: i32,
}

#[derive(Debug, Deserialize)]
struct SeedTimetableRow {
    term_code: String,
    class_code: String,
    parent_class_code: Option<String>,
    course_code: String,
    course_name: String,
    class_type: String,
    unit_code: Option<String>,
    lecturer_code: Option<String>,
    room_code: String,
    building_code: String,
    day_of_week: i16,
    shift: String,
    start_min: i16,
    end_min: i16,
    time_text: String,
    #[serde(default)]
    weeks: Vec<i16>,
    weeks_raw: Option<String>,
    sl_dk: i32,
    sl_max: i32,
    status: String,
}

#[derive(Debug, Deserialize)]
struct SeedDemoUser {
    email: String,
    full_name: String,
    student_or_staff_id: Option<String>,
    unit_code: Option<String>,
    primary_role: String,
    is_demo_account: bool,
    demo_description: Option<String>,
    linked_lecturer_code: Option<String>,
    #[serde(default)]
    role_assignments: Vec<SeedRoleAssignment>,
}

#[derive(Debug, Deserialize)]
struct SeedRoleAssignment {
    role: String,
    #[serde(default = "default_campus")]
    campus_code: String,
    building_code: Option<String>,
    school_code: Option<String>,
    lab_code: Option<String>,
    club_code: Option<String>,
    library_zone: Option<String>,
    trade_scope: Option<String>,
    #[serde(default = "default_grant_src")]
    grant_source: String,
}

fn default_campus() -> String {
    "HUST_MAIN".to_owned()
}
fn default_grant_src() -> String {
    "iga_approval".to_owned()
}

#[derive(Debug, Deserialize)]
struct SeedDemoWorkflows {
    #[serde(default)]
    tqb_group_study_bookings: Vec<SeedBooking>,
    #[serde(default)]
    club_event_requests: Vec<SeedBooking>,
    #[serde(default)]
    lecturer_makeup_requests: Vec<SeedBooking>,
    #[serde(default)]
    lab_access_roster: Vec<SeedLabRoster>,
    #[serde(default)]
    lab_exception_requests: Vec<SeedLabException>,
    #[serde(default)]
    facility_incidents: Vec<SeedIncident>,
    #[serde(default)]
    security_door_checks: Vec<SeedDoorCheck>,
}

#[derive(Debug, Deserialize)]
struct SeedBooking {
    request_code: String,
    requester_email: String,
    room_code: String,
    purpose: String,
    title: String,
    description: Option<String>,
    start_at: String,
    end_at: String,
    attendee_count: i32,
    #[serde(default)]
    member_mssvs: Vec<String>,
    club_code: Option<String>,
    unit_code: Option<String>,
    section_code: Option<String>,
    #[serde(default)]
    has_external_guests: bool,
    #[serde(default)]
    is_after_hours: bool,
    status: String,
    #[serde(default)]
    requires_endorsement: bool,
    endorsed_by_email: Option<String>,
    endorsement_note: Option<String>,
    reviewed_by_email: Option<String>,
    decision_reason: Option<String>,
    #[serde(default)]
    checked_in: bool,
}

#[derive(Debug, Deserialize)]
struct SeedLabRoster {
    lab_code: String,
    user_email: String,
    access_source: String,
    safety_briefed: bool,
    granted_by_email: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SeedLabException {
    request_code: String,
    lab_code: String,
    requester_email: String,
    sponsor_lecturer_email: Option<String>,
    justification: String,
    start_at: String,
    end_at: String,
    #[serde(default)]
    is_after_hours: bool,
    #[serde(default)]
    safety_briefed_ack: bool,
    status: String,
}

#[derive(Debug, Deserialize)]
struct SeedIncident {
    ticket_code: String,
    room_code: String,
    building_code: String,
    lab_code: Option<String>,
    reporter_email: String,
    category: String,
    severity: String,
    status: String,
    title: String,
    description: String,
    assigned_tier: String,
    assigned_trade: String,
    assigned_to_email: Option<String>,
    duplicate_count: i32,
    auto_degraded_room: bool,
    blocks_room: bool,
    reported_via_qr: bool,
}

#[derive(Debug, Deserialize)]
struct SeedDoorCheck {
    room_code: String,
    building_code: String,
    booking_request_code: Option<String>,
    guard_email: String,
    action: String,
    note: Option<String>,
}

fn parse_ts(s: &str) -> Result<OffsetDateTime> {
    OffsetDateTime::parse(s.trim(), &Rfc3339)
        .map(|dt| dt.to_offset(UtcOffset::UTC))
        .with_context(|| format!("Invalid RFC 3339 timestamp '{s}'"))
}

pub async fn run_seed(pool: &PgPool, config: &AppConfig, seed_path: &Path) -> Result<()> {
    let t0 = Instant::now();
    tracing::info!(path = %seed_path.display(), "Loading HUST seed JSON");
    let raw = tokio::fs::read_to_string(seed_path)
        .await
        .with_context(|| format!("Failed to read seed JSON at {}", seed_path.display()))?;
    let seed: SeedFile = serde_json::from_str(&raw).context("Failed to parse hust_seed.json")?;

    let vault_cipher = config.build_vault_cipher()?;
    let audit_signer = config.build_audit_signer()?;
    let hasher = BoundedArgon2Hasher::new(19_456, 2, 1, 4)?;

    // Pre-hash unique per-user Argon2id password hashes for seeded users before opening DB tx
    let demo_pw = std::env::var("OUFM_DEMO_PASSWORD")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| seed.metadata.demo_password_plaintext.clone());
    let mut user_hashes: Vec<String> = Vec::with_capacity(seed.demo_users.len());
    for _ in &seed.demo_users {
        let h = hasher
            .hash_password(&demo_pw)
            .await
            .map_err(|e| anyhow::anyhow!("Argon2id hash failed: {}", e.message()))?;
        user_hashes.push(h);
    }

    let worker_ctx = RlsContext::system_worker();
    let mut tx = begin_rls_tx(pool, &worker_ctx)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to begin seed transaction: {}", e.message()))?;

    // 1. Units
    let mut unit_ids: HashMap<String, Uuid> = HashMap::new();
    for u in &seed.units {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.units \
             (code, name_vi, name_en, kind, office_building, office_room, email, phone, website, tkb_unit_name) \
             VALUES ($1, $2, $3, $4::public.unit_kind, $5, $6, $7, $8, $9, $10) \
             ON CONFLICT (code) DO UPDATE SET \
               name_vi = EXCLUDED.name_vi, name_en = EXCLUDED.name_en, kind = EXCLUDED.kind, \
               office_building = EXCLUDED.office_building, office_room = EXCLUDED.office_room, \
               email = EXCLUDED.email, phone = EXCLUDED.phone, website = EXCLUDED.website, \
               tkb_unit_name = EXCLUDED.tkb_unit_name \
             RETURNING id",
        )
        .bind(&u.code)
        .bind(&u.name_vi)
        .bind(&u.name_en)
        .bind(&u.kind)
        .bind(&u.office_building)
        .bind(&u.office_room)
        .bind(&u.email)
        .bind(&u.phone)
        .bind(&u.website)
        .bind(&u.tkb_unit_name)
        .fetch_one(&mut *tx)
        .await
        .with_context(|| format!("Unit insert failed: {}", u.code))?;
        unit_ids.insert(u.code.clone(), id);
    }

    // 2. Majors
    for m in &seed.majors {
        let uid = *unit_ids.get(&m.unit_code).with_context(|| {
            format!("Unknown unit_code '{}' for major '{}'", m.unit_code, m.code)
        })?;
        sqlx::query(
            "INSERT INTO public.majors (code, name_vi, name_en, unit_id, degree_level, program_type) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (code) DO UPDATE SET \
               name_vi = EXCLUDED.name_vi, name_en = EXCLUDED.name_en, unit_id = EXCLUDED.unit_id, \
               degree_level = EXCLUDED.degree_level, program_type = EXCLUDED.program_type",
        )
        .bind(&m.code)
        .bind(&m.name_vi)
        .bind(&m.name_en)
        .bind(uid)
        .bind(&m.degree_level)
        .bind(&m.program_type)
        .execute(&mut *tx)
        .await?;
    }

    // 3. Buildings
    let mut building_ids: HashMap<String, Uuid> = HashMap::new();
    for b in &seed.buildings {
        let primary_uid = b
            .primary_unit_code
            .as_deref()
            .and_then(|c| unit_ids.get(c).copied());
        let normalized_tier = match b.governance_tier.trim() {
            "managed_building" => {
                if b.code.eq_ignore_ascii_case("D8") {
                    "specialized_lab_building"
                } else {
                    "governed_smart_building"
                }
            }
            "library" => "library_complex",
            "facilities_direct" => "standard_lecture_hall",
            other => other,
        };
        let has_bm = b.has_building_manager
            && !matches!(normalized_tier, "standard_lecture_hall" | "library_complex");
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.buildings \
             (code, name_vi, name_en, governance_tier, has_building_manager, primary_unit_id, \
              zone, lat, lng, floors, has_elevator, osm_way_id, description) \
             VALUES ($1, $2, $3, $4::public.building_governance_tier, $5, $6, $7, $8, $9, $10, $11, $12, $13) \
             ON CONFLICT (code) DO UPDATE SET \
               name_vi = EXCLUDED.name_vi, name_en = EXCLUDED.name_en, \
               governance_tier = EXCLUDED.governance_tier, \
               has_building_manager = EXCLUDED.has_building_manager, \
               primary_unit_id = EXCLUDED.primary_unit_id, zone = EXCLUDED.zone, \
               lat = EXCLUDED.lat, lng = EXCLUDED.lng, floors = EXCLUDED.floors, \
               has_elevator = EXCLUDED.has_elevator, osm_way_id = EXCLUDED.osm_way_id, \
               description = EXCLUDED.description \
             RETURNING id",
        )
        .bind(&b.code)
        .bind(&b.name_vi)
        .bind(&b.name_en)
        .bind(normalized_tier)
        .bind(has_bm)
        .bind(primary_uid)
        .bind(&b.zone)
        .bind(b.lat)
        .bind(b.lng)
        .bind(b.floors)
        .bind(b.has_elevator)
        .bind(b.osm_way_id)
        .bind(&b.description)
        .fetch_one(&mut *tx)
        .await
        .with_context(|| format!("Building insert failed: {}", b.code))?;
        building_ids.insert(b.code.clone(), id);
    }

    // 4. Walking times
    for w in &seed.walking_times {
        if let (Some(&fid), Some(&tid)) = (
            building_ids.get(&w.from_building_code),
            building_ids.get(&w.to_building_code),
        ) {
            sqlx::query(
                "INSERT INTO public.building_walk_times \
                 (from_building_id, to_building_id, distance_meters, walk_minutes) \
                 VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (from_building_id, to_building_id) DO UPDATE SET \
                   distance_meters = EXCLUDED.distance_meters, walk_minutes = EXCLUDED.walk_minutes",
            )
            .bind(fid)
            .bind(tid)
            .bind(w.distance_meters)
            .bind(w.walk_minutes)
            .execute(&mut *tx)
            .await?;
        }
    }

    // 5. Rooms
    let mut room_ids: HashMap<String, Uuid> = HashMap::new();
    for r in &seed.rooms {
        let bid = *building_ids.get(&r.building_code).with_context(|| {
            format!(
                "Unknown building_code '{}' for room '{}'",
                r.building_code, r.code
            )
        })?;
        let uid = r
            .unit_code
            .as_deref()
            .and_then(|c| unit_ids.get(c).copied());
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.rooms \
             (code, name, building_id, unit_id, floor, wing, kind, capacity, effective_capacity, \
              min_group_size, equipment, status, is_bookable) \
             VALUES ($1, $2, $3, $4, $5, $6, $7::public.room_kind, $8, $9, $10, $11, $12::public.room_status, $13) \
             ON CONFLICT (code) DO UPDATE SET \
               name = EXCLUDED.name, building_id = EXCLUDED.building_id, unit_id = EXCLUDED.unit_id, \
               floor = EXCLUDED.floor, wing = EXCLUDED.wing, kind = EXCLUDED.kind, \
               capacity = EXCLUDED.capacity, effective_capacity = EXCLUDED.effective_capacity, \
               min_group_size = EXCLUDED.min_group_size, equipment = EXCLUDED.equipment, \
               is_bookable = EXCLUDED.is_bookable \
             RETURNING id",
        )
        .bind(&r.code)
        .bind(&r.name)
        .bind(bid)
        .bind(uid)
        .bind(r.floor)
        .bind(&r.wing)
        .bind(&r.kind)
        .bind(r.capacity.max(1))
        .bind(r.effective_capacity.max(0))
        .bind(r.min_group_size.max(1))
        .bind(&r.equipment)
        .bind(&r.status)
        .bind(if r.kind == "lab" { false } else { r.is_bookable })
        .fetch_one(&mut *tx)
        .await
        .with_context(|| format!("Room insert failed: {}", r.code))?;
        room_ids.insert(r.code.clone(), id);
    }

    // 6. Labs
    let mut lab_ids: HashMap<String, Uuid> = HashMap::new();
    for l in &seed.labs {
        let rid = *room_ids
            .get(&l.room_code)
            .with_context(|| format!("Unknown room_code '{}' for lab '{}'", l.room_code, l.code))?;
        let uid = *unit_ids
            .get(&l.unit_code)
            .with_context(|| format!("Unknown unit_code '{}' for lab '{}'", l.unit_code, l.code))?;
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.labs \
             (code, name_vi, name_en, room_id, unit_id, security_level, smart_lock_provider, \
              lock_device_ref, requires_safety_briefing, workstation_count, working_workstations, \
              equipment_summary) \
             VALUES ($1, $2, $3, $4, $5, $6::public.lab_security_level, $7::public.smart_lock_provider, \
                     $8, $9, $10, $11, $12) \
             ON CONFLICT (code) DO UPDATE SET \
               name_vi = EXCLUDED.name_vi, name_en = EXCLUDED.name_en, \
               security_level = EXCLUDED.security_level, \
               smart_lock_provider = EXCLUDED.smart_lock_provider, \
               lock_device_ref = EXCLUDED.lock_device_ref, \
               requires_safety_briefing = EXCLUDED.requires_safety_briefing, \
               workstation_count = EXCLUDED.workstation_count, \
               working_workstations = EXCLUDED.working_workstations, \
               equipment_summary = EXCLUDED.equipment_summary \
             RETURNING id",
        )
        .bind(&l.code)
        .bind(&l.name_vi)
        .bind(&l.name_en)
        .bind(rid)
        .bind(uid)
        .bind(&l.security_level)
        .bind(&l.smart_lock_provider)
        .bind(&l.lock_device_ref)
        .bind(false)
        .bind(l.workstation_count.max(0))
        .bind(l.working_workstations.max(0))
        .bind(&l.equipment_summary)
        .fetch_one(&mut *tx)
        .await
        .with_context(|| format!("Lab insert failed: {}", l.code))?;
        lab_ids.insert(l.code.clone(), id);
    }

    // 7. Student Clubs
    let mut club_ids: HashMap<String, Uuid> = HashMap::new();
    for c in &seed.clubs {
        let uid = c
            .unit_code
            .as_deref()
            .and_then(|uc| unit_ids.get(uc).copied());
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.student_clubs \
             (code, name_vi, name_en, category, parent_union, unit_id, is_university_level, is_active, standing_score) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             ON CONFLICT (code) DO UPDATE SET \
               name_vi = EXCLUDED.name_vi, name_en = EXCLUDED.name_en, category = EXCLUDED.category, \
               parent_union = EXCLUDED.parent_union, unit_id = EXCLUDED.unit_id, \
               is_university_level = EXCLUDED.is_university_level, is_active = EXCLUDED.is_active, \
               standing_score = EXCLUDED.standing_score \
             RETURNING id",
        )
        .bind(&c.code)
        .bind(&c.name_vi)
        .bind(&c.name_en)
        .bind(&c.category)
        .bind(&c.parent_union)
        .bind(uid)
        .bind(c.is_university_level)
        .bind(c.is_active)
        .bind(c.standing_score)
        .fetch_one(&mut *tx)
        .await?;
        club_ids.insert(c.code.clone(), id);
    }

    // 8. Lecturers (1,400+ rows)
    let mut lecturer_ids: HashMap<String, Uuid> = HashMap::with_capacity(seed.lecturers.len());
    for l in &seed.lecturers {
        let uid = *unit_ids.get(&l.unit_code).with_context(|| {
            format!(
                "Unknown unit_code '{}' for lecturer '{}'",
                l.unit_code, l.code
            )
        })?;
        let clean_name = l.full_name.trim();
        let name_val = if clean_name.is_empty() {
            l.code.as_str()
        } else {
            clean_name
        };
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.lecturers \
             (code, full_name, academic_title, email, unit_id, department, research_keywords, \
              source_kind, source_url, assigned_section_count) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
             ON CONFLICT (code) DO UPDATE SET \
               full_name = EXCLUDED.full_name, academic_title = EXCLUDED.academic_title, \
               email = EXCLUDED.email, unit_id = EXCLUDED.unit_id, department = EXCLUDED.department, \
               research_keywords = EXCLUDED.research_keywords, source_kind = EXCLUDED.source_kind, \
               source_url = EXCLUDED.source_url, assigned_section_count = EXCLUDED.assigned_section_count \
             RETURNING id",
        )
        .bind(&l.code)
        .bind(name_val)
        .bind(&l.academic_title)
        .bind(&l.email)
        .bind(uid)
        .bind(&l.department)
        .bind(&l.research_keywords)
        .bind(&l.source_kind)
        .bind(&l.source_url)
        .bind(l.assigned_section_count.max(0))
        .fetch_one(&mut *tx)
        .await?;
        lecturer_ids.insert(l.code.clone(), id);
    }

    // 9. Demo Users & Scoped Role Assignments
    let mut user_ids: HashMap<String, Uuid> = HashMap::new();
    for (u, pw_hash) in seed.demo_users.iter().zip(user_hashes.iter()) {
        let email_norm = u.email.trim().to_ascii_lowercase();
        let uid = u
            .unit_code
            .as_deref()
            .and_then(|c| unit_ids.get(c).copied());
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.users \
             (email, full_name, student_or_staff_id, password_hash, unit_id, primary_role, \
              is_demo_account, demo_description, is_active) \
             VALUES ($1, $2, $3, $4, $5, $6::public.hust_role, $7, $8, TRUE) \
             ON CONFLICT (email) DO UPDATE SET \
               full_name = EXCLUDED.full_name, \
               student_or_staff_id = EXCLUDED.student_or_staff_id, \
               password_hash = EXCLUDED.password_hash, \
               unit_id = EXCLUDED.unit_id, primary_role = EXCLUDED.primary_role, \
               is_demo_account = EXCLUDED.is_demo_account, \
               demo_description = EXCLUDED.demo_description \
             RETURNING id",
        )
        .bind(&email_norm)
        .bind(&u.full_name)
        .bind(&u.student_or_staff_id)
        .bind(pw_hash)
        .bind(uid)
        .bind(&u.primary_role)
        .bind(u.is_demo_account)
        .bind(&u.demo_description)
        .fetch_one(&mut *tx)
        .await
        .with_context(|| format!("Demo user insert failed: {email_norm}"))?;
        user_ids.insert(email_norm.clone(), id);

        if let Some(ref lcode) = u.linked_lecturer_code
            && let Some(&lid) = lecturer_ids.get(lcode)
        {
            sqlx::query("UPDATE public.lecturers SET user_id = $1 WHERE id = $2")
                .bind(id)
                .bind(lid)
                .execute(&mut *tx)
                .await?;
        }

        for ra in &u.role_assignments {
            let b_id = ra
                .building_code
                .as_deref()
                .and_then(|c| building_ids.get(c).copied());
            let s_id = ra
                .school_code
                .as_deref()
                .and_then(|c| unit_ids.get(c).copied());
            let l_id = ra.lab_code.as_deref().and_then(|c| lab_ids.get(c).copied());
            let c_id = ra
                .club_code
                .as_deref()
                .and_then(|c| club_ids.get(c).copied());

            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS ( \
                   SELECT 1 FROM public.user_role_assignments \
                   WHERE user_id = $1 AND role = $2::public.hust_role \
                     AND building_id IS NOT DISTINCT FROM $3 \
                     AND school_id IS NOT DISTINCT FROM $4 \
                     AND lab_id IS NOT DISTINCT FROM $5 \
                     AND club_id IS NOT DISTINCT FROM $6 \
                     AND library_zone IS NOT DISTINCT FROM $7::public.library_zone \
                     AND trade_scope IS NOT DISTINCT FROM $8::public.maintenance_trade \
                     AND revoked_at IS NULL \
                 )",
            )
            .bind(id)
            .bind(&ra.role)
            .bind(b_id)
            .bind(s_id)
            .bind(l_id)
            .bind(c_id)
            .bind(ra.library_zone.as_deref())
            .bind(ra.trade_scope.as_deref())
            .fetch_one(&mut *tx)
            .await?;

            if !exists {
                sqlx::query(
                    "INSERT INTO public.user_role_assignments \
                     (user_id, role, campus_code, building_id, school_id, lab_id, club_id, \
                      library_zone, trade_scope, grant_source) \
                     VALUES ($1, $2::public.hust_role, $3, $4, $5, $6, $7, \
                             $8::public.library_zone, $9::public.maintenance_trade, $10)",
                )
                .bind(id)
                .bind(&ra.role)
                .bind(&ra.campus_code)
                .bind(b_id)
                .bind(s_id)
                .bind(l_id)
                .bind(c_id)
                .bind(ra.library_zone.as_deref())
                .bind(ra.trade_scope.as_deref())
                .bind(&ra.grant_source)
                .execute(&mut *tx)
                .await
                .with_context(|| {
                    format!(
                        "Role assignment failed for {email_norm} role={} building={:?}",
                        ra.role, ra.building_code
                    )
                })?;
            }
        }
    }

    // 10. Encrypted Lab Door Credentials (2-Layer AES-256-GCM via LabVaultCipher!)
    let default_creator_id = user_ids
        .get("truonglab@oufm.demo")
        .or_else(|| user_ids.values().next())
        .copied()
        .context("No seeded users available for lab credential creator")?;
    let now = OffsetDateTime::now_utc();
    let cred_valid_until = now + Duration::days(90);
    let mut encrypted_labs_seeded = 0_usize;

    for l in &seed.labs {
        let lab_id = lab_ids[&l.code];
        let has_cred: bool = sqlx::query_scalar(
            "SELECT EXISTS ( \
               SELECT 1 FROM public.lab_door_credentials \
               WHERE lab_id = $1 AND is_active = TRUE AND credential_kind = 'primary' \
             )",
        )
        .bind(lab_id)
        .fetch_one(&mut *tx)
        .await?;

        if !has_cred {
            let cred_id = Uuid::new_v4();
            let env = vault_cipher
                .encrypt_pin(lab_id, cred_id, &l.initial_demo_pin)
                .with_context(|| format!("AES-256-GCM encryption failed for lab {}", l.code))?;
            let dedup = compute_pin_dedup_hmac(&config.pin_dedup_key, lab_id, &l.initial_demo_pin)?;
            let hw_status = if l.smart_lock_provider == "manual_keypad" {
                "manual_pending_entry"
            } else {
                "synced"
            };

            sqlx::query(
                "INSERT INTO public.lab_door_credentials \
                 (id, lab_id, credential_kind, encrypted_dek, dek_nonce, encrypted_pin, pin_nonce, \
                  kek_id, pin_dedup_hmac, valid_from, valid_until, is_active, rotation_reason, \
                  smart_lock_provider, hardware_sync_status, created_by) \
                 VALUES ($1, $2, 'primary', $3, $4, $5, $6, $7, $8, $9, $10, TRUE, \
                         'initial_seed_aes256gcm', $11::public.smart_lock_provider, $12, $13)",
            )
            .bind(cred_id)
            .bind(lab_id)
            .bind(&env.encrypted_dek)
            .bind(env.dek_nonce.as_slice())
            .bind(&env.encrypted_pin)
            .bind(env.pin_nonce.as_slice())
            .bind(&env.kek_id)
            .bind(dedup.as_slice())
            .bind(now)
            .bind(cred_valid_until)
            .bind(&l.smart_lock_provider)
            .bind(hw_status)
            .bind(default_creator_id)
            .execute(&mut *tx)
            .await?;
            encrypted_labs_seeded += 1;
        }
    }

    // 11. Bulk UNNEST insert of all 14,106 timetable schedules (< 1s)
    let existing_timetable: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM public.tkb_schedules")
            .fetch_one(&mut *tx)
            .await?;
    let mut timetable_inserted = 0_usize;

    if existing_timetable == 0 {
        for chunk in seed.tkb_schedules.chunks(1000) {
            let n = chunk.len();
            let mut term_codes = Vec::with_capacity(n);
            let mut class_codes = Vec::with_capacity(n);
            let mut parent_codes: Vec<Option<String>> = Vec::with_capacity(n);
            let mut course_codes = Vec::with_capacity(n);
            let mut course_names = Vec::with_capacity(n);
            let mut class_types = Vec::with_capacity(n);
            let mut unit_id_col: Vec<Option<Uuid>> = Vec::with_capacity(n);
            let mut unit_code_col: Vec<Option<String>> = Vec::with_capacity(n);
            let mut lec_id_col: Vec<Option<Uuid>> = Vec::with_capacity(n);
            let mut lec_code_col: Vec<Option<String>> = Vec::with_capacity(n);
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

            for t in chunk {
                term_codes.push(t.term_code.as_str());
                class_codes.push(t.class_code.as_str());
                parent_codes.push(t.parent_class_code.clone());
                course_codes.push(t.course_code.as_str());
                course_names.push(t.course_name.as_str());
                class_types.push(t.class_type.as_str());
                unit_id_col.push(
                    t.unit_code
                        .as_deref()
                        .and_then(|c| unit_ids.get(c).copied()),
                );
                unit_code_col.push(t.unit_code.clone());
                lec_id_col.push(
                    t.lecturer_code
                        .as_deref()
                        .and_then(|c| lecturer_ids.get(c).copied()),
                );
                lec_code_col.push(t.lecturer_code.clone());
                room_id_col.push(room_ids.get(&t.room_code).copied());
                room_code_col.push(t.room_code.as_str());
                bld_id_col.push(building_ids.get(&t.building_code).copied());
                bld_code_col.push(t.building_code.as_str());
                dow_col.push(t.day_of_week.clamp(2, 8));
                shift_col.push(t.shift.as_str());
                let sm = t.start_min.clamp(0, 1438);
                let em = t.end_min.clamp(sm + 1, 1440);
                start_col.push(sm);
                end_col.push(em);
                time_text_col.push(t.time_text.as_str());
                let csv = t
                    .weeks
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                weeks_csv_col.push(csv);
                weeks_raw_col.push(t.weeks_raw.clone());
                sl_dk_col.push(t.sl_dk.max(0));
                sl_max_col.push(t.sl_max.max(0));
                status_col.push(t.status.as_str());
            }

            sqlx::query(
                "INSERT INTO public.tkb_schedules \
                 (term_code, class_code, parent_class_code, course_code, course_name, class_type, \
                  unit_id, unit_code, lecturer_id, lecturer_code, room_id, room_code, \
                  building_id, building_code, day_of_week, shift, start_min, end_min, time_text, \
                  weeks, weeks_raw, sl_dk, sl_max, status) \
                 SELECT u.term_code, u.class_code, u.parent_class_code, u.course_code, u.course_name, u.class_type, \
                        u.unit_id, u.unit_code, u.lecturer_id, u.lecturer_code, u.room_id, u.room_code, \
                        u.building_id, u.building_code, u.day_of_week, u.shift, u.start_min, u.end_min, u.time_text, \
                        CASE WHEN u.weeks_csv = '' THEN '{}'::smallint[] ELSE string_to_array(u.weeks_csv, ',')::smallint[] END, \
                        u.weeks_raw, u.sl_dk, u.sl_max, u.status \
                 FROM UNNEST( \
                   $1::text[], $2::text[], $3::text[], $4::text[], $5::text[], $6::text[], \
                   $7::uuid[], $8::text[], $9::uuid[], $10::text[], $11::uuid[], $12::text[], \
                   $13::uuid[], $14::text[], $15::smallint[], $16::text[], $17::smallint[], $18::smallint[], $19::text[], \
                   $20::text[], $21::text[], $22::int[], $23::int[], $24::text[] \
                 ) AS u( \
                   term_code, class_code, parent_class_code, course_code, course_name, class_type, \
                   unit_id, unit_code, lecturer_id, lecturer_code, room_id, room_code, \
                   building_id, building_code, day_of_week, shift, start_min, end_min, time_text, \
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
            .bind(&lec_id_col)
            .bind(&lec_code_col)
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

            timetable_inserted += n;
        }
    }

    // Keep singleton system_active_term synchronized with seeded timetable
    let seeded_term = seed
        .tkb_schedules
        .first()
        .map(|t| t.term_code.as_str())
        .unwrap_or("20261");
    let total_timetable_count =
        i32::try_from(timetable_inserted.max(existing_timetable as usize)).unwrap_or(0);
    sqlx::query(
        "INSERT INTO public.system_active_term (id, term_code, source_filename, row_count, updated_at) \
         VALUES (TRUE, $1, 'TKB20261-FULL.xlsx', $2, now()) \
         ON CONFLICT (id) DO UPDATE SET \
           term_code = EXCLUDED.term_code, \
           row_count = EXCLUDED.row_count, \
           updated_at = now()",
    )
    .bind(seeded_term)
    .bind(total_timetable_count)
    .execute(&mut *tx)
    .await?;

    // 12. Demo Workflows: Bookings + Committed Allocations
    let mut booking_alloc_by_code: HashMap<String, Uuid> = HashMap::new();
    let all_bookings = seed
        .demo_workflows
        .tqb_group_study_bookings
        .iter()
        .chain(seed.demo_workflows.club_event_requests.iter())
        .chain(seed.demo_workflows.lecturer_makeup_requests.iter());

    for b in all_bookings {
        let req_uid = match user_ids.get(&b.requester_email.to_ascii_lowercase()) {
            Some(&id) => id,
            None => continue,
        };
        let rid = match room_ids.get(&b.room_code) {
            Some(&id) => id,
            None => continue,
        };
        let start_at = parse_ts(&b.start_at)?;
        let end_at = parse_ts(&b.end_at)?;
        let club_id = b
            .club_code
            .as_deref()
            .and_then(|c| club_ids.get(c).copied());
        let unit_id = b
            .unit_code
            .as_deref()
            .and_then(|c| unit_ids.get(c).copied());
        let endorsed_by = b
            .endorsed_by_email
            .as_deref()
            .and_then(|e| user_ids.get(&e.to_ascii_lowercase()).copied());
        let endorsed_at = endorsed_by.map(|_| now - Duration::hours(4));
        let reviewed_by = b
            .reviewed_by_email
            .as_deref()
            .and_then(|e| user_ids.get(&e.to_ascii_lowercase()).copied());
        let reviewed_at = reviewed_by.map(|_| now - Duration::hours(2));
        let checked_in_at = if b.checked_in {
            Some(now - Duration::minutes(10))
        } else {
            None
        };
        let qr = format!("seed-qr-{}", b.request_code.to_ascii_lowercase());

        let br_id: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO public.booking_requests \
             (request_code, requester_id, room_id, purpose, title, description, time_range, \
              attendee_count, member_mssvs, club_id, section_code, unit_id, has_external_guests, \
              is_after_hours, status, requires_endorsement, endorsed_by, endorsed_at, endorsement_note, \
              reviewed_by, reviewed_at, decision_reason, checked_in_at, checkin_qr_token) \
             VALUES ($1, $2, $3, $4::public.booking_purpose, $5, $6, tstzrange($7, $8, '[)'), \
                     $9, $10, $11, $12, $13, $14, $15, $16::public.booking_status, $17, $18, $19, $20, \
                     $21, $22, $23, $24, $25) \
             ON CONFLICT (request_code) DO NOTHING \
             RETURNING id",
        )
        .bind(&b.request_code)
        .bind(req_uid)
        .bind(rid)
        .bind(&b.purpose)
        .bind(&b.title)
        .bind(&b.description)
        .bind(start_at)
        .bind(end_at)
        .bind(b.attendee_count.max(1))
        .bind(&b.member_mssvs)
        .bind(club_id)
        .bind(&b.section_code)
        .bind(unit_id)
        .bind(b.has_external_guests)
        .bind(b.is_after_hours)
        .bind(&b.status)
        .bind(b.requires_endorsement)
        .bind(endorsed_by)
        .bind(endorsed_at)
        .bind(&b.endorsement_note)
        .bind(reviewed_by)
        .bind(reviewed_at)
        .bind(&b.decision_reason)
        .bind(checked_in_at)
        .bind(&qr)
        .fetch_optional(&mut *tx)
        .await?;

        let booking_id = match br_id {
            Some(id) => id,
            None => {
                sqlx::query_scalar("SELECT id FROM public.booking_requests WHERE request_code = $1")
                    .bind(&b.request_code)
                    .fetch_one(&mut *tx)
                    .await?
            }
        };

        if matches!(b.status.as_str(), "approved" | "checked_in") {
            let alloc_status = if b.checked_in || b.status == "checked_in" {
                "checked_in"
            } else {
                "active"
            };
            let alloc_id: Option<Uuid> = sqlx::query_scalar(
                "INSERT INTO public.room_allocations \
                 (room_id, booking_request_id, owner_id, purpose, title, time_range, status, checked_in_at) \
                 VALUES ($1, $2, $3, $4::public.booking_purpose, $5, tstzrange($6, $7, '[)'), \
                         $8::public.allocation_status, $9) \
                 ON CONFLICT (booking_request_id) DO NOTHING \
                 RETURNING id",
            )
            .bind(rid)
            .bind(booking_id)
            .bind(req_uid)
            .bind(&b.purpose)
            .bind(&b.title)
            .bind(start_at)
            .bind(end_at)
            .bind(alloc_status)
            .bind(checked_in_at)
            .fetch_optional(&mut *tx)
            .await?;

            if let Some(aid) = alloc_id {
                booking_alloc_by_code.insert(b.request_code.clone(), aid);
            } else if let Some(aid) = sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM public.room_allocations WHERE booking_request_id = $1",
            )
            .bind(booking_id)
            .fetch_optional(&mut *tx)
            .await?
            {
                booking_alloc_by_code.insert(b.request_code.clone(), aid);
            }
        }
    }

    // 13. Demo Lab Access Roster
    for lr in &seed.demo_workflows.lab_access_roster {
        if let (Some(&lid), Some(&uid)) = (
            lab_ids.get(&lr.lab_code),
            user_ids.get(&lr.user_email.to_ascii_lowercase()),
        ) {
            let granted_by = lr
                .granted_by_email
                .as_deref()
                .and_then(|e| user_ids.get(&e.to_ascii_lowercase()).copied());
            let briefed_at = if lr.safety_briefed {
                Some(now - Duration::days(3))
            } else {
                None
            };
            sqlx::query(
                "INSERT INTO public.lab_access_roster \
                 (lab_id, user_id, access_source, safety_briefed, safety_briefed_at, \
                  valid_from, valid_until, granted_by) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
                 ON CONFLICT DO NOTHING",
            )
            .bind(lid)
            .bind(uid)
            .bind(&lr.access_source)
            .bind(lr.safety_briefed)
            .bind(briefed_at)
            .bind(now - Duration::days(7))
            .bind(now + Duration::days(120))
            .bind(granted_by)
            .execute(&mut *tx)
            .await?;
        }
    }

    // 14. Demo Lab Exception Requests
    for le in &seed.demo_workflows.lab_exception_requests {
        if let (Some(&lid), Some(&uid)) = (
            lab_ids.get(&le.lab_code),
            user_ids.get(&le.requester_email.to_ascii_lowercase()),
        ) {
            let sponsor_id = le
                .sponsor_lecturer_email
                .as_deref()
                .and_then(|e| user_ids.get(&e.to_ascii_lowercase()).copied());
            let s = parse_ts(&le.start_at)?;
            let e = parse_ts(&le.end_at)?;
            sqlx::query(
                "INSERT INTO public.lab_exception_requests \
                 (request_code, lab_id, requester_id, sponsor_lecturer_id, justification, \
                  time_range, is_after_hours, safety_briefed_ack, status) \
                 VALUES ($1, $2, $3, $4, $5, tstzrange($6, $7, '[)'), $8, $9, $10::public.lab_exception_status) \
                 ON CONFLICT (request_code) DO NOTHING",
            )
            .bind(&le.request_code)
            .bind(lid)
            .bind(uid)
            .bind(sponsor_id)
            .bind(&le.justification)
            .bind(s)
            .bind(e)
            .bind(le.is_after_hours)
            .bind(le.safety_briefed_ack)
            .bind(&le.status)
            .execute(&mut *tx)
            .await?;
        }
    }

    // 15. Demo Facility Incidents across all 4 tiers
    for inc in &seed.demo_workflows.facility_incidents {
        if let (Some(&rid), Some(&bid), Some(&rep_id)) = (
            room_ids.get(&inc.room_code),
            building_ids.get(&inc.building_code),
            user_ids.get(&inc.reporter_email.to_ascii_lowercase()),
        ) {
            let lid = inc
                .lab_code
                .as_deref()
                .and_then(|c| lab_ids.get(c).copied());
            let assigned_to = inc
                .assigned_to_email
                .as_deref()
                .and_then(|e| user_ids.get(&e.to_ascii_lowercase()).copied());
            let sla_mins = match inc.severity.as_str() {
                "critical" => 60,
                "high" => 240,
                "medium" => 1440,
                _ => 4320,
            };
            let sla_due = now + Duration::minutes(sla_mins);
            let resolved_at = if matches!(inc.status.as_str(), "resolved" | "closed") {
                Some(now - Duration::hours(1))
            } else {
                None
            };

            let inserted: Option<Uuid> = sqlx::query_scalar(
                "INSERT INTO public.facility_incidents \
                 (ticket_code, room_id, building_id, lab_id, reporter_id, category, severity, status, \
                  title, description, assigned_tier, assigned_trade, assigned_to, duplicate_count, \
                  sla_due_at, auto_degraded_room, blocks_room, reported_via_qr, resolved_at) \
                 VALUES ($1, $2, $3, $4, $5, $6::public.incident_category, $7::public.incident_severity, \
                         $8::public.incident_status, $9, $10, $11::public.incident_handler_tier, \
                         $12::public.maintenance_trade, $13, $14, $15, $16, $17, $18, $19) \
                 ON CONFLICT (ticket_code) DO NOTHING \
                 RETURNING id",
            )
            .bind(&inc.ticket_code)
            .bind(rid)
            .bind(bid)
            .bind(lid)
            .bind(rep_id)
            .bind(&inc.category)
            .bind(&inc.severity)
            .bind(&inc.status)
            .bind(&inc.title)
            .bind(&inc.description)
            .bind(&inc.assigned_tier)
            .bind(&inc.assigned_trade)
            .bind(assigned_to)
            .bind(inc.duplicate_count.max(1))
            .bind(sla_due)
            .bind(inc.auto_degraded_room)
            .bind(inc.blocks_room)
            .bind(inc.reported_via_qr)
            .bind(resolved_at)
            .fetch_optional(&mut *tx)
            .await?;

            if inserted.is_some() && !matches!(inc.status.as_str(), "resolved" | "closed") {
                if inc.blocks_room {
                    sqlx::query("UPDATE public.rooms SET status = 'maintenance' WHERE id = $1")
                        .bind(rid)
                        .execute(&mut *tx)
                        .await?;
                } else if inc.auto_degraded_room {
                    sqlx::query(
                        "UPDATE public.rooms SET status = 'degraded' WHERE id = $1 AND status = 'available'",
                    )
                    .bind(rid)
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
    }

    // 16. Demo Security Door Checks
    let existing_checks: i64 =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM public.security_door_checks")
            .fetch_one(&mut *tx)
            .await?;
    if existing_checks == 0 {
        for sc in &seed.demo_workflows.security_door_checks {
            if let (Some(&rid), Some(&bid), Some(&gid)) = (
                room_ids.get(&sc.room_code),
                building_ids.get(&sc.building_code),
                user_ids.get(&sc.guard_email.to_ascii_lowercase()),
            ) {
                let alloc_id = sc
                    .booking_request_code
                    .as_deref()
                    .and_then(|c| booking_alloc_by_code.get(c).copied());
                sqlx::query(
                    "INSERT INTO public.security_door_checks \
                     (room_id, building_id, allocation_id, guard_id, action, note) \
                     VALUES ($1, $2, $3, $4, $5, $6)",
                )
                .bind(rid)
                .bind(bid)
                .bind(alloc_id)
                .bind(gid)
                .bind(&sc.action)
                .bind(&sc.note)
                .execute(&mut *tx)
                .await?;
            }
        }
    }

    // 17. Initial HMAC-SHA256 Genesis Audit Entry
    let existing_audit: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM public.audit_log")
        .fetch_one(&mut *tx)
        .await?;
    if existing_audit == 0 {
        append_audit_in_tx(
            &mut tx,
            &audit_signer,
            &worker_ctx,
            None,
            "system_worker",
            "system.seed_initialized",
            "campus",
            None,
            AuditOutcome::Success,
            None,
            json!({
                "units": unit_ids.len(),
                "buildings": building_ids.len(),
                "rooms": room_ids.len(),
                "labs_encrypted": encrypted_labs_seeded,
                "tkb_schedules": timetable_inserted.max(existing_timetable as usize),
                "demo_users": user_ids.len()
            }),
        )
        .await
        .map_err(|e| anyhow::anyhow!("Genesis audit log failed: {}", e.message()))?;
    }

    tx.commit().await?;

    let elapsed_ms = t0.elapsed().as_millis();
    tracing::info!(
        elapsed_ms = %elapsed_ms,
        units = unit_ids.len(),
        majors = seed.majors.len(),
        buildings = building_ids.len(),
        rooms = room_ids.len(),
        labs = lab_ids.len(),
        encrypted_labs_seeded,
        clubs = club_ids.len(),
        lecturers = lecturer_ids.len(),
        timetable_inserted,
        seeded_users = user_ids.len(),
        "OUFM PostgreSQL seed completed cleanly"
    );

    println!(
        "OUFM_SEED_OK elapsed_ms={} units={} majors={} buildings={} rooms={} labs={} encrypted_labs={} clubs={} lecturers={} timetable_inserted={} seeded_users={}",
        elapsed_ms,
        unit_ids.len(),
        seed.majors.len(),
        building_ids.len(),
        room_ids.len(),
        lab_ids.len(),
        encrypted_labs_seeded,
        club_ids.len(),
        lecturer_ids.len(),
        timetable_inserted,
        user_ids.len(),
    );
    Ok(())
}
