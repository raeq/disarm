//! The infallible `Transliterate::run` and `Transliterate::find_untranslatable` are
//! deprecated since 0.17 in favour of their `try_` forms, and removed in 1.0. Until then
//! they keep doing what they did: an unknown `lang` falls back to the default tables
//! instead of failing, and with a valid `lang` or none each returns what its `try_` form
//! returns. This file pins that, so the deprecation changes a warning and nothing else.
#![allow(deprecated)]

use disarm::api::{self, Transliterate};
use disarm::ErrorKind;

const KYIV: &str = "\u{41A}\u{438}\u{457}\u{432}";

#[test]
fn run_falls_back_on_an_unknown_lang_where_try_run_refuses() {
    let typo = Transliterate::new().lang("UK");
    assert_eq!(typo.run(KYIV), Transliterate::new().try_run(KYIV).unwrap());
    assert_eq!(
        typo.try_run(KYIV).unwrap_err().kind(),
        ErrorKind::InvalidArgument
    );
}

#[test]
fn run_matches_try_run_for_a_valid_lang() {
    for lang in ["uk", "ru", "de", "auto"] {
        let t = Transliterate::new().lang(lang);
        assert_eq!(t.run(KYIV), t.try_run(KYIV).unwrap(), "{lang}");
    }
}

#[test]
fn find_untranslatable_falls_back_and_otherwise_matches() {
    let text = "a\u{E000}\u{1F240}";
    let typo = Transliterate::new().lang("UK");
    let default = Transliterate::new().try_find_untranslatable(text).unwrap();
    assert_eq!(typo.find_untranslatable(text), default);
    assert!(typo.try_find_untranslatable(text).is_err());
    assert_eq!(Transliterate::new().find_untranslatable(text), default);
}

#[test]
fn the_transliterate_shorthand_is_not_deprecated_and_is_try_run() {
    // No `lang` to get wrong, so it stays, and it is the default builder's `try_run`:
    // the default tables, toneless pinyin, `[?]` for a character with no romanization,
    // and the input itself when nothing changes.
    for text in [KYIV, "\u{5317}\u{4EAC}", "a\u{E000}b", "plain"] {
        assert_eq!(
            api::transliterate(text).unwrap(),
            Transliterate::new().try_run(text).unwrap(),
            "{text:?}"
        );
    }
    assert_eq!(api::transliterate("a\u{E000}b").unwrap(), "a[?]b");
    assert!(matches!(
        api::transliterate("plain"),
        Ok(std::borrow::Cow::Borrowed("plain"))
    ));
}
