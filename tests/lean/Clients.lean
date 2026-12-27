import Std

namespace Nexus.Clients

/- Web flushOfflineQueue projects one entry across every overlapping snapshot
   of a visit. Failure releases the mark. An acknowledgement keeps it.
   This counts responses observed by the store, not server-side writes. -/
def Retry (pending confirmed : Nat) (marked queued : Bool) : Prop :=
  pending + confirmed ≤ 1 ∧
  (marked = true ↔ 0 < pending + confirmed) ∧ (queued = true ↔ confirmed = 0)

theorem retry_start : Retry 0 0 false true := by simp [Retry]

theorem retry_transitions (p c : Nat) (m q : Bool) (h : Retry p c m q) :
    (m = false → Retry (p + 1) c true q) ∧
    (p > 0 → Retry (p - 1) c false q) ∧
    (p > 0 → Retry (p - 1) (c + 1) true false) ∧
    (c > 0 → p = 0 ∧ m = true ∧ q = false) := by
  cases m <;> cases q <;> simp [Retry] at * <;> omega

theorem cleared_mark_counterexample :
    Retry 1 0 true true ∧ Retry 0 1 true false ∧
    ¬ Retry 0 1 false false ∧ ¬ Retry 1 1 true false := by simp [Retry]

-- The completion guard compares the captured visit or request identity.
-- Model a fresh symbol by a distinct value, independent of the room name.
def complete {α : Type} (current : Nat) (state : α) (reply : Nat × α) : α :=
  if reply.1 = current then reply.2 else state

theorem stale_completions_ignored {α : Type} (current : Nat) (state : α)
    (replies : List (Nat × α)) (stale : ∀ r ∈ replies, r.1 ≠ current) :
    replies.foldl (complete current) state = state := by
  induction replies with
  | nil => rfl
  | cons r rs ih =>
    have diff := stale r (by simp)
    rw [List.foldl_cons, show complete current state r = state by simp [complete, diff]]
    exact ih fun x hx => stale x (by simp [hx])

theorem reused_identity_counterexample :
    complete 1 "new visit" (1, "old visit") ≠ "new visit" := by decide

section History
variable {Row Key : Type} [DecidableEq Key] (key : Row → Key)

-- A set is its membership function. Only saved rows populate this index.
def insertKey (known : Key → Bool) (row : Row) : Key → Bool :=
  fun k => known k || decide (key row = k)

theorem lookup_matches_scan (rows : List Row) (known : Key → Bool) (k : Key) :
    (rows.foldl (insertKey key) known) k =
      (known k || rows.any (fun row => decide (key row = k))) := by
  induction rows generalizing known with
  | nil => simp
  | cons r rs ih =>
    rw [List.foldl_cons, ih, List.any_cons]
    simp [insertKey, Bool.or_assoc]

def appendMissing (known : Key → Bool) (acc : List Row) (row : Row) : List Row :=
  if known (key row) then acc else acc ++ [row]

omit [DecidableEq Key] in
theorem stable_append (known : Key → Bool) (acc current : List Row) :
    current.foldl (appendMissing key known) acc =
      acc ++ current.filter (fun row => !known (key row)) := by
  induction current generalizing acc with
  | nil => simp
  | cons r rs ih =>
    rw [List.foldl_cons, ih]
    cases h : known (key r) <;> simp [appendMissing, h]

def indexedMerge (saved current : List Row) : List Row :=
  let index := saved.foldl (insertKey key) (fun _ => false)
  current.foldl (appendMissing key index) saved

-- Exact list equality includes order, repeated IDs and every payload.
theorem merge_matches_scan (saved current : List Row) :
    indexedMerge key saved current =
      saved ++ current.filter (fun row => !(saved.any (fun s => decide (key s = key row)))) := by
  unfold indexedMerge
  dsimp only
  rw [stable_append]
  simp [lookup_matches_scan]

end History
end Nexus.Clients
