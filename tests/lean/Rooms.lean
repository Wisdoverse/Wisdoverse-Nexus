import Std

namespace Nexus.Rooms

-- The write lock gives one atomic transition for this projection onto a room,
-- an invitation, a message and a retry key for that message.
structure Lifecycle where
  room : Bool
  invite : Bool
  message : Bool
  retry : Bool

def Lifecycle.valid (s : Lifecycle) : Prop :=
  ((s.invite = true ∨ s.message = true) → s.room = true) ∧
  (s.retry = true → s.message = true)

def emptyRoom : Lifecycle := ⟨false, false, false, false⟩

inductive RoomAction where
  | cancel
  | create
  | invite
  | append (keyed : Bool)
  | retain (removeInvite removeKey : Bool)
  | delete
  | eraseOwner

def RoomAction.apply (action : RoomAction) (s : Lifecycle) : Lifecycle :=
  match action with
  | .cancel => s
  | .create => { s with room := true }
  | .invite => if s.room then { s with invite := true } else s
  -- Append projects onto the message written by this action.
  | .append keyed => if s.room then { s with message := true, retry := keyed } else s
  | .retain i k => { s with invite := s.invite && !i, retry := s.retry && !k }
  | .delete | .eraseOwner => emptyRoom

theorem emptyRoomValid : emptyRoom.valid := by
  simp [emptyRoom, Lifecycle.valid]

theorem roomActionPreservesValid (s : Lifecycle) (action : RoomAction)
    (valid : s.valid) : (action.apply s).valid := by
  rcases s with ⟨r, i, m, k⟩
  cases action <;> cases r <;> cases i <;> cases m <;> cases k <;>
    simp_all [RoomAction.apply, Lifecycle.valid, emptyRoom]

theorem roomTraceValid (actions : List RoomAction) :
    (actions.foldl (fun s a => a.apply s) emptyRoom).valid := by
  suffices ∀ s : Lifecycle, s.valid → (actions.foldl (fun s a => a.apply s) s).valid by
    exact this emptyRoom emptyRoomValid
  induction actions with
  | nil => exact fun _ valid => valid
  | cons a _ ih => exact fun s valid => ih (a.apply s) (roomActionPreservesValid s a valid)

theorem metadataOnlyDeletionCounterexample :
    let before : Lifecycle := ⟨true, false, true, true⟩
    before.valid ∧ ¬ ({ before with room := false } : Lifecycle).valid := by
  simp [Lifecycle.valid]

-- RetryLedger appends new keys under the write lock using a monotonic clock.
-- Replay leaves timestamps in place. A fixed TTL applies to every acceptance.
def expired (now ttl accepted : Nat) : Bool := decide (ttl ≤ now - accepted)

theorem expiryMonotone (now ttl first second : Nat) (ordered : first ≤ second)
    (laterExpired : expired now ttl second = true) : expired now ttl first = true := by
  simp only [expired, decide_eq_true_eq] at *
  omega

theorem expiredPrefixEqualsFilter (times : List Nat) (now ttl : Nat)
    (ordered : times.Pairwise (· ≤ ·)) :
    times.dropWhile (expired now ttl) = times.filter (fun t => !expired now ttl t) := by
  induction times with
  | nil => rfl
  | cons first rest ih =>
    obtain ⟨firstLe, restOrdered⟩ := List.pairwise_cons.mp ordered
    cases headExpired : expired now ttl first with
    | true => simpa [List.dropWhile, headExpired] using ih restOrdered
    | false =>
      have live : ∀ t ∈ rest, (!expired now ttl t) = true := by
        intro t member
        cases laterExpired : expired now ttl t with
        | false => rfl
        | true =>
          have := expiryMonotone now ttl first t (firstLe t member) laterExpired
          simp [headExpired] at this
      simp [List.dropWhile, headExpired, List.filter_eq_self.mpr live]

inductive RetryReachable : List Nat → Prop where
  | empty : RetryReachable []
  | append {times : List Nat} (accepted : Nat) : RetryReachable times →
      (∀ t ∈ times, t ≤ accepted) → RetryReachable (times ++ [accepted])
  -- Key removal can retain only one of two entries accepted at the same time.
  | retain {times kept : List Nat} : RetryReachable times →
      kept.Sublist times → RetryReachable kept

theorem retryTraceOrdered {times : List Nat} (reachable : RetryReachable times) :
    times.Pairwise (· ≤ ·) := by
  induction reachable with
  | empty => exact List.Pairwise.nil
  | append accepted _ ordered ih =>
    exact List.pairwise_append.mpr ⟨ih, by simp, by simpa using ordered⟩
  | retain _ sub ih => exact ih.sublist sub

theorem reachableExpiryEqualsFilter {times : List Nat} (now ttl : Nat)
    (reachable : RetryReachable times) :
    times.dropWhile (expired now ttl) = times.filter (fun t => !expired now ttl t) :=
  expiredPrefixEqualsFilter times now ttl (retryTraceOrdered reachable)

theorem renewalInPlaceCounterexample :
    expired 3601 3600 0 = true ∧ expired 3601 3600 1 = true ∧
    expired 3601 3600 2 = false ∧
    [2, 1].dropWhile (expired 3601 3600) = [2, 1] ∧
    [2, 1].filter (fun t => !expired 3601 3600 t) = [2] := by
  decide

-- RoomHistory models a vector by its length and a total position function.
-- Its index keeps the first position for each ID. Mutable fields are one payload.
structure Message (Id Payload : Type) where
  id : Id
  payload : Payload

def firstMatch {Id Payload : Type} (rows : Nat → Message Id Payload)
    (length : Nat) (key : Id) (position : Option Nat) : Prop :=
  match position with
  | none => ∀ i, i < length → (rows i).id ≠ key
  | some p => p < length ∧ (rows p).id = key ∧ ∀ i, i < p → (rows i).id ≠ key

def writeAt {α : Type} (rows : Nat → α) (position : Nat) (value : α) : Nat → α :=
  fun i => if i = position then value else rows i

def extendIndex {Id : Type} [DecidableEq Id] (index : Id → Option Nat)
    (addedId : Id) (length : Nat) : Id → Option Nat :=
  fun key => if key = addedId ∧ index key = none then some length else index key

theorem emptyIndexFirstMatch {Id Payload : Type} (rows : Nat → Message Id Payload)
    (key : Id) : firstMatch rows 0 key none := by
  simp [firstMatch]

theorem appendPreservesFirstMatch {Id Payload : Type} [DecidableEq Id]
    (rows : Nat → Message Id Payload) (length : Nat) (index : Id → Option Nat)
    (added : Message Id Payload) (key : Id) (valid : firstMatch rows length key (index key)) :
    firstMatch (writeAt rows length added) (length + 1) key
      (extendIndex index added.id length key) := by
  have oldRow (i : Nat) (earlier : i < length) : writeAt rows length added i = rows i := by
    simp [writeAt, Nat.ne_of_lt earlier]
  cases found : index key with
  | none =>
    rw [found] at valid
    simp only [extendIndex, found, and_true]
    by_cases same : key = added.id
    · rw [ite_eq_left same]
      refine ⟨by omega, by simp [writeAt, same], ?_⟩
      intro i earlier
      rw [oldRow i earlier]
      exact valid i earlier
    · simp only [same, ite_false, firstMatch]
      intro i inBounds
      by_cases last : i = length
      · simpa [writeAt, last] using Ne.symm same
      · have earlier : i < length := by omega
        rw [oldRow i earlier]
        exact valid i earlier
  | some p =>
    rw [found] at valid
    obtain ⟨pos, id, first⟩ := valid
    simp only [extendIndex, found, Option.some_ne_none, and_false, ite_false, firstMatch]
    refine ⟨by omega, ?_, ?_⟩
    · rwa [oldRow p pos]
    · intro i earlier
      rw [oldRow i (by omega)]
      exact first i earlier

theorem erasurePreservesFirstMatch {Id Payload : Type}
    (rows : Nat → Message Id Payload) (length erased : Nat)
    (replacement : Payload) (key : Id) (position : Option Nat)
    (valid : firstMatch rows length key position) :
    firstMatch (writeAt rows erased ⟨(rows erased).id, replacement⟩) length key position := by
  have sameId (i : Nat) :
      (writeAt rows erased ⟨(rows erased).id, replacement⟩ i).id = (rows i).id := by
    by_cases h : i = erased
    · simp [writeAt, h]
    · simp [writeAt, h]
  cases position <;> simpa only [firstMatch, sameId] using valid

theorem duplicateOverwriteCounterexample (base : Nat → Message Nat Nat) :
    let rows := writeAt (writeAt base 0 ⟨7, 11⟩) 1 ⟨7, 22⟩
    let overwritten := writeAt (writeAt (fun _ => none) 7 (some 0)) 7 (some 1)
    firstMatch rows 2 7 (some 0) ∧ overwritten 7 = some 1 ∧
    ¬ firstMatch rows 2 7 (overwritten 7) ∧ (rows 0).payload = 11 ∧ (rows 1).payload = 22 := by
  dsimp [firstMatch, writeAt]
  refine ⟨⟨by decide, rfl, by omega⟩, rfl, ?_, rfl, rfl⟩
  intro candidate
  exact candidate.2.2 0 (by decide) rfl

-- The invitation count and visible rooms must come from the same snapshot.
theorem pageBeforeInvitationCounts {Room : Type} (rows : List Room)
    (visible : Room → Bool) (count : Room → Nat) (offset limit : Nat) :
    let rooms := rows.filter visible
    let attach := fun room => (room, count room)
    let counted := rooms.map attach
    (counted.length, (counted.drop offset).take limit) =
      (rooms.length, ((rooms.drop offset).take limit).map attach) := by
  simp only [List.length_map, List.map_take, List.map_drop]

theorem pageBeforeVisibilityCounterexample :
    let rows := ["hidden", "visible"]
    let visible := fun room => room == "visible"
    (rows.filter visible).take 1 = ["visible"] ∧
    (rows.take 1).filter visible = [] := by
  decide

end Nexus.Rooms
