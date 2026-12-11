# OUFM PostgreSQL 18.7 Database Schema

This document documents the relational schema, enums, integrity constraints, `btree_gist` exclusion guarantees, `FORCE ROW LEVEL SECURITY` policies, and security views defined across `migrations/0001_extensions_and_enums.sql` through `migrations/0009_incident_room_authorization.sql`.

---

## 1. Extensions & Migration Order

PostgreSQL `18.7` runs on `127.0.0.1:5440` (database `bkspace_dev`, UTF-8, `scram-sha-256`, UTC session timezone) with two required extensions:

- `btree_gist` — enables composite scalar + range GiST exclusion indexes (`room_id WITH =, time_range WITH &&`).
- `pgcrypto` — provides `gen_random_uuid()` and `gen_random_bytes(16)` for room QR tokens.

Migrations execute in strict lexical order:

1. `0001_extensions_and_enums.sql` — Extensions & 17 domain enum types.
2. `0002_hust_org_campus_catalog.sql` — Units, majors, buildings, walking times, rooms, labs, clubs, lecturers.
3. `0003_users_rbac_iga.sql` — Users, scoped `user_role_assignments`, `enforce_ura_invariants()` trigger, `user_sessions`.
4. `0004_timetable_and_bookings.sql` — `tkb_schedules`, `booking_requests`, `room_allocations` (with GiST exclusion).
5. `0005_lab_vault_and_incidents.sql` — Encrypted lab credentials, roster, exception requests, immutable reveal audit, incidents, security door checks.
6. `0006_audit_rls_and_notify.sql` — `audit_log`, `actor_has_role()`, `v_security_daily_door_roster`, `bkspace_app` least-privilege grants, `FORCE RLS`, `LISTEN/NOTIFY` triggers.
7. `0007_oufm_upgrades.sql` — `system_active_term` singleton, `rooms_labs_never_bookable`, `br_sod_endorser_ne_reviewer`, safety-briefing removal, and updated RLS policies.
8. `0008_lab_and_role_authorization.sql` — Evaluates individual lab exception windows and scopes lab role administration and door-roster visibility.
9. `0009_incident_room_authorization.sql` — Records triage confirmation and room status before incident impact.

---

## 2. Domain Enums (`0001_extensions_and_enums.sql`)

| Enum Type | Values |
| :--- | :--- |
| `hust_role` (15) | `student`, `club_officer`, `union_officer`, `lecturer`, `ta_lab_assistant`, `lab_manager`, `school_office`, `library_manager`, `building_manager`, `facilities_tech`, `facilities_manager`, `academic_affairs`, `student_affairs`, `security_guard`, `system_admin` |
| `building_governance_tier` (4) | `standard_lecture_hall`, `governed_smart_building`, `specialized_lab_building`, `library_complex` |
| `room_kind` (8) | `classroom`, `lecture_hall`, `lab`, `workshop`, `tqb_group_study`, `auditorium`, `sports`, `meeting` |
| `room_status` (4) | `available`, `degraded`, `maintenance`, `closed` |
| `booking_purpose` (7) | `tqb_group_study`, `club_event`, `makeup_class`, `lab_session`, `seminar`, `exam`, `maintenance_block` |
| `booking_status` (7) | `pending_endorsement`, `pending_approval`, `approved`, `rejected`, `cancelled`, `checked_in`, `no_show_released` |
| `allocation_status` (5) | `active`, `checked_in`, `no_show_released`, `cancelled`, `completed` |
| `incident_category` (10) | `projector`, `ac`, `lighting`, `desk_chair`, `audio_mic`, `whiteboard_chalk`, `lab_pc_rig`, `smart_lock`, `wifi_network`, `electrical` |
| `incident_severity` (4) | `low`, `medium`, `high`, `critical` |
| `incident_status` (6) | `open`, `triaged`, `in_progress`, `escalated_csvc`, `resolved`, `closed` |
| `incident_handler_tier` (4) | `building_manager`, `lab_manager`, `facilities_manager`, `library_manager` |
| `lab_exception_status` (6) | `pending_sponsor`, `pending_lab_manager`, `approved`, `rejected`, `cancelled`, `expired` |
| `library_zone` (4) | `tqb_group_study`, `tqb_multimedia`, `tqb_auditorium_f10`, `tqb_all` |
| `maintenance_trade` (7) | `electrical`, `hvac_ac`, `av_projector`, `furniture_civil`, `network_wifi`, `smart_lock_security`, `all_trades` |
| `unit_kind` (7) | `school`, `faculty`, `research_institute`, `admin_department`, `service_unit`, `business_unit`, `student_union` |
| `smart_lock_provider` (4) | `ttlock_gateway`, `zkteco_push`, `hid_osdp`, `manual_keypad` |
| `lab_security_level` (3) | `standard_pc_lab`, `restricted_research_lab`, `hazmat_electrical_lab` |
| `audit_outcome` (4) | `success`, `denied`, `conflict`, `error` |

---

## 3. Core Tables & Views

### 3.1 Campus & Organizational Catalog (`0002`)

| Object | Seeded Scale | Key Columns & Purpose |
| :--- | :---: | :--- |
| `public.units` | `40` | HUST schools, faculties, institutes, admin/service units; includes `tkb_unit_name` for `.xlsx` unit mapping. |
| `public.majors` | `68` | Active 2026 academic majors linked to `units(id)`. |
| `public.buildings` | `51` | Physical buildings with `governance_tier`, `has_building_manager`, OSM `(lat, lng, osm_way_id)`, `floors`, `has_elevator`. |
| `public.building_walk_times` | `1,275` | Precomputed unordered pairs `(from_building_id, to_building_id, distance_meters, walk_minutes)`. |
| `public.v_building_walk_times_symmetric` | View | Bidirectional union of `building_walk_times` for symmetric lookups. |
| `public.rooms` | `537` | Campus rooms with `kind`, `capacity`, `effective_capacity`, `min_group_size`, `equipment` JSONB, `status`, `lock_key` (`BIGSERIAL UNIQUE`), `qr_hmac_token`, `is_bookable`. |
| `public.labs` | `59` | Computer & research labs (`1:1` with `rooms(id)`), `security_level`, `smart_lock_provider`, `requires_safety_briefing DEFAULT FALSE`, `pin_reveal_lead_minutes`/`trail_minutes` (`15`), `auto_rotate_on_revocation DEFAULT TRUE`, `lock_key`. |
| `public.student_clubs` | `61` | Official HUST clubs/societies (`parent_union`, `is_university_level`, `standing_score`). |
| `public.lecturers` | `1,437` | `1,168` synthetic named faculty + `269` department pools (`source_kind`, `assigned_section_count`, optional `user_id`). |

### 3.2 Identity, RBAC & Sessions (`0003`)

- **`public.users`:** Lowercase email uniqueness, Argon2id `password_hash`, `student_or_staff_id`, `primary_role`, `unit_id`, `is_demo_account`, `reliability_score ∈ [0, 1]`.
- **`public.user_role_assignments`:** Single authoritative temporal RBAC/ABAC table (`user_id`, `role`, `campus_code`, `building_id`, `school_id`, `lab_id`, `club_id`, `library_zone`, `trade_scope`, `valid_from`, `valid_until`, `grant_source`, `revoked_at`, `revoked_by`).
- **`public.user_sessions`:** Server-side opaque sessions storing strictly `token_sha256 BYTEA(32)`, `csrf_secret`, `ip_hash BYTEA(32)`, `user_agent_hash BYTEA(32)`, `expires_at`, and `revoked_at`. Zero cached role snapshots.

### 3.3 Single-Term Timetable & Bookings (`0004`, `0007`)

- **`public.system_active_term` (`0007`):** Singleton enforcing one active semester across the platform:
  ```sql
  id BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id),
  term_code TEXT NOT NULL DEFAULT '20261',
  source_filename TEXT,
  row_count INT NOT NULL DEFAULT 0,
  imported_by UUID REFERENCES public.users(id),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
  ```
- **`public.tkb_schedules`:** Active-term timetable rows (`14,106` seeded rows for term `20261`), indexed by `(building_code, day_of_week)`, `(room_id, day_of_week)`, `course_code`, `class_code`, and `GIN (weeks)`.
- **`public.booking_requests`:** Workflow requests storing half-open `time_range TSTZRANGE`, `member_mssvs TEXT[]`, `club_id`, `requires_endorsement`, `endorsed_by`/`endorsed_at`, `reviewed_by`/`reviewed_at`, `checkin_qr_token`, and `status`.
- **`public.room_allocations`:** Committed active/checked-in room occupancy slots linked to `booking_requests` and optional fault relocation metadata (`relocated_from_room_id`, `relocation_incident_id`).

### 3.4 Lab Vault, Incidents, Security & Audit (`0005`, `0006`, `0008`, `0009`)

- **`public.lab_door_credentials`:** Stores strictly ciphertext envelopes: `encrypted_dek BYTEA(48)`, `dek_nonce BYTEA(12)`, `encrypted_pin BYTEA(20..64)`, `pin_nonce BYTEA(12)`, `kek_id`, `pin_dedup_hmac BYTEA(32)`, `valid_from`, `valid_until`, `is_active`, `hardware_sync_status`. Partial unique index `uq_ldc_active_primary_per_lab` guarantees at most one active primary credential per lab.
- **`public.lab_access_roster`:** Active/revoked lab membership (`course_enrollment | research_member | approved_exception | lab_staff`) with partial unique index `uq_lar_active_lab_user`.
- **`public.lab_exception_requests`:** After-hours or non-enrolled lab entry requests with `time_range TSTZRANGE` and SoD checks.
- **`public.lab_credential_reveal_audit`:** Strictly append-only log (`trg_lab_reveal_audit_immutable`) recording every reveal and every denial with `watermark_nonce` and `ip_hash`.
- **`public.facility_incidents`:** Fault tickets with `assigned_tier`, `assigned_trade`, `duplicate_count`, `sla_due_at`, `auto_degraded_room`, `blocks_room`, `room_impact_confirmed`, `reported_via_qr`, and partial active dedup index `idx_fi_dedup_active`.
- **`public.security_door_checks`:** Guard patrol receipts (`unlocked | locked | patrol_ok | issue_flagged`).
- **`public.audit_log`:** Strictly append-only (`trg_audit_log_immutable`) keyed HMAC-SHA256 chain (`seq BIGSERIAL PRIMARY KEY`, `prev_hash BYTEA(32)`, `entry_hash BYTEA(32)`, `key_id`, `payload JSONB`).

---

## 4. Key Integrity Constraints & Triggers

| Constraint / Trigger | Table | Enforced Invariant |
| :--- | :--- | :--- |
| `buildings_no_bm_on_std_or_library` | `buildings` | `NOT (has_building_manager = TRUE AND governance_tier IN ('standard_lecture_hall', 'library_complex'))` |
| `rooms_labs_never_bookable` | `rooms` | `kind <> 'lab' OR is_bookable = FALSE` (enforces 0 bookable labs at DB level) |
| `ura_scope_shape` | `user_role_assignments` | Requires exact scope FK per role (e.g. `building_manager` -> `building_id`, `club_officer` -> `club_id`, `lab_manager` -> `lab_id`, `library_manager` -> `library_zone`, `facilities_tech` -> `trade_scope`) |
| `trg_enforce_ura_invariants` (`23514`) | `user_role_assignments` | Rejects `building_manager` outside `{C7, B1, D8}` (`has_building_manager = TRUE`), restricts `library_manager` to `library_complex`, and blocks `system_admin` from holding any operational allocator role |
| `br_canonical_half_open` & `ra_canonical_half_open` | `booking_requests`, `room_allocations` | `NOT isempty(time_range) AND lower_inc(time_range) AND NOT upper_inc(time_range)` (`[start, end)`) |
| `br_sod_endorser` / `br_sod_reviewer` / `br_sod_endorser_ne_reviewer` | `booking_requests` | Strict 3-way SoD: `requester_id`, `endorsed_by`, and `reviewed_by` must be pairwise distinct |
| `br_tqb_member_count` | `booking_requests` | `purpose <> 'tqb_group_study' OR cardinality(member_mssvs) BETWEEN 3 AND 8` |
| `br_approved_requires_endorsement` | `booking_requests` | `NOT (requires_endorsement = TRUE AND status = 'approved' AND endorsed_by IS NULL)` |
| `no_overlapping_active_room_allocations` (`23P01`) | `room_allocations` | `EXCLUDE USING gist (room_id WITH =, time_range WITH &&) WHERE (status IN ('active', 'checked_in'))` |
| `lex_sponsor_not_self` / `lex_reviewer_not_self` | `lab_exception_requests` | Requester cannot sponsor or review their own lab exception |
| `trg_audit_log_immutable` / `trg_lab_reveal_audit_immutable` (`42501`) | `audit_log`, `lab_credential_reveal_audit` | `BEFORE UPDATE OR DELETE OR TRUNCATE` unconditionally raises `42501` |

---

## 5. `FORCE ROW LEVEL SECURITY` Policy Matrix

Runtime role `bkspace_app` is `NOSUPERUSER NOBYPASSRLS`. All 7 tables below have `ENABLE ROW LEVEL SECURITY` + `FORCE ROW LEVEL SECURITY`. Policies evaluate the transaction's user and role. Specific policies admit the system worker for internal tasks.

| Protected Table | `SELECT` Visibility (Across 15 `hust_role` Values) | `INSERT` Authority | `UPDATE` Authority |
| :--- | :--- | :--- | :--- |
| **`booking_requests`** | Own rows (`requester_id`); `academic_affairs`, `student_affairs`, `union_officer`, `system_admin` (all); `school_office` (unit); `club_officer` (club); `building_manager` (building); `library_manager` (`TQB`); `facilities_manager` (non-QLTN, non-TQB buildings); `lab_manager`/`ta_lab_assistant` (lab). `security_guard`: 0 rows. | Own `requester_id` with `endorsed_by/reviewed_by IS NULL`; all roles **except** `system_admin` and `security_guard`. | Same scoped approvers/endorsers/owner as `SELECT` (excluding `system_admin` & `security_guard` via `WITH CHECK`). |
| **`lab_door_credentials`** | Strictly scoped `lab_manager` and `ta_lab_assistant` for `lab_id` (and `system_worker` during authorized reveal). Zero direct `SELECT` for `student`, `security_guard`, `building_manager`, or `system_admin`. | Scoped `lab_manager` for `lab_id` (and `system_worker`). | Scoped `lab_manager` for `lab_id` (and `system_worker`). |
| **`lab_access_roster`** | Own rows (`user_id`); scoped `lab_manager`/`ta_lab_assistant`; `lecturer`, `school_office`, `academic_affairs`, `system_admin`. | Scoped `lab_manager`/`ta_lab_assistant`, lab/unit `lecturer`, or unit `school_office`. | Scoped `lab_manager`/`ta_lab_assistant`, lab/unit `lecturer`, or unit `school_office`. |
| **`lab_exception_requests`** | Own rows (`requester_id`), `sponsor_lecturer_id`, scoped `lab_manager`/`ta_lab_assistant`, lab/unit `lecturer`, unit `school_office`, building `building_manager`, `academic_affairs`, `system_admin`. | Own `requester_id` with `reviewed_by IS NULL`; explicitly blocks `security_guard`. | `requester_id`, `sponsor_lecturer_id`, scoped `lab_manager`, lab/unit `lecturer`, unit `school_office`. |
| **`facility_incidents`** | `reporter_id`, `assigned_to`, `facilities_manager`, `facilities_tech`, `academic_affairs`, `school_office`, `system_admin`, building-scoped `building_manager`/`security_guard`, lab-scoped `lab_manager`/`ta_lab_assistant`, `library_manager` (TQB tier). | Any authenticated user (`reporter_id = ctx_user_id()`). | `facilities_manager`, `academic_affairs`, trade-matched `facilities_tech`, building `building_manager`, lab `lab_manager`/`ta_lab_assistant`, `library_manager` (TQB); `WITH CHECK` blocks `student` & `security_guard`. |
| **`user_role_assignments`** | Own grants; system admin; school office for lab roles in its school; student affairs and union officers for club roles; system authentication context. | System admin; school office for lab roles in its school; student affairs and union officers for club roles; system worker. | Same scoped authority as insert. |
| **`audit_log`** | Strictly `system_admin` (and `system_worker`). | Strictly `system_worker` via `append_audit_in_tx()`. | **Prohibited** (`REVOKE` + immutable trigger). |

---

## 6. PIN-Free Security View: `v_security_daily_door_roster`

Defined with `WITH (security_barrier = true)` in `0006_audit_rls_and_notify.sql` and updated in `0008_lab_and_role_authorization.sql`:

- **Columns Exposed (15 columns, ZERO credential/PIN fields):** `allocation_id`, `building_id`, `building_code`, `room_id`, `room_code`, `activity_title`, `schedule_kind`, `open_at`, `close_at`, `pic_name`, `pic_email`, `is_after_hours`, `entry_source`, `latest_check_action`, `latest_checked_at`.
- **Union Composition:**
  1. Active/checked-in `public.room_allocations` (`entry_source = 'allocation'`), computing `is_after_hours` in `Asia/Ho_Chi_Minh` (`>= 18:00` or Saturday/Sunday `ISODOW IN (6, 7)`), laterally joined to the latest `security_door_checks` receipt. Visible to `security_guard`, `building_manager`, `academic_affairs`, `facilities_manager`, `library_manager`, and `system_admin` (building-scoped via `actor_has_role`).
  2. Approved `public.lab_exception_requests` (`entry_source = 'lab_exception'`, `allocation_id = NULL`), laterally joined to recent room door checks (`>= lower(time_range) - 2 hours`). Visible to `security_guard`, `building_manager`, `lab_manager`, `facilities_manager`, and `system_admin` — surfacing authorized after-hours lab presence for physical building patrol **without ever joining `lab_door_credentials`**.
