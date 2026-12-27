import Std

namespace Nexus.Meeting

inductive Track where
  | audio | video | screenShare
  deriving DecidableEq

def Track.index : Track → Fin 3
  | .audio => 0
  | .video => 1
  | .screenShare => 2

theorem track_index_injective (a b : Track) : a.index = b.index ↔ a = b := by
  cases a <;> cases b <;> decide

-- Model map lookups with total functions and use decidable equality for participant IDs.
variable {Id Payload : Type} [DecidableEq Id]

def put {Key Value : Type} [DecidableEq Key]
    (map : Key → Value) (key : Key) (value : Value) : Key → Value :=
  fun query => if query = key then value else map query

structure Media (Payload : Type) where
  payload : Fin 3 → Option Payload
  subscribed : Fin 3 → Bool

def Media.empty : Media Payload := ⟨fun _ => none, fun _ => false⟩

structure Grouped (Id Payload : Type) where
  member : Id → Bool
  media : Id → Option (Media Payload)

structure Flat (Id Payload : Type) where
  member : Id → Bool
  payload : Id × Track → Option Payload
  subscribed : Id → Track → Bool

inductive Edit (Id Payload : Type) where
  | publish (id : Id) (track : Track) (payload : Payload)
  | subscribe (id : Id) (track : Track)
  | leave (id : Id)

def Grouped.lookup (room : Grouped Id Payload) (id : Id) : Media Payload :=
  (room.media id).getD Media.empty

def Grouped.step (room : Grouped Id Payload) : Edit Id Payload → Grouped Id Payload
  | .publish id track payload =>
    if room.member id then
      let media := room.lookup id
      let edited := { media with payload := put media.payload track.index (some payload) }
      { room with media := put room.media id (some edited) }
    else room
  | .subscribe id track =>
    if room.member id then
      let media := room.lookup id
      let edited := { media with subscribed := put media.subscribed track.index true }
      { room with media := put room.media id (some edited) }
    else room
  | .leave id => ⟨put room.member id false, put room.media id none⟩

def Flat.step (room : Flat Id Payload) : Edit Id Payload → Flat Id Payload
  | .publish id track payload =>
    if room.member id then { room with payload := put room.payload (id, track) (some payload) }
    else room
  | .subscribe id track =>
    if room.member id then
      { room with subscribed := put room.subscribed id (put (room.subscribed id) track true) }
    else room
  | .leave id => ⟨put room.member id false,
      fun key => if key.1 = id then none else room.payload key,
      put room.subscribed id (fun _ => false)⟩

def Equivalent (g : Grouped Id Payload) (f : Flat Id Payload) : Prop :=
  g.member = f.member ∧ ∀ id track,
    ((g.lookup id).payload track.index, (g.lookup id).subscribed track.index) =
    (f.payload (id, track), f.subscribed id track)

omit [DecidableEq Id] in
theorem empty_equivalent (members : Id → Bool) :
    Equivalent (Payload := Payload) ⟨members, fun _ => none⟩
      ⟨members, fun _ => none, fun _ _ => false⟩ :=
  ⟨rfl, fun _ _ => rfl⟩

theorem step_equivalent {g : Grouped Id Payload} {f : Flat Id Payload}
    (h : Equivalent g f) (edit : Edit Id Payload) :
    Equivalent (g.step edit) (f.step edit) := by
  rcases h with ⟨members, observed⟩
  cases edit with
  | publish id track payload =>
    simp only [Grouped.step, Flat.step, ← members]
    split
    · refine ⟨rfl, fun query slot => ?_⟩
      have hp := congrArg Prod.fst (observed query slot)
      have hs := congrArg Prod.snd (observed query slot)
      simp only [Grouped.lookup] at hp hs
      by_cases sameId : query = id
      · subst query
        simp [Grouped.lookup, put, track_index_injective, hp, hs]
      · simp [Grouped.lookup, put, sameId, Prod.mk.injEq, hp, hs]
    · exact ⟨members, observed⟩
  | subscribe id track =>
    simp only [Grouped.step, Flat.step, ← members]
    split
    · refine ⟨rfl, fun query slot => ?_⟩
      have hp := congrArg Prod.fst (observed query slot)
      have hs := congrArg Prod.snd (observed query slot)
      simp only [Grouped.lookup] at hp hs
      by_cases sameId : query = id
      · subst query
        simp [Grouped.lookup, put, track_index_injective, hp, hs]
      · simp [Grouped.lookup, put, sameId, hp, hs]
    · exact ⟨members, observed⟩
  | leave id =>
    refine ⟨congrArg (fun member => put member id false) members, fun query slot => ?_⟩
    by_cases sameId : query = id
    · simp [Grouped.step, Flat.step, Grouped.lookup, put, sameId, Media.empty]
    · simpa [Grouped.step, Flat.step, Grouped.lookup, put, sameId] using observed query slot

theorem edits_equivalent {g : Grouped Id Payload} {f : Flat Id Payload}
    (h : Equivalent g f) (edits : List (Edit Id Payload)) :
    Equivalent (edits.foldl Grouped.step g) (edits.foldl Flat.step f) := by
  induction edits generalizing g f with
  | nil => exact h
  | cons edit edits ih => exact ih (step_equivalent h edit)

theorem media_edit_preserves_other_keys (g : Grouped Id Payload)
    {id query : Id} {track slot : Track} (payload : Payload)
    (different : (query, slot) ≠ (id, track)) :
    let observe := fun room : Grouped Id Payload =>
      ((room.lookup query).payload slot.index, (room.lookup query).subscribed slot.index)
    observe (g.step (.publish id track payload)) = observe g ∧
    observe (g.step (.subscribe id track)) = observe g := by
  by_cases admitted : g.member id = true
  · by_cases sameId : query = id
    · subst query
      have otherTrack : slot ≠ track := fun h => different (congrArg (Prod.mk id) h)
      simp [Grouped.step, Grouped.lookup, admitted, put, track_index_injective, otherTrack]
    · simp [Grouped.step, Grouped.lookup, admitted, put, sameId]
  · simp [Grouped.step, admitted]

-- This covers peers with subscriptions and no published payloads.
theorem leave_preserves_peer (g : Grouped Id Payload) {leaving peer : Id}
    (different : peer ≠ leaving) :
    (g.step (.leave leaving)).media peer = g.media peer ∧
    (g.step (.leave leaving)).member peer = g.member peer := by
  simp [Grouped.step, put, different]

end Nexus.Meeting
