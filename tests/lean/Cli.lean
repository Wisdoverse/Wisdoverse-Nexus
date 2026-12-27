import Std

namespace Nexus.Cli

abbrev RoomId := String

inductive WriteError where
  | encode | socket | timeout
  deriving DecidableEq

inductive ReadError where
  | socket | authentication | syncRequired | rateLimited | closed | timeout
  deriving DecidableEq

inductive RequestError where
  | write (error : WriteError)
  | read (error : ReadError)
  deriving DecidableEq

inductive Frame where
  | joined (room : RoomId)
  | serverError
  | failed (error : ReadError)
  | unrelated

inductive State where
  | ready (room : Option RoomId)
  | joining (requested : RoomId)
  | exited (error : RequestError)
  deriving DecidableEq

-- A parsed /join clears the selected room before checking for an argument.
-- Encoding failure, socket write failure, and timeout can terminate the request before the read loop.
def startJoin (requested : Option RoomId) (writeError : Option WriteError) : State :=
  match requested, writeError with
  | none, _ => .ready none
  | some _, some error => .exited (.write error)
  | some room, none => .joining room

-- This is the join branch of ws_request after ws_event classifies a frame.
-- Unrelated frames include other response types, broadcasts, and invalid JSON.
-- Failures include socket errors, close/EOF, authentication errors, SYNC_REQUIRED,
-- RATE_LIMITED, and expiration of the ten-second request deadline.
def joinFrame (requested : RoomId) : Frame → State
  | .joined room => if room = requested then .ready (some room) else .joining requested
  | .serverError => .ready none
  | .failed error => .exited (.read error)
  | .unrelated => .joining requested

-- Stop at the first response or fatal error. An empty trace can still be pending.
def readJoin (requested : RoomId) : List Frame → State
  | [] => .joining requested
  | frame :: tail =>
    match joinFrame requested frame with
    | .joining _ => readJoin requested tail
    | result => result

-- This is the destination used to construct SendMessage for ordinary input.
def dispatch : State → Option RoomId
  | .ready room => room
  | _ => none

-- The state before each /join can retain any previously selected room.
def afterJoin (previous : State) (requested : Option RoomId)
    (writeError : Option WriteError) (frames : List Frame) : State :=
  match previous with
  | .ready _ =>
    match startJoin requested writeError with
    | .joining room => readJoin room frames
    | result => result
  | _ => previous

theorem read_unrelated_prefix (requested : RoomId) (prefixFrames suffix : List Frame)
    (skip : ∀ frame ∈ prefixFrames, joinFrame requested frame = .joining requested) :
    readJoin requested (prefixFrames ++ suffix) = readJoin requested suffix := by
  induction prefixFrames with
  | nil => rfl
  | cons frame tail ih =>
    have headSkip := skip frame (by simp)
    have tailSkip : ∀ f ∈ tail, joinFrame requested f = .joining requested :=
      fun f hf => skip f (by simp [hf])
    simpa [readJoin, headSkip] using ih tailSkip

theorem dispatch_requires_matching_join (requested room : RoomId) (frames : List Frame)
    (sent : dispatch (readJoin requested frames) = some room) :
    room = requested ∧ Frame.joined room ∈ frames := by
  induction frames with
  | nil => simp [readJoin, dispatch] at sent
  | cons frame tail ih =>
    cases frame with
    | joined response =>
      by_cases sameRoom : response = requested
      · have destination : response = room := by
          simpa [readJoin, joinFrame, sameRoom, dispatch] using sent
        subst room
        exact ⟨sameRoom, by simp⟩
      · have found := ih (by simpa [readJoin, joinFrame, sameRoom] using sent)
        exact ⟨found.1, List.mem_cons_of_mem _ found.2⟩
    | serverError => simp [readJoin, joinFrame, dispatch] at sent
    | failed error => simp [readJoin, joinFrame, dispatch] at sent
    | unrelated =>
      have found := ih (by simpa [readJoin, joinFrame] using sent)
      exact ⟨found.1, List.mem_cons_of_mem _ found.2⟩

theorem join_after_unrelated_frames (previous : Option RoomId) (requested : RoomId)
    (frames suffix : List Frame)
    (skip : ∀ frame ∈ frames, joinFrame requested frame = .joining requested) :
    dispatch (afterJoin (.ready previous) (some requested) none
      (frames ++ .joined requested :: suffix)) = some requested := by
  simp [afterJoin, startJoin, read_unrelated_prefix requested frames _ skip,
    readJoin, joinFrame, dispatch]

theorem incomplete_join_clears_previous (previous : Option RoomId) (requested : RoomId)
    (frames : List Frame)
    (skip : ∀ frame ∈ frames, joinFrame requested frame = .joining requested) :
    afterJoin (.ready previous) (some requested) none frames = .joining requested := by
  simpa [afterJoin, startJoin, readJoin] using
    read_unrelated_prefix requested frames [] skip

theorem rejected_join_clears_previous (previous : Option RoomId) (requested : RoomId)
    (frames suffix : List Frame)
    (skip : ∀ frame ∈ frames, joinFrame requested frame = .joining requested) :
    afterJoin (.ready previous) (some requested) none
      (frames ++ .serverError :: suffix) = .ready none := by
  simp [afterJoin, startJoin, read_unrelated_prefix requested frames _ skip,
    readJoin, joinFrame]

theorem join_failure_exits (previous : Option RoomId) (requested : RoomId)
    (frames suffix : List Frame) (error : ReadError)
    (skip : ∀ frame ∈ frames, joinFrame requested frame = .joining requested) :
    afterJoin (.ready previous) (some requested) none
      (frames ++ .failed error :: suffix) = .exited (.read error) := by
  simp [afterJoin, startJoin, read_unrelated_prefix requested frames _ skip,
    readJoin, joinFrame]

theorem missing_room_clears_previous (previous : Option RoomId) :
    afterJoin (.ready previous) none none [] = .ready none := rfl

theorem join_write_failure_exits (previous : Option RoomId) (requested : RoomId)
    (error : WriteError) (frames : List Frame) :
    afterJoin (.ready previous) (some requested) (some error) frames = .exited (.write error) := rfl

theorem switch_never_dispatches_to_stale_room (previous requested : RoomId)
    (frames : List Frame) (writeError : Option WriteError) (different : previous ≠ requested) :
    dispatch (afterJoin (.ready (some previous)) (some requested) writeError frames) ≠
      some previous := by
  cases writeError with
  | none =>
    intro sent
    exact different (dispatch_requires_matching_join requested previous frames sent).1
  | some error => simp [afterJoin, startJoin, dispatch]

-- The old /join assigned the input directly to current_room.
-- A subsequent line could target that room before any join acknowledgement.
theorem optimistic_join_counterexample :
    dispatch (.ready (some "room-new")) = some "room-new" ∧
      dispatch (afterJoin (.ready (some "room-old")) (some "room-new") none
        [.joined "room-old", .unrelated]) = none := by
  decide

end Nexus.Cli
