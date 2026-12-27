import Std

namespace Nexus.Registry

variable {Key Value : Type} [DecidableEq Key]

abbrev Store (Key Value : Type) := Key → Option Value

def set (store : Store Key Value) (key : Key) (value : Option Value) : Store Key Value :=
  fun query => if query = key then value else store query

def commit (store : Store Key Value) (key : Key) (value : Value) : Store Key Value × Bool :=
  if (store key).isSome then (store, false) else (set store key (some value), true)

def remove (store : Store Key Value) (key : Key) : Store Key Value × Option Value :=
  (set store key none, store key)

-- Plugin commits follow successful initialization. Skill registration uses the same commit rule.
theorem first_commit_wins (store : Store Key Value) (key : Key) (first next : Value)
    (empty : store key = none) :
    let accepted := commit store key first
    let rejected := commit accepted.1 key next
    accepted.2 = true ∧ rejected = (accepted.1, false) ∧ rejected.1 key = some first := by
  simp [commit, empty, set]

theorem competing_commits_preserve_winner (store : Store Key Value) (key : Key)
    (winner : Value) (present : store key = some winner) (competitors : List Value) :
    competitors.foldl (fun current value => (commit current key value).1) store = store := by
  induction competitors with
  | nil => rfl
  | cons next rest ih => simpa [commit, present] using ih

theorem other_keys_unchanged (store : Store Key Value) (key other : Key) (value : Value)
    (distinct : other ≠ key) :
    (commit store key value).1 other = store other ∧
      (remove store key).1 other = store other := by
  simp only [commit, remove]
  split <;> simp [set, distinct]

-- Each successful plugin removal transfers one value to the teardown caller.
theorem remove_once (store : Store Key Value) (key : Key) (value replacement : Value)
    (present : store key = some value) :
    let removed := remove store key
    let repeated := remove removed.1 key
    let registered := commit repeated.1 key replacement
    removed.2 = some value ∧ repeated.2 = none ∧
      (removed.2.toList ++ repeated.2.toList) = [value] ∧
      registered.2 = true ∧ registered.1 key = some replacement := by
  simp [remove, commit, set, present]

-- A preflight result alone does not guard the later write.
def commitAfterPreflight (store : Store Key Value) (key : Key) (value : Value)
    (allowed : Bool) : Store Key Value × Bool :=
  if allowed then (set store key (some value), true) else (store, false)

theorem preflights_allow_two_registrations (store : Store Key Value) (key : Key)
    (first next : Value) (empty : store key = none) :
    let preflight := (store key).isNone
    let one := commitAfterPreflight store key first preflight
    let two := commitAfterPreflight one.1 key next preflight
    one.2 = true ∧ two.2 = true ∧ two.1 key = some next := by
  simp [commitAfterPreflight, set, empty]

-- One outcome per request, in input order. The Rust result groups these outcomes by status.
def deleteBatch (store : Store Key Value) : List Key → Store Key Value × List (Key × Bool)
  | [] => (store, [])
  | id :: ids =>
    let removed := remove store id
    let (remaining, outcomes) := deleteBatch removed.1 ids
    (remaining, (id, removed.2.isSome) :: outcomes)

theorem delete_batch_lookup (store : Store Key Value) (ids : List Key) (query : Key) :
    (deleteBatch store ids).1 query = if query ∈ ids then none else store query := by
  induction ids generalizing store with
  | nil => simp [deleteBatch]
  | cons id ids ih =>
    simp only [deleteBatch, remove, ih, List.mem_cons]
    by_cases h : query = id <;> simp [h, set]

private theorem delete_batch_outcomes_after (store : Store Key Value) (prefixIds rest : List Key) :
    (deleteBatch store (prefixIds ++ rest)).2.drop prefixIds.length =
      (deleteBatch (deleteBatch store prefixIds).1 rest).2 := by
  induction prefixIds generalizing store with
  | nil => rfl
  | cons id ids ih => simpa [deleteBatch] using ih (remove store id).1

theorem delete_batch_request_flag (store : Store Key Value) (prefixIds : List Key)
    (id : Key) (rest : List Key) :
    ((deleteBatch store (prefixIds ++ id :: rest)).2.drop prefixIds.length).head? =
      some (id, if id ∈ prefixIds then false else (store id).isSome) := by
  rw [delete_batch_outcomes_after]
  simp only [deleteBatch, List.head?_cons, remove, delete_batch_lookup]
  split <;> rfl

theorem duplicate_delete_reports_both (store : Store Key Value) (key : Key) (value : Value)
    (present : store key = some value) :
    (deleteBatch store [key, key]).2 = [(key, true), (key, false)] := by
  simp [deleteBatch, remove, set, present]

end Nexus.Registry
