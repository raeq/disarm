//! `api::transliterate` applies the registered replacements, as
//! `Transliterate::try_run` and Python's `transliterate` do.
//!
//! The replacement table is process-global, so every case runs in one test, in this
//! binary of its own.

use std::borrow::Cow;

use disarm::api::{self, Transliterate};
use disarm::{DisarmStr, ErrorKind};

#[test]
fn transliterate_applies_the_registered_replacements() {
    api::register_replacements([("zz".to_owned(), "ZED".to_owned())].into())
        .expect("registration is not sealed in this binary");
    assert_eq!(api::transliterate("azzb").unwrap(), "aZEDb");
    assert_eq!("azzb".transliterate().unwrap(), "aZEDb");
    assert_eq!(Transliterate::new().try_run("azzb").unwrap(), "aZEDb");
    // A text the replacements and the tables leave alone is borrowed.
    assert!(matches!(
        api::transliterate("plain"),
        Ok(Cow::Borrowed("plain"))
    ));

    // The pre-pass is bounded, and a text it would grow past the cap is an error
    // rather than a silent fallback to the tables alone.
    api::register_replacements([("q".to_owned(), "x".repeat(1 << 20))].into())
        .expect("registration is not sealed in this binary");
    let err = api::transliterate(&"q".repeat(16)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::ResourceLimit);
    assert_eq!(err.code(), "replacement_output_too_large");

    api::clear_replacements().unwrap();
    assert_eq!(api::transliterate("azzb").unwrap(), "azzb");
}
