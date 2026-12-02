# Formal model of the output sanitizers and encoders (Lean 4)

Lean 4 models of `sanitize_filename` (`src/filename.rs`), `strip_log_injection`
(`src/log_injection.rs`), `escape_html` and `percent_encode` (`src/encoders.rs`), and
`edit_distance` / `nearest_match` (`src/utils.rs`, `src/api/safety.rs`). The models were
validated against the library at `595fbda` by differential testing; the postconditions
the code and docs claim are then proved about them, generally where possible and bounded
exhaustively otherwise. Every failed property was cut down to a minimal input and
reproduced on the library, through Python and through the Rust core.

#1026, #1048 and #1080 have since changed `sanitize_filename`, so `Filename.lean` carries
a second model beside the one written at `595fbda`: `sanitizeNow`, the code as it is now.
The differential test compares the library with it, and the filename properties are
proved about it again. The model as found (`sanitize`) stays as it was, because the
findings are stated on it. The other three models still agree with the library as they
are.

The parts that rest on Unicode tables (`is_suspicious_hostname`, `decode_to_utf8`,
reverse transliteration) are not modelled. They were swept directly against the library
instead: every Unicode scalar alone and embedded, plus the targeted grids below.

Written against `main` at `595fbda`. Line numbers (`L326`) refer to that commit, except in
the `sanitizeNow` section of `Filename.lean` and the table of its changes below, which cite
`src/filename.rs` as #1080 (`4d86f839`) left it; nothing has changed that file since. The
toolchain is core Lean 4.36.0 only, with no Mathlib.

## Layout

| File | Contents |
|---|---|
| `Sanitizers/Filename.lean` | `sanitize_filename`, branch by branch: the code as found at `595fbda` (`sanitize`), the proposed fix (`sanitizeFixed`), and the code as it is now (`sanitizeNow`). |
| `Sanitizers/LogInjection.lean`, `Sanitizers/Encoders.lean`, `Sanitizers/EditDistance.lean` | The other three, and the decoders the encoders are checked against. |
| `Sanitizers/Lists.lean` | List lemmas. |
| `Sanitizers/FilenameProofs.lean`, `EncoderProofs.lean` | General theorems (induction). |
| `Sanitizers/Enumerate.lean`, `Sanitizers/Bounded.lean` | Grids and predicates; the bounded exhaustive theorems (`native_decide`). |
| `Sanitizers/Findings.lean` | The failed properties as minimal counterexamples, checked by the kernel (`decide`), with the fixed model's answer beside each, and what the library returns for the same inputs now. |
| `Sanitizers/Vectors.lean` | 102 documented examples (docs, docstrings, unit tests) replayed on the models (`decide`). |
| `Sanitizers/Axioms.lean` | `#print axioms` for the headline theorems (not in the default build). |
| `Main.lean`, `scripts/difftest.py` | The differential test. |
| `Explore.lean` | `lake exe explore 5`: per grid, how many cases fail each property, and the first; and how many passes the code as it is now runs per case. |
| `scripts/sweep_filename.py`, `sweep_misc.py` | Direct sweeps of the library, no model. |
| `scripts/repro.py`, `scripts/repro.rs` | Every finding, on the Python binding and on the Rust core; `repro.py` says which still reproduce. |
| `scripts/escape_nonascii.py` | Rewrites non-ASCII in a script as escapes (the repository rejects literal invisibles). |

## The properties

Collected from the docstrings, `docs/` (including `docs/security/` and
`docs/limitations.md`), `THREAT_MODEL.md`, the Rust doc comments and the unit tests.

| Id | Property | Source |
|---|---|---|
| P1 | `sanitize_filename` never returns `""` | #485, `finalize_name` doc, `empty_input_never_returns_empty` |
| P2 | ... never `"."` or `".."` | #487, `never_returns_directory_reference` |
| P3 | ... no character illegal on the platform (`/ \ : * ? " < > \|` NUL; POSIX `/` NUL) | docstring, `docs/user-guide/filenames.md` table |
| P4 | ... no control character | `attacker_battery_all_safe` |
| P6 | ... no leading dot or space, no trailing dot or space | #485/#487, `finalize_name` doc |
| P7 | ... at most `max_length` bytes | docstring |
| P8 | universal/windows: the name is not a reserved device name, in any case, with any extension, after Windows' trailing dot/space strip | docstring, `docs/architecture/security.md`, `docs/limitations.md` |
| P9 | a sanitized name is a fixed point | #487 criterion 2, #570, `is_idempotent_over_the_battery` |
| L1-L4 | `strip_log_injection`: no CR/LF/NEL/LS/PS/C0/C1/DEL (TAB unless `keep_tab`); idempotent; nothing else changed; a bad replacement rejected | docstring, `THREAT_MODEL.md` |
| E1, E2 | `escape_html` / `percent_encode` round-trip with their decoders; output inside the safe set | docstrings |
| H1, H2 | `is_suspicious_hostname`: `canonical` carries no bidi control or invisible; a hostname the mapping silently rewrites is flagged | docstring (#603, #605, #709) |

## The models

**Domain.** The filename model takes the text *after* NFC and transliteration, and is
run on ASCII input, where both are the identity (the differential test includes TAB, NUL,
the C0 controls and DEL, so this is checked, not assumed). On ASCII,
`neutralize_introduced_percent` never fires and `floor_char_boundary` is the identity, so
byte lengths are character counts. The model otherwise follows the code line by line:

| Rust (`src/filename.rs`) | Lean (`Filename.lean`) |
|---|---|
| L116-142 `collapse_dot_sequences`, applied at L210 and L227 | `collapse` (twice) |
| L248-255 trailing dot/space trim before the split | `rtrim isDS` |
| L257-265 split at the last dot, if not at index 0 | `split` |
| L268-281 stem loop, `prev_was_sep` | `stemLoop` |
| L284-286 strip trailing separators (`while`) | `stripSep` |
| L289-310 leading, then trailing, dot/space strip | `cleanStem` |
| L314-323 extension filter | `cleanExt` |
| L85-111 `apply_max_length` | `applyMax` |
| L326-338 reserved branch; L354-370 post-truncation check on the first-dot stem | the two `isReserved` tests in `sanitize` |
| L169-178 `finalize_name` | `finalize` |

**The code as it is now.** `sanitizeNow` takes the same domain and follows
`src/filename.rs` as #1080 (`4d86f839`) left it. On ASCII it differs from `sanitize` in five
ways:

| Change | Pull request | Rust (`src/filename.rs` at `4d86f839`) | Lean (`Filename.lean`) |
|---|---|---|---|
| a separator holding a character that is not printable ASCII, is `/` or `\`, or is illegal on the platform is refused with `InvalidArgumentError`; `" "` on its own is accepted | #1026, #1080 | L114-141 `is_separator_char`, `validate_separator` | `sepChar`, `sepOK`, `sanitizeChecked` |
| a stem made only of separators keeps one | #1026 | L454-463 | `stripSepKeep` |
| the trailing-separator strip and the leading and trailing dot/space strips repeat until none removes anything | #1048 | L452-472 | `stripRound`, `stripLoop` |
| a reserved stem is prefixed before truncation, with no early return, and the name is checked again after `finalize_name`, on the part Windows matches | #1026 | L487-522, L157-163 `windows_device_stem` | `markReserved`, `recheck`, `deviceStem` |
| the pass runs again on its own output until it stops changing, at most `MAX_PASSES` = 8 passes | #1026 | L309-372, L375-524 `sanitize_pass` | `pass`, `settle`, `sanitizeNow` |

`transliterate_keeping_typed_percent` (L67-93), which replaced
`neutralize_introduced_percent`, is the identity on ASCII too: the `%` counts before and
after transliteration always agree there.

`LogInjection.lean` and `Encoders.lean` are the code (`is_log_injection_char`,
`escape_html_str`, `percent_encode_into` over UTF-8 bytes); `EditDistance.lean` is the row
DP of `utils::edit_distance` beside the recursive Levenshtein specification.

## Validation

### Differential testing (model vs library)

```bash
lake build difftest
python3 scripts/difftest.py --exhaustive 5 --random 300000 --seed 1016
```

| Model | Cases | Inputs |
|---|---|---|
| `sanitize_filename` | 9,035,804 | every word of length <= 5 over `. space / * _ c o n x` x separators `_`, empty, `-`, space x `max_length` 0-6, 8 x universal, POSIX x both `preserve_extension` (8,503,040), plus 300,000 random words <= 16 over 36 characters (controls, all Windows-illegal characters, `%`, `$`), random separators including `--`, `.` and `ab`, and `platform="windows"`, plus three fixed probes that draw nothing from the random generator: the separator check (636: every printable ASCII character and space, and empty, NUL, TAB, DEL, U+202E, U+00A0, `"_ "`, `" _"`, two spaces, `"-/"` and `"ab"`, each as the separator on all three platforms, with two texts); every ASCII character 0-127 in 8 patterns (alone, doubled, inside a stem, before `.con`, after `CON`, inside and after an extension) x separators `_`, empty, `-`, space, `.` x three platforms x `max_length` 0, 3, 5 x both `preserve_extension` (92,160); and the 27 reserved names in 4 casings x 12 patterns (alone, with an extension, as the extension, with a trailing dot, space, separator or letter) x separators `_`, space, empty x three platforms x `max_length` 0, 3-6, 8 x both `preserve_extension` (139,968) |
| `sanitize_filename`, outputs fed back | 1,081,076 | each distinct (output, arguments) pair of the cases above, sanitized again by the library and by `sanitizeNow` |
| `strip_log_injection` | 330,968 | every word <= 4 over 14 characters (CR, LF, TAB, NUL, ESC, DEL, NEL, CSI, LS, PS, RLO, ZWSP, `a`, `e`-acute) x 4 replacements x `keep_tab` |
| `escape_html`, `percent_encode` | 356,855 | every word <= 4 over 14 characters (the five metacharacters, space, `+`, `%`, `/`, `~`, a 2-byte and a 4-byte character, NUL) through all five encoders, plus 150,000 random |
| `edit_distance` | 23,529 | words <= 4 over `a`, `b`, `e`-acute, U+0301 |

**Result: 10,828,232 of 10,828,232 comparisons agree.** Every model agrees with the library
on every case. The driver also reports the specification's value for `edit_distance`
(`lev`): it equals the DP on every case.

`sanitize_filename` is compared with `sanitizeNow`, and a separator the library refuses
with `InvalidArgumentError` is compared with the model's refusal (`sanitizeChecked`). The
grid uses only separators the library accepts (`grid_seps_accepted`); the separator probe
is where refusals occur. The same run reports how many of the 9,035,804 cases the other
two models answer differently: the model as found at `595fbda` on 309,504, the proposed
fix on 83,505. Fed its own outputs, the library returns all 1,081,076 unchanged, and so
does `sanitizeNow`. Before `sanitizeNow`, the test compared `sanitize` with the library
and agreed on 8,502,252 of 8,803,040 (the first difference: `"* *"` with `max_length=2` on
POSIX, model `"*_"`, library `"*"`), on the released 0.20.0 wheel at `410438d2` and on the
branch of #1268 alike.

The filename exhaustive grid is exactly the grid `Bounded.lean` quantifies over, so each
bounded theorem about `sanitizeNow` is also a result about the library as it is now on
those inputs, and each about `sanitize` was one about the library at `595fbda`. P9 needs
one step more, because the second call reads an output, not a grid word: the outputs fed
back include every output of the grid, and the library agrees with `sanitizeNow` on each,
so `now_filename_idem` holds for the library too.

### Direct sweeps (library only, no model)

These ran at `595fbda` and have not been rerun since; the results are the library's at
that commit.

| Sweep | Calls | Result |
|---|---|---|
| `sanitize_filename`, every scalar `c` in `c`, `a{c}b.txt`, `{c}.con`, `CON{c}`, `x{c}{c}y`, three platforms, P1-P9 each | 16,680,960 (x2 for P9) | POSIX: all hold. Universal and Windows: 185 each fail P8 and P9, all `{c}.con` (Finding 1) |
| `sanitize_filename`, 27 reserved names + `COM`/`LPT` with superscript 1-3 + `CONIN$`/`CONOUT$`, three casings x 5 extensions x 6 trailing strings x 8 prefixes x 4 separators x 12 `max_length` x both `preserve_extension` x 2 platforms | 9,676,800 | P8 fails through Findings 1 and 2 only (classified by mechanism); nothing else |
| `sanitize_filename`, every `max_length` boundary of 35 names | 5,700 | P9 fails (Finding 3) |
| `strip_log_injection`, every scalar alone, embedded and doubled x 3 replacements x `keep_tab`; every neutralized replacement | 20,017,219 | all hold (L1-L4) |
| `escape_html` / `percent_encode` (4 components), every scalar in 4 contexts, against `html.unescape` / `urllib.parse.unquote(_plus)` | 4,448,256 | all hold: round trip, ASCII, safe set, well-formed `%XX` |
| `is_suspicious_hostname`, every scalar inside a label | 1,112,064 | no bidi control and no documented invisible in `canonical`; 28 characters silently deleted (Finding 12) |
| `detect_encoding` vs `decode_to_utf8(None)` vs `decode_to_utf8(label)`, random bytes | 200,000 | agree (the #710 claim holds) |
| `edit_distance`, `nearest_match` vs a reference Levenshtein | 200,000 | all hold |

The Rust core was checked separately: `scripts/repro.rs` reproduces every finding through
the Layer-2 API at `595fbda`, independent of the installed wheel. `cargo test
--no-default-features --lib` over the filename, log-injection, encoder, hostname and
reverse modules passed at that commit: no existing unit test there caught a finding. On
the current core `repro.rs` runs to completion and prints the fixed behaviour: the two
refused separators print `refused (invalid_filename_separator)` and the `strict=True`
decode `refused (lossy_decode)`. Any other error would print as `UNEXPECTED`.

## What is proved

### In general, for every input, by induction

None of these use `sorry` or `native_decide`. `Axioms.lean` shows at most `propext`,
`Quot.sound` and `Classical.choice`.

| Theorem | Statement |
|---|---|
| `Filename.sanitize_ne_nil` | P1: never empty, for every separator, `max_length`, platform, `preserve_extension` (this table's `sanitize` theorems are about the code as found) |
| `sanitize_not_dot`, `sanitize_not_dotdot` | P2: never `.` or `..` |
| `sanitize_no_leading_dot_space`, `sanitize_no_trailing_dot_space` | P6 |
| `sanitize_chars` | every output character is a separator character or passes the platform filter (not illegal, not a control, not whitespace) |
| `sanitize_legal` | P3/P4: with a separator that passes the filter, no illegal, control or whitespace character, on every platform |
| `sanitize_length` | P7: at most `max_length` when `max_length > 0` |
| `sanitizeNow_ne_nil`, `sanitizeNow_not_dot`, `sanitizeNow_not_dotdot`, `sanitizeNow_no_leading_dot_space`, `sanitizeNow_no_trailing_dot_space`, `sanitizeNow_chars`, `sanitizeNow_legal`, `sanitizeNow_length` | the same P1, P2, P6, character set, P3/P4 and P7, for the code as it is now |
| `sanitizeNow_legal_of_sepOK` | P3/P4 for every separator the library accepts: no illegal and no control character (`" "` is accepted, so a space can stay inside the name) |
| `sanitizeNow_not_reserved` | P8 for every input: on `universal` and `windows` the output is no device name, in any case, with any extension, after Windows' trailing dot and space strip. The code as found had no such theorem; Finding 1 refutes it |
| `sanitizeNow_idem_of_settled` | P9 wherever the passes settle: if one more pass leaves the output unchanged, a second call returns it unchanged |
| `Enc.unescape_escape` | `escape_html` is inverted by the five-entity decoder |
| `Enc.escape_no_raw_meta` | no raw `<` `>` `"` `'` in its output |
| `Enc.pctDecode_pctEncode` | `percent_encode` is inverted by `unquote` (`unquote_plus` for `form`) on bytes |
| `Enc.pctEncode_ascii`, `pctEncode_safe` | its output is ASCII; each byte is `%`, an upper-case hex digit, `+` (form) or kept by the component; `%` is never kept |
| `Log.strip_clean`, `strip_idem` | with an accepted replacement, no neutralized character survives, and the function is idempotent |
| `Log.strip_nil_eq_filter`, `strip_length_one` | with `""`, it is `filter`; with one character, it preserves length |
| `Log.neutralizes_documented` | CR, LF, NEL, LS, PS, NUL, ESC, DEL and CSI are neutralized; TAB unless `keep_tab` |

### Bounded exhaustively (`Bounded.lean`, `native_decide`)

| Theorem | Grid (cases) | Result |
|---|---|---|
| `found_filename_default_sep` | the filename grid above (8,503,040) | with separator `_` and no truncation, the model as found fails P1-P8 **only** where the stem sanitized to nothing: Finding 1 is the only way in |
| `fixed_filename_safe` | the same | the fixed model meets P1-P8 everywhere |
| `fixed_filename_idem` | the same | without truncation, the fixed model is idempotent; the model as found fails P9 on 3,872 of those cases and on 278,931 of all 8,503,040 |
| `now_filename_settles` | the same | the code as it is now settles within `MAX_PASSES` on every case: one more pass changes nothing. `lake exe explore 5` counts the passes, the confirming one included: 2 on 8,256,769 cases, 3 on 246,271 |
| `now_filename_idem` | the same | so it is idempotent (P9) on every case, truncated or not; derived from `now_filename_settles` and `sanitizeNow_idem_of_settled`, with no further evaluation. With the outputs the difftest feeds back, this holds for the library too |
| `grid_seps_accepted` | the grid's 4 separators x 3 platforms | the library accepts each, so the grid makes no call it refuses |
| `dp_eq_lev` | all pairs of words <= 4 over `a b c` (14,641) | the DP is the Levenshtein distance |

`Vectors.lean` replays 48 documented examples on the models as found (all ASCII examples
with an exact expected value in `docs/user-guide/filenames.md`, `docs/limitations.md`, the
docstrings, and the Rust unit tests of these modules at `595fbda`). It replays the 26
`sanitize_filename` ones on `sanitizeNow` too, with 28 that #1026, #1048 and #1080 added to
the docs and the Rust tests: 20 exact outputs, 5 documented fixed points, and 3 checks of
the separators `validate_separator` refuses and accepts. All 102 pass.

## Findings

Numbered as in `scripts/repro.py`, listed by severity. Findings 4 to 11 and 13 covered
code that #1268 removed; the others keep their numbers. Each has a reproduction in
`scripts/repro.py` (Python) and `scripts/repro.rs` (Rust core); the model-level ones (1, 2,
3) are also kernel-checked in `Findings.lean`. Outputs below are copied from `repro.py` at
`595fbda`. Classes: (a) code bug, (b) doc overclaim, (c) inconsistency.

All six are fixed in the library now. Each finding ends with its status; `repro.py`
reports every one as fixed (exit status 0: none still reproduces; the library at
`595fbda` reproduced all six), and
`Findings.lean` states the library's answers on `sanitizeNow` (`f1_now`, `f2_now`,
`f3_now`).

### Finding 1 (a): a stem that sanitizes to nothing leaves a reserved device name as the whole filename

**Severity: medium.** The universal and Windows modes promise the output is never a
Windows device name; on the bounded grid with the default separator and no truncation this
is the only way to get one (`found_filename_default_sep`). Any first part that
sanitizes away works: an illegal
character, a separator, a space, `../`, a control, a zero-width character.

```python
>>> import disarm
>>> [disarm.sanitize_filename(t) for t in ["_.con", "*.con", " .nul", "/.aux", "../.con", "\x00.com1", "?.LPT1"]]
['con', 'con', 'nul', 'aux', 'con', 'com1', 'LPT1']
>>> disarm.sanitize_filename("*.NUL", platform="windows")
'NUL'
>>> disarm.sanitize_filename("con")        # and the output is not a fixed point
'_con'
```

On Windows, opening `nul`, `con`, `aux`, `com1` or `lpt1` opens the device: a write to
`nul` succeeds and discards the data, `con` blocks on the console, `com1` and `lpt1` go to
a port. The sweep finds 185 single characters `c` for which `c + ".con"` does this.

**Root cause.** `src/filename.rs` L257-265 split `"*.con"` into stem `"*"` and extension
`".con"`. The stem sanitizes to `""` (L268-310), so the reserved check at L326 reads `""`,
and the post-truncation check at L357-361 reads the part of `".con"` before its first dot,
also `""`. `finalize_name` (L169-178) then trims the leading dot, after both checks.

**Fix.** After L310, when `result` is empty and there is an extension, the extension *is*
the name: move `ext[1..]` into `result` and drop the extension, before L326 (`sanitizeFixed`
fix 1; `fixed_filename_safe`). Moving the reserved checks after `finalize_name` (fix 2)
also closes it.

**Status: fixed by #1026**, which took fix 2: the last check reads the name as returned, on
the part Windows matches. `"*.con"` now gives `"_con"`, and `"_.con"` stays `"_.con"`,
because a stem made only of a separator keeps it. `sanitizeNow_not_reserved` proves P8 for
every input.

### Finding 2 (a): the separator is not validated; a space separator hides a reserved name from the check

**Severity: low to medium** (the separator is a caller argument, but `" "` is a natural
choice for readable names, and `replacement_text` is the pathvalidate-compatible alias).

```python
>>> disarm.sanitize_filename("con _", separator=" ", max_length=4, preserve_extension=False)
'con'
>>> disarm.sanitize_filename("AUX .txt", separator=" ", preserve_extension=False)
'AUX .txt'
>>> disarm.sanitize_filename("../etc/passwd", separator="/")
'/etc/passwd'
>>> disarm.sanitize_filename("a b", separator="\x00")
'a\x00b'
```

The first is a bare `con`. In the second the post-truncation check compares `"AUX "` with
the device list; Win32 strips trailing spaces before the extension when it matches device
names (see *Not confirmed*), so Windows reads `AUX`. The last two put a path separator or
NUL, which the function exists to remove, into the name. `strip_log_injection` already
rejects a replacement that contains what it neutralizes (`validate_log_replacement`,
`src/log_injection.rs` L80-93); `sanitize_filename` has no counterpart.

**Root cause.** `src/filename.rs` L180-202 validate `platform` and `lang`, not `separator`;
L274 inserts it. L357-360 take the first-dot stem without trimming spaces, and run before
`finalize_name` (L374) trims the name, so a truncation that ends in the separator (`"con "`)
passes the check and is trimmed afterwards.

**Fix.** Reject a separator containing a character the platform treats as illegal or
control (`InvalidArgument`, like `invalid_log_replacement`), and run the last reserved
check after `finalize_name`, on the stem Windows reads: before the first dot, trailing
spaces removed (`sanitizeFixed` fix 2; `winStem`).

**Status: fixed by #1026 and #1080.** #1026 refuses a separator holding a character that
is not printable, non-space ASCII, is `/` or `\`, or is illegal on the platform
(`InvalidArgumentError`), and runs the last reserved check after `finalize_name` on the
stem Windows reads. #1080 (issue #1079) accepts `" "` on its own again, which that check
makes safe: the first two calls above now give `"_con"` and `"_AUX .txt"`, and the last
two raise (`f2_now`; `sanitizeNow_legal_of_sepOK`).

### Finding 3 (a): outputs that are not fixed points

**Severity: low.** #487 made "a sanitized name is a fixed point" a criterion and #570 fixed
one way it failed ("two systems that sanitize a different number of times derived
different names from one input"). Four more remain, with default arguments in the first:

```python
>>> f = disarm.sanitize_filename
>>> f("_.x.*"), f(f("_.x.*"))                                   # extension cleans to "."
('_.x', 'x')
>>> f("ab_cd", max_length=3, preserve_extension=False), f("ab_", max_length=3, preserve_extension=False)
('ab_', 'ab')
>>> f("a.bcd.txt", max_length=6), f("a..txt", max_length=6)     # ".." in the output
('a..txt', 'a.txt')
>>> f("a. .b", separator="", preserve_extension=False)           # ".." again
'a..b'
>>> f(". ./", separator="-", preserve_extension=False), f("-", separator="-", preserve_extension=False)
('-', '_')
```

**Root causes** (`src/filename.rs`). (1) L314-323 can clean an extension to a bare `"."`,
which `finalize_name` (L170) drops, so the next call splits at an earlier dot: #570's
problem through another door. (2) `apply_max_length` (L346-352) cuts the stem after the
L284-310 strips, so a cut can end in the separator or a dot, next to the extension's dot.
(3) The dot collapse (L210, L227) runs before the stem loop deletes whitespace, which an
empty separator turns into adjacent dots. (4) L284-286 strip trailing separators, then
L300-310 trailing dots, once each, so `"-.-"`-shaped tails keep a separator. The docs'
pipeline (`docs/user-guide/filenames.md`, step 7: "Strip leading/trailing separators and
dots") also overclaims: leading separators are never stripped (`f(". x") == "_x"`).

**Fix.** `sanitizeFixed` fixes 3 and 4: collapse dots again after the stem loop; trim the
stem's tail of separators, dots and spaces together, before and after truncation; and
re-split when the extension cleans to `"."`. `fixed_filename_idem` checks the result
without truncation. With truncation the fix is incomplete: 100 of the 8,503,040 grid cases
stay non-idempotent in the fixed model (against 278,931 in the model as found); the first,
`"_.*.*"` on POSIX with `max_length=3`, is a stem made only of a separator before a
POSIX-legal extension. That part is left open.

**Status: fixed by #1026 and #1048**, by another route than the fix proposed here. #1026
runs the pass again on its own output until it stops changing (at most 8 passes) and keeps
one separator in a stem made of nothing else; #1048, after the fuzzing of #1040, repeats
the stem's strips until none removes anything. Each call above now returns a fixed point
(`f3_now`), and every case of the grid settles, truncated or not, the 100 the proposed fix
left open included (`now_filename_settles`, `now_filename_idem`). The pipeline in
`docs/user-guide/filenames.md` now says that only trailing separators are stripped.

### Finding 12 (c): the hostname screen passes 28 characters that UTS #46 deletes

**Severity: low.** `is_suspicious_hostname` folds `compat_fold` into the verdict because
"`\uff45vil.com` is absent from a blocked set, screens clean, and resolves to `evil.com`"
(#709). The same holds for every default-ignorable code point outside the
`has_invisible` classes: the UTS #46 mapping deletes it, `canonical` is `evil.com`, and
nothing is flagged.

```python
>>> [disarm.is_suspicious_hostname(h)[0] for h in ["e\u00advil.com", "e\u115fvil.com", "e\u034fvil.com", "e\u180bvil.com", "e\U0001bca0vil.com"]]
[False, False, False, False, False]
>>> [disarm.is_suspicious_hostname(h)[1].canonical for h in ["e\u00advil.com", "e\u115fvil.com"]]
['evil.com', 'evil.com']
>>> [disarm.has_anomalies(h) for h in ["e\u115fvil.com", "e\u180bvil.com", "e\U0001bca0vil.com"]]
[True, True, True]
```

The full list from the sweep: U+00AD, U+034F, U+115F, U+1160, U+17B4, U+17B5,
U+180B-U+180D, U+180F, U+206A-U+206F, U+1BCA0-U+1BCA3, U+1D173-U+1D17A. Three of them the
library's own anomaly detector calls anomalous for the same string.

**Root cause.** `src/hostname.rs` L23-29 (`is_invisible_in_hostname`) is the zero-width,
tag, variation-selector, noncharacter and private-use classes; `idna::domain_to_unicode`
(L354) then deletes these 28 silently.

**Fix.** Flag a label whose UTS #46 mapping deleted a code point, or add
`Default_Ignorable_Code_Point` to `is_invisible_in_hostname`, and document it beside
`has_invisible`.

**Status: fixed by #1019.** Each hostname above is now suspicious, with `has_invisible`
set.

### Finding 14 (a): an explicit encoding is overridden by a byte-order mark, and `strict` does not notice

**Severity: low to medium.** The docs tell callers to "prefer explicit encoding metadata
over auto-detection". An explicit encoding is not what is used when the bytes start with a
BOM:

```python
>>> disarm.decode_to_utf8(b"\xfe\xff\x00A", "utf-8", strict=True)
('A', False)
>>> disarm.decode_to_utf8(b"\xff\xfeA\x00B\x00", "iso-8859-1")
('AB', False)
```

`FE FF 00 41` is not valid UTF-8, and `strict=True` exists to turn a lossy decode into an
error; instead the bytes are decoded as UTF-16BE, silently. A caller that validates "this
upload is UTF-8" accepts UTF-16, and one that decodes with a declared single-byte charset
gets a different string than any other decoder given the same declaration.

**Root cause.** `src/encoding.rs` L202 calls `Encoding::decode`, which performs WHATWG BOM
sniffing and lets a BOM override the encoding, on the explicit path too.

**Fix.** On the explicit path use `decode_with_bom_removal` (removes only a BOM of the
given encoding) or `decode_without_bom_handling`; keep `decode` for auto-detection, where
#710 relies on it.

**Status: fixed by #1026.** An explicit encoding removes only its own BOM: the first call
above raises the `strict=True` error, and the second returns
`('\xff\xfeA\x00B\x00', False)`.

### Finding 15 (b): "the sanitizer will not manufacture a `%`" holds only while the input has none

**Severity: informational.** The `sanitize_filename` docstring says the rule "is now exact:
`%` never appears in the output unless it appeared in the input", which is literally true,
and also that "what the sanitizer will not do is manufacture one", which is not: one typed
`%` lets every manufactured one through.

```python
>>> disarm.sanitize_filename("%\uff05\uff12\uff25\uff05\uff12\uff25\uff05\uff12\uff26etc.txt")
'%%2E%2E%2Fetc.txt'
```

A caller who can type `%` can also type `%2E%2E%2F`, so this adds no capability.
**Root cause:** `src/filename.rs` L62 tests `raw_input.contains('%')` once for the whole
string. **Fix:** reword the docstring, or neutralize `%` characters in excess of the
input's count.

**Status: fixed by #1026.** The rule is per character: the call above gives
`'%_2E_2E_2Fetc.txt'`.

## Not confirmed, and checked-not-a-bug

* **Windows reads `"AUX .txt"` as `AUX`.** Finding 2's second example relies on
  `RtlIsDosDeviceName_U` stripping spaces before the extension (as the ReactOS
  implementation does); it was not run on Windows here. The other examples of Findings 1
  and 2 are exact device names and need no such assumption.
* **`CONIN$` and `CONOUT$`** are not in `WINDOWS_RESERVED`. Microsoft's naming page does not
  list them, and disarm does not claim them.
* **`COM` and `LPT` with superscript 1-3** (which Microsoft does list) are transliterated to
  digits and prefixed: checked in the reserved sweep.
* **A fullwidth IPv6 literal** (`"\uff3b::1\uff3d"`) screens clean with `compat_fold=False`
  and `canonical == "[::1]"`. IP literals are not labels, so the per-label rule does not
  apply as written; WHATWG URL parsing rejects that host, so no live bypass was found.
* **`strip_log_injection` passes bidi controls, zero-width characters, U+FEFF and U+00AD.**
  Nothing in its docs or `THREAT_MODEL.md` claims otherwise; recorded as a scope note.
* **25 visible format characters** (U+0600-U+0605, U+06DD, ...) survive into a hostname's
  `canonical`, but every such hostname is flagged suspicious, and they are outside the
  documented classes.

## Re-running

```bash
export PATH=/path/to/lean-4.36.0/bin:$PATH
cd formal/lean/Sanitizers
lake build                               # every proof; about 90 seconds from clean, most of it Bounded.lean
lake env lean Sanitizers/Axioms.lean     # the axiom audit
lake exe explore 5                       # grid failure counts and first counterexamples (about 4.5 minutes)
python3 scripts/difftest.py              # needs an importable `disarm`
python3 scripts/repro.py                 # every finding; exit status = number that still reproduce (0 now, 6 at 595fbda)
python3 scripts/sweep_filename.py        # the direct sweeps (minutes each)
python3 scripts/sweep_misc.py
```
