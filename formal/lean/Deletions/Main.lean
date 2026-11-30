import Deletions.Model
import Deletions.Terminal

/-!
Differential-test driver. Reads one case per line on stdin:

    <flag> <tok> <tok> ...

where `<flag>` is `0` (`cr = false`) or `1` (`cr = true`) and each token is `B` (BS),
`D` (DEL), `R` (CR), `L` (LF), `T` (TAB), `v<n>`, `w<n>` (a glyph of two columns, #1255),
`z<n>`, `c<n>` (a control of #1252's rule 3) or `n<n>` (a `brk`). Prints, per case, the output of `resolve`, of `resolveFixed` and of the
terminal model `resolveT`, as tokens, separated by ` | `. The two `bec93cf` models have no
`TAB`, control or wide class, so they read `T`, `c<n>` and `w<n>` as cell characters, as
that code did.
`scripts/difftest.py` maps each side to concrete characters and compares `resolveT` with the
real library.
-/

open Deletions

def parseTok (s : String) : Option C :=
  match s.toList with
  | ['B'] => some .bs
  | ['D'] => some .del
  | ['R'] => some .cr
  | ['L'] => some .lf
  | 'v' :: n => (String.ofList n).toNat?.map C.v
  | 'z' :: n => (String.ofList n).toNat?.map C.z
  | 'n' :: n => (String.ofList n).toNat?.map C.brk
  | ['T'] => some (.v 1000)
  | 'c' :: n => (String.ofList n).toNat?.map (fun i => C.v (2000 + i))
  | 'w' :: n => (String.ofList n).toNat?.map (fun i => C.v (3000 + i))
  | _ => none

def parseT (s : String) : Option T :=
  match s.toList with
  | ['B'] => some .bs
  | ['D'] => some .del
  | ['R'] => some .cr
  | ['L'] => some .lf
  | ['T'] => some .tab
  | 'v' :: n => (String.ofList n).toNat?.map T.v
  | 'w' :: n => (String.ofList n).toNat?.map T.w
  | 'z' :: n => (String.ofList n).toNat?.map T.z
  | 'c' :: n => (String.ofList n).toNat?.map T.ctl
  | 'n' :: n => (String.ofList n).toNat?.map T.brk
  | _ => none

def showTok : C → String
  | .bs => "B"
  | .del => "D"
  | .cr => "R"
  | .lf => "L"
  | .v n =>
    if n == 1000 then "T" else if n ≥ 3000 then s!"w{n - 3000}"
    else if n ≥ 2000 then s!"c{n - 2000}" else s!"v{n}"
  | .z n => s!"z{n}"
  | .brk n => s!"n{n}"

def showList (l : List C) : String := " ".intercalate (l.map showTok)

def showT : T → String
  | .bs => "B"
  | .del => "D"
  | .cr => "R"
  | .lf => "L"
  | .tab => "T"
  | .v n => s!"v{n}"
  | .w n => s!"w{n}"
  | .z n => s!"z{n}"
  | .ctl n => s!"c{n}"
  | .brk n => s!"n{n}"

def showListT (l : List T) : String := " ".intercalate (l.map showT)

partial def loop (h : IO.FS.Stream) (o : IO.FS.Stream) : IO Unit := do
  let line ← h.getLine
  if line.isEmpty then return
  let ws := (line.trimAscii.toString.splitOn " ").filter (· ≠ "")
  match ws with
  | [] => o.putStrLn "ERR empty"
  | f :: toks =>
    let cr := f == "1"
    match toks.mapM parseTok, toks.mapM parseT with
    | some t, some u =>
      o.putStrLn s!"{showList (resolve cr t)} | {showList (resolveFixed cr t)} | {showListT (resolveT cr u)}"
    | _, _ => o.putStrLn "ERR parse"
  loop h o

def main : IO Unit := do
  let i ← IO.getStdin
  let o ← IO.getStdout
  loop i o
