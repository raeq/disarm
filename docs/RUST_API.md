# Rust API & semver policy

`disarm` ships two surfaces from one crate, governed by **two independent
stability policies**:

| Surface | Where | Stability |
| --- | --- | --- |
| **Rust crate** | `disarm::api` + error types | semver, described below |
| **Python package** | `import disarm` | the pinned Python API (enforced by `tests/test_api_stability.py`) |

A change can be breaking for one and not the other. The Rust semver version (the
crate `version` in `Cargo.toml`) and the Python distribution version are kept in
lockstep numerically, but the guarantees below apply only to the Rust surface.

## The public Rust surface

The **only** semver-governed Rust API is:

- the [`disarm::api`](https://docs.rs/disarm/latest/disarm/api/) module — the
  idiomatic, `pyo3`-free function surface, its parameter/builder types
  (`TargetScript`, `NormalizationForm`, `UrlComponent`, `ReverseLang`,
  `Platform`, `Scheme`, `OnUnknown`, `AmbiguousWidth`, `EmojiStyle`, `OnMalformed`,
  `Preset`, `Transliterate`, `Canonicalize`, `SanitizeFilename` and the other builders,
  `AutoLangInspection`, `HostnameAnalysis`, `AnomalyReport`, `AnomalyKind`, `AnomalySeverity`, `Finding`, …), and the
  [`DisarmStr`](https://docs.rs/disarm/latest/disarm/trait.DisarmStr.html)
  extension trait (re-exported at the crate root);
- the error types [`Error`](https://docs.rs/disarm/latest/disarm/struct.Error.html),
  [`ErrorKind`](https://docs.rs/disarm/latest/disarm/enum.ErrorKind.html), and
  [`ErrorMode`](https://docs.rs/disarm/latest/disarm/enum.ErrorMode.html).

Some of `disarm::api` compiles only with its cargo feature; [Feature flags](#feature-flags)
lists which.

The public enums are `#[non_exhaustive]` and implement `FromStr` + `Display`; the
no-op-returning transforms (`strip_accents`, `fold_case`, …) return `Cow<'_, str>` and
borrow on the unchanged path, and `normalize_confusables` returns one inside a `Result`.
Pure functions are `#[must_use]`.

### Wide functions get builders

A function with more than two parameters, or with a parameter that selects a mode, gets
a builder named for the operation (`Canonicalize`, `SanitizeFilename`, `Transliterate`):

- `new()` carries the plain function's defaults, and `Default` is the same value;
- each option has one setter, which takes the builder by value and returns it;
- `run(text)` runs it, or `try_run(text)` where it can fail;
- the plain function (`canonicalize(text)`) stays as the default-options shortcut;
- a mode is a `#[non_exhaustive]` enum with `as_str`, `FromStr` and `Display`
  (`Scheme`, `EmojiStyle`, `AmbiguousWidth`, `OnMalformed`, `Preset`), never a `&str` or
  a `bool`;
- no new `_with` functions.

The rule covers options and modes, not plain data parameters. Three functions are exempt
for that reason:

- `find_key_collisions(values, key, lang)` takes three data parameters and no mode: the
  values to compare, the `KeyForm` to compare them by, and the language of the key.
- `nearest_match(value, candidates, max_distance)` takes three data parameters and no
  mode. The distance limit is part of the question asked.
- `get_pipeline(profile)` takes a preset name that a caller may only learn at run time,
  from configuration or a request. `Preset` also lists presets that `get_pipeline`
  cannot build, so the enum is not the right type for the argument.

```rust
use disarm::api::{self, Canonicalize, DigitPolicy, Platform, SanitizeFilename};

assert_eq!(api::canonicalize("g\u{966}\u{966}gle").unwrap(), "g00gle");
let tr39 = Canonicalize::new().digit_policy(DigitPolicy::Tr39);
assert_eq!(tr39.try_run("g\u{966}\u{966}gle").unwrap(), "google");

let name = SanitizeFilename::new()
    .platform(Platform::Windows)
    .max_length(64)
    .try_run("report: final?.pdf")
    .unwrap();
assert_eq!(name, "report_final.pdf");
```

[`Transliterate`] also collapses the mutually-exclusive Cyrillic schemes into [`Scheme`]
(so the illegal `iso9 && gost` state can't be built) and folds the replacement string into
[`OnUnknown`].

A builder holds option values and nothing else. It must not match on a runtime value to
pick a step list, hold an `Option<&dyn Fn>` that stays `None`, or reach the preset engine
through a recursive dispatch: each of these links every step table into every entry point.
`scripts/wasm_size_probe.py` measures it. `tests/api_surface_contract.rs` fails on a
public function that breaks the rule unless it is deprecated or one of the three exempt
functions above, which it lists with their reasons.

**Deprecation schedule.** A function that a builder replaces carries
`#[deprecated(since = "0.22.0", note = "use …")]` from 0.22.0 and is removed at 1.0. Where
the plain name is the wide form, it comes back at 1.0 as the one-argument shortcut.

| Deprecated in 0.22.0 | Use |
| --- | --- |
| `canonicalize_with`, `canonicalize_strict_with`, `strip_obfuscation_with` | `Canonicalize`, `CanonicalizeStrict`, `StripObfuscation` with `.digit_policy(..)` |
| `normalize_confusables_with` | `NormalizeConfusables` with `.target(..)` and `.digit_policy(..)` |
| `find_confusables_with` | `FindConfusables` with `.target(..)` and `.allowed_scripts(..)` |
| `search_key_with`, `sort_key_with` | `SearchKey`, `SortKey` with `.lang(..)` and `.digit_policy(..)` |
| `catalog_key`, `catalog_key_with` | `CatalogKey` with `.lang(..)`, `.scheme(..)` and `.digit_policy(..)` |
| `ml_normalize` | `MlNormalize` with `.lang(..)`, `.emoji_style(EmojiStyle::..)`, `.fold_case(..)` |
| `is_canonical(text, preset)` | `IsCanonical::new().preset(Preset::..)` |
| `analyze_hostname_with` | `AnalyzeHostname::new().contractions(..)` |
| `demojize`, `demojize_with`, `DisarmStr::demojize` | `Demojize` with `.strip_modifiers(..)` and `.on_unknown(..)` |
| `terminal_width`, `grapheme_width` | `TerminalWidth`, `GraphemeWidth` with `.ambiguous_width(AmbiguousWidth::..)` |
| `sanitize_filename` | `SanitizeFilename` |
| `decode_to_utf8` | `DecodeToUtf8` with `.on_malformed(OnMalformed::..)` |
| `strip_log_injection` | `StripLogInjection` |

`is_suspicious_hostname` changed in 0.22.0 rather than being deprecated: it returns the
`bool` verdict, and `analyze_hostname` returns the `HostnameAnalysis`.

The bindings keep their own surfaces ([BINDINGS.md](BINDINGS.md)) and call the
builders under their shims; a binding's signature does not change when a Rust one does.

`api::CONFUSABLES_VERSION` (and `api::confusables_version()`) is a special case: the
*item* is semver-governed like any other, but its **value** is bundled data and moves
with a table refresh, which the semver policy already allows without a breaking bump.
Do not pin behaviour to a specific value — read it, report it, compare it.

Everything else is an implementation detail and carries **no** guarantee:

- modules declared `pub(crate)` (the Layer-1 algorithm cores);
- the three `#[doc(hidden)] pub` modules (`emoji`, `transliterate`, `tables`),
  exposed only so the in-repo Criterion/iai benchmarks — separate crates that can
  see just `pub` items — can measure the cores directly. They are excluded from
  docs.rs and from `cargo-semver-checks`. Do not depend on them.
- the `extension-module` feature and the `disarm._core` PyO3 layer.

If you find yourself reaching past `disarm::api`, please open an issue — the
missing capability belongs in `api`.

## What counts as a breaking change

Following [SemVer](https://semver.org/) and the
[Rust API guidelines](https://rust-lang.github.io/api-guidelines/), a **major**
bump is required to:

- remove or rename a public `api` item, or change a function signature;
- add a field to a public struct that is **not** `#[non_exhaustive]`, or a
  variant to a non-`#[non_exhaustive]` enum;
- raise the MSRV (see below).

A **minor** bump covers additive changes: new `api` functions, new
`#[non_exhaustive]` enum variants, new struct fields behind `#[non_exhaustive]`.

The public enums (`ErrorKind`, `TargetScript`, `NormalizationForm`, …) are marked
`#[non_exhaustive]` precisely so new variants are a minor, not major, change —
always include a `_ =>` arm when matching them.

Note: **data-driven output is not semver-stable, and this covers the security
surfaces and the key builders too.** Transliteration output (Unicode tables,
romanization standards), the confusable/security functions —
`normalize_confusables`, `strip_obfuscation`, `is_suspicious_hostname`, and the
`canonicalize*` presets — **and the three key builders `search_key`,
`catalog_key` and `sort_key`** all change behavior when the bundled Unicode /
TR39 tables are updated, with no signature touched. *When* they are allowed to
change differs, and the line is drawn by whether the key-stability fixture watches
the function rather than by what it is called: the **eight** functions
`tests/test_key_stability.py` recomputes — the three key builders plus
`canonicalize`, `canonicalize_strict`, `strip_obfuscation`, `normalize_confusables`
and `fold_case` — are confined to minor releases by the contract in the next
section. Everything else named here, including `is_suspicious_hostname` and the
transliteration output, may move in any release. For example, #336 extended
`normalize_confusables` with cross-script pairs absent from upstream TR39 17.0,
which changes what a deployed filter chain catches. Such changes are documented
in the changelog but are **not** treated as semver-breaking. **Pin a version if
you need byte-stable output — this applies to security-filter behavior (what
`is_suspicious_hostname` flags), not just romanization.** The bundled data
vintage per release is recorded in [provenance.md](provenance.md).

## Key stability — what a stored key is worth

`search_key`, `catalog_key` and `sort_key` exist to produce a value you **store**
and compare later, so "not semver-stable" costs more for them than for a function
whose output you look at once. Until #644 the clause above named four other things
and not these three, which left the question open. It is answered here:

> **A patch release never changes key-builder output. A minor release may.**

That is the contract, and it is what a consumer can plan against:

| upgrade | what it means |
| --- | --- |
| `0.14.0` → `0.14.3` | Nothing to do. A key you stored still compares equal. |
| `0.14.x` → `0.15.0` | Read the changelog's **Upgrade notes** first. Treat it as a possible reindex until they say otherwise. |
| `0.15.x` → `0.16.0` | Read the changelog's **Upgrade notes** first: `KEY_SCHEMA_VERSION` goes 3 → 9 in six steps, and the table there names what moved at each one. |
| `0.16.x` → `0.17.0` | Read the changelog's **Upgrade notes** first: `KEY_SCHEMA_VERSION` goes 9 → 10 in one step, and the table there names the twelve changes it records and what each moves. |
| `0.17.x` → `0.18.0` | Read the changelog's **Upgrade notes** first: `KEY_SCHEMA_VERSION` goes 10 → 11, for two changes. A key built only from characters assigned before Unicode 18 does not move. |
| `0.18.x` → `0.19.0` | Read the changelog's **Upgrade notes** first: `KEY_SCHEMA_VERSION` goes 11 → 13, for two changes. A key moves only where its text holds one of the 3,738 reserved `Default_Ignorable_Code_Point` code points, or a keycap. |
| `0.19.x` → `0.20.0` | Read the changelog's **Upgrade notes** first: `KEY_SCHEMA_VERSION` goes 13 → 16, for three changes. A key moves where its text holds `"`, the backtick or the vertical bar (on `catalog_key`, on `search_key` under `digit_policy="tr39"` and on `sort_key` under `"preserve"`), or a `BS` or `DEL`. A key built from text that holds none of these does not move. |
| `0.20.x` → `0.21.0` | Read the changelog's **Upgrade notes** first: `KEY_SCHEMA_VERSION` goes 16 → 19, for three changes. A key moves only where its text holds a keycap (a digit, `#` or `*`, a presentation selector, `U+20E3`), or a character the key folds into a keycap base, with a selector and `U+20E3` after it. A `sort_key` with a `lang` also moves where that language romanizes the character beside such a keycap otherwise than the default does: 18 code points, in `bg`, `ja`, `ru` and `uk`. |
| `0.21.x` → `0.22.0` | Nothing to do for a stored key: `KEY_SCHEMA_VERSION` stays 19, and the 23,406 rows of the key-stability fixture do not move. |

The same rule holds in every binding, because they all wrap one core.

### The normalizer is pinned exactly

Every key passes through `unicode-normalization`, and a 0.1.x release of it can move its
Unicode data: 0.1.26 moved normalization from UCD 17.0.0 to 18.0.0. With a caret
requirement, a downstream lockfile chose that version, and with it the keys, while
`KEY_SCHEMA_VERSION` stayed put. So disarm asks for one version:

```toml
unicode-normalization = "=0.1.26"
```

The cost falls on a dependency graph that needs a newer 0.1.x for another crate: it fails
to resolve until a disarm release moves the pin. A bump is a pull request of its own. It
moves `KEY_SCHEMA_VERSION` if any key moves, and when the UCD moves it replaces the
`DerivedAge` fixture that `tests/normalizers_agree.rs` reads, which checks that the other
normalizer in the tree (`icu_normalizer`, through `idna`) gives the same answers for the
code points the new UCD adds. Dependabot does not propose the bump.

### The five the gate watches and the contract did not cover (#733)

`tests/test_key_stability.py` recomputes **eight** functions against a stored fixture. The
paragraph above names **three**. The other five were watched and uncovered, and their
docstrings said nothing either way — so a reader asking "may I store this?" got no answer
for the entry point most likely to be stored.

| function | watched by the gate | covered above | inline note |
| --- | --- | --- | --- |
| `search_key`, `catalog_key`, `sort_key` | yes | yes | yes |
| `canonicalize` | yes | **now yes** | **now yes** |
| `canonicalize_strict`, `strip_obfuscation`, `normalize_confusables`, `fold_case` | yes | **now yes** | **now yes** |

**The contract extends to all eight.** A patch release never changes any of their output;
a minor release may. That was already the *behaviour* the gate enforced — the fixture has
watched eight since #644 and a moved row fails CI whichever function moved it — so this
records a promise already being kept rather than making a new one.

`canonicalize` is called out because it is the comparison entry point. It is what the
guide pages hand untrusted text to, it is what a caller reaches for to decide whether two
strings are "the same", and a value you use to decide that is a value you store. It has
moved twice in this release alone — noncharacters (#805) and the combining-mark class
rule (#842) — both listed under *Upgrade notes*, which is exactly the mechanism this
contract exists to point at.


### What a key does *not* promise: it is not closed under concatenation (#787)

The contract above is about time — a key you stored last year. There is a second thing a
caller may not rely on, and it holds *within* one release: **normalizing two fields and
joining them is not the same as joining them and normalizing.**

```python
from disarm import canonicalize

a, b = "a", "\u0301e"  # part B legitimately begins with a combining acute

assert canonicalize(a) + canonicalize(b) == "a\u0301e"  # U+0061 U+0301 U+0065
assert canonicalize(a + b) == "\u00e1e"  # U+00E1 U+0065
```

The two render identically, which is what makes it a comparison bug rather than a display
one. Four surfaces show it — `canonicalize`, `canonicalize_strict`, `sort_key` and
`normalize_confusables` — and three do not: `search_key` and `catalog_key` agree because
`strip_accents` removes the mark either way, and `fold_case` agrees because it normalizes
nothing. So a caller cannot infer the property from one function to another.

This is a property of Unicode normalization rather than of disarm. NFC composes across a
boundary that did not exist before the join, and no implementation can avoid that while
still being NFC.

**Check the boundary, do not normalize the parts.** The cheap test is whether the second
part begins with a non-starter:

```python
import unicodedata


def unsafe_boundary(a: str, b: str) -> bool:
    return bool(a and b and unicodedata.combining(unicodedata.normalize("NFD", b)[0]))


assert unsafe_boundary("a", "\u0301e")  # composes across the seam
assert not unsafe_boundary("a", "example")  # a starter cannot compose backwards
```

Measured over 4,000 random pairs from a 13-character alphabet of bases and marks: **zero
false negatives** — it never calls a boundary safe when the two routes disagree. It errs
the other way, calling 693 boundaries unsafe whose results happened to match anyway, which
is the direction that costs a caller a join rather than a wrong key. (That figure was 813
before #842 stopped `canonicalize` truncating class-0 marks, and 838 before #835 made
`canonicalize` collapse a mark repeated on one base; the check itself did not change, the
text it is measured over did. It is asserted in
`tests/test_concat_normalization.py` rather than trusted, which is how the move was
noticed.)

The rule that follows is one line: **normalize the joined string, not the fields.** If the
fields must be normalized separately — because they are stored that way — then join with a
separator that is a starter **and that survives the pipeline**. Both halves are load-bearing.
`U+0000` is a starter, so the first half admits it; but `canonicalize` strips it as an
invisible, the two parts become adjacent again, and the mark composes exactly as it would
have with no separator at all. A space, `-` or `/` all hold. Test the separator you pick
rather than reasoning from its combining class.

`find_key_collisions` is the exception, and usefully so. It re-reduces the values it is
given rather than comparing them, so the field-wise spelling composes on the way in and the
two land in one group — measured over 600 random pairs, it grouped all 90 that differ. If
you already run a batch through it, a splice upstream of you does not survive the check.
The caveat above is about your own comparison, not about that one.

### This is what has always happened

Measured across every version disarm has published, on 12,285 fixed inputs — the
code points `U+0020`–`U+2FFF` plus a word list in 13 scripts — with each release
installed from PyPI into a clean virtualenv:

| transition | | `search_key` | `catalog_key` | `sort_key` |
| --- | --- | ---: | ---: | ---: |
| `0.9.0` → `0.9.1` | patch | 0 | 0 | 0 |
| `0.9.1` → `0.10.0` | minor | 0 | 19 | 0 |
| `0.10.0` → `0.11.0` | minor | 62 | 73 | 1021 |
| `0.11.0` → `0.11.1` | patch | 0 | 0 | 0 |
| `0.11.1` → `0.12.0` | minor | 0 | 0 | 0 |
| `0.12.0` → `0.13.0` | minor | 0 | 0 | 0 |
| `0.13.0` → `0.14.0` | minor | 147 | 148 | 416 |

Both patch releases moved nothing. Three of the five minors moved nothing either
— which is the reason a consumer could not tell the difference from outside, and
the reason the rule has to be written down rather than inferred.

### The rate understates it, because the characters are common

`0.13.0` → `0.14.0` reads as 1.2% of the 12,285 probes. At word level it is most
of a Cyrillic index, because the Russian soft and hard signs are in the changed
set:

| word | `search_key` on `0.13.0` | on `0.14.0` |
| --- | --- | --- |
| `подъезд` | `podъezd` | `podezd` |
| `Игорь` | `igorь` | `igor` |
| `Соловьёв` | `solovьyov` | `solovyov` |

`adolf` is right and `adolьf` was wrong — the key builders had stopped applying
134 empty table mappings that `transliterate()` honours (#602). Nobody should
want that reverted, which is exactly why the cadence matters: a consumer cannot
tell a release that fixes their keys from one that leaves them alone, and both
are correct behaviour.

### How the rule is kept

By a gate, since #644. `tests/test_key_stability.py` recomputes eight key-producing
functions over a fixed 22,878-row corpus and fails on any change, reporting a
per-function count and a sample of what moved. Regenerating the fixture is the act
of accepting the change, and it belongs in the same commit as the change that
caused it.

Review alone did not catch this, and the history says so. `0.14.0` moved
`search_key` on 4.1% of a 5,030-input corpus, and the change responsible (#602)
was a correctness fix whose diff said nothing about keys — it stopped
`ErrorMode::Preserve` excepting itself from the table's empty mappings. Nobody
reading that diff would have thought *reindex*.

Checked against the published `0.13.0` wheel, the gate reports the movement it was
built for:

| function | rows changed | share of 22,878 |
| --- | ---: | ---: |
| `sort_key` | 3,026 | 13.23% |
| `canonicalize_strict` | 604 | 2.64% |
| `search_key` | 267 | 1.17% |
| `catalog_key` | 267 | 1.17% |
| `canonicalize` | 249 | 1.09% |
| `normalize_confusables` | 249 | 1.09% |
| `strip_obfuscation` | 164 | 0.72% |

Every one of those is a correctness fix, which is the point rather than a
complication: `banĸ.example` really should become `bank.example`, and it still
invalidates a stored key. The gate does not judge whether a change is right. It
makes the change visible, and forces somebody to decide.

What it still does not give a consumer is a signal they can assert in their own
CI. That is `KEY_SCHEMA_VERSION` (#645), which is downstream of this fixture: a
constant is only meaningful once something detects that the thing it counts has
moved.

### What each `KEY_SCHEMA_VERSION` bump moved

The counter starts at 1. Each bump below names the change that made it and what it moved.

Bumped to 2 by #788: raising `strip_zalgo`'s cap to match `is_zalgo`'s threshold
moved `canonicalize` and `canonicalize_strict` on 351 and 340 of the 22,878
key-stability rows. Nothing lost a mark — every moved row is text the old cap had
been truncating.

Bumped to 3 by #835: a nonspacing mark repeated on one base is now dropped, so
`a` + two acutes keys the same as `a` + one. That moved `sort_key` and `canonicalize`
on 11 of the 22,977 rows and `canonicalize_strict` on 13; `search_key`, `catalog_key`,
`strip_obfuscation`, `normalize_confusables` and `fold_case` are byte-identical, and
no row grew.

Still 3 after the correction to that change: the repeat pass runs a second time, after
the confusable fold, because the fold can *create* a repeat rather than merely reveal
one. That moved `canonicalize` on 16 (base, mark) pairs — none of them in the fixture,
which is why it is unchanged. No further bump: those 16 had no stable value to move
away from, since the whole defect was that `canonicalize` answered them differently on
a second call, and neither #835 nor this has shipped.

Bumped to 4 by #815: the seven single-letter Latin small capitals (`ᴀ ᴅ ᴊ ᴘ ᴛ ꜰ ꞯ`)
now fold as confusable *sources*, not only as targets. That moves `catalog_key`, which
carries a confusable step; `search_key` and `sort_key` do not, having none. The fixture
could not have caught it — its corpus held no small capital at all across 22,977 rows,
so 75 were added in the same change and the digest moves for that reason as well.

Bumped to 5 by #833: every confusable-bearing preset normalizes before it folds, so six
rows whose NFKC image had no row of its own were unreachable from every preset. The
image now carries the source's target — `\u03c2` ς to `c`/`с`, `\u0190` Ɛ to `E`,
`\u0237` ȷ to `j`, `\u03a3` Σ to `С`, `\u2502` │ to `ӏ`. That moves `canonicalize`,
`canonicalize_strict`, `strip_obfuscation` and `normalize_confusables`; the three key
builders do not fold confusables through this path and are byte-identical.

Bumped to 6 by #815, for the negative enclosed letters. U+1F150 and U+1F170 fold
on no surface while their positive counterparts fold via NFKC, so a generator offering
"circled" and "circled (negative)" side by side got one neutralised and one through
untouched. 54 rows, and `catalog_key` moves for all of them. The corpus held none of
these either — third time in this cycle that the fixture stayed green through a key
change because its corpus did not sample the class being fixed, so 58 rows were added
with it.

Bumped to 7 by #910: `strip_obfuscation` no longer names emoji. It wrote 1,177 of them
into English words, so a comparison surface was inserting attacker-chosen text into
the value being compared — the same defect as the `llm_guardrail` profile, which moved
in the same change. The emoji is left in place rather than removed: measured over 144
emoji, removal fuses `stop<emoji>now` into `stopnow` every time, while leaving keeps
the words apart every time.

This one the fixture DID catch: its corpus carries 54 emoji, unlike the three classes
earlier in this cycle that it could not see.

Bumped to 8 by #937: the deletion class is resolved rather than only reported. `BS`
and `DEL` now erase the preceding *cell*, before any other step runs, so every builder
carrying the step moves for input containing one — `search_key`, `catalog_key`,
`sort_key`, `skeleton_key` and `ml_normalize`, along with `canonicalize`,
`canonicalize_strict` and `strip_obfuscation`.

Issue #934 recorded resolving this class as out of scope, on the grounds that it is
renderer-dependent and resolution could lose text a reader can see. #937 measured what
an erase actually removes — the cell *before* the control, which in every row of the
paper's released corpus is the attacker's inserted character — and the decision
changed. `strip_format` and the `code_context` profile deliberately keep the old
behaviour, and a lone `CR` stays unresolved everywhere: it is byte-identical to a
classic Mac OS line ending, so only an explicit `resolve_cr=True` takes it.

The fixture was green through the change, for the **fourth** time in this cycle and
for the same reason as the three before it: its corpus held not one `BS`, `DEL` or
lone `CR` across 23,135 rows. 34 were added with this, covering every shape the model
has a rule for — the paper's construction, overstrike bold, a format character and a
combining mark before the control, a rendering `Cf` that does occupy a cell, erasing
past the start of a line, `CRLF`, and the classic Mac row that is why `CR` is opt-in.

Bumped to 10 by #990: `demojize` no longer rewrites characters that are not emoji.
It decided "is this an emoji I have no name for" from block ranges, and `U+2600..27BF`
is Miscellaneous Symbols and Dingbats — so `\u{2606}` WHITE STAR, `\u{2613}` SALTIRE and
775 other code points carrying no emoji property at all were dropped as unknown emoji.
`ml_normalize` is the one key surface that still demojizes, and it stops emptying
**1,312 assigned code points** (4,047 to 2,735 at UCD 15.0.0; 3,996 to 2,693 at 14.0.0,
the two deltas agreeing to the 15.0 additions). Every one of them now round-trips
instead of becoming `""`, so a stored key built from a single such character moves from
empty to the character itself.

The branch itself is unchanged — what reaches it narrowed. An emoji CLDR cannot name is
still dropped, and so is a lone Plane 14 tag, which is the only coverage of that block
`ml_normalize` has (#914). As first merged it also *widened* for one class: a
text-default symbol CLDR cannot name, followed by `U+FE0F` — `\u{00A9}\u{FE0F}` and
`\u{00AE}\u{FE0F}` among 2,141 — which 0.16.0 kept with the
selector dropped and which the branch then deleted, so `ml_normalize("Acme®\u{FE0F}")`
became `"acme"`. A follow-up restored 0.16.0's output before any release carried the
change, so version 10 does not move those keys.

The fixture was green through the change, for the **fifth** time in this cycle and for
the same reason as the four before it: of the moved class its corpus held exactly one
code point, `U+2764`, which CLDR names and which therefore never reached the branch.
Rows covering the class were added with this.

Also under 10, which 0.17.0 released: the deletion resolver ends a line at every break
the detector knows, not only `LF`. A backspace after VT, FF or NEL erased the break
and joined the lines, so `canonicalize("pay\u{85}\u{8}pal")` was `"paypal"` and is
now `"pay pal"`, as the `LF` form always was; rows for all three were added to the
fixture, which had none. A zero-width character at the start of a line no longer
takes a cell (found by the Lean model in `formal/lean/Deletions`); no key moves for
that, since every key builder then strips it.

And `ml_normalize`, the key surface that demojizes, moves for two emoji fixes from
the Lean model in `formal/lean/Emoji`: a fully qualified ZWJ sequence is named whole
(`❤\u{FE0F}\u{200D}🔥` is `heart on fire`, not `red heart fire`; 306 of 1,021 such
sequences), and an emoji dropped for want of a name no longer glues the next word to
the name before it (`I 😀🇦x ok` is `i grinning face x ok`, not `…facex ok`).

And `search_key` and `catalog_key` move for LINE SEPARATOR and PARAGRAPH SEPARATOR.
`transliterate` mapped both to nothing, so they joined the words either side:
`search_key("pay\u{2028}pal")` was `"paypal"` where the `LF` form gives `"pay pal"`,
and it is now `"pay pal"` too. `sort_key` does not move: its transliteration step
runs only on non-Latin text, so these characters reach its `collapse_whitespace`
step intact and become a space there. The fixture had no row with either; two were
added.

Eight more changes moved a stored output under 10 before 0.17.0 shipped it. The
release's *Upgrade notes* in `CHANGELOG.md` list all twelve with what each moves.

And three fixes from the Lean model of the confusable fold, `formal/lean/Confusables`.
`skeleton_key` moves where its key was not a fixed point. Full case folding left
U+0390 as `i` + U+0308 + U+0301, now U+1E2F; a fold that exposed a composition left
U+00A5 + U+0300 as `y` + U+0300, now U+00FD, and U+04AA + U+0327 as `c` + U+0327,
now `c` like U+00E7. A control or zero-width character between a base and its mark
was removed after the last fold, so `a` + U+0001 + U+0300 keyed as `a` + U+0300 and
now keys as U+00E0; and any character the strip steps remove, sitting there, kept
NFKC from composing the pair, so `I` + U+200B + U+0301 keyed as `l` + U+0301 and now
keys as U+00ED, like `I` + U+0301. The fixture does not track `skeleton_key`, so none
of that shows in it.

`canonicalize`, `canonicalize_strict`, `strip_obfuscation`, `normalize_confusables`
and `skeleton_key` also move for the Kirat Rai compositions, whose second element is
a starter rather than a mark: U+16D67 U+16D67 came back as it went in and is now
U+16D68, as its NFC always keyed (and U+16D69, U+16D6A likewise). The fixture had no
Kirat Rai; six rows were added, both forms of each.

And four fixes from the Lean model of the presets, `formal/lean/Presets`, each moving a
key only where it was not a fixed point, so no stable value moves:

* `strip_obfuscation` and `ml_normalize` end with an NFC pass. A control (both) or a
  zero-width character (`ml_normalize`) between two characters that compose was
  stripped after the last step that composes: conjoining jamo U+1100 + NUL + U+1161
  keyed as the two jamo, and the key of that was U+AC00. It is U+AC00 now. The fixture
  had no such row and was green through the change; three were added, and
  `strip_obfuscation` is the column that moves on them.
* `search_key` and `sort_key` under `digit_policy="tr39"` or `"preserve"` run to a fixed
  point: U+A760 keyed as U+A761 and is now `w`; U+01C1 (`search_key`) as `||` and is now
  `ll`; U+0100 (`sort_key`, `tr39`) as U+0101 and is now U+00E3. The default policy does
  not move, and the fixture, which is built under the default, cannot see it.
* The named profiles run to a fixed point, which moves `llm_guardrail`,
  `ml_corpus_normalize` and `normalize_web_input` on strings such as U+00A2 + U+0338
  (was `c` + U+0338, now `c`). Profiles are not in the fixture.
* The output ceiling bounds growth rather than size, after every step. No stored key
  moves: an input over 10 MiB that no step grows is accepted where one with an
  actionable byte was refused, and an input that `ml_normalize`'s emoji naming grows by
  more than 10 MiB is refused where it used to return up to ten times its size.

And `canonicalize`, `canonicalize_strict` and `sort_key` move for a combining mark of
class 0 between the marks on one base (Z1, found by the Lean model in
`formal/lean/Text`). The zalgo cap and the #835 repeat-dropper both reset their count
at a class-0 mark, because canonical ordering treats one as a starter; so `U+034F`,
`U+180B` or a Thai vowel sign between two runs of acutes let a base carry any number of
them, and `a` + acute + `U+180B` + acute kept both acutes. Neither resets there now:
`canonicalize("a" + ("\u{0301}" * 3 + "\u{180B}") * 6)` keeps one acute where it kept
six, as `a` + eight acutes always did. The fixture moved on 6 rows for `canonicalize`
and `sort_key` and 1 for `canonicalize_strict`, all of them the #862 rows that put
`U+0489` between two copies of one mark (`a\u{308}\u{308}\u{489}\u{308}c` keys as
`\u{e4}\u{489}c`, not `\u{e4}\u{489}\u{308}c`); `canonicalize_strict` moves on one of
them only, because it strips `U+0489` from a Latin base before either count runs.
`search_key`, `catalog_key` and `strip_obfuscation` remove every mark and do not move.

And `search_key` and `catalog_key` end with an NFC pass, as `sort_key` and
`ml_normalize` already did (fuzz finding 7 of #1040). A control between two characters
that compose was stripped after the last step that composes, and Kirat Rai composes
with no mark involved and romanizes to nothing, so U+16D67 + U+0016 + U+16D67 keyed as
the two vowel signs and the key of that was U+16D68. It is U+16D68 now, under every
digit policy. A key moves only where it was not a fixed point, so no stable value
moves: no row of the fixture did. It had no such row; three were added, written with
the `\U` escape `scripts/gen_key_fixture.py` now reads, and `search_key` and
`catalog_key` are the columns that would have moved on them.

Bumped to 11 by #1121, for two changes 0.18.0 carries. Neither moves a key built only
from characters assigned before Unicode 18. Measured against 0.17.2 over every
scalar value (alone, after `a`, before U+0301, after `a` + U+0301) and every pair of
code points in `U+0900..=U+0DFF` (alone, after `ba`).

`unicode-normalization` 0.1.26 moved normalization from UCD 17.0.0 to 18.0.0, with no
change here: the requirement floats. 105 code points new in Unicode 18 move. The 68
with a compatibility decomposition move every surface that runs NFKC, so
`canonicalize("\u{209D}")` is `w`, where it kept the character; `normalize_confusables`
and `fold_case` do not move. The 37 new marks move the surfaces that remove marks, so
`search_key("\u{B53}")` is empty: `search_key`, `catalog_key`, `strip_obfuscation` and
`ml_normalize`. `Cargo.toml` now requires 0.1.26, so a consumer's lockfile cannot keep
the old tables under this counter.

And #1094, which merged without a bump: a Brahmic consonant slot with no inherent `a` to
strip no longer opens the consonant context, so a sign slot after it reaches the error mode
instead of being erased. `search_key("\u{9A9}\u{9C5}")` was `\u{9A9}` and is the input.
`search_key` and `catalog_key` move, and nothing else, on 2,380 of the 1,638,400 pairs:
85 first code points, 12 of them assigned, before 28 second ones, none of them assigned.

The fixture was green through both, for the reason recorded above: its corpus held no
character new in Unicode 18 and no such pair. 119 rows were added.

Bumped to 12 by #1103: the 3,738 code points Unicode reserves as
`Default_Ignorable_Code_Point` and has not assigned go, as the assigned ones of #813 did.
`canonicalize("pay\u{E0080}pal")` kept the code point and is `paypal`. Measured against
`0.18.0` over every scalar value (alone, after `a`, before U+0301, after `a` + U+0301),
through the fixture's eight functions, `skeleton_key` and `ml_normalize`: only these
3,738 move. A key moves only where its text holds one of them. The corpus held none, so
12 rows were added.

Bumped to 13 by #1158: a keycap's selector and mark now go together, because removing the
selector alone left a bare enclosing mark that the detector reports, so a sanitizer's output
reported what its input did not. `canonicalize("1\u{FE0F}\u{20E3}")` was `1\u{20E3}` and is
`1`. Measured over the 12 keycap bases in 60 strings against the tree before it, through the
fixture's eight functions, `skeleton_key`, `ml_normalize`, `strip_format` and every profile:
`canonicalize`, `canonicalize_strict`, `sort_key` and `skeleton_key` move on all 60, and
nothing else moves. The corpus held no keycap, so 6 rows were added.

Bumped to 14 by #1236: `"`, the backtick and `|` fold in `skeleton_key` only. TR39 lists
them as printable ASCII sources, and the latin table applied them on every text surface,
so `canonicalize('{"q": "a | b"}')` was `{''q'': ''a l b''}` and is the input. Every move
turns a fold target into its source: `l` into `|`, `''` into `"`, `'` into the backtick.
Measured against the tree before it over every scalar value (alone, after `a`, before
U+0301, after `a` + U+0301), through the fixture's eight functions, `skeleton_key`,
`ml_normalize`, and `search_key` and `sort_key` under the other policies: 36 code points
move. `catalog_key` moves on all 36, since it transliterates `U+01C0`, the tone bars and
the curly quotes to the three before it folds; `canonicalize`, `canonicalize_strict` and
`strip_obfuscation` on 7, the three and their fullwidth and canonical forms;
`normalize_confusables` on 4; `search_key` under `tr39` on 26 and `sort_key` under
`preserve` on 11. `search_key`, `sort_key`, `fold_case`, `ml_normalize` and
`skeleton_key` do not move. U+1FEF, canonically the backtick, now folds to it. The corpus
held none of the three, so 13 rows were added, and 17 of 23,358 rows move.

Bumped to 15 by #1252: `BS` and `DEL` resolve as a terminal draws them. `DEL` changes
nothing, and `BS` moves the cursor back one cell and erases nothing, so only the next
character that takes a cell overwrites it. A character that takes no cell joins the cell
before the cursor, and a control no display draws joins the line's last cell, so a
separator never splits a word. `canonicalize("abc\u{8}")` was `ab` and is
`abc`, and `canonicalize("do not\u{7F}\u{7F}\u{7F} x")` was `do x` and is `do not x`.
`llm_guardrail` and `rag_ingest` stop resolving, so a `BS` there is removed and overwrites
nothing. Measured against the tree before it over every scalar value in three contexts —
after `x` and before a trailing `BS`, after `abc` + `BS`, and between `a` and `DEL` + `b` —
through the fixture's eight functions, `skeleton_key`, `ml_normalize`, `strip_format` and
every profile. A trailing `BS` moves 974,434 code points on `canonicalize`, 974,237 on
`search_key` and `catalog_key`, and 1,111,900 on `ml_normalize`; a `DEL` moves about as
many; after `abc` + `BS`, 6,863 move on every key surface, the characters that take no cell.
`llm_guardrail` and `rag_ingest` move on every scalar after a `BS`. `fold_case`,
`normalize_confusables`, `strip_format`, `code_context` and the other five profiles move on
none. The corpus held 34 rows with a `BS` or `DEL`, and 18 were added for the new cases;
37 of the 23,376 rows move, on the six functions that resolve.

Bumped to 16 by #1255: the resolver counts terminal columns, with the CR rule's measure. A
glyph is a grapheme cluster as wide as `crate::width` measures its composed form, a `BS`
moves back one column, a `TAB` moves to the next stop of eight, and a glyph written into
part of a wide one clears all of it. `canonicalize("x\u{4E2D}\u{8}\u{8}Y")` was `Y\u{4E2D}`
and is `xY`, and `canonicalize("a\u{605}1\u{8}X")` was `a\u{605}X` and is `aX`: a prepended
number sign alone has no width, where #937 gave it a cell. Measured against the tree before
it over every scalar value in three contexts — `x`, the character, `BS`, `Y`; the same with
two `BS`; and `ab`, `BS`, the character — through the fixture's eight functions,
`skeleton_key`, `ml_normalize`, `strip_format` and every profile. After one `BS`, 186 code
points move on the six functions that resolve, `skeleton_key` and `ml_normalize`. After two,
182,718 resolve differently, every wide character among them, and all of them move on
`canonicalize` and `skeleton_key`. After `ab` + `BS`, 665 move: the code points that start a
cluster and on which `occupies_cell` and `crate::width` disagreed. `normalize_confusables`,
`fold_case`, `strip_format` and every profile move on none. A noncharacter still takes no
column, and the Hangul fillers still overwrite, now as wide as a terminal draws them. None
of the 23,376 rows moved, so 12 rows were added, for a wide character after a `BS`, a `TAB`
stop and a cluster that starts after a `BS`.

Bumped to 17 by #1273: a character a preset removes no longer hides a keycap's base or mark
from the selector rules of `StripInvisible`. A control or zero-width character between a
keycap base and its `U+FE0F`, or anything the preset removes between that `U+FE0F` and its
`U+20E3`, left the base and a bare `U+20E3`, which reports `enclosing_mark`:
`canonicalize("1\u{0}\u{FE0F}\u{20E3}")` was `1\u{20E3}` and is `1`. Measured against the
tree before it over every scalar value in three contexts (`1`, the character, `U+FE0F`,
`U+20E3`; `1`, `U+FE0F`, the character, `U+20E3`; `#`, the character, `U+FE0F`) through the
fixture's eight functions, `skeleton_key`, `ml_normalize`, `strip_format` and every profile.
`canonicalize`, `sort_key` and `skeleton_key` move on 141,731 code points: 63 before the
selector (53 controls, 10 zero-width) and the rest after it, 137,468 of them private use.
`canonicalize_strict`, which strips controls and zero-width first, moves on 137,918, all after
the selector. `strip_format` moves on 65: a registered base keeps its selector across a
control or zero-width character. `search_key`, `catalog_key`, `strip_obfuscation`,
`normalize_confusables`, `fold_case`, `ml_normalize` and every profile move on none. None of
the 23,388 rows moved, so 9 were added: a control or a zero-width character before the
selector, and a control, a tag, a selector, a noncharacter, a private-use character or a
format character after it. 22 of their cells differ from the tree before.

Bumped to 18 by #1280, #1281 and #1282: the keycap rule reads the keycap the preset will
output, and takes either presentation selector. A later step of four presets can fold a
character into a keycap base (`skeleton_key`'s `Nfkc` turns `U+FF11` into `1`, and
`canonicalize` folds `U+01A7` to `2`), or remove one beside a keycap (`sort_key`'s
transliteration takes 445 code points, the Cyrillic hard sign among them). The rule ran
before those steps, so the selector went alone and the output kept a bare `U+20E3`:
`canonicalize("\u{1A7}\u{FE0F}\u{20E3}")` was `2\u{20E3}` and is `2`. The answers come
from `src/tables/data/keycap_later_steps.tsv`, which `scripts/gen_keycap_later_steps.py`
measures from the presets for each `digit_policy`; `sort_key`'s `lang` is not measured. And
`U+FE0E` now starts the pair as `U+FE0F` does, because the detector exempts the text-style
keycap too. Measured against the tree before it, under the default digit policy, over every
scalar value in five contexts (the character, then `U+FE0F` or `U+FE0E`, then `U+20E3`;
`1` before it; `1`, `U+FE0F`, the character, `U+20E3`) through the fixture's eight
functions, `skeleton_key`, `ml_normalize`, `strip_format` and every profile:
`canonicalize` and `canonicalize_strict` move on 142,050 code points, `skeleton_key` on
142,054 and `sort_key` on 142,817, almost all of them a removed character before a
text-style selector (137,468 private use and the 4 noncharacters of planes 15 and 16). `search_key`, `catalog_key`, `strip_obfuscation`,
`normalize_confusables`, `fold_case`, `ml_normalize`, `strip_format` and every profile move
on none. 9 rows were added, for a folded base, a `sort_key` removal in either position and
the text-style keycap; 13 of their cells differ from the tree before.

Bumped to 19 by #1285: `sort_key` with a `lang` reads that language's answer for the
character beside a keycap, where the table has the default's. The table is measured with no
language. Under `ja`, `U+30FC` maps to nothing where the default gives `-`, so it hid the
base, and `sort_key("1\u{30FC}\u{FE0F}\u{20E3}", lang="ja")` was `1\u{20E3}` and is `1`.
Under `bg`, `ru` and `uk` a hard or soft sign the default removes is romanized, so the rule
paired the selector with a keycap the key did not have: `sort_key("1\u{44A}\u{FE0F}\u{20E3}",
lang="bg")` was `1a` and is `1a\u{20E3}`, as it is with no selector. Measured against the
tree before it under every language in `list_langs()`, over every scalar value whose
romanization the language changes, in six contexts (the character, then `U+FE0F` or
`U+FE0E`, then `U+20E3`; `1` before it; `1`, the selector, the character, `U+20E3`): 18 code
points move, in `bg` (5), `ja` (2), `ru` (8) and `uk` (3). With no `lang` nothing moves, so
none of the fixture's rows did and none were added: the fixture calls `sort_key` without one.

## MSRV

The minimum supported Rust version is recorded as `rust-version` in
`Cargo.toml`. An MSRV increase is a minor-version change and is called out in the
changelog. (Dev-only tooling — benches, `cargo test --all-targets` — may require
a newer toolchain than the shipped library; that is not part of the MSRV
contract.)

The default build needs Rust 1.88, and so does a build with `default-features = false`.
Turning `hostname` off removes `idna` and the ICU4X crates, which need 1.88, and leaves
no dependency that needs more than 1.85 (`phf` 0.14 and `unicode-segmentation` 1.13 set
that). The crate's own code calls `<[T]>::as_chunks`, stable since 1.88, so the floor
stays where it is either way. CI builds the library at the `rust-version` in `Cargo.toml`,
with and without the default features.

## Feature flags

With no features, `disarm` is the pure-Rust security core: the presets, the confusable
and anomaly detectors, the normalizers and the transliterator, with no `pyo3` and no
`libpython`. `cargo add disarm` adds `hostname` to it. The four groups with no security
role are opt-in, one feature each. The Python extension enables all of them, and each
binding enables the groups it exposes (none of them exposes `encoding`). A group's feature gates its public items only: the tables a security preset reads,
such as the emoji tables behind the keycap rules, are in the core either way.

| Feature | Default | Purpose |
| --- | --- | --- |
| `hostname` | ✅ | `is_suspicious_hostname`, `analyze_hostname`, `AnalyzeHostname`, `HostnameAnalysis`, and the `DisarmStr` methods of the same names. Pulls in `idna` and, through it, ICU4X. A security surface, so it is on by default; `default-features = false` leaves it out. |
| `keys` | — | `search_key`, `sort_key` and `catalog_key`, their builders (`SearchKey`, `SortKey`, `CatalogKey`) and their `_with` forms; `find_key_collisions` with `KeyForm` and `KeyCollision`. |
| `emoji` | — | `Demojize`, `demojize`, `demojize_with`, `replace_emoji` and `DisarmStr::demojize`. [`MlNormalize`](https://docs.rs/disarm/latest/disarm/api/struct.MlNormalize.html) names emoji without it. |
| `fuzzy` | — | `edit_distance`, `nearest_match` and `NearestMatch`. |
| `encoding` | — | `detect_encoding`, `DecodeToUtf8`, `decode_to_utf8` and their types (`EncodingDetection`, `DecodedText`, `OnMalformed`). Pulls in `encoding_rs` and `chardetng`. |
| `extension-module` | — | Builds the `disarm._core` Python extension (pulls in `pyo3`, and turns on every feature above). **Python wheel only** — Rust consumers never enable it; a bare `cargo build --features extension-module` fails to link without an interpreter. |
| `embed-dicts` | — | Embeds the compiled Arabic/Persian/Hebrew context dictionaries into the Python extension (otherwise it loads them at runtime). It has no effect on the Rust API: the published crate carries no dictionary to embed, so `Transliterate::context` loads them at runtime from the directory in `DISARM_DICT_DIR`. |
| `log` | — | Opt-in diagnostic logging via the [`log`](https://docs.rs/log) facade (#208). OFF by default — the shipped artifact has **no** logging code in the hot path unless turned on. Records carry only **metadata** (lengths, lang, mode, flags, counts, durations, error codes) — never input/output text. The *sink* is the consumer's choice (`env_logger`, `tracing-subscriber`, …). A library **must not** set `log`'s `release_max_level_*` — that is the application's call. |

## Verifying the published surface

```bash
# The pure dependency tree must carry no pyo3 (the crates.io core is libpython-free)
cargo tree -e no-dev | grep -qi pyo3 && echo "pyo3 leaked!" || echo "pure core OK"

# What cargo would publish
cargo package --list

# API-compatibility check against the last release
cargo semver-checks check-release
```
