# Changelog

All notable changes to this project will be documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Version numbers use the `MAJOR.MINOR.PATCH` shape but follow disarm's own
[release policy](RELEASING.md) — patch = fixes/cleanups/docs, minor = features
or major refactors, and the major component denotes **support status**, not API
compatibility (see [RELEASING.md](RELEASING.md)).

> **Project renamed `translit` → `disarm` (#264).** Historical entries below
> predate the rename and refer to the old identity (`translit-rs` on PyPI, the
> `translit` import package, the `_translit` native module); they are left
> unchanged because they were accurate for their release. Entries from this
> point on use the `disarm` identity.

Releases before 0.21.0 are archived verbatim, one page per minor series, in `docs/changelog/`.

<!-- towncrier release notes start -->

## [0.22.0] — 2026-12-06

### Upgrade notes

- **Check English text against the latin target (#1319).** Under `cyrillic`, `hebrew` and
  `arabic`, `is_confusable("hello", target_script="cyrillic")` and its binding equivalents are now
  `True`, because ASCII letters with a look-alike in the target script are reported. Pass the
  `target_script` the text is supposed to be in, or `allowed_scripts=["Latin"]` to
  `find_confusables` where Latin is legitimate.

- **Handle the `Result` from Rust's `normalize_confusables` (#1320).** Add `?` to calls of
  `api::normalize_confusables`, `api::normalize_confusables_with` and
  `DisarmStr::normalize_confusables`, or match on the error. The Node, Ruby, Java and C
  signatures do not change; those calls can now throw, raise or return an error result.

- **Read the hostname findings from `analyze_hostname` (#1304).** Python code that unpacks or
  indexes the result of `is_suspicious_hostname` keeps working until 1.0, with a
  `DeprecationWarning`: replace `suspicious, analysis = is_suspicious_hostname(host)` with
  `analysis = analyze_hostname(host)` and read `analysis.suspicious`. In Rust, drop the
  `.suspicious` after `is_suspicious_hostname(host)`, and call `analyze_hostname(host)` for any
  other field.

- **Move wide Rust calls to their builders before 1.0 (#1300, #1301, #1302, #1303).** Rust
  callers of seventeen functions and of `DisarmStr::demojize` get a deprecation warning that
  names the builder; the table in `docs/RUST_API.md` lists them. A builder runs the same code,
  so no output or key moves. The other bindings keep their signatures.

- **Handle the error `api::transliterate` now returns (#1305).** In Rust, add `?` (or `.unwrap()`)
  where `api::transliterate(text)` or `text.transliterate()` was used as a string. A C caller reads
  `.value` from the `DisarmResult` that `disarm_transliterate` returns, checks `.error`, and frees
  both halves with `disarm_string_free`. Node, Ruby and Java callers change nothing: those bindings
  have no registration call, so nothing a caller does makes their `transliterate` fail.

- **Turn on the feature groups your Rust build calls (#1314, #1330).** Key builders, emoji,
  fuzzy matching and encoding detection are now opt-in: add `features = ["keys", "emoji",
  "fuzzy", "encoding"]`, or only the groups you call. With `default-features = false`, add
  `"hostname"` for the hostname checks. The feature table in `docs/RUST_API.md` maps each
  function to its group. The other bindings do not change.

- **Move the confusables `_with` calls to their builders before 1.0 (#1303).** Rust callers
  replace `normalize_confusables_with(text, target, policy)` with
  `NormalizeConfusables::new().target(target).digit_policy(policy).try_run(text)`, and
  `find_confusables_with` with `FindConfusables`, set the same way. `normalize_confusables`
  and `find_confusables` stay, and the other bindings keep their signatures.

- **Match the new error code `replacement_keys_too_large` if you match on codes (#1308).**
  `register_replacements` returns it, with kind `ResourceLimit`, when the keys are too large
  to compile into the matcher. Python raises `ResourceLimitError`, and every other binding
  raises its existing resource-limit error. No signature changes.

- **Compare the C predicates with `== 1` and treat a negative count as an error (#1398).** C
  callers of the `disarm_is_*` and `disarm_has_*` predicates now get an `int8_t`, and `-1` is
  non-zero, so a bare `if (disarm_is_mixed_script(s))` reads a panic as true: write `== 1`.
  `disarm_edit_distance`, `disarm_grapheme_len` and `disarm_terminal_width` return an `int64_t`
  that is `-1` after a panic. The other bindings do not change.

### Added

- **Builders for the wide Rust functions, and four mode enums (#1300, #1301, #1302, #1303).**
  `Canonicalize`, `CanonicalizeStrict`, `StripObfuscation`, `SearchKey`, `SortKey`, `CatalogKey`,
  `MlNormalize`, `IsCanonical`, `AnalyzeHostname`, `Demojize`, `TerminalWidth`, `GraphemeWidth`,
  `SanitizeFilename`, `DecodeToUtf8` and `StripLogInjection` each take `new()` with the plain
  function's defaults, one setter per option, and `run` or `try_run`. The modes are enums with
  `FromStr` and `Display`: `EmojiStyle`, `AmbiguousWidth`, `OnMalformed` and `Preset`.
  `CatalogKey` takes the existing `Scheme` and refuses `Scheme::GostR7034`, which the key never
  supported. `docs/RUST_API.md` states the rule, and `tests/api_surface_contract.rs` fails on a
  new public function that breaks it.

- **`NormalizeConfusables` and `FindConfusables` builders (#1303).** `NormalizeConfusables`
  takes `.target(..)` and `.digit_policy(..)`, with `TargetScript::Latin` and
  `DigitPolicy::Numeric` by default, and `try_run` returns the same `Result` as
  `normalize_confusables`. `FindConfusables` takes `.target(..)` and `.allowed_scripts(..)`,
  which borrows a `&[&str]` of script names, so the builder is `Copy` and allocates nothing.
  Its `try_run` fails with `unknown_script` on a name it does not know. Both run the same
  code as the functions they replace, so no output and no key moves.

- **Context-aware transliteration in the Rust API (#1393).** `Transliterate::context(true)`
  restores the vowels Arabic, Persian and Hebrew leave unwritten, as Python's
  `transliterate(text, lang=..., context=True)` does, and runs the same code: `lang("ar")` turns
  the Arabic for "he wrote" into `kataba` where the tables give `ktb`. The dictionaries load at
  runtime from `DISARM_DICT_DIR`. Without one, `try_run` fails with `context_dict_not_found`;
  with `tones(true)`, with `tones_with_context`. Node, Ruby and Java have no context option, and
  their `listContextLangs` / `list_context_langs` docs now say so.

### Changed

- **The Rust core, Python and Java are fully supported; Node, Ruby and the C ABI are best effort (#1316).**
  `BINDINGS.md` now says which is which. A fully supported surface runs on Linux, macOS and
  Windows and on every language version it ships for, and a failure blocks the merge: Python
  is tested on CPython 3.11 to 3.15 against the abi3 wheel built for each OS, Java on JDK 21
  and 25, and the Rust core's tests now run on macOS and Windows as well. A best-effort
  binding still builds and tests on every change that touches it, but its failure is a
  warning on the pull request, and a failure in the weekly run on `main` opens an issue.

- **The Rust crate asks for exactly `unicode-normalization` 0.1.26 (#1329).** Every stored key
  passes through it, and a 0.1.x release can move its Unicode data: 0.1.26 itself moved UCD
  17.0.0 to 18.0.0. With a caret requirement a downstream lockfile chose the version, and with
  it the keys, while `KEY_SCHEMA_VERSION` stayed put. The requirement is now `=0.1.26`, and a
  bump is a release change of its own that moves `KEY_SCHEMA_VERSION` if any key moves. The
  cost: a Rust dependency graph that needs a newer 0.1.x for another crate fails to resolve
  until a disarm release moves the pin. A new test holds `icu_normalizer`, the second
  normalizer `idna` brings, to the same answers on the 13,007 code points UCD 18.0.0 adds.

- **An unknown preset name lists every name `is_canonical` accepts (#1302).** Every binding now
  parses the preset through the `Preset` enum. The error is still `InvalidArgument`; its code is
  `unknown_preset` where it was `unknown_profile`, and the message names the presets as well as
  the profiles.

- **A profile's `repr` shows that it runs to a fixed point (#1323).**
  `repr(get_pipeline(name))` now wraps the step list in `fixed_point(...)`: `code_context`
  reads `TextPipeline(fixed_point(strip_bidi -> strip_control -> strip_zero_width))`. A
  `TextPipeline` built from the same flags keeps the old form, so the two no longer look
  identical; they report the same `steps`, but the profile repeats them until the text
  stops changing and the hand-built pipeline runs them once. `steps` is unchanged. The
  error for a `digit_policy` a profile cannot run quotes the profile's `repr`, so it shows
  the wrapper too.

### Changed (breaking)

- **`is_confusable` and `find_confusables` report ASCII letters under the cyrillic, hebrew and
  arabic targets (#1319).** The detectors skipped all printable ASCII under every target, so a
  Latin `o` in a Cyrillic word was rewritten by `normalize_confusables` and never reported. Under
  those three targets an ASCII letter the table folds is now a detection; the three tables fold
  44 between them. ASCII punctuation, symbols and digits stay skipped under every target, the 13
  that the hebrew and arabic tables fold included, and the latin target is unchanged. Over the
  29,639 pure-ASCII lines of this repository's documentation and Python sources, 28,946 are now a
  detection under `cyrillic`, 24,547 under `hebrew` and 24,400 under `arabic`, where none were. No
  key, preset, profile or fold output moves.

- **Rust's `normalize_confusables` returns a `Result` (#1320).** `api::normalize_confusables`,
  `api::normalize_confusables_with` and `DisarmStr::normalize_confusables` returned
  `Cow<str>`, so a fold still changing when its pass budget ran out had no error to return
  and came back as text `is_confusable` could still flag. They now return
  `Result<Cow<str>, Error>`, with `ErrorKind::ResourceLimit` and code `fold_did_not_converge`
  in that case. No known input produces it. The bindings pass the error on: Node throws
  `DisarmError`, Java throws `DisarmException`, Ruby raises `Disarm::Error`, and the C ABI's
  `disarm_normalize_confusables` and `disarm_normalize_confusables_opts` return an error
  result. Python already raised `ResourceLimitError`.

- **`is_suspicious_hostname` returns a `bool` in Rust and Python, and `analyze_hostname` returns
  the findings (#1304).** In Rust, `api::is_suspicious_hostname` and
  `DisarmStr::is_suspicious_hostname` returned the `HostnameAnalysis`; they now return its
  `suspicious` field, as the C ABI, Java, Node and Ruby predicates already did. In Python the
  function returned a `(suspicious, analysis)` tuple, which is always truthy, so
  `if disarm.is_suspicious_hostname(host):` flagged every hostname. It now returns an `int` of 0
  or 1, as `bool` is: truthy only for a suspicious hostname, equal to and hashing as `True` or
  `False`, and a plain `bool` once copied or pickled. `analyze_hostname` is new in Rust and
  Python, with the `contractions` option in Python, and returns the `HostnameAnalysis`.

- **`api::transliterate` applies the registered replacements and returns a `Result` (#1305).** It
  returned the tables' output alone, so a replacement registered with `api::register_replacements`
  changed what `Transliterate::try_run` and Python's `transliterate` returned but not what
  `api::transliterate` or `DisarmStr::transliterate` did. Both now run
  `Transliterate::new().try_run(text)` and return `Result<Cow<'_, str>, Error>`: the replacement pass
  fails with `replacement_output_too_large` past its output cap, and a poisoned registry with
  `registry_poisoned`. The bindings follow. `transliterate` throws in Node and Java and raises in
  Ruby, and the C ABI's `disarm_transliterate` returns a `DisarmResult` instead of a `char *`.

- **The key builders, emoji naming, fuzzy matching, encoding detection and the hostname check
  are cargo features (#1314, #1330).** Every build of the crate compiled all of them, and
  `cargo add disarm` brought in `idna` with ICU4X and `encoding_rs` with `chardetng`: 47
  packages in the normal dependency graph. Four groups with no security role are now opt-in:
  `keys` (`search_key`, `sort_key`, `catalog_key`, their builders and `_with` forms, and
  `find_key_collisions`), `emoji` (`Demojize`, `demojize`, `demojize_with`, `replace_emoji` and
  `DisarmStr::demojize`), `fuzzy` (`edit_distance`, `nearest_match`) and `encoding`
  (`detect_encoding`, `DecodeToUtf8`, `decode_to_utf8`, and the two crates). `hostname`
  (`is_suspicious_hostname`, `analyze_hostname`, `AnalyzeHostname` and `idna`) is the one
  default feature. The default build has 41 packages in that graph and
  `default-features = false` has 15. The tables the security presets read stay in the core,
  and `ml_normalize` still names emoji without `emoji`. The Python wheel and the Node, Ruby,
  Java and C bindings enable every group they expose, so no surface outside Rust changes.

- **The eight C functions that could still abort on a panic return an error value (#1398).**
  Since #1392 a panic in the Rust under a C call returns that function's error value, but five
  predicates returned a `bool` and three counts a `size_t` or `uint64_t`, which have none, so a
  panic in one of them still aborted the process. `disarm_has_bidi_conflict`,
  `disarm_has_bidi_control`, `disarm_is_case_fold_stable`, `disarm_is_mixed_script` and
  `disarm_is_suspicious_hostname` now return an `int8_t`: `1`, `0`, or `-1` when the call
  panicked, as `disarm_is_canonical` already did. `disarm_edit_distance`, `disarm_grapheme_len`
  and `disarm_terminal_width` return an `int64_t`, with `-1` when the call panicked. Ordinary
  results do not change. `disarm_key_schema_version` and `disarm_string_free` keep their
  signatures, because neither can panic.

### Fixed

- **The published crate's tests compile (#1329).** The crate ships `tests/*.rs`, and three
  of them embedded files it did not ship: the UCD 18.0.0 age list the normalizer test reads,
  and the docs and Python source the two drift tests compare. `cargo test` on the crate as
  downloaded failed to compile. The age list now ships, the two drift tests, which check
  this repository rather than the crate, stay out of the package, and
  `tests/test_crate_package.py` fails a packaged source that embeds an unpackaged file.

- **A confusable fold that does not settle is an error, not a result (#1320).** Every loop that
  iterates the fold to a fixed point returned its last iterate when the pass budget ran out, and
  in a release build that output could still be flagged by `is_confusable`. It now fails with
  `ResourceLimitError` (Rust `ErrorKind::ResourceLimit`, code `fold_did_not_converge`):
  `normalize_confusables` in every binding, the presets, the profiles and the key builders.
  No known input reaches any of these.

- **A poisoned registry lock fails closed, and the core writes nothing to stderr (#1307).** A thread
  that panicked while holding the lock of the registered languages, the registered replacements, the
  registration gate, or Python's emoji provider or transliterate dispatcher left that lock to be
  recovered and read, with a warning on stderr. Every fallible call that reads or writes the registry
  now fails with error code `registry_poisoned` (`ErrorKind::Other`, `DisarmError` in Python), and
  Python's `list_langs` can raise it; Rust's `api::list_langs` reads the table the last complete
  registration left. A registration builds the new table outside the lock and swaps it in, so a
  reader sees the old table or the new one, and one transliteration reads one language table from
  its first character to its last. `tests/test_core_writes_no_stderr.py` fails on a print anywhere
  outside the Python extension.

- **`demojize(strip_modifiers=True)` keeps the parts of a name that are not modifiers
  (#1340).** It cut every CLDR name at its first `": "`, so every country flag was named
  `flag`, every keycap `keycap`, and `man: beard` became `man`: 644 of the 4,280 bundled
  names lost a part that is neither a skin tone nor a hair component. It now drops only
  the skin tones and the hair components (`red hair`, `curly hair`, `white hair`, `bald`),
  and the `": "` when no part is left: the US flag is `flag: United States`,
  `person running: light skin tone, facing right` becomes `person running: facing right`,
  and a thumbs up with a skin tone is still `thumbs up`. This applies in every binding and
  to the Rust `Demojize` builder. No preset strips modifiers.

- **`register_replacements` returns an error, not a panic, for keys too large to compile
  (#1308).** The replacement keys compile into one Aho-Corasick matcher, and the build ran
  under `expect`. Past the matcher's limits (about 2 GiB of key bytes) the call panicked. It
  now fails with the new `ResourceLimit` code `replacement_keys_too_large`, and the registered
  replacements stay as they were. `tables/mod.rs`, `error.rs` and `lock.rs` deny the seven
  no-panic lints outside tests.

- **The crate builds on the Rust version it declares again (#1380).** `Cargo.toml` declares
  `rust-version = "1.88"`, and from 0.15.0 to 0.21.0 no rustc before 1.92 could build the
  crate, for a consumer as well as here. The build script checked that each non-ASCII target
  in the Latin confusables table is a Latin letter by calling `char::is_alphabetic`, whose
  answer comes from the compiler's own Unicode tables. U+A7CE, the target of the U+0295 row,
  is a Unicode 17.0 letter that rustc 1.91 and earlier do not know. The check now reads a
  pinned list of Unicode 17.0 letters, the same on every toolchain, and #1386 narrows it to
  `Script=Latin` letters; a failure names the character instead of calling a Latin letter
  "not Latin". The build script also spells every table key
  the same way on every toolchain, so rustc 1.88 and a current stable generate byte-identical
  tables; the table data do not change. CI builds the library at the `rust-version` in
  `Cargo.toml`, with and without the default features.

- **A panic no longer ends a Node or Ruby process, and a C caller gets an error result
  (#1392).** A panic in the Rust under a call aborted a Node process and ended a Ruby one
  (magnus raised `fatal`, which no `rescue` catches), so one input could take down a
  server or a worker. Node now throws `DisarmError` and Ruby raises `Disarm::Error`, a
  `StandardError`, with a message that starts `disarm panicked:`, and the process goes on.
  In the C ABI, a function that returns a `DisarmResult` returns its `error` half, one
  that returns a bare `char *` returns `NULL`, and `disarm_is_canonical` returns `-1`.

### Security

- **The confusable fold took quadratic time on `g` and a run of U+0327 (#1354, #1320).** `g` with
  U+0327 composes to `ģ`, which the Latin table folds to `ġ`, and the dot of `ġ` sorts after the
  cedillas, so each pass turned one cedilla into a U+0307 and the next pass took the next one.
  Sixteen KB took 4 to 5 s in `normalize_confusables` and about 1 s in `skeleton_key`,
  `canonicalize_strict` and every profile that folds. 0.17.0 to 0.21.0 are affected. The fold
  now applies such a pass as many times at once as it holds, as it did for `C` with U+0327, and
  settles any run in the same number of passes: the same 16 KB takes 9 ms, with the same
  output. A span of the fold now has a fixed budget of passes rather than one that grows with
  its length; no known input runs out of it.

### Performance

- **`catalog_key`, `skeleton_key`, `sort_key` and `canonicalize` stop copying text a step left
  as it was (#1343).** The confusable fold now reports whether a pass changed anything, so the
  fixed-point loops of `catalog_key`, `skeleton_key`, `canonicalize` and `canonicalize_strict` no
  longer copy the text to find out, and ASCII text skips the Latin table, which holds no ASCII
  source. `sort_key` writes the romanization of each non-Latin run straight into its output. It
  made one allocation per run, 1,168 on the Cyrillic document of the perf corpus, and now makes 3
  per call. Estimated cycles on the perf gate: `skeleton_key` on ASCII text 4,863,343 to 2,647,630
  (-45.6%), `catalog_key` -24.1% on ASCII text and -17.1% on accented Latin, `sort_key` -5.2% to
  -8.4% on every row, and `canonicalize` -1.7% to -2.2% on non-ASCII documents.
  `transliterate` and `strip_obfuscation` on the short string are 2% slower. No output changes.

### Documentation

- **The project's own pages describe it as it is (#1331, #1332, #1333, #1334, #1336).** `SECURITY.md`
  said disarm had no runtime dependencies; it now lists the nine crates it links and what each is for,
  and says disarm has one maintainer. `CITATION.cff` and `AGENTS.md` name all five bindings, the
  README says what disarm does and shows CI status, and `CODE_OF_CONDUCT.md` (Contributor Covenant
  2.1) is new. `THREAT_MODEL.md` states each fact in words rather than by issue number, and its list
  of what counts as a vulnerability has its heading back. The three internal hardening reviews under
  `docs/reviews/` are no longer published; git history keeps them.

- **The `normalize_confusables` and `normalize_web_input` docs say what the two return (#1321,
  #1322, #1327).** `normalize_confusables` composes every cluster whether or not it folds, so its
  output is not NFC: `U+05E9` `U+05C2` comes back as `U+FB2B`. `normalize_web_input` folds Cyrillic
  and Greek letters into Latin look-alikes (Moscow in Cyrillic comes back as `Mockba`), and its
  policy page no longer says the original script is preserved. The `is_confusable` docstring no
  longer says `normalize_confusables('|')` is `'l'`, and a test now runs the examples in the
  confusables docstrings.

- **The threat model states what a panic does in each binding, measured (#1306).** `THREAT_MODEL.md`
  said no transform panics on any input, which no lint enforces in the core; it now says a panic is a
  bug and names the tests that look for one. Its new section, "Panics and shared state", records what
  each binding turns a panic into, measured with an entry point that panics: Python raises
  `pyo3_runtime.PanicException`, which `except Exception` does not catch, and Java throws
  `RuntimeException`. Node, Ruby and the C ABI ended the process; in this release each raises its
  own error instead (#1392, #1398).
  That probe is compiled only under `--cfg disarm_panic_probe`, which no release build sets, and
  `scripts/measure_binding_panics.py` measures all five again. The section also lists the
  process-wide registries and what a poisoned lock does, and `BINDINGS.md` asks each binding to state
  its panic behaviour.

- **`help()` and an IDE hover say what a function does, not which issue changed it (#1298,
  #1299).** 79 public docstrings carried 195 issue references; each one that said something is a
  sentence now, and the rest are gone. Nine summaries that ran to two or three sentences stop
  after the first, and `transliterate` opens with "Transliterate Unicode text to ASCII." On
  docs.rs, the `Payload` and `PayloadScheme` pages opened with `decode_smuggled`'s description,
  because one doc comment sat on the re-export of all three; each now opens with its own.
  `tests/test_public_docstrings.py` fails on an issue reference in a public docstring or stub, and
  `tests/test_rustdoc_reexports.py` on a doc comment above a re-export of several items.

- **Each preset's first sentence says what it is for (#1296).** On docs.rs and in an IDE hover,
  five of the nine presets opened with their pipeline written in arrows, and `search_key` and
  `sort_key` were described only by how they differ from another preset. Each now opens with one
  sentence of at most 25 words on what it is for and when to choose it, the same in Rust and
  Python; the pipeline is a `# Steps` list, one step per line. The `api` module page has a table
  of the nine presets: purpose, what each keeps, what each removes.
  `tests/test_preset_summaries.py` holds it.

- **docs.rs says what an item does, not which issue changed it (#1297).** The rendered rustdoc
  carried 209 issue references on 72 pages, 35 of them on `KEY_SCHEMA_VERSION` alone. A
  reference that carried something is a sentence now, and the rest are gone. The
  `KEY_SCHEMA_VERSION` history moves to `docs/RUST_API.md` under *Key stability*, and the four
  internal tags in comments (`S-4`, `open question 4`, `H3`, `gate V8`) are spelled out or
  removed.

- **The builder rule names its three exemptions (#1300).** `docs/RUST_API.md` now says
  that the rule covers options and modes, not plain data parameters, and gives the reason
  each exempt function keeps its signature: `find_key_collisions` and `nearest_match` take
  three data parameters and no mode, and `get_pipeline` takes a preset name a caller may
  only learn at run time. `tests/api_surface_contract.rs` lists the same three with their
  reasons and fails if the docs stop naming one.

### Internal

- **Two root files that nothing referenced are deleted (#1315).** A Unidecode usage analysis
  and an example environment file.

- **The meta-benchmark fetches an emptied cache entry again, and `--update-baseline` no longer
  drops rows (#1338).** Refreshing the baseline for 0.21.0 wrote 345 of its 405 rows. Six corpora
  in a cache under `/tmp` were trees of empty directories, provisioning took each as cached, and
  the run rewrote `benchmarks/meta/baselines/default.json` without the 60 rows of those six
  suites before it exited 1. A path that holds no file bytes, a 0-byte file or a tree whose files
  are gone, is now printed as `stale` and fetched again, and under `--offline` it counts as
  absent. A suite whose artifact is empty skips and names `--refresh`, where four said "tree
  digest `e3b0c442…`" and two said "parser fault". An archive is expanded beside its final
  directory and moved into place only once complete. `--update-baseline` does not write when a
  suite errored, or when the rewrite would drop a row this run did not reproduce: it lists the
  rows and exits 1, and `--drop-rows` drops them on purpose.

- **Pull requests run the Hypothesis tier, and Tier 3 runs every week (#1311, #1312).** A
  derandomized `pr` profile caps each property test at 50 examples, so the 549 tests run on
  every pull request in about 18 seconds; the nightly run keeps the full budget and a fresh
  seed. The exhaustive and formal Tier 3 gated releases and ran nowhere else, so a change
  that broke a sweep surfaced when a tag was pushed. It now also runs on Sundays and on
  demand, and a scheduled failure opens an issue that names the steps that failed.
- **A test that reads a wall clock runs only in the serial tier (#1311).** Six tests
  asserted a wall-clock ratio or bound under xdist, and one, the linearity bound on
  `normalize`, failed a required matrix leg on a loaded runner. They are now `serial`,
  the Hypothesis runs deselect `serial`, and `tests/test_serial_tier.py` scans `tests/`
  with `ast` and fails a test that reaches `perf_counter`, `monotonic`, `time.time` or
  `timeit` without the marker.

- **Every pull request's commits are checked for attribution, not only for a sign-off (#1335).**
  The policy put an AI assistant in an `Assisted-by:` trailer and a person in
  `Signed-off-by:`, and nothing enforced it: 78 commits on `main` named Claude in
  `Co-Authored-By:`, and 170 were authored at `noreply.com`, which GitHub credits to no
  account. The required DCO check now fails a commit that names an AI tool in an authorship
  or sign-off trailer, or whose author address is at a no-reply domain other than GitHub's,
  a reserved example domain or a local host. `pre-commit install` adds the same check as a
  commit-msg hook, and `.mailmap` folds the two old identities into one. History is not
  rewritten.

- **The crate root no longer holds the Python extension, and the pure build reports its own dead code (#1309, #1310).**
  The `#[pymodule]`, the four exception types and the Python warning path moved from
  `src/lib.rs` to `src/py/mod.rs`, and poisoned-lock recovery moved to `src/lock.rs`, so
  `src/lib.rs` names the `extension-module` feature once, on `mod py`. The crate-wide
  `allow(dead_code)` for the pure build hid 36 items, all reached only from the Python shims.
  They are now gated on the feature, or on the feature and the unit tests; the 11 error
  variants only the binding raises carry a per-variant allow. The context-dictionary
  transliteration is among them, because the Rust API has no entry point for it. A new test
  pins every name `disarm._core` exports.

- **Releases build from committed lockfiles (#1328).** `Cargo.lock` was ignored, so every wheel,
  crate and binding was built from whatever versions crates.io offered at publish time, and
  `cargo deny` and `cargo audit` checked a graph resolved that day. The core and the four
  binding workspaces now commit their lockfiles, the publish path builds with `--locked` (a
  binding's lockfile moves only its core, to the version the release publishes), and the
  audits, the SBOM and the dependency report read the committed files. A pull request whose
  lockfile no longer matches its manifest fails in CI rather than at release.

- **`CHANGELOG.md` keeps one minor series, and CI accepts the move that keeps it so (#1334).**
  The file was 6,243 lines for 0.15.0 to 0.21.0; it now holds 0.21.0 in 225. 0.15.0 to 0.20.0
  moved verbatim to one page per minor series under `docs/changelog/`, as 0.1 to 0.14 already
  had. CI's changelog guard failed any `CHANGELOG.md` edit that consumed no fragment, so a move
  could only ride along with a release. It now also passes an edit in which whole released
  sections leave and only the `Releases before …` line changes besides, when every removed line
  arrives verbatim, in order, on its series' page in the same pull request
  (`scripts/check_changelog_archive.py`). A hand-written entry still fails.

- **The Java legs restore Gradle's downloads instead of fetching them on every run (#1316).**
  Each of the six legs downloaded the Gradle distribution, the Kotlin plugin and the test
  dependencies from services.gradle.org, the plugin portal and Maven Central, and a 429 from
  Maven Central and a plugin-portal miss each failed a required check. `ci.yml` now restores
  `~/.gradle/caches/modules-2` and `~/.gradle/wrapper/dists` before Gradle runs, keyed per OS
  on the Gradle build files and the wrapper properties, and the weekly run saves the entry
  that every pull request reads.

- **CI tests the Rust core with no features, with the defaults and with every feature group
  (#1314).** The macOS and Windows job runs the last of these, and lint adds a clippy run on the
  defaults. `--all-features` is not one of them: it takes in `extension-module`, which links
  without libpython, and `embed-dicts`, which reads dictionaries a checkout does not carry.
  `scripts/check_lockfiles.py` reports a binding that asks the core for a feature only the
  unreleased core declares as a release window, as it does a minor bump, and still fails a
  feature no core declares. The iai benches of the key builders, `search_key_doc`,
  `catalog_key_doc` and `sort_key_doc`, run in a `keys` group, so
  `entry_points::search_key_doc` is now `keys::search_key_doc`.

- **The pipeline oracle covers all 18 steps, and the confusable sweeps cover all four target tables (#1326).**
  The test that checks the double-buffered pipeline against the steps' own functions passed 7 of
  the 18 steps through untouched. It now has a branch for every step, follows each pipeline's own
  name policy, replacement and form, and fails unless every step changes at least one input.
  The Tier 3 fold sweep, the table-value check, the digit-policy test, the token round trips and
  the build-time chained-row check now run over `latin`, `cyrillic`, `arabic` and `hebrew`
  instead of the first two. A property test that asserted nothing is removed.

- **Sixteen core modules index without a panic path (#1308).** `smuggled`, `zalgo`, `deletions`,
  `utils`, `filename`, `contraction`, `digits`, `hostname`, `punctuation`, `encoders`,
  `metadata`, `case_fold`, `collisions`, `reverse`, `invisibles` and `width` held 77 of the
  core's 241 sites under the no-panic lints (`indexing_slicing`, `string_slice`, `expect_used`,
  `unwrap_used`). Each is now a `get`, an iterator, `split_once`, `split_at_checked` or a slice
  pattern, except two that carry `#[expect]` with the invariant that holds them. No output
  changes.

- **What the weekly CI run caches on `main` lasts until a pull request reads it (#1316).**
  A pull request reads only the default branch's caches, and `ci.yml` saves on `main` only
  in its weekly run. `cache-cleanup.yml` deleted every entry created more than 6 hours ago
  on every ref, so the Gradle downloads and the Hebrew dictionary that run saved were gone
  the same day. The sweep now keeps the entries a pull request reads from `main` and still
  sweeps pull request refs. `ci.yml` also saves its Rust build caches and the Gradle
  downloads on `main` only: a pull request's runs saved about 2.4 GB, and with four open
  the repository passed GitHub's 10 GB limit, where eviction removed any entry nobody had
  read for about 25 minutes. `ci.yml` can now also run by hand on `main`
  (`gh workflow run ci.yml --ref main`) to refill those caches without waiting for Monday;
  that run skips the RustSec audit, whose action reports only on a pull request or on the
  schedule. `tests/test_cache_sweep.py` runs the sweep and holds its list to what `ci.yml`
  saves.

- **CI builds rustdoc with warnings denied, and fails a rendered page that cites an issue (#1295).**
  The new *Rustdoc* job runs `cargo doc --no-deps` with `RUSTDOCFLAGS="-D warnings"`, so a
  broken intra-doc link fails the pull request instead of reaching docs.rs. It then runs
  `scripts/check_rustdoc_issue_refs.py` over the rendered pages, which fails on any `#NNNN`
  outside a Unicode standard number such as `UAX #9`. `all-ok` requires the job. There is no
  allowlist: the rendered docs and the Python docstrings were already at zero. CONTRIBUTING.md
  states the rule: the first line of a public doc says what the item does, and issue numbers
  go in the commit, the fragment or a `//` comment.

- **The transliteration engine, normalization and the generated tables index without a panic
  path, and finished modules deny the no-panic lints (#1308).** `transliterate`, `normalize`,
  `compose` and the table lookups held 75 of the core's sites under the no-panic lints; 74 are
  now a `get`, an iterator, `as_chunks`, `split_at_checked` or a slice pattern, and two carry
  `#[expect]` with the invariant that holds them. The 24 modules with no site left deny the
  seven lints outside tests, and `clippy.toml` exempts test code. No output changes.

- **The C ABI shim denies the no-panic lints the other four bindings deny (#1341).** The
  PyO3, Node, Ruby and Java shims reject `unwrap_used`, `expect_used`, `indexing_slicing`,
  `string_slice`, `panic`, `todo` and `unimplemented` outside their tests; the safer-ffi shim
  in `bindings/cabi` did not, and its clippy job would have let the next `unwrap` through. It
  now carries the same block. Its one hit, an `unwrap` on an empty string that could not fail,
  builds the empty C string from safer-ffi's static empty value instead. A test checks that all
  five shims deny the same seven lints. No output changes.

- **The anomaly detector and the script lookups index without a panic path (#1308).**
  `anomalies` and `scripts` held 39 of the core's sites under the no-panic lints
  (`indexing_slicing`, `string_slice`, `expect_used`, `unwrap_used`). Each is now a `get`, an
  iterator, `split_at_checked`, `split_first` or a slice pattern, and none needs an `#[expect]`.
  `anomalies`, `scripts`, `whitespace` and `log_injection` deny those lints, with `panic`,
  `todo` and `unimplemented`, outside the tests. No output changes.

- **The rustdoc CI job saves its Rust build cache on `main` only (#1293).** The job and
  the cache sweep that keeps `main`'s entries merged in parallel, so the job saved a cache
  on every pull request and the sweep did not keep its `main` entry.
  `tests/test_cache_sweep.py` failed on `main` until this change.

- **The preset fast-path guard and the metadata lookup index without a panic path (#1308).**
  `presets/guard.rs`, `presets/text.rs` and `api/metadata.rs` held 9 sites under the no-panic
  lints. The guard walks its steps with `split_first` and scans ASCII through `get`, and two
  sites carry `#[expect]` with the invariant that holds them. The three modules deny the seven
  lints outside tests. No output changes.

- **The core takes a target script, digit policy and normalization form as enums, and `Pipeline::new` takes one config struct (#1324, #1325).**
  Below the public API and the Python shims, nothing takes one of the three as a string any
  more: each has one enum in the core with its one token list, and the public enums convert to
  it. The validators and the `.expect`s that guarded them are gone, and so are three tests that
  only kept two copies of a list in step. `Pipeline::new` takes a `PipelineConfig` that every
  profile and the PyO3 constructor write out in full, and the pipeline's steps are an enum that
  `apply_step_into` matches exhaustively, so a new step without an arm does not compile. The
  crate-wide allows for `too_many_arguments` and the two `*_excessive_bools` lints now apply to
  `src/py` only. Error messages, profile steps and every key are unchanged.

- **The emoji scanner and the context dictionary index without a panic path (#1308).**
  `emoji` and `context` held 40 of the core's sites under the no-panic lints. Each is now a
  `get`, an iterator, `chunk_by`, `split_once` or a slice pattern, with no `#[expect]`, and
  the two modules and `grapheme` deny the seven lints outside tests. No output changes.

- **The fast-path equivalence tests reach base + mark pairs and the astral case-fold rows
  (#1342).** `fastpath_gen` had one combining mark, U+0301, so a pair such as U+0441 + U+0327
  turned up only by chance. It now also draws one base, from the Cyrillic and Greek sources of
  the Latin confusable table, `a`-`z` or the Latin-1 letters, followed by one of five marks. A
  new tier-1 test compares guarded and un-guarded output for all 282 case-fold rows above
  U+FFFF, in three probes, through every preset; the tier-3 sweep's astral ranges held none of
  them. With the guard's fold-table check cut to the BMP, it is the only Rust test that fails,
  and with U+0327 left unmarked the new generator fails in 30 of 30 runs, where the old one
  failed in 3 of 30.

- **The confusable fold indexes without a panic path (#1308).** `confusables.rs` held 9 sites
  under the no-panic lints. The single-digit check is a slice pattern, the fold's tail is the
  iterator's remainder, and the span cut and the cycle skip read through `get`. The module
  denies the seven lints outside tests. No output changes.

- **The typed API reaches the core without `expect` (#1308).** `find_confusables` and
  `percent_encode` held the last sites in `api/safety.rs` and `api/text.rs` under the
  no-panic lints, each an `expect` on a core call that validated what the typed argument had
  already fixed. The core now has `confusables::scan_mapped`, which takes resolved scripts,
  and `encoders::Component`. Both modules deny the seven lints outside tests. No output
  changes.

- **The library denies the no-panic lints in every module (#1308).** `src/lib.rs` denies
  `indexing_slicing`, `string_slice`, `unwrap_used`, `expect_used`, `panic`, `todo` and
  `unimplemented` outside tests, for the core and the Python binding alike, and the 41
  per-module attributes that held the burn-down in place are gone, so a new module starts
  under the lints. The last site, a compile-time index in the `STEP_ORDER` check in
  `pipeline.rs`, is a slice pattern. `THREAT_MODEL.md` no longer says that no lint holds the
  core.

- **Upgrade notes have a style guide, and a test holds its limits (#1384).** `changelog.d/README.md`
  says what a note holds: the action, who is affected, the change as code, and what does not
  move, with the measurements left in the pull request. A test caps each upgrade fragment at six
  lines of 100 columns and rejects a comma-grouped count.

- **The build script's Latin-letter check accepts only `Script=Latin` letters (#1386).** A
  non-ASCII target in the Latin confusables table must be a Latin letter, and the pinned list
  the check reads since #1380 held every letter of the blocks it names. Those blocks also hold
  17 Greek letters, 2 Cyrillic letters and U+A788 MODIFIER LETTER LOW CIRCUMFLEX ACCENT, whose
  script is `Common`, so a row folding toward U+1D2B CYRILLIC LETTER SMALL CAPITAL EL would
  have built. The list now leaves those 20 out, and a test holds every code point it accepts
  beyond ASCII to the `Script=Latin` ranges of UCD 17.0 `Scripts.txt`, read from
  `tests/fixtures/ucd_script_ranges.tsv`, which the published crate now ships for that test.
  No row targets one of the 20, so the generated tables do not change.

- **The `translit-rs` deprecation shim leaves the repository (#1315, #1388).** PyPI keeps
  `translit-rs` 0.8.2, which depends on `disarm` and tells users to switch; 0.8.3 is not
  published. The shim package, its publish workflow and its test are deleted.

- **The minimum-version build denies warnings (#1380, #1389).** Rust 1.88 called
  `HANGUL_SYLLABLE_COUNT` dead, because only a compile-time assertion read it, so the CI job
  that builds at the declared `rust-version` ran without `-D warnings`. The Hangul lookup now
  bounds its index by that constant, and the job keeps the workflow's `-D warnings`.

- **Every pytest run in CI names its skips (#1390).** The Python jobs, the Hypothesis passes
  and the weekly formal tier ran without `-rs`, so a log said "73 skipped" and nothing more. A
  skip for a missing tool, for Windows or for the host's Unicode version now shows its reason
  on every leg, and a test holds each workflow's pytest lines to it.

- **The crate-list check cannot skip on the one leg that runs it (#1391).**
  `cargo package --list --offline` works only in CI's Test job, whose wheel build fills
  cargo's cache, and it skipped on all fourteen matrix legs. That job now sets
  `DISARM_REQUIRE_CARGO_LIST=1`, so the check fails there instead of skipping.

- **The C ABI builds its JSON without `json!`, so the no-panic lints see every unwrap
  (#1394).** `serde_json::json!` expands each interpolated value to
  `to_value(&value).unwrap()` inside the macro, where `clippy::unwrap_used` does not look,
  and the 13 call sites then called `.to_string()`, which panics if `Display` fails. The
  reports are now built from `serde_json::Value` and serialized with
  `serde_json::to_string`, whose error is returned. The output of the 11 functions is
  byte-identical. `tests/test_panic_probes.py` fails on a `json!` in any binding's Rust
  source.

## [0.21.0] — 2026-12-05

### Upgrade notes

- **Build slugs with a slug library (#1268, #1269).** `slugify` and every name built on it are
  removed from every binding, with no alias. To keep disarm's romanization, slug its output:
  `slugify(disarm.transliterate(text))` with python-slugify, or pipe `disarm transliterate`
  into a slug tool. `docs/upgrading.md` lists every removed name per binding.

- **Rename the `log-content` feature to `log` (#1270, #1271).** No output changes.

- **Rebuild stored keys built from text that can hold keycaps (#1273, #1275, #1280, #1281,
  #1282, #1284).** `canonicalize`, `canonicalize_strict`, `skeleton_key` and `sort_key` change
  for a keycap (a base, `U+FE0F` or `U+FE0E`, then `U+20E3`) that holds a character the key
  removes, or whose base a later step folds into a digit, `#` or `*`. `search_key`,
  `catalog_key` and every profile do not change. Per-function counts are in #1275 and #1284.

- **Rebuild stored `sort_key` values built under `bg`, `ja`, `ru` or `uk` (#1285).** A keycap
  beside one of 18 characters those languages romanize differently now keys differently.
  `KEY_SCHEMA_VERSION` is 19 after this release, against 16 in 0.20.0.

### Changed (breaking)

- **`slugify` is removed, from the core, the Python package, the CLI and every binding (#1268, #1269).**
  A slug is a presentation format, not a sanitizer, and `slugify` was the largest single surface in the
  library: `src/slugify.rs` was 2,180 lines and the only user of the `regex` crate. Gone from Python:
  `disarm.slugify`, `Slugifier`, `UniqueSlugifier`, `Text.slugify` and the awesome-slugify aliases
  (`Slugify`, `UniqueSlugify`, `slugify_url`, `slugify_filename`, `slugify_unicode`, `slugify_ru`,
  `slugify_de`, `slugify_el`). `disarm slugify` and `disarm s` now exit 2 as an invalid choice. Gone from
  Rust: `api::slugify`, `api::try_slugify`, `api::SlugConfig`, `DisarmStr::slugify` and
  `DisarmStr::try_slugify`. Gone from the bindings: `slugify` in Node (with `SlugifyOptions`), Ruby, Java
  (with `SlugOptions`) and Kotlin (`String.slugify`); the C ABI never had it. The error codes
  `regex_too_long`, `regex_compile`, `unique_slug_attempts_exceeded` and `unique_slug_max_length_too_small`
  no longer occur, and the core no longer depends on `regex`.

- **The `log-content` Cargo feature is removed (#1270, #1271).** It promised TRACE records with
  content samples cut to 80 bytes, but nothing ever called its macro, `tl_trace_content!`. Since
  the feature was added in 0.10.0, a build with it got the same records as a build with `log`.
  The macro, the sample truncation and its 80-byte cap are gone with it, and a manifest that
  names `features = ["log-content"]` no longer resolves. No record at any level carries input or
  output text: `tests/logging.rs` enables TRACE, drives the boundaries that see the input, and
  checks every record they emit.

- **A character a preset removes no longer hides a keycap's base or mark (#1273, #1275).**
  `KEY_SCHEMA_VERSION` goes 16 to 17. The invisibles step's selector rules read the text as that
  step saw it. A control or zero-width character between a keycap base and its `U+FE0F`, or
  anything the preset removes between the `U+FE0F` and its `U+20E3` (a tag, a noncharacter,
  another selector, CGJ, private use), hid the base or the mark. `canonicalize`,
  `canonicalize_strict`, `sort_key` and `skeleton_key` then kept a bare `U+20E3`, which reports
  `enclosing_mark` although the input did not: `1` NUL `U+FE0F` `U+20E3` gave `1` `U+20E3`, and
  gives `1`. `strip_format` dropped the selector of a registered base behind a control or
  zero-width character, and now keeps it. The rules read past what the preset removes; every
  preset that runs the step removes both classes.

- **The keycap rule reads the keycap a preset will output, and takes either selector (#1280,
  #1281, #1282, #1284).** `KEY_SCHEMA_VERSION` goes 17 to 18. The comparison presets remove a
  keycap's selector together with its `U+20E3`, inside `StripInvisible`, and some of them change
  the text afterwards. A later fold could turn the base into a keycap base: `skeleton_key` runs
  NFKC after the step, so a fullwidth `U+FF11` keycap became `1` `U+20E3` where a plain `1`
  keycap became `1`, and `canonicalize` and `sort_key` did the same through their own folds. And
  `sort_key`'s transliteration removes 445 code points (the Cyrillic hard and soft signs among
  them) that hid a keycap's base or mark. Each of the four presets now reads a table of those
  characters for its `digit_policy`, `src/tables/data/keycap_later_steps.tsv`, which
  `scripts/gen_keycap_later_steps.py` measures from the presets and CI checks is current. A
  text-style keycap (a keycap base followed by `U+FE0E` `U+20E3`) is now a keycap: the detector
  exempts it as it does the emoji form, and the comparison presets remove its selector and mark
  together. Before this,
  `strip_format` turned a keycap written with both selectors, which reports `invisible`, into
  the text form, which reported `enclosing_mark`.

- **`sort_key` with a `lang` reads the keycap that language will output (#1285).** The keycap
  rule removes a keycap's selector and `U+20E3` together, and reads what a later step of the
  preset folds or removes from a table measured with no language. A language folds and removes
  its own characters. Under `lang="ja"`, `U+30FC` maps to nothing where the default gives `-`,
  so between a digit and its selector it hid the base:
  `sort_key("1" + chr(0x30FC) + chr(0xFE0F) + chr(0x20E3), lang="ja")` was `1` and a bare
  `U+20E3`, and is `1`. Under `bg`, `ru` and `uk` a hard or soft sign the default removes is
  romanized, so the rule paired the selector with a keycap the key did not have, and the key differed from the same text without the selector.
  The step now asks the caller's language about the character it reads and keeps the table
  where the language agrees with the default. Every other preset passes no language and links
  no transliteration through this. `scripts/gen_keycap_later_steps.py --check`, which CI runs,
  now also sweeps `sort_key` under every language in `list_langs()`, and finds no failure where
  it found 11 code points in four languages before.

### Fixed

- **A character a later strip removes no longer hides a selector's base in `strip_invisible_marks` (#1279, #1283).**
  The step keeps `U+FE0E` and `U+FE0F` only after a base Unicode registers for them, and a Mongolian
  selector only after a Mongolian letter, and it read the base as the raw last character.
  `strip_bidi`, `strip_plane14`, `strip_control`, `strip_zero_width` and `strip_pua` run after it in
  the same pipeline, so a character one of them removes, placed between the base and the selector,
  hid the base. With `strip_control=True`, `#` NUL `U+FE0F` gave `#`, and `1` NUL `U+FE0F` `U+20E3`
  twice gave two bare `U+20E3`, which report `enclosing_mark` although the input did not. The step
  now reads the base past what the pipeline's later strips remove, so `#` NUL `U+FE0F` gives `#`
  `U+FE0F`. Over every scalar such a pipeline removes on its own, with all five strips on, 192
  scalars besides `U+FE0E` added `enclosing_mark` to that keycap text and 141,433 cost `#` its
  selector; now none does. `U+FE0E` is a selector itself and the first one wins (#1282). The step
  keeps its place in the order, gives the same output as before when it runs alone, and is in no
  profile, so no profile moves.

- **A character a later strip removes no longer hides a keycap from `demojize` in a pipeline (#1286).**
  The step names a keycap from its base, its selector and `U+20E3`, and it used to read them as
  written.
  `strip_control`, `strip_zero_width` and `strip_pua` run after it in the same pipeline, so a
  character one of them removes, placed inside the keycap, hid it: with `strip_control=True`,
  `1` NUL `U+FE0F` `U+20E3` gave `1` and a bare `U+20E3`, and twice over it reported
  `enclosing_mark`, which its input did not. With a replacement string the selector stayed as
  well, and the output held the whole keycap emoji the step was asked to replace. The step now
  reads a keycap past what the pipeline's later strips remove. Over every scalar that the three
  strips remove between two digits and `demojize` alone keeps, 141,282 left a bare keycap and
  55 added a kind; now none does. `ml_corpus_normalize` runs the step, and its output moves:
  `1` NUL `U+FE0F` `U+20E3` gives `keycap: 1`, where it gave `1`. `strip_accents` also runs
  later and does not count, because a mark on the digit is visible text; 2,579 such marks still
  cost that profile the keycap's name. Standalone `demojize` and a pipeline with none of the
  three strips are unchanged.

### Performance

- **`strip_format` and `strip_obfuscation` no longer link the keycap table of #1284, and CI now runs the wasm table check (#1287).**
  #1284 added `keycap_later_steps` (1,107 rows) for the four presets whose later steps move a
  keycap. The invisibles step read it behind a runtime field, so every surface that links the
  step carried it, about 9 KB on `wasm32-unknown-unknown`. `strip_obfuscation` reached 400,946
  bytes against its 400,000 ceiling in `tests/test_wasm_table_coupling.py`, and nothing noticed:
  the test is `slow` and skips without the wasm target, which no CI job installed. The step now
  picks a reader at compile time from the preset's const policy, so a preset that never reads
  the table does not link it. Measured with `scripts/wasm_size_probe.py`, `strip_format` is
  75,241 bytes (84,359 before) and `strip_obfuscation` 391,805 (400,946); `canonicalize`,
  `canonicalize_strict` and `has_anomalies` read the table and keep it. A new `wasm-size` job
  in `ci.yml` installs the target and runs the test with `DISARM_REQUIRE_WASM` set, so a missing
  target fails instead of skipping. No output changes.

### Documentation

- **The `translit-rs` shim's README lists the 14 names it can no longer import (#1268, #1272).**
  `packaging/translit-rs-deprecation` depends on `disarm>=0.9.0,<1` and said the transform API,
  `slugify()` included, was unchanged. `is_safe_hostname`, `SafeHostnameDetails` and
  `sanitize_user_input` have been gone since 0.9.1, and 0.21.0 removes `slugify` and ten related
  names. The README and the package docstring now give the replacement for each, and
  `tests/test_translit_shim_docs.py` fails if disarm drops another `translit-rs` 0.8.1 name that
  the README does not list. PyPI shows the new text only after a `translit-rs` release.

- **The crate page, the package docstring and `disarm --help` say what the two package manifests
  say (#1294).** All three opened with "Fast Unicode transliteration and text normalization"; they
  now lead, as `Cargo.toml` and `pyproject.toml` do, with Unicode canonicalization and TR39 visual
  confusable analysis for text security. The README no longer says disarm "performs no escaping"
  while it exports `escape_html` and `percent_encode`: the presets do no escaping, and the two
  encoders are there for the output sink, called by the caller. The API module docs stop calling
  the shipped C ABI "planned", and the PyPI classifiers drop `OS Independent`, which contradicted
  the three platform classifiers beside it. `tests/test_public_metadata.py` holds all four.

### Internal

- **The Lean `Invisibles` model follows `strip_format` and the keycap rule again (#1267, #1274).**
  Since #1135 the rendering policy keeps `U+FE0E` and `U+FE0F` only after a base Unicode
  registers for them, and the model still kept them after any base, so the differential test
  agreed on 480,607 of 599,593 `strip_format` cases. The model now reads a registration
  predicate, models the #1158 rule that removes `U+FE0F` `U+20E3` after a keycap base as a
  pair, and adds `#`, `U+2764` and `U+20E3` to its alphabets. `strip_tags`, `strip_format`
  and `canonicalize` agree on 3,557,437 of 3,557,437 each, and a premise sweep checks all 371
  registered bases against the library.

- **Dependabot waits 7 days before it proposes a patch release, where it waited 2 (#1276).**
  zizmor 1.33, bumped in this pull request, fails any Dependabot cooldown under 7 days, and
  the workflow lint runs it on `.github/dependabot.yml`. Patch now waits as long as minor in
  all five ecosystems that set a per-semver window; major stays at 14 days and GitHub
  Actions at a flat 7. Security advisories are not held by the cooldown.
  `DEPENDENCY_UPGRADES.md`, `docs/security/supply-chain.md` and the lint job's comment in
  `ci.yml` say so, and no longer claim that the lint changes only when a workflow does.

- **The Lean `Presets` model follows the library again (#1288).** Its differential test still
  ran the model of the code at `595fbda`, and on `main` it disagreed on 3,510,649 of
  28,925,832 comparisons, most of them outside the eight findings it was written for: `|`
  left the confusable maps for `skeleton_key` (#1236), the deletion resolver draws what a
  terminal draws (#1252, #1255), `strip_format` keeps a presentation selector only after a
  registered base (#1135), and the mark cap counts across a class-0 mark (#1034).
  `formal/lean/Presets/Presets/Now.lean` models the code as it is now, and the difftest
  compares the library with it: all 28,925,832 agree. The library's maps at `595fbda` are
  frozen beside the current ones, so regenerating the tables no longer breaks
  `Findings.lean` and `Bounded.lean`, which keep their statements about that commit.
