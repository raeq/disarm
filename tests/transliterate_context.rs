//! `Transliterate::context`: the dictionary-based vowel restoration that Python's
//! `transliterate(text, lang=..., context=True)` runs, reached from the Rust API.
//!
//! The builder calls the core path the Python package calls, so the two agree by
//! construction; these tests pin what a Rust caller sees. The dictionaries are not in the
//! repository (`scripts/bootstrap_dicts.sh` builds them), so the one test that needs them is
//! `#[ignore]`d, and CI's context-dictionaries job runs it once it has built them. The rest
//! hold with or without a dictionary.

use disarm::api::{OnUnknown, Transliterate};
use disarm::ErrorKind;
use std::path::{Path, PathBuf};

/// "He wrote", unpointed Arabic: `ktb` from the tables alone.
const AR_KTB: &str = "\u{643}\u{62A}\u{628}";
/// "Book", Persian letters: `ktab` from the tables alone.
const FA_KTAB: &str = "\u{6A9}\u{62A}\u{627}\u{628}";

/// Whether the core finds the Arabic dictionary in this process: it looks in an absolute
/// `DISARM_DICT_DIR`, then in the crate's own `data/`.
fn arabic_dictionary_present() -> bool {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::var_os("DISARM_DICT_DIR").map(PathBuf::from) {
        if dir.is_absolute() {
            candidates.push(dir.join("arabic_dict.bin"));
        }
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("data/arabic_dict.bin"));
    candidates.iter().any(|path| path.is_file())
}

#[test]
#[ignore = "needs the context dictionaries: CI's context-dictionaries job runs it"]
fn context_restores_the_vowels_with_the_dictionaries() {
    let ar = Transliterate::new().lang("ar").context(true);
    assert_eq!(ar.try_run(AR_KTB).unwrap(), "kataba");
    let fa = Transliterate::new().lang("fa").context(true);
    assert_eq!(fa.try_run(FA_KTAB).unwrap(), "ketab");
    // The policy for a character with no romanization reaches the context path.
    let text = format!("{AR_KTB} \u{E000}");
    assert_eq!(ar.try_run(&text).unwrap(), "kataba [?]");
    let ignore = ar.on_unknown(OnUnknown::Ignore);
    assert_eq!(ignore.try_run(&text).unwrap(), "kataba ");
}

#[test]
fn context_false_is_the_context_free_output() {
    for (lang, text, plain) in [("ar", AR_KTB, "ktb"), ("fa", FA_KTAB, "ktab")] {
        let builder = Transliterate::new().lang(lang);
        assert_eq!(builder.try_run(text).unwrap(), plain, "{lang}");
        let off = builder.context(false);
        assert_eq!(off.try_run(text).unwrap(), plain, "{lang}");
    }
}

#[test]
fn context_without_a_dictionary_is_context_dict_not_found() {
    let out = Transliterate::new()
        .lang("ar")
        .context(true)
        .try_run(AR_KTB);
    if arabic_dictionary_present() {
        // Absence cannot be observed where the dictionary is installed. The library's unit
        // test of the same name stubs the loader and covers it there.
        assert_ne!(out.unwrap(), "ktb");
    } else {
        let err = out.unwrap_err();
        assert_eq!(err.code(), "context_dict_not_found");
        assert_eq!(err.kind(), ErrorKind::Other);
    }
}

#[test]
fn tones_with_context_is_refused_before_the_lang_is_checked() {
    // Python checks the combination first, so an unknown `lang` does not change the answer.
    for lang in ["ar", "UK"] {
        let err = Transliterate::new()
            .lang(lang)
            .tones(true)
            .context(true)
            .try_run(AR_KTB)
            .unwrap_err();
        assert_eq!(err.code(), "tones_with_context", "{lang}");
        assert_eq!(err.kind(), ErrorKind::InvalidArgument, "{lang}");
    }
    let toned = Transliterate::new().lang("ar").tones(true).context(false);
    assert_eq!(toned.try_run(AR_KTB).unwrap(), "ktb");
}

#[test]
fn an_unknown_lang_is_refused_with_context_as_without() {
    let plain = Transliterate::new().lang("UK").try_run(AR_KTB).unwrap_err();
    let context = Transliterate::new()
        .lang("UK")
        .context(true)
        .try_run(AR_KTB)
        .unwrap_err();
    assert_eq!(context.kind(), ErrorKind::InvalidArgument);
    assert_eq!(context.code(), plain.code());
    assert_eq!(context.to_string(), plain.to_string());
}

#[test]
fn a_lang_with_no_context_profile_reads_the_arabic_dictionary() {
    // What Python's `transliterate(text, lang="de", context=True)` does.
    let de = Transliterate::new()
        .lang("de")
        .context(true)
        .try_run(AR_KTB);
    let ar = Transliterate::new()
        .lang("ar")
        .context(true)
        .try_run(AR_KTB);
    match (de, ar) {
        (Ok(de), Ok(ar)) => assert_eq!(de, ar),
        (Err(de), Err(ar)) => {
            assert_eq!(de.code(), ar.code());
            assert_eq!(de.to_string(), ar.to_string());
        }
        (de, ar) => panic!("lang de gave {de:?} and lang ar gave {ar:?}"),
    }
}

#[test]
fn find_untranslatable_ignores_context() {
    let text = format!("{AR_KTB}\u{E000}");
    let plain = Transliterate::new().lang("ar");
    let context = plain.clone().context(true);
    assert_eq!(
        context.try_find_untranslatable(&text).unwrap(),
        plain.try_find_untranslatable(&text).unwrap()
    );
}

#[test]
#[allow(deprecated)]
fn run_returns_the_tables_output_on_a_context_error() {
    let toned = Transliterate::new().lang("ar").tones(true);
    assert_eq!(toned.clone().context(true).run(AR_KTB), toned.run(AR_KTB));
    let typo = Transliterate::new().lang("UK");
    assert_eq!(typo.clone().context(true).run(AR_KTB), typo.run(AR_KTB));
}

#[test]
#[allow(deprecated)]
fn run_with_context_returns_what_try_run_returns_when_it_succeeds() {
    let builder = Transliterate::new().lang("ar").context(true);
    match builder.try_run(AR_KTB) {
        Ok(out) => assert_eq!(builder.run(AR_KTB), out),
        Err(_) => assert_eq!(
            builder.run(AR_KTB),
            Transliterate::new().lang("ar").run(AR_KTB)
        ),
    }
}
