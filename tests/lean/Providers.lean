import Std

namespace Nexus.Providers

-- AgentRegistry::query counts only matching rows. The caller supplies wordMax for usize::MAX.
def pageStart (total offset : Nat) : Nat := min total offset
def pageEnd (wordMax total offset limit : Nat) : Nat :=
  min total (min wordMax (pageStart total offset + limit))

def copied (offset limit rank : Nat) : Nat := min limit (rank - offset)
def appendRow (offset limit rank : Nat) : Prop :=
  offset ≤ rank ∧ copied offset limit rank < limit

theorem copied_initial (offset limit : Nat) : copied offset limit 0 = 0 := by
  simp [copied]

theorem copied_step (offset limit rank : Nat) :
    copied offset limit (rank + 1) =
      copied offset limit rank + (if offset ≤ rank ∧ copied offset limit rank < limit
        then 1 else 0) := by
  unfold copied
  split <;> omega

theorem page_end_saturation (wordMax total offset limit : Nat) (fits : total ≤ wordMax) :
    pageEnd wordMax total offset limit = min total (pageStart total offset + limit) := by
  unfold pageEnd
  omega

theorem append_row_iff_in_slice (wordMax total offset limit rank : Nat)
    (fits : total ≤ wordMax) (visiting : rank < total) :
    appendRow offset limit rank ↔
      pageStart total offset ≤ rank ∧ rank < pageEnd wordMax total offset limit := by
  rw [page_end_saturation _ _ _ _ fits]
  unfold appendRow copied pageStart
  omega

theorem copied_at_end (wordMax total offset limit : Nat) (fits : total ≤ wordMax) :
    copied offset limit total = pageEnd wordMax total offset limit - pageStart total offset := by
  rw [page_end_saturation _ _ _ _ fits]
  unfold copied pageStart
  omega

-- stream_request filters metadata. until_terminal drops the source on Done or Err.
inductive StreamEvent where
  | delta | metadata | done | error
  deriving DecidableEq

structure StreamState where
  live : Bool
  done : Nat
  errors : Nat
  deriving DecidableEq

def validStream (state : StreamState) : Prop :=
  state.done + state.errors = if state.live then 0 else 1

def initialStream : StreamState := ⟨true, 0, 0⟩

def emitEvent (state : StreamState) (event : StreamEvent) : List StreamEvent :=
  if state.live then
    match event with
    | .metadata => []
    | _ => [event]
  else []

def streamStep (state : StreamState) (event : StreamEvent) : StreamState :=
  if state.live then
    match event with
    | .done => ⟨false, state.done + 1, state.errors⟩
    | .error => ⟨false, state.done, state.errors + 1⟩
    | _ => state
  else state

def streamOutput (state : StreamState) : List StreamEvent → List StreamEvent
  | [] => []
  | event :: rest => emitEvent state event ++ streamOutput (streamStep state event) rest

theorem stream_initial_valid : validStream initialStream := rfl

theorem stream_step_valid (state : StreamState) (event : StreamEvent) (h : validStream state) :
    validStream (streamStep state event) := by
  cases state with
  | mk live done errors =>
    cases live <;> cases event <;> simp [streamStep, validStream] at * <;> omega

theorem stream_run_valid (state : StreamState) (events : List StreamEvent)
    (h : validStream state) : validStream (events.foldl streamStep state) := by
  induction events generalizing state with
  | nil => exact h
  | cons event rest ih => exact ih (streamStep state event) (stream_step_valid state event h)

theorem stream_closed_step (state : StreamState) (event : StreamEvent) (closed : state.live = false) :
    streamStep state event = state ∧ emitEvent state event = [] := by
  simp [streamStep, emitEvent, closed]

theorem stream_closed_output (state : StreamState) (events : List StreamEvent)
    (closed : state.live = false) : streamOutput state events = [] := by
  induction events with
  | nil => rfl
  | cons event rest ih => simp [streamOutput, streamStep, emitEvent, closed, ih]

theorem stream_output_shape (state : StreamState) (events : List StreamEvent) :
    ∃ deltas : Nat, ∃ terminal : List StreamEvent,
      (terminal = [] ∨ terminal = [.done] ∨ terminal = [.error]) ∧
        streamOutput state events = List.replicate deltas .delta ++ terminal := by
  induction events with
  | nil => exact ⟨0, [], Or.inl rfl, rfl⟩
  | cons event rest ih =>
    by_cases closed : state.live = false
    · exact ⟨0, [], Or.inl rfl, stream_closed_output state _ closed⟩
    have live : state.live = true := by cases h : state.live <;> simp_all
    cases event with
    | delta =>
      obtain ⟨n, terminal, shape, output⟩ := ih
      exact ⟨n + 1, terminal, shape, by
        simp [streamOutput, emitEvent, streamStep, live, output, List.replicate_succ]⟩
    | metadata => simpa [streamOutput, emitEvent, streamStep, live] using ih
    | done =>
      exact ⟨0, [.done], Or.inr (Or.inl rfl), by
        simp [streamOutput, emitEvent, streamStep, live, stream_closed_output]⟩
    | error =>
      exact ⟨0, [.error], Or.inr (Or.inr rfl), by
        simp [streamOutput, emitEvent, streamStep, live, stream_closed_output]⟩

theorem old_stream_fallback_counterexample :
    let afterError := streamStep initialStream .error
    afterError = ⟨false, 0, 1⟩ ∧
      ¬ validStream { afterError with done := afterError.done + 1 } := by
  simp [streamStep, initialStream, validStream]

-- Embedding decode rejects out-of-range or occupied slots. Accepted vectors have nonzero width.
abbrev Slots (n : Nat) := Fin n → Option Nat

def emptySlots (n : Nat) : Slots n := fun _ => none

def place (slots : Slots n) (index : Fin n) (row : Nat) : Slots n :=
  fun atIndex => if atIndex = index then some row else slots atIndex

theorem empty_slot (index : Fin n) : emptySlots n index = none := rfl

theorem place_own_slot (slots : Slots n) (index : Fin n) (row : Nat) :
    place slots index row index = some row := by
  simp [place]

theorem place_preserves_other (slots : Slots n) (index other : Fin n) (row : Nat)
    (different : other ≠ index) : place slots index row other = slots other := by
  simp [place, different]

theorem free_slots_step (n rows free : Nat) (room : rows < n) (count : free = n - rows) :
    free - 1 = n - (rows + 1) ∧ (rows + 1 = n → free - 1 = 0) := by
  omega

def placeRows (row : Nat) (slots : Slots n) : List (Fin n) → Slots n
  | [] => slots
  | index :: rest => placeRows (row + 1) (place slots index row) rest

theorem placed_slot_nonempty (row : Nat) (slots : Slots n) (indices : List (Fin n))
    (index : Fin n) :
    placeRows row slots indices index ≠ none ↔ index ∈ indices ∨ slots index ≠ none := by
  induction indices generalizing row slots with
  | nil => simp [placeRows]
  | cons head rest ih =>
    rw [placeRows, ih]
    by_cases same : index = head <;> simp [place, same]

theorem full_index_coverage (indices : List (Fin n)) (unique : indices.Nodup)
    (count : indices.length = n) (index : Fin n) : index ∈ indices := by
  by_cases present : index ∈ indices
  · exact present
  exfalso
  have subset : indices ⊆ (List.finRange n).erase index := by
    intro other member
    have different : other ≠ index := by
      intro same
      exact present (same ▸ member)
    exact (List.mem_erase_of_ne different).mpr (List.mem_finRange other)
  have size := unique.length_le_of_subset subset
  rw [List.length_erase_of_mem (List.mem_finRange index), List.length_finRange, count] at size
  have bound := index.isLt
  omega

theorem accepted_batch_fills_all_slots (indices : List (Fin n)) (unique : indices.Nodup)
    (count : indices.length = n) (index : Fin n) :
    placeRows 0 (emptySlots n) indices index ≠ none := by
  exact (placed_slot_nonempty _ _ _ _).mpr (Or.inl (full_index_coverage indices unique count index))

theorem old_sorted_batch_counterexample :
    ∃ first second : Fin 2, first ≤ second ∧
      ([first, second] : List (Fin 2)).length = 2 ∧
      (1 : Fin 2) ∉ ([first, second] : List (Fin 2)) := by
  exact ⟨0, 0, by decide⟩

end Nexus.Providers
