//! Minimal pure-Rust quickstart for the `disarm` crate (#42).
//!
//! Builds and runs against the default (pyo3-free) feature set — the same code a
//! crates.io consumer writes after `cargo add disarm`. No Python, no libpython.
//!
//! Run with: `cargo run --example rust_quickstart`

use disarm::api::{self, OnUnknown, Scheme, TargetScript, Transliterate};
use disarm::DisarmStr;

fn main() {
    // TR39 confusable folding (Cyrillic look-alikes → Latin prototypes) — free
    // function or, via the `DisarmStr` extension trait, method syntax.
    assert_eq!(
        api::normalize_confusables("раypal", TargetScript::Latin).unwrap(),
        "paypal"
    );
    assert_eq!(
        "раypal".normalize_confusables(TargetScript::Latin).unwrap(),
        "paypal"
    );

    // Standards-based transliteration to ASCII: the one-liner, then the builder.
    assert_eq!(api::transliterate("Москва").unwrap(), "Moskva");
    let moscow = Transliterate::new()
        .scheme(Scheme::StrictIso9)
        .on_unknown(OnUnknown::Replace("?".into()))
        .try_run("Москва")
        .unwrap();
    assert!(moscow.is_ascii());

    // Canonicalization primitives.
    assert_eq!(api::strip_accents("café"), "cafe");
    assert_eq!(api::fold_case("ﬁ"), "fi");

    // IDN / hostname spoofing check (a `false` result is not a safety guarantee).
    #[cfg(feature = "hostname")]
    {
        assert!(api::is_suspicious_hostname("раypal.com"));
        let analysis = api::analyze_hostname("раypal.com");
        assert!(analysis.mixed_script);
    }

    // Fallible surface: an unknown encoding label is rejected with a stable kind.
    #[cfg(feature = "encoding")]
    {
        let err = api::DecodeToUtf8::new()
            .encoding("NO-SUCH-ENCODING")
            .try_run(b"x")
            .unwrap_err();
        assert_eq!(err.kind(), disarm::ErrorKind::InvalidArgument);
    }

    println!("disarm pure-Rust quickstart: all assertions passed ✓");
}
