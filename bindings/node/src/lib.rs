//! napi-rs bindings exposing the pure-Rust `disarm` core to Node.js (#44).
//!
//! Like the Ruby binding (`bindings/ruby/ext/disarm/src/lib.rs`), this file is the
//! **raw native shim**: each function is a thin wrapper over `disarm_core::api`
//! with positional arguments and string-token enums. The idiomatic TypeScript
//! surface — options objects, string-union types, sensible defaults, and the
//! `DisarmError` class — lives in the hand-written `index.ts` layer that calls
//! these. Keeping the shim dumb lets the core's surface be reshaped without
//! re-teaching the binding its idioms.
//!
//! napi-rs auto-camelCases the exported names (`normalize_confusables` →
//! `normalizeConfusables`) and generates `binding.d.ts` from these signatures and
//! doc comments. Fallible calls return a `napi::Error` whose message is prefixed
//! with `DisarmInvalidArgument:` (vs `DisarmError:`) so the TS layer can raise the
//! matching error subclass.

// S-4: this shim is an FFI boundary that must never panic across into Node. Lock
// that in structurally with the no-panic restriction lints (caught by the binding's
// clippy gate). A genuine invariant violation should return a `napi::Error`, not
// `unwrap`/`panic`.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented
    )
)]

use std::collections::HashSet;

use disarm_core::api;
use napi::bindgen_prelude::{ClassInstance, Either, Error as NapiError};
use napi_derive::napi;

/// Map a core error to a napi error, tagging the kind so the TS layer re-raises
/// the right `DisarmError` subclass.
fn map_err(e: &disarm_core::Error) -> NapiError {
    let tag = match e.kind() {
        disarm_core::ErrorKind::InvalidArgument => "DisarmInvalidArgument",
        _ => "DisarmError",
    };
    NapiError::from_reason(format!("{tag}: {e}"))
}

/// The message a caught panic carries, when `panic!` was given one.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no message")
}

/// Run an export's body, and turn a panic in it into a `DisarmError`-tagged error, which
/// the TS layer throws as a `DisarmError`. A panic cannot unwind out of the N-API call, so
/// without this Rust aborts the process. Every export's body runs inside one.
fn guard<T>(body: impl FnOnce() -> Result<T, NapiError>) -> Result<T, NapiError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).unwrap_or_else(|payload| {
        Err(NapiError::from_reason(format!(
            "DisarmError: disarm panicked: {}",
            panic_message(&*payload)
        )))
    })
}

/// [`guard`] for a body that cannot fail.
fn guard_ok<T>(body: impl FnOnce() -> T) -> Result<T, NapiError> {
    guard(|| Ok(body()))
}

/// Validate a size/threshold parameter and cast it to `usize`.
///
/// napi coerces JS numbers to `i64` here (not `u32`) precisely so a negative
/// value survives as a negative integer instead of silently wrapping to a huge
/// `u32` via `ToUint32`. We reject negatives with a `DisarmInvalidArgument`-tagged
/// error — matching the Python/Ruby bindings, whose core `checked_*` validators
/// are crate-internal and not reachable through `disarm_core::api`.
fn checked_size(name: &str, value: i64) -> Result<usize, NapiError> {
    if value < 0 {
        return Err(NapiError::from_reason(format!(
            "DisarmInvalidArgument: {name} must be non-negative (got {value})"
        )));
    }
    Ok(value as usize)
}

/// Build the anomaly lexicon set from the incoming word list. Delegates to
/// `api::lexicon`, which lowercases entries so a title-cased wordlist (`"Free"`)
/// still matches the detector's lowercased decoded words (`fr33`).
fn to_lexicon(v: Vec<String>) -> HashSet<String> {
    api::lexicon(v)
}

// ── Transliteration ───────────────────────────────────────────────────────────

/// Panics. A test-only entry point: `scripts/measure_binding_panics.py` calls it to
/// measure what this binding turns a Rust panic into. It exists only in a build made
/// with `RUSTFLAGS="--cfg disarm_panic_probe"`, which no release build sets.
#[cfg(disarm_panic_probe)]
#[napi]
#[allow(clippy::panic)]
pub fn panic_probe() -> Result<String, NapiError> {
    guard_ok(|| panic!("disarm panic probe"))
}

/// Unicode → ASCII with the default scheme, after the registered replacements.
#[napi]
pub fn transliterate(text: String) -> Result<String, NapiError> {
    guard(|| {
        api::transliterate(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// Transliterate with a scheme (`"default"` | `"strict_iso9"` | `"gost7034"`)
/// and/or a language profile (`lang`), via the core's builder. An unknown `lang`
/// throws `DisarmInvalidArgument`, as the key builders' always has.
#[napi]
pub fn transliterate_opts(
    text: String,
    scheme: String,
    lang: Option<String>,
) -> Result<String, NapiError> {
    guard(|| {
        builder(&scheme, lang)?
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// The core's `Transliterate` builder for a scheme token and an optional `lang`.
/// The `lang` is checked when the builder runs (`try_run` / `try_find_untranslatable`).
fn builder(scheme: &str, lang: Option<String>) -> Result<api::Transliterate, NapiError> {
    let mut b = api::Transliterate::new();
    if scheme != "default" {
        let scheme: api::Scheme = scheme.parse().map_err(|e| map_err(&e))?;
        b = b.scheme(scheme);
    }
    if let Some(lang) = lang {
        b = b.lang(lang);
    }
    Ok(b)
}

/// Reverse-transliterate Latin → native script. `lang` is `"el"` | `"ru"` | `"uk"`.
#[napi]
pub fn reverse_transliterate(text: String, lang: String) -> Result<String, NapiError> {
    guard(|| {
        let lang: api::ReverseLang = lang.parse().map_err(|e| map_err(&e))?;
        Ok(api::reverse_transliterate(&text, lang))
    })
}

/// Characters with no romanization, as `{ char, offset }` (byte offset), in order.
#[napi]
pub fn find_untranslatable(
    text: String,
    scheme: String,
    lang: Option<String>,
) -> Result<Vec<Untranslatable>, NapiError> {
    guard(|| {
        Ok(builder(&scheme, lang)?
            .try_find_untranslatable(&text)
            .map_err(|e| map_err(&e))?
            .into_iter()
            .map(|u| Untranslatable {
                char: u.ch.to_string(),
                // i64 (→ JS number) holds any real byte offset without the u32
                // truncation a >4 GiB input could otherwise cause.
                offset: u.offset as i64,
            })
            .collect())
    })
}

/// A character with no transliteration, located in the input.
#[napi(object)]
pub struct Untranslatable {
    /// The untranslatable character.
    pub char: String,
    /// Its byte offset in the input string.
    pub offset: i64,
}

// ── Confusables (TR39) ────────────────────────────────────────────────────────

/// Fold cross-script confusables toward `target` (`"latin"` | `"cyrillic"` | `"arabic"` | `"hebrew"`).
#[napi]
pub fn normalize_confusables(
    text: String,
    target: String,
    digit_policy: String,
) -> Result<String, NapiError> {
    guard(|| {
        let target: api::TargetScript = target.parse().map_err(|e| map_err(&e))?;
        let digit_policy: api::DigitPolicy = digit_policy.parse().map_err(|e| map_err(&e))?;
        api::NormalizeConfusables::new()
            .target(target)
            .digit_policy(digit_policy)
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// The `digitPolicy` token every key builder takes (#896): parsed once, at the boundary.
fn parse_policy(digit_policy: &str) -> Result<api::DigitPolicy, NapiError> {
    digit_policy.parse().map_err(|e| map_err(&e))
}

/// Whether `text` is already its own canonical form under `preset` (#730).
#[napi]
pub fn is_canonical(text: String, preset: String) -> Result<bool, NapiError> {
    guard(|| {
        let preset: api::Preset = preset.parse().map_err(|e| map_err(&e))?;
        api::IsCanonical::new()
            .preset(preset)
            .try_run(&text)
            .map_err(|e| map_err(&e))
    })
}

/// Whether `text` contains a character confusable with `target`.
#[napi]
pub fn is_confusable(text: String, target: String) -> Result<bool, NapiError> {
    guard(|| {
        let target: api::TargetScript = target.parse().map_err(|e| map_err(&e))?;
        Ok(api::is_confusable(&text, target))
    })
}

/// An upstream confusable source the bundled table does not fold, located in the
/// input (#563). Mirrors `Untranslatable`, its transliteration analogue.
#[napi(object)]
pub struct UnmappedConfusable {
    /// The unmapped character.
    pub char: String,
    /// Its byte offset in the input string.
    pub offset: i64,
}

/// Every upstream confusable source the bundled `target` table does not fold (#563).
#[napi]
pub fn unmapped_confusables(target: String) -> Result<Vec<String>, NapiError> {
    guard(|| {
        let target: api::TargetScript = target.parse().map_err(|e| map_err(&e))?;
        Ok(api::unmapped_confusables(target)
            .into_iter()
            .map(String::from)
            .collect())
    })
}

/// Scan `text` for confusable sources the bundled `target` table does not fold (#563).
#[napi]
pub fn find_unmapped_confusables(
    text: String,
    target: String,
) -> Result<Vec<UnmappedConfusable>, NapiError> {
    guard(|| {
        let target: api::TargetScript = target.parse().map_err(|e| map_err(&e))?;
        Ok(api::find_unmapped_confusables(&text, target)
            .into_iter()
            .map(|u| UnmappedConfusable {
                char: u.ch.to_string(),
                offset: u.offset as i64,
            })
            .collect())
    })
}

// ── Canonicalization primitives ───────────────────────────────────────────────

#[napi]
pub fn strip_accents(text: String) -> Result<String, NapiError> {
    guard_ok(|| api::strip_accents(&text).into_owned())
}

#[napi]
pub fn fold_case(text: String) -> Result<String, NapiError> {
    guard_ok(|| api::fold_case(&text).into_owned())
}

/// Whether case folding and simple lowercasing agree, so the value is a stable
/// identity key (#619).
#[napi]
pub fn is_case_fold_stable(text: String) -> Result<bool, NapiError> {
    guard_ok(|| api::is_case_fold_stable(&text))
}

/// One group of distinct inputs that reduce to the same key (#620).
#[napi(object)]
pub struct KeyCollision {
    /// The reduced form every member of the group shares.
    pub key: String,
    /// The distinct inputs that reduce to it, in order of first appearance.
    pub values: Vec<String>,
    /// Every position in the input array that belongs to this group, ascending.
    /// Not parallel to `values`: a value repeated verbatim appears once there and
    /// once per occurrence here.
    pub indices: Vec<i64>,
}

/// Which of `values` reduce to the same identity key under `key` (#620).
///
/// `key` is one of `"fold_case"`, `"search_key"`, `"catalog_key"`,
/// `"canonicalize"`, `"canonicalize_strict"`, `"normalize_confusables"`. There is
/// no default: the choice is the policy.
#[napi]
pub fn find_key_collisions(
    values: Vec<String>,
    key: String,
    lang: Option<String>,
) -> Result<Vec<KeyCollision>, NapiError> {
    guard(|| {
        let key: api::KeyForm = key.parse().map_err(|e| map_err(&e))?;
        Ok(api::find_key_collisions(&values, key, lang.as_deref())
            .map_err(|e| map_err(&e))?
            .into_iter()
            .map(|c| KeyCollision {
                key: c.key,
                values: c.values,
                indices: c.indices.into_iter().map(|i| i as i64).collect(),
            })
            .collect())
    })
}

/// The TR39 identifier skeleton plus the two prototype classes disarm's table keeps apart
/// (#650). A spoof key: its only job is to make confusable identifiers collide, and its
/// output is never for display. `digit_policy` is `"numeric"` (the letter half only),
/// `"tr39"` (adds `1 ≡ l` and `0 ≡ O`) or `"preserve"`.
#[napi]
pub fn skeleton_key(text: String, digit_policy: String) -> Result<String, NapiError> {
    guard(|| {
        api::skeleton_key(&text, parse_policy(&digit_policy)?)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// Levenshtein edit distance between `a` and `b`, in characters (#894).
#[napi]
pub fn edit_distance(a: String, b: String) -> Result<i64, NapiError> {
    guard_ok(|| i64::try_from(api::edit_distance(&a, &b)).unwrap_or(i64::MAX))
}

/// A candidate and how far `nearestMatch` found it from the value asked about (#894).
#[napi(object)]
pub struct NearestMatch {
    /// The candidate, in the spelling the caller supplied.
    pub value: String,
    /// Its edit distance from the value asked about; `0` means the value *is* this candidate.
    pub distance: i64,
}

/// The candidate closest to `value`, with its distance, or `null` beyond `max_distance`
/// (#894). An exact match is reported with distance 0; ties go to the first candidate at
/// the lowest distance.
#[napi]
pub fn nearest_match(
    value: String,
    candidates: Vec<String>,
    max_distance: i64,
) -> Result<Option<NearestMatch>, NapiError> {
    guard(|| {
        // A negative threshold is rejected, not coerced to "exact match only" (#952 review).
        let max = checked_size("maxDistance", max_distance)?;
        Ok(
            api::nearest_match(&value, candidates.iter().map(String::as_str), max).map(|m| {
                NearestMatch {
                    value: m.value,
                    distance: i64::try_from(m.distance).unwrap_or(i64::MAX),
                }
            }),
        )
    })
}

/// Replace emoji with their plain names; `strip_modifiers` drops skin-tone marks. An
/// emoji CLDR cannot name becomes `[?]`, as in every binding.
#[napi]
pub fn demojize(text: String, strip_modifiers: bool) -> Result<String, NapiError> {
    guard_ok(|| {
        api::Demojize::new()
            .strip_modifiers(strip_modifiers)
            .run(&text)
    })
}

/// Replace every emoji with `replacement`, verbatim (#972). The counterpart to
/// `demojize`: that names an emoji from the CLDR table, which is wider than the emoji
/// set, and this replaces what the UCD calls an emoji and nothing else.
#[napi]
pub fn replace_emoji(text: String, replacement: String) -> Result<String, NapiError> {
    guard_ok(|| api::replace_emoji(&text, &replacement))
}

// ── Normalization ─────────────────────────────────────────────────────────────

/// Apply a normalization form: `"NFC"` | `"NFD"` | `"NFKC"` | `"NFKD"`.
#[napi]
pub fn normalize(text: String, form: String) -> Result<String, NapiError> {
    guard(|| {
        let form: api::NormalizationForm = form.parse().map_err(|e| map_err(&e))?;
        Ok(api::normalize(&text, form))
    })
}

/// Whether `text` is already in normalization `form`.
#[napi]
pub fn is_normalized(text: String, form: String) -> Result<bool, NapiError> {
    guard(|| {
        let form: api::NormalizationForm = form.parse().map_err(|e| map_err(&e))?;
        Ok(api::is_normalized(&text, form))
    })
}

// ── Text cleaning ─────────────────────────────────────────────────────────────

#[napi]
pub fn collapse_whitespace(text: String) -> Result<String, NapiError> {
    guard_ok(|| api::collapse_whitespace(&text))
}

#[napi]
pub fn strip_control_chars(text: String) -> Result<String, NapiError> {
    guard_ok(|| api::strip_control_chars(&text))
}

#[napi]
pub fn strip_zero_width_chars(text: String) -> Result<String, NapiError> {
    guard_ok(|| api::strip_zero_width_chars(&text))
}

#[napi]
pub fn strip_bidi(text: String) -> Result<String, NapiError> {
    guard_ok(|| api::strip_bidi(&text))
}

/// Strip the Unicode Tags block (U+E0000–U+E007F), preserving valid emoji flags (#413).
#[napi]
pub fn strip_tags(text: String) -> Result<String, NapiError> {
    guard_ok(|| api::strip_tags(&text))
}

/// Strip every variation selector (VS1–VS256) (#413).
#[napi]
pub fn strip_variation_selectors(text: String) -> Result<String, NapiError> {
    guard_ok(|| api::strip_variation_selectors(&text))
}

/// Strip every Unicode noncharacter (#413).
#[napi]
pub fn strip_noncharacters(text: String) -> Result<String, NapiError> {
    guard_ok(|| api::strip_noncharacters(&text))
}

/// Strip every Private Use Area code point (#413).
#[napi]
pub fn strip_pua(text: String) -> Result<String, NapiError> {
    guard_ok(|| api::strip_pua(&text))
}

/// Cap combining marks per base at `max_marks`; omitted, the core's default
/// (`api::DEFAULT_ZALGO_MAX_MARKS`, 3), so this binding never restates it (B1).
#[napi]
pub fn strip_zalgo(text: String, max_marks: Option<i64>) -> Result<String, NapiError> {
    guard(|| {
        let max_marks = match max_marks {
            Some(n) => checked_size("maxMarks", n)?,
            None => api::DEFAULT_ZALGO_MAX_MARKS,
        };
        Ok(api::strip_zalgo(&text, max_marks))
    })
}

/// Whether any base carries more than `threshold` marks; omitted, the core's default
/// (`api::DEFAULT_ZALGO_THRESHOLD`, 3).
#[napi]
pub fn is_zalgo(text: String, threshold: Option<i64>) -> Result<bool, NapiError> {
    guard(|| {
        let threshold = match threshold {
            Some(n) => checked_size("threshold", n)?,
            None => api::DEFAULT_ZALGO_THRESHOLD,
        };
        Ok(api::is_zalgo(&text, threshold))
    })
}

// ── Deobfuscation & security presets (fallible) ───────────────────────────────

/// Strip the non-interchange and invisible classes while KEEPING the script (#698).
///
/// The seven universal `strip*` primitives cannot be composed into this, and the
/// difference runs in both directions. `strip_format` is *less* destructive where
/// rendering matters — it preserves the Private Use Area for icon fonts and keeps the
/// VS15/VS16 presentation selectors after a base (`RENDERING_STRIP`), both of which the
/// naive chain deletes — and *more* destructive with whitespace, because it ends in
/// `CollapseWs` and folds TAB/LF to a space where the primitives leave them. The policy
/// itself is a private constant, so a caller on this binding could not express it at all.
///
/// Unlike `canonicalize` it does NOT fold confusables, so non-Latin text keeps its script
/// — the point of the preset.
/// Canonicalize, but fail rather than silently normalize a structural difference away.
#[napi]
pub fn canonicalize_strict(text: String, digit_policy: String) -> Result<String, NapiError> {
    guard(|| {
        api::CanonicalizeStrict::new()
            .digit_policy(parse_policy(&digit_policy)?)
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

#[napi]
pub fn strip_format(text: String) -> Result<String, NapiError> {
    guard_ok(|| api::strip_format(&text).into_owned())
}

#[napi]
pub fn strip_obfuscation(text: String, digit_policy: String) -> Result<String, NapiError> {
    guard(|| {
        api::StripObfuscation::new()
            .digit_policy(parse_policy(&digit_policy)?)
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// Canonicalize text for security-sensitive comparison. Not an output sanitizer —
/// encode at the sink.
///
/// Two steps introduce ASCII, not one (#719): the leading NFKC, and the confusable fold,
/// which reaches characters NFKC leaves alone. `U+2236 RATIO` becomes `:`, `U+2044
/// FRACTION SLASH` becomes `/`, `U+2216 SET MINUS` becomes `\`. A string that carried no
/// delimiter can leave here carrying one. `inspectAnomalies` reports it as `confusable`
/// WHEN the word also carries an ASCII letter, which is the gate that keeps ordinary
/// non-Latin text from firing; a delimiter-only string is not reported.
#[napi]
pub fn canonicalize(text: String, digit_policy: String) -> Result<String, NapiError> {
    guard(|| {
        api::Canonicalize::new()
            .digit_policy(parse_policy(&digit_policy)?)
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// Turn arbitrary text into a safe filename. `platform` is `"universal"` |
/// `"windows"` | `"posix"`.
///
/// A safe **filename**, not a safe URL path segment. `%` is legal in a filename, so one
/// the caller typed is kept — `sanitizeFilename("..%2Fetc")` returns `"%2Fetc"` — and a
/// consumer that percent-decodes the result must validate *after* decoding. What this
/// will not do is manufacture one: every `%` in the output is one the input contained, or
/// part of the separator (#721).
///
/// `separator` must be printable, non-space ASCII with no character illegal on
/// `platform` and no path separator (`/`, `\`); anything else throws
/// `DisarmInvalidArgument`. `""` is allowed, and so is `" "` on its own.
#[napi]
pub fn sanitize_filename(
    text: String,
    separator: String,
    max_length: i64,
    platform: String,
    lang: Option<String>,
    preserve_extension: bool,
) -> Result<String, NapiError> {
    guard(|| {
        let max_length = checked_size("maxLength", max_length)?;
        let platform: api::Platform = platform.parse().map_err(|e| map_err(&e))?;
        let mut builder = api::SanitizeFilename::new()
            .separator(separator)
            .max_length(max_length)
            .platform(platform)
            .preserve_extension(preserve_extension);
        if let Some(lang) = lang {
            builder = builder.lang(lang);
        }
        builder.try_run(&text).map_err(|e| map_err(&e))
    })
}

// ── Key-derivation presets (fallible, #404) ───────────────────────────────────

/// Case/accent/script-insensitive search lookup key. `lang` selects the
/// transliteration table (omit for none).
#[napi]
pub fn search_key(
    text: String,
    lang: Option<String>,
    digit_policy: String,
) -> Result<String, NapiError> {
    guard(|| {
        let mut key = api::SearchKey::new().digit_policy(parse_policy(&digit_policy)?);
        if let Some(lang) = lang {
            key = key.lang(lang);
        }
        key.try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// Collation sort key (like `searchKey` but preserves base accented characters
/// for correct ordering). `lang` selects the transliteration table.
#[napi]
pub fn sort_key(
    text: String,
    lang: Option<String>,
    digit_policy: String,
) -> Result<String, NapiError> {
    guard(|| {
        let mut key = api::SortKey::new().digit_policy(parse_policy(&digit_policy)?);
        if let Some(lang) = lang {
            key = key.lang(lang);
        }
        key.try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// Library catalog deduplication key (like `searchKey` plus confusable folding).
/// `lang` selects the transliteration table; `strict_iso9` picks the ISO 9:1995
/// Cyrillic scheme.
#[napi]
pub fn catalog_key(
    text: String,
    lang: Option<String>,
    strict_iso9: bool,
    digit_policy: String,
) -> Result<String, NapiError> {
    guard(|| {
        let scheme = if strict_iso9 {
            api::Scheme::StrictIso9
        } else {
            api::Scheme::Default
        };
        let mut key = api::CatalogKey::new()
            .scheme(scheme)
            .digit_policy(parse_policy(&digit_policy)?);
        if let Some(lang) = lang {
            key = key.lang(lang);
        }
        key.try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// ML/NLP normalization: resolve deletions → NFKC → emoji→text → transliterate →
/// strip accents → emoji→text → [case fold] → strip control → strip zero-width →
/// collapse whitespace → NFC.
///
/// `fold_case` defaults to `true`. Pass `false` in front of a CASED model: the fold is
/// destructive, cannot be undone downstream, and an uncased evaluation harness cannot
/// measure what it cost. It restores case, not diacritics — `strip_accents` still runs.
#[napi]
pub fn ml_normalize(
    text: String,
    lang: Option<String>,
    emoji_style: String,
    fold_case: bool,
) -> Result<String, NapiError> {
    guard(|| {
        let emoji_style: api::EmojiStyle = emoji_style.parse().map_err(|e| map_err(&e))?;
        let mut builder = api::MlNormalize::new()
            .emoji_style(emoji_style)
            .fold_case(fold_case);
        if let Some(lang) = lang {
            builder = builder.lang(lang);
        }
        builder
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

// ── Grapheme clusters ─────────────────────────────────────────────────────────

/// The `ambiguousWide` flag this binding takes, as the core's width mode.
fn ambiguous_width(ambiguous_wide: bool) -> api::AmbiguousWidth {
    if ambiguous_wide {
        api::AmbiguousWidth::Wide
    } else {
        api::AmbiguousWidth::Narrow
    }
}

#[napi]
pub fn grapheme_len(text: String) -> Result<i64, NapiError> {
    guard_ok(|| api::grapheme_len(&text) as i64)
}

#[napi]
pub fn grapheme_split(text: String) -> Result<Vec<String>, NapiError> {
    guard_ok(|| api::grapheme_split(&text))
}

#[napi]
pub fn grapheme_truncate(text: String, max_graphemes: i64) -> Result<String, NapiError> {
    guard(|| {
        let max_graphemes = checked_size("maxGraphemes", max_graphemes)?;
        Ok(api::grapheme_truncate(&text, max_graphemes))
    })
}

#[napi]
pub fn grapheme_width(cluster: String, ambiguous_wide: bool) -> Result<i64, NapiError> {
    guard_ok(|| {
        api::GraphemeWidth::new()
            .ambiguous_width(ambiguous_width(ambiguous_wide))
            .run(&cluster) as i64
    })
}

#[napi]
pub fn terminal_width(text: String, ambiguous_wide: bool) -> Result<i64, NapiError> {
    guard_ok(|| {
        api::TerminalWidth::new()
            .ambiguous_width(ambiguous_width(ambiguous_wide))
            .run(&text) as i64
    })
}

// ── Hostname / script analysis ────────────────────────────────────────────────

/// Whether the hostname looks like a mixed-script / confusable / bidi-reorder
/// IDN spoof. Flags a single mixed-script label, a Latin confusable, or a
/// bidi-direction conflict (`hasBidiConflict`, the "BiDi Swap" precondition,
/// #412). A `false` asserts nothing was *found*, not that the host is safe.
#[napi]
pub fn is_suspicious_hostname(host: String) -> Result<bool, NapiError> {
    guard_ok(|| api::is_suspicious_hostname(&host))
}

/// Findings from a hostname homoglyph analysis (#549). Factual signals only — a
/// `suspicious == false` result is not a safety guarantee.
#[napi(object)]
pub struct HostnameAnalysis {
    /// Overall verdict — a **maximally conservative screen** (any non-Latin
    /// confusable trips it), not a precise verdict.
    pub suspicious: bool,
    /// Scripts across all labels, first-appearance order (Common/Inherited excluded).
    pub scripts: Vec<String>,
    /// Whether any single label mixes more than one script.
    pub mixed_script: bool,
    /// Whether any label contains a character confusable with a Latin one.
    pub has_confusables: bool,
    /// Whether the decoded hostname mixes strong LTR and RTL characters (the
    /// "BiDi Swap" precondition). Folded into `suspicious`.
    pub bidi_conflict: bool,
    /// Whether the decoded hostname contains a UAX #9 bidi control character —
    /// override, embedding, isolate or directional mark (#603). Disjoint from
    /// `bidiConflict`, which reads strong-direction letters only. Folded into
    /// `suspicious`; the characters are stripped from `canonical`.
    pub bidi_control: bool,
    /// Whether the decoded hostname contains a zero-width or invisible-format
    /// character — `U+200B`-`U+200D`, `U+2060`-`U+2064`, `U+FEFF`, `U+180E` (#605).
    /// Disjoint from `bidiControl`: these carry no direction at all. Folded into
    /// `suspicious`; the characters are stripped before any other field is computed,
    /// so they never reach `scripts`, `mixedScript` or `canonical`.
    pub has_invisible: bool,
    /// Whether any label carried a Unicode compatibility form before normalization
    /// (#709) — fullwidth (`ｇoogle`), ligature (`ﬁle`), Roman numeral (`Ⅰ`BM),
    /// mathematical alphanumeric (`𝗀𝗈𝗈𝗀𝗅𝖾`). The predicate is RFC 5892 §2.1's, applied
    /// per code point: `toNFKC(c) != c` is DISALLOWED in an IDN label, so IDNA2008
    /// disallows the whole set and this folds into `suspicious`. The threat is a
    /// blocklist bypass, not a lookalike: `ｅvil.com` screens clean and resolves to
    /// `evil.com`. The one field read from the RAW input — the normalization every
    /// other field needs is what erases this evidence.
    pub compat_fold: bool,
    /// Whether the labels span more than one script. Broader/noisier than
    /// `bidiConflict`; NOT folded into `suspicious`.
    pub cross_label_script: bool,
    /// Per-label resolved scripts, left to right.
    pub label_scripts: Vec<Vec<String>>,
    /// Whether any label is a whole-script confusable (single-script, non-Latin,
    /// skeletoning to all-Latin, e.g. `аррӏе`→`apple`). A graded **signal, not a
    /// verdict** — NOT folded into `suspicious` (fires on `ру`→`py`, `оса`→`oca`).
    pub whole_script_confusable: bool,
    /// Per-label whole-script-confusable flags, parallel to `labelScripts`.
    pub label_whole_script_confusable: Vec<bool>,
    /// The Latin-normalized (canonical) form of the hostname.
    pub canonical: String,
}

/// Analyze a hostname for Unicode homoglyph spoofing, returning the full
/// [`HostnameAnalysis`] (verdict + granular signals). `isSuspiciousHostname` is
/// the boolean shorthand for `.suspicious`.
#[napi]
pub fn analyze_hostname(host: String, contractions: bool) -> Result<HostnameAnalysis, NapiError> {
    guard_ok(|| {
        let a = api::AnalyzeHostname::new()
            .contractions(contractions)
            .run(&host);
        HostnameAnalysis {
            suspicious: a.suspicious,
            scripts: a.scripts,
            mixed_script: a.mixed_script,
            has_confusables: a.has_confusables,
            bidi_conflict: a.bidi_conflict,
            bidi_control: a.bidi_control,
            has_invisible: a.has_invisible,
            compat_fold: a.compat_fold,
            cross_label_script: a.cross_label_script,
            label_scripts: a.label_scripts,
            whole_script_confusable: a.whole_script_confusable,
            label_whole_script_confusable: a.label_whole_script_confusable,
            canonical: a.canonical,
        }
    })
}

/// The Unicode scripts present, in first-appearance order (Common/Inherited
/// excluded), as stable UCD identifiers.
#[napi]
pub fn detect_scripts(text: String) -> Result<Vec<String>, NapiError> {
    guard_ok(|| {
        api::detect_scripts(&text)
            .into_iter()
            .map(str::to_owned)
            .collect()
    })
}

/// Whether `text` mixes characters from more than one script.
#[napi]
pub fn is_mixed_script(text: String) -> Result<bool, NapiError> {
    guard_ok(|| api::is_mixed_script(&text))
}

/// Whether `text` mixes strong left-to-right and strong right-to-left characters
/// — the precondition for Bidi display-reordering ("BiDi Swap"). Fires on the
/// real letters (no `U+202x` override); a `false` result is not a safety
/// guarantee.
#[napi]
pub fn has_bidi_conflict(text: String) -> Result<bool, NapiError> {
    guard_ok(|| api::has_bidi_conflict(&text))
}

/// All twelve UAX #9 explicit formatting characters, uncontexted (#778).
/// The counterpart to `has_bidi_conflict`, which reads strong-direction letters and is
/// blind to these; the two are disjoint. The anomaly detector's `bidi` kind reports nine
/// of the twelve, holding back LRM, RLM and ALM because a lone directional mark is
/// ordinary in right-to-left text.
#[napi]
pub fn has_bidi_control(text: String) -> Result<bool, NapiError> {
    guard_ok(|| api::has_bidi_control(&text))
}

/// How `lang: "auto"` detection resolves `text`.
#[napi(object)]
pub struct AutoLangInspection {
    /// The primary non-Latin script detected, if any (e.g. `"Cyrillic"`).
    pub script: Option<String>,
    /// The language auto-detection chose, if any (e.g. `"ru"`).
    pub chosen_lang: Option<String>,
    /// Why that choice was made.
    pub reason: String,
    /// The discriminator characters that drove the choice, if any.
    pub discriminators_hit: Vec<String>,
}

/// Explain how auto-language detection resolves `text`.
#[napi]
pub fn inspect_auto_lang(text: String) -> Result<AutoLangInspection, NapiError> {
    guard_ok(|| {
        let r = api::inspect_auto_lang(&text);
        AutoLangInspection {
            script: r.script,
            chosen_lang: r.chosen_lang,
            reason: r.reason,
            discriminators_hit: r.discriminators_hit,
        }
    })
}

// ── Metadata introspection (#404) ─────────────────────────────────────────────

/// Static facts about a language profile (the `lang` codes accepted across the API).
#[napi(object)]
pub struct LangMeta {
    /// The language's English name (e.g. `"German"`).
    pub name: String,
    /// The primary script it is written in (e.g. `"Latin"`).
    pub script: String,
    /// The region/locale it is associated with.
    pub region: String,
    /// Context-aware transliteration support: `"none"`, `"partial"`, or `"full"`.
    pub context: String,
}

/// Per-script confusable coverage — the fair denominator (#963).
#[napi(object)]
pub struct ConfusableCoverage {
    /// The script the figures are about, in disarm's spelling.
    pub script: String,
    /// TR39 sources whose prototype is in this script.
    pub sources: u32,
    /// How many of those `sources` a bundled fold table reaches.
    pub folded: u32,
}

/// Static facts about a Unicode script known to the transliteration tables.
#[napi(object)]
pub struct ScriptMeta {
    /// The script's name (e.g. `"Coptic"`).
    pub name: String,
    /// The default language code for the script, if any (e.g. `"cop"`).
    pub default_lang: Option<String>,
    /// A short example string in the script.
    pub example: String,
    /// Whether transliteration of this script is context-aware.
    pub context_aware: bool,
}

/// Look up static facts about a language `code`. An unknown code raises a
/// `DisarmInvalidArgument`-tagged error.
#[napi]
pub fn lang_info(code: String) -> Result<LangMeta, NapiError> {
    guard(|| {
        let m = api::lang_info(&code).map_err(|e| map_err(&e))?;
        Ok(LangMeta {
            name: m.name.to_string(),
            script: m.script.to_string(),
            region: m.region.to_string(),
            context: m.context.to_string(),
        })
    })
}

/// TR39 sources whose prototype is in `script`, and how many the bundled tables fold
/// (#963). The denominator `unmappedConfusables` does not have: it measures one table
/// against the whole source population, so a script disarm ships no table for reports a
/// number determined by that absence. An unknown name raises a
/// `DisarmInvalidArgument`-tagged error.
#[napi]
pub fn confusable_coverage(script: String) -> Result<ConfusableCoverage, NapiError> {
    guard(|| {
        let row = api::confusable_coverage(&script).map_err(|e| map_err(&e))?;
        Ok(ConfusableCoverage {
            script: row.script.to_string(),
            sources: row.sources,
            folded: row.folded,
        })
    })
}

/// Look up static facts about a script by `name`. An unknown name raises a
/// `DisarmInvalidArgument`-tagged error.
#[napi]
pub fn script_info(name: String) -> Result<ScriptMeta, NapiError> {
    guard(|| {
        let m = api::script_info(&name).map_err(|e| map_err(&e))?;
        Ok(ScriptMeta {
            name: m.name.to_string(),
            default_lang: m.default_lang.map(str::to_owned),
            example: m.example.to_string(),
            context_aware: m.context_aware,
        })
    })
}

/// The Unicode `confusables.txt` release the bundled confusable tables were folded
/// from (#560). Deliberately not called a "Unicode version": disarm's other tables
/// track different releases (see docs/provenance.md), so this answers one question —
/// how current is the confusables fold?
/// The UCD release disarm's normalizer implements (#645). Not a library-wide Unicode
/// version — the bundled tables track different releases; this is the one integrators ask
/// about, because it decides whether disarm's normalization agrees with the host
/// platform's.
#[napi]
pub fn unicode_version() -> Result<String, NapiError> {
    guard_ok(|| api::UNICODE_VERSION.to_owned())
}

/// Whether a key stored under an earlier release still compares equal (#645). A
/// monotonic counter, not a version: two artifacts reporting the same value produce the
/// same key for the same input. Meaningless in isolation, by design.
#[napi]
pub fn key_schema_version() -> Result<u32, NapiError> {
    guard_ok(|| api::KEY_SCHEMA_VERSION)
}

#[napi]
pub fn confusables_version() -> Result<String, NapiError> {
    guard_ok(|| api::CONFUSABLES_VERSION.to_owned())
}

/// Every Unicode script name known to the transliteration tables.
#[napi]
pub fn list_scripts() -> Result<Vec<String>, NapiError> {
    guard_ok(|| api::list_scripts().into_iter().map(str::to_owned).collect())
}

/// Every language code that has a context-aware transliteration profile.
#[napi]
pub fn list_context_langs() -> Result<Vec<String>, NapiError> {
    guard_ok(|| {
        api::list_context_langs()
            .into_iter()
            .map(str::to_owned)
            .collect()
    })
}

// ── Anomaly detection (#389) ──────────────────────────────────────────────────

/// One reason a token is anomalous (a single finding).
#[napi(object)]
pub struct Finding {
    /// Which branch fired: `"invisible"` | `"bidi"` | `"zalgo"` | `"mixed_script"` | `"bidi_mixed"` | `"leet"` | `"segmentation"`.
    pub kind: String,
    /// The offending whitespace token, as it appeared.
    pub token: String,
    /// Byte offset of the token start in the input.
    pub start: i64,
    /// Byte offset of the token end in the input.
    pub end: i64,
    /// Evidence: the codepoint, the scripts, or the decoded word.
    pub detail: String,
    /// A plain-language sentence describing the finding.
    pub reason: String,
}

/// Structured anomaly report.
#[napi(object)]
pub struct AnomalyReport {
    /// Whether any token tripped (the same value `hasAnomalies` returns).
    pub anomalous: bool,
    /// The anomaly kinds that fired, in first-appearance order.
    pub kinds: Vec<String>,
    /// Every finding, with span and detail.
    pub findings: Vec<Finding>,
    /// The first finding's reason, if any.
    pub reason: Option<String>,
}

/// A reusable, opaque lexicon handle (HAI-SDLC 6.1).
///
/// `hasAnomalies` / `inspectAnomalies` rebuild a `HashSet<String>` from the
/// caller's word array on every call. A caller hitting these in a loop with a
/// large lexicon pays that rebuild each time. `Lexicon` builds the internal set
/// once in its constructor and is then reused across calls.
#[napi]
pub struct Lexicon {
    inner: HashSet<String>,
}

#[napi]
impl Lexicon {
    /// Build a reusable lexicon from a word list, folding it into the internal
    /// set once.
    #[napi(constructor)]
    pub fn new(words: Vec<String>) -> Result<Self, NapiError> {
        guard_ok(|| Self {
            inner: to_lexicon(words),
        })
    }
}

/// `hasAnomalies(text, lexicon)` — `lexicon` is either an array of common words
/// or a prebuilt `Lexicon` handle (no per-call rebuild).
#[napi]
pub fn has_anomalies(
    text: String,
    lexicon: Either<Vec<String>, ClassInstance<Lexicon>>,
) -> Result<bool, NapiError> {
    guard_ok(|| match lexicon {
        Either::A(words) => api::has_anomalies(&text, &to_lexicon(words)),
        Either::B(lex) => api::has_anomalies(&text, &lex.inner),
    })
}

/// `anomalySeverity(kind)` — the level a finding of this kind carries, `"error"` or
/// `"warning"` (#946). `kind` is the name a report holds.
#[napi]
pub fn anomaly_severity(kind: String) -> Result<String, NapiError> {
    guard(|| {
        let kind: api::AnomalyKind = kind.parse().map_err(|e| map_err(&e))?;
        Ok(kind.severity().as_str().to_owned())
    })
}

/// `inspectAnomalies(text, lexicon)` — full analysis with per-token findings.
/// `lexicon` is either an array of common words or a prebuilt `Lexicon` handle.
#[napi]
pub fn inspect_anomalies(
    text: String,
    lexicon: Either<Vec<String>, ClassInstance<Lexicon>>,
) -> Result<AnomalyReport, NapiError> {
    guard_ok(|| {
        let r = match lexicon {
            Either::A(words) => api::inspect_anomalies(&text, &to_lexicon(words)),
            Either::B(lex) => api::inspect_anomalies(&text, &lex.inner),
        };
        AnomalyReport {
            anomalous: r.anomalous,
            kinds: r.kinds.iter().map(|k| k.as_str().to_string()).collect(),
            findings: r
                .findings
                .into_iter()
                .map(|f| {
                    let reason = f.reason();
                    Finding {
                        kind: f.kind.as_str().to_string(),
                        token: f.token,
                        start: f.start as i64,
                        end: f.end as i64,
                        detail: f.detail,
                        reason,
                    }
                })
                .collect(),
            reason: r.reason,
        }
    })
}

// ── Pipeline (reusable policy-profile handle, #404) ───────────────────────────

/// A reusable, opaque named-policy-profile pipeline handle (#404).
///
/// `getPipeline` validates and compiles a profile's steps once; the resulting
/// handle is then applied to any number of inputs via `process`. Like the
/// `Lexicon` handle, the build cost is paid a single time and reused across
/// calls, rather than re-resolved per call.
#[napi]
pub struct Pipeline {
    inner: api::Pipeline,
}

#[napi]
impl Pipeline {
    /// Run the named pipeline over `text`, returning the cleaned string.
    #[napi]
    pub fn process(&self, text: String) -> Result<String, NapiError> {
        guard(|| self.inner.process(&text).map_err(|e| map_err(&e)))
    }

    /// What the named profile this was built from is for, in one sentence (#860).
    /// `null` for a pipeline not built from a profile.
    #[napi(getter)]
    pub fn purpose(&self) -> Result<Option<String>, NapiError> {
        guard_ok(|| self.inner.purpose().map(str::to_owned))
    }

    /// A copy of this pipeline whose confusable passes fold under `digitPolicy` (#646).
    /// Throws when the profile has no confusables step and the policy is not the default:
    /// a setting that would never run is refused rather than kept.
    #[napi]
    pub fn with_digit_policy(&self, digit_policy: String) -> Result<Pipeline, NapiError> {
        guard(|| {
            Ok(Pipeline {
                inner: self
                    .inner
                    .clone()
                    .with_digit_policy(parse_policy(&digit_policy)?)
                    .map_err(|e| map_err(&e))?,
            })
        })
    }
}

/// `getPipeline(profile)` — build a reusable `Pipeline` handle for a named
/// policy profile. An unknown profile raises a `DisarmInvalidArgument`-tagged
/// error naming the available profiles.
#[napi]
pub fn get_pipeline(profile: String) -> Result<Pipeline, NapiError> {
    guard(|| {
        Ok(Pipeline {
            inner: api::get_pipeline(&profile).map_err(|e| map_err(&e))?,
        })
    })
}
