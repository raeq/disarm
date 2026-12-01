import Sanitizers.Enumerate

/-!
`lake exe explore`: for each bounded check, the number of grid cases that fail its
predicate and the first one. Every check `Bounded.lean` proves prints `0`; the checks it
does not prove (the failures of the model as found at `595fbda`) print their first
counterexample. The `now` lines are the model of the code as it is now.
-/

open Sanitizers

def str (l : List Char) : String := (repr (String.ofList l)).pretty

def report {α : Type} (name : String) (xs : List α) (p : α → Bool) (show_ : α → String) : IO Unit := do
  let bad := xs.filter (fun x => !p x)
  IO.println s!"{name}: {bad.length} of {xs.length} fail"
  match bad.head? with
  | some x => IO.println s!"    first: {show_ x}"
  | none => pure ()

def showF (c : Filename.Case) : String :=
  s!"text={str c.w} sep={str c.sep} max_length={c.ml} platform={repr c.p} preserve={c.pe} -> now {str (Filename.now c)}, as found {str (Filename.found c)}, fixed {str (Filename.fixed c)}, fixed again {str (Filename.sanitizeFixed (Filename.fixed c) c.sep c.ml c.p c.pe)}"

/-- How many grid cases need each number of passes to settle, the confirming one included,
so never fewer than 2. -/
def passCounts (fg : List Filename.Case) : IO Unit := do
  let ps := fg.map Filename.passes
  let none_ := (ps.filter Option.isNone).length
  let counts := ((List.range (Filename.maxPasses + 1)).drop 2).map fun k =>
    s!"{k}: {(ps.filter (· == some k)).length}"
  IO.println s!"filename now, passes to settle (the confirming one included): {", ".intercalate counts}; past MAX_PASSES: {none_}"

def main (args : List String) : IO Unit := do
  let n := (args.head? >>= String.toNat?).getD 5
  let fg := Filename.grid n
  report "filename now P1-P8" fg (fun c => Filename.outOK c (Filename.now c)) showF
  report "filename now P9" fg Filename.nowIdem showF
  passCounts fg
  report "filename fixed P1-P8" fg Filename.fixedSafe showF
  report "filename fixed P9" fg Filename.fixedIdem showF
  report "filename as found P1-P8 (sep _, no truncation, stem non-empty)" fg Filename.foundSafeDefault showF
  report "filename as found P1-P8" fg (fun c => Filename.outOK c (Filename.found c)) showF
  report "filename as found P9" fg Filename.foundIdem showF
  report "filename as found P9, max_length = 0" fg (fun c => c.ml != 0 || Filename.foundIdem c) showF
  report "filename fixed P9, max_length = 0" fg Filename.fixedIdemNoTrunc showF
  if args.length > 1 then return
  report "dp = lev" Dist.pairs Dist.dpIsLev (fun x => s!"{str x.1} {str x.2}")
