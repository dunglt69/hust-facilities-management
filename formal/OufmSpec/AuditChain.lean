/-
  OufmSpec.AuditChain
  Hash-chained append-only activity log specification and tamper-evidence proofs.
  Zero custom axioms: cryptographic collision resistance of the keyed MAC `H`
  is modeled explicitly as a theorem hypothesis `CollisionResistant H`.
  Proves:
  - Append preservation (`appendEntry_preserves_verifyChain`)
  - Historical entry modification detection (`tamper_historical_entry_breaks_verifyChain`)
  - Re-hashed historical entry link-break detection (`tamper_rehashed_entry_breaks_next_link`)
  - Global head-hash commitment uniqueness (`valid_chain_unique_by_headHash`)
  - Sequence swap, arbitrary reordering, renumbered reordering, and historical
    deletion detection (`verifyChain = false`).
-/
import OufmSpec.Types

namespace OufmSpec

/-- Canonical immutable payload recorded in each OUFM activity log entry. -/
structure AuditPayload where
  actorId : Nat
  actorRole : HustRole
  actionCode : Nat
  resourceId : Nat
  outcomeOk : Bool
  canonicalBodyHash : Nat
deriving Repr, DecidableEq

/-- Canonical MAC preimage committed by each chain link: `(seq, payload, prevHash)`. -/
structure MacPreimage (D : Type) where
  seq : Nat
  payload : AuditPayload
  prevHash : D
deriving Repr, DecidableEq

/-- One stored row of the append-only hash-chained activity log. -/
structure AuditEntry (D : Type) where
  seq : Nat
  payload : AuditPayload
  prevHash : D
  entryHash : D
deriving Repr, DecidableEq

/-- Extract the MAC preimage committed by an `AuditEntry`. -/
def entryPreimage {D : Type} (e : AuditEntry D) : MacPreimage D :=
  ⟨e.seq, e.payload, e.prevHash⟩

/-- Explicit collision-resistance hypothesis (injectivity of keyed MAC `H` on preimages;
    passed as a theorem premise rather than declared as a global axiom). -/
def CollisionResistant {D : Type} (H : MacPreimage D → D) : Prop :=
  ∀ x y : MacPreimage D, H x = H y → x = y

/-- Running head digest of a chain starting from seed `prev`. -/
def headHash {D : Type} (prev : D) : List (AuditEntry D) → D
  | [] => prev
  | e :: rest => headHash e.entryHash rest

theorem headHash_nil {D : Type} (prev : D) : headHash prev [] = prev :=
  rfl

theorem headHash_singleton {D : Type} (prev : D) (e : AuditEntry D) :
    headHash prev [e] = e.entryHash :=
  rfl

theorem headHash_append {D : Type} :
    ∀ (xs ys : List (AuditEntry D)) (prev : D),
      headHash prev (xs ++ ys) = headHash (headHash prev xs) ys
  | [], _, _ => rfl
  | e :: rest, ys, _ => headHash_append rest ys e.entryHash

/-- Executable chain verifier starting from `(expectedSeq, expectedPrev)`. -/
def verifyChainFrom {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (expectedSeq : Nat) (expectedPrev : D) :
    List (AuditEntry D) → Bool
  | [] => true
  | e :: rest =>
    decide (e.seq = expectedSeq) &&
    decide (e.prevHash = expectedPrev) &&
    decide (e.entryHash = H (entryPreimage e)) &&
    verifyChainFrom H (expectedSeq + 1) e.entryHash rest

/-- Top-level chain verifier anchored at `seq = 1` and `genesis` digest. -/
def verifyChain {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D) (chain : List (AuditEntry D)) : Bool :=
  verifyChainFrom H 1 genesis chain

/-- Append a newly signed entry to `chain` linking cleanly to `headHash genesis chain`. -/
def appendEntry {D : Type}
    (H : MacPreimage D → D) (genesis : D)
    (chain : List (AuditEntry D)) (payload : AuditPayload) : List (AuditEntry D) :=
  let nextSeq := chain.length + 1
  let prev := headHash genesis chain
  let entry : AuditEntry D := ⟨nextSeq, payload, prev, H ⟨nextSeq, payload, prev⟩⟩
  chain ++ [entry]

theorem verifyChain_nil {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D) :
    verifyChain H genesis [] = true :=
  rfl

/-- Compositional splitting lemma for `verifyChainFrom` over list concatenation. -/
theorem verifyChainFrom_append {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) :
    ∀ (xs ys : List (AuditEntry D)) (s : Nat) (prev : D),
      verifyChainFrom H s prev (xs ++ ys) =
        (verifyChainFrom H s prev xs &&
         verifyChainFrom H (s + xs.length) (headHash prev xs) ys)
  | [], ys, s, prev => by
    simp [verifyChainFrom, headHash]
  | e :: rest, ys, s, prev => by
    simp only [List.cons_append, verifyChainFrom, headHash, List.length_cons]
    rw [verifyChainFrom_append H rest ys (s + 1) e.entryHash]
    have hSeq : s + 1 + rest.length = s + (rest.length + 1) := by omega
    rw [hSeq]
    simp [Bool.and_assoc]

/-- **Append Preservation Theorem**:
    Appending a legitimately signed entry to a verified audit chain strictly
    preserves `verifyChain = true`. -/
theorem appendEntry_preserves_verifyChain {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D)
    (chain : List (AuditEntry D)) (payload : AuditPayload)
    (hValid : verifyChain H genesis chain = true) :
    verifyChain H genesis (appendEntry H genesis chain payload) = true := by
  unfold verifyChain appendEntry at *
  rw [verifyChainFrom_append]
  have hSeq : 1 + chain.length = chain.length + 1 := by omega
  simp [hValid, verifyChainFrom, entryPreimage, hSeq]

/-! ### Index-Level Invariants of Valid Audit Chains -/

private theorem verifyChainFrom_getElem {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) :
    ∀ (chain : List (AuditEntry D)) (s : Nat) (prev : D)
      (_hValid : verifyChainFrom H s prev chain = true)
      (k : Nat) (hk : k < chain.length),
      chain[k].seq = s + k ∧
      chain[k].entryHash = H (entryPreimage chain[k]) ∧
      (k = 0 → chain[k].prevHash = prev)
  | [], _, _, _, _, hk => by simp at hk
  | e :: rest, s, prev, hValid, 0, _ => by
    unfold verifyChainFrom at hValid
    simp only [Bool.and_eq_true, decide_eq_true_eq] at hValid
    obtain ⟨⟨⟨hSeq, hPrev⟩, hMac⟩, _⟩ := hValid
    exact ⟨by simpa using hSeq, hMac, fun _ => hPrev⟩
  | e :: rest, s, prev, hValid, k + 1, hk => by
    unfold verifyChainFrom at hValid
    simp only [Bool.and_eq_true, decide_eq_true_eq] at hValid
    obtain ⟨_, hRest⟩ := hValid
    have hk' : k < rest.length := Nat.lt_of_succ_lt_succ hk
    obtain ⟨hSeq, hMac, _⟩ := verifyChainFrom_getElem H rest (s + 1) e.entryHash hRest k hk'
    refine ⟨?_, hMac, fun hZero => by cases hZero⟩
    change rest[k].seq = s + (k + 1)
    omega

private theorem verifyChainFrom_link {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) :
    ∀ (chain : List (AuditEntry D)) (s : Nat) (prev : D)
      (_hValid : verifyChainFrom H s prev chain = true)
      (k : Nat) (hk : k + 1 < chain.length),
      chain[k + 1].prevHash = chain[k].entryHash
  | [], _, _, _, _, hk => by simp at hk
  | [_], _, _, _, _, hk => by simp at hk
  | e1 :: e2 :: rest, s, prev, hValid, 0, _ => by
    simp only [verifyChainFrom, Bool.and_eq_true, decide_eq_true_eq] at hValid
    exact hValid.2.1.1.2
  | e1 :: e2 :: rest, s, prev, hValid, k + 1, hk => by
    unfold verifyChainFrom at hValid
    simp only [Bool.and_eq_true, decide_eq_true_eq] at hValid
    have hk' : k + 1 < (e2 :: rest).length := Nat.lt_of_succ_lt_succ hk
    exact verifyChainFrom_link H (e2 :: rest) (s + 1) e1.entryHash hValid.2 k hk'

/-- Every entry `k < n` of a valid chain has `seq = k + 1` and a valid MAC digest. -/
theorem verifyChain_entry_seq_and_mac {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D) (chain : List (AuditEntry D))
    (hValid : verifyChain H genesis chain = true)
    (k : Nat) (hk : k < chain.length) :
    chain[k].seq = k + 1 ∧ chain[k].entryHash = H (entryPreimage chain[k]) := by
  have ⟨hSeq, hMac, _⟩ := verifyChainFrom_getElem H chain 1 genesis hValid k hk
  exact ⟨by omega, hMac⟩

/-- Adjacent entries `k` and `k + 1` of a valid chain satisfy `chain[k + 1].prevHash = chain[k].entryHash`. -/
theorem verifyChain_adjacent_link {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D) (chain : List (AuditEntry D))
    (hValid : verifyChain H genesis chain = true)
    (k : Nat) (hk : k + 1 < chain.length) :
    chain[k + 1].prevHash = chain[k].entryHash :=
  verifyChainFrom_link H chain 1 genesis hValid k hk

/-! ### Tamper-Evidence Soundness Theorems -/

/-- **Historical Entry Modification Theorem (Preserving Stored Hash)**:
    Under collision-resistant MAC `H`, modifying ANY field (`seq`, `payload`, or `prevHash`)
    of a historical entry `k < chain.length` while retaining its stored `entryHash`
    causes `verifyChain` to return `false`. -/
theorem tamper_historical_entry_breaks_verifyChain {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D)
    (hCR : CollisionResistant H)
    (chain : List (AuditEntry D)) (k : Nat) (hk : k < chain.length)
    (e' : AuditEntry D)
    (hValid : verifyChain H genesis chain = true)
    (hSameHash : e'.entryHash = chain[k].entryHash)
    (hModified : entryPreimage e' ≠ entryPreimage chain[k]) :
    verifyChain H genesis (chain.set k e') = false := by
  cases hV' : verifyChain H genesis (chain.set k e')
  · rfl
  · exfalso
    have hk' : k < (chain.set k e').length := by simpa using hk
    have hMacNew := (verifyChain_entry_seq_and_mac H genesis (chain.set k e') hV' k hk').2
    have hMacOld := (verifyChain_entry_seq_and_mac H genesis chain hValid k hk).2
    have hGet : (chain.set k e')[k] = e' := List.getElem_set_self hk'
    rw [hGet] at hMacNew
    have hHashEq : H (entryPreimage e') = H (entryPreimage chain[k]) := by
      rw [← hMacNew, hSameHash, hMacOld]
    exact hModified (hCR _ _ hHashEq)

/-- Corollary: modifying the `payload` of any historical entry `k < chain.length`
    breaks verification immediately. -/
theorem tamper_payload_breaks_verifyChain {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D)
    (hCR : CollisionResistant H)
    (chain : List (AuditEntry D)) (k : Nat) (hk : k < chain.length)
    (newPayload : AuditPayload)
    (hValid : verifyChain H genesis chain = true)
    (hDiff : newPayload ≠ chain[k].payload) :
    verifyChain H genesis (chain.set k { chain[k] with payload := newPayload }) = false := by
  apply tamper_historical_entry_breaks_verifyChain H genesis hCR chain k hk
    { chain[k] with payload := newPayload } hValid rfl
  intro hEq
  exact hDiff (congrArg MacPreimage.payload hEq)

/-- **Re-Hashed Historical Tamper Theorem (Broken Next-Link)**:
    Even if an adversary replaces historical entry `k` (`k + 1 < chain.length`) with ANY
    entry `e'` having a modified preimage AND recomputes `e'.entryHash := H (entryPreimage e')`,
    leaving entry `k + 1` untouched causes `verifyChain` to return `false` under `CollisionResistant H`. -/
theorem tamper_rehashed_entry_breaks_next_link {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D)
    (hCR : CollisionResistant H)
    (chain : List (AuditEntry D)) (k : Nat) (hk1 : k + 1 < chain.length)
    (e' : AuditEntry D)
    (hValid : verifyChain H genesis chain = true)
    (hModified : entryPreimage e' ≠ entryPreimage chain[k]) :
    verifyChain H genesis (chain.set k e') = false := by
  cases hV' : verifyChain H genesis (chain.set k e')
  · rfl
  · exfalso
    have hk : k < chain.length := by omega
    have hk' : k < (chain.set k e').length := by simpa using hk
    have hk1' : k + 1 < (chain.set k e').length := by simpa using hk1
    have hMacNew := (verifyChain_entry_seq_and_mac H genesis (chain.set k e') hV' k hk').2
    have hMacOld := (verifyChain_entry_seq_and_mac H genesis chain hValid k hk).2
    have hLinkNew := verifyChain_adjacent_link H genesis (chain.set k e') hV' k hk1'
    have hLinkOld := verifyChain_adjacent_link H genesis chain hValid k hk1
    have hGetK : (chain.set k e')[k] = e' := List.getElem_set_self hk'
    have hGetK1 : (chain.set k e')[k + 1] = chain[k + 1] := by
      simp
    rw [hGetK] at hMacNew hLinkNew
    rw [hGetK1] at hLinkNew
    have hHashEq : H (entryPreimage e') = H (entryPreimage chain[k]) := by
      rw [← hMacNew, ← hLinkNew, hLinkOld, hMacOld]
    exact hModified (hCR _ _ hHashEq)

private theorem list_eq_append_last {α : Type} :
    ∀ (l : List α), l ≠ [] → ∃ p e, l = p ++ [e]
  | [], h => absurd rfl h
  | [x], _ => ⟨[], x, rfl⟩
  | x :: y :: rest, _ => by
    obtain ⟨p, e, hEq⟩ := list_eq_append_last (y :: rest) (by simp)
    exact ⟨x :: p, e, by rw [hEq]; rfl⟩

/-- **Global Cryptographic Head-Hash Commitment Theorem**:
    Under collision-resistant MAC `H`, two verified chains of equal length anchored at
    `genesis` with the same `headHash` are strictly IDENTICAL (`c1 = c2`).
    Consequently, NO historical modification at any index `k < n` (even re-signing
    the entire suffix!) can remain valid while preserving the published head hash. -/
theorem valid_chain_unique_by_headHash {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D)
    (hCR : CollisionResistant H) :
    ∀ (n : Nat) (c1 c2 : List (AuditEntry D)),
      c1.length = n →
      c2.length = n →
      verifyChain H genesis c1 = true →
      verifyChain H genesis c2 = true →
      headHash genesis c1 = headHash genesis c2 →
      c1 = c2
  | 0, [], [], _, _, _, _, _ => rfl
  | 0, _ :: _, _, h1, _, _, _, _ => by simp at h1
  | 0, [], _ :: _, _, h2, _, _, _ => by simp at h2
  | n + 1, c1, c2, hLen1, hLen2, hV1, hV2, hHead => by
    have hNe1 : c1 ≠ [] := by intro h; subst h; simp at hLen1
    have hNe2 : c2 ≠ [] := by intro h; subst h; simp at hLen2
    obtain ⟨p1, e1, rfl⟩ := list_eq_append_last c1 hNe1
    obtain ⟨p2, e2, rfl⟩ := list_eq_append_last c2 hNe2
    have hp1Len : p1.length = n := by simpa using hLen1
    have hp2Len : p2.length = n := by simpa using hLen2
    rw [headHash_append, headHash_append] at hHead
    simp only [headHash_singleton] at hHead
    unfold verifyChain at hV1 hV2
    rw [verifyChainFrom_append] at hV1 hV2
    simp only [verifyChainFrom, Bool.and_eq_true, decide_eq_true_eq] at hV1 hV2
    obtain ⟨hVp1, ⟨⟨_, hPrev1⟩, hMac1⟩, _⟩ := hV1
    obtain ⟨hVp2, ⟨⟨_, hPrev2⟩, hMac2⟩, _⟩ := hV2
    have hPreEq : entryPreimage e1 = entryPreimage e2 := by
      apply hCR
      rw [← hMac1, hHead, hMac2]
    have hEntryEq : e1 = e2 := by
      cases e1; cases e2
      unfold entryPreimage at hPreEq
      simp only [MacPreimage.mk.injEq] at hPreEq
      simp only [AuditEntry.mk.injEq] at hHead ⊢
      exact ⟨hPreEq.1, hPreEq.2.1, hPreEq.2.2, hHead⟩
    have hPrevHeadEq : headHash genesis p1 = headHash genesis p2 := by
      have hp := congrArg MacPreimage.prevHash hPreEq
      dsimp [entryPreimage] at hp
      rw [← hPrev1, hp, hPrev2]
    have hpEq : p1 = p2 :=
      valid_chain_unique_by_headHash H genesis hCR n p1 p2 hp1Len hp2Len hVp1 hVp2 hPrevHeadEq
    rw [hpEq, hEntryEq]

/-- Corollary: any modified chain `chain' ≠ chain` of equal length either fails
    `verifyChain` or produces a strictly different `headHash`. -/
theorem any_tamper_detected_by_verify_or_headHash {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D)
    (hCR : CollisionResistant H)
    (chain chain' : List (AuditEntry D))
    (hValid : verifyChain H genesis chain = true)
    (hSameLen : chain'.length = chain.length)
    (hDiff : chain' ≠ chain) :
    verifyChain H genesis chain' = false ∨ headHash genesis chain' ≠ headHash genesis chain := by
  cases hV' : verifyChain H genesis chain'
  · exact Or.inl rfl
  · right
    intro hHeadEq
    have hEq := valid_chain_unique_by_headHash H genesis hCR chain.length chain' chain
      hSameLen rfl hV' hValid hHeadEq
    exact hDiff hEq

/-! ### Sequence Reordering & Deletion Detection Theorems -/

/-- Swap two entries at indices `i` and `j` of a list. -/
def swapEntries {α : Type} (xs : List α) (i j : Nat)
    (hi : i < xs.length) (hj : j < xs.length) : List α :=
  (xs.set i xs[j]).set j xs[i]

/-- **Sequence Swap Detection Theorem**:
    Swapping any two distinct entries `i ≠ j` in a valid audit chain ALWAYS causes
    `verifyChain` to return `false`. -/
theorem swap_entries_breaks_verifyChain {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D)
    (chain : List (AuditEntry D)) (i j : Nat)
    (hi : i < chain.length) (hj : j < chain.length) (hNe : i ≠ j)
    (hValid : verifyChain H genesis chain = true) :
    verifyChain H genesis (swapEntries chain i j hi hj) = false := by
  cases hV' : verifyChain H genesis (swapEntries chain i j hi hj)
  · rfl
  · exfalso
    have hi' : i < (swapEntries chain i j hi hj).length := by
      unfold swapEntries; simpa using hi
    have hSeqSwapped := (verifyChain_entry_seq_and_mac H genesis _ hV' i hi').1
    have hSeqJ := (verifyChain_entry_seq_and_mac H genesis chain hValid j hj).1
    have hAtI : (swapEntries chain i j hi hj)[i] = chain[j] := by
      simp [swapEntries, Ne.symm hNe]
    rw [hAtI, hSeqJ] at hSeqSwapped
    omega

/-- **General Reordering Soundness Theorem**:
    Any non-identical rearrangement `chain'` of the entries of a valid chain `chain`
    causes `verifyChain` to return `false`. -/
theorem reordering_breaks_verifyChain {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D)
    (chain chain' : List (AuditEntry D))
    (hValid : verifyChain H genesis chain = true)
    (_hSameLen : chain'.length = chain.length)
    (hEntriesFrom : ∀ (k : Nat) (hk : k < chain'.length),
      ∃ (m : Nat) (hm : m < chain.length), chain'[k] = chain[m])
    (hNotIdentical : ∃ (k : Nat) (hk' : k < chain'.length) (hk : k < chain.length),
      chain'[k] ≠ chain[k]) :
    verifyChain H genesis chain' = false := by
  cases hV' : verifyChain H genesis chain'
  · rfl
  · exfalso
    obtain ⟨k, hk', hk, hDiff⟩ := hNotIdentical
    obtain ⟨m, hm, hEqM⟩ := hEntriesFrom k hk'
    have hSeqK := (verifyChain_entry_seq_and_mac H genesis chain' hV' k hk').1
    have hSeqM := (verifyChain_entry_seq_and_mac H genesis chain hValid m hm).1
    rw [hEqM, hSeqM] at hSeqK
    have hKM : m = k := by omega
    subst hKM
    exact hDiff hEqM

/-- **Renumbered Reordering Detection Theorem**:
    Even if an attacker swaps entry `j` into position `i ≠ j` AND rewrites its `.seq`
    to `i + 1` (keeping its original MAC `entryHash`), `verifyChain` STILL returns `false`
    under collision-resistant MAC `H`. -/
theorem renumbered_swap_breaks_verifyChain {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D)
    (hCR : CollisionResistant H)
    (chain : List (AuditEntry D)) (i j : Nat)
    (hi : i < chain.length) (hj : j < chain.length) (hNe : i ≠ j)
    (hValid : verifyChain H genesis chain = true)
    (forgedPrev : D) :
    let renumbered : AuditEntry D := { chain[j] with seq := i + 1, prevHash := forgedPrev }
    verifyChain H genesis (chain.set i renumbered) = false := by
  intro renumbered
  cases hV' : verifyChain H genesis (chain.set i renumbered)
  · rfl
  · exfalso
    have hi' : i < (chain.set i renumbered).length := by simpa using hi
    have hMacNew := (verifyChain_entry_seq_and_mac H genesis _ hV' i hi').2
    have hGetI : (chain.set i renumbered)[i] = renumbered := List.getElem_set_self hi'
    rw [hGetI] at hMacNew
    have ⟨hSeqJ, hMacJ⟩ := verifyChain_entry_seq_and_mac H genesis chain hValid j hj
    have hHashEq : H (entryPreimage renumbered) = H (entryPreimage chain[j]) := by
      have hSameHash : renumbered.entryHash = chain[j].entryHash := rfl
      rw [← hMacNew, hSameHash, hMacJ]
    have hPreEq := hCR _ _ hHashEq
    have hSeqEq := congrArg MacPreimage.seq hPreEq
    dsimp [entryPreimage, renumbered] at hSeqEq
    omega

/-- **Historical Entry Deletion Detection Theorem**:
    Erasing any non-final historical entry `k` (`k + 1 < chain.length`) shifts
    entry `k + 1` into slot `k`, breaking contiguous sequencing so `verifyChain` returns `false`. -/
theorem delete_historical_entry_breaks_verifyChain {D : Type} [DecidableEq D]
    (H : MacPreimage D → D) (genesis : D)
    (chain : List (AuditEntry D)) (k : Nat) (hk1 : k + 1 < chain.length)
    (hValid : verifyChain H genesis chain = true) :
    verifyChain H genesis (chain.eraseIdx k) = false := by
  cases hV' : verifyChain H genesis (chain.eraseIdx k)
  · rfl
  · exfalso
    have hk : k < chain.length := by omega
    have hkErase : k < (chain.eraseIdx k).length := by
      rw [List.length_eraseIdx_of_lt hk]
      omega
    have hSeqErase := (verifyChain_entry_seq_and_mac H genesis _ hV' k hkErase).1
    have hGetErase : (chain.eraseIdx k)[k] = chain[k + 1] :=
      List.getElem_eraseIdx_of_ge hkErase (Nat.le_refl k)
    have hSeqNext := (verifyChain_entry_seq_and_mac H genesis chain hValid (k + 1) hk1).1
    rw [hGetErase, hSeqNext] at hSeqErase
    omega

end OufmSpec
