import Presets.Now

/-!
# Bounded exhaustive checks on the model of the current code (`native_decide`)

`Bounded.lean` checks the code at `595fbda`. These check `Now.lean` on the same words: `W3`,
every word of length at most 3 over the input alphabet, and `S4`, every word of length 4 over
the findings' sub-alphabet. `scripts/difftest.py` sends exactly these words through the
library and `Now.lean` agrees on every one, so each result here is also a result about the
built library on those words.
-/

namespace Presets.BoundedNow

open Presets

def W3 : List Str := wordsUpTo inputAlphabet 3
def S4 : List Str := wordsOfLen small 4

/-- Every surface the difftest compares is a fixed point on `ws`: with the fixes as shipped,
Findings 1 to 4 and 8 hold on none of these words. -/
def nowIdem (ws : List Str) : Bool := surfacesNow.all fun (_, f) => idemOn f ws

theorem now_idem_W3 : nowIdem W3 := by native_decide
theorem now_idem_S4 : nowIdem S4 := by native_decide

/-- `run_static`'s guard never returns a borrow, or a lone whitespace fold, where the step
list would produce something else. -/
def nowGuardSound (ws : List Str) : Bool :=
  [canonicalizeNowSteps, canonicalizeStrictNowSteps, stripObfuscationNowSteps, searchKeyNowSteps,
    catalogKeyNowSteps, sortKeyNowSteps, skeletonKeyNowSteps, stripFormatSteps,
    mlNormalizeNowSteps true, mlNormalizeNowSteps false].all fun ss =>
      agreeOn (runGuardedNow ss .numeric) (applyStepsNow .numeric ss) ws

theorem now_guard_sound_W3 : nowGuardSound W3 := by native_decide
theorem now_guard_sound_S4 : nowGuardSound S4 := by native_decide

end Presets.BoundedNow
