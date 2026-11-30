import Deletions.Model

/-!
# The terminal model of #1252, in columns (#1255)

`Model.lean` models `resolve_deletions_into` as it was at `bec93cf`, where `BS` and `DEL`
erased the cell before the cursor. #1252 replaced that with what a terminal draws:

1. `BS` moves the cursor back one column. At column 0 it does nothing.
2. The next glyph overwrites the columns under the cursor. A `BS` with no glyph after it on
   the line leaves the line as it was.
3. A control no display draws takes no column and does not move the cursor: every `Cc`
   character other than the line breaks and `TAB`, and `U+1160`. It joins the line's last
   cell, so it never sits between two cells the reader sees, and under the flag it does
   not decide whether a `CR` ends its line.
4. `TAB` moves the cursor to the next stop of eight and draws nothing.
5. Every other glyph overwrites.

`DEL` changes neither the line nor the cursor.

**Columns (#1255).** #1252 gave every base character one cell and sent a `TAB` to the end of
the line. The Rust now counts the columns `cluster_columns` gives a grapheme cluster, which is
the CR detector's measure, so the model does too: a `v` takes one column, a `w` two, and a `z`
none. A glyph written into part of a wider one clears all of it, and the columns it does not
take are emptied, `start []`: they keep their place and emit nothing, so the resolver invents
nothing (`t_no_invention`). A `TAB` that the cursor crosses past the end of a line is kept, up
to its stop; one inside the line only moves the cursor.

The alphabet adds two classes to `Model.lean`'s, because the Rust treats them apart from the
glyphs: `tab`, and `ctl i` for the controls of rule 3. #1255 adds `w i`. `tStep` mirrors the
loop of `src/deletions.rs` branch by branch, and `Slot` and the helpers below mirror `Line`.
-/

namespace Deletions

/-- The alphabet of the terminal model, by the branch of the loop each class takes. -/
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
  /-- A glyph of one column. -/
  | v (i : Nat)
  /-- A glyph of two columns: an East Asian Wide or Fullwidth character (#1255). -/
  | w (i : Nat)
  /-- A cluster of no width: a combining mark, a zero-width character, a variation
  selector, a format character, a tag, a bidi control, `U+00AD`, a noncharacter. -/
  | z (i : Nat)
  deriving DecidableEq, Repr, Inhabited

/-- One column of the line (`deletions::Slot`): the column a cell starts in, with its text,
or a further column of the cell to its left. An emptied cell is `start []`. -/
inductive Slot where
  | start (c : List T)
  | cont
  deriving DecidableEq, Repr, Inhabited

/-- The loop state: `out`, `line`, `col`, `lead`. -/
structure TSt where
  out : List T := []
  line : List Slot := []
  col : Nat := 0
  lead : List T := []
  deriving DecidableEq, Repr, Inhabited

/-- A character of rule 3: it joins the line's last cell. -/
def isCtl : T → Bool
  | .ctl _ => true
  | _ => false

/-- A cluster of no width, which joins the cell before the cursor. -/
def isZ : T → Bool
  | .z _ => true
  | _ => false

/-- Changes the screen, so it decides whether a `CR` before it ends its line. -/
def decides (c : T) : Bool := c != .del && !isCtl c

/-- The columns a glyph takes: `deletions::cluster_columns`. -/
def cols : T → Nat
  | .w _ => 2
  | _ => 1

/-- `deletions::next_tab_stop`. -/
def nextStop (c : Nat) : Nat := (c / 8 + 1) * 8

/-- The line-ending test: every mandatory break, and a `CR` unless it overwrites under the
flag. -/
def tEndsLine (cr : Bool) (ch : T) (next : Option T) : Bool :=
  match ch with
  | .lf => true
  | .brk _ => true
  | .cr => !cr || next.all (· == .lf)
  | _ => false

/-- `Line::start_of`: the column the cell covering `c` starts in. -/
def startOf (l : List Slot) : Nat → Nat
  | 0 => 0
  | c + 1 => if l.getD (c + 1) (.start []) == .cont then startOf l c else c + 1

/-- `Line::end_of`: the column after the cell that starts in `s`. -/
def endOf (l : List Slot) (s : Nat) : Nat :=
  s + 1 + ((l.drop (s + 1)).takeWhile (· == .cont)).length

def setRange (l : List Slot) (a b : Nat) (x : Slot) : List Slot :=
  l.mapIdx fun i y => if a ≤ i && i < b then x else y

/-- `Line::push_cell`'s slots: a start and its further columns. -/
def cells (c : List T) (width : Nat) : List Slot := .start c :: List.replicate (width - 1) .cont

/-- `Line::pad_to`, with fuel: each step adds at least one column. -/
def padGo (col : Nat) : Nat → List Slot → List Slot
  | 0, l => l
  | n + 1, l =>
    if col ≤ l.length then l
    else if nextStop l.length ≤ col then
      padGo col n (l ++ cells [.tab] (nextStop l.length - l.length))
    else padGo col n (l ++ [.start []])

def padTo (l : List Slot) (col : Nat) : List Slot := padGo col (col - l.length) l

/-- The clearing loop of `Line::write`: every cell overlapping `[c, to)` is emptied, except
the part of a `TAB`'s span after `to`, which is still a `TAB` to the same stop. -/
def clearGo (to : Nat) : Nat → Nat → List Slot → List Slot
  | 0, _, l => l
  | n + 1, c, l =>
    if c < min to l.length then
      let s := startOf l c
      let e := endOf l s
      let tab := match l.getD s .cont with
        | .start (.tab :: _) => true
        | _ => false
      let l := setRange l s e (.start [])
      let l := if tab && to < e then setRange (l.set to (.start [.tab])) (to + 1) e .cont else l
      clearGo to n e l
    else l

/-- Rule 2, `Line::write`. -/
def tWrite (s : TSt) (ch : T) : TSt :=
  let first := s.col
  let last := s.col + cols ch
  let l := clearGo last (cols ch) first (padTo s.line first)
  let l := if first < l.length then l.set first (.start [ch]) else l ++ [.start [ch]]
  let l := (List.range (last - first - 1)).foldl
    (fun acc k => if first + 1 + k < acc.length then acc.set (first + 1 + k) .cont
      else acc ++ [.cont]) l
  { s with line := l, col := last }

/-- A mark, `Line::attach`: join the cell before the cursor, or the lead at column 0. -/
def tAttach (s : TSt) (ch : T) : TSt :=
  if s.col == 0 || s.line.isEmpty then { s with lead := s.lead ++ [ch] }
  else
    let st := startOf s.line (min (s.col - 1) (s.line.length - 1))
    { s with line := s.line.modify st fun
        | .start c => .start (c ++ [ch])
        | .cont => .cont }

/-- Rule 3, `Line::attach_last`: join the line's last cell, or the lead on an empty line. -/
def tAttachLast (s : TSt) (ch : T) : TSt :=
  if s.line.isEmpty then { s with lead := s.lead ++ [ch] }
  else
    let st := startOf s.line (s.line.length - 1)
    { s with line := s.line.modify st fun
        | .start c => .start (c ++ [ch])
        | .cont => .cont }

/-- Rule 4, `Line::tab`. -/
def tTab (s : TSt) : TSt :=
  let stop := nextStop s.col
  if s.line.length ≤ s.col then
    { s with line := padTo s.line s.col ++ cells [.tab] (stop - s.col), col := stop }
  else { s with col := stop }

/-- What a line emits. -/
def flat (l : List Slot) : List T := l.flatMap fun
  | .start c => c
  | .cont => []

/-- One iteration of the loop. -/
def tStep (cr : Bool) (s : TSt) (ch : T) (next : Option T) : TSt :=
  if ch == .del then s                                                -- DEL: nothing
  else if ch == .bs then { s with col := s.col - 1 }                  -- rule 1 (saturating)
  else if tEndsLine cr ch next then
    { out := s.out ++ s.lead ++ flat s.line ++ [ch], line := [], col := 0, lead := [] }
  else if ch == .cr then { s with col := 0 }                          -- a lone CR under cr
  else if ch == .tab then tTab s                                      -- rule 4
  else if isCtl ch then tAttachLast s ch                              -- rule 3
  else if isZ ch then tAttach s ch                                    -- marks
  else tWrite s ch                                                    -- rules 2 and 5

/-- `next` is the next character that changes the screen: a `DEL` changes nothing, and nor
does a character of rule 3, so neither decides whether a `CR` ends its line. -/
def tRun (cr : Bool) : TSt → List T → TSt
  | s, [] => s
  | s, ch :: rest => tRun cr (tStep cr s ch (rest.find? decides)) rest

def tFinish (s : TSt) : List T := s.out ++ s.lead ++ flat s.line

def tNeedsScan (cr : Bool) (t : List T) : Bool :=
  t.any (fun c => c == .bs || c == .del || (cr && c == .cr))

/-- `resolve_deletions_into` after #1255, as a caller sees it: the input back when nothing
needs resolving. -/
def resolveT (cr : Bool) (t : List T) : List T :=
  if !tNeedsScan cr t then t else tFinish (tRun cr {} t)

/-! ## Vocabulary -/

/-- What a reader sees drawn: the glyphs, `TAB`, and the line breaks. The controls, `CR`
and the no-column characters are left out. -/
def tSeen (t : List T) : List T :=
  t.filter fun
    | .v _ => true
    | .w _ => true
    | .brk _ => true
    | .tab => true
    | .lf => true
    | _ => false

def tWords (alpha : List T) : Nat → List (List T)
  | 0 => [[]]
  | n + 1 => (tWords alpha n).flatMap (fun w => alpha.map (fun c => c :: w))

def tWordsUpTo (alpha : List T) (n : Nat) : List (List T) :=
  (List.range (n + 1)).flatMap (tWords alpha)

/-- The glyphs alone, and the line breaks: what a `TAB` cannot add to (#1255). -/
def tGlyphs (t : List T) : List T :=
  t.filter fun
    | .v _ => true
    | .w _ => true
    | .brk _ => true
    | .lf => true
    | _ => false

/-- Every class, two distinct one-column glyphs so overwrites are observable, one wide
glyph, one control, one no-column character, one non-`LF` break. -/
def tAlpha : List T := [.bs, .del, .cr, .lf, .tab, .ctl 0, .v 0, .v 1, .w 0, .z 0, .brk 0]

/-- The bound: 1,948,717 words of length at most 6 over `tAlpha`. -/
abbrev TN : Nat := 6

def allT (p : List T → Bool) : Bool := (tWordsUpTo tAlpha TN).all p

def bothFlags (p : Bool → Bool) : Bool := [false, true].all p

/-! ## The repository's test vectors, replayed on the model

The assertions of the #1252 and #1255 tests in `src/deletions.rs`, with `tA` = `v 0`,
`tB` = `v 1`, `tC` = `v 2`, `tX` = `v 9`, `tW` and `tW'` two wide glyphs, and `ctl 0` for
`NUL`. -/

def tA := T.v 0
def tB := T.v 1
def tC := T.v 2
def tX := T.v 9
def tW := T.w 0
def tW' := T.w 1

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
-- an_overwrite_counts_columns_not_characters (#1255)
example : resolveT true [tW, tW', .cr, tA, tB, .lf] = [tA, tB, tW', .lf] := by native_decide
example : resolveT true [tW, tW', .cr, tA, .lf] = [tA, tW', .lf] := by native_decide
example : resolveT false [tA, tW, .bs, .bs, tX] = [tA, tX] := by native_decide
example : resolveT false [tA, tW, .bs, tX] = [tA, tX] := by native_decide
-- a_tab_moves_to_the_next_stop_of_eight (#1255)
example : resolveT true [.tab, tX, .cr, tA, tB, .lf] = [tA, tB, .tab, tX, .lf] := by native_decide
example : resolveT true ((List.range 10).map T.v ++ [.cr, .tab, tX]) =
    (List.range 8).map T.v ++ [tX, T.v 9] := by native_decide
-- a no-cell character at column 0 goes ahead of the line, and a BS there does nothing
example : resolveT false [tA, tB, .bs, .bs, .z 0, .bs] = [.z 0, tA, tB] := by native_decide
example : resolveT true [.z 0, tX, tX, .cr, tA, tB] = [.z 0, tA, tB] := by native_decide

/-! ## Bounded exhaustive checks (`native_decide`, N = 6)

Each is a property #1252 or #1255 claims, over every word of length at most 6, under both
flags. -/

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

/-- Nor does a character that takes no column. -/
theorem t_no_cell_characters_change_no_text :
    allT (fun t => bothFlags fun cr =>
      tSeen (resolveT cr t) == tSeen (resolveT cr (t.filter (fun c => !(c matches .z _))))) = true := by
  native_decide

/-- What a reader sees, with the controls of rule 3 left in place: where they sit among the
cells, because `canonicalize` reads `U+001C`–`U+001F` and `U+1160` as spaces. -/
def tPlaced (t : List T) : List T :=
  t.filter fun
    | .v _ => true
    | .w _ => true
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

/-- A `TAB` after a `BS` overwrites nothing (rule 4): it leaves the glyphs a `TAB` without
the `BS` leaves. Compared as glyphs, because a `TAB` that only moves the cursor inside a line
is not kept, while one at the end of a line is (#1255). -/
theorem t_tab_overwrites_nothing :
    allT (fun t => bothFlags fun cr =>
      tGlyphs (resolveT cr (t ++ [.bs, .tab])) == tGlyphs (resolveT cr (t ++ [.tab]))) = true := by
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
