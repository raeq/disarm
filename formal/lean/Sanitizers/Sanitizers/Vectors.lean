import Sanitizers.Filename
import Sanitizers.LogInjection
import Sanitizers.Encoders
import Sanitizers.EditDistance

/-!
# Documented examples, replayed on the models

Every ASCII example with an exact expected value in the docs, docstrings and unit tests
of the functions modelled here, checked by the kernel (`decide`). Sources:
`docs/user-guide/filenames.md`, `docs/limitations.md`, the `_api.py` docstrings, and the
`src/filename.rs`, `src/log_injection.rs`, `src/encoders.rs` and `src/utils.rs` tests.

The `sanitize_filename` examples are replayed twice: on `sanitize`, the code as found at
`595fbda` (`sf`), and on `sanitizeNow`, the code as it is now (`sn`). The second block
adds the examples #1026, #1048 and #1080 put in the docs and the Rust tests, and the
separators `validate_separator` refuses.
-/

namespace Sanitizers.Vectors

open Filename in
def sf (s : String) (sep := "_") (ml := 255) (p := Platform.universal) (pe := true) : List Char :=
  sanitize s.toList sep.toList ml p pe

example : sf "my<file>:v2.txt" = "my_file_v2.txt".toList := by decide
example : sf "../../../etc/passwd" = "_.etcpasswd".toList := by decide
example : sf "CON.txt" = "_CON.txt".toList := by decide
example : sf "CON.txt" (p := .windows) = "_CON.txt".toList := by decide
example : sf "hello:world" (sep := "-") = "hello-world".toList := by decide
example : sf "my:file?.txt" = "my_file.txt".toList := by decide
example : sf "my:file?.txt" (p := .posix) = "my:file?.txt".toList := by decide
example : sf "long_name.pdf" (ml := 12) = "long_nam.pdf".toList := by decide
example : sf "long_name.pdf" (ml := 12) (pe := false) = "long_name.pd".toList := by decide
example : sf "My Report (final).pdf" = "My_Report_(final).pdf".toList := by decide
example : sf "my<file>.txt" (ml := 100) = "my_file.txt".toList := by decide
example : sf "../etc" = "_etc".toList := by decide
example : sf "..%2Fetc" = "%2Fetc".toList := by decide
example : sf "0*.0" = "0.0".toList := by decide
example : sf "a*.b" = "a.b".toList := by decide
example : sf "a_.b" = "a.b".toList := by decide
example : sf "*.b." = "b".toList := by decide
example : sf "a*.b." = sf "a_.b" := by decide
example : sf "AUX.py" (ml := 7) = "_AUX.py".toList := by decide
example : sf ".bashrc" = "bashrc".toList := by decide
example : sf "." = "_".toList := by decide
example : sf ".." = "_".toList := by decide
example : sf "" = "_".toList := by decide
example : sf "     " = "_".toList := by decide
example : sf "/////" = "_".toList := by decide
example : sf "a:b" (p := .posix) = "a:b".toList := by decide

open Filename in
def snl (l : List Char) (sep := "_") (ml := 255) (p := Platform.universal) (pe := true) :
    List Char :=
  sanitizeNow l sep.toList ml p pe

open Filename in
def sn (s : String) (sep := "_") (ml := 255) (p := Platform.universal) (pe := true) :
    List Char :=
  snl s.toList sep ml p pe

example : sn "my<file>:v2.txt" = "my_file_v2.txt".toList := by decide
example : sn "../../../etc/passwd" = "_.etcpasswd".toList := by decide
example : sn "CON.txt" = "_CON.txt".toList := by decide
example : sn "CON.txt" (p := .windows) = "_CON.txt".toList := by decide
example : sn "hello:world" (sep := "-") = "hello-world".toList := by decide
example : sn "my:file?.txt" = "my_file.txt".toList := by decide
example : sn "my:file?.txt" (p := .posix) = "my:file?.txt".toList := by decide
example : sn "long_name.pdf" (ml := 12) = "long_nam.pdf".toList := by decide
example : sn "long_name.pdf" (ml := 12) (pe := false) = "long_name.pd".toList := by decide
example : sn "My Report (final).pdf" = "My_Report_(final).pdf".toList := by decide
example : sn "my<file>.txt" (ml := 100) = "my_file.txt".toList := by decide
example : sn "../etc" = "_etc".toList := by decide
example : sn "..%2Fetc" = "%2Fetc".toList := by decide
example : sn "0*.0" = "0.0".toList := by decide
example : sn "a*.b" = "a.b".toList := by decide
example : sn "a_.b" = "a.b".toList := by decide
example : sn "*.b." = "b".toList := by decide
example : sn "a*.b." = sn "a_.b" := by decide
example : sn "AUX.py" (ml := 7) = "_AUX.py".toList := by decide
example : sn ".bashrc" = "bashrc".toList := by decide
example : sn "." = "_".toList := by decide
example : sn ".." = "_".toList := by decide
example : sn "" = "_".toList := by decide
example : sn "     " = "_".toList := by decide
example : sn "/////" = "_".toList := by decide
example : sn "a:b" (p := .posix) = "a:b".toList := by decide
example : sn "hello:world" (sep := "") = "helloworld".toList := by decide
example : sn "Dune: Part One" (sep := " ") = "Dune Part One".toList := by decide
example : sn "*.con" = "_con".toList := by decide
example : sn "*.NUL" (p := .windows) = "_NUL".toList := by decide
example : sn "../.con" = "_con".toList := by decide
example : sn "_.con" = "_.con".toList := by decide
example : sn "nul.tar.gz" = "_nul.tar.gz".toList := by decide
example : sn "*.con.tar.gz" (p := .windows) = "_con.tar.gz".toList := by decide
example : sn "/.con" (p := .posix) = "con".toList := by decide
example : sn "con _" (sep := " ") (ml := 4) (pe := false) = "_con".toList := by decide
example : sn "AUX .txt" (sep := " ") (pe := false) = "_AUX .txt".toList := by decide
example : sn "con _.txt" (sep := " ") (ml := 8) = "_con.txt".toList := by decide
example : sn "con _.txt" (sep := " ") (ml := 4) = "_con".toList := by decide
example : sn "_.x.*" = "_.x".toList := by decide
example : sn "ab_cd" (ml := 3) (pe := false) = "ab".toList := by decide
example : sn "a.bcd.txt" (ml := 6) = "a.txt".toList := by decide
example : sn "a. .b" (sep := "") (pe := false) = "a.b".toList := by decide
example : sn ". ./" (sep := "-") (pe := false) = "-".toList := by decide
example : sn "PRN.txt" (ml := 5) = "_.txt".toList := by decide
example : sn "a.*.*.*.*.*.*.*.*.*" (pe := false) = "a".toList := by decide
example : snl (sn "_.x.*") = sn "_.x.*" := by decide
set_option maxRecDepth 10000 in
example : snl (sn "ab_cd" (ml := 3) (pe := false)) (ml := 3) (pe := false) =
    sn "ab_cd" (ml := 3) (pe := false) := by decide
example : snl (sn "a.bcd.txt" (ml := 6)) (ml := 6) = sn "a.bcd.txt" (ml := 6) := by decide
example : snl (sn "*.con") = sn "*.con" := by decide
set_option maxRecDepth 10000 in
example : snl (sn "a.*.*.*.*.*.*.*.*.*" (pe := false)) (pe := false) =
    sn "a.*.*.*.*.*.*.*.*.*" (pe := false) := by decide

open Filename in
example : (["/", "\\", "_ ", "-/"].map String.toList ++ [[Char.ofNat 0], [Char.ofNat 0x202E]]).all
    (fun sep => !sepOK .universal sep) = true := by decide
open Filename in
example : ([":", "*", "?", "\"", "<", ">", "|"].map String.toList).all
    (fun sep => !sepOK .universal sep && !sepOK .windows sep && sepOK .posix sep) = true := by
  decide
open Filename in
example : sepOK .posix "-/".toList = false ∧ sepOK .universal "".toList = true ∧
    sepOK .universal " ".toList = true := by decide

open Log in
example : strip [Char.ofNat 0xFFFD] false ['a', '\r', '\n', 'b', Char.ofNat 0, 'c'] =
    ['a', Char.ofNat 0xFFFD, Char.ofNat 0xFFFD, 'b', Char.ofNat 0xFFFD, 'c'] := by decide
open Log in
example : strip [Char.ofNat 0xFFFD] false (Char.ofNat 0x1B :: "[31mred".toList) =
    Char.ofNat 0xFFFD :: "[31mred".toList := by decide
open Log in
example : strip [Char.ofNat 0xFFFD] true ['a', '\t', 'b'] = ['a', '\t', 'b'] := by decide
open Log in
example : validRep ['\r'] false = false := by decide

open Enc in
example : escapeHtml "<b>a & b</b>".toList = "&lt;b&gt;a &amp; b&lt;/b&gt;".toList := by decide
open Enc in
example : escapeHtml "it's".toList = "it&#x27;s".toList := by decide
open Enc in
example : escapeHtml "&amp;".toList = "&amp;amp;".toList := by decide

open Enc in
def pe (c : Component) (s : String) : List Nat := pctEncode c (s.toList.map Char.toNat)

open Enc in
example : pe .query "a b&c" = "a%20b%26c".toList.map Char.toNat := by decide
open Enc in
example : pe .form "a b&c" = "a+b%26c".toList.map Char.toNat := by decide
open Enc in
example : pe .segment "a/b" = "a%2Fb".toList.map Char.toNat := by decide
open Enc in
example : pe .path "a/b" = "a/b".toList.map Char.toNat := by decide
open Enc in
example : pe .query "a&b=c+d" = "a%26b%3Dc%2Bd".toList.map Char.toNat := by decide
open Enc in
example : pe .form "a b+c" = "a+b%2Bc".toList.map Char.toNat := by decide
open Enc in
example : pctEncode .query [0xC3, 0xA9] = "%C3%A9".toList.map Char.toNat := by decide

open Dist in
example : dp "paypa1".toList "paypal".toList = 1 := by decide
open Dist in
example : dp "stripe".toList "stripe".toList = 0 := by decide
open Dist in
example : dp "xx".toList "paypal".toList = 6 := by decide
open Dist in
example : dp "kitten".toList "sitting".toList = 3 := by decide
open Dist in
example : dp "".toList "abc".toList = 3 := by decide
open Dist in
example : nearest "paypa1".toList (["paypal", "stripe", "admin"].map String.toList) 1 =
    some ("paypal".toList, 1) := by decide
open Dist in
example : nearest "admin".toList (["paypal", "stripe", "admin"].map String.toList) 1 =
    some ("admin".toList, 0) := by decide
open Dist in
set_option maxRecDepth 10000 in
example : nearest "something-else".toList (["paypal", "stripe", "admin"].map String.toList) 1 =
    none := by decide

end Sanitizers.Vectors
