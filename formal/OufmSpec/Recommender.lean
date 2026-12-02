/-
  OufmSpec.Recommender
  Formal verification of the HUST OUFM Room Recommender:
  1. Campus Walking-Time Model (`d_walk = 1.28 * d_hav`, `v_walk = 75 m/min`,
     road-crossing penalty `+1.2 min` across Phố Trần Đại Nghĩa / Đường Lê Thanh Nghị):
     exact rational scaling (`1 / 7500` min units), non-negativity, symmetry,
     zero self-distance, and monotonicity in geodesic distance.
  2. Strict Pareto Dominance (`irreflexive`, `asymmetric`, `transitive`) and
     Augmented Chebyshev Scalarization (strict monotonicity, Steuer-Choo optimality,
     and exact Decoy Independence on both the Pareto skyline and unique optimal rank).
-/
import OufmSpec.Types

namespace OufmSpec

/-! ### 1. HUST Campus Walking-Time Model (Exact Rational Scaling) -/

/-- Empirical HUST campus pedestrian walkway tortuosity numerator (`τ = 1.28 = 128 / 100`). -/
def tortuosityNum : Int := 128

/-- Tortuosity denominator (`100`). -/
def tortuosityDen : Int := 100

/-- Average campus pedestrian walking speed (`75 m/min = 1.25 m/s`). -/
def walkSpeedMPerMin : Int := 75

/-- Common exact rational denominator for walking time in minutes (`100 * 75 = 7500`).
    Every `walkTimeRaw` value `n` represents the exact rational duration `n / 7500` minutes. -/
def walkTimeDenom : Int := tortuosityDen * walkSpeedMPerMin

/-- Public road crossing wait penalty (`1.2 min = 72 s = 9000 / 7500 min`) when crossing
    Phố Trần Đại Nghĩa (WestMain ↔ EastB) or Đường Lê Thanh Nghị (↔ SouthT). -/
def roadCrossingPenaltyNum : Int := 9000

/-- Exact rational correspondence: `roadCrossingPenaltyNum / walkTimeDenom = 12 / 10 = 1.2 min`. -/
theorem roadCrossingPenalty_exact :
    roadCrossingPenaltyNum * 10 = 12 * walkTimeDenom := by
  decide

/-- Exact rational correspondence for walking component:
    `tortuosityNum / walkTimeDenom = 128 / (100 * 75) = 1.28 / 75 min/m`. -/
theorem walkDenom_exact : walkTimeDenom = 7500 := by
  decide

/-- Public road crossing indicator between two HUST campus zones:
    `true` iff pedestrian path crosses Phố Trần Đại Nghĩa or Đường Lê Thanh Nghị. -/
def crossesPublicRoad (z1 z2 : CampusZone) : Bool :=
  z1 != z2

theorem crossesPublicRoad_self (z : CampusZone) : crossesPublicRoad z z = false := by
  cases z <;> decide

theorem crossesPublicRoad_symm (z1 z2 : CampusZone) :
    crossesPublicRoad z1 z2 = crossesPublicRoad z2 z1 := by
  cases z1 <;> cases z2 <;> decide

/-- Exact scaled walking time numerator (`t_walk * 7500`) from geodesic distance `dHav` (meters)
    and road-crossing flag `crossesRoad`:
    `t_walk = (1.28 * d_hav) / 75 + 1.2 * c = (128 * d_hav + 9000 * c) / 7500`. -/
def walkTimeRaw (dHav : Int) (crossesRoad : Bool) : Int :=
  tortuosityNum * dHav + if crossesRoad then roadCrossingPenaltyNum else 0

/-- Abstract symmetric non-negative geodesic metric on campus buildings/nodes. -/
structure CampusWalkMetric (α : Type) where
  havDist : α → α → Int
  zone : α → CampusZone
  dist_nonneg : ∀ a b, 0 ≤ havDist a b
  dist_self : ∀ a, havDist a a = 0
  dist_symm : ∀ a b, havDist a b = havDist b a

/-- Exact scaled walking time (`t_walk * 7500`) between campus nodes `a` and `b`. -/
def walkTime {α : Type} (M : CampusWalkMetric α) (a b : α) : Int :=
  walkTimeRaw (M.havDist a b) (crossesPublicRoad (M.zone a) (M.zone b))

/-- **Walking-Time Non-Negativity Theorem**: `walkTime M a b ≥ 0` for all `a, b`. -/
theorem walkTime_nonneg {α : Type} (M : CampusWalkMetric α) (a b : α) :
    0 ≤ walkTime M a b := by
  unfold walkTime walkTimeRaw tortuosityNum roadCrossingPenaltyNum
  have hd : 0 ≤ M.havDist a b := M.dist_nonneg a b
  cases crossesPublicRoad (M.zone a) (M.zone b) <;> omega

/-- **Walking-Time Symmetry Theorem**: `walkTime M a b = walkTime M b a`. -/
theorem walkTime_symm {α : Type} (M : CampusWalkMetric α) (a b : α) :
    walkTime M a b = walkTime M b a := by
  unfold walkTime
  rw [M.dist_symm a b, crossesPublicRoad_symm (M.zone a) (M.zone b)]

/-- **Walking-Time Zero Self-Distance Theorem**: `walkTime M a a = 0`. -/
theorem walkTime_self {α : Type} (M : CampusWalkMetric α) (a : α) :
    walkTime M a a = 0 := by
  unfold walkTime walkTimeRaw
  rw [M.dist_self a, crossesPublicRoad_self (M.zone a)]
  decide

/-- **Walking-Time Monotonicity in Geodesic Distance**:
    Under the same road-crossing regime, larger geodesic distance never reduces walking time. -/
theorem walkTime_monotone_in_dist (d1 d2 : Int) (c : Bool) (hLe : d1 ≤ d2) :
    walkTimeRaw d1 c ≤ walkTimeRaw d2 c := by
  unfold walkTimeRaw tortuosityNum roadCrossingPenaltyNum
  cases c <;> omega

/-- Strict monotonicity in geodesic distance under identical road-crossing regime. -/
theorem walkTime_strictly_monotone_in_dist (d1 d2 : Int) (c : Bool) (hLt : d1 < d2) :
    walkTimeRaw d1 c < walkTimeRaw d2 c := by
  unfold walkTimeRaw tortuosityNum roadCrossingPenaltyNum
  cases c <;> omega

/-- Crossing a public road strictly adds walking time when geodesic distance does not decrease. -/
theorem walkTime_road_crossing_strictly_increases (d1 d2 : Int) (hLe : d1 ≤ d2) :
    walkTimeRaw d1 false < walkTimeRaw d2 true := by
  unfold walkTimeRaw tortuosityNum roadCrossingPenaltyNum
  simp
  omega

/-- Metric-level monotonicity: if `b` is no further than `c` from anchor `a` and
    shares the same road-crossing regime, then `walkTime M a b ≤ walkTime M a c`. -/
theorem walkTime_metric_monotone {α : Type} (M : CampusWalkMetric α) (a b c : α)
    (hDist : M.havDist a b ≤ M.havDist a c)
    (hCross : crossesPublicRoad (M.zone a) (M.zone b) = crossesPublicRoad (M.zone a) (M.zone c)) :
    walkTime M a b ≤ walkTime M a c := by
  unfold walkTime
  rw [hCross]
  exact walkTime_monotone_in_dist _ _ _ hDist

/-- Concrete HUST crossing witnesses (`C7 ↔ D3` same side vs `C7 ↔ B1` crossing Trần Đại Nghĩa
    and `B1 ↔ T` crossing Lê Thanh Nghị). -/
theorem hust_road_crossing_witnesses :
    crossesPublicRoad HustBuilding.C7.zone HustBuilding.D3.zone = false ∧
    crossesPublicRoad HustBuilding.C7.zone HustBuilding.B1.zone = true ∧
    crossesPublicRoad HustBuilding.B1.zone HustBuilding.T.zone = true := by
  decide

/-! ### 2. Strict Pareto Dominance Order -/

/-- Componentwise `≤` on equal-length fixed-point integer objective vectors (lower is better). -/
def vecLe (x y : List Int) : Prop :=
  x.length = y.length ∧
  ∀ (i : Nat) (hx : i < x.length) (hy : i < y.length), x[i] ≤ y[i]

/-- Strict Pareto dominance: `x` is no worse than `y` on every objective axis and
    strictly better (`<`) on at least one objective axis. -/
def paretoDominates (x y : List Int) : Prop :=
  vecLe x y ∧
  ∃ (i : Nat) (hx : i < x.length) (hy : i < y.length), x[i] < y[i]

/-- Executable componentwise `≤` decision procedure. -/
def vecLeBool : List Int → List Int → Bool
  | [], [] => true
  | x :: xs, y :: ys => decide (x ≤ y) && vecLeBool xs ys
  | _, _ => false

/-- Executable check for strict `<` on at least one axis. -/
def vecAnyLtBool : List Int → List Int → Bool
  | x :: xs, y :: ys => decide (x < y) || vecAnyLtBool xs ys
  | _, _ => false

/-- Executable strict Pareto dominance decision procedure. -/
def paretoDominatesBool (x y : List Int) : Bool :=
  vecLeBool x y && vecAnyLtBool x y

theorem vecLeBool_eq_true : ∀ (x y : List Int), vecLeBool x y = true ↔ vecLe x y
  | [], [] => by
    constructor
    · intro _; exact ⟨rfl, fun i hx _ => by simp at hx⟩
    · intro _; rfl
  | [], _ :: _ => by
    constructor
    · intro h; simp [vecLeBool] at h
    · intro ⟨hlen, _⟩; simp at hlen
  | _ :: _, [] => by
    constructor
    · intro h; simp [vecLeBool] at h
    · intro ⟨hlen, _⟩; simp at hlen
  | x :: xs, y :: ys => by
    constructor
    · intro h
      simp only [vecLeBool, Bool.and_eq_true, decide_eq_true_eq] at h
      obtain ⟨hxy, htail⟩ := h
      obtain ⟨hlen, hrest⟩ := (vecLeBool_eq_true xs ys).1 htail
      refine ⟨by simp [hlen], ?_⟩
      intro i hx hy
      cases i with
      | zero => exact hxy
      | succ k =>
        exact hrest k (Nat.lt_of_succ_lt_succ hx) (Nat.lt_of_succ_lt_succ hy)
    · intro ⟨hlen, hall⟩
      simp only [vecLeBool, Bool.and_eq_true, decide_eq_true_eq]
      refine ⟨hall 0 (by simp) (by simp), ?_⟩
      apply (vecLeBool_eq_true xs ys).2
      refine ⟨by simpa using hlen, ?_⟩
      intro k hkx hky
      exact hall (k + 1) (Nat.succ_lt_succ hkx) (Nat.succ_lt_succ hky)

theorem vecAnyLtBool_eq_true :
    ∀ (x y : List Int), x.length = y.length →
      (vecAnyLtBool x y = true ↔
        ∃ (i : Nat) (hx : i < x.length) (hy : i < y.length), x[i] < y[i])
  | [], [], _ => by
    constructor
    · intro h; simp [vecAnyLtBool] at h
    · intro ⟨_, hx, _, _⟩; simp at hx
  | x :: xs, y :: ys, hlen => by
    have htailLen : xs.length = ys.length := by simpa using hlen
    constructor
    · intro h
      simp only [vecAnyLtBool, Bool.or_eq_true, decide_eq_true_eq] at h
      rcases h with hlt | htail
      · exact ⟨0, by simp, by simp, hlt⟩
      · obtain ⟨k, hkx, hky, hklt⟩ := (vecAnyLtBool_eq_true xs ys htailLen).1 htail
        exact ⟨k + 1, Nat.succ_lt_succ hkx, Nat.succ_lt_succ hky, hklt⟩
    · intro ⟨i, hx, hy, hlt⟩
      simp only [vecAnyLtBool, Bool.or_eq_true, decide_eq_true_eq]
      cases i with
      | zero => exact Or.inl hlt
      | succ k =>
        right
        exact (vecAnyLtBool_eq_true xs ys htailLen).2
          ⟨k, Nat.lt_of_succ_lt_succ hx, Nat.lt_of_succ_lt_succ hy, hlt⟩
  | [], _ :: _, hlen => by simp at hlen
  | _ :: _, [], hlen => by simp at hlen

@[simp]
theorem paretoDominatesBool_eq_true (x y : List Int) :
    paretoDominatesBool x y = true ↔ paretoDominates x y := by
  unfold paretoDominatesBool paretoDominates
  constructor
  · intro h
    simp only [Bool.and_eq_true] at h
    have hLe : vecLe x y := (vecLeBool_eq_true x y).1 h.1
    exact ⟨hLe, (vecAnyLtBool_eq_true x y hLe.1).1 h.2⟩
  · intro ⟨hLe, hLt⟩
    simp only [Bool.and_eq_true]
    exact ⟨(vecLeBool_eq_true x y).2 hLe, (vecAnyLtBool_eq_true x y hLe.1).2 hLt⟩

/-- **Pareto Dominance Irreflexivity Theorem**: no objective vector dominates itself. -/
theorem pareto_dominates_irreflexive (x : List Int) : ¬ paretoDominates x x := by
  intro ⟨_, i, hx, _, hlt⟩
  omega

/-- **Pareto Dominance Transitivity Theorem**:
    `paretoDominates x y → paretoDominates y z → paretoDominates x z`. -/
theorem pareto_dominates_transitive (x y z : List Int)
    (hxy : paretoDominates x y) (hyz : paretoDominates y z) :
    paretoDominates x z := by
  obtain ⟨⟨hLenXY, hLeXY⟩, i, hix, hiy, hLtXY⟩ := hxy
  obtain ⟨⟨hLenYZ, hLeYZ⟩, _⟩ := hyz
  have hLenXZ : x.length = z.length := hLenXY.trans hLenYZ
  refine ⟨⟨hLenXZ, ?_⟩, ?_⟩
  · intro j hjx hjz
    have hjy : j < y.length := hLenXY ▸ hjx
    have h1 := hLeXY j hjx hjy
    have h2 := hLeYZ j hjy hjz
    omega
  · have hiz : i < z.length := hLenXZ ▸ hix
    have h2 := hLeYZ i hiy hiz
    exact ⟨i, hix, hiz, by omega⟩

/-- **Pareto Dominance Asymmetry Theorem**:
    `paretoDominates x y → ¬ paretoDominates y x`. -/
theorem pareto_dominates_asymmetric (x y : List Int)
    (hxy : paretoDominates x y) : ¬ paretoDominates y x := by
  intro hyx
  exact pareto_dominates_irreflexive x (pareto_dominates_transitive x y x hxy hyx)

/-! ### 3. Augmented Chebyshev Scalarization & Pareto Skyline -/

/-- Unweighted sum of utopian-shifted regrets `∑_j (x_j - z_j)`. -/
def vecSumRegret : List Int → List Int → Int
  | x :: xs, z :: zs => (x - z) + vecSumRegret xs zs
  | _, _ => 0

/-- Maximum weighted utopian-shifted regret `max_j (w_j * (x_j - z_j))`. -/
def vecMaxWeightedRegret : List Int → List Int → List Int → Int
  | [w], [x], [z] => w * (x - z)
  | w :: ws, x :: xs, z :: zs => max (w * (x - z)) (vecMaxWeightedRegret ws xs zs)
  | _, _, _ => 0

/-- Exact integer Augmented Chebyshev scalarization:
    `scale * max_j (w_j * (x_j - z_j)) + rho * ∑_j (x_j - z_j)`. -/
def augChebyshevScore (scale rho : Int) (w z x : List Int) : Int :=
  scale * vecMaxWeightedRegret w x z + rho * vecSumRegret x z

/-- Every axis weight is non-negative (`w_j ≥ 0`). -/
def NonNegWeights (w : List Int) : Prop :=
  ∀ (i : Nat) (hw : i < w.length), 0 ≤ w[i]

/-- Strictly utopian reference point: `z_j < x_j` on every coordinate of every candidate. -/
def StrictlyUtopian (z : List Int) (vectors : List (List Int)) : Prop :=
  ∀ x ∈ vectors,
    x.length = z.length ∧
    ∀ (i : Nat) (hx : i < x.length) (hz : i < z.length), z[i] < x[i]

private theorem vecSumRegret_le :
    ∀ (x y z : List Int),
      vecLe x y → x.length = z.length →
      vecSumRegret x z ≤ vecSumRegret y z
  | [], [], [], _, _ => by simp [vecSumRegret]
  | x :: xs, y :: ys, z :: zs, ⟨hlen, hall⟩, hxz => by
    simp only [vecSumRegret]
    have h0 : x ≤ y := hall 0 (by simp) (by simp)
    have hTailLe : vecLe xs ys :=
      ⟨by simpa using hlen, fun k hkx hky =>
        hall (k + 1) (Nat.succ_lt_succ hkx) (Nat.succ_lt_succ hky)⟩
    have hTail : vecSumRegret xs zs ≤ vecSumRegret ys zs :=
      vecSumRegret_le xs ys zs hTailLe (by simpa using hxz)
    omega
  | [], _ :: _, _, ⟨hlen, _⟩, _ => by simp at hlen
  | _ :: _, [], _, ⟨hlen, _⟩, _ => by simp at hlen
  | [], [], _ :: _, _, hxz => by simp at hxz
  | _ :: _, _ :: _, [], _, hxz => by simp at hxz

private theorem vecSumRegret_lt :
    ∀ (x y z : List Int),
      paretoDominates x y → x.length = z.length →
      vecSumRegret x z < vecSumRegret y z
  | [], [], [], ⟨_, _, hx, _, _⟩, _ => by simp at hx
  | x :: xs, y :: ys, z :: zs, ⟨⟨hlen, hall⟩, i, hix, hiy, hlt⟩, hxz => by
    simp only [vecSumRegret]
    have hTailLe : vecLe xs ys :=
      ⟨by simpa using hlen, fun k hkx hky =>
        hall (k + 1) (Nat.succ_lt_succ hkx) (Nat.succ_lt_succ hky)⟩
    have hxzTail : xs.length = zs.length := by simpa using hxz
    cases i with
    | zero =>
      have hHead : x < y := hlt
      have hTail : vecSumRegret xs zs ≤ vecSumRegret ys zs :=
        vecSumRegret_le xs ys zs hTailLe hxzTail
      omega
    | succ k =>
      have hHead : x ≤ y := hall 0 (by simp) (by simp)
      have hTailDom : paretoDominates xs ys :=
        ⟨hTailLe, k, Nat.lt_of_succ_lt_succ hix, Nat.lt_of_succ_lt_succ hiy, hlt⟩
      have hTail : vecSumRegret xs zs < vecSumRegret ys zs :=
        vecSumRegret_lt xs ys zs hTailDom hxzTail
      omega
  | [], _ :: _, _, ⟨⟨hlen, _⟩, _⟩, _ => by simp at hlen
  | _ :: _, [], _, ⟨⟨hlen, _⟩, _⟩, _ => by simp at hlen
  | [], [], _ :: _, _, hxz => by simp at hxz
  | _ :: _, _ :: _, [], _, hxz => by simp at hxz

private theorem vecMaxWeightedRegret_le :
    ∀ (w x y z : List Int),
      NonNegWeights w →
      vecLe x y →
      x.length = w.length →
      x.length = z.length →
      vecMaxWeightedRegret w x z ≤ vecMaxWeightedRegret w y z
  | [], [], [], [], _, _, _, _ => by simp [vecMaxWeightedRegret]
  | [w], [x], [y], [z], hW, ⟨_, hall⟩, _, _ => by
    simp only [vecMaxWeightedRegret]
    have hw0 : 0 ≤ w := hW 0 (by simp)
    have hxy : x - z ≤ y - z := by
      have h0 : x ≤ y := hall 0 (by simp) (by simp)
      omega
    exact Int.mul_le_mul_of_nonneg_left hxy hw0
  | w :: w' :: ws, x :: x' :: xs, y :: y' :: ys, z :: z' :: zs, hW, ⟨hlen, hall⟩, hxw, hxz => by
    simp only [vecMaxWeightedRegret]
    have hw0 : 0 ≤ w := hW 0 (by simp)
    have hxy0 : x - z ≤ y - z := by
      have h0 : x ≤ y := hall 0 (by simp) (by simp)
      omega
    have hHead : w * (x - z) ≤ w * (y - z) := Int.mul_le_mul_of_nonneg_left hxy0 hw0
    have hWTail : NonNegWeights (w' :: ws) := fun k hk => hW (k + 1) (Nat.succ_lt_succ hk)
    have hTailLe : vecLe (x' :: xs) (y' :: ys) :=
      ⟨by simpa using hlen, fun k hkx hky =>
        hall (k + 1) (Nat.succ_lt_succ hkx) (Nat.succ_lt_succ hky)⟩
    have hTail := vecMaxWeightedRegret_le (w' :: ws) (x' :: xs) (y' :: ys) (z' :: zs)
      hWTail hTailLe (by simpa using hxw) (by simpa using hxz)
    omega
  | [], _, _, _, _, _, _, _ => by simp [vecMaxWeightedRegret]
  | [_], [], _, _, _, _, hxw, _ => by simp at hxw
  | [_], [_], [], _, _, ⟨hlen, _⟩, _, _ => by simp at hlen
  | [_], [_], [_], [], _, _, _, hxz => by simp at hxz
  | [_], [_], [_], _ :: _ :: _, _, _, _, hxz => by simp at hxz
  | [_], [_], _ :: _ :: _, _, _, ⟨hlen, _⟩, _, _ => by simp at hlen
  | [_], _ :: _ :: _, _, _, _, _, hxw, _ => by simp at hxw
  | _ :: _ :: _, [], _, _, _, _, hxw, _ => by simp at hxw
  | _ :: _ :: _, [_], _, _, _, _, hxw, _ => by simp at hxw
  | _ :: _ :: _, _ :: _ :: _, [], _, _, ⟨hlen, _⟩, _, _ => by simp at hlen
  | _ :: _ :: _, _ :: _ :: _, [_], _, _, ⟨hlen, _⟩, _, _ => by simp at hlen
  | _ :: _ :: _, _ :: _ :: _, _ :: _ :: _, [], _, _, _, hxz => by simp at hxz
  | _ :: _ :: _, _ :: _ :: _, _ :: _ :: _, [_], _, _, _, hxz => by simp at hxz

/-- Strict monotonicity of Augmented Chebyshev scalarization under Pareto dominance. -/
theorem augChebyshev_strictly_monotone
    (scale rho : Int) (w z x y : List Int)
    (hScale : 0 < scale)
    (hRho : 0 < rho)
    (hW : NonNegWeights w)
    (hDom : paretoDominates y x)
    (hyw : y.length = w.length)
    (hyz : y.length = z.length) :
    augChebyshevScore scale rho w z y < augChebyshevScore scale rho w z x := by
  unfold augChebyshevScore
  have hMax : vecMaxWeightedRegret w y z ≤ vecMaxWeightedRegret w x z :=
    vecMaxWeightedRegret_le w y x z hW hDom.1 hyw hyz
  have hSum : vecSumRegret y z < vecSumRegret x z :=
    vecSumRegret_lt y x z hDom hyz
  have hScaleMul : scale * vecMaxWeightedRegret w y z ≤ scale * vecMaxWeightedRegret w x z :=
    Int.mul_le_mul_of_nonneg_left hMax (by omega)
  have hRhoMul : rho * vecSumRegret y z < rho * vecSumRegret x z :=
    Int.mul_lt_mul_of_pos_left hSum hRho
  omega

/-- Steuer-Choo (1983) optimality theorem: any global minimizer of the Augmented Chebyshev
    scalarization under `scale > 0`, `rho > 0`, `NonNegWeights w`, and `StrictlyUtopian z`
    is strictly Pareto-optimal. -/
theorem augChebyshev_minimizer_is_pareto_optimal
    (scale rho : Int) (w z : List Int)
    (vectors : List (List Int)) (x : List Int)
    (hScale : 0 < scale)
    (hRho : 0 < rho)
    (hW : NonNegWeights w)
    (hUtopian : StrictlyUtopian z vectors)
    (hDimW : z.length = w.length)
    (_hxMem : x ∈ vectors)
    (hMin : ∀ y ∈ vectors, augChebyshevScore scale rho w z x ≤ augChebyshevScore scale rho w z y) :
    ∀ y ∈ vectors, ¬ paretoDominates y x := by
  intro y hyMem hDom
  have hyz : y.length = z.length := (hUtopian y hyMem).1
  have hyw : y.length = w.length := hyz.trans hDimW
  have hLt := augChebyshev_strictly_monotone scale rho w z x y hScale hRho hW hDom hyw hyz
  have hLe := hMin y hyMem
  omega

/-! ### 4. Pareto Skyline Extraction & Decoy Independence Theorems -/

/-- A room candidate evaluated by its fixed-point scaled 5-axis minimization vector. -/
structure RoomCandidate where
  roomId : Nat
  objectives : List Int
deriving Repr, DecidableEq

/-- Exact Pareto skyline extraction: keeps every candidate not strictly dominated
    by any candidate in `pool`. -/
def paretoSkyline (pool : List RoomCandidate) : List RoomCandidate :=
  pool.filter fun c =>
    !(pool.any fun other => paretoDominatesBool other.objectives c.objectives)

/-- Soundness of `paretoSkyline`. -/
theorem paretoSkyline_sound (pool : List RoomCandidate) (c : RoomCandidate)
    (hc : c ∈ paretoSkyline pool) :
    c ∈ pool ∧ ∀ other ∈ pool, ¬ paretoDominates other.objectives c.objectives := by
  unfold paretoSkyline at hc
  rw [List.mem_filter] at hc
  obtain ⟨hMem, hNotDom⟩ := hc
  refine ⟨hMem, ?_⟩
  intro other hOther hDom
  have hDomB : paretoDominatesBool other.objectives c.objectives = true :=
    (paretoDominatesBool_eq_true _ _).2 hDom
  have hAny : pool.any (fun o => paretoDominatesBool o.objectives c.objectives) = true :=
    List.any_eq_true.2 ⟨other, hOther, hDomB⟩
  simp [hAny] at hNotDom

/-- Completeness of `paretoSkyline`. -/
theorem paretoSkyline_complete (pool : List RoomCandidate) (c : RoomCandidate)
    (hMem : c ∈ pool)
    (hOpt : ∀ other ∈ pool, ¬ paretoDominates other.objectives c.objectives) :
    c ∈ paretoSkyline pool := by
  unfold paretoSkyline
  rw [List.mem_filter]
  refine ⟨hMem, ?_⟩
  cases hAny : pool.any (fun o => paretoDominatesBool o.objectives c.objectives)
  · rfl
  · exfalso
    obtain ⟨other, hOther, hDomB⟩ := List.any_eq_true.1 hAny
    exact hOpt other hOther ((paretoDominatesBool_eq_true _ _).1 hDomB)

/-- Compute a strictly utopian reference point `z_j = (min_{c ∈ skyline} c_j) - 1`
    directly over the Pareto skyline `P_1`. -/
def computeStrictlyUtopian (skyline : List RoomCandidate) : List Int :=
  match skyline with
  | [] => []
  | c :: rest =>
    let mins := rest.foldl (fun acc item => List.zipWith min acc item.objectives) c.objectives
    mins.map (fun v => v - 1)

/-- Insert a `(candidate, score)` pair in ascending `(score, roomId)` order. -/
def insertRanked (item : RoomCandidate × Int) :
    List (RoomCandidate × Int) → List (RoomCandidate × Int)
  | [] => [item]
  | h :: t =>
    if item.2 < h.2 || (item.2 == h.2 && item.1.roomId ≤ h.1.roomId) then
      item :: h :: t
    else
      h :: insertRanked item t

def sortRanked : List (RoomCandidate × Int) → List (RoomCandidate × Int)
  | [] => []
  | h :: t => insertRanked h (sortRanked t)

/-- Skyline-anchored Augmented Chebyshev ranking pipeline (computes utopian bounds
    strictly on `paretoSkyline pool`, preventing decoy-induced rank reversal). -/
def rankSkyline
    (scale rho : Int)
    (weights : List Int)
    (pool : List RoomCandidate) : List (RoomCandidate × Int) :=
  let skyline := paretoSkyline pool
  let z := computeStrictlyUtopian skyline
  let scored := skyline.map fun c => (c, augChebyshevScore scale rho weights z c.objectives)
  sortRanked scored

/-- **Decoy Independence Theorem (Exact Pareto Skyline Invariance)**:
    Adding ANY Pareto-dominated decoy room candidate to `pool` produces the
    EXACT SAME Pareto skyline list (`paretoSkyline (decoy :: pool) = paretoSkyline pool`). -/
theorem decoy_independence_skyline
    (pool : List RoomCandidate) (decoy : RoomCandidate)
    (hDominated : ∃ w ∈ pool, paretoDominates w.objectives decoy.objectives) :
    paretoSkyline (decoy :: pool) = paretoSkyline pool := by
  obtain ⟨w, hwMem, hwDom⟩ := hDominated
  unfold paretoSkyline
  rw [List.filter_cons]
  have hDecoyDom :
      ((decoy :: pool).any fun other => paretoDominatesBool other.objectives decoy.objectives) = true :=
    List.any_eq_true.2 ⟨w, List.mem_cons_of_mem decoy hwMem,
      (paretoDominatesBool_eq_true _ _).2 hwDom⟩
  simp only [hDecoyDom, Bool.not_true, Bool.false_eq_true, ↓reduceIte]
  apply List.filter_congr
  intro c _
  simp only [List.any_cons]
  cases hDecoyC : paretoDominatesBool decoy.objectives c.objectives
  · simp
  · have hDC : paretoDominates decoy.objectives c.objectives :=
      (paretoDominatesBool_eq_true _ _).1 hDecoyC
    have hWC : paretoDominates w.objectives c.objectives :=
      pareto_dominates_transitive w.objectives decoy.objectives c.objectives hwDom hDC
    have hPoolAny : (pool.any fun other => paretoDominatesBool other.objectives c.objectives) = true :=
      List.any_eq_true.2 ⟨w, hwMem, (paretoDominatesBool_eq_true _ _).2 hWC⟩
    simp [hPoolAny]

/-- **Batch Decoy Independence Theorem**:
    Adding an arbitrary list of Pareto-dominated decoy rooms leaves the Pareto skyline
    strictly identical. -/
theorem decoy_batch_independence_skyline
    (pool decoys : List RoomCandidate)
    (hDominated : ∀ d ∈ decoys, ∃ w ∈ pool, paretoDominates w.objectives d.objectives) :
    paretoSkyline (decoys ++ pool) = paretoSkyline pool := by
  induction decoys with
  | nil => rfl
  | cons d ds ih =>
    have hdDom : ∃ w ∈ ds ++ pool, paretoDominates w.objectives d.objectives := by
      obtain ⟨w, hwPool, hwDom⟩ := hDominated d (List.mem_cons_self ..)
      exact ⟨w, List.mem_append_right ds hwPool, hwDom⟩
    have hTail : ∀ d' ∈ ds, ∃ w ∈ pool, paretoDominates w.objectives d'.objectives :=
      fun d' hd' => hDominated d' (List.mem_cons_of_mem d hd')
    calc
      paretoSkyline ((d :: ds) ++ pool)
          = paretoSkyline (d :: (ds ++ pool)) := rfl
      _ = paretoSkyline (ds ++ pool) := decoy_independence_skyline (ds ++ pool) d hdDom
      _ = paretoSkyline pool := ih hTail

/-- **Decoy Independence of Skyline Augmented Chebyshev Ranking**:
    Adding a Pareto-dominated decoy NEVER alters the Augmented Chebyshev ranking
    or demotes the top-ranked candidate (`rankSkyline` is strictly invariant). -/
theorem decoy_independence_ranking
    (scale rho : Int) (weights : List Int)
    (pool : List RoomCandidate) (decoy : RoomCandidate)
    (hDominated : ∃ w ∈ pool, paretoDominates w.objectives decoy.objectives) :
    rankSkyline scale rho weights (decoy :: pool) = rankSkyline scale rho weights pool := by
  unfold rankSkyline
  rw [decoy_independence_skyline pool decoy hDominated]

/-- **Batch Decoy Independence of Skyline Augmented Chebyshev Ranking**:
    Inserting any number of dominated decoys preserves the entire ranking identically. -/
theorem decoy_batch_independence_ranking
    (scale rho : Int) (weights : List Int)
    (pool decoys : List RoomCandidate)
    (hDominated : ∀ d ∈ decoys, ∃ w ∈ pool, paretoDominates w.objectives d.objectives) :
    rankSkyline scale rho weights (decoys ++ pool) = rankSkyline scale rho weights pool := by
  unfold rankSkyline
  rw [decoy_batch_independence_skyline pool decoys hDominated]

/-- **Unique Optimal Top-Candidate Decoy Resistance (Direct Scalarization Proof)**:
    Even when scoring all candidates directly against a fixed utopian point `z`,
    if `best ∈ pool` is the unique strict minimizer of `augChebyshevScore` over `pool`,
    and `decoy` is Pareto-dominated by any witness `w ∈ pool`, then `best` strictly
    beats `decoy` and remains the unique strict top-ranked candidate over `decoy :: pool`. -/
theorem decoy_cannot_demote_unique_optimal_candidate
    (scale rho : Int) (weights z : List Int)
    (pool : List RoomCandidate) (best decoy : RoomCandidate)
    (hScale : 0 < scale)
    (hRho : 0 < rho)
    (hW : NonNegWeights weights)
    (hDimW : z.length = weights.length)
    (hPoolDim : ∀ c ∈ pool, c.objectives.length = z.length)
    (hBestUnique : ∀ c ∈ pool, c ≠ best →
      augChebyshevScore scale rho weights z best.objectives <
      augChebyshevScore scale rho weights z c.objectives)
    (hDominated : ∃ w ∈ pool, paretoDominates w.objectives decoy.objectives) :
    ∀ c ∈ decoy :: pool, c ≠ best →
      augChebyshevScore scale rho weights z best.objectives <
      augChebyshevScore scale rho weights z c.objectives := by
  obtain ⟨w, hwMem, hwDom⟩ := hDominated
  intro c hcMem hcNe
  simp only [List.mem_cons] at hcMem
  rcases hcMem with hcEq | hcPool
  · rw [hcEq]
    have hwz : w.objectives.length = z.length := hPoolDim w hwMem
    have hww : w.objectives.length = weights.length := hwz.trans hDimW
    have hWD : augChebyshevScore scale rho weights z w.objectives <
               augChebyshevScore scale rho weights z decoy.objectives :=
      augChebyshev_strictly_monotone scale rho weights z decoy.objectives w.objectives
        hScale hRho hW hwDom hww hwz
    by_cases hwb : w = best
    · rw [← hwb]
      exact hWD
    · have hBW := hBestUnique w hwMem hwb
      omega
  · exact hBestUnique c hcPool hcNe

/-- Non-convex compromise witness: balanced room `[600, 600]` beats both extremes
    `[0, 1000]` and `[1000, 0]` under Augmented Chebyshev scalarization. -/
theorem nonconvex_compromise_selected :
    augChebyshevScore 10000 500 [500, 500] [-1, -1] [600, 600] <
    augChebyshevScore 10000 500 [500, 500] [-1, -1] [0, 1000] ∧
    augChebyshevScore 10000 500 [500, 500] [-1, -1] [600, 600] <
    augChebyshevScore 10000 500 [500, 500] [-1, -1] [1000, 0] := by
  decide

end OufmSpec
