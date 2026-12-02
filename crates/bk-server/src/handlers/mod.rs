pub mod admin;
pub mod auth;
pub mod bookings;
pub mod campus;
pub mod incidents;
pub mod labs;
pub mod rooms;
pub mod sse;
pub mod timetable;

use bk_domain::policy::{
    ActorContext, BookingPurpose, BuildingGovernanceTier, HustRole, IncidentCategory,
    IncidentHandlerTier, IncidentSeverity, IncidentStatus, LibraryZone, MaintenanceTrade, RoomKind,
    RoomStatus,
};
use bk_domain::recommender::WeightPreset;
use bk_domain::time_slots::weekday_to_hust_dow;
use serde::Serialize;
use time::format_description::well_known::Rfc3339;
use time::{Date, Duration, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use crate::error::ApiError;

/// Fixed Vietnam ICT offset (`Asia/Ho_Chi_Minh`, UTC+07:00, no DST).
pub const ICT_OFFSET: UtcOffset = match UtcOffset::from_hms(7, 0, 0) {
    Ok(o) => o,
    Err(_) => UtcOffset::UTC,
};

/// Term 2026.1 Week 1 Monday (`2026-08-24`), so `2026-09-21` = Week 5, `2026-12-02` = Week 15.
fn term_20261_week1_monday() -> Date {
    Date::from_calendar_date(2026, Month::August, 24).unwrap_or(Date::MIN)
}

#[must_use]
pub fn format_rfc3339(dt: OffsetDateTime) -> String {
    dt.to_offset(UtcOffset::UTC)
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned())
}

pub fn parse_rfc3339(raw: &str) -> Result<OffsetDateTime, ApiError> {
    OffsetDateTime::parse(raw.trim(), &Rfc3339)
        .map(|dt| dt.to_offset(UtcOffset::UTC))
        .map_err(|_| {
            ApiError::bad_request(
                "validation_failed",
                format!("Định dạng thời gian RFC 3339 không hợp lệ: '{raw}'"),
            )
        })
}

#[must_use]
pub fn parse_iso_date(raw: &str) -> Option<Date> {
    let parts: Vec<&str> = raw.trim().split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let year: i32 = parts[0].parse().ok()?;
    let month_u8: u8 = parts[1].parse().ok()?;
    let day: u8 = parts[2].parse().ok()?;
    let month = Month::try_from(month_u8).ok()?;
    Date::from_calendar_date(year, month, day).ok()
}

#[must_use]
pub fn format_iso_date(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

#[must_use]
pub fn today_ict() -> Date {
    OffsetDateTime::now_utc().to_offset(ICT_OFFSET).date()
}

#[must_use]
pub fn compute_week_for_date(date: Date) -> i16 {
    let days = (date - term_20261_week1_monday()).whole_days();
    if days < 0 {
        return 5;
    }
    let w = (days / 7) + 1;
    if (2..=18).contains(&w) {
        w as i16
    } else {
        // Outside teaching weeks, map to an active term 2026.1 week so live view stays representative
        5
    }
}

/// Converts `(date_ict, minute_of_day)` to UTC `OffsetDateTime`.
pub fn ict_date_min_to_utc(date: Date, minute_of_day: i16) -> Result<OffsetDateTime, ApiError> {
    if !(0..=1440).contains(&minute_of_day) {
        return Err(ApiError::bad_request(
            "invalid_time_range",
            "Giá trị phút trong ngày phải nằm trong 0..=1440",
        ));
    }
    let (target_date, rem_min) = if minute_of_day == 1440 {
        (date.next_day().unwrap_or(date), 0_i16)
    } else {
        (date, minute_of_day)
    };
    let h = u8::try_from(rem_min / 60).unwrap_or(0);
    let m = u8::try_from(rem_min % 60).unwrap_or(0);
    let t = Time::from_hms(h, m, 0)
        .map_err(|_| ApiError::bad_request("invalid_time_range", "Giờ không hợp lệ"))?;
    let pdt = PrimitiveDateTime::new(target_date, t);
    Ok(pdt.assume_offset(ICT_OFFSET).to_offset(UtcOffset::UTC))
}

/// Extracts `(start_min, end_min)` clipped to ICT `date` from a UTC `[start_at, end_at)` interval.
#[must_use]
pub fn clip_utc_range_to_ict_day(
    date: Date,
    start_at: OffsetDateTime,
    end_at: OffsetDateTime,
) -> Option<(i16, i16)> {
    let day_start = ict_date_min_to_utc(date, 0).ok()?;
    let day_end = day_start + Duration::hours(24);
    let s = start_at.max(day_start);
    let e = end_at.min(day_end);
    if e <= s {
        return None;
    }
    let s_min = ((s - day_start).whole_minutes()).clamp(0, 1439) as i16;
    let e_min = ((e - day_start).whole_minutes()).clamp(1, 1440) as i16;
    if e_min > s_min {
        Some((s_min, e_min))
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ResolvedTimeWindow {
    pub date: Date,
    pub week: i16,
    pub day_of_week: i16,
    pub start_min: i16,
    pub end_min: i16,
}

pub fn resolve_query_window(
    date_param: Option<&str>,
    week_param: Option<i16>,
    dow_param: Option<i16>,
    start_min_param: Option<i16>,
    end_min_param: Option<i16>,
) -> Result<ResolvedTimeWindow, ApiError> {
    let date = match date_param {
        Some(raw) if !raw.trim().is_empty() => parse_iso_date(raw).ok_or_else(|| {
            ApiError::bad_request(
                "validation_failed",
                format!("Ngày không hợp lệ (định dạng YYYY-MM-DD): '{raw}'"),
            )
        })?,
        _ => today_ict(),
    };
    let week = match week_param {
        Some(w) if (1..=53).contains(&w) => w,
        Some(_) => {
            return Err(ApiError::bad_request(
                "validation_failed",
                "Tuần học phải nằm trong 1..=53",
            ));
        }
        None => compute_week_for_date(date),
    };
    let day_of_week = match dow_param {
        Some(d) if (2..=8).contains(&d) => d,
        Some(_) => {
            return Err(ApiError::bad_request(
                "validation_failed",
                "Thứ trong tuần HUST phải từ 2 (Thứ 2) đến 8 (Chủ nhật)",
            ));
        }
        None => weekday_to_hust_dow(date.weekday()),
    };
    let start_min = start_min_param.unwrap_or(405);
    let end_min = end_min_param.unwrap_or(1050);
    if !(0..1440).contains(&start_min) || !(1..=1440).contains(&end_min) || end_min <= start_min {
        return Err(ApiError::bad_request(
            "invalid_time_range",
            "Khung giờ yêu cầu không hợp lệ (start_min phải nhỏ hơn end_min trong 0..=1440)",
        ));
    }
    Ok(ResolvedTimeWindow {
        date,
        week,
        day_of_week,
        start_min,
        end_min,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthCapabilitiesDto {
    pub allowed_workspaces: Vec<&'static str>,
    pub allowed_booking_purposes: Vec<&'static str>,
    pub allowed_admin_tabs: Vec<&'static str>,
    pub can_manage_club_auth: bool,
    pub can_import_timetable: bool,
    pub can_manage_rbac: bool,
    pub can_view_audit_log: bool,
    pub can_approve_lab_access: bool,
    pub can_book_tqb: bool,
    pub can_book_club: bool,
    pub can_book_makeup: bool,
    pub can_endorse: bool,
    pub can_approve: bool,
    pub can_manage_labs: bool,
    pub can_triage_incidents: bool,
    pub can_view_door_roster: bool,
    pub can_view_audit: bool,
    pub can_manage_roles: bool,
}

fn workspaces_for_role(role: HustRole) -> &'static [&'static str] {
    match role {
        HustRole::Student => &["rooms", "map", "bookings", "labs", "incidents"],
        HustRole::ClubOfficer => &["rooms", "map", "bookings", "incidents"],
        HustRole::UnionOfficer | HustRole::StudentAffairs => {
            &["bookings", "rooms", "map", "incidents", "admin"]
        }
        HustRole::Lecturer | HustRole::SchoolOffice => {
            &["rooms", "map", "bookings", "labs", "incidents"]
        }
        HustRole::TaLabAssistant | HustRole::LabManager => &["labs", "incidents", "rooms", "map"],
        HustRole::LibraryManager => &["bookings", "rooms", "map", "incidents"],
        HustRole::BuildingManager => &["map", "rooms", "bookings", "incidents", "security"],
        HustRole::SecurityGuard => &["security", "map", "incidents"],
        HustRole::FacilitiesTech => &["incidents", "map", "rooms", "security"],
        HustRole::FacilitiesManager => &["incidents", "bookings", "map", "rooms", "security"],
        HustRole::AcademicAffairs => &["admin", "bookings", "rooms", "map", "incidents"],
        HustRole::SystemAdmin => &["admin", "rooms", "map", "incidents", "security"],
    }
}

#[must_use]
pub fn compute_capabilities(actor: &ActorContext, primary_role: HustRole) -> AuthCapabilitiesDto {
    let is_sysadmin = actor.has_role(HustRole::SystemAdmin);
    let is_guard_only = actor.has_role(HustRole::SecurityGuard) && actor.grants.len() == 1;
    let has_approved_club_grant = actor
        .grants
        .iter()
        .any(|g| g.role == HustRole::ClubOfficer && g.club_id.is_some());

    let mut allowed_workspaces: Vec<&'static str> = Vec::new();
    for &ws in workspaces_for_role(primary_role) {
        if !allowed_workspaces.contains(&ws) {
            allowed_workspaces.push(ws);
        }
    }
    for grant in &actor.grants {
        if grant.role == primary_role {
            continue;
        }
        // Keep club_officer focused on its exact workspace set without secondary student adding labs
        if primary_role == HustRole::ClubOfficer && grant.role == HustRole::Student {
            continue;
        }
        for &ws in workspaces_for_role(grant.role) {
            if !allowed_workspaces.contains(&ws) {
                allowed_workspaces.push(ws);
            }
        }
    }

    let can_book_tqb = !is_sysadmin
        && !is_guard_only
        && (actor.has_role(HustRole::Student) || has_approved_club_grant);
    let can_book_club = !is_sysadmin && !is_guard_only && has_approved_club_grant;
    let can_book_makeup = !is_sysadmin
        && !is_guard_only
        && (actor.has_role(HustRole::Lecturer)
            || actor.has_role(HustRole::SchoolOffice)
            || actor.has_role(HustRole::AcademicAffairs));

    let mut allowed_booking_purposes: Vec<&'static str> = Vec::new();
    if can_book_tqb {
        allowed_booking_purposes.push("tqb_group_study");
    }
    if can_book_club {
        allowed_booking_purposes.push("club_event");
    }
    if can_book_makeup {
        allowed_booking_purposes.push("makeup_class");
    }

    let can_manage_club_auth = is_sysadmin
        || actor.has_role(HustRole::UnionOfficer)
        || actor.has_role(HustRole::StudentAffairs);
    let can_import_timetable = is_sysadmin || actor.has_role(HustRole::AcademicAffairs);
    let can_manage_rbac = is_sysadmin;
    let can_view_audit_log = is_sysadmin;
    let can_approve_lab_access = actor.has_role(HustRole::Lecturer)
        || actor.has_role(HustRole::LabManager)
        || actor.has_role(HustRole::SchoolOffice);

    let mut allowed_admin_tabs: Vec<&'static str> = Vec::new();
    if can_manage_rbac {
        allowed_admin_tabs.push("rbac");
    }
    if can_manage_club_auth {
        allowed_admin_tabs.push("club_auth");
    }
    if can_import_timetable {
        allowed_admin_tabs.push("timetable_import");
    }
    if can_view_audit_log {
        allowed_admin_tabs.push("audit");
    }

    AuthCapabilitiesDto {
        allowed_workspaces,
        allowed_booking_purposes,
        allowed_admin_tabs,
        can_manage_club_auth,
        can_import_timetable,
        can_manage_rbac,
        can_view_audit_log,
        can_approve_lab_access,
        can_book_tqb,
        can_book_club,
        can_book_makeup,
        can_endorse: !is_sysadmin
            && (actor.has_role(HustRole::UnionOfficer) || actor.has_role(HustRole::StudentAffairs)),
        can_approve: !is_sysadmin
            && (actor.has_role(HustRole::AcademicAffairs)
                || actor.has_role(HustRole::BuildingManager)
                || actor.has_role(HustRole::FacilitiesManager)
                || actor.has_role(HustRole::LibraryManager)
                || actor.has_role(HustRole::SchoolOffice)),
        can_manage_labs: can_approve_lab_access || actor.has_role(HustRole::TaLabAssistant),
        can_triage_incidents: actor.has_role(HustRole::FacilitiesManager)
            || actor.has_role(HustRole::FacilitiesTech)
            || actor.has_role(HustRole::BuildingManager)
            || actor.has_role(HustRole::LabManager)
            || actor.has_role(HustRole::TaLabAssistant)
            || actor.has_role(HustRole::LibraryManager)
            || actor.has_role(HustRole::AcademicAffairs),
        can_view_door_roster: actor.has_role(HustRole::SecurityGuard)
            || actor.has_role(HustRole::BuildingManager)
            || actor.has_role(HustRole::FacilitiesManager)
            || actor.has_role(HustRole::FacilitiesTech)
            || actor.has_role(HustRole::AcademicAffairs)
            || actor.has_role(HustRole::LibraryManager)
            || is_sysadmin,
        can_view_audit: can_view_audit_log,
        can_manage_roles: can_manage_rbac
            || can_manage_club_auth
            || actor.has_role(HustRole::SchoolOffice),
    }
}

#[must_use]
pub fn governance_label_vi(tier: &str, has_building_manager: bool) -> &'static str {
    match tier {
        "governed_smart_building" if has_building_manager => "Tòa nhà thông minh · Có Ban QLTN",
        "specialized_lab_building" if has_building_manager => {
            "Tòa nhà PTN/Lab · Có Ban QLTN + Trưởng Lab"
        }
        "specialized_lab_building" => "Tòa nhà PTN/Lab · Trưởng Lab & Ban CSVC (không Ban QLTN)",
        "library_complex" => "Thư viện Tạ Quang Bửu · Quản lý Thư viện TQB",
        _ => "Giảng đường dùng chung chuẩn · Ban Đào tạo & Ban CSVC (không Ban QLTN)",
    }
}

#[must_use]
pub fn incident_tier_label_vi(tier: &str, has_building_manager: bool) -> &'static str {
    match tier {
        "building_manager" => "Ban Quản lý Tòa nhà (Ban QLTN — T1)",
        "lab_manager" => "Trưởng / Kỹ thuật viên Phòng Lab (T1)",
        "library_manager" => "Quản lý Thư viện Tạ Quang Bửu (T1 + Ban CSVC)",
        _ if !has_building_manager => "Ban Cơ sở vật chất (trực tiếp — không qua Ban QLTN)",
        _ => "Ban Cơ sở vật chất (Ban CSVC)",
    }
}

#[must_use]
pub fn parse_hust_role(s: &str) -> Option<HustRole> {
    match s.trim() {
        "student" => Some(HustRole::Student),
        "club_officer" => Some(HustRole::ClubOfficer),
        "union_officer" => Some(HustRole::UnionOfficer),
        "lecturer" => Some(HustRole::Lecturer),
        "ta_lab_assistant" => Some(HustRole::TaLabAssistant),
        "lab_manager" => Some(HustRole::LabManager),
        "school_office" => Some(HustRole::SchoolOffice),
        "library_manager" => Some(HustRole::LibraryManager),
        "building_manager" => Some(HustRole::BuildingManager),
        "facilities_tech" => Some(HustRole::FacilitiesTech),
        "facilities_manager" => Some(HustRole::FacilitiesManager),
        "academic_affairs" => Some(HustRole::AcademicAffairs),
        "student_affairs" => Some(HustRole::StudentAffairs),
        "security_guard" => Some(HustRole::SecurityGuard),
        "system_admin" => Some(HustRole::SystemAdmin),
        _ => None,
    }
}

#[must_use]
pub fn parse_building_tier(s: &str) -> BuildingGovernanceTier {
    match s.trim() {
        "governed_smart_building" => BuildingGovernanceTier::GovernedSmartBuilding,
        "specialized_lab_building" => BuildingGovernanceTier::SpecializedLabBuilding,
        "library_complex" => BuildingGovernanceTier::LibraryComplex,
        _ => BuildingGovernanceTier::StandardLectureHall,
    }
}

#[must_use]
pub fn parse_room_kind(s: &str) -> RoomKind {
    match s.trim() {
        "lecture_hall" => RoomKind::LectureHall,
        "lab" => RoomKind::Lab,
        "workshop" => RoomKind::Workshop,
        "tqb_group_study" => RoomKind::TqbGroupStudy,
        "auditorium" => RoomKind::Auditorium,
        "sports" => RoomKind::Sports,
        "meeting" => RoomKind::Meeting,
        _ => RoomKind::Classroom,
    }
}

#[must_use]
pub fn parse_room_status(s: &str) -> RoomStatus {
    match s.trim() {
        "degraded" => RoomStatus::Degraded,
        "maintenance" => RoomStatus::Maintenance,
        "closed" => RoomStatus::Closed,
        _ => RoomStatus::Available,
    }
}

#[must_use]
pub fn parse_booking_purpose(s: &str) -> Option<BookingPurpose> {
    match s.trim() {
        "tqb_group_study" => Some(BookingPurpose::TqbGroupStudy),
        "club_event" => Some(BookingPurpose::ClubEvent),
        "makeup_class" => Some(BookingPurpose::MakeupClass),
        "lab_session" => Some(BookingPurpose::LabSession),
        "seminar" => Some(BookingPurpose::Seminar),
        "exam" => Some(BookingPurpose::Exam),
        "maintenance_block" => Some(BookingPurpose::MaintenanceBlock),
        _ => None,
    }
}

#[must_use]
pub fn booking_purpose_str(p: BookingPurpose) -> &'static str {
    match p {
        BookingPurpose::TqbGroupStudy => "tqb_group_study",
        BookingPurpose::ClubEvent => "club_event",
        BookingPurpose::MakeupClass => "makeup_class",
        BookingPurpose::LabSession => "lab_session",
        BookingPurpose::Seminar => "seminar",
        BookingPurpose::Exam => "exam",
        BookingPurpose::MaintenanceBlock => "maintenance_block",
    }
}

#[must_use]
pub fn parse_incident_category(s: &str) -> Option<IncidentCategory> {
    match s.trim() {
        "projector" => Some(IncidentCategory::Projector),
        "ac" => Some(IncidentCategory::Ac),
        "lighting" => Some(IncidentCategory::Lighting),
        "desk_chair" => Some(IncidentCategory::DeskChair),
        "audio_mic" => Some(IncidentCategory::AudioMic),
        "whiteboard_chalk" => Some(IncidentCategory::WhiteboardChalk),
        "lab_pc_rig" => Some(IncidentCategory::LabPcRig),
        "smart_lock" => Some(IncidentCategory::SmartLock),
        "wifi_network" => Some(IncidentCategory::WifiNetwork),
        "electrical" => Some(IncidentCategory::Electrical),
        _ => None,
    }
}

#[must_use]
pub fn parse_incident_severity(s: &str) -> Option<IncidentSeverity> {
    match s.trim() {
        "low" => Some(IncidentSeverity::Low),
        "medium" => Some(IncidentSeverity::Medium),
        "high" => Some(IncidentSeverity::High),
        "critical" => Some(IncidentSeverity::Critical),
        _ => None,
    }
}

#[must_use]
pub fn parse_incident_status(s: &str) -> Option<IncidentStatus> {
    match s.trim() {
        "open" => Some(IncidentStatus::Open),
        "triaged" => Some(IncidentStatus::Triaged),
        "in_progress" => Some(IncidentStatus::InProgress),
        "escalated_csvc" => Some(IncidentStatus::EscalatedCsvc),
        "resolved" => Some(IncidentStatus::Resolved),
        "closed" => Some(IncidentStatus::Closed),
        _ => None,
    }
}

#[must_use]
pub fn incident_handler_tier_str(t: IncidentHandlerTier) -> &'static str {
    match t {
        IncidentHandlerTier::BuildingManager => "building_manager",
        IncidentHandlerTier::LabManager => "lab_manager",
        IncidentHandlerTier::FacilitiesManager => "facilities_manager",
        IncidentHandlerTier::LibraryManager => "library_manager",
    }
}

#[must_use]
pub fn parse_incident_handler_tier(s: &str) -> IncidentHandlerTier {
    match s.trim() {
        "building_manager" => IncidentHandlerTier::BuildingManager,
        "lab_manager" => IncidentHandlerTier::LabManager,
        "library_manager" => IncidentHandlerTier::LibraryManager,
        _ => IncidentHandlerTier::FacilitiesManager,
    }
}

#[must_use]
pub fn parse_library_zone(s: &str) -> Option<LibraryZone> {
    match s.trim() {
        "tqb_group_study" => Some(LibraryZone::TqbGroupStudy),
        "tqb_multimedia" => Some(LibraryZone::TqbMultimedia),
        "tqb_auditorium_f10" => Some(LibraryZone::TqbAuditoriumF10),
        "tqb_all" => Some(LibraryZone::TqbAll),
        _ => None,
    }
}

#[must_use]
pub fn parse_maintenance_trade(s: &str) -> Option<MaintenanceTrade> {
    match s.trim() {
        "electrical" => Some(MaintenanceTrade::Electrical),
        "hvac_ac" => Some(MaintenanceTrade::HvacAc),
        "av_projector" => Some(MaintenanceTrade::AvProjector),
        "furniture_civil" => Some(MaintenanceTrade::FurnitureCivil),
        "network_wifi" => Some(MaintenanceTrade::NetworkWifi),
        "smart_lock_security" => Some(MaintenanceTrade::SmartLockSecurity),
        "all_trades" => Some(MaintenanceTrade::AllTrades),
        _ => None,
    }
}

#[must_use]
pub fn maintenance_trade_str(t: MaintenanceTrade) -> &'static str {
    match t {
        MaintenanceTrade::Electrical => "electrical",
        MaintenanceTrade::HvacAc => "hvac_ac",
        MaintenanceTrade::AvProjector => "av_projector",
        MaintenanceTrade::FurnitureCivil => "furniture_civil",
        MaintenanceTrade::NetworkWifi => "network_wifi",
        MaintenanceTrade::SmartLockSecurity => "smart_lock_security",
        MaintenanceTrade::AllTrades => "all_trades",
    }
}

#[must_use]
pub fn parse_weight_preset(s: Option<&str>) -> WeightPreset {
    match s.map(str::trim) {
        Some("balanced") => WeightPreset::Balanced,
        Some("closest_walk") => WeightPreset::ClosestWalk,
        Some("fault_relocation") => WeightPreset::FaultRelocation,
        Some("lab_exact") => WeightPreset::LabExact,
        _ => WeightPreset::MakeupClass,
    }
}

/// Extracts enabled equipment tag keys from room `equipment` JSONB object.
#[must_use]
pub fn extract_equipment_tags(equipment: &serde_json::Value) -> Vec<String> {
    let mut tags = Vec::new();
    if let Some(obj) = equipment.as_object() {
        for (k, v) in obj {
            let active = match v {
                serde_json::Value::Bool(b) => *b,
                serde_json::Value::Number(n) => n.as_i64().unwrap_or(0) > 0,
                serde_json::Value::String(s) => !s.trim().is_empty(),
                _ => false,
            };
            if active {
                tags.push(k.clone());
                if k == "pc_count" {
                    tags.push("pc_lab".to_owned());
                }
            }
        }
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;
    use bk_domain::policy::ScopedRoleGrant;
    use uuid::Uuid;

    fn mk_actor(role: HustRole, club_id: Option<Uuid>) -> ActorContext {
        ActorContext {
            user_id: Uuid::new_v4(),
            grants: vec![ScopedRoleGrant {
                role,
                building_id: None,
                school_id: None,
                lab_id: None,
                club_id,
                library_zone: None,
                trade_scope: None,
            }],
        }
    }

    #[test]
    fn capabilities_match_authoritative_role_matrix_and_exclude_timetable() {
        for role in HustRole::ALL {
            let cid = if role == HustRole::ClubOfficer {
                Some(Uuid::new_v4())
            } else {
                None
            };
            let caps = compute_capabilities(&mk_actor(role, cid), role);
            assert!(
                !caps.allowed_workspaces.contains(&"timetable"),
                "role {:?} leaked timetable workspace",
                role
            );
        }

        let student = compute_capabilities(&mk_actor(HustRole::Student, None), HustRole::Student);
        assert_eq!(student.allowed_booking_purposes, vec!["tqb_group_study"]);
        assert!(student.allowed_admin_tabs.is_empty());

        let club = compute_capabilities(
            &mk_actor(HustRole::ClubOfficer, Some(Uuid::new_v4())),
            HustRole::ClubOfficer,
        );
        assert_eq!(
            club.allowed_booking_purposes,
            vec!["tqb_group_study", "club_event"]
        );

        let union = compute_capabilities(
            &mk_actor(HustRole::UnionOfficer, None),
            HustRole::UnionOfficer,
        );
        assert_eq!(union.allowed_admin_tabs, vec!["club_auth"]);
        assert!(union.can_manage_club_auth);
        assert!(!union.can_import_timetable);
        assert!(!union.can_manage_rbac);
        assert!(!union.can_view_audit_log);

        let aa = compute_capabilities(
            &mk_actor(HustRole::AcademicAffairs, None),
            HustRole::AcademicAffairs,
        );
        assert_eq!(aa.allowed_admin_tabs, vec!["timetable_import"]);
        assert_eq!(aa.allowed_booking_purposes, vec!["makeup_class"]);
        assert!(!aa.can_view_audit_log);

        let guard = compute_capabilities(
            &mk_actor(HustRole::SecurityGuard, None),
            HustRole::SecurityGuard,
        );
        assert_eq!(
            guard.allowed_workspaces,
            vec!["security", "map", "incidents"]
        );
        assert!(guard.allowed_booking_purposes.is_empty());

        let sysadmin = compute_capabilities(
            &mk_actor(HustRole::SystemAdmin, None),
            HustRole::SystemAdmin,
        );
        assert_eq!(
            sysadmin.allowed_admin_tabs,
            vec!["rbac", "club_auth", "timetable_import", "audit"]
        );
        assert!(!sysadmin.allowed_workspaces.contains(&"labs"));
        assert!(sysadmin.allowed_booking_purposes.is_empty());
    }
}
