#![forbid(unsafe_code)]
//! Pure domain core for **Online University Facilities Management (OUFM)** (HUST Smart Campus Room, Lab Security & Facilities Platform).
//!
//! Modules:
//! - [`vault`]: 2-layer AES-256-GCM envelope encryption for lab door PINs with key-ring rotation.
//! - [`policy`]: 15-role multi-scoped RBAC/ABAC engine, 4-tier HUST building governance & incident router, and SoD validator.
//! - [`recommender`]: 5-axis Pareto-Skyline + CRITIC + Augmented Chebyshev room recommender for HUST make-up classes & fault relocation.
//! - [`audit`]: Keyed HMAC-SHA256 append-only audit chain generator & constant-time verifier.
//! - [`time_slots`]: HUST `Kíp` / `Tiết` / `HHMM-HHMM` schedule parsing, week expansion & half-open interval math.

pub mod audit;
pub mod policy;
pub mod recommender;
pub mod time_slots;
pub mod vault;
