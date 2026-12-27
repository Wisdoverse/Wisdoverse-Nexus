import Std

namespace Nexus.Budgets

def maxEvents : Nat := 512

structure RunCount where
  cursor : Nat
  bytes : Nat

-- queued_run emits queued and optionally tool_completed. Start emits running.
def afterStart (hasTool : Bool) : RunCount :=
  ⟨if hasTool then 3 else 2, 0⟩

-- RunMutation::Delta uses UTF-8 byte length and usize::saturating_sub.
-- A rejected delta leaves the run unchanged.
def delta (cap : Nat) (run : RunCount) (size : Nat) : RunCount :=
  if size > cap - run.bytes ∨ run.cursor ≥ maxEvents - 1 then run
  else ⟨run.cursor + 1, run.bytes + size⟩

-- AgentRun::event increments the last sequence. Each legal finish emits one event.
def finish (run : RunCount) : RunCount :=
  ⟨run.cursor + 1, run.bytes⟩

theorem delta_preserves (cap size : Nat) (run : RunCount)
    (bytes : run.bytes ≤ cap) (cursor : run.cursor < maxEvents) :
    (delta cap run size).bytes ≤ cap ∧ (delta cap run size).cursor < maxEvents := by
  unfold delta
  split
  · exact ⟨bytes, cursor⟩
  · rename_i accepted
    have enough : size ≤ cap - run.bytes := by omega
    have slot : run.cursor < maxEvents - 1 := by omega
    simp only [maxEvents] at *
    constructor <;> omega

theorem trace_preserves (sizes : List Nat) (cap : Nat) (run : RunCount)
    (bytes : run.bytes ≤ cap) (cursor : run.cursor < maxEvents) :
    (sizes.foldl (delta cap) run).bytes ≤ cap ∧
      (sizes.foldl (delta cap) run).cursor < maxEvents := by
  induction sizes generalizing run with
  | nil => exact ⟨bytes, cursor⟩
  | cons size rest ih =>
    have step := delta_preserves cap size run bytes cursor
    exact ih _ step.1 step.2

-- Usage, rejected mutations, and repeated Start leave both counts unchanged.
theorem terminal_cursor (sizes : List Nat) (cap : Nat) (hasTool : Bool) :
    let run := sizes.foldl (delta cap) (afterStart hasTool)
    (finish run).cursor ≤ maxEvents ∧
      (finish run).cursor = run.cursor + 1 ∧ (finish run).bytes ≤ cap := by
  have bounded := trace_preserves sizes cap (afterStart hasTool)
    (by cases hasTool <;> simp [afterStart]) (by cases hasTool <;> decide)
  exact ⟨bounded.2, rfl, bounded.1⟩

theorem exact_byte_boundary (cap : Nat) (run : RunCount)
    (bytes : run.bytes ≤ cap) (cursor : run.cursor < maxEvents - 1) :
    (delta cap run (cap - run.bytes)).bytes = cap ∧
      delta cap run (cap - run.bytes + 1) = run := by
  simp [delta, show ¬ run.cursor ≥ maxEvents - 1 by omega, Nat.add_sub_of_le bytes]

theorem reserved_slot_rejects_empty_delta (cap : Nat) (run : RunCount)
    (atLimit : run.cursor = maxEvents - 1) :
    delta cap run 0 = run ∧ (finish run).cursor = maxEvents := by
  simp [delta, finish, atLimit, maxEvents]

def u32Max : Nat := 4294967295

-- Each Bool classifies the current outcome. A missing outcome ends the trace
-- at the current request. Success and nonretriable errors both stop.
def retriesUsed (budget retries : Nat) : List Bool → Nat
  | [] => retries
  | retriable :: rest =>
    if !retriable || retries == budget then retries
    else retriesUsed budget (retries + 1) rest

theorem retry_bound (outcomes : List Bool) (budget retries : Nat)
    (reachable : retries ≤ budget) :
    retriesUsed budget retries outcomes ≤ budget := by
  induction outcomes generalizing retries with
  | nil => exact reachable
  | cons retriable rest ih =>
    unfold retriesUsed
    split
    · exact reachable
    · rename_i continues
      apply ih
      cases retriable <;> simp_all <;> omega

theorem request_bound (outcomes : List Bool) (budget : Nat) :
    retriesUsed budget 0 outcomes + 1 ≤ budget + 1 :=
  Nat.succ_le_succ (retry_bound outcomes budget 0 (Nat.zero_le _))

theorem exhausts_retry_budget (available budget retries : Nat)
    (reachable : retries ≤ budget) :
    retriesUsed budget retries (List.replicate available true) =
      min budget (retries + available) := by
  induction available generalizing retries with
  | zero => simp [retriesUsed, Nat.min_eq_right reachable]
  | succ available ih =>
    simp only [List.replicate_succ, retriesUsed, Bool.not_true, Bool.false_or,
      beq_iff_eq]
    split
    · omega
    · rw [ih _ (by omega)]
      congr 1
      omega

-- The continuing branch increments u32 retries and consumes one retry slot.
theorem retry_increment (budget retries : Nat) (valid : budget ≤ u32Max)
    (reachable : retries ≤ budget) (continues : retries ≠ budget) :
    retries + 1 ≤ u32Max ∧ budget - (retries + 1) < budget - retries := by
  omega

-- RetryExhausted reports retries.saturating_add(1).
theorem exhaustion_report (budget : Nat) (valid : budget ≤ u32Max) :
    min u32Max (retriesUsed budget 0 (List.replicate budget true) + 1) =
      if budget = u32Max then u32Max else budget + 1 := by
  rw [exhausts_retry_budget budget budget 0 (Nat.zero_le _)]
  split <;> omega

-- Duration is measured in nanoseconds. backoff uses a checked u32 shift
-- and caps the duration product at Duration::MAX.
def durationMax : Nat := 18446744073709551615999999999

def factor (attempt : Nat) : Nat :=
  if attempt < 32 then 2 ^ attempt else u32Max

def backoff (base attempt : Nat) : Nat :=
  min durationMax (base * factor attempt)

theorem factor_bounds (attempt : Nat) : 1 ≤ factor attempt ∧ factor attempt ≤ u32Max := by
  unfold factor
  split
  · rename_i small
    have low : 2 ^ 0 ≤ 2 ^ attempt := Nat.pow_le_pow_right (by decide) (Nat.zero_le _)
    have high : 2 ^ attempt ≤ 2 ^ 31 := Nat.pow_le_pow_right (by decide) (by omega)
    simp only [u32Max]
    omega
  · decide

theorem backoff_bounds (base attempt : Nat) (validBase : base ≤ durationMax) :
    base ≤ backoff base attempt ∧ backoff base attempt ≤ durationMax := by
  have lower := Nat.mul_le_mul_left base (factor_bounds attempt).1
  unfold backoff
  omega

theorem backoff_saturates (base attempt : Nat) (large : 32 ≤ attempt) :
    backoff base attempt = min durationMax (base * u32Max) := by
  simp [backoff, factor, show ¬ attempt < 32 by omega]

theorem backoff_zero (attempt : Nat) : backoff 0 attempt = 0 := by
  simp [backoff]

theorem backoff_max (attempt : Nat) : backoff durationMax attempt = durationMax := by
  have bound := backoff_bounds durationMax attempt (Nat.le_refl _)
  omega

theorem last_shift_and_first_fallback :
    factor 31 = 2147483648 ∧ factor 32 = u32Max := by
  decide

-- The old shift at 32 exceeds the u32 width. With overflow checks disabled,
-- Rust masks the shift amount and uses factor 1.
theorem old_masked_shift_at_32 :
    2 ^ (32 % 32) = 1 ∧ factor 32 = u32Max ∧ 2 ^ (32 % 32) < factor 32 := by
  decide

end Nexus.Budgets
