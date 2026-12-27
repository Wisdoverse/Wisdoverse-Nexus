import Std

namespace Nexus.Time

def secondNanos : Int := 1000000000
def maxI64 : Int := 9223372036854775807
def minI64 : Int := -9223372036854775808
def maxWireNanos : Int := maxI64 * 1000000

def durationEncode (nanos : Int) : Int × Int :=
  (nanos / secondNanos, nanos % secondNanos)

def durationTotal (seconds remainder : Int) : Int :=
  seconds * secondNanos + remainder

-- With a validated remainder, Duration::new only adjusts the signs.
def durationNormalize (seconds remainder : Int) : Int × Int :=
  if seconds < 0 ∧ 0 < remainder then (seconds + 1, remainder - secondNanos)
  else (seconds, remainder)

theorem duration_normalize_safe (seconds remainder : Int)
    (hs : minI64 ≤ seconds ∧ seconds ≤ maxI64)
    (hr : 0 ≤ remainder ∧ remainder < secondNanos) :
    let normalized := durationNormalize seconds remainder
    minI64 ≤ normalized.1 ∧ normalized.1 ≤ maxI64 ∧
      -secondNanos < normalized.2 ∧ normalized.2 < secondNanos ∧
      durationTotal normalized.1 normalized.2 = durationTotal seconds remainder := by
  dsimp only
  unfold durationNormalize
  split
  · simp only [durationTotal, minI64, maxI64, secondNanos] at *
    omega
  · exact ⟨hs.1, hs.2, by unfold secondNanos at *; omega, hr.2, rfl⟩

theorem duration_encode_safe (nanos : Int)
    (h : -maxWireNanos ≤ nanos ∧ nanos ≤ maxWireNanos) :
    let wire := durationEncode nanos
    minI64 ≤ wire.1 ∧ wire.1 ≤ maxI64 ∧
      0 ≤ wire.2 ∧ wire.2 < secondNanos := by
  simp only [durationEncode, maxWireNanos, minI64, maxI64, secondNanos] at *
  omega

theorem duration_decode_arithmetic_safe (seconds remainder : Int)
    (hs : minI64 ≤ seconds ∧ seconds ≤ maxI64)
    (hr : 0 ≤ remainder ∧ remainder ≤ 4294967295) :
    -(2 ^ 127) ≤ seconds * secondNanos ∧ seconds * secondNanos < 2 ^ 127 ∧
      -(2 ^ 127) ≤ durationTotal seconds remainder ∧
      durationTotal seconds remainder < 2 ^ 127 := by
  simp only [durationTotal, minI64, maxI64, secondNanos] at *
  omega

theorem duration_value_roundtrip (nanos : Int)
    (h : -maxWireNanos ≤ nanos ∧ nanos ≤ maxWireNanos) :
    let wire := durationEncode nanos
    let normalized := durationNormalize wire.1 wire.2
    durationTotal normalized.1 normalized.2 = nanos := by
  obtain ⟨hl, hu, hr, hR⟩ := duration_encode_safe nanos h
  dsimp only
  rw [(duration_normalize_safe _ _ ⟨hl, hu⟩ ⟨hr, hR⟩).2.2.2.2]
  simp only [durationTotal, durationEncode, secondNanos]
  omega

theorem duration_wire_roundtrip (seconds remainder : Int)
    (hs : minI64 ≤ seconds ∧ seconds ≤ maxI64)
    (hr : 0 ≤ remainder ∧ remainder < secondNanos) :
    let normalized := durationNormalize seconds remainder
    durationEncode (durationTotal normalized.1 normalized.2) = (seconds, remainder) := by
  dsimp only
  rw [(duration_normalize_safe _ _ hs hr).2.2.2.2]
  simp only [durationTotal, durationEncode, secondNanos] at *
  congr 1 <;> omega

def clockEncode (hour minute second fraction : Int) : Int × Int :=
  (hour * 3600 + minute * 60 + min second 59,
   fraction + if second = 60 then secondNanos else 0)

def clockDecode (seconds nanos : Int) : Int × Int × Int × Int :=
  (seconds / 3600, seconds / 60 % 60,
   if nanos ≥ secondNanos then 60 else seconds % 60, nanos % secondNanos)

theorem clock_roundtrip (hour minute second fraction : Int)
    (hh : 0 ≤ hour ∧ hour < 24) (hm : 0 ≤ minute ∧ minute < 60)
    (hs : 0 ≤ second ∧ second ≤ 60) (hf : 0 ≤ fraction ∧ fraction < secondNanos) :
    let encoded := clockEncode hour minute second fraction
    (0 ≤ encoded.1 ∧ encoded.1 < 86400) ∧
    (0 ≤ encoded.2 ∧ encoded.2 < 2 * secondNanos) ∧
    clockDecode encoded.1 encoded.2 = (hour, minute, second, fraction) := by
  by_cases leap : second = 60
  · simp [clockEncode, clockDecode, Int.min_def, secondNanos, leap] at *
    omega
  · have ordinary : second ≤ 59 := by omega
    have capped := Int.min_eq_left ordinary
    simp [clockEncode, clockDecode, capped, secondNanos, leap] at *
    omega

end Nexus.Time
