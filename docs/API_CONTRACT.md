# OUFM REST & SSE API Contract (`/api/v1/*`)

Authoritative HTTP & Server-Sent Events contract for **Online University Facilities Management (OUFM — HUST)**, grounded directly in `crates/bk-server/src/lib.rs`, `middleware.rs`, `error.rs`, and `handlers/*.rs`.

- **Base URL:** Same-origin `/api/v1/*` on `http://127.0.0.1:8080` (or Vite dev proxy `http://127.0.0.1:5173`).
- **Timestamps & Dates:** RFC 3339 UTC (`"2026-09-21T02:00:00Z"`); campus calendar dates `YYYY-MM-DD` in ICT (`Asia/Ho_Chi_Minh`, `UTC+07:00`); minute-of-day integers `0..=1440`.

---

## 1. Authentication, Cookie, CSRF & Error Conventions

### Session & CSRF Rules

- **Session Cookie:** `bkspace_sid` (`HttpOnly; SameSite=Strict; Path=/; Max-Age=<ttl>`, plus `; Secure` when HTTPS/production). Raw 256-bit opaque token; PostgreSQL stores only `SHA-256(token)`.
- **CSRF Boundary (`csrf_boundary_middleware` + `AuthenticatedUser`):** All mutating requests (`POST`, `PATCH`, `PUT`, `DELETE`) to `/api/v1/*` enforce:
  1. `Sec-Fetch-Site ∈ {same-origin, same-site, none}`,
  2. `Origin` in server allowlist (`AppConfig::allowed_origins`), and
  3. Header `X-CSRF-Token: <hex-hmac>` (returned by `/api/v1/auth/me` and `/api/v1/auth/login`) on **every** mutating endpoint except `/api/v1/auth/login`.
- **Body Limits & Timeouts:** `512 KB` JSON / `30 s` timeout by default; `10 MB` / `60 s` timeout on `POST /api/v1/admin/timetable/import`; SSE stream exempt from compression & timeout.

### Standard Error Envelope & HTTP Status Codes

Every `4xx`/`5xx` response returns `application/json` (unknown `/api/*` paths always return JSON `404`, never SPA HTML):

```json
{
  "error": {
    "code": "governance_violation",
    "message": "Human-readable Vietnamese error description",
    "pg_sqlstate": "23514",
    "details": {}
  }
}
```

| HTTP Status | Canonical `error.code` Values | Typical Trigger |
| :---: | :--- | :--- |
| **`400`** | `bad_request`, `invalid_time_range`, `validation_failed`, `invalid_multipart`, `missing_file`, `empty_upload`, `invalid_xlsx` | Malformed input, invalid time range, missing multipart boundary, bad FK (`23503`). |
| **`401`** | `unauthenticated`, `invalid_credentials` | Missing/expired/revoked `bkspace_sid` cookie or wrong login credentials. |
| **`403`** | `forbidden`, `sod_violation`, `outside_pin_window`, `csrf_invalid` | Missing role/scope, CSRF/Origin mismatch, SoD self-action, guard/admin PIN reveal, outside lab reveal window, or RLS denial (`42501`). |
| **`404`** | `not_found` | Resource or API path does not exist (or hidden by RLS). |
| **`409`** | `room_conflict`, `duplicate_assignment`, `invalid_state_transition` | Overlapping active room allocation (`btree_gist` `23P01`), duplicate unique key (`23505`), or invalid booking/exception state transition. |
| **`422`** | `governance_violation`, `sod_violation`, `endorsement_required`, `invalid_group_size`, `quota_exceeded`, `lab_not_bookable`, `invalid_xlsx_schema` | Trigger `23514` (`building_manager` on `D5`/`TQB` or `system_admin` SoD), lab booking/relocation attempt, TQB group outside `3..=8` MSSVs or `>3/week`, unendorsed club approval, or invalid/multi-term `.xlsx`. |
| **`429`** | `rate_limited` (includes `Retry-After` header) | Login GCRA (`10/min` per peer and email, plus `120/min` per peer), lab PIN reveal GCRA (`3/15 min`), Argon2 semaphore saturation, or `>8` concurrent SSE streams per user. |

---

## 2. Authoritative Endpoint Reference (`47` Hardened Routes)

> **Authentication Policy:** Zero passwordless role-switch endpoints exist in any environment. All interactive and programmatic sessions authenticate strictly through Argon2id-verified `POST /api/v1/auth/login`.

### 2.1 Health, Auth & Capabilities

| Method | Endpoint | Auth & Required Roles | CSRF | Notes / Status Codes |
| :--- | :--- | :--- | :---: | :--- |
| `GET` | `/health`, `/healthz`, `/readyz` | Public | No | Runs `SELECT 1` DB readiness probe (`200`). |
| `POST` | `/api/v1/auth/login` | Public | Exempt* | Argon2id + dummy verify; GCRA `10/min` (`429`); sets `bkspace_sid` (`200` / `401`). |
| `POST` | `/api/v1/auth/logout` | Any authenticated | Yes | Revokes session in DB, kills active SSE stream, clears cookie (`204`). |
| `GET` | `/api/v1/auth/me` | Optional auth | No | Always `200`: returns `authenticated: false` if logged out, else user + live `role_assignments` + server-computed `capabilities` + `csrf_token`. |

*\*Still subject to `Sec-Fetch-Site` and `Origin` checks.*

### 2.2 System Active Term & Excel Timetable Sync

| Method | Endpoint | Auth & Required Roles | CSRF | Notes / Status Codes |
| :--- | :--- | :--- | :---: | :--- |
| `GET` | `/api/v1/system/active-term` | Public | No | Returns singleton active `term_code`, `source_filename`, `row_count`, `updated_at`. |
| `POST` | `/api/v1/admin/timetable/import` | `academic_affairs`, `system_admin` | Yes | Accepts `multipart/form-data` (`file`) or raw binary `.xlsx` (`X-Filename`), `<= 10 MB`. Pure-Rust ZIP-bomb-capped parser; atomically replaces `tkb_schedules`, upgrades capacities upward, updates `system_active_term`, logs HMAC audit (`200` / `400` / `403` / `422`). |

### 2.3 Campus Map, Directory & Rooms

| Method | Endpoint | Auth & Required Roles | CSRF | Notes / Status Codes |
| :--- | :--- | :--- | :---: | :--- |
| `GET` | `/api/v1/campus/overview` | Any authenticated | No | Campus totals (`units`, `buildings`, `rooms`, `rooms_free_now`, `rooms_occupied_now`, `labs`, `tkb_active_sessions`, `open_incidents`, `pending_bookings`) & 4-tier summary. Query: `date`, `week`, `day_of_week`, `start_min`, `end_min`. |
| `GET` | `/api/v1/map/campus.geojson` | Any authenticated | No | Returns `application/geo+json` (`347` OSM features) with live building occupancy & incident counts injected. |
| `GET` | `/api/v1/buildings` | Any authenticated | No | Building catalog with live room/incident stats. Query: `zone`, `governance_tier`, time window. |
| `GET` | `/api/v1/buildings/{code}` | Any authenticated | No | Building detail, rooms availability, RLS-scoped open incidents, sorted `nearby_walk_times`, and `labs` (empty array for guard-only callers). |
| `GET` | `/api/v1/units` | Any authenticated | No | HUST organizational units (`40`). Query: `kind`. |
| `GET` | `/api/v1/majors` | Any authenticated | No | HUST majors (`68`). Query: `unit_code`, `q`. |
| `GET` | `/api/v1/clubs` | Any authenticated | No | Official student clubs (`61`). Query: `category`, `q`. |
| `GET` | `/api/v1/lecturers` | Any authenticated | No | Paginated synthetic lecturer directory (`page`, `page_size <= 200`, `unit_code`, `source_kind`, `q`). |
| `GET` | `/api/v1/rooms/availability` | Any authenticated | No | Binary room finder (`availability_state`: `free` \| `occupied` \| `maintenance`; `free_partial` is always `0`). Query: `date`, `week`, `day_of_week`, `start_min`, `end_min`, `building`, `kind`, `min_cap`, `q`, `only_free`, `availability`. |
| `GET` | `/api/v1/rooms/{code}/schedule` | Any authenticated | No | Room metadata, matching `tkb_entries`, active `allocations` (`-7d..+14d`), and RLS-scoped `open_incidents`. |
| `GET` | `/api/v1/tkb` | Any authenticated | No | Paginated single-term timetable browser (`page`, `page_size <= 200`, `unit`, `building`, `room`, `course`, `lecturer`, `day_of_week`, `shift`, `week`, `q`). |

### 2.4 Recommender, Bookings & Club Authorizations

| Method | Endpoint | Auth & Required Roles | CSRF | Notes / Status Codes |
| :--- | :--- | :--- | :---: | :--- |
| `POST` | `/api/v1/recommendations/rooms` | Any authenticated | Yes | Runs 5-axis Pareto-Skyline + CRITIC + Augmented Chebyshev recommender over free bookable non-lab rooms (`limit <= 50`). |
| `GET` | `/api/v1/bookings` | Any authenticated (RLS-scoped) | No | Lists visible bookings with computed action flags (`can_endorse`, `can_approve`, `can_cancel`, `can_checkin`). Query: `status`, `purpose`, `room_code`, `mine_only`. |
| `POST` | `/api/v1/bookings` | Purpose-scoped (`student`/`club_officer`/`library_manager` for `tqb_group_study`; club-authorized `club_officer` for `club_event`; `lecturer`/`school_office`/`academic_affairs` for `makeup_class`, etc.; bars `system_admin` & guard-only) | Yes | Rejects labs (`422 lab_not_bookable`). Duration `15..=720 min`. TQB requires `3..=8` distinct MSSVs & `<= 3/week` (`422`), auto-approves & inserts `room_allocations` under GiST (`201` / `409 room_conflict`). Club events start in `pending_endorsement`. |
| `POST` | `/api/v1/bookings/{id}/endorse` | `union_officer`, `student_affairs` (SoD: `≠ requester`) | Yes | Transitions `pending_endorsement -> pending_approval` (`200` / `403` / `409`). |
| `POST` | `/api/v1/bookings/{id}/approve` | 4-tier approver (`building_manager` for `C7/B1/D8`; `library_manager` for `TQB`; `academic_affairs`/`facilities_manager` for standard halls; `school_office` for unit; bars `system_admin`) | Yes | Enforces 3-way SoD (`≠ requester`, `≠ endorser`) & `requires_endorsement` (`422`), acquires room advisory lock, commits `room_allocations` (`200` / `403` / `409 room_conflict` / `422`). |
| `POST` | `/api/v1/bookings/{id}/reject` | Stage-1 endorser (if `pending_endorsement`) or Stage-2 approver | Yes | Transitions to `rejected` with `reason` (`200` / `403` / `409`). |
| `POST` | `/api/v1/bookings/{id}/cancel` | Requester, `academic_affairs`, `library_manager`, or building `building_manager` | Yes | Transitions booking and linked `room_allocations` to `cancelled` (`200` / `403` / `409`). |
| `POST` | `/api/v1/bookings/{id}/checkin` | Requester, `library_manager`, `security_guard`, or building `building_manager` | Yes | Checks an optional QR token and marks the booking and allocation checked in. Building-scoped staff are checked against the current allocation room. Callers without booking read access receive `id`, `room_code`, `status`, and `checked_in_at`. |
| `GET` | `/api/v1/admin/club-authorizations` | `union_officer`, `student_affairs`, `system_admin` | No | Lists active & revoked `club_officer` authorization grants. |
| `POST` | `/api/v1/admin/club-authorizations` | `union_officer`, `student_affairs`, `system_admin` | Yes | Grants a student `club_officer` scope for a specific club (`201` / `409 duplicate_assignment`). |
| `DELETE` | `/api/v1/admin/club-authorizations/{id}` | `union_officer`, `student_affairs`, `system_admin` | Yes | Revokes a `club_officer` authorization (`200` / `404`). |

### 2.5 Computer & Research Labs + PIN Vault

> **Isolation Rule:** All endpoints in Section 2.5 explicitly reject `security_guard` (`403 forbidden`).

| Method | Endpoint | Auth & Required Roles | CSRF | Notes / Status Codes |
| :--- | :--- | :--- | :---: | :--- |
| `GET` | `/api/v1/labs` | Authenticated (except `security_guard`) | No | Lists `59` labs with access/credential metadata; **never** returns ciphertext or plaintext PINs. Query: `building`, `unit`, `security_level`, `q`. |
| `GET` | `/api/v1/labs/{id}/roster` | Authenticated (RLS-scoped) | No | Lists active & recently revoked `lab_access_roster` rows. |
| `POST` | `/api/v1/labs/{id}/roster` | Lab `lab_manager`, `ta_lab_assistant`, lab/unit `lecturer`, unit `school_office` | Yes | Adds user (by `user_id`, `email`, or `student_or_staff_id`) to lab roster (`201`). |
| `PATCH` | `/api/v1/labs/{id}/roster/{entry_id}` | Same as `POST .../roster` | Yes | Updates roster record metadata (`200` / `404`). |
| `DELETE` | `/api/v1/labs/{id}/roster/{entry_id}` | Same as `POST .../roster` | Yes | Revokes roster access and automatically rotates the lab's AES-256-GCM PIN when `auto_rotate_on_revocation = TRUE` (`200`). |
| `POST` | `/api/v1/labs/{id}/credentials/rotate` | Lab `lab_manager`, lab/unit `lecturer` | Yes | Acquires lab advisory lock `(3, lock_key)`, revokes old primary PIN, encrypts fresh CSPRNG 6/8-digit PIN (`200`). |
| `POST` | `/api/v1/labs/{id}/credentials/reveal` | Lab `lab_manager`, `ta_lab_assistant`, lab/unit `lecturer`, or active rostered/exception user inside authorized window | Yes | Hard-denies `security_guard`, `system_admin` (`403 sod_violation`), and unrostered `building_manager`. GCRA `3 / 15 min` (`429`). Zero safety-briefing gate. Returns plaintext `pin`, `display_ttl_secs: 30`, `watermark_nonce`, `watermark_label` with `Cache-Control: no-store, private, max-age=0` and `Pragma: no-cache`. Audits every attempt. |
| `GET` | `/api/v1/labs/{id}/reveal-audit` | Lab `lab_manager`, `ta_lab_assistant`, lab/unit `lecturer`, unit `school_office`, `system_admin` | No | Chronological reveal & denial audit history (up to `100` entries, zero plaintext PINs). |
| `GET` | `/api/v1/lab-exceptions` | Authenticated (RLS-scoped) | No | Lists lab exception requests. Query: `lab_id`, `status`. |
| `POST` | `/api/v1/lab-exceptions` | Authenticated (except `security_guard`) | Yes | Submits exception request (`justification >= 8 chars`, `end_at > start_at`, `201`). |
| `POST` | `/api/v1/lab-exceptions/{id}/decide` | Lab `lab_manager`, sponsor `lecturer`, lab/unit `lecturer`, unit `school_office` (SoD: `≠ requester`) | Yes | Body `{ "decision": "approve" \| "reject", "note" }`. Approval upserts active `lab_access_roster` (`approved_exception`) and surfaces entry in `v_security_daily_door_roster` (`200` / `403` / `409`). |

### 2.6 Facility Incidents & Fault Relocation

| Method | Endpoint | Auth & Required Roles | CSRF | Notes / Status Codes |
| :--- | :--- | :--- | :---: | :--- |
| `GET` | `/api/v1/incidents` | Any authenticated (RLS-scoped) | No | Lists incidents ordered by open status & recency. Query: `status`, `severity`, `category`, `building`, `assigned_tier`, `room_code`. |
| `POST` | `/api/v1/incidents` | Any authenticated | Yes | Reports fault via `room_code` or `qr_token`. Deduplicates active 24h `(room_id, category)` tickets (`200 merged_duplicate: true`), else routes silently via 4-tier router, auto-degrades/blocks room if warranted (`201`). |
| `PATCH` | `/api/v1/incidents/{id}/status` | `facilities_manager`, `academic_affairs`, trade `facilities_tech`, building `building_manager`, lab `lab_manager`/`ta_lab_assistant`, `library_manager` (TQB) | Yes | Updates `status` (`open`, `triaged`, `in_progress`, `escalated_csvc`, `resolved`, `closed`) & `resolution_note`. Auto-restores room to `available` once zero open degrading incidents remain (`200`). |
| `POST` | `/api/v1/incidents/{id}/relocate-preview` | Any authenticated | Yes | Lists impacted active allocations and returns top-8 `fault_relocation` rooms from the 5-axis recommender. |
| `POST` | `/api/v1/incidents/{id}/relocate-commit` | Same triager roles as `PATCH .../status` | Yes | Moves an active allocation from the incident room or creates a replacement under sorted room locks and checks the teaching timetable (`200` / `409 room_conflict` / `422 lab_not_bookable`). |

A deduplicated report returns a ticket only when the reporter can read the existing ticket under the normal incident policy. Other reporters receive a receipt with `incident: null`. A triager must confirm room impact before an ordinary report can change room availability.

### 2.7 Security Watch Door Roster

| Method | Endpoint | Auth & Required Roles | CSRF | Notes / Status Codes |
| :--- | :--- | :--- | :---: | :--- |
| `GET` | `/api/v1/security/door-roster` | `security_guard`, `building_manager`, `facilities_manager`, `facilities_tech`, `academic_affairs`, `library_manager`, `lab_manager`, `system_admin` | No | Reads `v_security_daily_door_roster` (zero PINs). Query: `building_code`, `date`. |
| `POST` | `/api/v1/security/door-checks` | Same as above (excluding `lab_manager`-only) | Yes | Records `action ∈ {unlocked, locked, patrol_ok, issue_flagged}` for `room_id` & optional `allocation_id` (`201`). |

### 2.8 Admin RBAC, HMAC Audit & Real-Time SSE

| Method | Endpoint | Auth & Required Roles | CSRF | Notes / Status Codes |
| :--- | :--- | :--- | :---: | :--- |
| `GET` | `/api/v1/admin/roles` | `system_admin`, `school_office`, `student_affairs`, `union_officer` | No | Lists up to `200` scoped role assignments (RLS-filtered). |
| `POST` | `/api/v1/admin/roles` | `system_admin` (all); `school_office` (`lab_manager`/`ta_lab_assistant`); `student_affairs`/`union_officer` (`club_officer`) | Yes | Inserts into `user_role_assignments`; PostgreSQL trigger `enforce_ura_invariants()` live-rejects `building_manager` outside `{C7, B1, D8}` (`422 governance_violation`) and `system_admin` allocator conflicts (`422 sod_violation`), logging blocked attempts to `audit_log` (`201` / `403` / `422`). |
| `DELETE` | `/api/v1/admin/roles/{id}` | `system_admin`, `school_office`, `student_affairs`, `union_officer` | Yes | Sets `revoked_at` & `revoked_by` (`200` / `404`). |
| `GET` | `/api/v1/audit` | `system_admin` strictly | No | Paginated HMAC-SHA256 audit log (`page`, `page_size <= 200`, `action`, `resource_type`). |
| `GET` | `/api/v1/audit/verify` | `system_admin` strictly | No | Recomputes & verifies the entire `audit_log` HMAC chain in constant time (`valid`, `checked_count`, `head_seq`, `head_hash_hex`, `tampered_seq`, `reason`). |
| `GET` | `/api/v1/events/stream` | Any authenticated | No | Authenticated `text/event-stream` with a generic `RESYNC` signal every 20 seconds and eight streams per user. Events are `connected`, `bkspace_event`, and `revoked`. The stream closes on expiry or revocation. |
