import Std

/- The gateway serializes each stats update. Task IDs need not be unique.
   Counts here are exact, before any machine counter overflows. -/
namespace Nexus.IndexQueue

structure Counts where
  accepted : Nat
  pending : Nat
  completed : Nat
  failed : Nat

def Balanced (s : Counts) : Prop :=
  s.accepted = s.pending + s.completed + s.failed

inductive Event where
  | enqueue | retry | success | failure

-- Workers must have pending work before retry or completion. The model
-- leaves an invalid event unchanged. Rust assumes the precondition holds.
def applyEvent (s : Counts) : Event → Counts
  | .enqueue => {s with accepted := s.accepted + 1, pending := s.pending + 1}
  | .retry => s
  | .success => if s.pending = 0 then s else
      {s with pending := s.pending - 1, completed := s.completed + 1}
  | .failure => if s.pending = 0 then s else
      {s with pending := s.pending - 1, failed := s.failed + 1}

theorem event_preserves (s : Counts) (e : Event) (h : Balanced s) :
    Balanced (applyEvent s e) := by
  unfold Balanced at *
  by_cases hp : s.pending = 0 <;> cases e <;> simp [applyEvent, hp] <;> omega

theorem trace_preserves (events : List Event) (s : Counts) (h : Balanced s) :
    Balanced (events.foldl applyEvent s) := by
  induction events generalizing s with
  | nil => exact h
  | cons e es ih => exact ih _ (event_preserves s e h)

theorem from_empty (events : List Event) :
    Balanced (events.foldl applyEvent ⟨0, 0, 0, 0⟩) := trace_preserves events _ rfl

-- indexing/queue.rs increments with saturation, then tests the strict limit.
theorem retry_decreases (attempt limit cap : Nat) (bounded : limit ≤ cap)
    (retry : min cap (attempt + 1) < limit) :
    limit - min cap (attempt + 1) < limit - attempt := by omega

theorem duplicate_id_counterexample :
    let id := 7
    let oldCount := if id = 7 then 1 else 2
    ¬ Balanced ⟨2, oldCount, 0, 0⟩ := by
  simp [Balanced]

end Nexus.IndexQueue

namespace Nexus.Pool

-- Entries own permits. Reservations and drops may straddle a lock boundary.
def Slots (cap free reserved rows active retiring : Nat) : Prop :=
  rows = active ∧ cap = free + reserved + active + retiring

theorem empty_slots (cap : Nat) : Slots cap cap 0 0 0 0 := by simp [Slots]

theorem slot_transitions (cap f r n a t : Nat) (h : Slots cap f r n a t) :
    (0 < f → Slots cap (f - 1) (r + 1) n a t) ∧
    (0 < r → Slots cap (f + 1) (r - 1) n a t) ∧
    (0 < r → Slots cap f (r - 1) (n + 1) (a + 1) t) ∧
    (0 < n → Slots cap f r (n - 1) (a - 1) (t + 1)) ∧
    (0 < t → Slots cap (f + 1) r n a (t - 1)) ∧ n ≤ cap := by
  unfold Slots at *
  omega

theorem cancelled_add_counterexample :
    Slots 1 0 1 0 0 0 ∧ ¬ Slots 1 1 0 1 0 0 := by simp [Slots]

-- metrics.rs publishes signed active deltas and positive peak deltas.
-- Pending changes can be delivered out of order. An intermediate reading can lag.
-- This assumes exact gauge arithmetic and excludes the legacy absolute setters.
def Gauges (entries active pending high shown owed : Int) : Prop :=
  0 ≤ entries ∧ entries = active + pending ∧
  0 ≤ shown ∧ 0 ≤ owed ∧ high = shown + owed

theorem empty_gauges : Gauges 0 0 0 0 0 0 := by simp [Gauges]

theorem gauge_transitions (n a u h p q observed delta : Int)
    (valid : Gauges n a u h p q) :
    Gauges (n + 1) a (u + 1) h p q ∧
    (0 < n → Gauges (n - 1) a (u - 1) h p q) ∧
    Gauges n (a + delta) (u - delta) h p q ∧
    Gauges n a u (max observed h) p (q + (max observed h - h)) ∧
    (0 ≤ delta → delta ≤ q → p ≤ p + delta ∧ Gauges n a u h (p + delta) (q - delta)) ∧
    (u = 0 → q = 0 → a = n ∧ p = h) := by
  unfold Gauges at *
  omega

-- The old two absolute stores can arrive in reverse order.
theorem delayed_store_counterexample :
    let high := 0
    let first := 1
    let second := 2
    let shown := if second > max first high then second else 0
    (if first > high then first else shown) < shown := by decide

end Nexus.Pool
