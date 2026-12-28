import Clients

open Nexus.Clients

private def traces (remaining latest : Nat) (pending : List Nat) (state : Nat) :
    List (List (Nat × Nat)) :=
  match remaining with
  | 0 => [[]]
  | remaining + 1 =>
    let submissions :=
      if latest < 3 then
        let id := latest + 1
        (traces remaining id (id :: pending) 0).map ((0, 0) :: ·)
      else []
    let completions := pending.flatMap fun id =>
      [2 * id, 2 * id + 1].flatMap fun event =>
        let next := complete latest state (id, event)
        (traces remaining latest (pending.erase id) next).map ((event, next) :: ·)
    submissions ++ completions

def main : IO Unit := do
  for trace in traces 6 0 [] 0 do
    IO.println s!"{trace.map Prod.fst}\t{trace.map Prod.snd}"
