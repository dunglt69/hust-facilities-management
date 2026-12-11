# OUFM Security Model

This document specifies the threat model, defense-in-depth controls, cryptographic primitives, database isolation guarantees, and formal verification coverage implemented in **Online University Facilities Management (OUFM)**.

---

## 1. Threat Model & Trust Boundaries

| Threat Class | Adversary Capability | Primary Defenses |
| :--- | :--- | :--- |
| **Credential Stuffing & Enumeration** | Automated login probing against `/api/v1/auth/login` | Bounded Argon2id (`m=19456 KiB, t=2, p=1`), constant-time `DUMMY_PHC_HASH` verification, bounded GCRA rate limiting (`10/min` per peer and email plus `120/min` per peer). |
| **Session Hijacking & XSS Token Theft** | Malicious scripts or network interception attempting to steal session tokens | `bkspace_sid` opaque 256-bit token in `HttpOnly; SameSite=Strict` (+ `Secure` over HTTPS) cookie; DB stores only `SHA-256(token)`; strict CSP; session expiry and logout checked by SSE. |
| **Cross-Site Request Forgery (CSRF)** | Third-party page submitting authenticated state-changing requests | Layered `Sec-Fetch-Site` check + `Origin` allowlist + session-bound HMAC-SHA256 `X-CSRF-Token` verified in constant time. |
| **Horizontal / Vertical Privilege Escalation** | Tampered client UI, forged role claims, or direct API calls | Live DB resolution from `user_role_assignments` per request; `PolicyEngine` checks; PostgreSQL `FORCE ROW LEVEL SECURITY` (`NOBYPASSRLS` `bkspace_app`). |
| **Unauthorized Lab Door PIN Disclosure** | Curious `security_guard`, `building_manager`, `system_admin`, revoked student, or DB snapshot reader | 2-layer AES-256-GCM envelope encryption with per-lab AAD; hard role bans in PolicyEngine + handlers + RLS; `v_security_daily_door_roster` PIN-free view; GCRA `3/15 min`; auto-rotation on revocation. |
| **Insider Self-Approval & Governance Bypass** | Requester approving own booking, endorser self-approving, `system_admin` grabbing operational roles, or assigning `building_manager` to `D5`/`TQB` | Preventive trigger `enforce_ura_invariants()` (`SQLSTATE 23514`); DB `CHECK` constraints (`br_sod_endorser`, `br_sod_reviewer`, `br_sod_endorser_ne_reviewer`, `lex_reviewer_not_self`); Lean 4 SoD proofs. |
| **Audit Log Forgery or Deletion** | Modifying, reordering, or deleting historical log rows | `REVOKE UPDATE, DELETE, TRUNCATE`; `trg_audit_log_immutable` (`42501`); keyed HMAC-SHA256 hash chain with canonical JSONB serialization; constant-time chain verifier. |
| **Resource Exhaustion / Parser Exploitation** | ZIP bombs in `.xlsx` uploads, oversized JSON, SSE connection flooding, unsafe memory bugs | `#![forbid(unsafe_code)]`; `512 KB` JSON / `10 MB` `.xlsx` limits; ZIP-bomb caps (`512` entries, `64 MiB` XML); max `8` SSE streams per user; Argon2 concurrency semaphore (`6`). |

---

## 2. Authentication & Session Security

### Argon2id Password Verification (`crates/bk-server/src/auth.rs`)

- Uses `argon2 0.6.0` (`Algorithm::Argon2id`, `Version::V0x13`) with `m = 19,456 KiB` (19 MiB), `t = 2`, `p = 1`.
- Wrapped in `BoundedArgon2Hasher` with a Tokio `Semaphore` capped at `6` concurrent hashing/verification tasks (`500 ms` acquire timeout returning `429 rate_limited` with `Retry-After: 2`) and executed via `tokio::task::spawn_blocking` so async worker threads never block.
- **Account Enumeration Resistance:** When a submitted email does not exist or `is_active = FALSE`, `verify_password()` executes a full Argon2id verification against a valid precomputed `DUMMY_PHC_HASH` (`m=19456, t=2, p=1`) before returning `401 invalid_credentials`.
- **Login Rate Limiting:** Lock-free GCRA limiter (`crates/bk-server/src/gcra.rs`) enforces `10` attempts/minute per `(client_ip, normalized_email)` (`emission_interval = 6,000 ms`, `burst = 10`, `max_keys = 16,384`).

### Server-Side Opaque Sessions

- `generate_session_material()` draws `32` bytes (`256` bits) from OS CSPRNG (`getrandom`), encodes URL-safe base64 without padding, and persists only `SHA-256(token)` (`BYTEA`, 32 bytes) in `public.user_sessions`.
- Cookie format: `bkspace_sid=<token>; HttpOnly; SameSite=Strict; Path=/; Max-Age=<ttl>` (adds `; Secure` when `BKSPACE_HTTPS=true` or `BKSPACE_ENV=production`). Default TTL is `12 hours` (`43,200 s`, clamped `900 s..7 days`).
- `user_sessions` stores zero role snapshots; active grants are queried from `user_role_assignments` on every request, so role revocations take effect immediately.
- **Explicit Logout Revocation:** `POST /api/v1/auth/logout` sets `user_sessions.revoked_at = now()`, clears the cookie (`Max-Age=0`), records an `auth.logout` HMAC audit entry, and signals SSE streams on the same server to close. Streams also check session validity against PostgreSQL every 20 seconds and close at expiry.

---

## 3. CSRF, Origin & Browser Hardening

### Layered CSRF Defense (`crates/bk-server/src/middleware.rs`)

Every non-safe request (`POST`, `PATCH`, `PUT`, `DELETE`) to `/api/v1/*` passes through three checks:

1. **`Sec-Fetch-Site` Header:** Rejects any value outside `same-origin`, `same-site`, or `none` with `403 csrf_invalid`.
2. **`Origin` Header:** Validates against `AppConfig::allowed_origins` (`403 csrf_invalid`).
3. **HMAC-SHA256 Double-Submit Token:** Except on `/api/v1/auth/login`, `AuthenticatedUser` validates `X-CSRF-Token` against:
   $$\text{CSRF} = \text{hex}\big(\text{HMAC-SHA256}(K_{\text{csrf}},\; \texttt{"bkspace-csrf-v1:"} \parallel \text{session\_id} \parallel \text{session.csrf\_secret})\big)$$
   using `subtle::ConstantTimeEq`.

### Security Response Headers

Injected unconditionally by `security_headers_and_meta_middleware`:

- `Content-Security-Policy`: `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; worker-src 'self' blob:; connect-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'; form-action 'self'`
- `X-Frame-Options: DENY`
- `X-Content-Type-Options: nosniff`
- `Referrer-Policy: no-referrer`
- `Permissions-Policy: camera=(), microphone=(), geolocation=(), payment=()`
- `Cross-Origin-Opener-Policy: same-origin`
- `Cross-Origin-Resource-Policy: same-origin`
- `Strict-Transport-Security: max-age=63072000; includeSubDomains` (when `is_https = true`)
- `Cache-Control: no-store, private` on all `/api/*` responses (tightened to `no-store, private, max-age=0` + `Pragma: no-cache` on lab PIN reveals).

---

## 4. Database Isolation: `NOBYPASSRLS` & `FORCE ROW LEVEL SECURITY`

- **Least-Privilege Runtime Role:** `bkspace_app` is provisioned with `NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS`. `verify_rls_role()` checks `pg_roles` on every startup and refuses to run under any superuser or `BYPASSRLS` account.
- **Transaction-Local Context:** `begin_rls_tx()` runs `SELECT set_config('app.user_id', $1, true), set_config('app.user_role', $2, true)` (`is_local = true`), guaranteeing context automatically clears on transaction end and never bleeds across pooled connections.
- **`FORCE ROW LEVEL SECURITY`** is enabled on all 7 sensitive tables: `booking_requests`, `lab_door_credentials`, `lab_access_roster`, `lab_exception_requests`, `facility_incidents`, `user_role_assignments`, and `audit_log`.
- **Non-Recursive RBAC Evaluator:** `public.actor_has_role(...)` is a read-only `STABLE SECURITY DEFINER` function with `SET search_path = ''` that checks active (`revoked_at IS NULL`, within `[valid_from, valid_until)`) scoped grants on `user_role_assignments`.

---

## 5. 2-Layer AES-256-GCM Lab Door PIN Vault

Implemented in `crates/bk-domain/src/vault.rs` (`LabVaultCipher`, NIST SP 800-38D):

- **Envelope Construction (Zero Plaintext at Rest):**
  1. **Layer 1 (DEK):** Each credential row generates a fresh CSPRNG 256-bit Data Encryption Key (`DEK`) and 96-bit `pin_nonce`, encrypting the numeric PIN (`6` digits for standard PC labs; `8` digits for `restricted_research_lab` and `hazmat_electrical_lab`, generated via unbiased rejection sampling excluding trivial runs) under AES-256-GCM with canonical AAD:
     $$\text{AAD}_{\text{pin}} = \texttt{"pin|"} \parallel \text{lab\_id} \parallel \texttt{"|"} \parallel \text{cred\_id} \parallel \texttt{"|"} \parallel \text{kek\_id}$$
  2. **Layer 2 (KEK):** The 32-byte DEK is wrapped with AES-256-GCM using the active 256-bit Key Encryption Key from `LAB_VAULT_KEK_RING` and a fresh 96-bit `dek_nonce` (`48` bytes stored: `32 B` ciphertext + `16 B` tag) with canonical AAD:
     $$\text{AAD}_{\text{dek}} = \texttt{"dek|"} \parallel \text{lab\_id} \parallel \texttt{"|"} \parallel \text{cred\_id} \parallel \texttt{"|"} \parallel \text{kek\_id}$$
  - Binding `lab_id`, `cred_id`, and `kek_id` into both GCM AAD layers cryptographically prevents cross-lab or cross-credential ciphertext transplantation.
  - **Key Rotation:** Multiple historical `kek_id`s remain readable in `LAB_VAULT_KEK_RING` and can be re-wrapped without changing physical door PINs (`rewrap_envelope`).
  - **Memory Scrubbing & Dedup Tag:** All KEKs, DEKs, and decrypted PIN buffers are wrapped in `zeroize::Zeroizing` so memory is zeroed on drop. Recent PIN deduplication uses keyed `HMAC-SHA256(pin_dedup_key, "bkspace-pin-dedup-v1|" || lab_id || "|" || pin)`.
- **Strict Zero-PIN Role Isolation:**
  - `security_guard`, `building_manager` (unless also assigned as lab staff), and `system_admin` are unconditionally denied PIN reveal (`403 forbidden` / `403 sod_violation`) in `PolicyEngine::can_reveal_lab_pin()`, `handlers/labs.rs`, and RLS policy `ldc_select`.
  - `security_guard` is also blocked from all `/api/v1/labs*` and `/api/v1/lab-exceptions*` endpoints and sees only the PIN-free `security_barrier` view `v_security_daily_door_roster`.
- **Reveal Controls & Instant Revocation-to-Rotation:**
  - GCRA rate limit: `3 reveals / 15 min` per `(user_id, lab_id)` (`300,000 ms` emission interval, `burst = 3`).
  - Rostered students may reveal only inside their authorized time window (`[valid_from - lead, valid_until + trail]`, default `±15 min`; zero safety-briefing gate).
  - Every reveal AND every denial appends an immutable row to `public.lab_credential_reveal_audit` (protected by `trg_lab_reveal_audit_immutable`) and `public.audit_log`, tagging reveals with a 16-char uppercase hex `watermark_nonce` and `30 s` UI display TTL.
  - Revoking a roster member (`DELETE /api/v1/labs/{id}/roster/{entry_id}`) atomically revokes the active primary credential and mints a fresh encrypted PIN whenever `labs.auto_rotate_on_revocation = TRUE`.

---

## 6. Separation of Duties (SoD) & Governance Invariants

1. **Preventive Role SoD (`enforce_ura_invariants()` trigger, `SQLSTATE 23514`):**
   - `system_admin` cannot concurrently hold any operational allocator role (`academic_affairs`, `building_manager`, `library_manager`, `lab_manager`).
   - `building_manager` can ONLY be assigned to buildings with `has_building_manager = TRUE` and `governance_tier NOT IN ('standard_lecture_hall', 'library_complex')` — strictly `{C7, B1, D8}`.
   - `library_manager` targeting a building is restricted exclusively to `library_complex` (`TQB`).
2. **Two-Stage Booking SoD (`public.booking_requests`):**
   - `br_sod_endorser`: `endorsed_by IS DISTINCT FROM requester_id`
   - `br_sod_reviewer`: `reviewed_by IS DISTINCT FROM requester_id`
   - `br_sod_endorser_ne_reviewer`: `endorsed_by IS NULL OR reviewed_by IS NULL OR endorsed_by <> reviewed_by`
   - `br_approved_requires_endorsement`: club bookings (`requires_endorsement = TRUE`) cannot reach `approved` with `endorsed_by IS NULL`.
3. **Lab Exception SoD (`public.lab_exception_requests`):**
   - `lex_sponsor_not_self`: `sponsor_lecturer_id <> requester_id`
   - `lex_reviewer_not_self`: `reviewed_by <> requester_id`

---

## 7. Tamper-Evident Keyed HMAC-SHA256 Audit Chain

Implemented in `crates/bk-domain/src/audit.rs` (`AuditChainSigner`) and `crates/bk-server/src/db.rs` (`append_audit_in_tx`):

- **Immutability:** `bkspace_app` holds strictly `SELECT, INSERT` on `public.audit_log` (`UPDATE, DELETE, TRUNCATE` revoked), reinforced by `BEFORE UPDATE OR DELETE OR TRUNCATE` trigger `trg_audit_log_immutable` (`SQLSTATE 42501`).
- **Chain Hash Preimage:** Serialized under `pg_advisory_xact_lock(2, 0)` with microsecond-truncated UTC timestamps matching PostgreSQL `TIMESTAMPTZ`:
  $$h_i = \text{HMAC-SHA256}\Big(K_{\text{key\_id}},\; \text{seq}_i \mid t_i \mid \text{actor\_id} \mid \text{actor\_role} \mid \text{action} \mid \text{resource\_type} \mid \text{resource\_id} \mid \text{outcome} \mid \text{ip\_hash} \mid \text{canon}(\text{payload}_i) \mid h_{i-1}\Big)$$
  where $h_0 = 0^{32}$ (`GENESIS_PREV_HASH`) and `canon(payload)` sorts all nested JSON object keys lexicographically so PostgreSQL `JSONB` key reordering never invalidates MACs.
- **Verification:** `GET /api/v1/audit/verify` (strictly `system_admin` via both handler check and RLS `audit_select`) checks contiguous sequence numbers, genesis seed, `prev_hash` linkage, key-ring lookup (`AUDIT_HMAC_KEY_RING`), and `entry_hash` via `subtle::ConstantTimeEq`.

---

## 8. Compile-Time Safety, Production Guardrails & Lean 4 Formal Proofs

### Zero-Unsafe Rust & Production Config Enforcement

- `#![forbid(unsafe_code)]` is set globally in `Cargo.toml` and crate roots (`bk-domain`, `bk-server`).
- `bk-server` enforces `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]`.
- Passwordless role switching does not exist in any build profile; all sessions authenticate strictly via Argon2id `POST /api/v1/auth/login`. When `BKSPACE_ENV=production` (or `prod`), `AppConfig::from_env()`, `build_vault_cipher()`, and `build_audit_signer()` refuse startup fail-closed if default development CSRF, Lab Vault KEK, or Audit HMAC keys are still configured.

### Lean 4.36.0 Machine-Checked Verification (`formal/OufmSpec/`)

The critical security, scheduling, recommendation, and audit invariants are formally specified and proven in **Lean 4.36.0** (`leanprover/lean4:v4.36.0`) with **zero Mathlib**, **zero `sorry`**, **zero `admit`**, and **zero custom axioms** (`115` public theorems, `121` total theorems including `6` private helper lemmas):

| Module | Public Theorems | Total Theorems | Key Proven Properties |
| :--- | :---: | :---: | :--- |
| `OufmSpec/Types.lean` | `9` | `9` | 15-role enumeration completeness, `SystemAdmin` non-allocator, `{C7, B1, D8}` tier characterization, terminal booking non-occupancy, positive interval duration. |
| `OufmSpec/Interval.lean` | `27` | `27` | Half-open `[startMin, endMin)` overlap/disjointness symmetry & set-theoretic soundness, back-to-back HUST shift non-overlap, binary `Free`/`Occupied` soundness (zero partial-overlap leaks), `PairwiseDisjoint` preservation across single and atomic batch booking commits. |
| `OufmSpec/Policy.lean` | `34` | `34` | Lab non-bookability, student TQB-only isolation, club authorization matching, 3-way two-stage club SoD (`endorser ≠ requester ≠ approver ≠ endorser`), preventive `SystemAdmin` SoD, `{C7, B1, D8}` `BuildingManager` scoping, Lecturer & `LabManager` lab access approval independent of safety briefing, zero-PIN isolation for `SecurityGuard`/`SystemAdmin`/`BuildingManager`, least-privilege admin tabs, total/unique/surjective 4-tier incident routing. |
| `OufmSpec/Recommender.lean` | `28` | `31` | Walking-time non-negativity, symmetry, zero self-distance, geodesic monotonicity & road-crossing strict increase; strict Pareto dominance partial order (irreflexive, asymmetric, transitive); Steuer-Choo Augmented Chebyshev Pareto optimality; exact single- and batch-decoy independence of Pareto skyline and ranking. |
| `OufmSpec/AuditChain.lean` | `17` | `20` | Append preservation, historical payload/preimage modification detection, re-hashed entry next-link break detection, global `headHash` cryptographic commitment uniqueness (under explicit `CollisionResistant H` hypothesis), sequence swap, arbitrary/renumbered reordering, and deletion detection. |
| **Total** | **`115`** | **`121`** | Verified via `cd formal; lake build; lake exe oufm-spec-verify`. |
