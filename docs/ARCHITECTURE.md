# OUFM System Architecture

This document describes the 3-tier architecture, trust boundaries, transaction lifecycle, single-term timetable sync pipeline, and 4-tier facility incident routing of **Online University Facilities Management (OUFM)** for Hanoi University of Science and Technology (HUST).

---

## 1. Three-Tier Architecture Overview

OUFM separates presentation, domain policy/cryptography, and relational invariant enforcement into three strictly isolated tiers:

```mermaid
flowchart LR
    subgraph Client["Tier 1 — Thin Browser Client (web/)"]
        UI["React 19 + Vite 8 + Tailwind CSS 4"]
        Map["MapLibre GL JS 3D Campus Map"]
        RQ["TanStack Query + EventSource SSE"]
    end

    subgraph Server["Tier 2 — Rust Application Server (crates/bk-server + bk-domain)"]
        MW["Security Headers + CSRF Boundary Middleware"]
        Auth["Session & Live RBAC Resolver (Argon2id + GCRA)"]
        Dom["Pure Domain Core (bk-domain): PolicyEngine, Recommender, LabVaultCipher, AuditChainSigner, TimeSlots"]
        Xlsx["Pure-Rust ZIP/OOXML TKB Parser (xlsx.rs)"]
        SSE["Authenticated SSE Fan-Out (EventBus)"]
    end

    subgraph DB["Tier 3 — PostgreSQL 18.7 (NOBYPASSRLS bkspace_app)"]
        RLS["FORCE ROW LEVEL SECURITY (7 Sensitive Tables)"]
        GiST["btree_gist Exclusion & Check Constraints / Triggers"]
        Vault["Encrypted Lab Credentials + Append-Only HMAC Audit"]
        Notify["AFTER Triggers -> NOTIFY bkspace_events"]
    end

    UI -->|"Same-origin HTTP + HttpOnly Cookie + X-CSRF-Token"| MW
    Map -->|"GET /api/v1/map/campus.geojson"| MW
    RQ <-->|"GET /api/v1/events/stream (SSE)"| SSE
    MW --> Auth --> Dom
    Auth --> Xlsx
    Dom -->|"Transaction-local set_config(app.user_id, app.user_role)"| RLS
    Xlsx -->|"Atomic single-term transaction"| GiST
    RLS --- GiST --- Vault
    Vault --> Notify -->|"PgListener LISTEN bkspace_events"| SSE
```

### Runtime Topology

- **HTTP / SPA Server (`bkspace-server`):** Axum `0.8.9` listens on `127.0.0.1:8080` (configurable via `BIND_ADDR`), serving both `/api/v1/*` and the compiled SPA bundle from `BKSPACE_WEB_DIST` (`web/dist`) with path-traversal canonicalization (`crates/bk-server/src/spa.rs`). Unknown `/api/*` paths always return JSON `404` rather than SPA HTML.
- **Router Layer Ordering (`crates/bk-server/src/lib.rs`):**
  - Standard API + SPA routes enforce a `512 KB` JSON body limit (`DefaultBodyLimit`), `30 s` request timeout (`TimeoutLayer`), and gzip compression (`CompressionLayer`).
  - Excel upload (`POST /api/v1/admin/timetable/import`) sits in a dedicated sub-router with a `10 MB` body limit and `60 s` timeout.
  - Real-time SSE (`GET /api/v1/events/stream`) sits outside `CompressionLayer` and `TimeoutLayer` so long-lived streams flush immediately without buffering or premature timeouts.
  - All sub-routers are wrapped globally by `csrf_boundary_middleware`, `security_headers_and_meta_middleware`, and `TraceLayer`.
- **Database Cluster:** Isolated PostgreSQL `18.7` instance (`127.0.0.1:5440`, database `bkspace_dev`, runtime role `bkspace_app` with `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`). At startup, `verify_rls_role()` aborts boot if the connected role has `SUPERUSER` or `BYPASSRLS`.

---

## 2. Minimal Client Trust Principle

The browser client is treated as completely untrusted:

1. **Zero Client-Owned Role State:** The `bkspace_sid` cookie carries only a 256-bit opaque random token. PostgreSQL `user_sessions` stores `SHA-256(token)` and **never** caches role snapshots. On every authenticated request, `resolve_session_from_parts()` queries live non-revoked, time-bounded rows from `public.user_role_assignments` inside a transaction.
2. **Server-Computed Capabilities:** `GET /api/v1/auth/me` (and `POST /api/v1/auth/login`) returns `AuthCapabilitiesDto` (`allowed_workspaces`, `allowed_booking_purposes`, `allowed_admin_tabs`, and action booleans) computed strictly server-side by `compute_capabilities()` (`crates/bk-server/src/handlers/mod.rs`). UI hiding is strictly a usability aid, never a security boundary.
3. **Triple-Layer Enforcement:** Every sensitive mutation is independently verified by:
   - Rust domain logic (`bk_domain::policy::PolicyEngine`),
   - PostgreSQL `FORCE ROW LEVEL SECURITY` scoped by `set_config('app.user_id', ..., true)` and `set_config('app.user_role', ..., true)` (transaction-local so pooled connections never leak identity), and
   - Database `CHECK` constraints, `BEFORE` triggers (`enforce_ura_invariants`, `forbid_append_only_mutation`), and `btree_gist` exclusion constraints.
4. **Fail-Closed Default:** If `app.user_id` / `app.user_role` are unset, all 7 RLS-protected tables return zero rows and reject writes.

---

## 3. Request, Locking & Real-Time Event Lifecycle

### Transactional Execution & Advisory Lock Ordering

To guarantee ACID consistency without deadlocks across concurrent booking approvals, emergency relocations, lab PIN rotations, and audit appends, `crates/bk-server/src/db.rs` assigns three disjoint PostgreSQL transaction-scoped advisory lock namespaces:

| Lock Namespace | SQL Call | Purpose |
| :--- | :--- | :--- |
| Namespace `1` | `pg_advisory_xact_lock(1, room.lock_key)` | Acquired in strictly ascending `lock_key` order (`acquire_room_advisory_locks`) before committing bookings or multi-room fault relocations. |
| Namespace `2` | `pg_advisory_xact_lock(2, 0)` | Serializes append-only `public.audit_log` chain head reads and inserts inside `append_audit_in_tx`. |
| Namespace `3` | `pg_advisory_xact_lock(3, lab.lock_key)` | Serializes lab credential rotations (`rotate_lab_credential_in_tx`) per lab so only one active primary PIN exists. |

### Real-Time `LISTEN`/`NOTIFY` -> SSE Pipeline

1. `AFTER INSERT OR UPDATE` triggers (`notify_bkspace_event()` in `migrations/0006` and `0007`) emit lightweight JSON payloads (`table`, `op`, `id`, `status`, `room_id`, `building_id`, `lab_id`, `ts`) — never secrets or PII — on channel `bkspace_events` for: `booking_requests`, `room_allocations`, `facility_incidents`, `lab_door_credentials`, `lab_exception_requests`, `security_door_checks`, `user_role_assignments`, and `system_active_term`.
2. Background task `run_pg_listener_loop()` (`crates/bk-server/src/realtime.rs`) maintains a resilient `PgListener` with exponential backoff (`250 ms` to `10 s`) and forwards events to an in-process Tokio `broadcast` channel (`capacity = 512`).
3. Authenticated SSE clients on `GET /api/v1/events/stream` (`crates/bk-server/src/handlers/sse.rs`) are capped at `8` concurrent connections per user (`SseConnectionTracker`), receive `20 s` `: ping` keep-alives, honor `Last-Event-ID` deduplication, receive a `RESYNC` event on broadcast lag, and are immediately terminated with a `revoked` event upon session logout (`RevocationSignal::Session`).

---

## 4. Single Active Term `.xlsx` Timetable Sync Pipeline

OUFM enforces a **single active academic term** across the entire database via singleton table `public.system_active_term` (`id BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id)`).

```mermaid
flowchart TD
    Upload["POST /api/v1/admin/timetable/import (academic_affairs | system_admin, <= 10 MB)"]
    Parse["spawn_blocking: parse_timetable_xlsx (crates/bk-server/src/xlsx.rs)"]
    Guard["Validate ZIP EOCD, <= 512 entries, <= 64 MiB XML, 13 HUST headers, strictly 1 term_code"]
    Cap["Scan peak max(SLDK, SL_Max) per matched room -> upward-only rooms.capacity update"]
    Swap["Single PostgreSQL Transaction: DELETE tkb_schedules -> UNNEST batch INSERT (1,000 rows/chunk)"]
    Term["UPSERT public.system_active_term (id=TRUE) + HMAC audit_log + NOTIFY bkspace_events"]

    Upload --> Parse --> Guard --> Cap --> Swap --> Term
```

### Pipeline Invariants (`crates/bk-server/src/xlsx.rs` & `handlers/timetable.rs`)

- **Zero-Unsafe Pure-Rust OOXML Parser:** Reads Central Directory + Raw Deflate entries (`flate2`) without native C libraries or `unsafe` code. Enforces hard ZIP-bomb limits (`MAX_ZIP_ENTRIES = 512`, `MAX_XML_BYTES = 64 MiB`, `MAX_COLUMNS = 128`).
- **Schema & Single-Term Validation:** Scans the first 15 rows for all 13 mandatory HUST timetable headers (`Kỳ`, `Trường_Viện_Khoa`, `Mã_lớp`, `Mã_HP`, `Tên_HP`, `Thứ`, `Thời_gian`, `Kíp`, `Tuần`, `Phòng`, `SLĐK`, `SL_Max`, `Trạng_thái`). Rejects workbooks containing more than one distinct `term_code` (`422 invalid_xlsx_schema`) or zero active rows.
- **Normalization:** Filters out cancelled classes (`Huỷ lớp` / `Hủy lớp`), maps legacy unit abbreviations (`TCK -> SME`, `TDDT -> SEEE`, `TCNTT -> SoICT`, etc.), normalizes building prefixes (`TVTQB -> TQB`, `GĐ-B1 -> B1`, `NhaT -> T`), fixes dot-typo alternating week ranges (`11.13 -> [11, 13]`), and classifies evening slots (`>= 17:30`) into shift `Tối`.
- **Atomic Replacement & Capacity Sync:** Inside one PostgreSQL transaction (`RlsContext::system_worker()`), upgrades any matched room whose peak enrollment exceeds current capacity (`round_up_capacity`: floor `40` for labs, `60` for classrooms; rounded up to multiples of `10` up to `100`, or `20` above `100`), atomically replaces `public.tkb_schedules` in 1,000-row `UNNEST` batches, upserts `public.system_active_term`, appends a signed `timetable.imported` audit record, and emits an SSE notification.
- **Public Metadata Probe:** `GET /api/v1/system/active-term` exposes the active `term_code`, `source_filename`, `row_count`, and `updated_at` pre-login so the SPA header reflects the exact imported semester.

---

## 5. Four-Tier Silent Facility Incident Routing

Students, lecturers, and staff report room faults via room QR tokens or the incident form (`POST /api/v1/incidents`) without manually choosing an administrative owner. `bk_domain::policy::route_incident()` deterministically resolves the Tier-1 handler, maintenance trade, SLA deadline, and room operational impact:

| Building Governance Tier | `has_building_manager` | Room & Fault Category | Tier-1 Handler (`assigned_tier`) | Escalation Path |
| :--- | :---: | :--- | :--- | :--- |
| `library_complex` (`TQB`) | `false` | Any category | `library_manager` (Ta Quang Buu Library) | Parallel / T2 Dept. of Facilities |
| `governed_smart_building` (`C7`, `B1`) | `true` | Lab room + `lab_pc_rig` | `lab_manager` (Lab PI / TA) | T2 Dept. of Facilities |
| `governed_smart_building` (`C7`, `B1`) | `true` | All other infrastructure faults | `building_manager` (Building Management Board) | T2 `escalated_csvc` -> `facilities_manager` |
| `specialized_lab_building` (`D8`) | `true` | Lab room + `lab_pc_rig` | `lab_manager` | T2 Dept. of Facilities |
| `specialized_lab_building` (`D8`) | `true` | Building infrastructure | `building_manager` (Building Management Board) | T2 `escalated_csvc` -> `facilities_manager` |
| `specialized_lab_building` (`C4`, `C5`, `C9`, `C10`, `T`, etc.) | `false` | Lab room + `lab_pc_rig` | `lab_manager` | T2 Dept. of Facilities |
| `specialized_lab_building` (standard) | `false` | Building infrastructure | `facilities_manager` (Department of Facilities direct) | Direct dispatch |
| `standard_lecture_hall` (`D3`, `D3-5`, `D5`, `D6`, `D7`, `D9`, `TC`, `C1`, `C2`, etc.) | `false` | Embedded lab + `lab_pc_rig` | `lab_manager` | T2 Dept. of Facilities |
| `standard_lecture_hall` (all) | `false` | All other faults | `facilities_manager` (Department of Facilities direct) | Direct dispatch |

### Operational Automation Rules

- **24-Hour Deduplication:** If an active incident (`open | triaged | in_progress | escalated_csvc`) already exists for `(room_id, category)` within the last 24 hours, the server increments `duplicate_count` and returns `200 OK` with `merged_duplicate: true`.
- **Category -> Trade & Default Severity:** Maps `10` categories to `6` specialized trades (`av_projector`, `hvac_ac`, `electrical`, `furniture_civil`, `network_wifi`, `smart_lock_security`) and `4` SLA deadlines (`critical = 60 min`, `high = 240 min`, `medium = 1,440 min`, `low = 4,320 min`).
- **Auto-Degrade, Blocking & Auto-Recovery:**
  - `blocks_room_usage`: `critical` incidents in `{electrical, smart_lock, lighting}` automatically transition the room to `maintenance`.
  - `triggers_auto_degrade`: any `critical` incident, or `high` incident in `{projector, ac, audio_mic, smart_lock, electrical, lab_pc_rig}`, transitions an `available` room to `degraded`.
  - Resolving or closing an incident (`PATCH /api/v1/incidents/{id}/status`) automatically restores `rooms.status = 'available'` once zero open degrading/blocking incidents remain on that room.
- **Fault Relocation:** `POST /api/v1/incidents/{id}/relocate-preview` invokes the 5-axis recommender (`preset = fault_relocation`), and `relocate-commit` atomically moves impacted allocations under sorted room advisory locks while rejecting lab rooms as relocation targets (`422 lab_not_bookable`).
