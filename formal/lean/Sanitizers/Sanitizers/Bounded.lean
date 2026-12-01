import Sanitizers.Enumerate
import Sanitizers.FilenameProofs

/-!
# Bounded exhaustive checks (`native_decide`)

Each theorem evaluates a Boolean predicate from `Enumerate.lean` over every case of a
grid, with `native_decide`: it trusts Lean's compiler as well as its kernel. The filename
grid is the one `scripts/difftest.py` runs against the library, so a statement about
`sanitizeNow` here is also a statement about the library as it is now on those words, and
one about `sanitize` (`found_filename_default_sep`) was a statement about the library at
`595fbda`. `now_filename_idem` needs the model to match the library on the grid's outputs
too, since the second call reads an output: the difftest's "F outputs" line feeds every
output back through both and finds them equal, and each returned unchanged. `lake exe
explore 5` prints, for each grid, how many cases fail and the first one; it is how the
failing properties were cut down.

| Theorem | Grid (cases) | Result |
|---|---|---|
| `found_filename_default_sep` | words ≤ 5 over `. space / * _ c o n x` × separators `_`, empty, `-`, space × `max_length` 0-6, 8 × universal, POSIX × both `preserve_extension` (8,503,040) | with separator `_` and no truncation, the model as found fails P1-P8 **only** through Finding 1 |
| `fixed_filename_safe` | the same | the fixed model meets P1-P8 |
| `fixed_filename_idem` | the same | without truncation (`max_length = 0`) the fixed model is idempotent (P9); the model as found fails P9 on 3,872 of those cases |
| `now_filename_settles` | the same | the model of the code as it is now settles within `MAX_PASSES` on every case: one more pass changes nothing |
| `now_filename_idem` | the same | so it is idempotent (P9) on every case, truncated or not (from `now_filename_settles` and `sanitizeNow_idem_of_settled`, no further evaluation) |
| `grid_seps_accepted` | the grid's 4 separators × 3 platforms | `validate_separator` accepts each, so the grid runs no refused call |
| `dp_eq_lev` | every pair of words ≤ 4 over `a b c` (14,641) | `edit_distance`'s row DP is the Levenshtein distance |

P1-P8 for `sanitizeNow` need no grid: `FilenameProofs.lean` proves them for every input.
-/

namespace Sanitizers

theorem found_filename_default_sep :
    (Filename.grid 5).all Filename.foundSafeDefault = true := by native_decide

theorem fixed_filename_safe : (Filename.grid 5).all Filename.fixedSafe = true := by native_decide

theorem fixed_filename_idem : (Filename.grid 5).all Filename.fixedIdemNoTrunc = true := by
  native_decide

theorem now_filename_settles : (Filename.grid 5).all Filename.nowSettles = true := by
  native_decide

theorem now_filename_idem :
    ∀ c ∈ Filename.grid 5, Filename.sanitizeNow (Filename.now c) c.sep c.ml c.p c.pe =
      Filename.now c := by
  intro c hc
  have h := List.all_eq_true.mp now_filename_settles c hc
  exact Filename.sanitizeNow_idem_of_settled c.w c.sep c.ml c.p c.pe (beq_iff_eq.mp h)

theorem grid_seps_accepted :
    Filename.gridSeps.all (fun sep => [Filename.Platform.universal, .windows, .posix].all
      (fun p => Filename.sepOK p sep)) = true := by
  decide

theorem dp_eq_lev : Dist.pairs.all Dist.dpIsLev = true := by native_decide

end Sanitizers
