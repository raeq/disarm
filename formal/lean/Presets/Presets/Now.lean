import Presets.Fixes

/-!
# The library as it is now

`Steps.lean`, `Pipelines.lean` and `Fixes.lean` describe the code at `595fbda`, and
`Findings.lean` and `Bounded.lean` state facts about that code, so none of them changes when
the library does. This file models the presets, key builders and profiles as the library runs
them now, and `scripts/difftest.py` compares the library with these (#1288). Each `...Now`
definition sits beside the `595fbda` one it replaces, which it reuses wherever the code has
not moved. What moved:

* **The maps.** These read `Tables.lean`, which `gen_tables.py` writes from the library it is
  run against; the `595fbda` model reads the frozen `Tables595.lean`. `|` left the three
  confusable maps for `skeleton_key`'s prototype fold (#1236), which now folds it to `l`.
* **The fixes.** The fixes for Findings 1 to 4 and 8 as they shipped: `skeleton_key`'s
  strips run before NFKC and its loop closes with NFKC (#1024); `search_key` and `sort_key`
  iterate under a digit policy, and every named profile iterates its pass (#1029);
  `strip_obfuscation`, `ml_normalize`, `search_key` and `catalog_key` end in
  `NfcIfNonAscii` (#1029); `canonicalize` caps the marks again after the fold (#1072).
* **The deletion resolver** draws what a terminal draws, in columns: `BS` moves the cursor,
  the next glyph overwrites, `DEL` and the controls no display draws change nothing, and
  `TAB` moves to the next stop of eight (#1252, #1255). `llm_guardrail` and `rag_ingest` no
  longer run it (#1252).
* **The marks.** The cap and the repeat drop count per base and per class, and a class-0
  mark (`U+034F`, `U+FE0F`) neither counts nor resets the count (Z1 of `formal/lean/Text`,
  #1034).
* **`strip_format`** keeps a presentation selector only after a base Unicode registers it for
  (#1135), read past the controls and zero-width characters the preset removes later
  (#1273).

The keycap rules of #1158, #1273, #1280 to #1282 and #1285 read `U+20E3`, which is not in
the domain, so on these words the comparison policy is the plain filter of `595fbda`.
-/

namespace Presets

/-! ## The current maps -/

def confTNow : Pol -> Nat -> Option (List Nat)
  | .numeric => conf_numeric
  | .tr39 => conf_tr39
  | .preserve => conf_preserve

def foldCaseNow (s : Str) : Str := s.flatMap (lk foldT)
def confPassNow (p : Pol) (s : Str) : Str := s.flatMap (lk (confTNow p))
def confNfcFPNow (p : Pol) (s : Str) : Str := confNormLoopWith (confPassNow p) nfc iters s false
def confPublicNow (p : Pol) (s : Str) : Str := confPublicWith (confPassNow p) s
def policyPreFoldNow (p : Pol) (s : Str) : Str := if p == .numeric then s else confPublicNow p s
def translitPreserveNow (s : Str) : Str := translitWithT translitP translitI true s
def translitIgnoreNow (s : Str) : Str := translitWithT translitP translitI false s
def translitPreservingLatinNow (s : Str) : Str := translitPreservingLatinAux translitPreserveNow [] s

/-- `prototype_fold_into` (confusables.rs): `I` and, since #1236, `|` to `l`; under `tr39`
`1` to `l` and `0` to `O`; `"` to two apostrophes and the backtick to one. -/
def prototypeFoldNow (p : Pol) (s : Str) : Str :=
  s.flatMap fun c =>
    if c == 0x49 || c == 0x7C then [0x6C]
    else if p == .tr39 && c == 0x31 then [0x6C]
    else if p == .tr39 && c == 0x30 then [0x4F]
    else if c == 0x22 then [0x27, 0x27]
    else if c == 0x60 then [0x27]
    else [c]

/-! ## The deletion resolver (`resolve_deletions_into`, deletions.rs, #1252, #1255)

`formal/lean/Deletions/Deletions/Terminal.lean` models the same loop over a token alphabet
(`resolveT`); this is that model over code points, with the clusters and their columns read
from the generated tables. `CR`, `U+1160` and the noncharacters are not in the domain, so the
branches for them are left out. -/

/-- No cluster break between `a` and `b` (GB3 to GB9b): where `crate::grapheme::clusters`
splits, on the domain. `gen_tables.py` checks it against the segmenter on every pair. -/
def gcbJoin (a b : Nat) : Bool :=
  if gcbControl a || gcbControl b then false
  else if gcbExtend b then true
  else if gcbL a then gcbL b || gcbV b || gcbLV b || gcbLVT b
  else if gcbLV a || gcbV a then gcbV b || gcbT b
  else if gcbLVT a || gcbT a then gcbT b
  else false

/-- `cur` is the cluster so far, reversed, and `prev` its last code point. -/
def clustersAux : Str -> Nat -> Str -> List Str
  | cur, _, [] => [cur.reverse]
  | cur, prev, c :: cs =>
    if gcbJoin prev c then clustersAux (c :: cur) c cs else cur.reverse :: clustersAux [c] c cs

def clusters : Str -> List Str
  | [] => []
  | c :: cs => clustersAux [c] c cs

/-- `grapheme_width` of one code point. -/
def cols1 (c : Nat) : Nat := if cols0 c then 0 else if cols2 c then 2 else 1

/-- `cluster_columns` (deletions.rs): `crate::width`'s width of the composed cluster, which is
its base's, or two for a base of one column that a VS16 widens. `gen_tables.py` checks this
against `grapheme_width` on every cluster of at most three code points. -/
def clusterCols (cl : Str) : Nat :=
  match nfc cl with
  | [] => 0
  | b :: rest =>
    if cols1 b == 0 then 0
    else if rest.contains 0xFE0F && vs16Wide b then 2
    else cols1 b

/-- One column of the line (`Slot`): the column a cell starts in, with its text, or a further
column of the cell to its left. An emptied cell is `start []`. -/
inductive Slot where
  | start (c : Str)
  | cont
  deriving DecidableEq, Repr, Inhabited

/-- The loop state: `out`, the line, the cursor, and the no-column characters met at column 0. -/
structure RSt where
  out : Str := []
  line : List Slot := []
  col : Nat := 0
  lead : Str := []

/-- `next_tab_stop`. -/
def nextStop (c : Nat) : Nat := (c / 8 + 1) * 8

/-- `Line::start_of`. -/
def startOf (l : List Slot) : Nat → Nat
  | 0 => 0
  | c + 1 => if l.getD (c + 1) (.start []) == .cont then startOf l c else c + 1

/-- `Line::end_of`. -/
def endOf (l : List Slot) (s : Nat) : Nat :=
  s + 1 + ((l.drop (s + 1)).takeWhile (· == .cont)).length

def setRange (l : List Slot) (a b : Nat) (x : Slot) : List Slot :=
  l.mapIdx fun i y => if a ≤ i && i < b then x else y

/-- `Line::push_cell`'s slots. -/
def cells (c : Str) (width : Nat) : List Slot := .start c :: List.replicate (width - 1) .cont

/-- `Line::pad_to`, with fuel: each step adds at least one column. -/
def padGo (col : Nat) : Nat → List Slot → List Slot
  | 0, l => l
  | n + 1, l =>
    if col ≤ l.length then l
    else if nextStop l.length ≤ col then
      padGo col n (l ++ cells [0x9] (nextStop l.length - l.length))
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
        | .start (0x9 :: _) => true
        | _ => false
      let l := setRange l s e (.start [])
      let l := if tab && to < e then setRange (l.set to (.start [0x9])) (to + 1) e .cont else l
      clearGo to n e l
    else l

/-- `Line::write`: a cluster of `w` columns overwrites at the cursor. -/
def writeR (s : RSt) (cl : Str) (w : Nat) : RSt :=
  let first := s.col
  let last := s.col + w
  let l := clearGo last w first (padTo s.line first)
  let l := if first < l.length then l.set first (.start cl) else l ++ [.start cl]
  let l := (List.range (last - first - 1)).foldl
    (fun acc k => if first + 1 + k < acc.length then acc.set (first + 1 + k) .cont
      else acc ++ [.cont]) l
  { s with line := l, col := last }

/-- `Line::attach`: a cluster of no columns joins the cell before the cursor, or the lead at
column 0. -/
def attachR (s : RSt) (cl : Str) : RSt :=
  if s.col == 0 || s.line.isEmpty then { s with lead := s.lead ++ cl }
  else
    let st := startOf s.line (min (s.col - 1) (s.line.length - 1))
    { s with line := s.line.modify st fun
        | .start c => .start (c ++ cl)
        | .cont => .cont }

/-- `Line::attach_last`: a control no display draws joins the line's last cell. -/
def attachLastR (s : RSt) (cl : Str) : RSt :=
  if s.line.isEmpty then { s with lead := s.lead ++ cl }
  else
    let st := startOf s.line (s.line.length - 1)
    { s with line := s.line.modify st fun
        | .start c => .start (c ++ cl)
        | .cont => .cont }

/-- `Line::tab`. -/
def tabR (s : RSt) : RSt :=
  let stop := nextStop s.col
  if s.line.length ≤ s.col then
    { s with line := padTo s.line s.col ++ cells [0x9] (stop - s.col), col := stop }
  else { s with col := stop }

def flatSlots (l : List Slot) : Str := l.flatMap fun
  | .start c => c
  | .cont => []

/-- One character of a control cluster. -/
def ctrlStepR (s : RSt) (ch : Nat) : RSt :=
  if ch == 0x7F then s
  else if ch == 0x8 then { s with col := s.col - 1 }
  else if isLineBreak ch then
    { out := s.out ++ s.lead ++ flatSlots s.line ++ [ch], line := [], col := 0, lead := [] }
  else if ch == 0x9 then tabR s
  else attachLastR s [ch]

def clusterStepR (s : RSt) (cl : Str) : RSt :=
  match cl with
  | [] => s
  | first :: _ =>
    if isControl first || isLineBreak first then cl.foldl ctrlStepR s
    else
      let w := clusterCols cl
      if w == 0 then attachR s cl else writeR s cl w

def resolveDeletionsNow (s : Str) : Str :=
  if s.any (fun c => c == 0x8 || c == 0x7F) then
    let st := (clusters s).foldl clusterStepR {}
    st.out ++ st.lead ++ flatSlots st.line
  else s

/-! ## Marks (zalgo.rs, Z1, #1034) -/

/-- One more mark of class `cl` on the base: the tally after, and the new count. -/
def bumpTally : List (Nat × Nat) -> Nat -> List (Nat × Nat) × Nat
  | [], cl => ([(cl, 1)], 1)
  | (c, n) :: rest, cl =>
    if c == cl then ((c, n + 1) :: rest, n + 1)
    else
      let (r, k) := bumpTally rest cl
      ((c, n) :: r, k)

structure ZNow where
  out : Str := []   -- reversed
  tally : List (Nat × Nat) := []
  base : Option Nat := none
  negKept : Bool := false
  over : Bool := false

/-- `MarkTally::admit`: the first negation overlay on a symbol is kept and not counted; a
non-mark starts a new base; a class-0 mark neither counts nor resets the tally unless the cap
is 0; any other mark is kept while its class's count on the base is within the cap. -/
def admitNow (cap : Nat) (s : ZNow) (ch : Nat) : ZNow :=
  if !s.negKept && isNegationOf ch s.base then { s with negKept := true, out := ch :: s.out }
  else if !isMark ch then { s with tally := [], base := some ch, negKept := false, out := ch :: s.out }
  else
    let cl := ccc ch
    if cl == 0 && cap > 0 then { s with out := ch :: s.out }
    else
      let (t, n) := bumpTally s.tally cl
      if n <= cap then { s with tally := t, out := ch :: s.out } else { s with tally := t, over := true }

/-- `exceeds_combining_run`, over the NFD. -/
def exceedsRunNow (thr : Nat) (s : Str) : Bool := ((nfd s).foldl (admitNow thr) {}).over

/-- `strip_zalgo_into`. -/
def zalgoNow (cap : Nat) (s : Str) : Str :=
  if isAscii s then s
  else if !exceedsRunNow cap s then nfc s
  else nfc ((nfd s).foldl (admitNow cap) {}).out.reverse

/-- `Step::ZalgoIfOver` (#1072). -/
def zalgoIfOverNow (cap : Nat) (s : Str) : Str := if exceedsRunNow cap s then zalgoNow cap s else s

/-- `RepeatTracker::repeats`: a non-mark ends the base, a class-0 mark is transparent, and a
stacking mark equal to the one before it on the base repeats. The flag records a repeat. -/
def repeatStep (s : Str × Option Nat × Bool) (ch : Nat) : Str × Option Nat × Bool :=
  let (o, prev, hit) := s
  if !isMark ch then (ch :: o, none, hit)
  else if ccc ch == 0 then (ch :: o, prev, hit)
  else if prev == some ch then (o, prev, true)
  else (ch :: o, some ch, hit)

/-- `drop_repeated_marks_into`: unchanged when nothing repeats, else NFD, drop, NFC. -/
def dropRepeatedMarksNow (s : Str) : Str :=
  let (o, _, hit) := (nfd s).foldl repeatStep ([], none, false)
  if hit then nfc o.reverse else s

/-! ## `strip_invisible_classes_into` under `RENDERING_STRIP` (#1135, #1273) -/

/-- `removed_by_every_preset`: the controls `StripControl` takes and the zero-width set. -/
def removedByEveryPreset (c : Nat) : Bool := (isControl c && !isFoldWs c) || isZeroWidth c

/-- Keep the PUA, and keep `U+FE0E` or `U+FE0F` only after a base registered for it: the last
character written that the preset does not remove later. `acc` is the output, reversed. -/
def stripInvisibleRenderNowAux : Str -> Str -> Str
  | acc, [] => acc.reverse
  | acc, c :: cs =>
    if isTag c || c == 0x34F || isNonchar c || isDIF c then stripInvisibleRenderNowAux acc cs
    else if isVS c then
      let keep := (c == 0xFE0E || c == 0xFE0F) &&
        (match acc.find? (fun d => !removedByEveryPreset d) with
         | some b => isRegisteredVariation b c
         | none => false)
      if keep then stripInvisibleRenderNowAux (c :: acc) cs else stripInvisibleRenderNowAux acc cs
    else stripInvisibleRenderNowAux (c :: acc) cs

def stripInvisibleRenderNow (s : Str) : Str := stripInvisibleRenderNowAux [] s

/-! ## The steps and the fast-path guard -/

def Base.applyNow (p : Pol) : Base -> Str -> Str
  | .resolveDeletions, s => Presets.resolveDeletionsNow s
  | .nfkc, s => Presets.nfkc s
  | .nfc, s => Presets.nfc s
  | .nfcIfNonAscii, s => if Presets.isAscii s then s else Presets.nfc s
  | .stripBidi, s => Presets.stripBidi s
  | .stripInvisible .comparison, s => Presets.stripInvisibleCmp s
  | .stripInvisible .rendering, s => Presets.stripInvisibleRenderNow s
  | .stripControl, s => Presets.stripControl s
  | .stripZeroWidth, s => Presets.stripZeroWidth s
  | .collapseWs, s => Presets.collapseWs s
  | .zalgo cap, s => Presets.zalgoNow cap s
  | .zalgoIfOver cap, s => Presets.zalgoIfOverNow cap s
  | .dropRepeatedMarks, s => Presets.dropRepeatedMarksNow s
  | .foldCase, s => Presets.foldCaseNow s
  | .stripAccents, s => Presets.stripAccents s
  | .translitPreserve, s => Presets.translitPreserveNow s
  | .translitPreservingLatin, s => Presets.translitPreservingLatinNow s
  | .confusablesCtx, s => Presets.confPassNow p s
  | .policyPreFold, s => Presets.policyPreFoldNow p s
  | .confNfcFP, s => Presets.confNfcFPNow p s
  | .confMarkFP, s => Presets.confNfcFPNow p s
  | .prototypeFold, s => Presets.prototypeFoldNow p s
  | .demojize, s => s

def applyBasesNow (p : Pol) (bs : List Base) (s : Str) : Str :=
  bs.foldl (fun acc b => b.applyNow p acc) s

def Step.applyNow (p : Pol) : Step -> Str -> Str
  | .base b, s => b.applyNow p s
  | .fixedPoint inner, s => Presets.fixedPoint (applyBasesNow p inner) s

def applyStepsNow (p : Pol) (ss : List Step) (s : Str) : Str :=
  ss.foldl (fun acc st => st.applyNow p acc) s

/-- `acts_on_nonascii` (guard.rs), reading the current maps. -/
def actsOnNonasciiNow (c : Nat) (m : Mask) : Bool :=
  m.transliterate
  || (m.marks && isMark c)
  || (m.controls && isControl c && !isFoldWs c)
  || (m.collapseWs && (isFoldWs c || isBlankRender c))
  || (m.bidi && isBidiOrFormat c)
  || (m.zeroWidth && isZeroWidth c)
  || (m.invisible && (isTag c || isVS c || isNonchar c || isPUA c || isDIF c || c == 0x34F))
  || (m.foldCase && (foldT c).isSome)
  || (m.confusables && (conf_numeric c).isSome)
  || (m.nfkc && (isConjoiningJamo c || nfkcChanges c))
  || (m.stripAccents && decomposesToMark c)
  || (match m.zalgoCap with
      | some cap => nfdMarkRunExceeds c cap
      | none => false)

/-- `classify` (guard.rs). Two changes since `595fbda`: the ASCII confusable sources are the
current map's (none since #1236), and the prototype fold acts on `"`, the backtick and `|`. -/
def classifyNow (m : Mask) (s : Str) : Guard :=
  let n := s.length
  let r := (s.zipIdx).foldl (fun (acc : Option Guard × Bool × Bool) (b, i) =>
    let (res, prevSpace, sawWs) := acc
    match res with
    | some _ => acc
    | none =>
      if b < 0x80 then
        if (m.controls && isRemovedControl b) || (m.foldCase && 0x41 <= b && b <= 0x5A)
            || (m.confusables && (conf_numeric b).isSome)
            || (m.prototype && (b == 0x49 || b == 0x30 || b == 0x31 || b == 0x22 || b == 0x60
                || b == 0x7C)) then
          (some .actionable, prevSpace, sawWs)
        else if m.collapseWs && isAsciiFoldWs b && b != 0x20 then (none, false, true)
        else if m.collapseWs && b == 0x20 then
          (none, true, sawWs || i == 0 || i + 1 == n || prevSpace)
        else (none, false, sawWs)
      else if actsOnNonasciiNow b m then (some .actionable, prevSpace, sawWs)
      else (none, false, sawWs)) (none, false, false)
  match r.1 with
  | some g => g
  | none => if r.2.2 then .whitespaceOnly else .inert

/-- `run_static`. -/
def runGuardedNow (ss : List Step) (p : Pol) (s : Str) : Str :=
  if p == .numeric then
    match classifyNow (forSteps ss) s with
    | .inert => s
    | .whitespaceOnly => collapseWs s
    | .actionable => applyStepsNow p ss s
  else applyStepsNow p ss s

/-- `run_static_policy_fixed` (#1029): under a digit policy, the builder again until its
output stops changing. -/
def runPolicyFixedNow (ss : List Step) (p : Pol) (s : Str) : Str :=
  let first := runGuardedNow ss p s
  if p == .numeric then first else fixLoop (applyStepsNow p ss) iters first

/-! ## The presets, in executed order -/

def canonicalizeNowSteps : List Step := canonicalizeFixedSteps
def canonicalizeStrictNowSteps : List Step := canonicalizeStrictSteps
def stripObfuscationNowSteps : List Step := stripObfuscationSteps ++ [.base .nfcIfNonAscii]
def searchKeyNowSteps : List Step := searchKeySteps ++ [.base .nfcIfNonAscii]
def catalogKeyNowSteps : List Step := catalogKeySteps ++ [.base .nfcIfNonAscii]
def sortKeyNowSteps : List Step := sortKeySteps

/-- No `PolicyPreFold`; the strips before `NFKC`; the loop closes with `NFKC` (#1024). -/
def skeletonKeyNowSteps : List Step :=
  [.base .resolveDeletions, .base .stripBidi, .base (Base.stripInvisible .comparison),
   .base .stripControl, .base .stripZeroWidth, .base .nfkc, .base .confusablesCtx,
   .base .prototypeFold, .fixedPoint [.foldCase, .confusablesCtx, .nfkc], .base .collapseWs]

def mlNormalizeNowSteps (fold : Bool) : List Step := mlNormalizeSteps fold ++ [.base .nfcIfNonAscii]

def canonicalizeNow (p : Pol) := runGuardedNow canonicalizeNowSteps p
def canonicalizeStrictNow (p : Pol) := runGuardedNow canonicalizeStrictNowSteps p
def stripObfuscationNow (p : Pol) := runGuardedNow stripObfuscationNowSteps p
def searchKeyNow (p : Pol) := runPolicyFixedNow searchKeyNowSteps p
def catalogKeyNow (p : Pol) := runGuardedNow catalogKeyNowSteps p
def sortKeyNow (p : Pol) := runPolicyFixedNow sortKeyNowSteps p
def skeletonKeyNow (p : Pol) := runGuardedNow skeletonKeyNowSteps p
def stripFormatNow := runGuardedNow stripFormatSteps .numeric
def mlNormalizeNow (fold : Bool) := runGuardedNow (mlNormalizeNowSteps fold) .numeric

/-! ## Profiles -/

def PStep.applyNow (p : Pol) : PStep -> Str -> Str
  | .resolveDeletions, s => Presets.resolveDeletionsNow s
  | .normalize, s => Presets.nfkc s
  | .stripZalgo cap, s => Presets.zalgoNow cap s
  | .stripBidi, s => Presets.stripBidi s
  | .stripPlane14, s => s
  | .demojize, s => s
  | .stripAccents, s => Presets.stripAccents s
  | .transliterate, s => Presets.translitIgnoreNow s
  | .confusables, s => confNormLoopWith (Presets.confPassNow p) Presets.nfkc iters s false
  | .foldCase, s => Presets.foldCaseNow s
  | .confusablesPost, s => confNormLoopWith (Presets.confPassNow p) Presets.nfkc iters s false
  | .foldCasePost, s => Presets.foldCaseNow s
  | .stripControl, s => Presets.stripControl s
  | .stripZeroWidth, s => Presets.stripZeroWidth s
  | .stripPua, s => Presets.stripPua s
  | .collapseWs, s => Presets.collapseWs s

def runProfileNow (p : Pol) (ss : List PStep) (s : Str) : Str :=
  ss.foldl (fun acc st => st.applyNow p acc) s

/-- `llm_guardrail` and `rag_ingest` return text a person reviews where a `BS` draws nothing,
so they no longer resolve deletions (#1252). -/
def profileStepsNow (name : String) : List PStep :=
  if name == "llm_guardrail" || name == "rag_ingest" then
    (profileSteps name).filter (· != .resolveDeletions)
  else profileSteps name

/-- `Pipeline::process` for a named profile (#1029): one pass, and when it changed the text,
more until the output stops changing. -/
def processNow (f : Str -> Str) (s : Str) : Str :=
  let once := f s
  if once == s then once else fixLoop f iters once

def profileNow (name : String) (p : Pol := .numeric) : Str -> Str :=
  processNow (runProfileNow p (profileStepsNow name))

/-! ## The surfaces the differential test compares -/

def surfacesNow : List (String × (Str -> Str)) :=
  (pols.flatMap fun (n, p) =>
    [ ("canonicalize@" ++ n, canonicalizeNow p),
      ("canonicalize_strict@" ++ n, canonicalizeStrictNow p),
      ("strip_obfuscation@" ++ n, stripObfuscationNow p),
      ("search_key@" ++ n, searchKeyNow p),
      ("catalog_key@" ++ n, catalogKeyNow p),
      ("sort_key@" ++ n, sortKeyNow p),
      ("skeleton_key@" ++ n, skeletonKeyNow p) ]) ++
  [ ("strip_format", stripFormatNow),
    ("ml_normalize", mlNormalizeNow true),
    ("ml_normalize@nofold", mlNormalizeNow false) ] ++
  (profileNames.map fun n => ("profile:" ++ n, profileNow n)) ++
  [ ("profile:llm_guardrail@tr39", profileNow "llm_guardrail" .tr39),
    ("profile:normalize_web_input@tr39", profileNow "normalize_web_input" .tr39),
    ("profile:library_catalog_key_eu@tr39", profileNow "library_catalog_key_eu" .tr39) ] ++
  [ ("step:nfc", nfc), ("step:nfkc", nfkc), ("step:nfd", nfd),
    ("step:fold_case", foldCaseNow), ("step:strip_accents", stripAccents),
    ("step:strip_bidi", stripBidi), ("step:strip_zero_width", stripZeroWidth),
    ("step:strip_control", stripControl), ("step:collapse_ws", collapseWs),
    ("step:zalgo3", zalgoNow 3), ("step:zalgo0", zalgoNow 0), ("step:strip_pua", stripPua),
    ("step:conf_public@numeric", confPublicNow .numeric),
    ("step:conf_public@tr39", confPublicNow .tr39),
    ("step:resolve_deletions", resolveDeletionsNow),
    ("step:translit_preserve", translitPreserveNow), ("step:translit_ignore", translitIgnoreNow) ]

end Presets
