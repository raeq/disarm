import Deletions.Model

/-!
# The terminal model of #1252

`Model.lean` models `resolve_deletions_into` as it was at `bec93cf`, where `BS` and `DEL`
erased the cell before the cursor. #1252 replaced that with what a terminal draws:

1. `BS` moves the cursor back one cell. At column 0 it does nothing.
2. The next character that takes a cell overwrites the cell under the cursor. A `BS` with no
   such character after it on the line leaves the line as it was.
3. A control no display draws takes no cell and does not move the cursor: every `Cc`
   character other than the line breaks and `TAB`, and `U+1160`. It joins the line's last
   cell, so it never sits between two cells the reader sees, and under the flag it does
   not decide whether a `CR` ends its line.
4. `TAB` moves the cursor to the end of the line and overwrites nothing.
5. Every other character that takes a cell overwrites.

`DEL` changes neither the line nor the cursor.

**Assumption: one base character is one cell.** A terminal gives an East Asian Wide
character two columns, and a narrow character written into either half clears the whole
glyph. The model, like the Rust it describes, gives every base character one cell, so
`漢` + `BS` + `a` is `a` here and half a damaged glyph on a terminal. Rule 4 is the second
stated limit: the end of the line is the next tab stop only while the line is shorter than
one. These are properties of the specification, not of the proofs below, which hold of the
model as written.

The alphabet adds two classes to `Model.lean`'s, because the Rust now treats them apart from
the cell characters `v`: `tab`, and `ctl i` for the controls of rule 3. `tStep` mirrors the
loop of `src/deletions.rs` branch by branch.
-/

namespace Deletions

/-- The alphabet of the terminal model, by the branch of the #1252 loop each class takes. -/
inductive T where
  | bs
  | del
  | cr
  | lf
  /-- `VT`, `FF`, `NEL`, `LS`, `PS`: line breaks, as `anomalies::is_line_break` says. -/
  | brk (i : Nat)
  | tab
  /-- A `Cc` character no display draws: `NUL`, `BEL`, `ESC`, `U+001C`–`U+001F`, the C1
  block, and `U+1160` (rule 3). -/
  | ctl (i : Nat)
  /-- A character that takes a cell. -/
  | v (i : Nat)
  /-- A character `occupies_cell` answers `false` for: a combining mark, a zero-width
  character, a variation selector, a format character, a tag, a bidi control, `U+00AD`,
  a noncharacter. -/
  | z (i : Nat)
  deriving DecidableEq, Repr, Inhabited

abbrev TCell := List T

/-- The loop state: `out`, `line`, `col`, `lead`. #1252 removed nothing from it; the
`occupied` counter `Model.lean` carries was gone before. -/
structure TSt where
  out : List T := []
  line : List TCell := []
  col : Nat := 0
  lead : List T := []
  deriving DecidableEq, Repr, Inhabited

/-- A character of rule 3: it joins the line's last cell. -/
def isCtl : T → Bool
  | .ctl _ => true
  | _ => false

/-- A character that takes no cell and joins the cell before the cursor. -/
def isZ : T → Bool
  | .z _ => true
  | _ => false

/-- Changes the screen, so it decides whether a `CR` before it ends its line. -/
def decides (c : T) : Bool := c != .del && !isCtl c

/-- The line-ending test: every mandatory break, and a `CR` unless it overwrites under the
flag. -/
def tEndsLine (cr : Bool) (ch : T) (next : Option T) : Bool :=
  match ch with
  | .lf => true
  | .brk _ => true
  | .cr => !cr || next.all (· == .lf)
  | _ => false

/-- One iteration of the loop. -/
def tStep (cr : Bool) (s : TSt) (ch : T) (next : Option T) : TSt :=
  if ch == .del then s                                                -- DEL: nothing
  else if ch == .bs then { s with col := s.col - 1 }                  -- rule 1 (saturating)
  else if tEndsLine cr ch next then
    { out := s.out ++ s.lead ++ s.line.flatten ++ [ch], line := [], col := 0, lead := [] }
  else if ch == .cr then { s with col := 0 }                          -- a lone CR under cr
  else if ch == .tab then                                             -- rule 4
    { s with line := s.line ++ [[ch]], col := s.line.length + 1 }
  else if isCtl ch then                                               -- rule 3
    if s.line.isEmpty then { s with lead := s.lead ++ [ch] }
    else { s with line := s.line.modify (s.line.length - 1) (· ++ [ch]) }
  else if isZ ch && s.col > 0 then                                    -- marks
    { s with line := s.line.modify (s.col - 1) (· ++ [ch]) }
  else if isZ ch then { s with lead := s.lead ++ [ch] }
  else if s.col < s.line.length then                                  -- rules 2 and 5
    { s with line := s.line.set s.col [ch], col := s.col + 1 }
  else { s with line := s.line ++ [[ch]], col := s.col + 1 }

/-- `next` is the next character that changes the screen: a `DEL` changes nothing, and nor
does a character of rule 3, so neither decides whether a `CR` ends its line. -/
def tRun (cr : Bool) : TSt → List T → TSt
  | s, [] => s
  | s, ch :: rest => tRun cr (tStep cr s ch (rest.find? decides)) rest

def tFinish (s : TSt) : List T := s.out ++ s.lead ++ s.line.flatten

def tNeedsScan (cr : Bool) (t : List T) : Bool :=
  t.any (fun c => c == .bs || c == .del || (cr && c == .cr))

/-- `resolve_deletions_into` after #1252, as a caller sees it: the input back when nothing
needs resolving. -/
def resolveT (cr : Bool) (t : List T) : List T :=
  if !tNeedsScan cr t then t else tFinish (tRun cr {} t)

/-! ## Vocabulary -/

/-- What a reader sees drawn: the characters that take a cell, `TAB`, and the line breaks.
The controls, `CR` and the no-cell characters are left out. -/
def tSeen (t : List T) : List T :=
  t.filter fun
    | .v _ => true
    | .brk _ => true
    | .tab => true
    | .lf => true
    | _ => false

def tWords (alpha : List T) : Nat → List (List T)
  | 0 => [[]]
  | n + 1 => (tWords alpha n).flatMap (fun w => alpha.map (fun c => c :: w))

def tWordsUpTo (alpha : List T) (n : Nat) : List (List T) :=
  (List.range (n + 1)).flatMap (tWords alpha)

/-- Every class, two distinct cell characters so overwrites are observable, one control,
one no-cell character, one non-`LF` break. -/
def tAlpha : List T := [.bs, .del, .cr, .lf, .tab, .ctl 0, .v 0, .v 1, .z 0, .brk 0]

/-- The bound: 1,111,111 words of length at most 6 over `tAlpha`. -/
abbrev TN : Nat := 6

def allT (p : List T → Bool) : Bool := (tWordsUpTo tAlpha TN).all p

def bothFlags (p : Bool → Bool) : Bool := [false, true].all p

/-! ## The repository's test vectors, replayed on the model

The assertions of the #1252 tests in `src/deletions.rs`, with `tA` = `v 0`, `tB` = `v 1`,
`tC` = `v 2`, `tX` = `v 9`, and `ctl 0` for `NUL`. -/

def tA := T.v 0
def tB := T.v 1
def tC := T.v 2
def tX := T.v 9

-- a_backspace_moves_the_cursor_and_erases_nothing
example : resolveT false [tA, tB, tC, .bs] = [tA, tB, tC] := by native_decide
example : resolveT false [tA, tB, tC, .bs, .bs, tX] = [tA, tX, tC] := by native_decide
-- overstrike: c + BS + c is c
example : resolveT false [tC, .bs, tC] = [tC] := by native_decide
-- the attack construction, with and without text after it
example : resolveT false [tA, tX, .bs, tB, tX, .bs] = [tA, tB, tX] := by native_decide
example : resolveT false [tA, tX, .bs, tB, tX, .bs, .lf] = [tA, tB, tX, .lf] := by native_decide
example : resolveT false [tA, tX, .bs, tB, tX, .bs, tC] = [tA, tB, tC] := by native_decide
-- del_changes_neither_the_line_nor_the_cursor
example : resolveT false [tA, tB, .del, tC] = [tA, tB, tC] := by native_decide
example : resolveT true [tA, tB, tC, .cr, .del, tX] = [tX, tB, tC] := by native_decide
example : resolveT true [tA, .cr, .del] = [tA, .cr] := by native_decide
example : resolveT true [tA, .cr, .del, .lf] = [tA, .cr, .lf] := by native_decide
-- a_control_no_display_draws_takes_no_cell
example : resolveT false [tA, tB, tC, .bs, .ctl 0] = [tA, tB, tC, .ctl 0] := by native_decide
example : resolveT false [tA, tB, tC, .bs, .ctl 0, tX] = [tA, tB, tX] := by native_decide
example : resolveT false [.bs, .ctl 0, tA] = [.ctl 0, tA] := by native_decide
example : resolveT true [tA, tB, tC, .cr, .ctl 0] = [tA, tB, tC, .cr, .ctl 0] := by native_decide
example : resolveT true [tA, tB, tC, .cr, .ctl 0, tX] = [tX, tB, tC, .ctl 0] := by native_decide
example : resolveT true [tA, .cr, .ctl 0, .lf] = [tA, .cr, .ctl 0, .lf] := by native_decide
-- a_tab_moves_to_the_end_of_the_line
example : resolveT false [tA, tB, tC, .bs, .tab, tX] = [tA, tB, tC, .tab, tX] := by native_decide
example : resolveT true [tA, tB, tC, .cr, .tab, tX] = [tA, tB, tC, .tab, tX] := by native_decide
-- a no-cell character at column 0 goes ahead of the line, and a BS there does nothing
example : resolveT false [tA, tB, .bs, .bs, .z 0, .bs] = [.z 0, tA, tB] := by native_decide
example : resolveT true [.z 0, tX, tX, .cr, tA, tB] = [.z 0, tA, tB] := by native_decide

/-! ## Bounded exhaustive checks (`native_decide`, N = 6)

Each is a property #1252 claims, over every word of length at most 6, under both flags. -/

/-- `DEL` changes nothing: the output is the output of the input without it. -/
theorem t_del_changes_nothing :
    allT (fun t => bothFlags fun cr =>
      resolveT cr t == resolveT cr (t.filter (· != .del))) = true := by
  native_decide

/-- A trailing `BS` erases nothing a reader sees (rules 1 and 2). -/
theorem t_trailing_bs_erases_nothing :
    allT (fun t => bothFlags fun cr =>
      tSeen (resolveT cr (t ++ [.bs])) == tSeen (resolveT cr t)) = true := by
  native_decide

/-- A control of rule 3 never changes what a reader sees. -/
theorem t_controls_change_no_text :
    allT (fun t => bothFlags fun cr =>
      tSeen (resolveT cr t) == tSeen (resolveT cr (t.filter (fun c => !(c matches .ctl _))))) = true := by
  native_decide

/-- Nor does a character that takes no cell. -/
theorem t_no_cell_characters_change_no_text :
    allT (fun t => bothFlags fun cr =>
      tSeen (resolveT cr t) == tSeen (resolveT cr (t.filter (fun c => !(c matches .z _))))) = true := by
  native_decide

/-- What a reader sees, with the controls of rule 3 left in place: where they sit among the
cells, because `canonicalize` reads `U+001C`–`U+001F` and `U+1160` as spaces. -/
def tPlaced (t : List T) : List T :=
  t.filter fun
    | .v _ => true
    | .brk _ => true
    | .tab => true
    | .lf => true
    | .ctl _ => true
    | _ => false

/-- A control after a `BS` that nothing overwrites lands where it would without the `BS`,
after the line, not between two cells (review on #1262: `abc` + `BS` + `U+001C` gave
`ab c`). -/
theorem t_controls_land_after_the_line :
    allT (fun t => bothFlags fun cr =>
      tPlaced (resolveT cr (t ++ [.bs, .ctl 0])) == tPlaced (resolveT cr (t ++ [.ctl 0]))) = true := by
  native_decide

/-- A `TAB` after a `BS` overwrites nothing (rule 4): it lands where a `TAB` without the
`BS` would. -/
theorem t_tab_overwrites_nothing :
    allT (fun t => bothFlags fun cr =>
      tSeen (resolveT cr (t ++ [.bs, .tab])) == tSeen (resolveT cr (t ++ [.tab]))) = true := by
  native_decide

/-- The shape a resolved output has: no `BS` or `DEL`, and under the flag every `CR` is
followed by `LF` or ends the text, once the controls of rule 3 are read through. -/
def tClean (cr : Bool) : List T → Bool
  | [] => true
  | c :: r =>
    c != .bs && c != .del && (!cr || c != .cr || (r.find? decides).all (· == .lf)) &&
      tClean cr r

/-- No `BS` or `DEL` survives, and under the flag no `CR` that overwrites does. -/
theorem t_clean :
    allT (fun t => bothFlags fun cr => tClean cr (resolveT cr t)) = true := by
  native_decide

/-- The output is a fixed point. -/
theorem t_idempotent :
    allT (fun t => bothFlags fun cr =>
      resolveT cr (resolveT cr t) == resolveT cr t) = true := by
  native_decide

/-- Every line break survives, in order. -/
theorem t_breaks_survive :
    allT (fun t => bothFlags fun cr =>
      (resolveT cr t).filter (fun c => c == .lf || c matches .brk _) ==
        t.filter (fun c => c == .lf || c matches .brk _)) = true := by
  native_decide

/-- The resolver invents nothing: no character appears more often than in the input. -/
theorem t_no_invention :
    allT (fun t => bothFlags fun cr =>
      tAlpha.all fun y => (resolveT cr t).count y ≤ t.count y) = true := by
  native_decide

/-- Without `BS` there is nothing to overwrite outside a lone `CR`, so the output is the
input less its `DEL`s. -/
theorem t_no_backspace_no_change :
    allT (fun t => t.contains .bs || t.contains .cr ||
      resolveT false t == t.filter (· != .del)) = true := by
  native_decide

end Deletions
