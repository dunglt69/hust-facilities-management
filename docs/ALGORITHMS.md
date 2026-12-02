# OUFM Core Algorithms

This document provides the exact mathematical formulations and invariants implemented across the ETL cartography pipeline (`scripts/build_oufm_data_and_map.py`), the pure-Rust domain crate (`crates/bk-domain/`), the Axum server (`crates/bk-server/`), PostgreSQL (`migrations/`), and the Lean 4.36.0 formal specification (`formal/OufmSpec/`).

---

## 1. HUST Campus Walking-Time Model

**Sources:** `scripts/build_oufm_data_and_map.py`, `migrations/0002_hust_org_campus_catalog.sql`, `formal/OufmSpec/Recommender.lean`.

### 1.1 Building Centroids & Geodesic Distance

Each HUST building footprint polygon is extracted directly from OpenStreetMap ways (cross-checked against `tradabachkhoa`, maximum centroid drift `49.5 m`). Building coordinates $(\phi_i, \lambda_i)$ are computed via a shifted Green's-theorem shoelace centroid (`accurate_centroid`) to avoid floating-point cancellation on geographic coordinates.

For any two buildings $i, j$, the great-circle Haversine distance (Earth radius $R = 6{,}371{,}000\text{ m}$) is:

$$d_{\text{hav}}(i, j) = 2R \arcsin\!\left(\min\!\left(1,\; \sqrt{\sin^2\!\left(\frac{\Delta \phi}{2}\right) + \cos\phi_i \cos\phi_j \sin^2\!\left(\frac{\Delta \lambda}{2}\right)}\right)\right)$$

### 1.2 Pedestrian Tortuosity & Public Road-Crossing Penalty

Campus pedestrian distance scales geodesic distance by an empirical walkway tortuosity factor $\tau = 1.28$:

$$d_{\text{walk}}(i, j) = 1.28 \cdot d_{\text{hav}}(i, j)$$

Pedestrian travel time in minutes assumes mean campus walking speed $v_{\text{walk}} = 75.0\text{ m/min}$ ($1.25\text{ m/s}$) plus a fixed $1.2\text{ min}$ ($72\text{ s}$) public road-crossing wait penalty:

$$t_{\text{walk}}(i, j) = \frac{1.28 \cdot d_{\text{hav}}(i, j)}{75.0} + 1.2 \cdot c_{\text{road}}(i, j)$$

where $c_{\text{road}}(i, j) \in \{0, 1\}$ models HUST's arterial road splits around the main campus at No. 1 Dai Co Viet, Bach Mai, Ha Noi (bounded by Dai Co Viet Street, Giai Phong Street, Tran Dai Nghia Street, Ta Quang Buu Street, and Le Thanh Nghi Street, accessed via the `4` official gates: `Main Gate (No. 1 Dai Co Viet)`, `Dai Co Viet Gate (C2)`, `Parabol Gate (Giai Phong)`, and `Tran Dai Nghia Gate`):

- Define $\text{west\_of\_tdn}(b) \iff b.\text{zone} \in \{\texttt{C}, \texttt{D}, \texttt{TQB}\} \land b.\text{code} \neq \texttt{No5-40TQB}$.
- For $i = j$: $c_{\text{road}}(i, i) = 0$ and $t_{\text{walk}}(i, i) = 0$.
- For $i \neq j$: $c_{\text{road}}(i, j) = 1$ if and only if:
  1. $\text{west\_of\_tdn}(i) \neq \text{west\_of\_tdn}(j)$ (crossing Tran Dai Nghia Street between the West academic core and the East `B1`/`TC`/dormitory/Ta Quang Buu annex corridor), **or**
  2. $(i.\text{code} = \texttt{T}) \neq (j.\text{code} = \texttt{T})$ (crossing Le Thanh Nghi Street to/from Building `T`).

### 1.3 Storage, Symmetry & Formal Verification

- The ETL script precomputes all $\binom{51}{2} = \frac{51 \times 50}{2} = 1{,}275$ unordered pairs across all `51` campus buildings and stores `(distance_meters, walk_minutes)` in `public.building_walk_times`.
- `public.v_building_walk_times_symmetric` projects both $(i, j)$ and $(j, i)$ directions for $O(1)$ lookup by the recommender (same building returns `0.0 min`; missing fallback defaults to `6.0 min`).
- In `formal/OufmSpec/Recommender.lean`, exact rational arithmetic (`walkTimeRaw = 128 * dHav + 9000 * c_road` in $1/7500\text{ min}$ units across zones `WestMain`, `EastB`, `SouthT`) proves non-negativity, symmetry, zero self-distance, geodesic monotonicity, and strict road-crossing increase.

| Building Pair | Walk Distance (`1.28 * d_hav`) | Crosses Public Road | `t_walk` (min) |
| :--- | :---: | :---: | :---: |
| `D3 <-> D5` | `60 m` | No | `0.79` |
| `C7 <-> D3` | `118 m` | No | `1.57` |
| `C7 <-> D5` | `178 m` | No | `2.37` |
| `C7 <-> TQB` | `208 m` | No | `2.77` |
| `C7 <-> B1` | `256 m` | Yes (Trần Đại Nghĩa) | `4.61` |

---

## 2. Binary Room Availability Interval Engine

**Sources:** `crates/bk-domain/src/time_slots.rs`, `crates/bk-server/src/handlers/rooms.rs`, `migrations/0004_timetable_and_bookings.sql`, `formal/OufmSpec/Interval.lean`.

### 2.1 Half-Open Interval Algebra

Every scheduled slot and query window is represented as a non-empty half-open minute-of-day interval $I = [s, e)$ with integer bounds $0 \le s < e \le 1440$ (`MinuteRange`), corresponding directly to PostgreSQL `TSTZRANGE '[start_at, end_at)'`.

- **HUST Shifts (`Kíp`):** Morning `[405, 705)` (`06:45–11:45`), Afternoon `[750, 1050)` (`12:30–17:30`), Evening `[1065, 1290)` (`17:45–21:30`), spanning `15` official `Tiết` periods (`HUST_PERIODS`).
- **Strict Overlap Predicate:**
  $$\text{overlaps}([s_1, e_1),\; [s_2, e_2)) \iff s_1 < e_2 \;\land\; s_2 < e_1$$
- **Back-to-Back Adjacency:** Edge-touching intervals such as `[405, 605)` (`06:45–10:05`) and `[605, 705)` (`10:05–11:45`) satisfy $e_1 = s_2$ and are strictly disjoint (`edge_touching_disjoint` in `OufmSpec/Interval.lean`).

### 2.2 Occupied Set Construction & Strict Binary Classification

Given a query $(d, w, \text{dow}, W = [s_q, e_q))$ in Vietnam ICT (`UTC+07:00`, where HUST day-of-week $\text{dow} \in \{2, \dots, 8\}$ maps Monday `= 2` .. Sunday `= 8`):

1. Collect all single-term timetable intervals for room $r$ from `public.tkb_schedules` where `day_of_week = dow` and `w = ANY(weeks)`.
2. Collect all committed bookings/relocations for room $r$ from `public.room_allocations` where `status IN ('active', 'checked_in')` overlapping the ICT calendar day $[d\text{ 00:00 ICT}, d+1\text{ 00:00 ICT})$, clipped to $[0, 1440)$ via `clip_utc_range_to_ict_day()`.
3. Let $O(r)$ be the union of these occupied intervals. Room $r$'s availability state is deterministically classified as:

$$\text{state}(r, W) = \begin{cases} \texttt{maintenance} & \text{if } r.\text{status} \in \{\texttt{maintenance}, \texttt{closed}, \texttt{degraded}\} \\ \texttt{occupied} & \text{else if } \exists\, I \in O(r) : \text{overlaps}(I, W) \\ \texttt{free} & \text{otherwise} \end{cases}$$

Any overlap — even a single minute — classifies the room as `occupied` (`no_partial_overlap_leak` in `OufmSpec/Interval.lean`). The legacy `summary.free_partial` counter is always `0`.

### 2.3 Sweep-Line Free Gaps & Concurrent Double-Booking Prevention

- **`free_gaps(occupied, window)`:** Clips each interval in $O(r)$ to $W$, sorts by `(start_min, end_min)` in $O(k \log k)$, and sweeps a cursor $c$ from $s_q$ to $e_q$, emitting $[c, I.\text{start})$ whenever $I.\text{start} > c$ and advancing $c \leftarrow \max(c, I.\text{end})$. Used alongside `next_event` to populate `"free_until_text"` and `"next_class"` metadata.
- **Display Ordering:** `building_display_priority()` ranks flagship campus buildings first (`C7`, `B1`, `D3..D9`, `TQB`, `TC`, `C1..C10`, `T`), remaining main campus buildings next, and off-campus annex blocks (`15B*`, `NO*`) last.
- **ACID Double-Booking Prevention:** Every booking commit and fault relocation acquires transaction-scoped advisory locks `pg_advisory_xact_lock(1, room.lock_key)` in ascending `lock_key` order before inserting into `public.room_allocations`, where PostgreSQL enforces the mathematical exclusion constraint:

```sql
CONSTRAINT no_overlapping_active_room_allocations EXCLUDE USING gist (
    room_id WITH =,
    time_range WITH &&
) WHERE (status IN ('active', 'checked_in'))
```

Any concurrent overlap raises PostgreSQL `SQLSTATE 23P01`, translated deterministically into HTTP `409 Conflict` (`room_conflict`).

---

## 3. Multi-Criteria Room Recommender

**Sources:** `crates/bk-domain/src/recommender.rs`, `crates/bk-server/src/handlers/bookings.rs`, `formal/OufmSpec/Recommender.lean`.

The recommender ranks free candidate rooms for lecturer make-up classes (`Học bù`) and emergency fault relocation via a 5-stage pipeline.

### Stage 1: Hard Feasibility Filter & Lab Exclusion Invariant

Before scoring, SQL (`bookings.rs`) and `recommend_rooms()` (`recommender.rs`) discard any candidate $c$ that fails ANY hard constraint:

1. **Lab Exclusion Invariant:** `c.is_bookable = FALSE` or `c.room_kind == Lab` (laboratories are **never** recommended or bookable).
2. **Schedule Availability:** Room overlaps any single-term `tkb_schedules` row or active `room_allocations` row in the target window, or equals `exclude_room_id`.
3. **Operational Status:** `c.status ∈ {Maintenance, Closed}` (`Degraded` rooms remain feasible but incur a Stage-2 reliability penalty).
4. **Capacity:** `c.effective_capacity < req.attendees`.
5. **Mandatory Equipment:** Any tag in `req.required_equipment` is absent from `c.equipment_tags`.

### Stage 2: 5-Axis Bounded Objective Vector $f(c) \in [0, 1]^5$ (All Minimized)

For every feasible candidate $c$, `compute_room_objectives()` computes 5 bounded minimization objectives:

1. **Axis 1 — `CapacityFit` (Seat Waste):**
   $$f_1(c) = \begin{cases} 1 & \text{if } C_{\text{eff}}(c) = 0 \\ \text{clamp}\!\left(\dfrac{\max(C_{\text{eff}}(c) - A,\; 0)}{C_{\text{eff}}(c)},\; 0,\; 1\right) & \text{otherwise} \end{cases}$$
   where $A = \text{req.attendees}$ and $C_{\text{eff}}(c) = c.\text{effective\_capacity}$.

2. **Axis 2 — `WalkAndFloor` (Horizontal OSM Walk + Vertical Climb):**
   $$w_{\text{eff}}(c) = \max(t_{\text{walk}}(c),\; 0) + \max(\text{floor}(c) - 1,\; 0) \cdot c_{\text{vert}}(c)$$
   where $c_{\text{vert}} = 0.10\text{ min/floor}$ if `has_elevator = true`, else $0.35\text{ min/floor}$ (stairs). Normalized against `max_walk_minutes` (default `10.0 min`):
   $$f_2(c) = \text{clamp}\!\left(\frac{w_{\text{eff}}(c)}{\max(W_{\max},\; 1.0)},\; 0,\; 1\right)$$

3. **Axis 3 — `EquipmentFit` (IDF-Weighted Overprovisioning + Missing Preferred Gear):**
   Let $T_c$ be the unique equipment tags of room $c$, $T_{\text{need}} = T_{\text{req}} \cup T_{\text{pref}}$, $N$ the total candidate pool size, and $n_t$ the number of candidate rooms having tag $t$. With $\text{idf}(t) = \ln\!\left(1 + \frac{N}{1 + n_t}\right)$:
   $$\text{overprov}(c) = \text{clamp}\!\left(\frac{\sum_{t \in T_c \setminus T_{\text{need}}} \text{idf}(t)}{\sum_{t \in T_c} \text{idf}(t) + 10^{-9}},\; 0,\; 1\right), \qquad \text{missing\_pref}(c) = \frac{|T_{\text{pref}} \setminus T_c|}{|T_{\text{pref}}|}$$
   (with $\text{missing\_pref} = 0$ if $T_{\text{pref}} = \emptyset$), combined as:
   $$f_3(c) = \text{clamp}\!\left(0.45 \cdot \text{overprov}(c) + 0.55 \cdot \text{missing\_pref}(c),\; 0,\; 1\right)$$

4. **Axis 4 — `BuildingTierFit` (Governance & Room-Kind Alignment):**
   Deterministic cost lookup `building_tier_alignment_cost(purpose, building_tier, room_kind) ∈ [0.0, 0.85]`:
   - `MakeupClass | Exam`: `GovernedSmartBuilding` + classroom/lecture hall `= 0.00`; `StandardLectureHall` + classroom/lecture hall `= 0.05`; `SpecializedLabBuilding` + lab `= 0.40`; `LibraryComplex` `= 0.70`; other `= 0.25`.
   - `TqbGroupStudy`: `LibraryComplex` + `TqbGroupStudy` `= 0.00`; other `LibraryComplex` `= 0.20`; non-library `= 0.85`.
   - `ClubEvent | Seminar`: `Auditorium | Meeting | LectureHall` `= 0.05`; `GovernedSmartBuilding` `= 0.10`; `StandardLectureHall` `= 0.20`; other `= 0.35`.
   - `MaintenanceBlock`: `0.00`.

5. **Axis 5 — `ReliabilityHealth` (Operational Fault Hazard):**
   $$h(c) = 0.40 \cdot \text{open\_incident\_count}(c) + s_{\text{pen}}(c), \qquad f_5(c) = \text{clamp}\!\left(1 - e^{-h(c)},\; 0,\; 1\right)$$
   where $s_{\text{pen}} = 0.0$ (`Available`), $0.65$ (`Degraded`), or $2.5$ (`Maintenance | Closed`).

### Stage 3: Pareto-Skyline Shell Peeling

Strict Pareto dominance on $\mathbb{R}^5$:

$$a \prec b \iff \big(\forall j \in \{1..5\},\; a_j \le b_j\big) \;\land\; \big(\exists j \in \{1..5\},\; a_j < b_j\big)$$

`peel_pareto_shells()` iteratively extracts the non-dominated frontier $P_1$, removes $P_1$ from the pool, extracts $P_2$, and repeats until all feasible rooms are partitioned into Pareto shells $P_1, P_2, \dots, P_m$.

### Stage 4: Skyline-Anchored CRITIC Weighting & Preset Blending

To prevent **decoy-induced rank reversal** (proven in `OufmSpec/Recommender.lean::decoy_independence_ranking`), ideal/nadir bounds $(z^{\text{ideal}}, z^{\text{nadir}})$ and objective CRITIC weights are computed **strictly on shell $P_1$**:

- If $|P_1| \le 2$, $w^{\text{CRITIC}} = [0.2, 0.2, 0.2, 0.2, 0.2]$.
- Otherwise, normalize each $c \in P_1$ along axis $j$ to $\tilde{f}_{ij} = (f_{ij} - z_j^{\text{ideal}}) / (z_j^{\text{nadir}} - z_j^{\text{ideal}})$ (or `0` if span $\le 10^{-12}$), compute population standard deviation $\sigma_j$ and Pearson correlation matrix $r_{jk} \in [-1, 1]$, and compute information content:
  $$I_j = \sigma_j \sum_{k=1}^{5} (1 - r_{jk}), \qquad w_j^{\text{CRITIC}} = \frac{I_j}{\sum_{m=1}^{5} I_m}$$
- Blend geometrically with the caller's normalized `WeightPreset` vector $w^{\text{preset}}$ using $\beta = \text{critic\_blend\_beta}$ (default `0.30`, floor $10^{-6}$):
  $$w_j^{\text{eff}} = \frac{\max(w_j^{\text{CRITIC}}, 10^{-6})^{\beta} \cdot (w_j^{\text{preset}})^{1-\beta}}{\sum_{m=1}^{5} \max(w_m^{\text{CRITIC}}, 10^{-6})^{\beta} \cdot (w_m^{\text{preset}})^{1-\beta}}$$

| `WeightPreset` | `CapacityFit` | `WalkAndFloor` | `EquipmentFit` | `BuildingTierFit` | `ReliabilityHealth` |
| :--- | :---: | :---: | :---: | :---: | :---: |
| `balanced` | `0.25` | `0.25` | `0.18` | `0.16` | `0.16` |
| `closest_walk` | `0.20` | `0.44` | `0.14` | `0.10` | `0.12` |
| `makeup_class` (default) | `0.28` | `0.30` | `0.18` | `0.12` | `0.12` |
| `fault_relocation` | `0.24` | `0.32` | `0.16` | `0.08` | `0.20` |
| `lab_exact` | `0.22` | `0.14` | `0.36` | `0.14` | `0.14` |

### Stage 5: Augmented Chebyshev Scalarization, Tie-Breaking & Sensitivity

For each candidate $c$ in shell $P_k$, compute $P_1$-anchored normalized regret $r_j(c) = \max\big((f_j(c) - z_j^{\text{ideal}}) / (z_j^{\text{nadir}} - z_j^{\text{ideal}}), 0\big)$ (falling back to $\max(f_j(c) - z_j^{\text{ideal}}, 0)$ when span $\le 10^{-12}$), shifted by $\varepsilon = 10^{-4}$ (`DEFAULT_UTOPIAN_EPSILON`), and evaluate with augmentation factor $\rho = 0.05$ (`DEFAULT_AUGMENTATION_RHO`):

$$S_{\text{Cheb}}(c) = \max_{j \in \{1..5\}} \Big(w_j^{\text{eff}} \big(r_j(c) + \varepsilon\big)\Big) + \rho \sum_{j=1}^{5} \big(r_j(c) + \varepsilon\big)$$

- **Ranking & Deterministic Tie-Breaking:** Shells are emitted strictly in order $P_1, P_2, \dots$; within each shell, rooms are sorted by `(chebyshev_score.total_cmp ASC, room_code ASC)`.
- **Explainability & Diagnostics:** Each result exposes `fit_score_pct = round((1 - clamp(S_Cheb, 0, 1)) * 1000) / 10`, `dominant_regret_axis` ($\arg\max_j w_j^{\text{eff}}(r_j + \varepsilon)$), Vietnamese human-readable `reasons_vi`, $L_1$ top-1 weight stability radius on $P_1$:
  $$\Delta_{L_1} = \max\!\left(\frac{s_2 - s_1}{2(1 + \varepsilon)},\; 0\right)$$
  and VIKOR near-tie detection (`vikor_near_tie_top2 := spread <= 1e-12 ∨ (s2 - s1) < spread / (|P_1| - 1)`).
