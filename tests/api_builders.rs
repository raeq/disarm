//! The builders give the same answers as the functions they replace.
//!
//! Each builder's `new()` carries the plain function's defaults, and each setter carries
//! one option of the deprecated wide signature. The deprecated forms call the Layer-1
//! cores directly, so comparing the two over a mixed corpus checks the builders' defaults
//! and their option plumbing, not one function against itself.
#![allow(deprecated)]

use std::borrow::Cow;

#[cfg(feature = "hostname")]
use disarm::api::AnalyzeHostname;
use disarm::api::{
    self, AmbiguousWidth, Canonicalize, CanonicalizeStrict, DigitPolicy, EmojiStyle,
    FindConfusables, GraphemeWidth, IsCanonical, MlNormalize, NormalizeConfusables, Platform,
    Preset, SanitizeFilename, StripLogInjection, StripObfuscation, TargetScript, TerminalWidth,
};
#[cfg(feature = "keys")]
use disarm::api::{CatalogKey, Scheme, SearchKey, SortKey};
#[cfg(feature = "encoding")]
use disarm::api::{DecodeToUtf8, OnMalformed};
#[cfg(feature = "emoji")]
use disarm::api::{Demojize, OnUnknown};
use disarm::{Error, ErrorKind};

/// Mixed scripts, digits from other scripts, emoji, controls, width-ambiguous
/// characters and filename hazards.
const CORPUS: &[&str] = &[
    "",
    "hello",
    "Hello, World!",
    "g\u{966}\u{966}gle",
    "\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}l",
    "\u{426}\u{438}\u{440}\u{43A}",
    "Stra\u{df}e",
    "caf\u{e9} na\u{ef}ve",
    "e\u{301}\u{301}\u{301}",
    "\u{1F600} smile \u{1F44D}\u{1F3FD}",
    "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
    "\u{2018}quoted\u{2019} \u{2014} dash",
    "\u{FF21}\u{FF22}\u{FF23}\u{FF11}\u{FF12}",
    "a\u{200B}b\u{200D}c\u{FEFF}d",
    "\u{202E}evil\u{202C}.exe",
    "line1\nline2\r\nline3\ttab",
    "\u{1B}[31mred\u{1B}[0m",
    "\u{3B1}\u{3B2}\u{3B3} \u{5D0}\u{5D1} \u{627}\u{628}",
    "\u{4E2D}\u{6587} \u{D55C}\u{AE00} \u{3072}\u{3089}",
    "\u{B1}\u{B7}\u{2460}",
    "../../etc/passwd",
    "CON.txt",
    "report:final?.pdf",
    "  spaced   out  ",
    "\u{E000}\u{E001}",
];

fn same<T: PartialEq + std::fmt::Debug>(
    what: &str,
    text: &str,
    builder: Result<T, Error>,
    function: Result<T, Error>,
) {
    match (builder, function) {
        (Ok(b), Ok(f)) => assert_eq!(b, f, "{what}({text:?}): builder and function disagree"),
        (Err(b), Err(f)) => assert_eq!(
            (b.code(), b.to_string()),
            (f.code(), f.to_string()),
            "{what}({text:?}): builder and function fail differently"
        ),
        (b, f) => panic!("{what}({text:?}): builder {b:?}, function {f:?}"),
    }
}

const POLICIES: [DigitPolicy; 3] = [
    DigitPolicy::Numeric,
    DigitPolicy::Tr39,
    DigitPolicy::Preserve,
];
#[cfg(feature = "keys")]
const LANGS: [Option<&str>; 3] = [None, Some("de"), Some("ru")];

#[test]
fn digit_policy_builders_match_the_plain_and_with_forms() {
    for text in CORPUS {
        same(
            "canonicalize",
            text,
            Canonicalize::new().try_run(text),
            api::canonicalize(text),
        );
        same(
            "canonicalize_strict",
            text,
            CanonicalizeStrict::new().try_run(text),
            api::canonicalize_strict(text),
        );
        same(
            "strip_obfuscation",
            text,
            StripObfuscation::new().try_run(text),
            api::strip_obfuscation(text),
        );
        for policy in POLICIES {
            same(
                "canonicalize_with",
                text,
                Canonicalize::new().digit_policy(policy).try_run(text),
                api::canonicalize_with(text, policy),
            );
            same(
                "canonicalize_strict_with",
                text,
                CanonicalizeStrict::new().digit_policy(policy).try_run(text),
                api::canonicalize_strict_with(text, policy),
            );
            same(
                "strip_obfuscation_with",
                text,
                StripObfuscation::new().digit_policy(policy).try_run(text),
                api::strip_obfuscation_with(text, policy),
            );
        }
    }
}

#[test]
#[cfg(feature = "keys")]
fn key_builders_match_the_plain_and_with_forms() {
    for text in CORPUS {
        for lang in LANGS {
            let with_lang = |b: SearchKey| match lang {
                Some(l) => b.lang(l),
                None => b,
            };
            same(
                "search_key",
                text,
                with_lang(SearchKey::new()).try_run(text),
                api::search_key(text, lang),
            );
            let sort = |b: SortKey| match lang {
                Some(l) => b.lang(l),
                None => b,
            };
            same(
                "sort_key",
                text,
                sort(SortKey::new()).try_run(text),
                api::sort_key(text, lang),
            );
            let catalog = |b: CatalogKey| match lang {
                Some(l) => b.lang(l),
                None => b,
            };
            same(
                "catalog_key",
                text,
                catalog(CatalogKey::new()).try_run(text),
                api::catalog_key(text, lang, false),
            );
            same(
                "catalog_key iso9",
                text,
                catalog(CatalogKey::new().scheme(Scheme::StrictIso9)).try_run(text),
                api::catalog_key(text, lang, true),
            );
            for policy in POLICIES {
                same(
                    "search_key_with",
                    text,
                    with_lang(SearchKey::new().digit_policy(policy)).try_run(text),
                    api::search_key_with(text, lang, policy),
                );
                same(
                    "sort_key_with",
                    text,
                    sort(SortKey::new().digit_policy(policy)).try_run(text),
                    api::sort_key_with(text, lang, policy),
                );
                for (scheme, strict) in [(Scheme::Default, false), (Scheme::StrictIso9, true)] {
                    same(
                        "catalog_key_with",
                        text,
                        catalog(CatalogKey::new().scheme(scheme).digit_policy(policy))
                            .try_run(text),
                        api::catalog_key_with(text, lang, strict, policy),
                    );
                }
            }
        }
    }
}

#[test]
#[cfg(feature = "keys")]
fn catalog_key_refuses_a_scheme_it_cannot_apply() {
    let err = CatalogKey::new()
        .scheme(Scheme::GostR7034)
        .try_run("\u{426}\u{438}\u{440}\u{43A}")
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    assert_eq!(err.code(), "unsupported_catalog_scheme");
    assert!(err.to_string().contains("gost7034"), "{err}");
}

#[test]
fn ml_normalize_builder_matches_the_wide_function() {
    for text in CORPUS {
        for lang in [None, Some("de")] {
            for (style, token) in [(EmojiStyle::Cldr, "cldr"), (EmojiStyle::None, "none")] {
                for fold_case in [true, false] {
                    let mut b = MlNormalize::new().emoji_style(style).fold_case(fold_case);
                    if let Some(l) = lang {
                        b = b.lang(l);
                    }
                    same(
                        "ml_normalize",
                        text,
                        b.try_run(text),
                        api::ml_normalize(text, lang, token, fold_case),
                    );
                }
            }
        }
        same(
            "ml_normalize defaults",
            text,
            MlNormalize::new().try_run(text),
            api::ml_normalize(text, None, "cldr", true),
        );
    }
}

#[test]
fn a_bad_emoji_style_token_keeps_its_message() {
    let parsed = "bogus".parse::<EmojiStyle>().unwrap_err();
    let wide = api::ml_normalize("x", None, "bogus", true).unwrap_err();
    assert_eq!(parsed.to_string(), wide.to_string());
    assert_eq!(parsed.code(), wide.code());
    assert_eq!(
        parsed.to_string(),
        "emoji_style must be 'cldr' or 'none', got 'bogus'"
    );
}

#[test]
fn is_canonical_builder_matches_every_preset_name() {
    let profiles = api::list_profiles();
    let from_all: Vec<&str> = Preset::ALL
        .iter()
        .map(|p| p.as_str())
        .filter(|name| profiles.iter().any(|p| p == name))
        .collect();
    assert_eq!(
        from_all,
        profiles.iter().map(String::as_str).collect::<Vec<_>>(),
        "Preset::ALL must carry every profile, in list_profiles order"
    );
    assert_eq!(
        IsCanonical::new(),
        IsCanonical::new().preset(Preset::Canonicalize)
    );
    for text in CORPUS {
        same(
            "is_canonical default",
            text,
            IsCanonical::new().try_run(text),
            api::is_canonical(text, "canonicalize"),
        );
        for preset in Preset::ALL {
            same(
                preset.as_str(),
                text,
                IsCanonical::new().preset(*preset).try_run(text),
                api::is_canonical(text, preset.as_str()),
            );
        }
    }
    for alias in ["security_clean", "display_clean", "normalize_user_input"] {
        let preset: Preset = alias.parse().unwrap();
        for text in CORPUS {
            same(
                alias,
                text,
                IsCanonical::new().preset(preset).try_run(text),
                api::is_canonical(text, alias),
            );
        }
    }
    let unknown = "no_such_preset".parse::<Preset>().unwrap_err();
    let wide = api::is_canonical("x", "no_such_preset").unwrap_err();
    assert_eq!(unknown.kind(), ErrorKind::InvalidArgument);
    assert_eq!(wide.kind(), ErrorKind::InvalidArgument);
}

#[test]
fn width_builders_match_the_bool_forms() {
    for text in CORPUS {
        assert_eq!(
            TerminalWidth::new().run(text),
            api::terminal_width(text, false)
        );
        assert_eq!(
            TerminalWidth::new()
                .ambiguous_width(AmbiguousWidth::Wide)
                .run(text),
            api::terminal_width(text, true)
        );
        assert_eq!(
            GraphemeWidth::new().run(text),
            api::grapheme_width(text, false)
        );
        assert_eq!(
            GraphemeWidth::new()
                .ambiguous_width(AmbiguousWidth::Wide)
                .run(text),
            api::grapheme_width(text, true)
        );
    }
    // The setter is not a no-op: U+00B1 is East Asian Ambiguous.
    assert_eq!(TerminalWidth::new().run("\u{B1}"), 1);
    assert_eq!(
        TerminalWidth::new()
            .ambiguous_width(AmbiguousWidth::Wide)
            .run("\u{B1}"),
        2
    );
}

#[test]
#[cfg(feature = "emoji")]
fn demojize_builder_matches_the_bool_forms() {
    let policies = [
        OnUnknown::Replace("[?]".to_owned()),
        OnUnknown::Replace(String::new()),
        OnUnknown::Ignore,
        OnUnknown::Preserve,
    ];
    for text in CORPUS {
        for strip in [false, true] {
            assert_eq!(
                Demojize::new().strip_modifiers(strip).run(text),
                api::demojize(text, strip)
            );
            for policy in &policies {
                assert_eq!(
                    Demojize::new()
                        .strip_modifiers(strip)
                        .on_unknown(policy.clone())
                        .run(text),
                    api::demojize_with(text, strip, policy)
                );
            }
        }
    }
}

#[test]
#[cfg(feature = "hostname")]
fn hostname_builder_matches_the_contractions_form() {
    let hosts = [
        "example.com",
        "\u{0440}\u{0430}\u{0443}\u{0440}\u{0430}l.com",
        "xn--80ak6aa92e.com",
        "g\u{43E}\u{43E}gle.com",
        "\u{1D5BA}pple.com",
        "\u{FF41}pple.com",
        "",
    ];
    for host in hosts {
        for contractions in [false, true] {
            assert_eq!(
                AnalyzeHostname::new().contractions(contractions).run(host),
                api::analyze_hostname_with(host, contractions)
            );
        }
        assert_eq!(
            api::analyze_hostname(host),
            AnalyzeHostname::new().run(host)
        );
        assert_eq!(
            api::is_suspicious_hostname(host),
            api::analyze_hostname(host).suspicious
        );
    }
}

#[test]
fn sanitize_filename_builder_matches_the_wide_function() {
    for text in CORPUS {
        same(
            "sanitize_filename defaults",
            text,
            SanitizeFilename::new().try_run(text),
            api::sanitize_filename(text, "_", 255, Platform::Universal, None, true),
        );
        for platform in [Platform::Universal, Platform::Windows, Platform::Posix] {
            for (separator, max_length, lang, keep_ext) in [
                ("-", 16, Some("de"), false),
                ("", 8, None, true),
                (".", 255, Some("ru"), true),
                ("_", 0, None, true),
            ] {
                let mut b = SanitizeFilename::new()
                    .separator(separator)
                    .max_length(max_length)
                    .platform(platform)
                    .preserve_extension(keep_ext);
                if let Some(l) = lang {
                    b = b.lang(l);
                }
                same(
                    "sanitize_filename",
                    text,
                    b.try_run(text),
                    api::sanitize_filename(text, separator, max_length, platform, lang, keep_ext),
                );
            }
        }
    }
}

#[test]
#[cfg(feature = "encoding")]
fn decode_builder_matches_the_wide_function() {
    let inputs: [&[u8]; 6] = [
        b"hello",
        "caf\u{e9}".as_bytes(),
        b"caf\xe9",
        b"\xff\xfe\x00",
        b"",
        "\u{4E2D}\u{6587}".as_bytes(),
    ];
    for bytes in inputs {
        let label = String::from_utf8_lossy(bytes).into_owned();
        same(
            "decode_to_utf8 defaults",
            &label,
            DecodeToUtf8::new().try_run(bytes),
            api::decode_to_utf8(bytes, None, 0.95, false),
        );
        for encoding in [None, Some("utf-8"), Some("latin-1"), Some("no-such-codec")] {
            for confidence in [0.0, 0.95] {
                for (mode, strict) in [(OnMalformed::Replace, false), (OnMalformed::Fail, true)] {
                    let mut b = DecodeToUtf8::new()
                        .min_confidence(confidence)
                        .on_malformed(mode);
                    if let Some(e) = encoding {
                        b = b.encoding(e);
                    }
                    same(
                        "decode_to_utf8",
                        &label,
                        b.try_run(bytes),
                        api::decode_to_utf8(bytes, encoding, confidence, strict),
                    );
                }
            }
        }
    }
}

#[test]
fn log_injection_builder_matches_the_wide_function() {
    for text in CORPUS {
        same(
            "strip_log_injection defaults",
            text,
            StripLogInjection::new().try_run(text).map(Cow::into_owned),
            api::strip_log_injection(text, "\u{FFFD}", false).map(Cow::into_owned),
        );
        for replacement in ["", " ", "?", "\n", "\t"] {
            for keep_tab in [false, true] {
                same(
                    "strip_log_injection",
                    text,
                    StripLogInjection::new()
                        .replacement(replacement)
                        .keep_tab(keep_tab)
                        .try_run(text)
                        .map(Cow::into_owned),
                    api::strip_log_injection(text, replacement, keep_tab).map(Cow::into_owned),
                );
            }
        }
    }
}

#[test]
fn normalize_confusables_builder_matches_the_plain_and_with_forms() {
    for text in CORPUS {
        same(
            "normalize_confusables",
            text,
            NormalizeConfusables::new().try_run(text),
            api::normalize_confusables(text, TargetScript::Latin),
        );
        for target in TargetScript::ALL {
            same(
                "normalize_confusables",
                text,
                NormalizeConfusables::new().target(*target).try_run(text),
                api::normalize_confusables(text, *target),
            );
            for policy in POLICIES {
                same(
                    "normalize_confusables_with",
                    text,
                    NormalizeConfusables::new()
                        .target(*target)
                        .digit_policy(policy)
                        .try_run(text),
                    api::normalize_confusables_with(text, *target, policy),
                );
            }
        }
    }
}

#[test]
fn find_confusables_builder_matches_the_plain_and_with_forms() {
    let script_sets: [&[&str]; 4] = [&[], &["Cyrillic"], &["latin", "Greek"], &["Klingon"]];
    for text in CORPUS {
        same(
            "find_confusables",
            text,
            FindConfusables::new().try_run(text),
            Ok(api::find_confusables(text, TargetScript::Latin)),
        );
        for target in TargetScript::ALL {
            same(
                "find_confusables",
                text,
                FindConfusables::new().target(*target).try_run(text),
                Ok(api::find_confusables(text, *target)),
            );
            for scripts in script_sets {
                same(
                    "find_confusables_with",
                    text,
                    FindConfusables::new()
                        .target(*target)
                        .allowed_scripts(scripts)
                        .try_run(text),
                    api::find_confusables_with(text, *target, scripts),
                );
            }
        }
    }
}

#[test]
fn find_confusables_builder_names_an_unknown_script() {
    let err = FindConfusables::new()
        .allowed_scripts(&["Cyrillic", "Klingon"])
        .try_run("x")
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidArgument);
    assert!(err.to_string().contains("Klingon"), "{err}");
    // The lowercase spelling a `TargetScript` prints names the same script.
    let found = FindConfusables::new()
        .allowed_scripts(&["cyrillic"])
        .try_run("\u{41C}\u{43E}\u{441}\u{43A}\u{432}\u{430}")
        .unwrap();
    assert!(found.is_empty());
}
