/-
  OufmSpec.Types
  Canonical algebraic domain types for Online University Facilities Management (HUST).
  Zero-Mathlib, self-contained Lean 4.36.0 specification.
-/

namespace OufmSpec

/-- Canonical 15-role HUST institutional RBAC taxonomy (covering all 14 role-matrix groups
    in `#175` and matching PostgreSQL `public.hust_role` 1-to-1). -/
inductive HustRole where
  | Student
  | ClubOfficer
  | UnionOfficer
  | StudentAffairs
  | Lecturer
  | TaLabAssistant
  | LabManager
  | SchoolOffice
  | LibraryManager
  | BuildingManager
  | SecurityGuard
  | FacilitiesTech
  | FacilitiesManager
  | AcademicAffairs
  | SystemAdmin
deriving Repr, DecidableEq

namespace HustRole

/-- Complete enumeration of all 15 canonical HUST roles. -/
def all : List HustRole :=
  [ .Student, .ClubOfficer, .UnionOfficer, .StudentAffairs,
    .Lecturer, .TaLabAssistant, .LabManager, .SchoolOffice,
    .LibraryManager, .BuildingManager, .SecurityGuard,
    .FacilitiesTech, .FacilitiesManager, .AcademicAffairs,
    .SystemAdmin ]

theorem all_length : all.length = 15 := by
  decide

theorem mem_all (r : HustRole) : r ∈ all := by
  cases r <;> simp [all]

/-- Operational room/lab allocator roles that are SoD-mutually-exclusive with `SystemAdmin`. -/
def isOperationalAllocator : HustRole → Bool
  | .AcademicAffairs | .BuildingManager | .LibraryManager | .LabManager => true
  | _ => false

theorem systemAdmin_not_allocator : HustRole.SystemAdmin.isOperationalAllocator = false := by
  decide

end HustRole

/-- 3-tier HUST physical building governance taxonomy.
    - `ManagedBuilding`: `C7`, `B1`, `D8` (governed by Ban QLTN).
    - `LibraryTqb`: `TQB` (governed by Thư viện Tạ Quang Bửu).
    - `FacilitiesDirect`: `D3`, `D3-5`, `D4`, `D5`, `D6`, `D7`, `D9`, `TC`, `C1`..`C10`, `T`
      (direct Ban CSVC governance, zero Ban QLTN hop). -/
inductive BuildingTier where
  | ManagedBuilding
  | LibraryTqb
  | FacilitiesDirect
deriving Repr, DecidableEq

/-- Canonical HUST academic buildings on the Hai Bà Trưng campus. -/
inductive HustBuilding where
  | C7
  | B1
  | D8
  | TQB
  | D3
  | D3_5
  | D4
  | D5
  | D6
  | D7
  | D9
  | TC
  | C1
  | C2
  | C3
  | C4
  | C5
  | C9
  | C10
  | T
deriving Repr, DecidableEq

/-- Campus pedestrian zone partition across public road boundaries
    (Phố Trần Đại Nghĩa separates `WestMain` from `EastB`;
     Đường Lê Thanh Nghị separates `SouthT` from the main/east campus). -/
inductive CampusZone where
  | WestMain   -- C1..C10, D3..D9, TQB (West of Trần Đại Nghĩa)
  | EastB      -- B1, TC (East of Trần Đại Nghĩa, North of Lê Thanh Nghị)
  | SouthT     -- T workshop block (South across Lê Thanh Nghị)
deriving Repr, DecidableEq

namespace HustBuilding

/-- Authoritative mapping from each HUST building to its governance tier. -/
def tier : HustBuilding → BuildingTier
  | .C7 | .B1 | .D8 => .ManagedBuilding
  | .TQB => .LibraryTqb
  | .D3 | .D3_5 | .D4 | .D5 | .D6 | .D7 | .D9 | .TC
  | .C1 | .C2 | .C3 | .C4 | .C5 | .C9 | .C10 | .T => .FacilitiesDirect

/-- Spatial zone of each HUST building for road-crossing penalty classification. -/
def zone : HustBuilding → CampusZone
  | .B1 | .TC => .EastB
  | .T => .SouthT
  | _ => .WestMain

/-- Complete enumeration of modeled HUST academic buildings. -/
def all : List HustBuilding :=
  [ .C7, .B1, .D8, .TQB, .D3, .D3_5, .D4, .D5, .D6, .D7, .D9, .TC,
    .C1, .C2, .C3, .C4, .C5, .C9, .C10, .T ]

theorem mem_all (b : HustBuilding) : b ∈ all := by
  cases b <;> simp [all]

theorem tier_managed_iff (b : HustBuilding) :
    b.tier = .ManagedBuilding ↔ b = .C7 ∨ b = .B1 ∨ b = .D8 := by
  cases b <;> decide

theorem tier_library_iff (b : HustBuilding) :
    b.tier = .LibraryTqb ↔ b = .TQB := by
  cases b <;> decide

end HustBuilding

/-- Functional room classification. -/
inductive RoomKind where
  | Classroom
  | LectureHall
  | Lab
  | TqbGroupStudy
  | Auditorium
  | Workshop
deriving Repr, DecidableEq

/-- Live operational status of a room. -/
inductive RoomStatus where
  | Available
  | Degraded
  | Maintenance
  | Closed
deriving Repr, DecidableEq

/-- Permitted booking purpose workflows in OUFM. -/
inductive BookingPurpose where
  | TqbGroupStudy
  | ClubEvent
  | MakeupClass
deriving Repr, DecidableEq

/-- Lifecycle states of a room booking request. -/
inductive BookingStatus where
  | PendingEndorsement
  | PendingApproval
  | Approved
  | Rejected
  | Cancelled
  | CheckedIn
  | NoShowReleased
deriving Repr, DecidableEq

namespace BookingStatus

/-- Terminal booking states admit no further transitions. -/
def isTerminal : BookingStatus → Bool
  | .Rejected | .Cancelled | .NoShowReleased => true
  | .PendingEndorsement | .PendingApproval | .Approved | .CheckedIn => false

/-- Booking statuses that actively occupy a room slot on the temporal plane. -/
def occupiesSlot : BookingStatus → Bool
  | .Approved | .CheckedIn => true
  | _ => false

theorem terminal_does_not_occupy (s : BookingStatus) (h : s.isTerminal = true) :
    s.occupiesSlot = false := by
  cases s <;> simp [isTerminal, occupiesSlot] at h ⊢

end BookingStatus

/-- Physical facility equipment categories for incident reporting. -/
inductive IncidentCategory where
  | Projector
  | Ac
  | Lighting
  | DeskChair
  | AudioMic
  | WhiteboardChalk
  | LabEquipment
  | SmartLock
  | WifiNetwork
  | Electrical
deriving Repr, DecidableEq

/-- Deterministic 4-tier HUST incident routing unit. -/
inductive IncidentTier where
  | BanQltn      -- Ban Quản lý Tòa nhà (C7, B1, D8)
  | ThuVienTqb   -- Thư viện Tạ Quang Bửu (TQB)
  | TruongLab    -- Trưởng phòng Lab (lab equipment faults)
  | BanCsvc      -- Ban Cơ sở vật chất (direct for D3/D5/D7/D9/TC/...)
deriving Repr, DecidableEq

/-- Administrative panel sub-tabs governed by strict least-privilege RBAC (`#175`). -/
inductive AdminTab where
  | Rbac
  | ClubAuth
  | TimetableImport
  | AuditLog
deriving Repr, DecidableEq

/-- Fail-closed binary policy decision. -/
inductive Decision where
  | Permit
  | Deny
deriving Repr, DecidableEq

/-- Validated non-empty half-open minute interval `[startMin, endMin)` with `startMin < endMin`. -/
structure MinuteRange where
  startMin : Nat
  endMin : Nat
  valid : startMin < endMin
deriving Repr

namespace MinuteRange

/-- Smart constructor enforcing `startMin < endMin`. -/
def mk? (s e : Nat) : Option MinuteRange :=
  if h : s < e then some ⟨s, e, h⟩ else none

/-- Duration in minutes (guaranteed strictly positive). -/
def duration (r : MinuteRange) : Nat :=
  r.endMin - r.startMin

theorem duration_pos (r : MinuteRange) : 0 < r.duration := by
  unfold duration
  have := r.valid
  omega

/-- Whether the interval lies within a 24-hour clock day `[0, 1440]`. -/
def withinDay (r : MinuteRange) : Prop :=
  r.endMin ≤ 1440

@[ext]
theorem ext {a b : MinuteRange} (hs : a.startMin = b.startMin) (he : a.endMin = b.endMin) :
    a = b := by
  cases a
  cases b
  simp only [mk.injEq]
  exact ⟨hs, he⟩

instance : DecidableEq MinuteRange := fun a b =>
  if hs : a.startMin = b.startMin then
    if he : a.endMin = b.endMin then
      isTrue (MinuteRange.ext hs he)
    else
      isFalse (fun h => he (congrArg MinuteRange.endMin h))
  else
    isFalse (fun h => hs (congrArg MinuteRange.startMin h))

end MinuteRange

end OufmSpec
