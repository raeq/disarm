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
`scripts/wasm_size_probe.py` measures it. `tests/api_surface_contract.rs` lists the
public functions that still break the rule, against an allowlist that may only shrink.

**Deprecation schedule.** A function that a builder replaces carries
`#[deprecated(since = "0.22.0", note = "use …")]` from 0.22.0 and is removed at 1.0. Where
the plain name is the wide form, it comes back at 1.0 as the one-argument shortcut.

| Deprecated in 0.22.0 | Use |
| --- | --- |
| `canonicalize_with`, `canonicalize_strict_with`, `strip_obfuscation_with` | `Canonicalize`, `CanonicalizeStrict`, `StripObfuscation` with `.digit_policy(..)` |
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
stays where it is either way.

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
| `embed-dicts` | — | Embeds the compiled Arabic/Persian/Hebrew context dictionaries into the Python extension (otherwise it loads them at runtime). Only the extension transliterates with context, so the feature has no effect on the Rust API. |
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
