//! Deterministic estimated-cycle benchmarks for the CI hard gate (#234 gate V10).
//!
//! Unlike the wall-clock criterion benches, gungraun (iai-callgrind until 0.17.0, and the
//! `iai` this file and its gate are named for) runs each function once
//! under Valgrind/Callgrind with **cache simulation on**, so the gated metric is
//! **estimated cycles** — deterministic and machine-independent *within an ISA*
//! (and so safe to hard-fail on). Cache simulation (not raw instruction count) is
//! the metric, so cache-layout work (cluster C / #237) is visible to the gate.
//!
//! Mostly doc scale: the 16 KiB persona documents are where a core cluster's cost shows.
//! The `short` cases in `entry_points` are gated too, deliberately. The rule they
//! replace ("short-string numbers are FFI-dominated and must never gate a core cluster")
//! is right for the Python and criterion benches, where a short call is mostly binding
//! overhead; here there is no binding, so a short input measures the core's own per-call
//! setup, which the documents cannot see (`canonicalize` spent ~35K instructions on a
//! 12-character name when this was written). The CI workflow runs this against both the
//! PR and its merge-base and compares **directionally** (regression-only).
//!
//! Requires Valgrind, so it only *runs* in Linux CI; it *compiles* anywhere
//! (the macros emit the harness; Valgrind is invoked at run time, not build time).
#![allow(missing_docs)]

use std::collections::HashSet;
use std::hint::black_box;

use disarm::api::StripLogInjection;
use disarm::api::{canonicalize, canonicalize_strict, strip_obfuscation, MlNormalize};
use disarm::api::{escape_html, percent_encode, UrlComponent};
use disarm::api::{find_confusables, is_confusable, normalize_confusables, skeleton_key};
use disarm::api::{has_anomalies, inspect_anomalies};
use disarm::api::{normalize, DigitPolicy, NormalizationForm, TargetScript};
#[cfg(feature = "keys")]
use disarm::api::{search_key, sort_key, CatalogKey};
use disarm::api::{OnUnknown, Transliterate};

use gungraun::{
    library_benchmark, library_benchmark_group, main, Callgrind, LibraryBenchmarkConfig,
};

#[path = "persona_corpus.rs"]
mod persona_corpus;

/// Build a persona document (setup; evaluated before the measured region).
fn doc(name: &str) -> String {
    persona_corpus::doc(name).expect("persona exists")
}

/// A document the confusable fold actually rewrites: Cyrillic and Greek letters standing in
/// for Latin ones inside Latin words, among real Cyrillic and Greek words. Kept here rather
/// than in `PERSONAS`, whose corpus digest buckets the criterion history; this gate compares
/// against the merge base and has no history to bucket.
fn homoglyph_doc() -> String {
    persona_corpus::build_doc("Москва раураl Ελλάδα gооgle аррlе micrоsоft Αθήνα ")
}

/// The ASCII document with one homoglyph at its end: a check that finds nothing until the
/// last character, so it pays for the whole scan. `is_confusable` on `homoglyph_doc`
/// returned at the first character, about 500 instructions, most of the estimate cold
/// instruction-cache misses, so an unrelated change to code layout moved it past the
/// gate's 5% (#1066: +7.3% on three fewer instructions).
fn late_hit_doc() -> String {
    let mut text = doc("ascii_doc");
    text.push('\u{430}');
    text
}

/// Mixed-script titles, the input `sort_key` and `catalog_key` are for: Cyrillic, Greek and Han
/// words between Latin ones, so the text alternates between runs a key romanizes and runs it
/// keeps.
fn mixed_script_doc() -> String {
    persona_corpus::build_doc(
        "Война и мир (War and Peace), Лев Толстой; Les Misérables; Ἰλιάς; 源氏物語 Genji; ",
    )
}

/// A short, typical per-call input (a name or a field), where call overhead dominates.
fn short_unicode() -> String {
    persona_corpus::SHORT_UNICODE.to_owned()
}

// Core transliterate path across the distinct table/dispatch regimes:
// ASCII fast path, Cyrillic (lang dispatch + BMP), hanzi table, Hangul compute.
// (No `///` here: the `#[library_benchmark]` macro rejects `#[doc]` attributes.)
#[library_benchmark]
#[bench::ascii(doc("ascii_doc"))]
#[bench::cyrillic(doc("cyrillic_doc"))]
#[bench::cjk(doc("cjk_doc"))]
#[bench::hangul(doc("hangul_doc"))]
fn transliterate_doc(text: String) -> usize {
    black_box(
        Transliterate::new()
            .on_unknown(OnUnknown::Ignore)
            .try_run(black_box(&text))
            .unwrap(),
    )
    .len()
}

// Output encoders (#311), fresh-string regime. escape_html on metacharacter-free
// docs exercises the scan + Cow::Borrowed fast path; percent_encode exercises the
// per-byte encode loop (latin = mostly-unreserved, cyrillic = mostly %XX).
#[library_benchmark]
#[bench::ascii(doc("ascii_doc"))]
#[bench::latin(doc("latin_doc"))]
fn escape_html_doc(text: String) -> usize {
    black_box(escape_html(black_box(&text))).len()
}

#[library_benchmark]
#[bench::latin(doc("latin_doc"))]
#[bench::cyrillic(doc("cyrillic_doc"))]
fn percent_encode_doc(text: String) -> usize {
    black_box(percent_encode(black_box(&text), UrlComponent::Query)).len()
}

// strip_log_injection (#307): clean docs exercise the scan + Cow::Borrowed fast
// path (the common all-printable line).
#[library_benchmark]
#[bench::ascii(doc("ascii_doc"))]
#[bench::cyrillic(doc("cyrillic_doc"))]
fn strip_log_injection_doc(text: String) -> usize {
    black_box(
        black_box(StripLogInjection::new())
            .try_run(black_box(&text))
            .unwrap(),
    )
    .len()
}

// ── Romanization, the main entry point: one input per table regime, plus a short call ──
#[library_benchmark]
#[bench::latin(doc("latin_doc"))]
#[bench::mixed_web(doc("mixed_web"))]
#[bench::greek(doc("greek_doc"))]
#[bench::arabic(doc("arabic_doc"))]
#[bench::devanagari(doc("devanagari_doc"))]
#[bench::short(short_unicode())]
fn transliterate_more(text: String) -> usize {
    black_box(disarm::api::transliterate(black_box(&text)).unwrap()).len()
}

// ── Normalization presets ──────────────────────────────────────────────────────────────
#[library_benchmark]
#[bench::ascii(doc("ascii_doc"))]
#[bench::mixed_web(doc("mixed_web"))]
#[bench::homoglyph(homoglyph_doc())]
#[bench::short(short_unicode())]
#[bench::latin(doc("latin_doc"))]
#[bench::mixed_script(mixed_script_doc())]
fn canonicalize_doc(text: String) -> usize {
    black_box(canonicalize(black_box(&text)).unwrap()).len()
}

#[library_benchmark]
#[bench::mixed_web(doc("mixed_web"))]
#[bench::homoglyph(homoglyph_doc())]
fn canonicalize_strict_doc(text: String) -> usize {
    black_box(canonicalize_strict(black_box(&text)).unwrap()).len()
}

#[library_benchmark]
#[bench::mixed_web(doc("mixed_web"))]
#[bench::homoglyph(homoglyph_doc())]
#[bench::short(short_unicode())]
fn strip_obfuscation_doc(text: String) -> usize {
    black_box(strip_obfuscation(black_box(&text)).unwrap()).len()
}

#[library_benchmark]
#[bench::mixed_web(doc("mixed_web"))]
#[bench::cyrillic(doc("cyrillic_doc"))]
fn ml_normalize_doc(text: String) -> usize {
    black_box(
        black_box(MlNormalize::new())
            .try_run(black_box(&text))
            .unwrap(),
    )
    .len()
}

#[cfg(feature = "keys")]
#[library_benchmark]
#[bench::latin(doc("latin_doc"))]
#[bench::cyrillic(doc("cyrillic_doc"))]
#[bench::short(short_unicode())]
fn search_key_doc(text: String) -> usize {
    black_box(search_key(black_box(&text), None).unwrap()).len()
}

// The key builders on ASCII, on clean non-ASCII (accented Latin) and on mixed-script text.
#[cfg(feature = "keys")]
#[library_benchmark]
#[bench::ascii(doc("ascii_doc"))]
#[bench::latin(doc("latin_doc"))]
#[bench::mixed_script(mixed_script_doc())]
#[bench::short(short_unicode())]
fn catalog_key_doc(text: String) -> usize {
    black_box(
        black_box(CatalogKey::new())
            .try_run(black_box(&text))
            .unwrap(),
    )
    .len()
}

#[cfg(feature = "keys")]
#[library_benchmark]
#[bench::ascii(doc("ascii_doc"))]
#[bench::latin(doc("latin_doc"))]
#[bench::cyrillic(doc("cyrillic_doc"))]
#[bench::mixed_script(mixed_script_doc())]
#[bench::short(short_unicode())]
fn sort_key_doc(text: String) -> usize {
    black_box(sort_key(black_box(&text), None).unwrap()).len()
}

#[library_benchmark]
#[bench::mixed_web(doc("mixed_web"))]
#[bench::latin(doc("latin_doc"))]
fn nfkc_doc(text: String) -> usize {
    black_box(normalize(black_box(&text), NormalizationForm::Nfkc)).len()
}

// ── Confusables ────────────────────────────────────────────────────────────────────────
#[library_benchmark]
#[bench::ascii(doc("ascii_doc"))]
#[bench::cyrillic(doc("cyrillic_doc"))]
#[bench::homoglyph(homoglyph_doc())]
#[bench::short(short_unicode())]
fn normalize_confusables_doc(text: String) -> usize {
    black_box(normalize_confusables(black_box(&text), TargetScript::Latin).unwrap()).len()
}

#[library_benchmark]
#[bench::homoglyph(homoglyph_doc())]
fn find_confusables_doc(text: String) -> usize {
    black_box(find_confusables(black_box(&text), TargetScript::Latin)).len()
}

#[library_benchmark]
#[bench::ascii(doc("ascii_doc"))]
#[bench::late_hit(late_hit_doc())]
fn is_confusable_doc(text: String) -> bool {
    black_box(is_confusable(black_box(&text), TargetScript::Latin))
}

#[library_benchmark]
#[bench::latin(doc("latin_doc"))]
#[bench::homoglyph(homoglyph_doc())]
#[bench::ascii(doc("ascii_doc"))]
#[bench::mixed_script(mixed_script_doc())]
fn skeleton_key_doc(text: String) -> usize {
    black_box(skeleton_key(black_box(&text), DigitPolicy::Numeric).unwrap()).len()
}

// The list syntax (`,` and `[...]`) is the one gungraun's docs use since 0.17.1, and the
// one rustfmt can format; the `;` form these groups were written in still parses.
/// `unit` after `prefix`, repeated to 16 KB: the shapes #1246 made linear.
fn detector_shape(prefix: &str, unit: &str) -> String {
    let mut text = prefix.to_owned();
    while text.len() < 16 * 1024 {
        text.push_str(unit);
    }
    text
}

// The four detector rules #1246 made linear, one shape each, at 16 KB. Each was quadratic, so
// a rule that turns quadratic again moves estimated cycles by about a hundred times on the
// push run that measures `main`, far past the 5% bound. 16 KB and not more, so that a
// regressed bench still finishes under callgrind.
#[library_benchmark]
#[bench::zero_width(detector_shape("", "\u{200B}"))]
#[bench::emoji_zwj(detector_shape("", "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"))]
#[bench::chinese_prose(detector_shape(
    "",
    "\u{6211}\u{4EEC}\u{53BB}\u{516C}\u{56ED}\u{FF0C}\u{5929}\u{6C14}\u{FF01}"
))]
#[bench::enclosing_marks(detector_shape("a", "\u{20DD}"))]
fn has_anomalies_doc(text: String) -> bool {
    black_box(has_anomalies(black_box(&text), &HashSet::new()))
}

// The order of the decodes, which only `inspect_anomalies` builds (#1246).
#[library_benchmark]
#[bench::tag_payloads(detector_shape("", "\u{E0041} "))]
fn inspect_anomalies_doc(text: String) -> usize {
    black_box(inspect_anomalies(black_box(&text), &HashSet::new()))
        .findings
        .len()
}

library_benchmark_group!(
    name = perf_gate,
    // Cache simulation on → gungraun reports Estimated Cycles, the gated metric (V10).
    config = LibraryBenchmarkConfig::default().tool(Callgrind::with_args(["--cache-sim=yes"])),
    benchmarks = [
        transliterate_doc,
        escape_html_doc,
        percent_encode_doc,
        strip_log_injection_doc
    ]
);

// The main entry points: romanization, the normalization presets and the confusable fold.
// Same cache-simulated config, so every group is gated on estimated cycles.
library_benchmark_group!(
    name = entry_points,
    config = LibraryBenchmarkConfig::default().tool(Callgrind::with_args(["--cache-sim=yes"])),
    benchmarks = [
        transliterate_more,
        canonicalize_doc,
        canonicalize_strict_doc,
        strip_obfuscation_doc,
        ml_normalize_doc,
        nfkc_doc,
        normalize_confusables_doc,
        find_confusables_doc,
        is_confusable_doc,
        skeleton_key_doc
    ]
);

// The key builders, which the `keys` feature compiles in; the gate runs with it on.
#[cfg(feature = "keys")]
library_benchmark_group!(
    name = keys,
    config = LibraryBenchmarkConfig::default().tool(Callgrind::with_args(["--cache-sim=yes"])),
    benchmarks = [search_key_doc, catalog_key_doc, sort_key_doc]
);

// The detector, gated on estimated cycles like every other group (#1246).
library_benchmark_group!(
    name = detector,
    config = LibraryBenchmarkConfig::default().tool(Callgrind::with_args(["--cache-sim=yes"])),
    benchmarks = [has_anomalies_doc, inspect_anomalies_doc]
);

#[cfg(feature = "keys")]
main!(library_benchmark_groups = [perf_gate, entry_points, keys, detector]);
#[cfg(not(feature = "keys"))]
main!(library_benchmark_groups = [perf_gate, entry_points, detector]);
