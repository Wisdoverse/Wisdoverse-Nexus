import Std

namespace Nexus.Workflow

inductive Status where
  | created | assigned | inProgress | blocked | completed | cancelled
  deriving DecidableEq, BEq

inductive Notification where
  | assignment | blocked | completed | cancelled
  deriving DecidableEq, BEq

def allowed : Status → Status → Bool
  | .created, .assigned | .created, .cancelled
  | .assigned, .inProgress | .assigned, .cancelled
  | .inProgress, .completed | .inProgress, .blocked | .inProgress, .cancelled
  | .blocked, .inProgress | .blocked, .cancelled => true
  | _, _ => false

def notification : Status → List Notification
  | .assigned => [.assignment]
  | .blocked => [.blocked]
  | .completed => [.completed]
  | .cancelled => [.cancelled]
  | .created | .inProgress => []

inductive Command where
  | assign | start | complete | block (blank : Bool) | cancel

def Command.target : Command → Status
  | .assign => .assigned
  | .start => .inProgress
  | .complete => .completed
  | .block _ => .blocked
  | .cancel => .cancelled

inductive Rejection where
  | invalidTransition | invalidBlockReason
  deriving DecidableEq, BEq

-- The block command takes the result of Rust's whitespace check.
def apply (source : Status) (command : Command) :
    Except Rejection (Status × List Notification) :=
  match command with
  | .block true => .error .invalidBlockReason
  | _ =>
    if allowed source command.target then .ok (command.target, notification command.target)
    else .error .invalidTransition

theorem completes_only_from_in_progress (source : Status) :
    allowed source .completed = true ↔ source = .inProgress := by
  cases source <;> decide

theorem no_transition_to_created (source : Status) : allowed source .created = false := by
  cases source <;> rfl

theorem rejects_same_status (source : Status) : allowed source source = false := by
  cases source <;> rfl

def Status.terminal : Status → Bool
  | .completed | .cancelled => true
  | _ => false

def Notification.terminal : Notification → Bool
  | .completed | .cancelled => true
  | _ => false

def step (source : Status) (command : Command) : Status × List Notification :=
  match apply source command with
  | .error _ => (source, [])
  | .ok result => result

theorem blank_block_preserves_status (source : Status) :
    apply source (.block true) = .error .invalidBlockReason ∧
      step source (.block true) = (source, []) :=
  ⟨rfl, rfl⟩

def run (source : Status) : List Command → Status × List Notification
  | [] => (source, [])
  | command :: rest =>
    let next := step source command
    let later := run next.1 rest
    (later.1, next.2 ++ later.2)

private theorem terminal_step (source : Status) (command : Command)
    : source.terminal = true → step source command = (source, []) := by
  cases command with
  | block blank => cases blank <;> cases source <;> decide
  | _ => cases source <;> decide

theorem terminal_stays (source : Status) (commands : List Command)
    (terminal : source.terminal = true) : run source commands = (source, []) := by
  induction commands with
  | nil => rfl
  | cons command rest ih => simp [run, terminal_step source command terminal, ih]

private theorem step_terminal_events (source : Status) (command : Command) :
    ((step source command).2.filter Notification.terminal).length ≤ 1 ∧
      (((step source command).2.filter Notification.terminal).length ≠ 0 →
        (step source command).1.terminal = true) := by
  cases command with
  | block blank => cases blank <;> cases source <;> decide
  | _ => cases source <;> decide

theorem at_most_one_terminal_notification (source : Status) (commands : List Command) :
    ((run source commands).2.filter Notification.terminal).length ≤ 1 := by
  induction commands generalizing source with
  | nil => exact Nat.zero_le 1
  | cons command rest ih =>
    have stepFacts := step_terminal_events source command
    by_cases empty : ((step source command).2.filter Notification.terminal).length = 0
    · simpa [run, List.filter_append, empty] using ih (step source command).1
    · have terminal := terminal_stays (step source command).1 rest (stepFacts.2 empty)
      simpa [run, terminal] using stepFacts.1

-- The flags record successful assignment and start commands in this run.
def history (source : Status) (assigned started : Bool) :
    List Command → Status × Bool × Bool
  | [] => (source, assigned, started)
  | command :: rest =>
    match apply source command with
    | .error _ => history source assigned started rest
    | .ok (to, _) =>
      history to (assigned || to == .assigned) (started || to == .inProgress) rest

private def validHistory (status : Status) (assigned started : Bool) : Prop :=
  match status with
  | .assigned => assigned = true
  | .inProgress | .blocked | .completed => assigned = true ∧ started = true
  | .created | .cancelled => True

private theorem history_step (source : Status) (assigned started : Bool) (command : Command) :
    validHistory source assigned started →
      (match apply source command with
      | .error _ => validHistory source assigned started
      | .ok (to, _) =>
        validHistory to (assigned || to == .assigned) (started || to == .inProgress)) := by
  cases command with
  | block blank =>
    cases blank <;> cases source <;> cases assigned <;> cases started <;>
      simp [apply, Command.target, allowed, validHistory] <;> decide
  | _ =>
    cases source <;> cases assigned <;> cases started <;>
      simp [apply, Command.target, allowed, validHistory] <;> decide

private theorem history_valid (source : Status) (assigned started : Bool)
    (commands : List Command) (valid : validHistory source assigned started) :
    let result := history source assigned started commands
    validHistory result.1 result.2.1 result.2.2 := by
  induction commands generalizing source assigned started with
  | nil => exact valid
  | cons command rest ih =>
    have next := history_step source assigned started command valid
    cases result : apply source command with
    | error err =>
      simp only [history, result]
      exact ih _ _ _ valid
    | ok accepted =>
      rcases accepted with ⟨to, emitted⟩
      simp only [history, result]
      simp only [result] at next
      exact ih _ _ _ next

private theorem history_status (source : Status) (assigned started : Bool) (commands : List Command) :
    (history source assigned started commands).1 = (run source commands).1 := by
  induction commands generalizing source assigned started with
  | nil => rfl
  | cons command rest ih =>
    cases result : apply source command with
    | error err => simp [history, run, step, result, ih]
    | ok accepted =>
      rcases accepted with ⟨to, emitted⟩
      simp [history, run, step, result, ih]

theorem completion_from_created_requires_assignment_and_start (commands : List Command)
    (completed : (run .created commands).1 = .completed) :
    (history .created false false commands).2 = (true, true) := by
  have valid := history_valid .created false false commands trivial
  have status := history_status .created false false commands
  rw [completed] at status
  change validHistory (history .created false false commands).1
    (history .created false false commands).2.1 (history .created false false commands).2.2 at valid
  rw [status] at valid
  exact Prod.ext valid.1 valid.2

-- Cancellation can occur before assignment or start.
example : run .created [.cancel] = (.cancelled, [.cancelled]) := rfl

-- A trace that begins in progress can complete without an assignment or start.
example : history .inProgress false false [.complete] = (.completed, false, false) := rfl

-- Blocking can emit another notification after a task resumes.
example : run .inProgress [.block false, .start, .block false] =
    (.blocked, [.blocked, .blocked]) := rfl

end Nexus.Workflow
