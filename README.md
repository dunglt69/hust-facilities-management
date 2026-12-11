# Online University Facilities Management (OUFM)

**Version 2.0.0** · [Upgrade from 1.0.0](#upgrade-from-100)

[![CI](https://github.com/dunglt69/hust-facilities-management/actions/workflows/ci.yml/badge.svg)](https://github.com/dunglt69/hust-facilities-management/actions/workflows/ci.yml)
[![Rust](https://img.shields.io/badge/Rust-Edition_2024-DEA584?style=flat&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Axum](https://img.shields.io/badge/Axum-0.8.9-3B82F6?style=flat)](https://github.com/tokio-rs/axum)
[![PostgreSQL](https://img.shields.io/badge/PostgreSQL-18.7_RLS_+_GiST-4169E1?style=flat&logo=postgresql&logoColor=white)](https://www.postgresql.org/)
[![React](https://img.shields.io/badge/React-19.3-61DAFB?style=flat&logo=react&logoColor=black)](https://react.dev/)
[![TypeScript](https://img.shields.io/badge/TypeScript-5.8-3178C6?style=flat&logo=typescript&logoColor=white)](https://www.typescriptlang.org/)
[![MapLibre GL](https://img.shields.io/badge/MapLibre_GL-5.3_3D-396CB2?style=flat)](https://maplibre.org/)
[![Lean 4](https://img.shields.io/badge/Lean_4.36.0-121_Theorems_%7C_0_Sorry-7C3AED?style=flat)](https://lean-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT_(Code)-22C55E?style=flat)](LICENSE)

Full-stack campus room availability, 3D geospatial directory, multi-workflow booking, laboratory PIN vault, and 4-tier incident governance platform modeled on Hanoi University of Science and Technology (HUST).

> **Notice:** Educational and portfolio software project — not an official website of Hanoi University of Science and Technology (HUST). All seeded user accounts and personnel names are synthetic.

---

## Key Capabilities

- **3D Interactive Campus Map & Directory:** Self-hosted OpenStreetMap GeoJSON (`347` features across `58` building polygons, `4` official campus gates, `214` walkways, `38` roads, `24` plazas/green zones, `3` water bodies, `4` landmarks, and `2` campus parcels) rendered in MapLibre GL JS with live room occupancy and incident overlays.
- **Strict Binary Room Availability Engine:** Real-time room finder spanning `51` campus buildings, `537` rooms (`230` classrooms, `35` lecture halls, `7` auditoriums, `190` non-bookable labs, `56` workshops, `8` TQB group study rooms, `11` sports venues), and `14,106` active single-term (`20261`) timetable rows. Evaluates half-open `[start_min, end_min)` windows strictly into `free`, `occupied`, or `maintenance`.
- **Single Active Term Excel Sync:** Pure-Rust, ZIP-bomb-capped `.xlsx` importer (`POST /api/v1/admin/timetable/import`) enforcing single-term atomicity and automatic upward room capacity reconciliation.
- **5-Axis Multi-Criteria Room Recommender:** Ranks bookable free rooms for make-up classes and emergency fault relocations using Pareto-Skyline shell peeling, skyline-anchored CRITIC objective weights, Augmented Chebyshev scalarization, and a `1,275`-pair campus walking-time model. Laboratories are strictly excluded from booking and recommendation.
- **Multi-Workflow Bookings with 3-Way SoD:** Supports Ta Quang Buu Library group study (`3–8` student IDs, weekly quota `3`, QR check-in), club events (authorized `club_officer`, Stage-1 Youth Union / Student Affairs endorsement, distinct Stage-2 building/facilities approval), and lecturer make-up classes — guarded against double-booking by PostgreSQL `btree_gist` exclusion constraints (`23P01`).
- **Laboratory Access & AES-256-GCM PIN Vault:** Manages `59` computer and research labs with roster management, exception requests, rate-limited (`3 / 15 min`) watermarked PIN reveals, automatic post-revocation PIN rotation, and unconditional PIN isolation from security guards, building managers, and system administrators.
- **4-Tier Silent Incident Routing & Security Watch:** Deduplicated 24-hour fault triage deterministically routed across Building Management (`C7`, `B1`, `D8`), Library Management (`TQB`), Laboratory Management (embedded lab rigs), and Department of Facilities (remaining `47` buildings), paired with a PIN-free daily door roster view (`v_security_daily_door_roster`).

---

## Architecture Overview

| Tier | Components | Responsibility |
| :--- | :--- | :--- |
| **1. Thin Browser Client (`web/`)** | React `19.3.1`, TypeScript `5.8.3`, Vite `8.4.0`, Tailwind CSS `4.3.5`, Base UI `1.9.0`, MapLibre GL JS `5.3`, TanStack Query `5.108.4` | Untrusted bilingual (`EN`/`VI`) SPA rendered from server-computed capabilities and real-time SSE updates. Zero client-stored auth tokens (`localStorage` stores `oufm_lang` only). |
| **2. Rust Server & Domain Core (`crates/`)** | Rust Edition `2024`, Axum `0.8.9`, SQLx `0.9.1`, Tokio, `argon2`, `aes-gcm`, `hmac`/`sha2`/`subtle`/`zeroize`, `flate2` | `bk-domain` isolates pure policy, recommender, vault, audit-chain, and interval logic; `bk-server` serves `47` hardened `/api/v1/*` HTTP/SSE routes, pure-Rust `.xlsx` ingestion, and static SPA assets. |
| **3. PostgreSQL 18.7 (`migrations/`)** | `btree_gist`, `pgcrypto`, `FORCE ROW LEVEL SECURITY`, `LISTEN`/`NOTIFY`, triggers & `CHECK` constraints | Enforces transaction-local RLS under `NOBYPASSRLS` role `bkspace_app`, ACID non-overlapping room allocations (`23P01`), 3-way SoD checks, preventive role governance (`23514`), and append-only audit immutability (`42501`). |
| **4. Formal Proofs & Tooling (`formal/`, `scripts/`, `tests/`)** | Lean `4.36.0` (`formal/OufmSpec/`), Python 3 stdlib ETL, Playwright E2E, k6 load/race, OWASP & DAST suites | Machine-checked domain/security proofs, portable data/GeoJSON ETL, and automated end-to-end, security, concurrency, and recommender benchmarks. |

```text
.
├── Cargo.toml                 # Rust workspace (Edition 2024, unsafe_code = "forbid")
├── crates/
│   ├── bk-domain/             # Pure domain core: policy, recommender, vault, audit, time_slots
│   └── bk-server/             # Axum 0.8.9 server, RLS DB layer, pure-Rust XLSX parser, seeder
├── migrations/                # PostgreSQL 18.7 SQL migrations (0001..0009)
├── web/                       # React 19 + TypeScript + Vite 8 + MapLibre GL 3D SPA
├── formal/                    # Lean 4.36.0 formal specification (OufmSpec — 121 theorems)
├── data/                      # Synthetic seed JSON, 3D OSM campus GeoJSON, ETL summary
├── scripts/                   # Portable PowerShell dev/DB helpers & Python ETL builder
├── tests/                     # Playwright E2E, OWASP security, k6 concurrency, benchmark suites
└── docs/                      # Architecture, Security Model, Algorithms, Schema, API Contract
```

---

## Security & Formal Assurance

- **Authentication & Rate Limiting:** Bounded Argon2id (`m=19456 KiB, t=2, p=1`) with constant-time dummy verification on unknown emails and bounded GCRA throttling (`10 attempts/min` per IP and email, plus an aggregate peer limit).
- **Session & CSRF Hardening:** Opaque 256-bit `HttpOnly; SameSite=Strict` session cookies (`SHA-256` hashed in PostgreSQL; immediate session revocation on logout and SSE expiry enforcement), layered `Sec-Fetch-Site` + `Origin` allowlist + session-bound HMAC-SHA256 `X-CSRF-Token`, and strict CSP (`default-src 'self'; object-src 'none'; frame-ancestors 'none'`).
- **Database Isolation & Concurrency:** Runtime role `bkspace_app` is strictly `NOSUPERUSER NOBYPASSRLS` (verified at startup), `FORCE ROW LEVEL SECURITY` covers all `7` sensitive tables, and `btree_gist` exclusion constraints (`23P01`) prevent concurrent double-booking under sorted advisory locks.
- **2-Layer AES-256-GCM Lab PIN Vault:** Per-credential CSPRNG `DEK` wrapped by rotated `KEK`s with canonical per-lab AAD (`lab_id | cred_id | kek_id`), `zeroize` memory scrubbing, `3 / 15 min` reveal throttling, and automatic PIN rotation upon roster revocation.
- **Tamper-Evident Audit Chain:** Append-only `public.audit_log` protected by `REVOKE` + `42501` trigger and keyed HMAC-SHA256 hash chaining verified in constant time via `GET /api/v1/audit/verify`.
- **Memory Safety & Formal Proofs:** `#![forbid(unsafe_code)]` workspace-wide (`clippy::unwrap_used`, `expect_used`, and `panic` denied in non-test server code) plus `115` public (`121` total) machine-checked **Lean 4.36.0** theorems in `formal/OufmSpec/` with zero `sorry`, zero `admit`, and zero custom axioms.

---

## Quick Start

### Prerequisites

- **Rust** toolchain (`cargo`, `rustc` supporting Edition 2024)
- **PostgreSQL 18.7+** (`initdb`, `pg_ctl`, `psql`, `pg_isready` on `PATH`, or configured via `OUFM_PG_BIN` / `OUFM_TOOLS_DIR`)
- **Node.js 22.12+** and **pnpm** (on `PATH`, or configured via `OUFM_NODE_BIN`)
- **Lean 4.36.0 (`lake`)** *(optional, for reproducing formal proofs)*

### 1. Configure Environment

Copy `.env.example` to `.env` and populate local database settings and cryptographic keys (`openssl rand -hex 32` for production keys):

```bash
cp .env.example .env
```

### 2. Initialize a New Development Database

Apply migrations `0001` through `0009` in order for a fresh database. The Windows commands below recreate the local development database and load sample data. Use a non-elevated PowerShell 5.1+ session.

```powershell
# Optional: if binaries live outside system PATH, point env vars first:
# $env:OUFM_PG_BIN = '<path-to-pgsql-bin>'
# $env:OUFM_NODE_BIN = '<path-to-node-bin>'
. .\scripts\env.ps1
.\scripts\db-start.ps1
.\scripts\db-reset.ps1
.\scripts\seed-db.ps1
```

On Linux/macOS, start with a fresh PostgreSQL 18.7 database and a `NOSUPERUSER NOBYPASSRLS` runtime role named `bkspace_app`. Set `ADMIN_DATABASE_URL` to the administrator connection and `DATABASE_URL` to the runtime connection.

```bash
for f in migrations/[0-9][0-9][0-9][0-9]_*.sql; do
  psql "$ADMIN_DATABASE_URL" -v ON_ERROR_STOP=1 -f "$f" || exit 1
done
# Optional development data
cargo run --release --bin bkspace-server -- --seed data/hust_seed.json
```

### 3. Build Frontend & Launch Server (`http://127.0.0.1:8080`)

```bash
cd web && pnpm install && pnpm typecheck && pnpm build && cd ..
cargo run --release --bin bkspace-server
```

On Windows PowerShell you can also run `.\scripts\run-dev.ps1` (and `.\scripts\db-stop.ps1` to stop the isolated `.pgdata` cluster).

---

## Upgrade from 1.0.0

1. Back up the database and stop the old backend. For a database at migration `0007`, apply `0008_lab_and_role_authorization.sql` and then `0009_incident_room_authorization.sql` using an administrator connection. Keep the existing database and data.
2. Build the frontend and deploy it with the updated backend. See the [API contract](docs/API_CONTRACT.md) for the check-in receipt, duplicate incident response, and SSE changes.
3. Review standing lab grants that overlapped approved exceptions. Reissue valid grants where the original access interval could not be recovered. Review legacy room closures whose original room status was not recorded.

## Verification & Formal Proofs

| Suite | Command |
| :--- | :--- |
| **Rust Lint, Unit & Integration Tests** | `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` |
| **Frontend Typecheck & Production Build** | `cd web && pnpm typecheck && pnpm build` |
| **Lean 4.36.0 Formal Proofs (121 Theorems)** | `cd formal && lake build && lake exe oufm-spec-verify` |
| **Playwright End-to-End Suite** | `node tests/e2e/verify_oufm_v4.mjs` *(requires `@playwright/test` resolvable via `node_modules` or `NODE_PATH`)* |
| **OWASP Security & RBAC/SoD Suite** | `python tests/security/owasp_security_suite.py` |
| **k6 Load & 50-VU Concurrency Race** | `k6 run tests/load/booking_race_k6.js` *(override output path via `-e K6_OUT_JSON=...`)* |
| **Recommender & Walking-Graph Benchmark** | `python tests/bench/recommender_benchmark.py` |
| **Dependency Audit & Localhost DAST** | `python tests/security/run_dep_and_dast_scans.py` *(uses `cargo-audit`, `osv-scanner`, `nuclei` from `OUFM_TOOLS_BIN` or `PATH`)* |

---

## Documentation Index

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — 3-tier system architecture, minimal client trust model, single-term `.xlsx` sync pipeline, 4-tier incident routing, and authenticated SSE refresh.
- [docs/SECURITY_MODEL.md](docs/SECURITY_MODEL.md) — Threat model, Argon2id authentication, cookie/CSRF defenses, PostgreSQL `FORCE RLS`, 2-layer AES-256-GCM Lab PIN vault, SoD invariants, HMAC-SHA256 audit chain, and Lean 4 formal proofs.
- [docs/ALGORITHMS.md](docs/ALGORITHMS.md) — Mathematical formulations for the HUST walking-time model, binary interval availability engine, and 5-axis Pareto-Skyline + CRITIC + Augmented Chebyshev room recommender.
- [docs/DATABASE_SCHEMA.md](docs/DATABASE_SCHEMA.md) — PostgreSQL 18.7 schema, enums, integrity constraints, `btree_gist` exclusion, `FORCE RLS` matrix, and PIN-free security view.
- [docs/API_CONTRACT.md](docs/API_CONTRACT.md) — Authoritative contract for all `47` hardened `/api/v1/*` REST and SSE endpoints, role requirements, CSRF rules, and error envelopes.
- [data/etl_summary.md](data/etl_summary.md) — Synthetic dataset, room capacity invariants, and 3D OpenStreetMap GeoJSON build summary.

---

## Local Development Seed Accounts

Running `--seed data/hust_seed.json` (`crates/bk-server/src/seed.rs`) provisions **20 synthetic `@oufm.demo` / `@student.oufm.demo` accounts** spanning all **15 institutional RBAC roles** for local development and automated testing.

- **Standard Login Only:** Zero passwordless quick-switch endpoints or UI account pickers exist anywhere in the backend or frontend — every session authenticates through `POST /api/v1/auth/login` with email and Argon2id-verified password.
- **Local Development Seed Password:** `BKSpace@2026` *(Argon2id-hashed in PostgreSQL; strictly for local development and test suites)*.

| Role (`hust_role`) | Seed Email | Institutional Scope |
| :--- | :--- | :--- |
| `student` | `sv01@student.oufm.demo` (`sv02`–`sv05`) | Regular student (TQB group study, lab roster/exceptions) |
| `club_officer` | `clb01@student.oufm.demo` | Approved club representative (`BKSEC`) |
| `union_officer` | `doanhoi01@student.oufm.demo` | Youth Union / Student Association (club authorization & Stage-1 endorsement) |
| `student_affairs` | `banctsv@oufm.demo` | Department of Student Affairs (club authorization & endorsement) |
| `lecturer` | `giangvien@oufm.demo` | Faculty (`SME`, `SME_LAB_01`; make-up booking & lab access approval) |
| `ta_lab_assistant` | `trogiang01@student.oufm.demo` | TA / Lab Technical Assistant (lab roster & incident triage) |
| `lab_manager` | `truonglab@oufm.demo`, `truonglab02@oufm.demo` | Lab Manager / PI (PIN rotation, reveal audit, roster, exceptions) |
| `school_office` | `vanphongkhoa@oufm.demo` | School / Faculty Office (scoped lab roles, bookings, exceptions) |
| `library_manager` | `thuvien.tqb@oufm.demo` | Ta Quang Buu Library Manager (`TQB` exclusively) |
| `building_manager` | `qltn.c7b1d8@oufm.demo` | Building Management Board (`C7`, `B1`, `D8` exclusively) |
| `security_guard` | `baove@oufm.demo` | Campus Security Watch (PIN-free door roster & patrol checks) |
| `facilities_tech` | `kythuat.csvc@oufm.demo` | Department of Facilities Technician (trade-scoped incident resolution) |
| `facilities_manager` | `bancsvc@oufm.demo` | Department of Facilities Manager (`47` campus buildings & escalations) |
| `academic_affairs` | `bandaotao@oufm.demo` | Department of Academic Affairs (timetable `.xlsx` import & room approvals) |
| `system_admin` | `quantri@oufm.demo` | System Administrator (RBAC, audit verification; SoD-barred from bookings/PINs) |

---

## Third-Party Attribution & Trademark Notice

- **Hanoi University of Science and Technology (HUST):** The institutional emblem (`web/public/img/hust-crest.png`), campus hero photograph (`web/public/img/hust-campus-hero.jpg`), institutional portal layout reference ([qldt.hust.edu.vn](https://qldt.hust.edu.vn)), and official organizational taxonomy ([hust.edu.vn/en/organization/organizational-structure-550597.html](https://hust.edu.vn/en/organization/organizational-structure-550597.html)) belong to **Hanoi University of Science and Technology** ([hust.edu.vn](https://hust.edu.vn)). They are excluded from the MIT source-code license and used strictly for non-commercial educational demonstration without official endorsement.
- **OpenStreetMap:** Campus building polygons, walkways, roads, water bodies, and gate coordinates in `data/hust_campus_map.geojson` are derived from map data © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), licensed under **ODbL 1.0**.
- See [NOTICE](NOTICE) for full third-party license and attribution details.

---

## Citation

If you use or reference this repository, click **"Cite this repository"** in the GitHub sidebar (powered by [CITATION.cff](CITATION.cff)) or use the BibTeX entry below:

```bibtex
@software{le2026oufm,
  author  = {Le, Tri Dung},
  title   = {Online University Facilities Management (OUFM)},
  year    = {2026},
  version = {2.0.0},
  url     = {https://github.com/dunglt69/hust-facilities-management}
}
```

---

## License & Repository

- **Source Code License:** [MIT License](LICENSE) *(applies to original source code only; third-party trademarks, institutional media, and OSM map data are excluded — see [NOTICE](NOTICE))*.
- **Repository:** [https://github.com/dunglt69/hust-facilities-management](https://github.com/dunglt69/hust-facilities-management)
