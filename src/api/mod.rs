//! Layer 2: the idiomatic, pyo3-free Rust API — the crates.io surface.
//!
//! These wrap the Layer-1 algorithm modules with typed parameters and infallible
//! signatures where the type system already rules out the error. The PyO3 shims
//! (`src/py/`) consume the same Layer-1 core, and the Node, Ruby, Java and C ABI
//! bindings (`bindings/`) call this API, so this is the one place the public Rust
//! behaviour is defined.
//!
//! The surface is split into cohesive submodules (`safety`, `text`,
//! `transliterate`, `presets`) whose items are all re-exported here, so every public
//! item stays addressable as `crate::api::*`. The [`DisarmStr`] extension trait,
//! which spans all of them, lives here.
//!
//! # Presets
//!
//! Each preset is a fixed pipeline of steps, listed under *Steps* on its own page.
//!
//! | Preset | Purpose | Keeps | Removes |
//! |---|---|---|---|
//! | [`canonicalize`] | Compare an identifier, such as a username at login | Case and accents | Bidi, invisible and control characters; compatibility forms; lookalike letters, folded toward Latin; repeated and excess marks |
//! | [`canonicalize_strict`] | Store or key untrusted input | Case and accents | All that `canonicalize` removes, and combining marks of another script |
//! | [`strip_obfuscation`] | Match adversarial text against a blocklist or filter | Case and emoji | Every accent and combining mark; bidi, invisible and control characters; compatibility forms; lookalike letters |
//! | [`strip_format`] | Display user content | Letters, accents, case and compatibility forms | Bidi, invisible and control characters |
//! | [`ml_normalize`] | Feed a language model or tokenizer | Bidi controls; the script, unless `lang` is given; case, if `fold_case` is false | Accents; case; emoji, named in words; zero-width and control characters; compatibility forms |
//! | [`catalog_key`] | Deduplicate catalog records | Digits and emoji | The script, by romanizing; accents; case; confusables; bidi, invisible and control characters |
//! | [`search_key`] | Index text for search | Digits and emoji | The script, by romanizing; accents; case; bidi, invisible and control characters |
//! | [`sort_key`] | Sort text | Accented Latin letters | Non-Latin scripts, by romanizing; case; bidi, invisible and control characters |
//! | [`skeleton_key`] | Reject a new name that imitates an existing one | Accents | Case; the difference between lookalike characters; bidi, invisible and control characters |
//!
// Without `keys` the three key rows link to their `Preset` variants, which every build has.
#![cfg_attr(
    not(feature = "keys"),
    doc = "[`catalog_key`]: Preset::CatalogKey\n[`search_key`]: Preset::SearchKey\n[`sort_key`]: Preset::SortKey"
)]

use std::borrow::Cow;

use crate::Error;

mod metadata;
mod presets;
mod safety;
mod text;
mod transliterate;

pub use metadata::*;
pub use presets::*;
pub use safety::*;
pub use text::*;
pub use transliterate::*;

// ── Extension trait (#352) ────────────────────────────────────────────────────

/// Method-call syntax over the [`crate::api`] free functions, for any
/// string-like type (`&str`, `String`, `Cow`, …). `use disarm::DisarmStr;` then
/// call e.g. `"раypal".normalize_confusables(TargetScript::Latin)`.
///
/// Every method is a thin shim over the matching `api::` function — those are the
/// single implementation. Both ship: the free functions are easier to find in
/// docs; the methods read better at call sites.
///
/// ```
/// use disarm::DisarmStr;
/// use disarm::api::TargetScript;
/// assert_eq!("раypal".normalize_confusables(TargetScript::Latin)?, "paypal");
/// assert_eq!("café".strip_accents(), "cafe");
/// # #[cfg(feature = "hostname")]
/// assert!("p\u{0430}ypal.com".is_suspicious_hostname());
/// # #[cfg(feature = "hostname")]
/// assert!("p\u{0430}ypal.com".analyze_hostname().mixed_script);
/// # Ok::<(), disarm::Error>(())
/// ```
pub trait DisarmStr: AsRef<str> {
    /// See [`normalize_confusables`].
    ///
    /// # Errors
    /// Propagates [`normalize_confusables`]'s error.
    fn normalize_confusables(&self, target: TargetScript) -> Result<Cow<'_, str>, Error> {
        normalize_confusables(self.as_ref(), target)
    }
    /// See [`is_confusable`].
    #[must_use]
    fn is_confusable(&self, target: TargetScript) -> bool {
        is_confusable(self.as_ref(), target)
    }
    /// See [`fold_case`].
    #[must_use]
    fn fold_case(&self) -> Cow<'_, str> {
        fold_case(self.as_ref())
    }
    /// See [`is_case_fold_stable`].
    #[must_use]
    fn is_case_fold_stable(&self) -> bool {
        is_case_fold_stable(self.as_ref())
    }
    /// See [`strip_accents`].
    #[must_use]
    fn strip_accents(&self) -> Cow<'_, str> {
        strip_accents(self.as_ref())
    }
    /// See [`transliterate`].
    ///
    /// # Errors
    /// Propagates [`transliterate`]'s error.
    fn transliterate(&self) -> Result<Cow<'_, str>, Error> {
        transliterate(self.as_ref())
    }
    /// See [`Demojize`].
    #[deprecated(
        since = "0.22.0",
        note = "use `Demojize::new().strip_modifiers(..).run(text)`; this signature is \
                removed in 1.0"
    )]
    #[must_use]
    #[cfg(feature = "emoji")]
    fn demojize(&self, strip_modifiers: bool) -> String {
        Demojize::new()
            .strip_modifiers(strip_modifiers)
            .run(self.as_ref())
    }
    /// See [`normalize`].
    #[must_use]
    fn normalize(&self, form: NormalizationForm) -> String {
        normalize(self.as_ref(), form)
    }
    /// See [`is_normalized`].
    #[must_use]
    fn is_normalized(&self, form: NormalizationForm) -> bool {
        is_normalized(self.as_ref(), form)
    }
    /// See [`escape_html`].
    #[must_use]
    fn escape_html(&self) -> Cow<'_, str> {
        escape_html(self.as_ref())
    }
    /// See [`strip_zalgo`].
    #[must_use]
    fn strip_zalgo(&self, max_marks: usize) -> String {
        strip_zalgo(self.as_ref(), max_marks)
    }
    /// See [`is_zalgo`].
    #[must_use]
    fn is_zalgo(&self, threshold: usize) -> bool {
        is_zalgo(self.as_ref(), threshold)
    }
    /// See [`detect_scripts`].
    #[must_use]
    fn detect_scripts(&self) -> Vec<&'static str> {
        detect_scripts(self.as_ref())
    }
    /// See [`is_mixed_script`].
    #[must_use]
    fn is_mixed_script(&self) -> bool {
        is_mixed_script(self.as_ref())
    }
    /// See [`is_suspicious_hostname`].
    #[must_use]
    #[cfg(feature = "hostname")]
    fn is_suspicious_hostname(&self) -> bool {
        is_suspicious_hostname(self.as_ref())
    }
    /// See [`analyze_hostname`].
    #[must_use]
    #[cfg(feature = "hostname")]
    fn analyze_hostname(&self) -> HostnameAnalysis {
        analyze_hostname(self.as_ref())
    }
    /// See [`grapheme_len`].
    #[must_use]
    fn grapheme_len(&self) -> usize {
        grapheme_len(self.as_ref())
    }
    /// See [`strip_format`].
    #[must_use]
    fn strip_format(&self) -> Cow<'_, str> {
        strip_format(self.as_ref())
    }
    /// See [`canonicalize`].
    ///
    /// # Errors
    /// Propagates [`canonicalize`]'s error.
    fn canonicalize(&self) -> Result<Cow<'_, str>, Error> {
        canonicalize(self.as_ref())
    }
    /// See [`strip_obfuscation`].
    ///
    /// # Errors
    /// Propagates [`strip_obfuscation`]'s error.
    fn strip_obfuscation(&self) -> Result<Cow<'_, str>, Error> {
        strip_obfuscation(self.as_ref())
    }
    /// See [`canonicalize_strict`].
    ///
    /// # Errors
    /// Propagates [`canonicalize_strict`]'s error.
    fn canonicalize_strict(&self) -> Result<Cow<'_, str>, Error> {
        canonicalize_strict(self.as_ref())
    }
    /// Deprecated alias for [`DisarmStr::strip_format`]; removed in 1.0.
    #[deprecated(since = "0.11.0", note = "renamed to `strip_format`; removed in 1.0")]
    #[must_use]
    fn display_clean(&self) -> Cow<'_, str> {
        strip_format(self.as_ref())
    }
    /// Deprecated alias for [`DisarmStr::canonicalize`]; removed in 1.0.
    ///
    /// # Errors
    /// Propagates [`canonicalize`]'s error.
    #[deprecated(since = "0.11.0", note = "renamed to `canonicalize`; removed in 1.0")]
    fn security_clean(&self) -> Result<Cow<'_, str>, Error> {
        canonicalize(self.as_ref())
    }
    /// Deprecated alias for [`DisarmStr::canonicalize_strict`]; removed in 1.0.
    ///
    /// # Errors
    /// Propagates [`canonicalize_strict`]'s error.
    #[deprecated(
        since = "0.11.0",
        note = "renamed to `canonicalize_strict`; removed in 1.0"
    )]
    fn normalize_user_input(&self) -> Result<Cow<'_, str>, Error> {
        canonicalize_strict(self.as_ref())
    }
}

impl<T: AsRef<str> + ?Sized> DisarmStr for T {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_folds_cyrillic_to_latin() {
        // Cyrillic 'а' (U+0430) → Latin 'a'.
        assert_eq!(
            normalize_confusables("\u{0430}pple", TargetScript::Latin).unwrap(),
            "apple"
        );
        assert_eq!(
            normalize_confusables("hello", TargetScript::Latin).unwrap(),
            "hello"
        );
        assert_eq!(normalize_confusables("", TargetScript::Latin).unwrap(), "");
    }

    #[test]
    fn is_confusable_detects_homoglyph() {
        assert!(is_confusable("p\u{0430}ypal", TargetScript::Latin)); // Cyrillic 'а'
        assert!(!is_confusable("paypal", TargetScript::Latin));
    }

    #[test]
    fn target_script_tokens() {
        let tokens: Vec<&str> = TargetScript::ALL.iter().map(|t| t.as_str()).collect();
        assert_eq!(tokens, ["latin", "cyrillic", "arabic", "hebrew"]);
        for &target in TargetScript::ALL {
            assert_eq!(target.as_str().parse::<TargetScript>().unwrap(), target);
        }
    }

    #[test]
    fn terminal_width_sums_clusters() {
        assert_eq!(TerminalWidth::new().run("hello"), 5);
        assert_eq!(TerminalWidth::new().run("世界"), 4); // wide CJK
        assert_eq!(TerminalWidth::new().run(""), 0);
    }

    #[test]
    fn grapheme_width_single_cluster() {
        assert_eq!(GraphemeWidth::new().run("a"), 1);
        assert_eq!(GraphemeWidth::new().run("世"), 2);
        // ZWJ family
        assert_eq!(
            GraphemeWidth::new().run("👨\u{200D}👩\u{200D}👧\u{200D}👦"),
            2
        );
    }

    #[test]
    fn ambiguous_wide_policy() {
        // U+00A1 INVERTED EXCLAMATION MARK is East Asian Ambiguous.
        let wide = AmbiguousWidth::Wide;
        assert_eq!(TerminalWidth::new().run("\u{00A1}"), 1);
        assert_eq!(
            TerminalWidth::new().ambiguous_width(wide).run("\u{00A1}"),
            2
        );
        assert_eq!(
            GraphemeWidth::new().ambiguous_width(wide).run("\u{00A1}"),
            2
        );
    }

    #[test]
    fn sanitize_filename_happy_path() {
        // Transliterates to ASCII and strips illegal characters.
        let out = SanitizeFilename::new().try_run("héllo/wörld.txt").unwrap();
        assert_eq!(out, "hello_world.txt");
        // POSIX keeps ':' (only '/' and NUL are illegal there).
        let posix = SanitizeFilename::new().platform(Platform::Posix);
        assert_eq!(posix.try_run("a:b").unwrap(), "a:b");
    }

    #[test]
    fn sanitize_filename_bad_separator_is_invalid_argument() {
        // Finding 2 of the Lean model: the separator reaches the output unfiltered, so
        // one carrying a path separator (or NUL, whitespace, non-ASCII) is refused. A
        // space is accepted only as the whole separator (#1079).
        for sep in ["/", "\\", "\0", "_ ", "\u{202E}"] {
            let err = SanitizeFilename::new()
                .separator(sep)
                .platform(Platform::Posix)
                .try_run("../etc/passwd")
                .unwrap_err();
            assert_eq!(err.kind(), crate::ErrorKind::InvalidArgument, "{sep:?}");
            assert_eq!(err.code(), "invalid_filename_separator");
        }
        let with = |sep: &str| SanitizeFilename::new().separator(sep);
        assert_eq!(with(" ").try_run("a: b").unwrap(), "a b");
        assert_eq!(with("").try_run("a:b").unwrap(), "ab");
    }

    #[test]
    fn sanitize_filename_bad_lang_is_invalid_argument() {
        // An unknown language code surfaces the opaque Error, classified as
        // InvalidArgument (the first fallible Layer-2 path).
        let err = SanitizeFilename::new()
            .lang("zzz")
            .try_run("x")
            .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::InvalidArgument);
        // Opaque: no inner source leaks.
        assert!(std::error::Error::source(&err).is_none());
    }

    #[test]
    #[cfg(feature = "encoding")]
    fn decode_to_utf8_explicit_and_error() {
        // Explicit encoding round-trips; "café" in ISO-8859-1 is 0x63 61 66 E9.
        let decoded = DecodeToUtf8::new()
            .encoding("ISO-8859-1")
            .try_run(&[0x63, 0x61, 0x66, 0xE9])
            .unwrap();
        assert_eq!(decoded.text, "café");
        assert!(!decoded.had_errors);
        // An unknown label surfaces the opaque Error (InvalidArgument).
        let err = DecodeToUtf8::new()
            .encoding("FAKE-999")
            .try_run(b"hi")
            .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::InvalidArgument);
        // detect_encoding is infallible. ASCII is valid UTF-8, and the detector reports
        // the one confidence it ever gives.
        let det = detect_encoding(b"hello world");
        assert_eq!(det.label, "UTF-8");
        assert!(
            (det.confidence - 0.95).abs() < 1e-9,
            "got {}",
            det.confidence
        );
    }

    #[test]
    fn strip_log_injection_and_bad_replacement() {
        // CR/LF/NUL are neutralized; a clean line borrows.
        assert_eq!(
            StripLogInjection::new().try_run("a\r\nb\0c").unwrap(),
            "a\u{FFFD}\u{FFFD}b\u{FFFD}c"
        );
        assert!(matches!(
            StripLogInjection::new().try_run("plain line").unwrap(),
            std::borrow::Cow::Borrowed(_)
        ));
        // A replacement that itself contains a neutralized char (CR) is rejected.
        let err = StripLogInjection::new()
            .replacement("\r")
            .try_run("x")
            .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::InvalidArgument);
        assert_eq!(err.code(), "invalid_log_replacement");
    }

    #[test]
    fn transliterate_surface() {
        // ASCII passes through unchanged (Cow::Borrowed fast path).
        assert!(matches!(transliterate("hello"), Ok(Cow::Borrowed("hello"))));
        // Cyrillic transliterates through the builder. Every character has a mapping, so
        // the replacement never appears.
        let out = Transliterate::new()
            .on_unknown(OnUnknown::Replace("?".into()))
            .try_run("Москва")
            .unwrap();
        assert_eq!(out, "Moskva");
        // strip_accents / is_ascii / list_langs.
        assert_eq!(strip_accents("café"), "cafe");
        assert!(is_ascii("hi") && !is_ascii("café"));
        assert!(list_langs().iter().any(|l| l == "ru"));
        // ASCII has nothing untranslatable; a private-use character has no mapping, and
        // is reported with its byte offset.
        assert!(Transliterate::new()
            .try_find_untranslatable("hello")
            .unwrap()
            .is_empty());
        let found = Transliterate::new()
            .try_find_untranslatable("a\u{E000}b")
            .unwrap();
        assert_eq!(
            found,
            [Untranslatable {
                ch: '\u{E000}',
                offset: 1
            }]
        );
    }

    #[test]
    fn preset_pipelines_surface() {
        // canonicalize folds Cyrillic homoglyphs (р а → p a) and strips bidi.
        assert_eq!(canonicalize("\u{0440}\u{0430}ypal").unwrap(), "paypal");
        // ml_normalize lowercases, strips accents.
        assert_eq!(MlNormalize::new().try_run("Café").unwrap(), "cafe");
        // Infallible presets.
        assert_eq!(strip_format("hello   world"), "hello world");
        assert_eq!(strip_bidi("pass\u{00AD}word"), "password");
        // canonicalize_strict preserves script/accents; strip_obfuscation runs.
        assert_eq!(canonicalize_strict("café").unwrap(), "café");
        assert_eq!(strip_obfuscation("p\u{0430}ypal").unwrap(), "paypal");
        // A bad emoji_style surfaces InvalidArgument; a bad lang is in `key_presets_surface`.
        assert_eq!(
            "bogus".parse::<EmojiStyle>().unwrap_err().kind(),
            crate::ErrorKind::InvalidArgument
        );
    }

    #[test]
    #[cfg(feature = "keys")]
    fn key_presets_surface() {
        // Key presets are case/accent/script insensitive.
        assert_eq!(search_key("CAFÉ", None).unwrap(), "cafe");
        assert_eq!(sort_key("Москва", None).unwrap(), "moskva");
        assert_eq!(CatalogKey::new().try_run("Café").unwrap(), "cafe");
        // A bad lang surfaces InvalidArgument.
        assert_eq!(
            search_key("x", Some("zzz")).unwrap_err().kind(),
            crate::ErrorKind::InvalidArgument
        );
    }

    #[test]
    fn list_profiles_surface() {
        let profiles = list_profiles();
        // Known profiles are present, and the list is sorted (stable contract).
        assert!(profiles.iter().any(|p| p == "llm_guardrail"));
        assert!(profiles.iter().any(|p| p == "search_index"));
        let mut sorted = profiles.clone();
        sorted.sort();
        assert_eq!(profiles, sorted);
    }

    #[test]
    fn get_pipeline_surface() {
        // A known profile builds a reusable handle and processes text.
        let pipe = get_pipeline("search_index").unwrap();
        // search_index: NFKC → transliterate → strip_accents → fold_case →
        // collapse_whitespace, so "Café" lowercases and loses its accent.
        assert_eq!(pipe.process("Café").unwrap(), "cafe");
        // The handle is reusable across inputs.
        assert_eq!(pipe.process("Москва").unwrap(), "moskva");
        // An unknown profile surfaces an InvalidArgument error naming the profile.
        let err = get_pipeline("does_not_exist").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::InvalidArgument);
        assert!(
            err.to_string().contains("does_not_exist"),
            "message should name the unknown profile: {err}"
        );
        // Opaque: no inner source leaks.
        assert!(std::error::Error::source(&err).is_none());
    }

    #[test]
    #[cfg(feature = "hostname")]
    fn is_suspicious_hostname_surface() {
        // Plain ASCII hostname: not suspicious, single-script, canonical == input.
        let a = analyze_hostname("example.com");
        assert!(!a.suspicious && !a.mixed_script);
        assert_eq!(a.canonical, "example.com");
        assert!(!is_suspicious_hostname("example.com"));
        // A label mixing Cyrillic 'а' (U+0430) into Latin "paypal" is a homoglyph
        // spoof — flagged, with the mixed-script / confusable findings set.
        let a2 = analyze_hostname("p\u{0430}ypal.com");
        assert!(a2.suspicious);
        assert!(a2.mixed_script || a2.has_confusables);
        assert!(is_suspicious_hostname("p\u{0430}ypal.com"));
    }
}
