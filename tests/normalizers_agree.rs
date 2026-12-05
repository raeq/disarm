//! The two Unicode normalizers in the dependency tree agree on every code point the
//! current UCD adds.
//!
//! `unicode-normalization` computes every stored key. `idna` brings a second normalizer,
//! `icu_normalizer`, which `is_suspicious_hostname` reads labels through, and each crate
//! carries its own copy of the Unicode data. `UNICODE_VERSION` describes the first one
//! only, and nothing held the two together: a bump of one would give two answers for the
//! same text, and no test would notice. `unicode-normalization` is pinned exactly in
//! `Cargo.toml`; this is the check that the pin still agrees with the other copy.
//!
//! A version's new code points are where two copies of the data first differ, so the test
//! reads them from the `Age` block of `DerivedAge.txt` for the UCD that
//! `unicode-normalization` carries, `tests/fixtures/derived_age_18.txt`. Each one is
//! normalized alone and between combining marks of two classes, so a disagreement about
//! its canonical combining class shows as a different order, in all four forms.

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use unicode_normalization::UnicodeNormalization;

const AGES: &str = include_str!("fixtures/derived_age_18.txt");

/// Every code point the fixture lists, checked against the total the file states.
fn new_code_points() -> Vec<char> {
    let mut out = Vec::new();
    for line in AGES.lines() {
        let data = line.split('#').next().unwrap_or("").trim();
        if data.is_empty() {
            continue;
        }
        let (range, age) = data.split_once(';').expect("a `range ; age` line");
        assert_eq!(age.trim(), "18.0", "the fixture holds another age: {line}");
        let range = range.trim();
        let (first, last) = range.split_once("..").unwrap_or((range, range));
        let first = u32::from_str_radix(first, 16).expect("a hex code point");
        let last = u32::from_str_radix(last, 16).expect("a hex code point");
        out.extend((first..=last).map(|cp| char::from_u32(cp).expect("a scalar value")));
    }
    out
}

#[test]
fn the_fixture_is_the_ucd_unicode_normalization_carries() {
    let (major, minor, update) = unicode_normalization::UNICODE_VERSION;
    let name = format!("# DerivedAge-{major}.{minor}.{update}.txt");
    assert_eq!(
        AGES.lines().next(),
        Some(name.as_str()),
        "unicode-normalization carries UCD {major}.{minor}.{update}; replace the fixture with \
         that version's Age block before trusting the comparison below"
    );
    let total: usize = AGES
        .lines()
        .find_map(|line| line.strip_prefix("# Total code points: "))
        .expect("the block's total")
        .trim()
        .parse()
        .expect("a number");
    assert_eq!(new_code_points().len(), total);
}

#[test]
fn both_normalizers_agree_on_every_new_code_point() {
    let nfc = ComposingNormalizerBorrowed::new_nfc();
    let nfkc = ComposingNormalizerBorrowed::new_nfkc();
    let nfd = DecomposingNormalizerBorrowed::new_nfd();
    let nfkd = DecomposingNormalizerBorrowed::new_nfkd();
    let mut disagreements = Vec::new();
    for c in new_code_points() {
        for text in [
            c.to_string(),
            format!("a{c}\u{0323}\u{0301}"),
            format!("a\u{0301}{c}\u{0323}"),
        ] {
            let forms = [
                ("NFC", text.nfc().collect::<String>(), nfc.normalize(&text)),
                (
                    "NFKC",
                    text.nfkc().collect::<String>(),
                    nfkc.normalize(&text),
                ),
                ("NFD", text.nfd().collect::<String>(), nfd.normalize(&text)),
                (
                    "NFKD",
                    text.nfkd().collect::<String>(),
                    nfkd.normalize(&text),
                ),
            ];
            for (form, ours, icu) in forms {
                if ours != icu {
                    disagreements.push(format!("{form} of {text:?}: {ours:?} vs {icu:?}"));
                }
            }
        }
    }
    assert!(
        disagreements.is_empty(),
        "unicode-normalization and icu_normalizer disagree in {} cases, first: {:#?}",
        disagreements.len(),
        &disagreements[..disagreements.len().min(10)]
    );
}

/// The comparison above has something to compare: some new code points decompose, or
/// combine with a class other than zero, so a normalizer that lags the UCD would disagree.
#[test]
fn some_new_code_points_exercise_the_normalizers() {
    let active: Vec<char> = new_code_points()
        .into_iter()
        .filter(|&c| {
            unicode_normalization::char::canonical_combining_class(c) != 0
                || c.to_string().nfkd().ne(std::iter::once(c))
        })
        .collect();
    // 102 of the 13,007 in UCD 18.0.0.
    assert!(!active.is_empty());
}
