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

## [0.21.0] — 2026-12-05

### Upgrade notes

- **Build slugs with python-slugify or the slug library of your language (#1268, #1269).** `slugify` and
  every name built on it are removed with no alias. This skips a deprecation cycle: only Rust's
  `api::slugify` and `DisarmStr::slugify` and the awesome-slugify aliases had said they would go, in 1.0.
  To keep disarm's romanization in a slug, pass `disarm.transliterate(text)` to the slug library, as in
  `slugify(disarm.transliterate(text))` with python-slugify. On the command line, `disarm transliterate`
  reads stdin, so its output can feed a slug tool. `docs/upgrading.md` lists every removed name in each
  binding.

- **Replace the `log-content` feature with `log` (#1270, #1271).** `log-content` never emitted a
  record that `log` did not, so the swap changes no output.

- **Keys move only for a keycap with a removed character beside its selector (#1273, #1275).**
  `canonicalize`, `sort_key` and `skeleton_key` move where a keycap base, `U+FE0F` and `U+20E3`
  have a control or zero-width character before the selector, or a character the key removes
  between the selector and the mark; `canonicalize_strict` moves only on the second case.
  Measured over every scalar value: 141,731 code points move `canonicalize`, `sort_key` and
  `skeleton_key`, 137,468 of them private use; 137,918 move `canonicalize_strict`.
  `search_key`, `catalog_key`, `strip_obfuscation`, `normalize_confusables`, `fold_case`,
  `ml_normalize` and every profile do not move. `strip_format` keeps `#` `U+FE0F` across a
  control or zero-width character (65 code points). Reindex stored keys built from text that
  can hold such a sequence.

- **Keys move for keycaps on a folded base, beside a `sort_key` removal, or with `U+FE0E`
  (#1280, #1281, #1282, #1284).** Measured over every scalar value in five keycap contexts:
  `canonicalize` and `canonicalize_strict` move on 142,050 code points, `skeleton_key` on
  142,054 and `sort_key` on 142,817, under the default `digit_policy`. Almost all are a
  character the key removes before a text-style selector (137,468 of them private use); the rest
  are bases a later step folds into a digit, `#` or `*`, and the 445 code points `sort_key`
  removes. The table is measured per `digit_policy`; `sort_key` with a `lang` reads the default
  language's. `search_key`, `catalog_key`,
  `strip_obfuscation`, `normalize_confusables`, `fold_case`, `ml_normalize`, `strip_format` and
  every profile do not move. `has_anomalies` no longer reports a text-style keycap on a digit,
  `#` or `*`. Reindex stored keys built from text that can hold such a sequence.

- **`sort_key` keys move under four languages for a keycap beside a character the language
  romanizes otherwise (#1285).** `KEY_SCHEMA_VERSION` goes 18 to 19. Measured under every
  language in `list_langs()`, over every scalar value whose romanization the language changes,
  in six keycap contexts (the character with `U+FE0F` or `U+FE0E` and `U+20E3`, with `1` before
  it, or between the selector and the mark): 18 code points move, in `bg` (5), `ja` (2), `ru`
  (8) and `uk` (3). A `sort_key` with no `lang`, every other key builder, every preset and every
  profile do not move, and neither does any row of the key-stability fixture. Reindex stored
  `sort_key` values built with one of those four languages from text that can hold a keycap.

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
