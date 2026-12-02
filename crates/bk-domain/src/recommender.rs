//! 5-Axis **Pareto-Skyline + CRITIC + Augmented Chebyshev** Room Recommender
//! for HUST Lecturer Make-Up Classes (`Học bù`) and Emergency Fault Relocation.
//!
//! Minimizes 5 bounded objectives in `[0, 1]^5`:
//! 1. `CapacityFit`: seat waste `(effective_capacity - attendees) / effective_capacity`
//! 2. `WalkAndFloor`: OSM walking time + floor/elevator vertical travel penalty
//! 3. `EquipmentFit`: IDF-weighted equipment overprovisioning + missing preferred gear
//! 4. `BuildingTierFit`: governance & room-kind alignment with requested booking purpose
//! 5. `ReliabilityHealth`: operational fault hazard (`1 - exp(-hazard)`)

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::policy::{BookingPurpose, BuildingGovernanceTier, RoomKind, RoomStatus};

pub const NUM_OBJECTIVES: usize = 5;
pub const DEFAULT_UTOPIAN_EPSILON: f64 = 1e-4;
pub const DEFAULT_AUGMENTATION_RHO: f64 = 0.05;
pub const DEFAULT_CRITIC_BLEND_BETA: f64 = 0.30;

const NORM_EPSILON: f64 = 1e-9;
const WEIGHT_FLOOR: f64 = 1e-6;
const STAIR_MINUTES_PER_FLOOR: f64 = 0.35;
const ELEVATOR_MINUTES_PER_FLOOR: f64 = 0.10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveAxis {
    CapacityFit,
    WalkAndFloor,
    EquipmentFit,
    BuildingTierFit,
    ReliabilityHealth,
}

impl ObjectiveAxis {
    pub const ALL: [Self; NUM_OBJECTIVES] = [
        Self::CapacityFit,
        Self::WalkAndFloor,
        Self::EquipmentFit,
        Self::BuildingTierFit,
        Self::ReliabilityHealth,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeightPreset {
    Balanced,
    ClosestWalk,
    MakeupClass,
    FaultRelocation,
    LabExact,
}

impl WeightPreset {
    #[must_use]
    pub const fn weights(self) -> [f64; NUM_OBJECTIVES] {
        match self {
            Self::Balanced => [0.25, 0.25, 0.18, 0.16, 0.16],
            Self::ClosestWalk => [0.20, 0.44, 0.14, 0.10, 0.12],
            Self::MakeupClass => [0.28, 0.30, 0.18, 0.12, 0.12],
            Self::FaultRelocation => [0.24, 0.32, 0.16, 0.08, 0.20],
            Self::LabExact => [0.22, 0.14, 0.36, 0.14, 0.14],
        }
    }
}

/// Candidate free room snapshot supplied to the recommender.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoomCandidateInput {
    pub room_id: Uuid,
    pub room_code: String,
    pub building_code: String,
    pub building_tier: BuildingGovernanceTier,
    pub room_kind: RoomKind,
    pub status: RoomStatus,
    pub effective_capacity: u32,
    pub floor: i16,
    pub has_elevator: bool,
    /// OSM pedestrian walking time in minutes from the anchor building (`0.0` if same building).
    pub walk_minutes: f64,
    /// Equipment feature keys available in the room (e.g. `"projector"`, `"ac"`, `"mic"`, `"pc_lab"`).
    pub equipment_tags: Vec<String>,
    /// Active open incident count affecting this room.
    pub open_incident_count: u32,
}

/// Caller's search preferences for make-up class or fault relocation ranking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoomRecommendationRequest {
    pub purpose: BookingPurpose,
    pub attendees: u32,
    pub required_equipment: Vec<String>,
    pub preferred_equipment: Vec<String>,
    pub max_walk_minutes: f64,
    pub preset: WeightPreset,
    pub critic_blend_beta: f64,
    pub rho: f64,
    pub utopian_epsilon: f64,
}

impl Default for RoomRecommendationRequest {
    fn default() -> Self {
        Self {
            purpose: BookingPurpose::MakeupClass,
            attendees: 45,
            required_equipment: Vec::new(),
            preferred_equipment: Vec::new(),
            max_walk_minutes: 10.0,
            preset: WeightPreset::MakeupClass,
            critic_blend_beta: DEFAULT_CRITIC_BLEND_BETA,
            rho: DEFAULT_AUGMENTATION_RHO,
            utopian_epsilon: DEFAULT_UTOPIAN_EPSILON,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct RankedRoomRecommendation {
    pub room_id: Uuid,
    pub room_code: String,
    pub building_code: String,
    pub building_tier: BuildingGovernanceTier,
    pub effective_capacity: u32,
    pub floor: i16,
    pub walk_minutes: f64,
    pub effective_walk_minutes: f64,
    pub pareto_shell: usize,
    pub chebyshev_score: f64,
    pub fit_score_pct: f64,
    pub dominant_regret_axis: ObjectiveAxis,
    pub raw_objectives: [f64; NUM_OBJECTIVES],
    pub reasons_vi: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct RecommendationOutput {
    pub ranked: Vec<RankedRoomRecommendation>,
    pub effective_weights: [f64; NUM_OBJECTIVES],
    pub critic_weights: [f64; NUM_OBJECTIVES],
    pub pareto_shell_1_size: usize,
    pub stability_radius_l1: f64,
    pub vikor_near_tie_top2: bool,
    pub filtered_out_count: usize,
}

#[derive(Debug, Clone)]
struct ScoredCandidate<'a> {
    input: &'a RoomCandidateInput,
    effective_walk_minutes: f64,
    objectives: [f64; NUM_OBJECTIVES],
}

/// Floor + elevator vertical travel penalty in equivalent walking minutes.
#[must_use]
pub fn floor_walk_penalty_minutes(floor: i16, has_elevator: bool) -> f64 {
    let climb = f64::from((floor - 1).max(0));
    if has_elevator {
        climb * ELEVATOR_MINUTES_PER_FLOOR
    } else {
        climb * STAIR_MINUTES_PER_FLOOR
    }
}

/// Computes the 5-axis bounded objective vector in `[0, 1]^5` (lower is better).
#[must_use]
pub fn compute_room_objectives(
    cand: &RoomCandidateInput,
    req: &RoomRecommendationRequest,
    total_rooms: usize,
    tag_room_counts: &BTreeMap<String, usize>,
) -> ([f64; NUM_OBJECTIVES], f64) {
    // Axis 1: Seat waste (0.0 = exact fit, approaches 1.0 when massively oversized)
    let f1 = if cand.effective_capacity == 0 {
        1.0
    } else {
        let waste = cand.effective_capacity.saturating_sub(req.attendees);
        (f64::from(waste) / f64::from(cand.effective_capacity)).clamp(0.0, 1.0)
    };

    // Axis 2: OSM walk time + floor/elevator penalty
    let effective_walk =
        cand.walk_minutes.max(0.0) + floor_walk_penalty_minutes(cand.floor, cand.has_elevator);
    let max_walk = req.max_walk_minutes.max(1.0);
    let f2 = (effective_walk / max_walk).clamp(0.0, 1.0);

    // Axis 3: Equipment match (excess scarce equipment IDF + missing preferred tags)
    let room_tags: BTreeSet<&str> = cand.equipment_tags.iter().map(String::as_str).collect();
    let needed_tags: BTreeSet<&str> = req
        .required_equipment
        .iter()
        .chain(req.preferred_equipment.iter())
        .map(String::as_str)
        .collect();
    let total_f = (total_rooms.max(1)) as f64;
    let mut total_idf = 0.0;
    let mut excess_idf = 0.0;
    for tag in &room_tags {
        let count = tag_room_counts.get(*tag).copied().unwrap_or(0) as f64;
        let idf = (1.0 + total_f / (1.0 + count)).ln();
        total_idf += idf;
        if !needed_tags.contains(tag) {
            excess_idf += idf;
        }
    }
    let overprov = (excess_idf / (total_idf + NORM_EPSILON)).clamp(0.0, 1.0);
    let missing_pref = if req.preferred_equipment.is_empty() {
        0.0
    } else {
        let missing = req
            .preferred_equipment
            .iter()
            .filter(|t| !room_tags.contains(t.as_str()))
            .count();
        (missing as f64) / (req.preferred_equipment.len() as f64)
    };
    let f3 = (0.45 * overprov + 0.55 * missing_pref).clamp(0.0, 1.0);

    // Axis 4: Building governance tier & room kind alignment
    let f4 = building_tier_alignment_cost(req.purpose, cand.building_tier, cand.room_kind);

    // Axis 5: Reliability & operational health risk
    let status_penalty = match cand.status {
        RoomStatus::Available => 0.0,
        RoomStatus::Degraded => 0.65,
        RoomStatus::Maintenance | RoomStatus::Closed => 2.5,
    };
    let hazard = 0.40 * f64::from(cand.open_incident_count) + status_penalty;
    let f5 = (1.0 - (-hazard).exp()).clamp(0.0, 1.0);

    ([f1, f2, f3, f4, f5], effective_walk)
}

fn building_tier_alignment_cost(
    purpose: BookingPurpose,
    tier: BuildingGovernanceTier,
    kind: RoomKind,
) -> f64 {
    match purpose {
        BookingPurpose::MakeupClass | BookingPurpose::Exam => match (tier, kind) {
            (
                BuildingGovernanceTier::StandardLectureHall,
                RoomKind::Classroom | RoomKind::LectureHall,
            ) => 0.05,
            (
                BuildingGovernanceTier::GovernedSmartBuilding,
                RoomKind::Classroom | RoomKind::LectureHall,
            ) => 0.00,
            (BuildingGovernanceTier::SpecializedLabBuilding, RoomKind::Lab) => 0.40,
            (BuildingGovernanceTier::LibraryComplex, _) => 0.70,
            _ => 0.25,
        },
        BookingPurpose::LabSession => match (tier, kind) {
            (_, RoomKind::Lab | RoomKind::Workshop) => 0.00,
            (BuildingGovernanceTier::SpecializedLabBuilding, _) => 0.10,
            (BuildingGovernanceTier::GovernedSmartBuilding, _) => 0.25,
            _ => 0.75,
        },
        BookingPurpose::TqbGroupStudy => match (tier, kind) {
            (BuildingGovernanceTier::LibraryComplex, RoomKind::TqbGroupStudy) => 0.00,
            (BuildingGovernanceTier::LibraryComplex, _) => 0.20,
            _ => 0.85,
        },
        BookingPurpose::ClubEvent | BookingPurpose::Seminar => match (tier, kind) {
            (_, RoomKind::Auditorium | RoomKind::Meeting | RoomKind::LectureHall) => 0.05,
            (BuildingGovernanceTier::GovernedSmartBuilding, _) => 0.10,
            (BuildingGovernanceTier::StandardLectureHall, _) => 0.20,
            _ => 0.35,
        },
        BookingPurpose::MaintenanceBlock => 0.0,
    }
}

/// Strict Pareto dominance (`a` dominates `b` on 5-axis minimization).
#[must_use]
pub fn pareto_dominates(a: &[f64; NUM_OBJECTIVES], b: &[f64; NUM_OBJECTIVES]) -> bool {
    let mut strictly_better = false;
    for j in 0..NUM_OBJECTIVES {
        if a[j] > b[j] {
            return false;
        }
        if a[j] < b[j] {
            strictly_better = true;
        }
    }
    strictly_better
}

/// Runs the full 5-axis Pareto-Skyline + CRITIC + Augmented Chebyshev room recommendation pipeline.
#[must_use]
pub fn recommend_rooms(
    candidates: &[RoomCandidateInput],
    req: &RoomRecommendationRequest,
) -> RecommendationOutput {
    let uniform = [1.0 / (NUM_OBJECTIVES as f64); NUM_OBJECTIVES];

    // 1. Hard feasibility filter: available/degraded (never maintenance/closed), capacity >= attendees, required equipment present
    let mut tag_counts: BTreeMap<String, usize> = BTreeMap::new();
    for c in candidates {
        let unique: BTreeSet<&str> = c.equipment_tags.iter().map(String::as_str).collect();
        for t in unique {
            *tag_counts.entry(t.to_owned()).or_insert(0) += 1;
        }
    }

    let mut feasible: Vec<ScoredCandidate<'_>> = Vec::new();
    for c in candidates {
        if c.room_kind == RoomKind::Lab {
            continue;
        }
        if matches!(c.status, RoomStatus::Maintenance | RoomStatus::Closed) {
            continue;
        }
        if c.effective_capacity < req.attendees {
            continue;
        }
        let room_tags: BTreeSet<&str> = c.equipment_tags.iter().map(String::as_str).collect();
        if !req
            .required_equipment
            .iter()
            .all(|t| room_tags.contains(t.as_str()))
        {
            continue;
        }
        let (objectives, effective_walk_minutes) =
            compute_room_objectives(c, req, candidates.len(), &tag_counts);
        feasible.push(ScoredCandidate {
            input: c,
            effective_walk_minutes,
            objectives,
        });
    }

    let filtered_out_count = candidates.len().saturating_sub(feasible.len());
    if feasible.is_empty() {
        return RecommendationOutput {
            ranked: Vec::new(),
            effective_weights: normalize_weights(req.preset.weights()),
            critic_weights: uniform,
            pareto_shell_1_size: 0,
            stability_radius_l1: 0.0,
            vikor_near_tie_top2: false,
            filtered_out_count,
        };
    }

    // 2. Peel Pareto shells P_1, P_2, ...
    let shells = peel_pareto_shells(feasible);
    let p1 = &shells[0];
    let p1_size = p1.len();

    // 3. Compute ideal/nadir & CRITIC weights strictly on P_1 (prevents decoy rank reversal!)
    let (z_ideal, z_nadir) = min_max_bounds(p1);
    let critic_weights = compute_critic_weights(p1);
    let effective_weights =
        blend_weights(critic_weights, req.preset.weights(), req.critic_blend_beta);
    let eps = req.utopian_epsilon.max(1e-9);
    let rho = req.rho.max(1e-9);

    let mut ranked = Vec::with_capacity(candidates.len() - filtered_out_count);
    let mut p1_scores = Vec::with_capacity(p1_size);

    for (shell_idx, shell) in shells.iter().enumerate() {
        let shell_number = shell_idx + 1;
        let mut shell_ranked = Vec::with_capacity(shell.len());

        for sc in shell {
            let mut max_weighted = f64::NEG_INFINITY;
            let mut dominant_idx = 0_usize;
            let mut sum_shifted = 0.0;

            for j in 0..NUM_OBJECTIVES {
                let span = z_nadir[j] - z_ideal[j];
                let norm_regret = if span > 1e-12 {
                    ((sc.objectives[j] - z_ideal[j]) / span).max(0.0)
                } else {
                    (sc.objectives[j] - z_ideal[j]).max(0.0)
                };
                let shifted = norm_regret + eps;
                let w_regret = effective_weights[j] * shifted;
                sum_shifted += shifted;
                if w_regret > max_weighted {
                    max_weighted = w_regret;
                    dominant_idx = j;
                }
            }

            let chebyshev_score = max_weighted + rho * sum_shifted;
            let fit_score_pct =
                ((1.0 - chebyshev_score.clamp(0.0, 1.0)) * 100.0 * 10.0).round() / 10.0;
            let reasons_vi = build_reasons_vi(sc, req);

            shell_ranked.push(RankedRoomRecommendation {
                room_id: sc.input.room_id,
                room_code: sc.input.room_code.clone(),
                building_code: sc.input.building_code.clone(),
                building_tier: sc.input.building_tier,
                effective_capacity: sc.input.effective_capacity,
                floor: sc.input.floor,
                walk_minutes: (sc.input.walk_minutes * 10.0).round() / 10.0,
                effective_walk_minutes: (sc.effective_walk_minutes * 10.0).round() / 10.0,
                pareto_shell: shell_number,
                chebyshev_score,
                fit_score_pct,
                dominant_regret_axis: ObjectiveAxis::ALL[dominant_idx],
                raw_objectives: sc.objectives,
                reasons_vi,
            });
        }

        shell_ranked.sort_by(|a, b| {
            a.chebyshev_score
                .total_cmp(&b.chebyshev_score)
                .then_with(|| a.room_code.cmp(&b.room_code))
        });

        if shell_number == 1 {
            for item in &shell_ranked {
                p1_scores.push(item.chebyshev_score);
            }
        }
        ranked.extend(shell_ranked);
    }

    let (stability_radius_l1, vikor_near_tie_top2) = if p1_scores.len() < 2 {
        (1.0, false)
    } else {
        let s1 = p1_scores[0];
        let s2 = p1_scores[1];
        let s_max = p1_scores[p1_scores.len() - 1];
        let delta = ((s2 - s1) / (2.0 * (1.0 + eps))).max(0.0);
        let spread = s_max - s1;
        let dq = 1.0 / ((p1_scores.len() - 1) as f64);
        let near_tie = spread <= 1e-12 || (s2 - s1) < dq * spread;
        (delta, near_tie)
    };

    RecommendationOutput {
        ranked,
        effective_weights,
        critic_weights,
        pareto_shell_1_size: p1_size,
        stability_radius_l1,
        vikor_near_tie_top2,
        filtered_out_count,
    }
}

fn build_reasons_vi(sc: &ScoredCandidate<'_>, req: &RoomRecommendationRequest) -> Vec<String> {
    let mut out = Vec::with_capacity(4);
    if sc.input.walk_minutes <= 0.1 {
        out.push(format!(
            "Cùng tòa nhà {} (tầng {})",
            sc.input.building_code, sc.input.floor
        ));
    } else {
        out.push(format!(
            "Đi bộ {:.1} phút tới tòa {} (tầng {})",
            sc.input.walk_minutes, sc.input.building_code, sc.input.floor
        ));
    }
    out.push(format!(
        "Sức chứa {}/{} chỗ",
        req.attendees, sc.input.effective_capacity
    ));
    if sc.input.has_elevator && sc.input.floor >= 3 {
        out.push("Có thang máy".to_owned());
    }
    if sc.input.status == RoomStatus::Available && sc.input.open_incident_count == 0 {
        out.push("Thiết bị ổn định, không có sự cố mở".to_owned());
    } else if sc.input.open_incident_count > 0 {
        out.push(format!(
            "Có {} phản ánh CSVC đang mở",
            sc.input.open_incident_count
        ));
    }
    out
}

fn peel_pareto_shells<'a>(
    mut remaining: Vec<ScoredCandidate<'a>>,
) -> Vec<Vec<ScoredCandidate<'a>>> {
    let mut shells = Vec::new();
    while !remaining.is_empty() {
        let mut shell = Vec::new();
        let mut next_remaining = Vec::new();
        for i in 0..remaining.len() {
            let dominated = (0..remaining.len()).any(|j| {
                i != j && pareto_dominates(&remaining[j].objectives, &remaining[i].objectives)
            });
            if dominated {
                next_remaining.push(remaining[i].clone());
            } else {
                shell.push(remaining[i].clone());
            }
        }
        if shell.is_empty() {
            shells.push(next_remaining);
            break;
        }
        shells.push(shell);
        remaining = next_remaining;
    }
    shells
}

fn min_max_bounds(rooms: &[ScoredCandidate<'_>]) -> ([f64; NUM_OBJECTIVES], [f64; NUM_OBJECTIVES]) {
    let mut z_min = [f64::INFINITY; NUM_OBJECTIVES];
    let mut z_max = [f64::NEG_INFINITY; NUM_OBJECTIVES];
    for room in rooms {
        for j in 0..NUM_OBJECTIVES {
            if room.objectives[j] < z_min[j] {
                z_min[j] = room.objectives[j];
            }
            if room.objectives[j] > z_max[j] {
                z_max[j] = room.objectives[j];
            }
        }
    }
    (z_min, z_max)
}

fn compute_critic_weights(p1: &[ScoredCandidate<'_>]) -> [f64; NUM_OBJECTIVES] {
    let uniform = [1.0 / (NUM_OBJECTIVES as f64); NUM_OBJECTIVES];
    let n = p1.len();
    if n <= 2 {
        return uniform;
    }

    let (z_min, z_max) = min_max_bounds(p1);
    let mut norm = vec![[0.0_f64; NUM_OBJECTIVES]; n];
    let mut means = [0.0_f64; NUM_OBJECTIVES];

    for (i, room) in p1.iter().enumerate() {
        for j in 0..NUM_OBJECTIVES {
            let span = z_max[j] - z_min[j];
            let v = if span > 1e-12 {
                (room.objectives[j] - z_min[j]) / span
            } else {
                0.0
            };
            norm[i][j] = v;
            means[j] += v;
        }
    }
    let nf = n as f64;
    for mean in &mut means {
        *mean /= nf;
    }

    let mut stds = [0.0_f64; NUM_OBJECTIVES];
    for j in 0..NUM_OBJECTIVES {
        let mut ss = 0.0;
        for row in &norm {
            let d = row[j] - means[j];
            ss += d * d;
        }
        stds[j] = (ss / nf).sqrt();
    }

    let mut info = [0.0_f64; NUM_OBJECTIVES];
    let mut info_sum = 0.0;
    for j in 0..NUM_OBJECTIVES {
        if stds[j] <= 1e-12 {
            continue;
        }
        let mut conflict = 0.0;
        for k in 0..NUM_OBJECTIVES {
            let corr = if j == k {
                1.0
            } else if stds[k] <= 1e-12 {
                0.0
            } else {
                let mut cov = 0.0;
                for row in &norm {
                    cov += (row[j] - means[j]) * (row[k] - means[k]);
                }
                ((cov / nf) / (stds[j] * stds[k])).clamp(-1.0, 1.0)
            };
            conflict += 1.0 - corr;
        }
        info[j] = stds[j] * conflict;
        info_sum += info[j];
    }

    if info_sum <= 1e-12 {
        return uniform;
    }
    let mut weights = [0.0_f64; NUM_OBJECTIVES];
    for j in 0..NUM_OBJECTIVES {
        weights[j] = info[j] / info_sum;
    }
    weights
}

fn normalize_weights(raw: [f64; NUM_OBJECTIVES]) -> [f64; NUM_OBJECTIVES] {
    let mut clamped = [0.0_f64; NUM_OBJECTIVES];
    let mut sum = 0.0;
    for j in 0..NUM_OBJECTIVES {
        let v = raw[j].max(0.0);
        clamped[j] = v;
        sum += v;
    }
    if sum <= 1e-12 {
        return [1.0 / (NUM_OBJECTIVES as f64); NUM_OBJECTIVES];
    }
    for v in &mut clamped {
        *v /= sum;
    }
    clamped
}

fn blend_weights(
    critic: [f64; NUM_OBJECTIVES],
    preset: [f64; NUM_OBJECTIVES],
    beta: f64,
) -> [f64; NUM_OBJECTIVES] {
    let b = beta.clamp(0.0, 1.0);
    let pref = normalize_weights(preset);
    if b <= 1e-12 {
        return pref;
    }
    let mut raw = [0.0_f64; NUM_OBJECTIVES];
    for j in 0..NUM_OBJECTIVES {
        if pref[j] <= 0.0 {
            raw[j] = 0.0;
        } else {
            let c = critic[j].max(WEIGHT_FLOOR);
            raw[j] = c.powf(b) * pref[j].powf(1.0 - b);
        }
    }
    normalize_weights(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn mk_room(
        code: &str,
        building: &str,
        tier: BuildingGovernanceTier,
        cap: u32,
        floor: i16,
        elevator: bool,
        walk: f64,
        tags: &[&str],
        incidents: u32,
    ) -> RoomCandidateInput {
        RoomCandidateInput {
            room_id: Uuid::new_v4(),
            room_code: code.to_owned(),
            building_code: building.to_owned(),
            building_tier: tier,
            room_kind: RoomKind::Classroom,
            status: RoomStatus::Available,
            effective_capacity: cap,
            floor,
            has_elevator: elevator,
            walk_minutes: walk,
            equipment_tags: tags.iter().map(|s| (*s).to_owned()).collect(),
            open_incident_count: incidents,
        }
    }

    #[test]
    fn filters_undersized_and_maintenance_rooms_and_ranks_best_makeup_room() {
        let rooms = vec![
            mk_room(
                "D3-201",
                "D3",
                BuildingGovernanceTier::StandardLectureHall,
                65,
                2,
                false,
                1.5,
                &["projector", "ac"],
                0,
            ),
            mk_room(
                "C7-E403",
                "C7",
                BuildingGovernanceTier::GovernedSmartBuilding,
                60,
                4,
                true,
                0.0,
                &["projector", "ac"],
                0,
            ),
            mk_room(
                "D9-504",
                "D9",
                BuildingGovernanceTier::StandardLectureHall,
                140,
                5,
                false,
                6.2,
                &["projector", "ac"],
                1,
            ),
            mk_room(
                "D5-101",
                "D5",
                BuildingGovernanceTier::StandardLectureHall,
                30,
                1,
                false,
                1.0,
                &["projector"],
                0,
            ), // too small!
        ];
        let req = RoomRecommendationRequest {
            purpose: BookingPurpose::MakeupClass,
            attendees: 55,
            required_equipment: vec!["projector".to_owned()],
            preferred_equipment: vec!["ac".to_owned()],
            preset: WeightPreset::MakeupClass,
            ..Default::default()
        };

        let out = recommend_rooms(&rooms, &req);
        assert_eq!(out.filtered_out_count, 1); // D5-101 filtered
        assert_eq!(out.ranked.len(), 3);
        assert_eq!(out.ranked[0].room_code, "C7-E403"); // closest, exact fit, elevator, smart building
        assert_eq!(out.ranked[0].pareto_shell, 1);
        assert_eq!(out.ranked.last().unwrap().room_code, "D9-504");
    }

    #[test]
    fn decoy_insertion_preserves_pareto_top_ranking() {
        let base = vec![
            mk_room(
                "D3-201",
                "D3",
                BuildingGovernanceTier::StandardLectureHall,
                65,
                2,
                false,
                1.5,
                &["projector", "ac"],
                0,
            ),
            mk_room(
                "D5-301",
                "D5",
                BuildingGovernanceTier::StandardLectureHall,
                80,
                3,
                false,
                3.0,
                &["projector", "ac"],
                0,
            ),
        ];
        let mut with_decoys = base.clone();
        for idx in 0..6 {
            with_decoys.push(mk_room(
                &format!("D9-50{idx}"),
                "D9",
                BuildingGovernanceTier::StandardLectureHall,
                180,
                5,
                false,
                7.5,
                &["projector", "ac", "rare_rig"],
                2,
            ));
        }

        let req = RoomRecommendationRequest {
            attendees: 60,
            required_equipment: vec!["projector".to_owned()],
            preset: WeightPreset::ClosestWalk,
            ..Default::default()
        };
        let r1 = recommend_rooms(&base, &req);
        let r2 = recommend_rooms(&with_decoys, &req);
        assert_eq!(r1.ranked[0].room_code, r2.ranked[0].room_code);
        assert_eq!(r1.ranked[0].room_code, "D3-201");
    }

    #[test]
    fn laboratories_are_never_recommended_for_bookings() {
        let mut lab = mk_room(
            "B1-401",
            "B1",
            BuildingGovernanceTier::GovernedSmartBuilding,
            60,
            4,
            true,
            0.0,
            &["projector", "ac", "pc_lab"],
            0,
        );
        lab.room_kind = RoomKind::Lab;
        let classroom = mk_room(
            "B1-202",
            "B1",
            BuildingGovernanceTier::GovernedSmartBuilding,
            70,
            2,
            true,
            0.5,
            &["projector", "ac"],
            0,
        );
        let req = RoomRecommendationRequest {
            purpose: BookingPurpose::MakeupClass,
            attendees: 50,
            required_equipment: vec!["projector".to_owned()],
            ..Default::default()
        };
        let out = recommend_rooms(&[lab, classroom], &req);
        assert_eq!(out.filtered_out_count, 1);
        assert_eq!(out.ranked.len(), 1);
        assert_eq!(out.ranked[0].room_code, "B1-202");
    }
}
