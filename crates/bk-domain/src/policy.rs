//! 15-Role Multi-Scoped RBAC/ABAC PolicyEngine, 4-Tier HUST Building Governance,
//! Incident Tier Router, and Preventive Separation-of-Duties (SoD) Validator.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use utoipa::ToSchema;
use uuid::Uuid;

/// Complete 15-role HUST RBAC taxonomy (maps 1-to-1 to PostgreSQL `public.hust_role`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HustRole {
    Student,
    ClubOfficer,
    UnionOfficer,
    Lecturer,
    TaLabAssistant,
    LabManager,
    SchoolOffice,
    LibraryManager,
    BuildingManager,
    FacilitiesTech,
    FacilitiesManager,
    AcademicAffairs,
    StudentAffairs,
    SecurityGuard,
    SystemAdmin,
}

impl HustRole {
    pub const ALL: [Self; 15] = [
        Self::Student,
        Self::ClubOfficer,
        Self::UnionOfficer,
        Self::Lecturer,
        Self::TaLabAssistant,
        Self::LabManager,
        Self::SchoolOffice,
        Self::LibraryManager,
        Self::BuildingManager,
        Self::FacilitiesTech,
        Self::FacilitiesManager,
        Self::AcademicAffairs,
        Self::StudentAffairs,
        Self::SecurityGuard,
        Self::SystemAdmin,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Student => "student",
            Self::ClubOfficer => "club_officer",
            Self::UnionOfficer => "union_officer",
            Self::Lecturer => "lecturer",
            Self::TaLabAssistant => "ta_lab_assistant",
            Self::LabManager => "lab_manager",
            Self::SchoolOffice => "school_office",
            Self::LibraryManager => "library_manager",
            Self::BuildingManager => "building_manager",
            Self::FacilitiesTech => "facilities_tech",
            Self::FacilitiesManager => "facilities_manager",
            Self::AcademicAffairs => "academic_affairs",
            Self::StudentAffairs => "student_affairs",
            Self::SecurityGuard => "security_guard",
            Self::SystemAdmin => "system_admin",
        }
    }

    #[must_use]
    pub const fn vi_title(self) -> &'static str {
        match self {
            Self::Student => "Sinh viên",
            Self::ClubOfficer => "Ban chủ nhiệm CLB / Đội / Nhóm",
            Self::UnionOfficer => "Cán bộ Đoàn Thanh niên / Hội Sinh viên",
            Self::Lecturer => "Giảng viên",
            Self::TaLabAssistant => "Trợ giảng / Kỹ thuật viên Lab",
            Self::LabManager => "Trưởng / Phụ trách Phòng Lab",
            Self::SchoolOffice => "Văn phòng Trường / Khoa",
            Self::LibraryManager => "Quản lý Thư viện Tạ Quang Bửu",
            Self::BuildingManager => "Ban Quản lý Tòa nhà (Ban QLTN)",
            Self::FacilitiesTech => "Kỹ thuật viên Ban Cơ sở vật chất",
            Self::FacilitiesManager => "Điều phối / Lãnh đạo Ban CSVC",
            Self::AcademicAffairs => "Ban Đào tạo",
            Self::StudentAffairs => "Ban Công tác Sinh viên (Ban CTSV)",
            Self::SecurityGuard => "Tổ Bảo vệ / Trực nhà",
            Self::SystemAdmin => "Quản trị hệ thống (TT Mạng TT)",
        }
    }

    #[must_use]
    pub const fn en_title(self) -> &'static str {
        match self {
            Self::Student => "Student",
            Self::ClubOfficer => "Approved Club Officer",
            Self::UnionOfficer => "HUST Youth Union Officer",
            Self::Lecturer => "Lecturer",
            Self::TaLabAssistant => "TA / Lab Assistant",
            Self::LabManager => "Lab Manager",
            Self::SchoolOffice => "School / Faculty Office",
            Self::LibraryManager => "Ta Quang Buu Library Manager",
            Self::BuildingManager => "Building Management Board (C7/B1/D8)",
            Self::FacilitiesTech => "Department of Facilities Technician",
            Self::FacilitiesManager => "Department of Facilities Manager",
            Self::AcademicAffairs => "Department of Academic Affairs",
            Self::StudentAffairs => "Department of Student Affairs",
            Self::SecurityGuard => "Campus Security Guard",
            Self::SystemAdmin => "System Administrator",
        }
    }

    /// Operational room/lab allocator roles that are SoD-mutually-exclusive with `SystemAdmin`.
    #[must_use]
    pub const fn is_operational_allocator(self) -> bool {
        matches!(
            self,
            Self::AcademicAffairs | Self::BuildingManager | Self::LibraryManager | Self::LabManager
        )
    }
}

/// 4-tier HUST physical building governance taxonomy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BuildingGovernanceTier {
    StandardLectureHall,
    GovernedSmartBuilding,
    SpecializedLabBuilding,
    LibraryComplex,
}

/// Room functional category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoomKind {
    Classroom,
    LectureHall,
    Lab,
    Workshop,
    TqbGroupStudy,
    Auditorium,
    Sports,
    Meeting,
}

/// Live room availability status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoomStatus {
    Available,
    Degraded,
    Maintenance,
    Closed,
}

/// Booking purpose workflows across HUST.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BookingPurpose {
    TqbGroupStudy,
    ClubEvent,
    MakeupClass,
    LabSession,
    Seminar,
    Exam,
    MaintenanceBlock,
}

impl BookingPurpose {
    /// Default priority rank (`0` highest = P0 maintenance, `6` lowest = P6 TQB study).
    #[must_use]
    pub const fn default_priority_rank(self) -> i16 {
        match self {
            Self::MaintenanceBlock => 0,
            Self::Exam => 1,
            Self::MakeupClass | Self::LabSession => 3,
            Self::Seminar => 4,
            Self::ClubEvent => 5,
            Self::TqbGroupStudy => 6,
        }
    }
}

/// Booking request lifecycle states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BookingStatus {
    PendingEndorsement,
    PendingApproval,
    Approved,
    Rejected,
    Cancelled,
    CheckedIn,
    NoShowReleased,
}

/// 10 HUST physical facility asset classes for incident reporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IncidentCategory {
    Projector,
    Ac,
    Lighting,
    DeskChair,
    AudioMic,
    WhiteboardChalk,
    LabPcRig,
    SmartLock,
    WifiNetwork,
    Electrical,
}

impl IncidentCategory {
    #[must_use]
    pub const fn default_trade(self) -> MaintenanceTrade {
        match self {
            Self::Projector | Self::AudioMic => MaintenanceTrade::AvProjector,
            Self::Ac => MaintenanceTrade::HvacAc,
            Self::Lighting | Self::Electrical => MaintenanceTrade::Electrical,
            Self::DeskChair | Self::WhiteboardChalk => MaintenanceTrade::FurnitureCivil,
            Self::LabPcRig | Self::WifiNetwork => MaintenanceTrade::NetworkWifi,
            Self::SmartLock => MaintenanceTrade::SmartLockSecurity,
        }
    }

    #[must_use]
    pub const fn default_severity(self) -> IncidentSeverity {
        match self {
            Self::Electrical | Self::SmartLock => IncidentSeverity::Critical,
            Self::Projector | Self::AudioMic => IncidentSeverity::High,
            Self::Ac | Self::Lighting | Self::LabPcRig | Self::WifiNetwork => {
                IncidentSeverity::Medium
            }
            Self::DeskChair | Self::WhiteboardChalk => IncidentSeverity::Low,
        }
    }

    /// Returns true if an incident of this category + severity automatically degrades the room.
    #[must_use]
    pub const fn triggers_auto_degrade(self, severity: IncidentSeverity) -> bool {
        matches!(
            (self, severity),
            (_, IncidentSeverity::Critical)
                | (
                    Self::Projector
                        | Self::Ac
                        | Self::AudioMic
                        | Self::SmartLock
                        | Self::Electrical
                        | Self::LabPcRig,
                    IncidentSeverity::High
                )
        )
    }

    /// Returns true if the room becomes unusable (`maintenance`) and needs fault relocation.
    #[must_use]
    pub const fn blocks_room_usage(self, severity: IncidentSeverity) -> bool {
        matches!(
            (self, severity),
            (
                Self::Electrical | Self::SmartLock | Self::Lighting,
                IncidentSeverity::Critical
            )
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IncidentSeverity {
    Low,
    Medium,
    High,
    Critical,
}

impl IncidentSeverity {
    /// Target SLA resolution / triage deadline in minutes.
    #[must_use]
    pub const fn sla_minutes(self) -> i64 {
        match self {
            Self::Critical => 60, // 1 hour mitigation / relocation SLA
            Self::High => 240,    // 4 hours
            Self::Medium => 1440, // 24 hours
            Self::Low => 4320,    // 72 hours
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IncidentStatus {
    Open,
    Triaged,
    InProgress,
    EscalatedCsvc,
    Resolved,
    Closed,
}

/// Deterministic Tier-1 handler for a routed facility incident.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IncidentHandlerTier {
    BuildingManager,
    LabManager,
    FacilitiesManager,
    LibraryManager,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LabExceptionStatus {
    PendingSponsor,
    PendingLabManager,
    Approved,
    Rejected,
    Cancelled,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LibraryZone {
    TqbGroupStudy,
    TqbMultimedia,
    TqbAuditoriumF10,
    TqbAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MaintenanceTrade {
    Electrical,
    HvacAc,
    AvProjector,
    FurnitureCivil,
    NetworkWifi,
    SmartLockSecurity,
    AllTrades,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SmartLockProvider {
    TtlockGateway,
    ZktecoPush,
    HidOsdp,
    ManualKeypad,
}

/// Deterministic routing decision produced by [`route_incident`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct IncidentRouteDecision {
    pub assigned_tier: IncidentHandlerTier,
    pub assigned_trade: MaintenanceTrade,
    pub sla_minutes: i64,
    pub auto_degrade_room: bool,
    pub blocks_room: bool,
    pub route_reason_vi: String,
}

/// Deterministic 4-tier HUST facility incident router.
///
/// Guarantees:
/// - `StandardLectureHall` (`D3`, `D3-5`, `D5`, `D6`, `D7`, `D9`, `TC`, `C1`, `C2`) has **ZERO**
///   `building_manager` hop and routes directly to `FacilitiesManager` (Ban CSVC), except
///   `LabPcRig` in an embedded lab room which routes to `LabManager`.
/// - `GovernedSmartBuilding` (`C7`, `B1`) routes building infrastructure to `BuildingManager`
///   (Ban QLTN), and `LabPcRig` in lab rooms to `LabManager`.
/// - `SpecializedLabBuilding` (`D8` with Ban QLTN vs `C4/C5/C9/C10/T` without Ban QLTN) routes
///   `LabPcRig` to `LabManager`; building infrastructure goes to `BuildingManager` iff
///   `has_building_manager == true`, otherwise directly to `FacilitiesManager` (Ban CSVC).
/// - `LibraryComplex` (`TQB`) routes to `LibraryManager` T1 (+ parallel Ban CSVC dispatch).
#[must_use]
pub fn route_incident(
    building_tier: BuildingGovernanceTier,
    has_building_manager: bool,
    is_lab_room: bool,
    category: IncidentCategory,
    severity: IncidentSeverity,
) -> IncidentRouteDecision {
    let assigned_trade = category.default_trade();
    let sla_minutes = severity.sla_minutes();
    let auto_degrade_room = category.triggers_auto_degrade(severity);
    let blocks_room = category.blocks_room_usage(severity);

    let (assigned_tier, route_reason_vi) = match building_tier {
        BuildingGovernanceTier::StandardLectureHall => {
            if is_lab_room && category == IncidentCategory::LabPcRig {
                (
                    IncidentHandlerTier::LabManager,
                    "Phòng máy trong giảng đường dùng chung — chuyển trực tiếp Trưởng phòng Lab xử lý thiết bị PC/Lab".to_owned(),
                )
            } else {
                (
                    IncidentHandlerTier::FacilitiesManager,
                    "Giảng đường dùng chung chuẩn (không có Ban QLTN) — định tuyến thẳng tới Ban Cơ sở vật chất (Ban CSVC)".to_owned(),
                )
            }
        }
        BuildingGovernanceTier::GovernedSmartBuilding => {
            if is_lab_room && category == IncidentCategory::LabPcRig {
                (
                    IncidentHandlerTier::LabManager,
                    "Thiết bị PC/Lab chuyên dụng — chuyển Trưởng phòng Lab & Kỹ thuật viên Lab (T1)".to_owned(),
                )
            } else if has_building_manager {
                (
                    IncidentHandlerTier::BuildingManager,
                    "Tòa nhà thông minh có Ban QLTN — chuyển Ban Quản lý Tòa nhà tiếp nhận T1 (chuyển Ban CSVC T2 nếu quá SLA)".to_owned(),
                )
            } else {
                (
                    IncidentHandlerTier::FacilitiesManager,
                    "Chuyển trực tiếp Ban Cơ sở vật chất (Ban CSVC)".to_owned(),
                )
            }
        }
        BuildingGovernanceTier::SpecializedLabBuilding => {
            if is_lab_room && category == IncidentCategory::LabPcRig {
                (
                    IncidentHandlerTier::LabManager,
                    "Tòa nhà phòng Lab — chuyển Trưởng phòng Lab phụ trách thiết bị thí nghiệm/PC (T1)".to_owned(),
                )
            } else if has_building_manager {
                (
                    IncidentHandlerTier::BuildingManager,
                    "Tòa nhà Lab có Ban QLTN — chuyển Ban Quản lý Tòa nhà tiếp nhận hạ tầng T1".to_owned(),
                )
            } else {
                (
                    IncidentHandlerTier::FacilitiesManager,
                    "Tòa nhà Lab không có Ban QLTN riêng — hạ tầng chuyển thẳng Ban Cơ sở vật chất (Ban CSVC)".to_owned(),
                )
            }
        }
        BuildingGovernanceTier::LibraryComplex => (
            IncidentHandlerTier::LibraryManager,
            "Tổ hợp Thư viện Tạ Quang Bửu — chuyển Quản lý Thư viện TQB tiếp nhận T1 phối hợp Ban CSVC".to_owned(),
        ),
    };

    IncidentRouteDecision {
        assigned_tier,
        assigned_trade,
        sla_minutes,
        auto_degrade_room,
        blocks_room,
        route_reason_vi,
    }
}

/// One active scoped role grant held by a user (loaded from `user_role_assignments`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ScopedRoleGrant {
    pub role: HustRole,
    pub building_id: Option<Uuid>,
    pub school_id: Option<Uuid>,
    pub lab_id: Option<Uuid>,
    pub club_id: Option<Uuid>,
    pub library_zone: Option<LibraryZone>,
    pub trade_scope: Option<MaintenanceTrade>,
}

/// Authenticated actor context built strictly from DB-resolved `user_role_assignments`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActorContext {
    pub user_id: Uuid,
    pub grants: Vec<ScopedRoleGrant>,
}

impl ActorContext {
    #[must_use]
    pub fn has_role(&self, role: HustRole) -> bool {
        self.grants.iter().any(|g| g.role == role)
    }

    #[must_use]
    pub fn has_building_role(&self, role: HustRole, building_id: Uuid) -> bool {
        self.grants.iter().any(|g| {
            g.role == role && (g.building_id.is_none() || g.building_id == Some(building_id))
        })
    }

    #[must_use]
    pub fn has_lab_role(&self, role: HustRole, lab_id: Uuid) -> bool {
        self.grants
            .iter()
            .any(|g| g.role == role && g.lab_id == Some(lab_id))
    }

    #[must_use]
    pub fn has_school_role(&self, role: HustRole, school_id: Uuid) -> bool {
        self.grants
            .iter()
            .any(|g| g.role == role && (g.school_id.is_none() || g.school_id == Some(school_id)))
    }

    #[must_use]
    pub fn has_club_role(&self, club_id: Uuid) -> bool {
        self.grants
            .iter()
            .any(|g| g.role == HustRole::ClubOfficer && g.club_id == Some(club_id))
    }

    #[must_use]
    pub fn has_trade_role(&self, trade: MaintenanceTrade) -> bool {
        self.grants.iter().any(|g| {
            g.role == HustRole::FacilitiesTech
                && matches!(g.trade_scope, Some(t) if t == trade || t == MaintenanceTrade::AllTrades)
        })
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PolicyError {
    #[error(
        "HUST governance violation: building_manager cannot be assigned to a standard lecture hall, library complex, or building without a management board"
    )]
    BuildingManagerDisallowedOnTier,
    #[error(
        "HUST governance violation: library_manager is restricted exclusively to library_complex (TQB)"
    )]
    LibraryManagerRequiresLibraryComplex,
    #[error("SoD violation: system_admin cannot concurrently hold operational allocator roles")]
    SodSystemAdminConflict,
    #[error("SoD violation: requester or endorser cannot perform conflicting review action")]
    SodSelfActionForbidden,
    #[error(
        "Endorsement invariant: this booking must be endorsed by Youth Union / Student Affairs before approval"
    )]
    EndorsementRequiredBeforeApproval,
    #[error("Phòng thí nghiệm không được phép đăng ký mượn.")]
    LabRoomNotBookable,
    #[error("Permission denied: {0}")]
    Denied(&'static str),
}

/// Stateless 15-role RBAC/ABAC PolicyEngine mirroring PostgreSQL triggers & RLS invariants 1-to-1.
pub struct PolicyEngine;

impl PolicyEngine {
    /// Mirrors PostgreSQL `enforce_ura_invariants()` BEFORE INSERT/UPDATE trigger.
    pub fn validate_role_assignment(
        existing_active_roles: &[HustRole],
        new_role: HustRole,
        target_building_tier: Option<BuildingGovernanceTier>,
        target_has_building_manager: bool,
    ) -> Result<(), PolicyError> {
        // 1. Building manager strictly barred on standard lecture halls, TQB library, or non-BM buildings
        if new_role == HustRole::BuildingManager {
            match target_building_tier {
                Some(
                    BuildingGovernanceTier::GovernedSmartBuilding
                    | BuildingGovernanceTier::SpecializedLabBuilding,
                ) if target_has_building_manager => {}
                _ => return Err(PolicyError::BuildingManagerDisallowedOnTier),
            }
        }

        // 2. Library manager, if targeting a building, strictly restricted to library_complex
        if new_role == HustRole::LibraryManager
            && let Some(tier) = target_building_tier
            && tier != BuildingGovernanceTier::LibraryComplex
        {
            return Err(PolicyError::LibraryManagerRequiresLibraryComplex);
        }

        // 3. Preventive SoD-1: system_admin <-> operational allocators
        if new_role == HustRole::SystemAdmin
            && existing_active_roles
                .iter()
                .any(|r| r.is_operational_allocator())
        {
            return Err(PolicyError::SodSystemAdminConflict);
        }
        if new_role.is_operational_allocator()
            && existing_active_roles.contains(&HustRole::SystemAdmin)
        {
            return Err(PolicyError::SodSystemAdminConflict);
        }

        Ok(())
    }

    /// Rejects any booking targeting a lab room or a non-bookable room.
    pub fn validate_room_bookable(kind: RoomKind, is_bookable: bool) -> Result<(), PolicyError> {
        if kind == RoomKind::Lab || !is_bookable {
            return Err(PolicyError::LabRoomNotBookable);
        }
        Ok(())
    }

    /// Validates whether `actor` may create a booking request of `purpose`.
    pub fn can_create_booking(
        actor: &ActorContext,
        purpose: BookingPurpose,
        club_id: Option<Uuid>,
    ) -> Result<(), PolicyError> {
        if purpose == BookingPurpose::LabSession {
            return Err(PolicyError::LabRoomNotBookable);
        }
        if actor.has_role(HustRole::SystemAdmin) {
            return Err(PolicyError::Denied(
                "system_admin is SoD-barred from ad-hoc room booking",
            ));
        }
        if actor.has_role(HustRole::SecurityGuard) && actor.grants.len() == 1 {
            return Err(PolicyError::Denied(
                "security_guard is read-only for bookings",
            ));
        }

        match purpose {
            BookingPurpose::TqbGroupStudy => {
                if actor.has_role(HustRole::Student)
                    || actor.has_role(HustRole::ClubOfficer)
                    || actor.has_role(HustRole::LibraryManager)
                {
                    Ok(())
                } else {
                    Err(PolicyError::Denied(
                        "Phòng học nhóm Thư viện TQB chỉ dành cho sinh viên.",
                    ))
                }
            }
            BookingPurpose::ClubEvent => {
                let Some(cid) = club_id else {
                    return Err(PolicyError::Denied(
                        "Chỉ đại diện CLB đã được Đoàn TN / Ban CTSV phê duyệt quyền mới được đăng ký mượn phòng cho CLB.",
                    ));
                };
                if actor.has_club_role(cid) {
                    Ok(())
                } else {
                    Err(PolicyError::Denied(
                        "Chỉ đại diện CLB đã được Đoàn TN / Ban CTSV phê duyệt quyền mới được đăng ký mượn phòng cho CLB.",
                    ))
                }
            }
            BookingPurpose::MakeupClass => {
                if actor.has_role(HustRole::Lecturer)
                    || actor.has_role(HustRole::SchoolOffice)
                    || actor.has_role(HustRole::AcademicAffairs)
                {
                    Ok(())
                } else {
                    Err(PolicyError::Denied(
                        "Chỉ Giảng viên, Văn phòng Trường hoặc Ban Đào tạo mới được đăng ký phòng học bù.",
                    ))
                }
            }
            BookingPurpose::LabSession => Err(PolicyError::LabRoomNotBookable),
            BookingPurpose::Seminar => {
                if actor.has_role(HustRole::Lecturer)
                    || actor.has_role(HustRole::SchoolOffice)
                    || actor.has_role(HustRole::AcademicAffairs)
                    || actor.has_role(HustRole::BuildingManager)
                    || actor.has_role(HustRole::LibraryManager)
                {
                    Ok(())
                } else {
                    Err(PolicyError::Denied(
                        "insufficient role to book academic seminar",
                    ))
                }
            }
            BookingPurpose::Exam => {
                if actor.has_role(HustRole::AcademicAffairs) {
                    Ok(())
                } else {
                    Err(PolicyError::Denied(
                        "only academic_affairs may schedule exams",
                    ))
                }
            }
            BookingPurpose::MaintenanceBlock => {
                if actor.has_role(HustRole::FacilitiesManager)
                    || actor.has_role(HustRole::FacilitiesTech)
                    || actor.has_role(HustRole::BuildingManager)
                    || actor.has_role(HustRole::LibraryManager)
                {
                    Ok(())
                } else {
                    Err(PolicyError::Denied(
                        "only facilities or building/library managers may place maintenance blocks",
                    ))
                }
            }
        }
    }

    /// Validates whether `actor` may endorse a club / student-org booking request.
    pub fn can_endorse_booking(
        actor: &ActorContext,
        requester_id: Uuid,
        school_id: Option<Uuid>,
        is_large_or_after_hours: bool,
    ) -> Result<(), PolicyError> {
        if actor.user_id == requester_id {
            return Err(PolicyError::SodSelfActionForbidden);
        }
        if actor.has_role(HustRole::SystemAdmin) {
            return Err(PolicyError::Denied("system_admin cannot endorse bookings"));
        }
        if actor.has_role(HustRole::StudentAffairs) {
            return Ok(());
        }
        if !is_large_or_after_hours {
            let union_ok = match school_id {
                Some(sid) => actor.has_school_role(HustRole::UnionOfficer, sid),
                None => actor.has_role(HustRole::UnionOfficer),
            };
            if union_ok {
                return Ok(());
            }
        } else if actor.has_role(HustRole::UnionOfficer) {
            return Ok(());
        }
        Err(PolicyError::Denied(
            "only Youth Union (union_officer) or Student Affairs (student_affairs) may endorse club requests",
        ))
    }

    /// Validates deterministic 4-tier approval authority + two-stage SoD + endorsement invariant.
    #[allow(clippy::too_many_arguments)]
    pub fn can_approve_booking(
        actor: &ActorContext,
        requester_id: Uuid,
        endorsed_by: Option<Uuid>,
        requires_endorsement: bool,
        building_id: Uuid,
        building_tier: BuildingGovernanceTier,
        has_building_manager: bool,
        lab_id: Option<Uuid>,
        school_id: Option<Uuid>,
    ) -> Result<(), PolicyError> {
        if actor.user_id == requester_id || endorsed_by == Some(actor.user_id) {
            return Err(PolicyError::SodSelfActionForbidden);
        }
        if actor.has_role(HustRole::SystemAdmin) {
            return Err(PolicyError::Denied(
                "system_admin is SoD-barred from approving bookings",
            ));
        }
        if requires_endorsement && endorsed_by.is_none() {
            return Err(PolicyError::EndorsementRequiredBeforeApproval);
        }

        if let Some(lid) = lab_id
            && actor.has_lab_role(HustRole::LabManager, lid)
        {
            return Ok(());
        }

        match building_tier {
            BuildingGovernanceTier::StandardLectureHall => {
                if actor.has_role(HustRole::AcademicAffairs)
                    || actor.has_role(HustRole::FacilitiesManager)
                {
                    Ok(())
                } else {
                    Err(PolicyError::Denied(
                        "Giảng đường dùng chung chuẩn (D3/D5/D7/D9/TC) do Ban Đào tạo hoặc Ban CSVC phê duyệt.",
                    ))
                }
            }
            BuildingGovernanceTier::GovernedSmartBuilding => {
                if (has_building_manager
                    && actor.has_building_role(HustRole::BuildingManager, building_id))
                    || (!has_building_manager && actor.has_role(HustRole::FacilitiesManager))
                    || actor.has_role(HustRole::AcademicAffairs)
                    || school_id
                        .is_some_and(|sid| actor.has_school_role(HustRole::SchoolOffice, sid))
                {
                    Ok(())
                } else {
                    Err(PolicyError::Denied(
                        "Tòa nhà có Ban QLTN (C7/B1) yêu cầu Ban QLTN tòa nhà, Văn phòng Trường hoặc Ban Đào tạo phê duyệt.",
                    ))
                }
            }
            BuildingGovernanceTier::SpecializedLabBuilding => {
                if (has_building_manager
                    && actor.has_building_role(HustRole::BuildingManager, building_id))
                    || (!has_building_manager && actor.has_role(HustRole::FacilitiesManager))
                    || actor.has_role(HustRole::AcademicAffairs)
                    || school_id
                        .is_some_and(|sid| actor.has_school_role(HustRole::SchoolOffice, sid))
                {
                    Ok(())
                } else {
                    Err(PolicyError::Denied(
                        "Tòa nhà PTN/Lab yêu cầu Ban QLTN (nếu có), Ban CSVC, Văn phòng Trường hoặc Ban Đào tạo phê duyệt.",
                    ))
                }
            }
            BuildingGovernanceTier::LibraryComplex => {
                if actor.has_role(HustRole::LibraryManager) {
                    Ok(())
                } else {
                    Err(PolicyError::Denied(
                        "Phòng học nhóm Thư viện TQB do Quản lý Thư viện Tạ Quang Bửu phê duyệt.",
                    ))
                }
            }
        }
    }

    /// Returns true if `actor` holds a `Lecturer` grant matching `lab_id` or `lab_unit_id`.
    #[must_use]
    pub fn is_lecturer_for_lab(
        actor: &ActorContext,
        actor_unit_id: Option<Uuid>,
        lab_id: Uuid,
        lab_unit_id: Option<Uuid>,
    ) -> bool {
        actor.grants.iter().any(|g| {
            if g.role != HustRole::Lecturer {
                return false;
            }
            if let Some(gid) = g.lab_id {
                return gid == lab_id;
            }
            if let Some(sid) = g.school_id {
                return lab_unit_id.is_none_or(|luid| sid == luid);
            }
            match (actor_unit_id, lab_unit_id) {
                (Some(au), Some(lu)) => au == lu,
                _ => true,
            }
        })
    }

    /// Fail-closed check for `POST /api/v1/labs/{id}/credentials/reveal`.
    /// No safety-briefing gate; strictly denies `security_guard`, `system_admin`, and unrostered `building_manager`.
    pub fn can_reveal_lab_pin(
        actor: &ActorContext,
        actor_unit_id: Option<Uuid>,
        lab_id: Uuid,
        lab_unit_id: Option<Uuid>,
        has_active_roster: bool,
        inside_authorized_window: bool,
    ) -> Result<(), PolicyError> {
        if actor.has_role(HustRole::SecurityGuard)
            && !actor.has_lab_role(HustRole::LabManager, lab_id)
        {
            return Err(PolicyError::Denied(
                "security_guard has strictly zero lab PIN visibility",
            ));
        }
        if actor.has_role(HustRole::SystemAdmin) {
            return Err(PolicyError::Denied(
                "system_admin cannot reveal plaintext lab PINs",
            ));
        }
        if actor.has_role(HustRole::BuildingManager)
            && !actor.has_lab_role(HustRole::LabManager, lab_id)
            && !Self::is_lecturer_for_lab(actor, actor_unit_id, lab_id, lab_unit_id)
        {
            return Err(PolicyError::Denied(
                "building_manager has zero lab PIN visibility",
            ));
        }
        if actor.has_lab_role(HustRole::LabManager, lab_id)
            || actor.has_lab_role(HustRole::TaLabAssistant, lab_id)
            || Self::is_lecturer_for_lab(actor, actor_unit_id, lab_id, lab_unit_id)
        {
            return Ok(());
        }
        if !has_active_roster {
            return Err(PolicyError::Denied(
                "user is not on the active access roster for this lab",
            ));
        }
        if !inside_authorized_window {
            return Err(PolicyError::Denied(
                "PIN reveal is only permitted inside your active lab session or exception window",
            ));
        }
        Ok(())
    }

    #[must_use]
    pub fn can_rotate_lab_pin(
        actor: &ActorContext,
        actor_unit_id: Option<Uuid>,
        lab_id: Uuid,
        lab_unit_id: Option<Uuid>,
    ) -> bool {
        actor.has_lab_role(HustRole::LabManager, lab_id)
            || Self::is_lecturer_for_lab(actor, actor_unit_id, lab_id, lab_unit_id)
    }

    #[must_use]
    pub fn can_manage_lab_roster(
        actor: &ActorContext,
        actor_unit_id: Option<Uuid>,
        lab_id: Uuid,
        lab_unit_id: Option<Uuid>,
    ) -> bool {
        actor.has_lab_role(HustRole::LabManager, lab_id)
            || actor.has_lab_role(HustRole::TaLabAssistant, lab_id)
            || Self::is_lecturer_for_lab(actor, actor_unit_id, lab_id, lab_unit_id)
            || lab_unit_id.is_some_and(|uid| actor.has_school_role(HustRole::SchoolOffice, uid))
    }

    pub fn can_decide_lab_exception(
        actor: &ActorContext,
        actor_unit_id: Option<Uuid>,
        lab_id: Uuid,
        lab_unit_id: Option<Uuid>,
        requester_id: Uuid,
        sponsor_lecturer_id: Option<Uuid>,
    ) -> Result<(), PolicyError> {
        if actor.user_id == requester_id {
            return Err(PolicyError::SodSelfActionForbidden);
        }
        let is_sponsor =
            sponsor_lecturer_id == Some(actor.user_id) && actor.has_role(HustRole::Lecturer);
        let allowed = actor.has_lab_role(HustRole::LabManager, lab_id)
            || is_sponsor
            || Self::is_lecturer_for_lab(actor, actor_unit_id, lab_id, lab_unit_id)
            || lab_unit_id.is_some_and(|uid| actor.has_school_role(HustRole::SchoolOffice, uid));
        if allowed {
            Ok(())
        } else {
            Err(PolicyError::Denied(
                "Chỉ Trưởng phòng Lab, Giảng viên phụ trách hoặc Văn phòng Trường mới được duyệt yêu cầu vào phòng Lab.",
            ))
        }
    }

    #[must_use]
    pub fn can_triage_incident(
        actor: &ActorContext,
        building_id: Uuid,
        lab_id: Option<Uuid>,
        assigned_tier: IncidentHandlerTier,
        assigned_trade: MaintenanceTrade,
    ) -> bool {
        if actor.has_role(HustRole::FacilitiesManager)
            || actor.has_role(HustRole::AcademicAffairs)
            || actor.has_trade_role(assigned_trade)
        {
            return true;
        }
        if actor.has_building_role(HustRole::BuildingManager, building_id) {
            return true;
        }
        if let Some(lid) = lab_id
            && (actor.has_lab_role(HustRole::LabManager, lid)
                || actor.has_lab_role(HustRole::TaLabAssistant, lid))
        {
            return true;
        }
        assigned_tier == IncidentHandlerTier::LibraryManager
            && actor.has_role(HustRole::LibraryManager)
    }

    #[must_use]
    pub fn can_view_door_roster(actor: &ActorContext, building_id: Option<Uuid>) -> bool {
        if actor.has_role(HustRole::AcademicAffairs)
            || actor.has_role(HustRole::FacilitiesManager)
            || actor.has_role(HustRole::FacilitiesTech)
            || actor.has_role(HustRole::SystemAdmin)
            || actor.has_role(HustRole::LibraryManager)
        {
            return true;
        }
        match building_id {
            Some(bid) => {
                actor.has_building_role(HustRole::SecurityGuard, bid)
                    || actor.has_building_role(HustRole::BuildingManager, bid)
            }
            None => {
                actor.has_role(HustRole::SecurityGuard) || actor.has_role(HustRole::BuildingManager)
            }
        }
    }

    #[must_use]
    pub fn can_view_audit(actor: &ActorContext) -> bool {
        actor.has_role(HustRole::SystemAdmin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor_with(user_id: Uuid, role: HustRole) -> ActorContext {
        ActorContext {
            user_id,
            grants: vec![ScopedRoleGrant {
                role,
                building_id: None,
                school_id: None,
                lab_id: None,
                club_id: None,
                library_zone: None,
                trade_scope: None,
            }],
        }
    }

    #[test]
    fn building_manager_rejected_on_d5_and_tqb_allowed_on_c7_and_d8() {
        // D5 (standard_lecture_hall): MUST FAIL
        assert_eq!(
            PolicyEngine::validate_role_assignment(
                &[],
                HustRole::BuildingManager,
                Some(BuildingGovernanceTier::StandardLectureHall),
                false,
            ),
            Err(PolicyError::BuildingManagerDisallowedOnTier)
        );
        // TQB (library_complex): MUST FAIL
        assert_eq!(
            PolicyEngine::validate_role_assignment(
                &[],
                HustRole::BuildingManager,
                Some(BuildingGovernanceTier::LibraryComplex),
                false,
            ),
            Err(PolicyError::BuildingManagerDisallowedOnTier)
        );
        // Legacy lab block C4 (specialized_lab_building, has_bm=false): MUST FAIL
        assert_eq!(
            PolicyEngine::validate_role_assignment(
                &[],
                HustRole::BuildingManager,
                Some(BuildingGovernanceTier::SpecializedLabBuilding),
                false,
            ),
            Err(PolicyError::BuildingManagerDisallowedOnTier)
        );
        // C7 (governed_smart_building, has_bm=true): ALLOWED
        assert_eq!(
            PolicyEngine::validate_role_assignment(
                &[],
                HustRole::BuildingManager,
                Some(BuildingGovernanceTier::GovernedSmartBuilding),
                true,
            ),
            Ok(())
        );
        // D8 (specialized_lab_building, has_bm=true): ALLOWED
        assert_eq!(
            PolicyEngine::validate_role_assignment(
                &[],
                HustRole::BuildingManager,
                Some(BuildingGovernanceTier::SpecializedLabBuilding),
                true,
            ),
            Ok(())
        );
    }

    #[test]
    fn sod_blocks_system_admin_with_operational_allocators() {
        assert_eq!(
            PolicyEngine::validate_role_assignment(
                &[HustRole::AcademicAffairs],
                HustRole::SystemAdmin,
                None,
                false,
            ),
            Err(PolicyError::SodSystemAdminConflict)
        );
        assert_eq!(
            PolicyEngine::validate_role_assignment(
                &[HustRole::SystemAdmin],
                HustRole::LabManager,
                None,
                false,
            ),
            Err(PolicyError::SodSystemAdminConflict)
        );
    }

    #[test]
    fn four_tier_incident_router_matches_hust_reality() {
        // 1. D5-201 broken projector -> directly Ban CSVC (FacilitiesManager), ZERO Ban QLTN hop
        let d5 = route_incident(
            BuildingGovernanceTier::StandardLectureHall,
            false,
            false,
            IncidentCategory::Projector,
            IncidentSeverity::High,
        );
        assert_eq!(d5.assigned_tier, IncidentHandlerTier::FacilitiesManager);
        assert_eq!(d5.assigned_trade, MaintenanceTrade::AvProjector);
        assert!(d5.auto_degrade_room);

        // 2. C7-E402 broken AC -> Ban QLTN C7 (BuildingManager)
        let c7 = route_incident(
            BuildingGovernanceTier::GovernedSmartBuilding,
            true,
            false,
            IncidentCategory::Ac,
            IncidentSeverity::High,
        );
        assert_eq!(c7.assigned_tier, IncidentHandlerTier::BuildingManager);
        assert_eq!(c7.assigned_trade, MaintenanceTrade::HvacAc);

        // 3. B1-405 broken PC -> Lab Manager
        let b1 = route_incident(
            BuildingGovernanceTier::GovernedSmartBuilding,
            true,
            true,
            IncidentCategory::LabPcRig,
            IncidentSeverity::Medium,
        );
        assert_eq!(b1.assigned_tier, IncidentHandlerTier::LabManager);

        // 4. C4 (legacy lab without Ban QLTN) electrical outage -> Ban CSVC directly & blocks room
        let c4 = route_incident(
            BuildingGovernanceTier::SpecializedLabBuilding,
            false,
            true,
            IncidentCategory::Electrical,
            IncidentSeverity::Critical,
        );
        assert_eq!(c4.assigned_tier, IncidentHandlerTier::FacilitiesManager);
        assert!(c4.blocks_room);

        // 5. TQB-503 Wi-Fi fault -> LibraryManager
        let tqb = route_incident(
            BuildingGovernanceTier::LibraryComplex,
            false,
            false,
            IncidentCategory::WifiNetwork,
            IncidentSeverity::Medium,
        );
        assert_eq!(tqb.assigned_tier, IncidentHandlerTier::LibraryManager);
    }

    #[test]
    fn security_guard_and_system_admin_denied_lab_pin_reveal() {
        let lab_id = Uuid::new_v4();
        let unit_id = Uuid::new_v4();
        let guard = actor_with(Uuid::new_v4(), HustRole::SecurityGuard);
        let admin = actor_with(Uuid::new_v4(), HustRole::SystemAdmin);
        let bm = actor_with(Uuid::new_v4(), HustRole::BuildingManager);
        let student = actor_with(Uuid::new_v4(), HustRole::Student);
        let lecturer = ActorContext {
            user_id: Uuid::new_v4(),
            grants: vec![ScopedRoleGrant {
                role: HustRole::Lecturer,
                building_id: None,
                school_id: Some(unit_id),
                lab_id: None,
                club_id: None,
                library_zone: None,
                trade_scope: None,
            }],
        };

        assert!(
            PolicyEngine::can_reveal_lab_pin(&guard, None, lab_id, Some(unit_id), true, true)
                .is_err()
        );
        assert!(
            PolicyEngine::can_reveal_lab_pin(&admin, None, lab_id, Some(unit_id), true, true)
                .is_err()
        );
        assert!(
            PolicyEngine::can_reveal_lab_pin(&bm, None, lab_id, Some(unit_id), true, true).is_err()
        );
        assert!(
            PolicyEngine::can_reveal_lab_pin(&student, None, lab_id, Some(unit_id), true, false)
                .is_err()
        );
        // No safety briefing gate: rostered student inside window succeeds immediately
        assert!(
            PolicyEngine::can_reveal_lab_pin(&student, None, lab_id, Some(unit_id), true, true)
                .is_ok()
        );
        // Lecturer in lab's unit can reveal, rotate, manage roster, and approve exceptions
        assert!(
            PolicyEngine::can_reveal_lab_pin(
                &lecturer,
                Some(unit_id),
                lab_id,
                Some(unit_id),
                false,
                false
            )
            .is_ok()
        );
        assert!(PolicyEngine::can_rotate_lab_pin(
            &lecturer,
            Some(unit_id),
            lab_id,
            Some(unit_id)
        ));
        assert!(PolicyEngine::can_manage_lab_roster(
            &lecturer,
            Some(unit_id),
            lab_id,
            Some(unit_id)
        ));
        assert!(
            PolicyEngine::can_decide_lab_exception(
                &lecturer,
                Some(unit_id),
                lab_id,
                Some(unit_id),
                Uuid::new_v4(),
                None,
            )
            .is_ok()
        );
    }

    #[test]
    fn labs_never_bookable_and_student_library_only() {
        let club_id = Uuid::new_v4();
        let student = actor_with(Uuid::new_v4(), HustRole::Student);
        let club_rep = ActorContext {
            user_id: Uuid::new_v4(),
            grants: vec![ScopedRoleGrant {
                role: HustRole::ClubOfficer,
                building_id: None,
                school_id: None,
                lab_id: None,
                club_id: Some(club_id),
                library_zone: None,
                trade_scope: None,
            }],
        };

        assert_eq!(
            PolicyEngine::validate_room_bookable(RoomKind::Lab, false),
            Err(PolicyError::LabRoomNotBookable)
        );
        assert_eq!(
            PolicyEngine::validate_room_bookable(RoomKind::Lab, true),
            Err(PolicyError::LabRoomNotBookable)
        );
        assert_eq!(
            PolicyEngine::can_create_booking(&student, BookingPurpose::LabSession, None),
            Err(PolicyError::LabRoomNotBookable)
        );
        assert!(
            PolicyEngine::can_create_booking(&student, BookingPurpose::TqbGroupStudy, None).is_ok()
        );
        assert!(
            PolicyEngine::can_create_booking(&student, BookingPurpose::ClubEvent, Some(club_id))
                .is_err()
        );
        assert!(
            PolicyEngine::can_create_booking(&student, BookingPurpose::MakeupClass, None).is_err()
        );
        assert!(
            PolicyEngine::can_create_booking(&club_rep, BookingPurpose::ClubEvent, Some(club_id))
                .is_ok()
        );
        assert!(
            PolicyEngine::can_create_booking(
                &club_rep,
                BookingPurpose::ClubEvent,
                Some(Uuid::new_v4())
            )
            .is_err()
        );
    }

    #[test]
    fn endorsement_invariant_and_sod_block_self_approval() {
        let uid = Uuid::new_v4();
        let endorser_id = Uuid::new_v4();
        let bid = Uuid::new_v4();
        let aa = actor_with(uid, HustRole::AcademicAffairs);
        let fm = actor_with(Uuid::new_v4(), HustRole::FacilitiesManager);

        // Self-approval rejected
        assert_eq!(
            PolicyEngine::can_approve_booking(
                &aa,
                uid,
                None,
                false,
                bid,
                BuildingGovernanceTier::StandardLectureHall,
                false,
                None,
                None,
            ),
            Err(PolicyError::SodSelfActionForbidden)
        );
        // Two-stage SoD: endorser cannot also be stage-2 approver
        assert_eq!(
            PolicyEngine::can_approve_booking(
                &aa,
                Uuid::new_v4(),
                Some(uid),
                true,
                bid,
                BuildingGovernanceTier::StandardLectureHall,
                false,
                None,
                None,
            ),
            Err(PolicyError::SodSelfActionForbidden)
        );
        // Unendorsed club event rejected even by AcademicAffairs
        assert_eq!(
            PolicyEngine::can_approve_booking(
                &aa,
                Uuid::new_v4(),
                None,
                true,
                bid,
                BuildingGovernanceTier::StandardLectureHall,
                false,
                None,
                None,
            ),
            Err(PolicyError::EndorsementRequiredBeforeApproval)
        );
        // Endorsed club event approved by AcademicAffairs or FacilitiesManager on D5
        assert_eq!(
            PolicyEngine::can_approve_booking(
                &aa,
                Uuid::new_v4(),
                Some(endorser_id),
                true,
                bid,
                BuildingGovernanceTier::StandardLectureHall,
                false,
                None,
                None,
            ),
            Ok(())
        );
        assert_eq!(
            PolicyEngine::can_approve_booking(
                &fm,
                Uuid::new_v4(),
                Some(endorser_id),
                true,
                bid,
                BuildingGovernanceTier::StandardLectureHall,
                false,
                None,
                None,
            ),
            Ok(())
        );
    }

    #[test]
    fn hust_role_en_titles_match_official_hust_nomenclature() {
        let expected = [
            (HustRole::Student, "Student"),
            (HustRole::ClubOfficer, "Approved Club Officer"),
            (HustRole::UnionOfficer, "HUST Youth Union Officer"),
            (HustRole::StudentAffairs, "Department of Student Affairs"),
            (HustRole::Lecturer, "Lecturer"),
            (HustRole::TaLabAssistant, "TA / Lab Assistant"),
            (HustRole::LabManager, "Lab Manager"),
            (HustRole::SchoolOffice, "School / Faculty Office"),
            (HustRole::LibraryManager, "Ta Quang Buu Library Manager"),
            (
                HustRole::BuildingManager,
                "Building Management Board (C7/B1/D8)",
            ),
            (HustRole::SecurityGuard, "Campus Security Guard"),
            (
                HustRole::FacilitiesTech,
                "Department of Facilities Technician",
            ),
            (
                HustRole::FacilitiesManager,
                "Department of Facilities Manager",
            ),
            (HustRole::AcademicAffairs, "Department of Academic Affairs"),
            (HustRole::SystemAdmin, "System Administrator"),
        ];
        for (role, title_en) in expected {
            assert_eq!(role.en_title(), title_en);
            assert!(!role.vi_title().is_empty());
        }
    }
}
