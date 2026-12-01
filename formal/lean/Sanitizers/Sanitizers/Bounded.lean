import Sanitizers.Enumerate

/-!
# Bounded exhaustive checks (`native_decide`)

Each theorem evaluates a Boolean predicate from `Enumerate.lean` over every case of a
grid, with `native_decide`: it trusts Lean's compiler as well as its kernel. The filename
grid is the one `scripts/difftest.py` runs against the library, so a statement about the
*current* model here is also a statement about the library at `595fbda` on those words.
`lake exe explore 5` prints, for each grid, how many cases fail and the first one; it is
how the failing properties were cut down.

| Theorem | Grid (cases) | Result |
|---|---|---|
| `current_filename_default_sep` | words ≤ 5 over `. space / * _ c o n x` × separators `_`, empty, `-`, space × `max_length` 0-6, 8 × universal, POSIX × both `preserve_extension` (8,503,040) | with separator `_` and no truncation, P1-P8 fail **only** through Finding 1 |
| `fixed_filename_safe` | the same | the fixed model meets P1-P8 |
| `fixed_filename_idem` | the same | without truncation (`max_length = 0`) the fixed model is idempotent (P9); the current model fails P9 on 3,872 of those cases |
| `dp_eq_lev` | every pair of words ≤ 4 over `a b c` (14,641) | `edit_distance`'s row DP is the Levenshtein distance |
-/

namespace Sanitizers

theorem current_filename_default_sep :
    (Filename.grid 5).all Filename.curSafeDefault = true := by native_decide

theorem fixed_filename_safe : (Filename.grid 5).all Filename.fixedSafe = true := by native_decide

theorem fixed_filename_idem : (Filename.grid 5).all Filename.fixedIdemNoTrunc = true := by
  native_decide

theorem dp_eq_lev : Dist.pairs.all Dist.dpIsLev = true := by native_decide

end Sanitizers
