import Std

namespace Nexus.Observer

section Delivery
variable {Event : Type} (sequence : Event → Nat)

-- Both SDKs start at cursor zero and process each batch in response order.
def scan (cursor : Nat) : List Event → Nat × List Event
  | [] => (cursor, [])
  | event :: rest =>
    if cursor < sequence event then
      let (last, emitted) := scan (sequence event) rest
      (last, event :: emitted)
    else
      scan cursor rest

theorem scan_append (cursor : Nat) (first next : List Event) :
    scan sequence cursor (first ++ next) =
      let (middle, emitted) := scan sequence cursor first
      let (last, later) := scan sequence middle next
      (last, emitted ++ later) := by
  induction first generalizing cursor with
  | nil => simp [scan]
  | cons event rest ih =>
    by_cases fresh : cursor < sequence event
    · simp [scan, fresh, ih, List.cons_append]
    · simp [scan, fresh, ih]

theorem cursor_is_maximum (cursor : Nat) (events : List Event) :
    (scan sequence cursor events).1 = events.foldl (fun last event => max last (sequence event)) cursor := by
  induction events generalizing cursor with
  | nil => rfl
  | cons event rest ih =>
    by_cases fresh : cursor < sequence event
    · simp [scan, fresh, ih, Nat.max_eq_right (Nat.le_of_lt fresh)]
    · simp [scan, fresh, ih, Nat.max_eq_left (Nat.le_of_not_gt fresh)]

theorem delivery_invariants (cursor : Nat) (events : List Event) :
    let (last, emitted) := scan sequence cursor events
    cursor ≤ last ∧ emitted.Sublist events ∧
      (∀ event ∈ emitted, cursor < sequence event ∧ sequence event ≤ last) ∧
      emitted.Pairwise (fun first next => sequence first < sequence next) := by
  induction events generalizing cursor with
  | nil => simp [scan]
  | cons event rest ih =>
    by_cases fresh : cursor < sequence event
    · obtain ⟨grows, sub, bounds, ordered⟩ := ih (sequence event)
      simp only [scan, ite_eq_left fresh]
      refine ⟨Nat.le_trans (Nat.le_of_lt fresh) grows, .cons_cons event sub, ?_, ?_⟩
      · intro entry member
        rcases List.mem_cons.mp member with rfl | member
        · exact ⟨fresh, grows⟩
        · obtain ⟨lower, upper⟩ := bounds entry member
          exact ⟨Nat.lt_trans fresh lower, upper⟩
      · exact .cons (fun entry member => (bounds entry member).1) ordered
    · obtain ⟨grows, sub, bounds, ordered⟩ := ih cursor
      simpa only [scan, ite_eq_right fresh] using
        (show _ ∧ _ ∧ _ ∧ _ from ⟨grows, .cons event sub, bounds, ordered⟩)

theorem duplicate_sequences_suppressed (cursor : Nat) (events : List Event) :
    ((scan sequence cursor events).2.map sequence).Nodup := by
  have ordered := (delivery_invariants sequence cursor events).2.2.2
  rw [List.nodup_iff_pairwise_ne, List.pairwise_map]
  exact ordered.imp (fun lt => Nat.ne_of_lt lt)

theorem fresh_ordered_batch_delivered (cursor : Nat) (events : List Event)
    (fresh : ∀ event ∈ events, cursor < sequence event)
    (ordered : events.Pairwise (fun first next => sequence first < sequence next)) :
    (scan sequence cursor events).2 = events := by
  induction events generalizing cursor with
  | nil => rfl
  | cons event rest ih =>
    obtain ⟨later, tailOrdered⟩ := List.pairwise_cons.mp ordered
    simp [scan, fresh event (by simp), ih (sequence event) later tailOrdered]

end Delivery

-- This batch starts fresh at zero, but sequence 1 arrives after sequence 2.
theorem unordered_fresh_batch_can_drop_entries :
    (∀ event ∈ [2, 1], 0 < event) ∧ scan id 0 [2, 1] = (2, [2]) := by
  simp [scan]

-- Durations are exact natural milliseconds. Nonpositive retry hints act as zero.
-- The Python budget is the remaining duration at sleep, clamped to zero.
def typescriptWait (timeout poll retryAfter : Nat) : Nat :=
  min timeout (max 1000 (max poll retryAfter))

def pythonWait (remaining poll retryAfter : Nat) : Nat :=
  min remaining (max 1000 (max poll retryAfter))

private theorem capped_wait_bounds (budget poll retryAfter : Nat) :
    let wait := min budget (max 1000 (max poll retryAfter))
    wait ≤ budget ∧ min budget 1000 ≤ wait ∧
      min budget poll ≤ wait ∧ min budget retryAfter ≤ wait := by
  dsimp
  omega

theorem typescript_wait_bounds (timeout poll retryAfter : Nat) :
    let wait := typescriptWait timeout poll retryAfter
    wait ≤ timeout ∧ min timeout 1000 ≤ wait ∧
      min timeout poll ≤ wait ∧ min timeout retryAfter ≤ wait :=
  capped_wait_bounds timeout poll retryAfter

theorem python_wait_bounds (remaining poll retryAfter : Nat) :
    let wait := pythonWait remaining poll retryAfter
    wait ≤ remaining ∧ min remaining 1000 ≤ wait ∧
      min remaining poll ≤ wait ∧ min remaining retryAfter ≤ wait :=
  capped_wait_bounds remaining poll retryAfter

end Nexus.Observer
