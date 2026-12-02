/-
  OufmSpec.Interval
  Half-open temporal interval algebra `[startMin, endMin)`, binary Free/Occupied
  availability soundness (zero partial-overlap leaks), and pairwise-disjoint
  schedule exclusion invariants for HUST lecture shifts and bookings.
-/
import OufmSpec.Types

namespace OufmSpec

/-- Strict half-open overlap predicate: `[a.startMin, a.endMin) ∩ [b.startMin, b.endMin) ≠ ∅`. -/
def overlaps (a b : MinuteRange) : Prop :=
  a.startMin < b.endMin ∧ b.startMin < a.endMin

/-- Executable Boolean overlap decision procedure. -/
def overlapsBool (a b : MinuteRange) : Bool :=
  decide (a.startMin < b.endMin ∧ b.startMin < a.endMin)

/-- Half-open interval disjointness is the negation of overlap. -/
def disjoint (a b : MinuteRange) : Prop :=
  ¬ overlaps a b

/-- Executable Boolean disjointness decision procedure. -/
def disjointBool (a b : MinuteRange) : Bool :=
  !overlapsBool a b

/-- Minute point membership in a half-open interval `[r.startMin, r.endMin)`. -/
def containsMinute (r : MinuteRange) (m : Nat) : Prop :=
  r.startMin ≤ m ∧ m < r.endMin

@[simp]
theorem overlapsBool_eq_true (a b : MinuteRange) :
    overlapsBool a b = true ↔ overlaps a b := by
  unfold overlapsBool overlaps
  simp

@[simp]
theorem overlapsBool_eq_false (a b : MinuteRange) :
    overlapsBool a b = false ↔ ¬ overlaps a b := by
  unfold overlapsBool overlaps
  simp

@[simp]
theorem disjointBool_eq_true (a b : MinuteRange) :
    disjointBool a b = true ↔ disjoint a b := by
  unfold disjointBool disjoint
  simp

@[simp]
theorem disjointBool_eq_false (a b : MinuteRange) :
    disjointBool a b = false ↔ overlaps a b := by
  unfold disjointBool
  simp

/-- Overlap is symmetric. -/
theorem overlaps_symm (a b : MinuteRange) : overlaps a b → overlaps b a := by
  intro ⟨h1, h2⟩
  exact ⟨h2, h1⟩

theorem overlaps_iff_symm (a b : MinuteRange) : overlaps a b ↔ overlaps b a :=
  ⟨overlaps_symm a b, overlaps_symm b a⟩

/-- Every valid non-empty interval overlaps itself. -/
theorem overlaps_refl (a : MinuteRange) : overlaps a a :=
  ⟨a.valid, a.valid⟩

/-- Disjointness is symmetric. -/
theorem disjoint_symm (a b : MinuteRange) : disjoint a b → disjoint b a := by
  intro hDisj hOv
  exact hDisj (overlaps_symm b a hOv)

theorem disjoint_iff_symm (a b : MinuteRange) : disjoint a b ↔ disjoint b a :=
  ⟨disjoint_symm a b, disjoint_symm b a⟩

/-- Disjointness on non-empty half-open intervals is irreflexive. -/
theorem disjoint_irrefl (a : MinuteRange) : ¬ disjoint a a := by
  intro h
  exact h (overlaps_refl a)

/-- Separation characterization: two half-open intervals are disjoint iff one ends
    at or before the other starts. -/
theorem disjoint_iff_separated (a b : MinuteRange) :
    disjoint a b ↔ a.endMin ≤ b.startMin ∨ b.endMin ≤ a.startMin := by
  unfold disjoint overlaps
  omega

/-- Edge-touching half-open intervals `[a, b)` and `[b, c)` are strictly disjoint.
    Critical for back-to-back HUST lecture shifts (`06:45–10:05` followed by `10:05–11:45`). -/
theorem edge_touching_disjoint (a b : MinuteRange) (hTouch : a.endMin = b.startMin) :
    disjoint a b := by
  intro ⟨_, h2⟩
  omega

/-- Symmetric edge-touching non-overlap (`b.endMin = a.startMin`). -/
theorem edge_touching_disjoint_rev (a b : MinuteRange) (hTouch : b.endMin = a.startMin) :
    disjoint a b :=
  disjoint_symm b a (edge_touching_disjoint b a hTouch)

/-- Any interval ending at or before another starts is disjoint from it. -/
theorem le_end_start_disjoint (a b : MinuteRange) (hLe : a.endMin ≤ b.startMin) :
    disjoint a b := by
  intro ⟨_, h2⟩
  omega

/-- Set-theoretic soundness: two half-open intervals overlap iff they share at least
    one common integer minute `m`. -/
theorem overlaps_iff_exists_common_minute (a b : MinuteRange) :
    overlaps a b ↔ ∃ m : Nat, containsMinute a m ∧ containsMinute b m := by
  unfold overlaps containsMinute
  constructor
  · intro ⟨h1, h2⟩
    refine ⟨max a.startMin b.startMin, ?_, ?_⟩
    · have ha := a.valid
      omega
    · have hb := b.valid
      omega
  · intro ⟨m, ⟨ha1, ha2⟩, ⟨hb1, hb2⟩⟩
    omega

/-! ### Concrete HUST Back-to-Back Lecture Shift Witnesses -/

/-- HUST morning shift block `06:45–10:05` (`[405, 605)`). -/
def hustShift0645_1005 : MinuteRange := ⟨405, 605, by omega⟩

/-- HUST late-morning shift block `10:05–11:45` (`[605, 705)`). -/
def hustShift1005_1145 : MinuteRange := ⟨605, 705, by omega⟩

/-- HUST mid-morning slot `08:25–10:05` (`[505, 605)`). -/
def hustShift0825_1005 : MinuteRange := ⟨505, 605, by omega⟩

/-- Back-to-back HUST shifts `06:45–10:05` and `10:05–11:45` touch at minute `605`
    and are provably disjoint. -/
theorem hust_back_to_back_shifts_disjoint :
    disjoint hustShift0645_1005 hustShift1005_1145 :=
  edge_touching_disjoint hustShift0645_1005 hustShift1005_1145 rfl

/-- Overlapping HUST slots `06:45–10:05` and `08:25–10:05` are detected as conflicting. -/
theorem hust_overlapping_shifts_detected :
    overlaps hustShift0645_1005 hustShift0825_1005 := by
  simp [overlaps, hustShift0645_1005, hustShift0825_1005]

/-! ### Binary Availability Model (`Free` vs `Occupied` — Zero Partial-Overlap Leaks) -/

/-- Strictly binary room availability classification (no `free_partial` state). -/
inductive AvailabilityState where
  | Free
  | Occupied
deriving Repr, DecidableEq

/-- Executable availability check: `window` is available iff it is disjoint from
    every occupied interval in `schedule`. -/
def isAvailable (window : MinuteRange) (schedule : List MinuteRange) : Bool :=
  schedule.all (fun s => disjointBool window s)

/-- Deterministic binary room availability classifier. -/
def classifyAvailability (window : MinuteRange) (schedule : List MinuteRange) :
    AvailabilityState :=
  if isAvailable window schedule then .Free else .Occupied

/-- **Binary Availability Soundness Theorem**:
    `isAvailable window schedule = true ↔ ∀ s ∈ schedule, disjoint window s`.
    Guarantees zero partial-overlap leaks under the binary Free/Occupied model. -/
theorem binary_availability_sound (window : MinuteRange) (schedule : List MinuteRange) :
    isAvailable window schedule = true ↔ ∀ s ∈ schedule, disjoint window s := by
  unfold isAvailable
  simp only [List.all_eq_true, disjointBool_eq_true]

/-- Dual characterization: `isAvailable` is `false` iff some scheduled interval
    overlaps `window` (even by a single minute). -/
theorem binary_availability_false_iff (window : MinuteRange) (schedule : List MinuteRange) :
    isAvailable window schedule = false ↔ ∃ s ∈ schedule, overlaps window s := by
  constructor
  · intro hFalse
    by_cases hAll : ∀ s ∈ schedule, disjoint window s
    · have hTrue : isAvailable window schedule = true :=
        (binary_availability_sound window schedule).2 hAll
      rw [hTrue] at hFalse
      cases hFalse
    · -- Extract witnessing overlapping interval constructively via induction
      clear hAll
      induction schedule with
      | nil => simp [isAvailable] at hFalse
      | cons head tail ih =>
        unfold isAvailable at hFalse
        simp only [List.all_cons, Bool.and_eq_false_iff] at hFalse
        rcases hFalse with hHead | hTail
        · exact ⟨head, List.mem_cons_self .., (disjointBool_eq_false window head).1 hHead⟩
        · obtain ⟨s, hs, hOv⟩ := ih hTail
          exact ⟨s, List.mem_cons_of_mem head hs, hOv⟩
  · intro ⟨s, hs, hOv⟩
    cases hAvail : isAvailable window schedule
    · rfl
    · exfalso
      have hDisj := (binary_availability_sound window schedule).1 hAvail s hs
      exact hDisj hOv

theorem binary_availability_free_iff (window : MinuteRange) (schedule : List MinuteRange) :
    classifyAvailability window schedule = .Free ↔ ∀ s ∈ schedule, disjoint window s := by
  unfold classifyAvailability
  cases h : isAvailable window schedule
  · constructor
    · intro hc; cases hc
    · intro hAll
      have hT := (binary_availability_sound window schedule).2 hAll
      rw [hT] at h; cases h
  · constructor
    · intro _
      exact (binary_availability_sound window schedule).1 h
    · intro _
      rfl

theorem binary_availability_occupied_iff (window : MinuteRange) (schedule : List MinuteRange) :
    classifyAvailability window schedule = .Occupied ↔ ∃ s ∈ schedule, overlaps window s := by
  unfold classifyAvailability
  cases h : isAvailable window schedule
  · simp [(binary_availability_false_iff window schedule).1 h]
  · constructor
    · intro hc; cases hc
    · intro ⟨s, hs, hOv⟩
      have hDisj := (binary_availability_sound window schedule).1 h s hs
      exact absurd hOv hDisj

/-- Zero partial-overlap leak theorem: any single overlapping scheduled interval
    forces `isAvailable = false` and `classifyAvailability = .Occupied`. -/
theorem no_partial_overlap_leak
    (window : MinuteRange) (schedule : List MinuteRange) (s : MinuteRange)
    (hs : s ∈ schedule) (hOv : overlaps window s) :
    isAvailable window schedule = false ∧ classifyAvailability window schedule = .Occupied := by
  have hF : isAvailable window schedule = false :=
    (binary_availability_false_iff window schedule).2 ⟨s, hs, hOv⟩
  exact ⟨hF, (binary_availability_occupied_iff window schedule).2 ⟨s, hs, hOv⟩⟩

/-! ### Schedule Exclusion Invariant (Pairwise Disjointness Preservation) -/

/-- A single-room schedule is conflict-free iff all scheduled intervals are pairwise disjoint. -/
def PairwiseDisjoint (schedule : List MinuteRange) : Prop :=
  schedule.Pairwise disjoint

theorem pairwiseDisjoint_nil : PairwiseDisjoint [] :=
  List.Pairwise.nil

/-- Index-level equivalence of `PairwiseDisjoint`: any two distinct positions hold
    disjoint half-open intervals. -/
theorem pairwiseDisjoint_iff_indices (schedule : List MinuteRange) :
    PairwiseDisjoint schedule ↔
      ∀ (i j : Nat) (hi : i < schedule.length) (hj : j < schedule.length),
        i ≠ j → disjoint schedule[i] schedule[j] := by
  unfold PairwiseDisjoint
  rw [List.pairwise_iff_getElem]
  constructor
  · intro hLt i j hi hj hNe
    rcases Nat.lt_or_gt_of_ne hNe with h | h
    · exact hLt i j hi hj h
    · exact disjoint_symm _ _ (hLt j i hj hi h)
  · intro hNe i j hi hj hLt
    exact hNe i j hi hj (Nat.ne_of_lt hLt)

/-- Admit a new booking interval into `schedule` iff `isAvailable` holds. -/
def insertBooking (window : MinuteRange) (schedule : List MinuteRange) :
    Option (List MinuteRange) :=
  if isAvailable window schedule then some (window :: schedule) else none

/-- **Exclusion Invariant Theorem**:
    Inserting a new booking into a pairwise-disjoint schedule when `isAvailable` holds
    strictly preserves `PairwiseDisjoint` across the entire resulting schedule. -/
theorem insertBooking_preserves_pairwiseDisjoint
    (window : MinuteRange) (schedule schedule' : List MinuteRange)
    (hSafe : PairwiseDisjoint schedule)
    (hIns : insertBooking window schedule = some schedule') :
    PairwiseDisjoint schedule' := by
  unfold insertBooking at hIns
  split at hIns
  · rename_i hAvail
    cases hIns
    have hAllDisj : ∀ s ∈ schedule, disjoint window s :=
      (binary_availability_sound window schedule).1 hAvail
    exact List.Pairwise.cons hAllDisj hSafe
  · cases hIns

/-- Any booking conflicting with an existing scheduled interval is rejected by `insertBooking`. -/
theorem insertBooking_rejects_conflict
    (window : MinuteRange) (schedule : List MinuteRange) (s : MinuteRange)
    (hs : s ∈ schedule) (hOv : overlaps window s) :
    insertBooking window schedule = none := by
  unfold insertBooking
  have hFalse : isAvailable window schedule = false :=
    (binary_availability_false_iff window schedule).2 ⟨s, hs, hOv⟩
  simp [hFalse]

/-- All-or-nothing batch booking insertion (atomic recurring series commit). -/
def commitBookingBatch (schedule batch : List MinuteRange) : Option (List MinuteRange) :=
  batch.foldlM (fun acc w => insertBooking w acc) schedule

/-- Atomic batch commit strictly preserves `PairwiseDisjoint` across the entire schedule. -/
theorem commitBookingBatch_preserves_pairwiseDisjoint
    (batch : List MinuteRange) :
    ∀ (schedule schedule' : List MinuteRange),
      PairwiseDisjoint schedule →
      commitBookingBatch schedule batch = some schedule' →
      PairwiseDisjoint schedule' := by
  induction batch with
  | nil =>
    intro schedule schedule' hSafe hCommit
    unfold commitBookingBatch at hCommit
    simp only [List.foldlM_nil, Option.pure_def, Option.some.injEq] at hCommit
    subst hCommit
    exact hSafe
  | cons head tail ih =>
    intro schedule schedule' hSafe hCommit
    unfold commitBookingBatch at hCommit
    rw [List.foldlM_cons] at hCommit
    cases hStep : insertBooking head schedule with
    | none => simp [hStep] at hCommit
    | some mid =>
      simp only [hStep] at hCommit
      have hMid := insertBooking_preserves_pairwiseDisjoint head schedule mid hSafe hStep
      exact ih mid schedule' hMid hCommit

end OufmSpec
