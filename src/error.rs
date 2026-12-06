//! Pure-Rust error type for the disarm core.
//!
//! `Error` is the single internal error enum constructed by the pure-Rust
//! helper functions.  It carries the structured fields needed to render each
//! message via its `Display` impl (`thiserror`). All messages follow one house
//! style (see [`Error`](crate::Error)), enforced by `messages_follow_house_style` (#187).
//!
//! The PyO3 boundary converts `Error` into a Python exception via
//! [`From<Error> for pyo3::PyErr`].  That conversion is the **only** place the
//! core couples to PyO3: it maps each variant into disarm's unified exception
//! hierarchy — the `DisarmError` base or one of its `InvalidArgumentError` /
//! `ResourceLimitError` / `UnsupportedError` subclasses (#183), so
//! `except DisarmError` catches every variant (it missed the five
//! formerly-bare-`PyValueError` sites before #183).
//!
//! Each variant also exposes a stable machine-readable [`ErrorRepr::code`] — new
//! metadata that is not yet surfaced to Python and changes no behaviour.

#![cfg_attr(
    not(test),
    deny(
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented
    )
)]

use thiserror::Error;

/// Internal error type for the disarm core.
///
/// One variant per distinct error currently constructed across the core.
///
/// ## Message style (#187)
///
/// Every `#[error(...)]` message follows one policy, enforced by
/// `messages_follow_house_style` below:
/// - **No prefix.** The exception *type* already identifies disarm, so messages
///   carry no `disarm:` prefix.
/// - **Lowercase first word**, an identifier included (`register_lang()`,
///   `max_length`, `strict_iso9`): the test admits no capital.
/// - **Single quotes** around an echoed string value: `got '{got}'`, not
///   `{got:?}`. The exception is the one caller-controlled arbitrary-content
///   field, the `register_lang` bad `keys`, which uses `{:?}` (double quotes)
///   so embedded quotes or control characters stay unambiguous. (The
///   `Untranslatable` char also uses `{:?}`, but `char` Debug already renders
///   single quotes while safely escaping control characters.)
/// - **Names the offending value and a remedy** (valid options, a limit, a
///   command, or a flag to pass) wherever one applies.
//
// A variant marked `cfg_attr(not(feature = "extension-module"), allow(dead_code))`
// is raised only by the Python binding, so the pure build never constructs it; one
// marked with a feature group (`keys`, `encoding`) is raised only by that group's
// functions. Each stays defined in every build: its message, code and `ErrorKind` are
// shared.
#[derive(Debug, Error)]
pub(crate) enum ErrorRepr {
    /// Invalid `errors=` mode string (`ErrorMode::parse`).
    #[error("errors must be 'replace', 'ignore', or 'preserve', got '{got}'")]
    InvalidErrorMode {
        /// The offending value.
        got: String,
    },

    /// Invalid normalization form for `normalize`/`is_normalized`.
    #[error(
        "form must be {}, got '{got}'",
        crate::normalize::Form::accepted_tokens()
    )]
    InvalidNormForm {
        /// The offending value.
        got: String,
    },

    /// Invalid normalization form for the `TextPipeline` `normalize` step.
    #[error(
        "normalize must be {}, got '{got}'",
        crate::normalize::Form::accepted_tokens()
    )]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    InvalidPipelineNormForm {
        /// The offending value.
        got: String,
    },

    /// Invalid `emoji_style` for `ml_normalize`.
    #[error("emoji_style must be 'cldr' or 'none', got '{got}'")]
    InvalidEmojiStyle {
        /// The offending value.
        got: String,
    },

    /// Invalid `platform` for `sanitize_filename`.
    #[error("platform must be 'universal', 'windows', or 'posix', got '{got}'")]
    InvalidPlatform {
        /// The offending value.
        got: String,
    },

    /// Invalid `target_script` for confusables functions.
    #[error(
        "target_script must be one of {}, got '{got}'",
        crate::confusables::Target::accepted_tokens()
    )]
    InvalidTargetScript {
        /// The offending value.
        got: String,
    },

    /// Invalid `digit_policy` for confusables functions (#561).
    #[error(
        "digit_policy must be {}, got '{got}'",
        crate::confusables::DigitPolicy::accepted_tokens()
    )]
    InvalidDigitPolicy {
        /// The offending value.
        got: String,
    },

    /// Invalid `key` for [`crate::api::find_key_collisions`] (#620).
    #[error(
        "key must be 'fold_case', 'search_key', 'catalog_key', 'canonicalize', \
         'canonicalize_strict', or 'normalize_confusables', got '{got}'"
    )]
    #[cfg_attr(not(feature = "keys"), allow(dead_code))]
    InvalidKeyForm {
        /// The offending value.
        got: String,
    },

    /// A name that is no anomaly kind (`AnomalyKind::from_str`, #946).
    #[error(
        "anomaly kind must be one of {}, got '{got}'",
        crate::anomalies::AnomalyKind::accepted_tokens()
    )]
    InvalidAnomalyKind {
        /// The offending value.
        got: String,
    },

    /// Invalid transliteration scheme string (`Scheme::from_str`, #352).
    #[error("scheme must be 'default', 'strict_iso9', or 'gost7034', got '{got}'")]
    InvalidScheme {
        /// The offending value.
        got: String,
    },

    /// Invalid `UrlComponent` token (`UrlComponent::from_str`).
    #[error("url component must be 'path', 'segment', 'query', or 'form', got '{got}'")]
    InvalidUrlComponent {
        /// The offending value.
        got: String,
    },

    /// Invalid `ReverseLang` code (`ReverseLang::from_str`).
    #[error("reverse language must be 'el', 'ru', or 'uk', got '{got}'")]
    InvalidReverseLang {
        /// The offending value.
        got: String,
    },

    /// Invalid `AmbiguousWidth` token (`AmbiguousWidth::from_str`).
    #[error("ambiguous width must be 'narrow' or 'wide', got '{got}'")]
    InvalidAmbiguousWidth {
        /// The offending value.
        got: String,
    },

    /// Invalid `OnMalformed` token (`OnMalformed::from_str`).
    #[error("on_malformed must be 'replace' or 'fail', got '{got}'")]
    #[cfg_attr(not(feature = "encoding"), allow(dead_code))]
    InvalidOnMalformed {
        /// The offending value.
        got: String,
    },

    /// A `Scheme` the catalog key has no romanization step for (`CatalogKey::try_run`).
    #[error("catalog_key supports the 'default' and 'strict_iso9' schemes, got '{got}'")]
    #[cfg_attr(not(feature = "keys"), allow(dead_code))]
    UnsupportedCatalogScheme {
        /// The offending scheme's token.
        got: String,
    },

    /// A name that is neither a preset nor a policy profile (`Preset::from_str`).
    #[error("unknown preset '{got}'; available: {available}")]
    UnknownPreset {
        /// The offending name.
        got: String,
        /// Comma-joined list of the accepted names.
        available: String,
    },

    /// Unknown named policy profile passed to `get_pipeline` (#404).
    #[error("unknown profile '{got}'; available: {available}")]
    UnknownProfile {
        /// The offending profile name.
        got: String,
        /// Comma-joined list of available profile names.
        available: String,
    },

    /// Unknown `lang` code passed to `lang_info` metadata lookup (#404).
    #[error("unknown language code '{got}'")]
    UnknownLangInfo {
        /// The offending code.
        got: String,
    },

    /// Unknown `script` name passed to `script_info` metadata lookup (#404).
    #[error("unknown script '{got}'")]
    UnknownScript {
        /// The offending script name.
        got: String,
    },

    /// Unknown `lang` code (eager validation, #68).
    #[error(
        "unknown language code '{got}'{suggestion}; expected 'auto', a BCP-47 \
         alias (nb, nn, da), or one of: {valid}"
    )]
    UnknownLang {
        /// The offending code (rendered with `{:?}` to match the original).
        got: String,
        /// Pre-rendered " (did you mean 'xx'?)" hint, or empty (#186).
        suggestion: String,
        /// Comma-joined list of valid codes.
        valid: String,
    },

    /// Mutually-exclusive flags, raised at the transliterate scalar/context/batch
    /// entry points (#130). Maps to `InvalidArgumentError` (#183).
    #[error("strict_iso9 and gost7034 are mutually exclusive")]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    MutuallyExclusiveBare,

    /// Mutually-exclusive flags, raised at the `TextPipeline` constructor. Same
    /// message and `InvalidArgumentError` mapping as `MutuallyExclusiveBare`;
    /// the two are kept distinct only by construction site (a future cleanup
    /// could merge them now that the Py-type split they encoded is gone).
    #[error("strict_iso9 and gost7034 are mutually exclusive")]
    MutuallyExclusivePipeline,

    /// A non-default `digit_policy` on a pipeline with no confusables step (#646).
    ///
    /// Rejected at construction rather than kept and never run: a security-relevant
    /// setting that silently does nothing is the failure #646 was filed for.
    #[error("digit_policy='{policy}' needs a confusables step, and {pipeline} has none")]
    DigitPolicyWithoutConfusables {
        /// The policy that was asked for.
        policy: String,
        /// The pipeline's `repr`, so the message shows the steps it does have.
        pipeline: String,
    },

    /// Batch size over [`crate::MAX_BATCH_SIZE`].
    #[error("batch too large ({len} items); maximum is {max} items")]
    #[cfg_attr(
        not(any(feature = "keys", feature = "extension-module")),
        allow(dead_code)
    )]
    BatchTooLarge {
        /// The submitted batch length.
        len: usize,
        /// The maximum allowed.
        max: usize,
    },

    /// Registered replacements expanded the input past the output cap.
    #[error(
        "registered replacements expanded the input to {size} bytes, exceeding the {max} byte limit"
    )]
    ReplacementOutputTooLarge {
        /// The produced size in bytes.
        size: usize,
        /// The maximum allowed.
        max: usize,
    },

    /// A preset grew its input by more than the preset output ceiling (#768).
    ///
    /// The name is historical: NFKC was the only step checked when this was added. Any
    /// step that grows the text is checked now, and the code string stays
    /// `normalize_output_too_large` so no caller matching on it breaks.
    #[error(
        "a preset expanded the input from {input} to {size} bytes, more than the {max} bytes \
         of growth it allows"
    )]
    NormalizeOutputTooLarge {
        /// The size of the preset's input, in bytes.
        input: usize,
        /// The produced size in bytes.
        size: usize,
        /// The most the output may exceed the input by.
        max: usize,
    },

    /// A registry lock is poisoned: a thread panicked while holding it. The registry is
    /// not read through after that (`crate::lock`).
    #[error(
        "{registry}: lock poisoned by a thread that panicked while holding it; disarm will \
         not use it again in this process, so restart the process"
    )]
    RegistryPoisoned {
        /// The registry's name.
        registry: &'static str,
    },

    /// A fixed-point loop over the confusable fold ran out of passes while the text was
    /// still changing. The last iterate could still hold a confusable, so it is refused
    /// rather than returned. No known input reaches this.
    #[error("the confusable fold did not reach a fixed point within {passes} passes")]
    FoldDidNotConverge {
        /// The pass budget that ran out.
        passes: usize,
    },

    /// A registration mutation attempted after `seal_registrations()`.
    #[error(
        "{op}: registration tables are sealed (seal_registrations() was called); \
         register/remove/clear are not permitted after sealing"
    )]
    Sealed {
        /// The attempted operation name.
        op: String,
    },

    /// `register_lang` would exceed the registered-language cap. Maps to
    /// `ResourceLimitError` (#183).
    #[error(
        "register_lang(): maximum of {max} registered languages reached; \
         re-registering an existing code is still allowed"
    )]
    RegisterLangLimit {
        /// The maximum number of registered languages.
        max: usize,
    },

    /// `register_lang` mapping keys are not single Unicode characters. Maps to
    /// `InvalidArgumentError` (#183).
    #[error(
        "register_lang(): mapping keys must be exactly one Unicode character; \
         invalid keys: {keys}"
    )]
    RegisterLangBadKeys {
        /// Pre-rendered, comma-joined list of the offending keys (each `{:?}`).
        keys: String,
    },

    /// `register_replacements` would exceed the replacements cap. Maps to
    /// `ResourceLimitError` (#183).
    #[error(
        "register_replacements(): table would exceed the maximum of {max} entries \
         (projected size: {projected}); call clear_replacements() first"
    )]
    RegisterReplacementsLimit {
        /// The maximum number of replacement entries.
        max: usize,
        /// The projected table size.
        projected: usize,
    },

    /// `register_replacements` keys too large for the longest-match automaton to index:
    /// past aho-corasick's state or pattern-length limit, about 2 GiB of key bytes. Maps
    /// to `ResourceLimitError`.
    #[error(
        "register_replacements(): the replacement keys are too large to compile into a \
         matcher ({detail}); register fewer or shorter keys"
    )]
    ReplacementKeysTooLarge {
        /// The automaton builder's message: a limit and a size, never key content.
        detail: String,
    },

    /// No context dictionary found for the language.
    #[error(
        "context dictionary for {lang} not found; context-aware transliteration needs \
         the prebuilt dictionaries: run `bash scripts/bootstrap_dicts.sh` (from a \
         source checkout) and set the DISARM_DICT_DIR environment variable to the \
         output directory (see docs/user-guide/abjad-transliteration.md)"
    )]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    ContextDictNotFound {
        /// Human-readable language name (e.g. "Arabic").
        lang: String,
    },

    /// Context dictionary found but corrupt (#107).
    #[error(
        "context dictionary for {lang} is corrupt and could not be loaded: {reason}; \
         rebuild it with `bash scripts/bootstrap_dicts.sh` (from a source checkout)"
    )]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    ContextDictCorrupt {
        /// Human-readable language name (e.g. "Arabic").
        lang: String,
        /// The underlying corruption detail (flattened sub-error text, #188).
        reason: String,
    },

    /// Explicit encoding label not recognised (`decode_to_utf8`).
    #[error("unknown encoding: '{got}'{suggestion}")]
    #[cfg_attr(not(feature = "encoding"), allow(dead_code))]
    UnknownEncoding {
        /// The unrecognised label.
        got: String,
        /// Pre-rendered " (did you mean 'UTF-8'?)" hint, or empty (#186).
        suggestion: String,
    },

    /// Auto-detected encoding label is not supported (`decode_to_utf8`).
    #[error("auto-detected encoding '{got}' is not supported")]
    #[cfg_attr(not(feature = "encoding"), allow(dead_code))]
    UnsupportedAutoEncoding {
        /// The detected-but-unsupported label.
        got: String,
    },

    /// Auto-detection confidence below the caller's threshold.
    #[error(
        "encoding detection confidence {confidence:.2} is below the required \
         minimum {min_confidence:.2} (best guess: '{guess}'); \
         provide an explicit encoding instead"
    )]
    #[cfg_attr(not(feature = "encoding"), allow(dead_code))]
    EncodingConfidenceTooLow {
        /// The detection confidence.
        confidence: f64,
        /// The caller's required minimum.
        min_confidence: f64,
        /// The best-guess encoding label.
        guess: String,
    },

    /// `decode_to_utf8` was given a `min_confidence` outside the valid [0.0, 1.0]
    /// range. Validated in the core (the single source of truth) rather than only
    /// in the `_api_encoding.py` wrapper, so the raw `_decode_to_utf8` PyO3 entrypoint —
    /// which bypasses that wrapper — is held to the same contract. Maps to
    /// `InvalidArgumentError`.
    #[error("min_confidence must be between 0.0 and 1.0, got {min_confidence}")]
    #[cfg_attr(not(feature = "encoding"), allow(dead_code))]
    MinConfidenceOutOfRange {
        /// The caller-supplied confidence threshold.
        min_confidence: f64,
    },

    /// Reverse transliteration not supported for the requested language. Maps to
    /// `UnsupportedError` (#183).
    #[error("reverse transliteration not supported for lang '{lang}'; available: {available}")]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    ReverseUnsupportedLang {
        /// The requested language.
        lang: String,
        /// Comma-joined list of supported languages.
        available: String,
    },

    /// `errors="strict"` hit a character with no transliteration (#184).
    #[error("no transliteration for {ch:?} (U+{:04X}) at byte offset {byte_offset}", *ch as u32)]
    Untranslatable {
        /// The offending character.
        ch: char,
        /// Its byte offset in the input.
        byte_offset: usize,
    },

    /// `decode_to_utf8(strict=True)` hit malformed input that would otherwise be
    /// silently replaced with U+FFFD (#189).
    #[error(
        "decoding as '{encoding}' replaced malformed or invalid byte sequences \
         (lossy); pass strict=False to accept the lossy result and inspect had_errors"
    )]
    #[cfg_attr(not(feature = "encoding"), allow(dead_code))]
    LossyDecode {
        /// The encoding that was decoded from.
        encoding: String,
    },

    /// `transliterate()`: `lang` (forward) and `target` (reverse) both set (#231).
    #[error("'lang' and 'target' are mutually exclusive")]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    LangTargetExclusive,

    /// `transliterate()`: `context` (forward-only) and `target` (reverse) both set (#231).
    #[error("'context' and 'target' are mutually exclusive")]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    ContextTargetExclusive,

    /// `transliterate()`: `tones` combined with `context` (#231).
    #[error(
        "'tones' cannot be used with 'context' — context-aware \
         transliteration does not produce toned pinyin"
    )]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    TonesWithContext,

    /// `transliterate()`: `errors="strict"` combined with `context` (#231).
    #[error(
        "errors='strict' cannot be used with 'context' — strict mode is \
         only available for context-free transliteration"
    )]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    StrictWithContext,

    /// `transliterate()`: forward-only parameters supplied alongside `target` (#231).
    #[error("forward-only parameters ({names}) cannot be used with 'target'")]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    ForwardOnlyWithTarget {
        /// Comma-joined, sorted list of the offending parameter names.
        names: String,
    },

    /// Negative `max_length` (sanitize_filename). The PyO3 entrypoints
    /// accept a signed integer and validate here so the raw functions are held to
    /// the same contract as the `_api.py` and `_api_text.py` wrappers (#231).
    #[error("max_length must be non-negative, got {got}")]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    NegativeMaxLength {
        /// The offending value.
        got: i64,
    },

    /// Negative `max_graphemes` (grapheme_truncate) (#231).
    #[error("max_graphemes must be non-negative, got {got}")]
    #[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
    NegativeMaxGraphemes {
        /// The offending value.
        got: i64,
    },

    /// `replacement` for `strip_log_injection` contains a character the call
    /// itself neutralizes — it would break the "no raw CR/LF/ESC in output" and
    /// idempotency guarantees.
    #[error(
        "replacement must not contain a character this call neutralizes \
         (found U+{codepoint:04X})"
    )]
    InvalidLogReplacement {
        /// The offending character's code point.
        codepoint: u32,
    },

    /// `separator` for `sanitize_filename` contains a character a filename must not
    /// carry: one the platform forbids, a path separator (`/` or `\` on every
    /// platform), whitespace, a control, or anything outside printable ASCII. The
    /// separator is inserted after the illegal characters are removed, so an
    /// unvalidated one put `/`, NUL or a bidi control straight back into the name.
    #[error(
        "separator must be ' ' or printable, non-space ASCII with no character that is \
         illegal in a filename and no path separator (found U+{codepoint:04X})"
    )]
    InvalidFilenameSeparator {
        /// The offending character's code point.
        codepoint: u32,
    },
}

impl ErrorRepr {
    /// Stable machine-readable error code for this variant.
    ///
    /// Metadata (#181): a stable identifier, independent of the (mutable)
    /// human-readable message text. Reached through the public [`Error::code`]
    /// wrapper, so it is live in non-test builds (review M-D1).
    pub(crate) fn code(&self) -> &'static str {
        match self {
            ErrorRepr::InvalidErrorMode { .. } => "invalid_error_mode",
            ErrorRepr::InvalidNormForm { .. } => "invalid_norm_form",
            ErrorRepr::InvalidPipelineNormForm { .. } => "invalid_pipeline_norm_form",
            ErrorRepr::InvalidEmojiStyle { .. } => "invalid_emoji_style",
            ErrorRepr::InvalidPlatform { .. } => "invalid_platform",
            ErrorRepr::InvalidTargetScript { .. } => "invalid_target_script",
            ErrorRepr::InvalidDigitPolicy { .. } => "invalid_digit_policy",
            ErrorRepr::InvalidKeyForm { .. } => "invalid_key_form",
            ErrorRepr::InvalidAnomalyKind { .. } => "invalid_anomaly_kind",
            ErrorRepr::InvalidScheme { .. } => "invalid_scheme",
            ErrorRepr::InvalidUrlComponent { .. } => "invalid_url_component",
            ErrorRepr::InvalidReverseLang { .. } => "invalid_reverse_lang",
            ErrorRepr::InvalidAmbiguousWidth { .. } => "invalid_ambiguous_width",
            ErrorRepr::InvalidOnMalformed { .. } => "invalid_on_malformed",
            ErrorRepr::UnsupportedCatalogScheme { .. } => "unsupported_catalog_scheme",
            ErrorRepr::UnknownPreset { .. } => "unknown_preset",
            ErrorRepr::InvalidLogReplacement { .. } => "invalid_log_replacement",
            ErrorRepr::InvalidFilenameSeparator { .. } => "invalid_filename_separator",
            ErrorRepr::UnknownProfile { .. } => "unknown_profile",
            ErrorRepr::UnknownLangInfo { .. } => "unknown_lang_info",
            ErrorRepr::UnknownScript { .. } => "unknown_script",
            ErrorRepr::UnknownLang { .. } => "unknown_lang",
            ErrorRepr::MutuallyExclusiveBare | ErrorRepr::MutuallyExclusivePipeline => {
                "mutually_exclusive"
            }
            ErrorRepr::DigitPolicyWithoutConfusables { .. } => "digit_policy_without_confusables",
            ErrorRepr::BatchTooLarge { .. } => "batch_too_large",
            ErrorRepr::ReplacementOutputTooLarge { .. } => "replacement_output_too_large",
            ErrorRepr::NormalizeOutputTooLarge { .. } => "normalize_output_too_large",
            ErrorRepr::FoldDidNotConverge { .. } => "fold_did_not_converge",
            ErrorRepr::Sealed { .. } => "sealed",
            ErrorRepr::RegistryPoisoned { .. } => "registry_poisoned",
            ErrorRepr::RegisterLangLimit { .. } => "register_lang_limit",
            ErrorRepr::RegisterLangBadKeys { .. } => "register_lang_bad_keys",
            ErrorRepr::RegisterReplacementsLimit { .. } => "register_replacements_limit",
            ErrorRepr::ReplacementKeysTooLarge { .. } => "replacement_keys_too_large",
            ErrorRepr::ContextDictNotFound { .. } => "context_dict_not_found",
            ErrorRepr::ContextDictCorrupt { .. } => "context_dict_corrupt",
            ErrorRepr::UnknownEncoding { .. } => "unknown_encoding",
            ErrorRepr::UnsupportedAutoEncoding { .. } => "unsupported_auto_encoding",
            ErrorRepr::EncodingConfidenceTooLow { .. } => "encoding_confidence_too_low",
            ErrorRepr::MinConfidenceOutOfRange { .. } => "min_confidence_out_of_range",
            ErrorRepr::ReverseUnsupportedLang { .. } => "reverse_unsupported_lang",
            ErrorRepr::Untranslatable { .. } => "untranslatable",
            ErrorRepr::LossyDecode { .. } => "lossy_decode",
            ErrorRepr::LangTargetExclusive => "lang_target_exclusive",
            ErrorRepr::ContextTargetExclusive => "context_target_exclusive",
            ErrorRepr::TonesWithContext => "tones_with_context",
            ErrorRepr::StrictWithContext => "strict_with_context",
            ErrorRepr::ForwardOnlyWithTarget { .. } => "forward_only_with_target",
            ErrorRepr::NegativeMaxLength { .. } => "negative_max_length",
            ErrorRepr::NegativeMaxGraphemes { .. } => "negative_max_graphemes",
        }
    }
}

/// Convert a caller-supplied signed `max_length` to `usize`, rejecting negatives
/// in the core (#231).
///
/// The PyO3 entrypoints accept a *signed* integer so a negative value raises
/// disarm's `InvalidArgumentError` (the documented contract) instead of
/// PyO3's `OverflowError` from a silent unsigned conversion. On 64-bit targets
/// the only `try_from` failure is a negative value.
// Only the Python binding passes a signed integer here; compiled for it and for the
// unit tests.
#[cfg(any(feature = "extension-module", test))]
pub(crate) fn checked_max_length(value: i64) -> Result<usize, ErrorRepr> {
    usize::try_from(value).map_err(|_| ErrorRepr::NegativeMaxLength { got: value })
}

/// Convert a caller-supplied signed `max_graphemes` to `usize`, rejecting
/// negatives in the core (#231). See [`checked_max_length`].
// Only the Python binding passes a signed integer here; compiled for it and for the
// unit tests.
#[cfg(any(feature = "extension-module", test))]
pub(crate) fn checked_max_graphemes(value: i64) -> Result<usize, ErrorRepr> {
    usize::try_from(value).map_err(|_| ErrorRepr::NegativeMaxGraphemes { got: value })
}

/// `items` quoted and joined for an error message: `'a', 'b', or 'c'`.
///
/// The messages that list a parameter's accepted tokens build the list from the type
/// that defines them, so a new value reaches the message by construction.
pub(crate) fn quoted_alternatives<const N: usize>(items: [&str; N]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| format!("'{item}'")).collect();
    match quoted.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} or {second}"),
        [init @ .., last] => format!("{}, or {last}", init.join(", ")),
    }
}

#[cfg(feature = "extension-module")]
impl From<ErrorRepr> for pyo3::PyErr {
    /// Convert a core `ErrorRepr` into a Python exception from disarm's unified
    /// hierarchy (#183): a [`crate::py::DisarmError`] base with `InvalidArgumentError`
    /// / `ResourceLimitError` / `UnsupportedError` subclasses. Every variant maps
    /// to exactly one of them, so `except DisarmError` catches all of them —
    /// including the five sites that were previously bare `PyValueError`
    /// (mutually-exclusive flags, register limits, reverse unsupported lang) and
    /// silently escaped it. `DisarmError` remains a `ValueError` subclass, so
    /// existing `except ValueError` code is unaffected. The message is `Display`,
    /// identical to before at every site.
    ///
    /// The match is exhaustive (no wildcard) on purpose: a new variant must be
    /// assigned a category here, not silently default.
    fn from(err: ErrorRepr) -> Self {
        let msg = err.to_string();

        // #188: surface the underlying error as a chained `__cause__` for a
        // variant that wraps one, instead of only flattening it into the message.
        // Peeked by reference before `err` is consumed by the category match;
        // attached under the GIL afterwards. The cause carries the underlying
        // detail's text in a `ValueError`.
        let cause: Option<pyo3::PyErr> = match &err {
            ErrorRepr::ContextDictCorrupt { reason, .. } => {
                Some(pyo3::exceptions::PyValueError::new_err(reason.clone()))
            }
            _ => None,
        };

        let err_py = match err {
            // InvalidArgumentError — a bad argument value or a contradictory
            // combination of arguments.
            ErrorRepr::InvalidErrorMode { .. }
            | ErrorRepr::InvalidNormForm { .. }
            | ErrorRepr::InvalidPipelineNormForm { .. }
            | ErrorRepr::InvalidEmojiStyle { .. }
            | ErrorRepr::InvalidPlatform { .. }
            | ErrorRepr::InvalidTargetScript { .. }
            | ErrorRepr::InvalidDigitPolicy { .. }
            | ErrorRepr::InvalidKeyForm { .. }
            | ErrorRepr::InvalidAnomalyKind { .. }
            | ErrorRepr::InvalidScheme { .. }
            | ErrorRepr::InvalidUrlComponent { .. }
            | ErrorRepr::InvalidReverseLang { .. }
            | ErrorRepr::InvalidAmbiguousWidth { .. }
            | ErrorRepr::InvalidOnMalformed { .. }
            | ErrorRepr::UnsupportedCatalogScheme { .. }
            | ErrorRepr::UnknownPreset { .. }
            | ErrorRepr::InvalidLogReplacement { .. }
            | ErrorRepr::InvalidFilenameSeparator { .. }
            | ErrorRepr::UnknownProfile { .. }
            | ErrorRepr::UnknownLangInfo { .. }
            | ErrorRepr::UnknownScript { .. }
            | ErrorRepr::UnknownLang { .. }
            | ErrorRepr::MutuallyExclusiveBare
            | ErrorRepr::MutuallyExclusivePipeline
            | ErrorRepr::DigitPolicyWithoutConfusables { .. }
            | ErrorRepr::RegisterLangBadKeys { .. }
            | ErrorRepr::UnknownEncoding { .. }
            | ErrorRepr::MinConfidenceOutOfRange { .. }
            | ErrorRepr::LangTargetExclusive
            | ErrorRepr::ContextTargetExclusive
            | ErrorRepr::TonesWithContext
            | ErrorRepr::StrictWithContext
            | ErrorRepr::ForwardOnlyWithTarget { .. }
            | ErrorRepr::NegativeMaxLength { .. }
            | ErrorRepr::NegativeMaxGraphemes { .. } => {
                crate::py::InvalidArgumentError::new_err(msg)
            }

            // ResourceLimitError — a configured limit was exceeded.
            ErrorRepr::BatchTooLarge { .. }
            | ErrorRepr::ReplacementOutputTooLarge { .. }
            | ErrorRepr::NormalizeOutputTooLarge { .. }
            | ErrorRepr::FoldDidNotConverge { .. }
            | ErrorRepr::RegisterLangLimit { .. }
            | ErrorRepr::RegisterReplacementsLimit { .. }
            | ErrorRepr::ReplacementKeysTooLarge { .. } => {
                crate::py::ResourceLimitError::new_err(msg)
            }

            // UnsupportedError — a requested feature is unavailable, including a
            // registration once the tables are sealed (see `Error::kind`).
            ErrorRepr::UnsupportedAutoEncoding { .. }
            | ErrorRepr::ReverseUnsupportedLang { .. }
            | ErrorRepr::Sealed { .. } => crate::py::UnsupportedError::new_err(msg),

            // Base DisarmError — state / data errors that fit no category above.
            ErrorRepr::ContextDictNotFound { .. }
            | ErrorRepr::ContextDictCorrupt { .. }
            | ErrorRepr::EncodingConfidenceTooLow { .. }
            | ErrorRepr::Untranslatable { .. }
            | ErrorRepr::LossyDecode { .. }
            | ErrorRepr::RegistryPoisoned { .. } => crate::py::DisarmError::new_err(msg),
        };

        if let Some(cause_err) = cause {
            pyo3::Python::attach(|py| err_py.set_cause(py, Some(cause_err)));
        }
        err_py
    }
}

// ── Public opaque error (#38) ────────────────────────────────────────────────

/// The error type returned by disarm's fallible Rust API ([`crate::api`]).
///
/// Opaque by design: the internal `ErrorRepr` variants are an implementation
/// detail and may change without a breaking release. Callers branch on the
/// coarse, stable [`Error::kind`] (or read the stable [`Error::code`] / the
/// `Display` message), never on a concrete variant. `source()` deliberately
/// returns `None` so an inner error, should a variant ever wrap one, does not
/// leak into the public contract.
#[derive(Debug)]
pub struct Error(ErrorRepr);

/// Coarse, stable classification of an [`Error`](crate::Error).
///
/// This is the part of the error contract callers may rely on. The set is
/// `#[non_exhaustive]`: a future release may add a kind, so always include a
/// wildcard arm when matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// A bad argument value or a contradictory combination of arguments.
    InvalidArgument,
    /// A configured limit was exceeded.
    ResourceLimit,
    /// A requested feature or resource is unavailable.
    Unsupported,
    /// A residual state/data error fitting no category above. Unstable: errors
    /// here may be reclassified into a more specific kind in a future release.
    Other,
}

impl Error {
    /// The coarse, stable [`ErrorKind`] of this error.
    ///
    /// The partition mirrors the Python exception hierarchy (`InvalidArgumentError`
    /// / `ResourceLimitError` / `UnsupportedError` / `DisarmError`).
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        match &self.0 {
            ErrorRepr::InvalidErrorMode { .. }
            | ErrorRepr::InvalidNormForm { .. }
            | ErrorRepr::InvalidPipelineNormForm { .. }
            | ErrorRepr::InvalidEmojiStyle { .. }
            | ErrorRepr::InvalidPlatform { .. }
            | ErrorRepr::InvalidTargetScript { .. }
            | ErrorRepr::InvalidDigitPolicy { .. }
            | ErrorRepr::InvalidKeyForm { .. }
            | ErrorRepr::InvalidAnomalyKind { .. }
            | ErrorRepr::InvalidScheme { .. }
            | ErrorRepr::InvalidUrlComponent { .. }
            | ErrorRepr::InvalidReverseLang { .. }
            | ErrorRepr::InvalidAmbiguousWidth { .. }
            | ErrorRepr::InvalidOnMalformed { .. }
            | ErrorRepr::UnsupportedCatalogScheme { .. }
            | ErrorRepr::UnknownPreset { .. }
            | ErrorRepr::InvalidLogReplacement { .. }
            | ErrorRepr::InvalidFilenameSeparator { .. }
            | ErrorRepr::UnknownProfile { .. }
            | ErrorRepr::UnknownLangInfo { .. }
            | ErrorRepr::UnknownScript { .. }
            | ErrorRepr::UnknownLang { .. }
            | ErrorRepr::MutuallyExclusiveBare
            | ErrorRepr::MutuallyExclusivePipeline
            | ErrorRepr::DigitPolicyWithoutConfusables { .. }
            | ErrorRepr::RegisterLangBadKeys { .. }
            | ErrorRepr::UnknownEncoding { .. }
            | ErrorRepr::MinConfidenceOutOfRange { .. }
            | ErrorRepr::LangTargetExclusive
            | ErrorRepr::ContextTargetExclusive
            | ErrorRepr::TonesWithContext
            | ErrorRepr::StrictWithContext
            | ErrorRepr::ForwardOnlyWithTarget { .. }
            | ErrorRepr::NegativeMaxLength { .. }
            | ErrorRepr::NegativeMaxGraphemes { .. } => ErrorKind::InvalidArgument,

            ErrorRepr::BatchTooLarge { .. }
            | ErrorRepr::ReplacementOutputTooLarge { .. }
            | ErrorRepr::NormalizeOutputTooLarge { .. }
            | ErrorRepr::FoldDidNotConverge { .. }
            | ErrorRepr::RegisterLangLimit { .. }
            | ErrorRepr::RegisterReplacementsLimit { .. }
            | ErrorRepr::ReplacementKeysTooLarge { .. } => ErrorKind::ResourceLimit,

            // A registration after `seal_registrations()` is an operation this process
            // has switched off, which is what `Unsupported` means, and what the Rust
            // API documented on all four registration functions while this arm said
            // `Other` (`formal/bindings`, E2). `Other` is documented as open to exactly
            // this reclassification; Python's class moves from the base `DisarmError`
            // to its `UnsupportedError` subclass, so an `except DisarmError` still
            // catches it.
            ErrorRepr::UnsupportedAutoEncoding { .. }
            | ErrorRepr::ReverseUnsupportedLang { .. }
            | ErrorRepr::Sealed { .. } => ErrorKind::Unsupported,

            ErrorRepr::ContextDictNotFound { .. }
            | ErrorRepr::ContextDictCorrupt { .. }
            | ErrorRepr::EncodingConfidenceTooLow { .. }
            | ErrorRepr::Untranslatable { .. }
            | ErrorRepr::LossyDecode { .. }
            | ErrorRepr::RegistryPoisoned { .. } => ErrorKind::Other,
        }
    }

    /// A stable machine-readable code for this error, independent of the
    /// (mutable) human-readable `Display` message.
    #[must_use]
    pub fn code(&self) -> &'static str {
        self.0.code()
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}

impl std::error::Error for Error {
    /// Always `None`: the opaque error never exposes an inner source, keeping the
    /// public contract decoupled from internal dependencies.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        None
    }
}

impl From<ErrorRepr> for Error {
    fn from(repr: ErrorRepr) -> Self {
        Error(repr)
    }
}

#[cfg(feature = "extension-module")]
impl From<Error> for pyo3::PyErr {
    fn from(err: Error) -> Self {
        err.0.into()
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, ErrorKind, ErrorRepr};

    /// The messages that list accepted tokens read them from the type that defines them,
    /// and read exactly as they did when the lists were written out by hand.
    #[test]
    fn the_derived_token_lists_read_as_written() {
        let got = || "x".to_owned();
        for (error, message) in [
            (
                ErrorRepr::InvalidNormForm { got: got() },
                "form must be 'NFC', 'NFD', 'NFKC', or 'NFKD', got 'x'",
            ),
            (
                ErrorRepr::InvalidPipelineNormForm { got: got() },
                "normalize must be 'NFC', 'NFD', 'NFKC', or 'NFKD', got 'x'",
            ),
            (
                ErrorRepr::InvalidDigitPolicy { got: got() },
                "digit_policy must be 'numeric', 'tr39', or 'preserve', got 'x'",
            ),
            (
                ErrorRepr::InvalidTargetScript { got: got() },
                "target_script must be one of 'latin', 'cyrillic', 'arabic', 'hebrew', got 'x'",
            ),
        ] {
            assert_eq!(error.to_string(), message);
        }
        assert_eq!(super::quoted_alternatives(["a", "b"]), "'a' or 'b'");
        assert_eq!(super::quoted_alternatives(["a"]), "'a'");
    }

    #[test]
    fn checked_max_length_rejects_a_negative_and_passes_the_rest() {
        // #231: the non-negative contract is enforced in the core, raising
        // InvalidArgumentError rather than a PyO3 OverflowError. The signed
        // entrypoints route through this shared helper.
        let err = super::checked_max_length(-1).unwrap_err();
        assert!(err
            .to_string()
            .contains("max_length must be non-negative, got -1"));
        assert_eq!(err.code(), "negative_max_length");
        assert_eq!(super::checked_max_length(0).unwrap(), 0);
        assert_eq!(super::checked_max_length(255).unwrap(), 255);
    }

    #[test]
    fn opaque_error_kind_partition_and_delegation() {
        // One representative per kind: the opaque `Error::kind()` partition must
        // agree with the `From<ErrorRepr> for PyErr` category mapping, and the
        // opaque wrapper must delegate `Display`/`code` to the inner repr.
        let cases = [
            (
                ErrorRepr::InvalidTargetScript { got: "x".into() },
                ErrorKind::InvalidArgument,
                "invalid_target_script",
            ),
            (
                ErrorRepr::BatchTooLarge { len: 2, max: 1 },
                ErrorKind::ResourceLimit,
                "batch_too_large",
            ),
            (
                ErrorRepr::ReverseUnsupportedLang {
                    lang: "zz".into(),
                    available: "ru".into(),
                },
                ErrorKind::Unsupported,
                "reverse_unsupported_lang",
            ),
            (
                ErrorRepr::Sealed {
                    op: "register_replacements".into(),
                },
                ErrorKind::Unsupported,
                "sealed",
            ),
            (
                ErrorRepr::Untranslatable {
                    ch: '\u{1F600}',
                    byte_offset: 0,
                },
                ErrorKind::Other,
                "untranslatable",
            ),
            (
                ErrorRepr::RegistryPoisoned {
                    registry: "registered languages",
                },
                ErrorKind::Other,
                "registry_poisoned",
            ),
        ];
        for (repr, kind, code) in cases {
            let display = repr.to_string();
            let err = Error::from(repr);
            assert_eq!(err.kind(), kind, "kind for {code}");
            assert_eq!(err.code(), code);
            assert_eq!(err.to_string(), display, "Display delegates to repr");
            // source() never leaks an inner error.
            assert!(std::error::Error::source(&err).is_none());
        }
    }

    /// `code()` is stable and exhaustive: every variant returns a non-empty,
    /// SCREAMING-or-snake identifier. This also keeps `code()` exercised (it is
    /// not yet wired into the Python surface).
    #[test]
    fn codes_are_nonempty_snake_case() {
        let samples = [
            ErrorRepr::InvalidErrorMode { got: "x".into() },
            ErrorRepr::InvalidNormForm { got: "x".into() },
            ErrorRepr::InvalidPipelineNormForm { got: "x".into() },
            ErrorRepr::InvalidEmojiStyle { got: "x".into() },
            ErrorRepr::InvalidPlatform { got: "x".into() },
            ErrorRepr::InvalidTargetScript { got: "x".into() },
            ErrorRepr::InvalidLogReplacement { codepoint: 0x0A },
            ErrorRepr::InvalidAmbiguousWidth { got: "x".into() },
            ErrorRepr::InvalidOnMalformed { got: "x".into() },
            ErrorRepr::UnsupportedCatalogScheme { got: "x".into() },
            ErrorRepr::UnknownPreset {
                got: "x".into(),
                available: "a, b".into(),
            },
            ErrorRepr::InvalidFilenameSeparator { codepoint: 0x2F },
            ErrorRepr::UnknownLang {
                got: "x".into(),
                suggestion: String::new(),
                valid: "a, b".into(),
            },
            ErrorRepr::MutuallyExclusiveBare,
            ErrorRepr::MutuallyExclusivePipeline,
            ErrorRepr::DigitPolicyWithoutConfusables {
                policy: "tr39".into(),
                pipeline: "TextPipeline()".into(),
            },
            ErrorRepr::BatchTooLarge { len: 2, max: 1 },
            ErrorRepr::ReplacementOutputTooLarge { size: 2, max: 1 },
            ErrorRepr::Sealed {
                op: "register".into(),
            },
            ErrorRepr::RegistryPoisoned {
                registry: "registered replacements",
            },
            ErrorRepr::RegisterLangLimit { max: 1 },
            ErrorRepr::RegisterLangBadKeys {
                keys: "\"x\"".into(),
            },
            ErrorRepr::RegisterReplacementsLimit {
                max: 1,
                projected: 2,
            },
            ErrorRepr::ReplacementKeysTooLarge {
                detail: "pattern 0 with length 2147483647 exceeds the maximum".into(),
            },
            ErrorRepr::ContextDictNotFound {
                lang: "Arabic".into(),
            },
            ErrorRepr::ContextDictCorrupt {
                lang: "Arabic".into(),
                reason: "bad".into(),
            },
            ErrorRepr::UnknownEncoding {
                got: "x".into(),
                suggestion: String::new(),
            },
            ErrorRepr::UnsupportedAutoEncoding { got: "x".into() },
            ErrorRepr::EncodingConfidenceTooLow {
                confidence: 0.5,
                min_confidence: 0.9,
                guess: "UTF-8".into(),
            },
            ErrorRepr::ReverseUnsupportedLang {
                lang: "de".into(),
                available: "ru, uk".into(),
            },
            ErrorRepr::Untranslatable {
                ch: '😀',
                byte_offset: 3,
            },
            ErrorRepr::LossyDecode {
                encoding: "Shift_JIS".into(),
            },
        ];
        for e in &samples {
            let code = e.code();
            assert!(!code.is_empty());
            assert!(
                code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "code {code:?} is not lower snake_case"
            );
        }
    }

    /// Every message follows the house style (#187): non-empty, lowercase-first,
    /// single-quoted values, and echoes the offending value.
    #[test]
    fn messages_follow_house_style() {
        // Variants that render arbitrary user content with `{:?}` (double quotes).
        fn allows_double_quote(e: &ErrorRepr) -> bool {
            matches!(e, ErrorRepr::RegisterLangBadKeys { .. })
        }

        // Lowercase so it doesn't trip the lowercase-first check when a message
        // (e.g. Sealed) begins with the echoed value itself.
        const MARKER: &str = "zzvaluezz";
        // (sample, does the message echo MARKER?)
        let samples: Vec<(ErrorRepr, bool)> = vec![
            (ErrorRepr::InvalidErrorMode { got: MARKER.into() }, true),
            (ErrorRepr::InvalidNormForm { got: MARKER.into() }, true),
            (
                ErrorRepr::InvalidPipelineNormForm { got: MARKER.into() },
                true,
            ),
            (ErrorRepr::InvalidEmojiStyle { got: MARKER.into() }, true),
            (ErrorRepr::InvalidPlatform { got: MARKER.into() }, true),
            (
                ErrorRepr::InvalidFilenameSeparator { codepoint: 0x2F },
                false,
            ),
            (ErrorRepr::InvalidTargetScript { got: MARKER.into() }, true),
            (
                ErrorRepr::InvalidAmbiguousWidth { got: MARKER.into() },
                true,
            ),
            (ErrorRepr::InvalidOnMalformed { got: MARKER.into() }, true),
            (
                ErrorRepr::UnsupportedCatalogScheme { got: MARKER.into() },
                true,
            ),
            (
                ErrorRepr::UnknownPreset {
                    got: MARKER.into(),
                    available: "a, b".into(),
                },
                true,
            ),
            (
                ErrorRepr::UnknownLang {
                    got: MARKER.into(),
                    suggestion: String::new(),
                    valid: "a, b".into(),
                },
                true,
            ),
            (ErrorRepr::MutuallyExclusiveBare, false),
            (ErrorRepr::MutuallyExclusivePipeline, false),
            (
                ErrorRepr::DigitPolicyWithoutConfusables {
                    policy: "tr39".into(),
                    pipeline: "TextPipeline()".into(),
                },
                false,
            ),
            (ErrorRepr::BatchTooLarge { len: 2, max: 1 }, false),
            (
                ErrorRepr::ReplacementOutputTooLarge { size: 2, max: 1 },
                false,
            ),
            (ErrorRepr::Sealed { op: MARKER.into() }, true),
            (ErrorRepr::RegistryPoisoned { registry: MARKER }, true),
            (ErrorRepr::RegisterLangLimit { max: 1 }, false),
            // keys are rendered with {:?} (arbitrary content) — a double-quote exception.
            (
                ErrorRepr::RegisterLangBadKeys {
                    keys: format!("{MARKER:?}"),
                },
                true,
            ),
            (
                ErrorRepr::RegisterReplacementsLimit {
                    max: 1,
                    projected: 2,
                },
                false,
            ),
            (
                ErrorRepr::ReplacementKeysTooLarge {
                    detail: MARKER.into(),
                },
                true,
            ),
            (
                ErrorRepr::ContextDictNotFound {
                    lang: MARKER.into(),
                },
                true,
            ),
            (
                ErrorRepr::ContextDictCorrupt {
                    lang: MARKER.into(),
                    reason: "bad".into(),
                },
                true,
            ),
            (
                ErrorRepr::UnknownEncoding {
                    got: MARKER.into(),
                    suggestion: String::new(),
                },
                true,
            ),
            (
                ErrorRepr::UnsupportedAutoEncoding { got: MARKER.into() },
                true,
            ),
            (
                ErrorRepr::EncodingConfidenceTooLow {
                    confidence: 0.5,
                    min_confidence: 0.9,
                    guess: MARKER.into(),
                },
                true,
            ),
            (
                ErrorRepr::MinConfidenceOutOfRange {
                    min_confidence: 1.5,
                },
                false,
            ),
            (
                ErrorRepr::ReverseUnsupportedLang {
                    lang: MARKER.into(),
                    available: "ru".into(),
                },
                true,
            ),
            (
                ErrorRepr::Untranslatable {
                    ch: '😀',
                    byte_offset: 3,
                },
                false,
            ),
            (
                ErrorRepr::LossyDecode {
                    encoding: MARKER.into(),
                },
                true,
            ),
        ];

        for (err, echoes_marker) in &samples {
            let msg = err.to_string();
            let code = err.code();
            assert!(!msg.is_empty(), "empty message for {code}");

            let first = msg.chars().next().unwrap();
            assert!(
                !first.is_alphabetic() || first.is_lowercase(),
                "{code}: message should start with a lowercase letter, not {first:?}: {msg:?}"
            );

            if !allows_double_quote(err) {
                assert!(
                    !msg.contains('"'),
                    "{code}: use single quotes, not double quotes: {msg:?}"
                );
            }

            if *echoes_marker {
                assert!(
                    msg.contains(MARKER),
                    "{code}: message must echo the offending value: {msg:?}"
                );
            }
        }
    }

    /// The "invalid argument value" family must always guide the caller to the
    /// valid set (#187): the message names the expected options or a remedy.
    #[test]
    fn invalid_value_messages_offer_a_remedy() {
        let samples = [
            ErrorRepr::InvalidErrorMode { got: "x".into() },
            ErrorRepr::InvalidNormForm { got: "x".into() },
            ErrorRepr::InvalidPipelineNormForm { got: "x".into() },
            ErrorRepr::InvalidEmojiStyle { got: "x".into() },
            ErrorRepr::InvalidPlatform { got: "x".into() },
            ErrorRepr::InvalidFilenameSeparator { codepoint: 0x2F },
            ErrorRepr::InvalidTargetScript { got: "x".into() },
            ErrorRepr::UnknownLang {
                got: "x".into(),
                suggestion: String::new(),
                valid: "a, b".into(),
            },
            ErrorRepr::MinConfidenceOutOfRange {
                min_confidence: 1.5,
            },
        ];
        for e in &samples {
            let msg = e.to_string();
            assert!(
                msg.contains("must be") || msg.contains("expected") || msg.contains("one of"),
                "{}: should name the valid options: {msg:?}",
                e.code()
            );
        }
    }

    /// The two mutually-exclusive variants intentionally share one code and one
    /// message but map to *different* Python exception types (preserved, #181).
    #[test]
    fn mutually_exclusive_variants_share_text_and_code() {
        let a = ErrorRepr::MutuallyExclusiveBare;
        let b = ErrorRepr::MutuallyExclusivePipeline;
        assert_eq!(a.to_string(), b.to_string());
        assert_eq!(a.code(), b.code());
        assert_eq!(
            a.to_string(),
            "strict_iso9 and gost7034 are mutually exclusive"
        );
    }
}
