import Std

namespace Nexus.Calendar

-- Use timestamp ranks in chronological order, including leap seconds.
structure TimeRange where
  start : Nat
  finish : Nat

def Contains (range : TimeRange) (tick : Nat) : Prop :=
  range.start ≤ tick ∧ tick < range.finish

def detectOverlap (a b : TimeRange) : Option TimeRange :=
  let start := max a.start b.start
  let finish := min a.finish b.finish
  if start < finish then some ⟨start, finish⟩ else none

def overlapsWith (a b : TimeRange) : Bool :=
  (detectOverlap a b).isSome

def oldOverlapsWith (a b : TimeRange) : Prop :=
  a.start < b.finish ∧ b.start < a.finish

theorem intersection_membership (a b : TimeRange) (tick : Nat) :
    (∃ result, detectOverlap a b = some result ∧ Contains result tick) ↔
      Contains a tick ∧ Contains b tick := by
  constructor
  · rintro ⟨result, h, member⟩
    dsimp [detectOverlap] at h
    split at h
    · simp only [Option.some.injEq] at h
      subst result
      simp only [Contains] at *
      omega
    · contradiction
  · intro ⟨inA, inB⟩
    unfold Contains at inA inB
    have nonempty : max a.start b.start < min a.finish b.finish := by omega
    refine ⟨⟨max a.start b.start, min a.finish b.finish⟩, ?_, ?_⟩
    · simp [detectOverlap, nonempty]
    · simp only [Contains]
      omega

theorem overlaps_iff_common_tick (a b : TimeRange) :
    overlapsWith a b = true ↔ ∃ tick, Contains a tick ∧ Contains b tick := by
  dsimp [overlapsWith, detectOverlap]
  split
  · rename_i nonempty
    simp only [Option.isSome_some, true_iff]
    refine ⟨max a.start b.start, ?_⟩
    unfold Contains
    omega
  · rename_i empty
    simp only [Option.isSome_none, Bool.false_eq_true, false_iff]
    rintro ⟨tick, inA, inB⟩
    unfold Contains at inA inB
    omega

theorem preserves_positive_length_overlap (a b : TimeRange)
    (aNonempty : a.start < a.finish) (bNonempty : b.start < b.finish) :
    overlapsWith a b = true ↔ oldOverlapsWith a b := by
  rw [overlaps_iff_common_tick]
  unfold oldOverlapsWith
  constructor
  · rintro ⟨tick, inA, inB⟩
    unfold Contains at inA inB
    omega
  · intro crosses
    refine ⟨max a.start b.start, ?_⟩
    unfold Contains
    omega

theorem old_empty_interval_counterexample :
    oldOverlapsWith ⟨1, 1⟩ ⟨0, 2⟩ ∧ overlapsWith ⟨1, 1⟩ ⟨0, 2⟩ = false := by
  unfold oldOverlapsWith
  decide

end Nexus.Calendar
