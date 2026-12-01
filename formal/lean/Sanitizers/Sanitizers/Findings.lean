import Sanitizers.Filename

/-!
# The failed properties, as minimal counterexamples checked by the kernel

Each `theorem` evaluates the model on one input with `decide`, so it rests on the kernel
alone. The findings are stated on `sanitize`, the code as found at `595fbda`. Every input
here was also run on the library built at that commit (`scripts/repro.py`), which returned
the same value: the counterexample was a fact about disarm, not only about the model. The
fixed model's answer on the same input follows each one.

#1026 has since fixed Findings 1 to 3 in the library (and #1080 accepted the separator
`" "` again). The last section states, on `sanitizeNow`, what the library returns for the
same inputs today, which is what `scripts/repro.py` now reports.

Strings are written as character lists; `s!"..."` would need the kernel to decode UTF-8.
-/

namespace Sanitizers.Findings

open Filename

/-! ## Finding 1: a stem that sanitizes to nothing leaves a reserved extension as the name -/

/-- `sanitize_filename("_.con") == "con"`, on both Windows-aware platforms. -/
theorem f1_reserved_universal :
    sanitize ['_', '.', 'c', 'o', 'n'] ['_'] 255 .universal true = ['c', 'o', 'n'] ∧
      isReserved ['c', 'o', 'n'] = true := by decide

theorem f1_reserved_windows :
    sanitize ['*', '.', 'N', 'U', 'L'] ['_'] 255 .windows true = ['N', 'U', 'L'] := by decide

/-- ... and the output is not a fixed point: the second call does prefix it. -/
theorem f1_not_idempotent :
    sanitize ['c', 'o', 'n'] ['_'] 255 .universal true = ['_', 'c', 'o', 'n'] := by decide

theorem f1_fixed :
    sanitizeFixed ['_', '.', 'c', 'o', 'n'] ['_'] 255 .universal true = ['_', 'c', 'o', 'n'] := by
  decide

/-! ## Finding 2: the separator is not validated -/

/-- `sanitize_filename("con _", separator=" ", max_length=4, preserve_extension=False)`
is `"con"`: the post-truncation check reads `"con "` and `finalize_name` then trims it. -/
theorem f2_space_separator_truncation :
    sanitize ['c', 'o', 'n', ' ', '_'] [' '] 4 .universal false = ['c', 'o', 'n'] := by decide

/-- `sanitize_filename("AUX .txt", separator=" ", preserve_extension=False)` keeps
`"AUX .txt"`: the check compares `"AUX "` with the device list, Windows compares `"AUX"`. -/
theorem f2_space_separator_stem :
    sanitize ['A', 'U', 'X', ' ', '.', 't', 'x', 't'] [' '] 255 .universal false =
        ['A', 'U', 'X', ' ', '.', 't', 'x', 't'] ∧
      isReserved (firstDotStem ['A', 'U', 'X', ' ', '.', 't', 'x', 't']) = false ∧
      isReserved (winStem ['A', 'U', 'X', ' ', '.', 't', 'x', 't']) = true := by decide

/-- `sanitize_filename("../etc/passwd", separator="/")` is `"/etc/passwd"`. -/
theorem f2_slash_separator :
    sanitize ['.', '.', '/', 'e', 't', 'c', '/', 'p', 'w'] ['/'] 255 .universal true =
      ['/', 'e', 't', 'c', '/', 'p', 'w'] := by decide

/-- `sanitize_filename("a b", separator="\x00")` contains NUL. -/
theorem f2_nul_separator :
    sanitize ['a', ' ', 'b'] [Char.ofNat 0] 255 .universal true = ['a', Char.ofNat 0, 'b'] := by
  decide

theorem f2_fixed :
    sanitizeFixed ['c', 'o', 'n', ' ', '_'] [' '] 4 .universal false = ['_', 'c', 'o', 'n'] ∧
      sanitizeFixed ['A', 'U', 'X', ' ', '.', 't', 'x', 't'] [' '] 255 .universal false =
        ['_', 'A', 'U', 'X', ' ', '.', 't', 'x', 't'] := by decide

/-! ## Finding 3: outputs that are not fixed points -/

/-- `sanitize_filename("_.x.*")` is `"_.x"`, and `"_.x"` gives `"x"`: the extension `.*`
cleans to a bare dot, `finalize_name` drops it, and the next call splits at the earlier
dot. -/
theorem f3_ext_cleans_to_dot :
    sanitize ['_', '.', 'x', '.', '*'] ['_'] 255 .universal true = ['_', '.', 'x'] ∧
      sanitize ['_', '.', 'x'] ['_'] 255 .universal true = ['x'] := by decide

/-- `sanitize_filename("ab_cd", max_length=3, preserve_extension=False)` ends in the
separator: truncation runs after the trailing-separator strip. -/
theorem f3_truncation_leaves_separator :
    sanitize ['a', 'b', '_', 'c', 'd'] ['_'] 3 .universal false = ['a', 'b', '_'] ∧
      sanitize ['a', 'b', '_'] ['_'] 3 .universal false = ['a', 'b'] := by decide

/-- `sanitize_filename("a.bcd.txt", max_length=6)` is `"a..txt"`. -/
theorem f3_truncation_leaves_dotdot :
    sanitize ['a', '.', 'b', 'c', 'd', '.', 't', 'x', 't'] ['_'] 6 .universal true =
      ['a', '.', '.', 't', 'x', 't'] := by decide

theorem f3_fixed :
    sanitizeFixed ['_', '.', 'x', '.', '*'] ['_'] 255 .universal true = ['x'] ∧
      sanitizeFixed ['a', 'b', '_', 'c', 'd'] ['_'] 3 .universal false = ['a', 'b'] ∧
      sanitizeFixed ['a', '.', 'b', 'c', 'd', '.', 't', 'x', 't'] ['_'] 6 .universal true =
        ['a', '.', 't', 'x', 't'] := by decide

/-! ## The library now (`sanitizeNow`) -/

/-- Finding 1 is fixed (#1026): the reserved check reads the name as returned. A stem made
only of a separator keeps it, so `"_.con"` stays as it is; `"*.NUL"` and `"con"` are
prefixed. -/
theorem f1_now :
    sanitizeNow ['_', '.', 'c', 'o', 'n'] ['_'] 255 .universal true = ['_', '.', 'c', 'o', 'n'] ∧
      sanitizeNow ['*', '.', 'N', 'U', 'L'] ['_'] 255 .windows true = ['_', 'N', 'U', 'L'] ∧
      sanitizeNow ['c', 'o', 'n'] ['_'] 255 .universal true = ['_', 'c', 'o', 'n'] := by
  decide

/-- Finding 2 is fixed (#1026, #1080): `"/"` and NUL are refused as separators, and with
the separator `" "` the check reads the stem Windows reads. -/
theorem f2_now :
    sepOK .universal ['/'] = false ∧ sepOK .universal [Char.ofNat 0] = false ∧
      sepOK .universal [' '] = true ∧
      sanitizeNow ['c', 'o', 'n', ' ', '_'] [' '] 4 .universal false = ['_', 'c', 'o', 'n'] ∧
      sanitizeNow ['A', 'U', 'X', ' ', '.', 't', 'x', 't'] [' '] 255 .universal false =
        ['_', 'A', 'U', 'X', ' ', '.', 't', 'x', 't'] := by decide

/-- Finding 3 is fixed (#1026, #1048): each output is a fixed point. -/
theorem f3_now :
    sanitizeNow ['_', '.', 'x', '.', '*'] ['_'] 255 .universal true = ['_', '.', 'x'] ∧
      sanitizeNow ['_', '.', 'x'] ['_'] 255 .universal true = ['_', '.', 'x'] ∧
      sanitizeNow ['a', 'b', '_', 'c', 'd'] ['_'] 3 .universal false = ['a', 'b'] ∧
      sanitizeNow ['a', 'b'] ['_'] 3 .universal false = ['a', 'b'] ∧
      sanitizeNow ['a', '.', 'b', 'c', 'd', '.', 't', 'x', 't'] ['_'] 6 .universal true =
        ['a', '.', 't', 'x', 't'] ∧
      sanitizeNow ['a', '.', 't', 'x', 't'] ['_'] 6 .universal true = ['a', '.', 't', 'x', 't'] := by
  decide

end Sanitizers.Findings
