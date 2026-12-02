/-
  OufmSpec.Policy
  Machine-checked RBAC/ABAC policy, Lab non-bookability, Student library-only
  booking isolation, Club Officer authorization & two-stage Separation of Duties,
  HUST Building Governance scoping (`{C7, B1, D8}`), Lab access (Lecturer +
  LabManager without safety-briefing gate) & Zero-PIN security isolation,
  Admin least-privilege tab scoping, and 4-Tier deterministic incident routing.
-/
import OufmSpec.Types

namespace OufmSpec

/-- Authenticated principal evaluated by the OUFM Policy Engine. -/
structure UserPrincipal where
  userId : Nat
  role : HustRole
  hasApprovedClubAuth : Bool
  authorizedClubId : Option Nat
  assignedLabIds : List Nat
  managedBuilding : Option HustBuilding
deriving Repr, DecidableEq

/-- Campus room record evaluated for booking admission. -/
structure RoomRecord where
  roomId : Nat
  building : HustBuilding
  kind : RoomKind
  status : RoomStatus
  isBookable : Bool
  capacity : Nat
deriving Repr, DecidableEq

/-- Booking submission attributes. -/
structure BookingRequestSpec where
  requestId : Nat
  requesterId : Nat
  purpose : BookingPurpose
  clubId : Option Nat
  attendees : Nat
  groupMemberCount : Nat
deriving Repr, DecidableEq

/-- Lab access or door-PIN reveal context.
    Explicitly retains `safetyBriefed` so theorems prove complete independence
    from any safety-briefing precondition. -/
structure LabAccessRequest where
  labId : Nat
  requesterId : Nat
  safetyBriefed : Bool
  onActiveRoster : Bool
  inAuthorizedWindow : Bool
deriving Repr, DecidableEq

/-! ### 1. Booking Admission Policy (`admitBooking`) -/

/-- Canonical fail-closed booking admission gate.
    - Laboratories (`kind = Lab`) and non-bookable rooms (`isBookable = false`) are NEVER bookable.
    - Only `Available` rooms with sufficient capacity (`0 < attendees ≤ capacity`) are admitted.
    - `TqbGroupStudy`: TQB study room (`kind = TqbGroupStudy ∧ building = TQB`), ≥ 3 members,
      by `Student`, `ClubOfficer`, or `LibraryManager`.
    - `ClubEvent`: requires `hasApprovedClubAuth = true` matching target `clubId`,
      by authorized `ClubOfficer` (or club-authorized `Student`), on non-lab bookable rooms.
    - `MakeupClass`: restricted to `Lecturer`, `SchoolOffice`, or `AcademicAffairs`,
      on non-lab, non-TQB-group-study rooms.
    - `SystemAdmin`, `SecurityGuard`, `TaLabAssistant`, etc. are fail-closed denied. -/
def admitBooking (r : RoomRecord) (u : UserPrincipal) (req : BookingRequestSpec) : Decision :=
  if r.kind == .Lab || !r.isBookable then
    .Deny
  else if r.status != .Available then
    .Deny
  else if req.attendees == 0 || req.attendees > r.capacity then
    .Deny
  else
    match req.purpose with
    | .TqbGroupStudy =>
      if r.kind == .TqbGroupStudy && r.building == .TQB &&
         req.groupMemberCount ≥ 3 &&
         (u.role == .Student || u.role == .ClubOfficer || u.role == .LibraryManager) then
        .Permit
      else
        .Deny
    | .ClubEvent =>
      if (u.role == .ClubOfficer || u.role == .Student) &&
         u.hasApprovedClubAuth &&
         (match req.clubId, u.authorizedClubId with
          | some cid, some authCid => cid == authCid
          | _, _ => false) then
        .Permit
      else
        .Deny
    | .MakeupClass =>
      if (u.role == .Lecturer || u.role == .SchoolOffice || u.role == .AcademicAffairs) &&
         r.kind != .TqbGroupStudy then
        .Permit
      else
        .Deny

/-- **Lab Non-Bookability Theorem**:
    No principal and no booking request can EVER be admitted for a room of kind `Lab`. -/
theorem lab_non_bookable (r : RoomRecord) (u : UserPrincipal) (req : BookingRequestSpec)
    (hLab : r.kind = .Lab) :
    admitBooking r u req = .Deny := by
  unfold admitBooking
  simp [hLab]

/-- Any room marked `isBookable = false` is unconditionally denied. -/
theorem non_bookable_room_denied (r : RoomRecord) (u : UserPrincipal) (req : BookingRequestSpec)
    (hNb : r.isBookable = false) :
    admitBooking r u req = .Deny := by
  unfold admitBooking
  simp [hNb]

/-- **Student Library-Only Theorem**:
    A regular student without approved club authorization (`hasApprovedClubAuth = false`)
    is ALWAYS denied for every booking purpose other than `TqbGroupStudy`. -/
theorem student_library_only
    (u : UserPrincipal) (r : RoomRecord) (req : BookingRequestSpec)
    (hRole : u.role = .Student)
    (hNoClub : u.hasApprovedClubAuth = false)
    (hNotTqb : req.purpose ≠ .TqbGroupStudy) :
    admitBooking r u req = .Deny := by
  unfold admitBooking
  cases hPurp : req.purpose with
  | TqbGroupStudy => exact absurd hPurp hNotTqb
  | ClubEvent =>
    simp only [hRole, hNoClub]
    split
    · rfl
    · split
      · rfl
      · split
        · rfl
        · simp
  | MakeupClass =>
    simp only [hRole]
    split
    · rfl
    · split
      · rfl
      · split
        · rfl
        · simp

/-- Stronger Student Library-Only characterization: if a regular student without club
    authorization is admitted to book, the request MUST be `TqbGroupStudy` on a
    `TqbGroupStudy` room in `TQB` with at least 3 group members. -/
theorem student_admitted_implies_tqb_study
    (u : UserPrincipal) (r : RoomRecord) (req : BookingRequestSpec)
    (hRole : u.role = .Student)
    (hNoClub : u.hasApprovedClubAuth = false)
    (hPermit : admitBooking r u req = .Permit) :
    req.purpose = .TqbGroupStudy ∧
    r.kind = .TqbGroupStudy ∧
    r.building = .TQB ∧
    3 ≤ req.groupMemberCount := by
  cases hPurp : req.purpose with
  | ClubEvent =>
    have hDeny := student_library_only u r req hRole hNoClub (by simp [hPurp])
    rw [hDeny] at hPermit; cases hPermit
  | MakeupClass =>
    have hDeny := student_library_only u r req hRole hNoClub (by simp [hPurp])
    rw [hDeny] at hPermit; cases hPermit
  | TqbGroupStudy =>
    unfold admitBooking at hPermit
    simp only [hPurp] at hPermit
    split at hPermit
    · cases hPermit
    · split at hPermit
      · cases hPermit
      · split at hPermit
        · cases hPermit
        · split at hPermit
          · rename_i hCond
            simp only [Bool.and_eq_true, beq_iff_eq, decide_eq_true_eq] at hCond
            exact ⟨rfl, hCond.1.1.1, hCond.1.1.2, hCond.1.2⟩
          · cases hPermit

/-- **Club Event Authorization Theorem**:
    Admitting a `ClubEvent` booking strictly requires `u.hasApprovedClubAuth = true`
    and an exact matching `clubId` between the request and the actor's grant. -/
theorem club_event_requires_approved_auth
    (r : RoomRecord) (u : UserPrincipal) (req : BookingRequestSpec)
    (hClub : req.purpose = .ClubEvent)
    (hPermit : admitBooking r u req = .Permit) :
    u.hasApprovedClubAuth = true ∧
    ∃ cid : Nat, req.clubId = some cid ∧ u.authorizedClubId = some cid := by
  unfold admitBooking at hPermit
  simp only [hClub] at hPermit
  split at hPermit
  · cases hPermit
  · split at hPermit
    · cases hPermit
    · split at hPermit
      · cases hPermit
      · cases hReqCid : req.clubId with
        | none => simp [hReqCid] at hPermit
        | some cid =>
          cases hAuthCid : u.authorizedClubId with
          | none => simp [hReqCid, hAuthCid] at hPermit
          | some acid =>
            simp only [hReqCid, hAuthCid] at hPermit
            split at hPermit
            · rename_i hCond
              simp only [Bool.and_eq_true, beq_iff_eq] at hCond
              exact ⟨hCond.1.2, cid, rfl, by rw [hCond.2]⟩
            · cases hPermit

/-- Club event with mismatched club ID is always denied. -/
theorem club_event_mismatched_club_denied
    (r : RoomRecord) (u : UserPrincipal) (req : BookingRequestSpec)
    (cid acid : Nat)
    (hClub : req.purpose = .ClubEvent)
    (hReq : req.clubId = some cid)
    (hAuth : u.authorizedClubId = some acid)
    (hNe : cid ≠ acid) :
    admitBooking r u req = .Deny := by
  cases hDec : admitBooking r u req
  · exfalso
    have ⟨_, c, hcReq, hcAuth⟩ := club_event_requires_approved_auth r u req hClub hDec
    rw [hReq] at hcReq; rw [hAuth] at hcAuth
    cases hcReq; cases hcAuth
    exact hNe rfl
  · rfl

/-- `SystemAdmin`, `SecurityGuard`, and `TaLabAssistant` are strictly denied booking creation. -/
theorem non_booking_roles_denied
    (r : RoomRecord) (u : UserPrincipal) (req : BookingRequestSpec)
    (hRole : u.role = .SystemAdmin ∨ u.role = .SecurityGuard ∨ u.role = .TaLabAssistant) :
    admitBooking r u req = .Deny := by
  unfold admitBooking
  rcases hRole with hR | hR | hR <;>
    cases req.purpose <;>
    simp [hR]

/-! ### 2. Two-Stage Club Approval & Separation of Duties (SoD) -/

/-- Stage-1 Club Endorsement gate (`UnionOfficer` or `StudentAffairs` only, no self-endorsement). -/
def canEndorseClubBooking (endorser : UserPrincipal) (requesterId : Nat) : Decision :=
  if endorser.userId == requesterId then
    .Deny
  else if endorser.role == .UnionOfficer || endorser.role == .StudentAffairs then
    .Permit
  else
    .Deny

/-- Stage-2 Booking Approval gate respecting:
    1. Strict 3-way SoD: `approver ≠ requester` and (for club events) `approver ≠ endorser`.
    2. `SystemAdmin`, `UnionOfficer`, `StudentAffairs`, and `SecurityGuard` never stage-2 approve.
    3. Endorsement prerequisite: `ClubEvent` cannot be approved without an explicit `some endorserId`.
    4. Realistic HUST building-tier approval authority (`#175`):
       - `ManagedBuilding` (`C7/B1/D8`): `BuildingManager` scoped to that exact building,
         or `AcademicAffairs` (make-up classes).
       - `LibraryTqb` (`TQB`): `LibraryManager` (TQB study rooms).
       - `FacilitiesDirect` (`D3/D5/D7/D9/TC/...`): `FacilitiesManager` (Ban CSVC) for Club &
         Make-up bookings, or `AcademicAffairs` for Make-up classes. -/
def canApproveBooking
    (approver : UserPrincipal)
    (requesterId : Nat)
    (purpose : BookingPurpose)
    (endorserIdOpt : Option Nat)
    (building : HustBuilding) : Decision :=
  if approver.userId == requesterId then
    .Deny
  else if approver.role == .SystemAdmin || approver.role == .SecurityGuard ||
          approver.role == .UnionOfficer || approver.role == .StudentAffairs then
    .Deny
  else
    let sodOk : Bool :=
      match purpose with
      | .ClubEvent =>
        match endorserIdOpt with
        | some eid => approver.userId != eid
        | none => false
      | .TqbGroupStudy | .MakeupClass => true
    if !sodOk then
      .Deny
    else
      match building.tier, purpose with
      | .LibraryTqb, .TqbGroupStudy =>
        if approver.role == .LibraryManager then .Permit else .Deny
      | .LibraryTqb, _ =>
        .Deny
      | .ManagedBuilding, .ClubEvent =>
        if approver.role == .BuildingManager && approver.managedBuilding == some building then
          .Permit
        else
          .Deny
      | .ManagedBuilding, .MakeupClass =>
        if (approver.role == .BuildingManager && approver.managedBuilding == some building) ||
           approver.role == .AcademicAffairs then
          .Permit
        else
          .Deny
      | .ManagedBuilding, .TqbGroupStudy => .Deny
      | .FacilitiesDirect, .ClubEvent =>
        if approver.role == .FacilitiesManager then .Permit else .Deny
      | .FacilitiesDirect, .MakeupClass =>
        if approver.role == .FacilitiesManager || approver.role == .AcademicAffairs then
          .Permit
        else
          .Deny
      | .FacilitiesDirect, .TqbGroupStudy => .Deny

/-- Full two-stage approval validation for a `ClubEvent` booking. -/
def validateTwoStageClubApproval
    (requester endorser approver : UserPrincipal)
    (building : HustBuilding) : Decision :=
  if canEndorseClubBooking endorser requester.userId == .Permit &&
     canApproveBooking approver requester.userId .ClubEvent (some endorser.userId) building == .Permit then
    .Permit
  else
    .Deny

/-- **Two-Stage Separation of Duties Theorem**:
    Whenever a two-stage club booking approval succeeds, all three actors are
    strictly pairwise distinct:
    `endorserId ≠ requesterId`, `approverId ≠ requesterId`, and `endorserId ≠ approverId`. -/
theorem two_stage_club_sod
    (requester endorser approver : UserPrincipal)
    (building : HustBuilding)
    (hPermit : validateTwoStageClubApproval requester endorser approver building = .Permit) :
    endorser.userId ≠ requester.userId ∧
    approver.userId ≠ requester.userId ∧
    endorser.userId ≠ approver.userId := by
  unfold validateTwoStageClubApproval at hPermit
  split at hPermit
  · rename_i hBoth
    simp only [Bool.and_eq_true, beq_iff_eq] at hBoth
    obtain ⟨hEnd, hApp⟩ := hBoth
    have hER : endorser.userId ≠ requester.userId := by
      intro hEq
      unfold canEndorseClubBooking at hEnd
      simp [hEq] at hEnd
    have hAR : approver.userId ≠ requester.userId := by
      intro hEq
      unfold canApproveBooking at hApp
      simp [hEq] at hApp
    have hEA : endorser.userId ≠ approver.userId := by
      intro hEq
      unfold canApproveBooking at hApp
      simp [hEq] at hApp
    exact ⟨hER, hAR, hEA⟩
  · cases hPermit

/-- Unendorsed club events can NEVER be stage-2 approved. -/
theorem club_event_unendorsed_always_denied
    (approver : UserPrincipal) (requesterId : Nat) (building : HustBuilding) :
    canApproveBooking approver requesterId .ClubEvent none building = .Deny := by
  unfold canApproveBooking
  split
  · rfl
  · split
    · rfl
    · simp

/-- Stage-1 endorsers (`UnionOfficer`, `StudentAffairs`) and `SystemAdmin` can NEVER
    stage-2 approve any booking. -/
theorem endorser_and_sysadmin_cannot_stage2_approve
    (approver : UserPrincipal) (requesterId : Nat)
    (purpose : BookingPurpose) (endorserOpt : Option Nat) (building : HustBuilding)
    (hRole : approver.role = .UnionOfficer ∨ approver.role = .StudentAffairs ∨
             approver.role = .SystemAdmin) :
    canApproveBooking approver requesterId purpose endorserOpt building = .Deny := by
  unfold canApproveBooking
  rcases hRole with hR | hR | hR <;> simp [hR]

/-- Preventive Role-Assignment SoD: `SystemAdmin` cannot concurrently hold any
    operational room/lab allocator role. -/
def assignRoleWithSod (existingRoles : List HustRole) (newRole : HustRole) : Decision :=
  if newRole == .SystemAdmin && existingRoles.any HustRole.isOperationalAllocator then
    .Deny
  else if newRole.isOperationalAllocator && existingRoles.contains .SystemAdmin then
    .Deny
  else
    .Permit

theorem sod_sysadmin_excludes_allocator
    (existing : List HustRole) (r : HustRole)
    (hAlloc : r.isOperationalAllocator = true)
    (hMem : r ∈ existing) :
    assignRoleWithSod existing .SystemAdmin = .Deny := by
  unfold assignRoleWithSod
  have hAny : existing.any HustRole.isOperationalAllocator = true :=
    List.any_eq_true.2 ⟨r, hMem, hAlloc⟩
  simp [hAny]

/-! ### 3. Building Governance Scoping (`{C7, B1, D8}` Exclusivity) -/

/-- Assigns a `BuildingManager` (Ban QLTN) strictly iff the building belongs to `ManagedBuilding`. -/
def assignBuildingManager (b : HustBuilding) : Decision :=
  match b.tier with
  | .ManagedBuilding => .Permit
  | .LibraryTqb | .FacilitiesDirect => .Deny

/-- Assigns a `LibraryManager` strictly iff the building is `TQB`. -/
def assignLibraryManager (b : HustBuilding) : Decision :=
  match b.tier with
  | .LibraryTqb => .Permit
  | .ManagedBuilding | .FacilitiesDirect => .Deny

/-- **Building Governance Scoping Theorem**:
    `assignBuildingManager b = Permit ↔ b ∈ {C7, B1, D8}`. -/
theorem building_manager_scoping_iff (b : HustBuilding) :
    assignBuildingManager b = .Permit ↔ (b = .C7 ∨ b = .B1 ∨ b = .D8) := by
  cases b <;> decide

/-- Explicit rejection proof for standard lecture halls, workshop, and TQB library
    (`D3, D3-5, D4, D5, D6, D7, D9, TC, TQB, C1..C10, T`). -/
theorem building_manager_rejected_non_managed :
    assignBuildingManager .D3 = .Deny ∧
    assignBuildingManager .D3_5 = .Deny ∧
    assignBuildingManager .D5 = .Deny ∧
    assignBuildingManager .D7 = .Deny ∧
    assignBuildingManager .D9 = .Deny ∧
    assignBuildingManager .TC = .Deny ∧
    assignBuildingManager .TQB = .Deny ∧
    assignBuildingManager .C1 = .Deny ∧
    assignBuildingManager .C2 = .Deny ∧
    assignBuildingManager .T = .Deny := by
  decide

theorem library_manager_scoping_iff (b : HustBuilding) :
    assignLibraryManager b = .Permit ↔ b = .TQB := by
  cases b <;> decide

/-! ### 4. Lab Access Approval (No Safety Briefing) & Zero-PIN Security Isolation -/

/-- Lab access exception / roster approval gate.
    BOTH `Lecturer` (assigned to that lab) AND `LabManager` (assigned to that lab)
    may approve lab access directly — with ZERO safety-briefing precondition
    and strict anti-self-approval SoD. -/
def approveLabAccess (actor : UserPrincipal) (req : LabAccessRequest) : Decision :=
  if actor.userId == req.requesterId then
    .Deny
  else if (actor.role == .Lecturer || actor.role == .LabManager) &&
          actor.assignedLabIds.contains req.labId then
    .Permit
  else
    .Deny

/-- Lab door PIN reveal gate (`RevealLabPin`).
    - `SecurityGuard`, `SystemAdmin`, `BuildingManager`, `FacilitiesManager`,
      `AcademicAffairs`, `UnionOfficer`, `StudentAffairs`, `LibraryManager`,
      `FacilitiesTech` are ALWAYS denied (fail-closed least privilege!).
    - Assigned `LabManager`, assigned `Lecturer`, or assigned `TaLabAssistant`
      may reveal their assigned lab's PIN.
    - Students/roster members may reveal ONLY when `onActiveRoster ∧ inAuthorizedWindow`
      (ZERO safety-briefing gate!). -/
def authorizeLabPinReveal (actor : UserPrincipal) (req : LabAccessRequest) : Decision :=
  match actor.role with
  | .SecurityGuard | .SystemAdmin | .BuildingManager | .FacilitiesManager
  | .AcademicAffairs | .UnionOfficer | .StudentAffairs | .LibraryManager
  | .FacilitiesTech | .SchoolOffice | .ClubOfficer =>
    .Deny
  | .LabManager | .Lecturer | .TaLabAssistant =>
    if actor.assignedLabIds.contains req.labId then .Permit else .Deny
  | .Student =>
    if req.onActiveRoster && req.inAuthorizedWindow then .Permit else .Deny

/-- **Lecturer Lab Access Approval Theorem (No Safety Briefing)**:
    Any `Lecturer` assigned to `req.labId` (and distinct from `req.requesterId`)
    is permitted to approve lab access regardless of `req.safetyBriefed`. -/
theorem lecturer_can_approve_lab_access_without_safety_briefing
    (actor : UserPrincipal) (req : LabAccessRequest)
    (hRole : actor.role = .Lecturer)
    (hAssigned : req.labId ∈ actor.assignedLabIds)
    (hSod : actor.userId ≠ req.requesterId) :
    approveLabAccess actor req = .Permit := by
  unfold approveLabAccess
  have hNe : (actor.userId == req.requesterId) = false := beq_false_of_ne hSod
  simp [hRole, hNe, hAssigned]

/-- **LabManager Lab Access Approval Theorem (No Safety Briefing)**:
    Any `LabManager` assigned to `req.labId` (and distinct from `req.requesterId`)
    is permitted to approve lab access regardless of `req.safetyBriefed`. -/
theorem lab_manager_can_approve_lab_access_without_safety_briefing
    (actor : UserPrincipal) (req : LabAccessRequest)
    (hRole : actor.role = .LabManager)
    (hAssigned : req.labId ∈ actor.assignedLabIds)
    (hSod : actor.userId ≠ req.requesterId) :
    approveLabAccess actor req = .Permit := by
  unfold approveLabAccess
  have hNe : (actor.userId == req.requesterId) = false := beq_false_of_ne hSod
  simp [hRole, hNe, hAssigned]

/-- Non-interference: `approveLabAccess` is mathematically independent of `safetyBriefed`. -/
theorem lab_access_approval_independent_of_safety_briefing
    (actor : UserPrincipal) (req : LabAccessRequest) (sb : Bool) :
    approveLabAccess actor { req with safetyBriefed := sb } = approveLabAccess actor req := by
  rfl

/-- Non-interference: `authorizeLabPinReveal` is mathematically independent of `safetyBriefed`. -/
theorem lab_pin_reveal_independent_of_safety_briefing
    (actor : UserPrincipal) (req : LabAccessRequest) (sb : Bool) :
    authorizeLabPinReveal actor { req with safetyBriefed := sb } = authorizeLabPinReveal actor req := by
  cases actor.role <;> rfl

/-- **Zero-PIN Security Isolation Theorem (SecurityGuard)**:
    `SecurityGuard` is ALWAYS denied `RevealLabPin`, even if `onActiveRoster`,
    `inAuthorizedWindow`, and `req.labId ∈ actor.assignedLabIds` all hold. -/
theorem security_guard_always_denied_reveal_lab_pin
    (actor : UserPrincipal) (req : LabAccessRequest)
    (hRole : actor.role = .SecurityGuard) :
    authorizeLabPinReveal actor req = .Deny := by
  unfold authorizeLabPinReveal
  simp [hRole]

/-- **Zero-PIN Security Isolation Theorem (SystemAdmin)**:
    `SystemAdmin` is ALWAYS denied `RevealLabPin` under fail-closed least privilege. -/
theorem system_admin_always_denied_reveal_lab_pin
    (actor : UserPrincipal) (req : LabAccessRequest)
    (hRole : actor.role = .SystemAdmin) :
    authorizeLabPinReveal actor req = .Deny := by
  unfold authorizeLabPinReveal
  simp [hRole]

/-- Combined Zero-PIN Isolation Theorem for `SecurityGuard` and `SystemAdmin`
    (plus non-lab administrative roles `BuildingManager`, `FacilitiesManager`, `AcademicAffairs`). -/
theorem zero_pin_security_isolation
    (actor : UserPrincipal) (req : LabAccessRequest)
    (hRole : actor.role = .SecurityGuard ∨ actor.role = .SystemAdmin ∨
             actor.role = .BuildingManager ∨ actor.role = .FacilitiesManager ∨
             actor.role = .AcademicAffairs) :
    authorizeLabPinReveal actor req = .Deny := by
  unfold authorizeLabPinReveal
  rcases hRole with hR | hR | hR | hR | hR <;> simp [hR]

/-! ### 5. Admin Sub-Tab Least-Privilege Isolation (`#175`) -/

/-- Authoritative Admin sub-tab visibility predicate matching `#175`. -/
def canAccessAdminTab (role : HustRole) (tab : AdminTab) : Decision :=
  match role, tab with
  | .SystemAdmin, _ => .Permit
  | .UnionOfficer, .ClubAuth => .Permit
  | .StudentAffairs, .ClubAuth => .Permit
  | .AcademicAffairs, .TimetableImport => .Permit
  | _, _ => .Deny

theorem union_and_ctsv_admin_club_auth_only (role : HustRole) (tab : AdminTab)
    (hRole : role = .UnionOfficer ∨ role = .StudentAffairs) :
    canAccessAdminTab role tab = .Permit ↔ tab = .ClubAuth := by
  rcases hRole with rfl | rfl <;> cases tab <;> decide

theorem academic_affairs_admin_timetable_import_only (tab : AdminTab) :
    canAccessAdminTab .AcademicAffairs tab = .Permit ↔ tab = .TimetableImport := by
  cases tab <;> decide

theorem audit_log_restricted_to_sysadmin (role : HustRole) :
    canAccessAdminTab role .AuditLog = .Permit ↔ role = .SystemAdmin := by
  cases role <;> decide

/-! ### 6. Deterministic 4-Tier Incident Routing Completeness & Totality -/

/-- Deterministic 4-tier HUST facility incident router:
    - `TQB` -> `ThuVienTqb` (Thư viện Tạ Quang Bửu).
    - Lab room + `LabEquipment` (outside TQB) -> `TruongLab` (Trưởng phòng Lab).
    - `ManagedBuilding` (`C7`, `B1`, `D8`) -> `BanQltn` (Ban Quản lý Tòa nhà).
    - `FacilitiesDirect` (`D3`, `D3-5`, `D4`, `D5`, `D6`, `D7`, `D9`, `TC`, `C1`..`C10`, `T`)
      -> `BanCsvc` (Ban Cơ sở vật chất directly, ZERO Ban QLTN hop). -/
def routeIncident
    (building : HustBuilding)
    (isLabRoom : Bool)
    (category : IncidentCategory) : IncidentTier :=
  match building.tier with
  | .LibraryTqb => .ThuVienTqb
  | .ManagedBuilding =>
    if isLabRoom && category == .LabEquipment then .TruongLab else .BanQltn
  | .FacilitiesDirect =>
    if isLabRoom && category == .LabEquipment then .TruongLab else .BanCsvc

/-- **4-Tier Incident Routing Completeness & Totality Theorem**:
    Every `(building, isLabRoom, category)` tuple deterministically routes to
    a unique valid `IncidentTier`. -/
theorem incident_routing_total_and_unique
    (b : HustBuilding) (isLab : Bool) (cat : IncidentCategory) :
    ∃ tier : IncidentTier,
      routeIncident b isLab cat = tier ∧
      ∀ t' : IncidentTier, routeIncident b isLab cat = t' → t' = tier :=
  ⟨routeIncident b isLab cat, rfl, fun _ h => h.symm⟩

/-- Every `TQB` incident routes deterministically to `ThuVienTqb`. -/
theorem incident_routing_tqb (isLab : Bool) (cat : IncidentCategory) :
    routeIncident .TQB isLab cat = .ThuVienTqb := by
  rfl

/-- Every lab-equipment fault inside a non-TQB lab routes to `TruongLab`. -/
theorem incident_routing_lab_equipment (b : HustBuilding) (hNotTqb : b ≠ .TQB) :
    routeIncident b true .LabEquipment = .TruongLab := by
  cases b <;> first | exact absurd rfl hNotTqb | rfl

/-- Managed buildings (`C7`, `B1`, `D8`) route non-lab-equipment infrastructure faults to `BanQltn`. -/
theorem incident_routing_managed_building_infra
    (b : HustBuilding) (isLab : Bool) (cat : IncidentCategory)
    (hManaged : b = .C7 ∨ b = .B1 ∨ b = .D8)
    (hNotLabEq : ¬ (isLab = true ∧ cat = .LabEquipment)) :
    routeIncident b isLab cat = .BanQltn := by
  have hTier : b.tier = .ManagedBuilding := (HustBuilding.tier_managed_iff b).2 hManaged
  unfold routeIncident
  rw [hTier]
  cases isLab <;> cases cat <;> simp at hNotLabEq ⊢

/-- Direct-CSVC buildings (`D3, D5, D7, D9, TC, C1..C10, T`) NEVER route to `BanQltn`,
    and route all infrastructure faults directly to `BanCsvc`. -/
theorem incident_routing_facilities_direct_never_ban_qltn
    (b : HustBuilding) (isLab : Bool) (cat : IncidentCategory)
    (hDirect : b.tier = .FacilitiesDirect) :
    routeIncident b isLab cat ≠ .BanQltn := by
  unfold routeIncident
  rw [hDirect]
  cases isLab <;> cases cat <;> decide

theorem incident_routing_facilities_direct_infra
    (b : HustBuilding) (isLab : Bool) (cat : IncidentCategory)
    (hDirect : b.tier = .FacilitiesDirect)
    (hNotLabEq : ¬ (isLab = true ∧ cat = .LabEquipment)) :
    routeIncident b isLab cat = .BanCsvc := by
  unfold routeIncident
  rw [hDirect]
  cases isLab <;> cases cat <;> simp at hNotLabEq ⊢

/-- Surjectivity: every one of the 4 incident handler tiers is reachable by a real HUST scenario. -/
theorem incident_routing_all_four_tiers_reachable (t : IncidentTier) :
    ∃ (b : HustBuilding) (isLab : Bool) (cat : IncidentCategory),
      routeIncident b isLab cat = t := by
  cases t with
  | BanQltn => exact ⟨.C7, false, .Ac, rfl⟩
  | ThuVienTqb => exact ⟨.TQB, false, .WifiNetwork, rfl⟩
  | TruongLab => exact ⟨.B1, true, .LabEquipment, rfl⟩
  | BanCsvc => exact ⟨.D5, false, .Projector, rfl⟩

/-! ### Non-Vacuity Witnesses (Executable Sanity Theorems) -/

theorem witness_student_tqb_permitted :
    admitBooking
      ⟨501, .TQB, .TqbGroupStudy, .Available, true, 10⟩
      ⟨1001, .Student, false, none, [], none⟩
      ⟨1, 1001, .TqbGroupStudy, none, 5, 4⟩ = .Permit := by
  decide

theorem witness_club_officer_permitted :
    admitBooking
      ⟨201, .D5, .Classroom, .Available, true, 80⟩
      ⟨1002, .ClubOfficer, true, some 42, [], none⟩
      ⟨2, 1002, .ClubEvent, some 42, 60, 1⟩ = .Permit := by
  decide

theorem witness_two_stage_club_approval_permitted :
    validateTwoStageClubApproval
      ⟨1002, .ClubOfficer, true, some 42, [], none⟩
      ⟨2001, .UnionOfficer, false, none, [], none⟩
      ⟨3001, .BuildingManager, false, none, [], some .C7⟩
      .C7 = .Permit := by
  decide

end OufmSpec
