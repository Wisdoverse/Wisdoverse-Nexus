import Clients

open Nexus.Clients

private def histories : Nat → List String
  | 0 => [""]
  | n + 1 => "" :: (histories n).flatMap fun s => ["a" ++ s, "β" ++ s]

-- The original position distinguishes different messages with the same ID.
def main : IO Unit := do
  let inputs := histories 4
  for saved in inputs do
    for current in inputs do
      let rows := indexedMerge Prod.fst saved.toList.zipIdx (current.toList.zipIdx saved.length)
      IO.println s!"{saved}\t{current}\t{rows.map Prod.snd}"
