#!/usr/bin/env bash
# Build each proof from source. Check transitive theorem dependencies in the fresh modules.
set -euo pipefail
cd "$(dirname -- "$0")/../tests/lean"
out=$(mktemp -d)
trap 'rm -rf -- "$out"' EXIT
export LEAN_PATH="$out"
proofs=(*.lean)
for file in "${proofs[@]}"; do
  lean -j 1 -DwarningAsError=true -o "$out/${file%.lean}.olean" "$file"
done
{
  echo 'import Lean'
  for file in "${proofs[@]}"; do printf 'import %s\n' "${file%.lean}"; done
  cat <<'LEAN'
open Lean

run_meta do
  let env ← getEnv
  for dep in env.header.imports do
    if dep.module == `Init || dep.module == `Lean then continue
    let some idx := env.getModuleIdx? dep.module | throwError "missing {dep.module}"
    let mut count : Nat := 0
    for info in env.header.moduleData[idx]!.constants do
      if !info.isTheorem then continue
      for ax in ← collectAxioms info.name do
        unless #[`propext, `Quot.sound, `Classical.choice].contains ax do
          throwError "{info.name} depends on {ax}"
      count := count + 1
    if count == 0 then throwError "no theorems in {dep.module}"
    logInfo m!"{dep.module} checked {count} theorem declarations"
LEAN
} | lean -j 1 -DwarningAsError=true --stdin
lean -j 1 -DwarningAsError=true --run run/History.lean | node run/history.mjs
lean -j 1 -DwarningAsError=true --run run/Search.lean | node run/search.mjs
