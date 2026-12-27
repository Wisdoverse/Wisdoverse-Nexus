import Std

namespace Nexus.Context

-- The cap is usize::MAX. Message weights represent token_count.unwrap_or(0).
def clip (cap total : Nat) : Nat := min total cap

def synced (cap target length index popped freed remaining : Nat) : Prop :=
  index = popped ∧ index ≤ length - 1 ∧ freed ≤ cap ∧ remaining = target - freed

theorem scan_base (cap target length : Nat) :
    synced cap target length 0 0 0 target := by
  simp [synced]

theorem scan_stop (cap target length index popped freed remaining : Nat)
    (h : synced cap target length index popped freed remaining) :
    (index < length - 1 ∧ freed < target) ↔ (1 < length - popped ∧ 0 < remaining) := by
  rcases h with ⟨rfl, _, _, rfl⟩
  omega

private theorem remaining_after_step (cap target freed weight : Nat) (h : target ≤ cap) :
    target - clip cap (freed + weight) = target - freed - weight := by
  simp only [clip, Nat.min_def]
  split <;> omega

theorem scan_step (cap target length index popped freed remaining weight : Nat)
    (h : synced cap target length index popped freed remaining)
    (ht : target ≤ cap) (hi : index < length - 1) :
    synced cap target length (index + 1) (popped + 1)
      (clip cap (freed + weight)) (remaining - weight) ∧
      length - 1 - (index + 1) < length - 1 - index := by
  rcases h with ⟨rfl, _, _, rfl⟩
  refine ⟨⟨rfl, by omega, Nat.min_le_right _ _, (remaining_after_step cap target freed weight ht).symm⟩, by omega⟩

-- The scan counts a prefix before draining it. The fuel bounds the iteration.
def scan (cap target : Nat) : Nat → Nat → List Nat → Nat
  | fuel + 1, freed, weight :: rest =>
      if freed < target then 1 + scan cap target fuel (clip cap (freed + weight)) rest else 0
  | _, _, _ => 0

def pop (needed : Nat) (weights : List Nat) : List Nat :=
  match weights with
  | weight :: next :: rest =>
      if 0 < needed then pop (needed - weight) (next :: rest) else weights
  | _ => weights

private theorem scan_drop (cap target : Nat) (ht : target ≤ cap) (weights : List Nat)
    (freed : Nat) :
    weights.drop (scan cap target (weights.length - 1) freed weights) =
      pop (target - freed) weights := by
  induction weights generalizing freed with
  | nil => rfl
  | cons weight rest ih =>
    cases rest with
    | nil => rfl
    | cons next rest =>
      simp only [List.length_cons, Nat.add_sub_cancel, scan, pop]
      by_cases h : freed < target
      · have hn : 0 < target - freed := by omega
        simp only [ite_eq_left h, ite_eq_left hn, Nat.one_add, List.drop_succ_cons]
        rw [← remaining_after_step cap target freed weight ht]
        simpa using ih (clip cap (freed + weight))
      · have hn : ¬ 0 < target - freed := by omega
        simp [h, hn]

theorem eviction_equivalent (cap target : Nat) (ht : target ≤ cap) (weights : List Nat) :
    weights.drop (scan cap target (weights.length - 1) 0 weights) = pop target weights := by
  simpa using scan_drop cap target ht weights 0

theorem scan_count_le (cap target fuel freed : Nat) (weights : List Nat) :
    scan cap target fuel freed weights ≤ fuel := by
  induction fuel generalizing freed weights with
  | zero => simp [scan]
  | succ fuel ih =>
    cases weights with
    | nil => simp [scan]
    | cons weight rest =>
      simp only [scan]
      split
      · have h := ih (clip cap (freed + weight)) rest
        omega
      · omega

theorem eviction_keeps_last (cap target : Nat) (weights : List Nat) (last : Nat) :
    (let history := weights ++ [last]
     history.drop (scan cap target (history.length - 1) 0 history)).getLast? = some last := by
  dsimp
  have h := scan_count_le cap target ((weights ++ [last]).length - 1) 0 (weights ++ [last])
  rw [List.drop_append_of_le_length (by simpa using h)]
  simp

-- The manager recomputes the suffix cache when the old cache equals the cap.
def retained (cap cached freed suffix : Nat) : Nat :=
  if cached = cap then clip cap suffix else cached - freed

private theorem clip_add (cap left right : Nat) :
    clip cap (clip cap left + right) = clip cap (left + right) := by
  simp only [clip, Nat.min_def]
  (repeat' split) <;> omega

theorem recount_and_append (cap removed suffix incoming : Nat) :
    let cached := clip cap (removed + suffix)
    let kept := retained cap cached (clip cap removed) suffix
    kept = clip cap suffix ∧ clip cap (kept + incoming) = clip cap (suffix + incoming) := by
  dsimp
  have h : retained cap (clip cap (removed + suffix)) (clip cap removed) suffix = clip cap suffix := by
    unfold retained
    split
    · rfl
    · rename_i h
      have hsum : removed + suffix ≤ cap := by
        apply Classical.byContradiction
        intro hn
        apply h
        exact Nat.min_eq_right (by omega)
      simp only [clip, Nat.min_eq_left hsum, Nat.min_eq_left (show removed ≤ cap by omega),
        Nat.min_eq_left (show suffix ≤ cap by omega)]
      omega
  rw [h, clip_add]
  exact ⟨rfl, rfl⟩

def total (cap : Nat) (weights : List Nat) : Nat :=
  weights.foldl (fun cached weight => clip cap (cached + weight)) 0

theorem fold_matches_clipped_sum (cap : Nat) (weights : List Nat) :
    total cap weights = clip cap weights.sum := by
  have fold (cached : Nat) (h : cached ≤ cap) :
      weights.foldl (fun acc weight => clip cap (acc + weight)) cached =
        clip cap (cached + weights.sum) := by
    induction weights generalizing cached with
    | nil => simp [clip, Nat.min_eq_left h]
    | cons weight rest ih =>
      simp only [List.foldl_cons, List.sum_cons]
      rw [ih (clip cap (cached + weight)) (Nat.min_le_right _ _), clip_add, Nat.add_assoc]
  simpa [total] using fold 0 (Nat.zero_le cap)

theorem drain_cache (cap count : Nat) (weights : List Nat) :
    retained cap (total cap weights) (total cap (weights.take count)) (weights.drop count).sum =
      total cap (weights.drop count) := by
  have hsum : (weights.take count).sum + (weights.drop count).sum = weights.sum := by
    rw [← List.sum_append, List.take_append_drop]
  simpa only [fold_matches_clipped_sum, hsum] using
    (recount_and_append cap (weights.take count).sum (weights.drop count).sum 0).1

theorem append_cache (cap : Nat) (weights : List Nat) (incoming : Nat) :
    clip cap (total cap weights + incoming) = total cap (weights ++ [incoming]) := by
  simp [total, List.foldl_append]

-- Successful summarization replaces a prefix and recounts before append.
theorem summary_append_cache (cap batch : Nat) (weights : List Nat) (summary incoming : Nat) :
    clip cap (total cap (summary :: weights.drop batch) + incoming) =
      clip cap (summary + (weights.drop batch).sum + incoming) := by
  rw [fold_matches_clipped_sum, clip_add, List.sum_cons]

def recent {α : Type} (limit : Nat) (messages : List α) : List α :=
  messages.drop (messages.length - limit)

theorem recent_length {α : Type} (limit : Nat) (messages : List α) :
    (recent limit messages).length = min limit messages.length := by
  simp only [recent, List.length_drop, Nat.min_def]
  split <;> omega

theorem recent_exact_suffix {α : Type} (removed suffix : List α) :
    recent suffix.length (removed ++ suffix) = suffix := by
  have start : (removed ++ suffix).length - suffix.length = removed.length := by
    simp
  rw [recent, start, List.drop_append_length]

-- ContextWindow.push appends one entry and removes the oldest excess.
private theorem recent_push {α : Type} (limit : Nat) (entries : List α) (entry : α) :
    recent limit (recent limit entries ++ [entry]) = recent limit (entries ++ [entry]) := by
  have h : recent limit entries ++ [entry] = (entries ++ [entry]).drop (entries.length - limit) := by
    exact (List.drop_append_of_le_length (Nat.sub_le _ _)).symm
  rw [h]
  simp only [recent, List.drop_drop, List.length_drop]
  congr 1
  simp only [List.length_append, List.length_cons, List.length_nil]
  omega

theorem window_pushes {α : Type} (limit : Nat) (entries added : List α) :
    added.foldl (fun kept entry => recent limit (kept ++ [entry])) (recent limit entries) =
      recent limit (entries ++ added) := by
  induction added generalizing entries with
  | nil => simp
  | cons entry rest ih =>
    rw [List.foldl_cons, recent_push, ih]
    simp

def scalarBytes (scalars : List Char) : Nat :=
  (scalars.map Char.utf8Size).sum

-- Read only complete scalars within a byte boundary.
def scalarsWithin (bytes : Nat) : List Char → List Char
  | [] => []
  | c :: rest =>
    if c.utf8Size ≤ bytes then c :: scalarsWithin (bytes - c.utf8Size) rest else []

private theorem scalarsWithin_take (k : Nat) (scalars : List Char) :
    scalarsWithin (scalarBytes (scalars.take k)) scalars = scalars.take k := by
  induction scalars generalizing k with
  | nil => simp [scalarsWithin]
  | cons c rest ih =>
    cases k with
    | zero => simp [scalarBytes, scalarsWithin, Nat.not_le_of_lt (Char.utf8Size_pos c)]
    | succ k =>
      change (if c.utf8Size ≤ c.utf8Size + scalarBytes (rest.take k) then
          c :: scalarsWithin (c.utf8Size + scalarBytes (rest.take k) - c.utf8Size) rest else []) =
        c :: rest.take k
      simp [ih]

-- char_indices starts at zero and advances by each scalar width. At exhaustion use the end.
def scalarBoundary : Nat → List Char → Nat
  | 0, _ | _, [] => 0
  | k + 1, c :: rest => c.utf8Size + scalarBoundary k rest

theorem scalar_boundary_byte_size (k : Nat) (scalars : List Char) :
    scalarBoundary k scalars = scalarBytes (scalars.take k) := by
  induction scalars generalizing k with
  | nil => cases k <;> rfl
  | cons c rest ih => cases k <;> simp [scalarBoundary, ih, scalarBytes]

theorem snippet_at_scalar_boundary (k : Nat) (scalars : List Char) :
    scalarsWithin (scalarBoundary k scalars) scalars = scalars.take k := by
  rw [scalar_boundary_byte_size]
  exact scalarsWithin_take k scalars

theorem blind_subtraction_loses_retained_token (cap : Nat) (h : 0 < cap) :
    clip cap (cap + 1) - clip cap cap ≠ clip cap 1 := by
  simp only [clip, Nat.min_self, Nat.min_def]
  split <;> split <;> omega

theorem retained_and_incoming_can_exceed_window (cap : Nat) (h : 6 ≤ cap) :
    let window := 4
    let old := 3
    let incoming := 3
    let combined := clip cap (old + incoming)
    let target := combined - window
    old ≤ window ∧ incoming ≤ window ∧ target = 2 ∧
      scan cap target ([old].length - 1) 0 [old] = 0 ∧ window < combined := by
  simp [clip, scan, Nat.min_eq_left h]

end Nexus.Context
