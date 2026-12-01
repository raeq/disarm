import Sanitizers.Filename
import Sanitizers.EditDistance

/-!
The grids the bounded checks (`Bounded.lean`) quantify over, and the predicates they
check, as named functions: `Bounded.lean` is then only statements, and `lake exe explore`
prints the first case of each grid that fails its predicate.
-/

namespace Sanitizers

/-- Every word of length exactly `n` over `alpha`. -/
def wordsExactly (alpha : List Char) : Nat → List (List Char)
  | 0 => [[]]
  | n + 1 => (wordsExactly alpha n).flatMap (fun w => alpha.map (fun c => c :: w))

/-- Every word of length at most `n` over `alpha`. -/
def wordsUpTo (alpha : List Char) (n : Nat) : List (List Char) :=
  (List.range (n + 1)).flatMap (wordsExactly alpha)

namespace Filename

/-- The alphabet of the bounded checks and of the exhaustive half of the differential
test (`F_ALPHA` in `scripts/difftest.py`): one character per branch the code takes, plus
the letters of `con` and a letter that is none of them. -/
def alpha : List Char := ['.', ' ', '/', '*', '_', 'c', 'o', 'n', 'x']

structure Case where
  w : List Char
  sep : List Char
  ml : Nat
  p : Platform
  pe : Bool
  deriving Repr

/-- The separators of the grid (`F_SEPS` in `scripts/difftest.py`). -/
def gridSeps : List (List Char) := [['_'], [], ['-'], [' ']]

def grid (n : Nat) : List Case :=
  (wordsUpTo alpha n).flatMap fun w =>
    gridSeps.flatMap fun sep => [0, 1, 2, 3, 4, 5, 6, 8].flatMap fun ml =>
      [Platform.universal, .posix].flatMap fun p => [false, true].map fun pe => ⟨w, sep, ml, p, pe⟩

/-- Not a reserved name, as Windows reads it (`winStem`). -/
def safeWin (p : Platform) (out : List Char) : Bool :=
  !(windowsish p && isReserved (winStem out))

/-- P1, P2, P6, P7, P8, and the characters (`sanitize_chars`). -/
def outOK (c : Case) (out : List Char) : Bool :=
  !out.isEmpty && out != ['.'] && out != ['.', '.']
    && !(out.head?.any isDS) && !(out.getLast?.any isDS)
    && (c.ml == 0 || out.length ≤ c.ml)
    && safeWin c.p out
    && out.all (fun ch => c.sep.contains ch || !dropped c.p ch)

/-- The model as found at `595fbda` (`cur` is the name it had when that was the current
code). -/
def cur (c : Case) : List Char := sanitize c.w c.sep c.ml c.p c.pe
def fixed (c : Case) : List Char := sanitizeFixed c.w c.sep c.ml c.p c.pe

def fixedSafe (c : Case) : Bool := outOK c (fixed c)

def fixedIdem (c : Case) : Bool :=
  sanitizeFixed (fixed c) c.sep c.ml c.p c.pe == fixed c

def curIdem (c : Case) : Bool :=
  sanitize (cur c) c.sep c.ml c.p c.pe == cur c

/-- P9 without truncation (`max_length = 0`, and every case whose name already fits). -/
def fixedIdemNoTrunc (c : Case) : Bool := c.ml != 0 || fixedIdem c

/-- Finding 1's precondition: the extension split off, and the stem sanitized to nothing. -/
def emptyStem (c : Case) : Bool :=
  let sp := split c.pe (rtrim isDS (collapse (collapse c.w)))
  sp.2.isSome && (cleanStem c.p c.sep sp.1).isEmpty

/-- With the default separator and no truncation, the model as found meets P1-P8 unless
the stem sanitized to nothing (Finding 1). -/
def curSafeDefault (c : Case) : Bool :=
  c.sep != ['_'] || c.ml != 0 || outOK c (cur c) || emptyStem c

/-! The model of the code as it is now. Every separator of the grid is one
`validate_separator` accepts (`grid_seps_accepted` in `Bounded.lean`). -/

def now (c : Case) : List Char := sanitizeNow c.w c.sep c.ml c.p c.pe

/-- One more pass leaves the output unchanged: the passes settled within `MAX_PASSES`. -/
def nowSettles (c : Case) : Bool := pass c.sep c.ml c.p c.pe (now c) == now c

def nowIdem (c : Case) : Bool := sanitizeNow (now c) c.sep c.ml c.p c.pe == now c

/-- The passes the library runs on the case, the one that confirms included (as the Rust
test `fixed_point_within_the_pass_bound` counts them), or `none` past `MAX_PASSES`. -/
def passesF (sep : List Char) (ml : Nat) (p : Platform) (pe : Bool) :
    Nat → Nat → List Char → Option Nat
  | 0, _, _ => none
  | fuel + 1, n, name =>
    let next := pass sep ml p pe name
    if next == name then some n else passesF sep ml p pe fuel (n + 1) next

def passes (c : Case) : Option Nat :=
  passesF c.sep c.ml c.p c.pe (maxPasses - 1) 2 (pass c.sep c.ml c.p c.pe (collapse c.w))

end Filename

namespace Dist

def pairs : List (List Char × List Char) :=
  (wordsUpTo ['a', 'b', 'c'] 4).flatMap fun a => (wordsUpTo ['a', 'b', 'c'] 4).map fun b => (a, b)

def dpIsLev (x : List Char × List Char) : Bool := dp x.1 x.2 == lev x.1 x.2

end Dist

end Sanitizers
