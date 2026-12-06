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

use std::borrow::Cow;
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

use crate::tables;
use crate::unicode_ranges as ur;
use crate::ErrorMode;

// Resource limits are centralized in `crate::limits` (#256).
use crate::limits::{MAX_CAPACITY_HINT, MAX_REPLACEMENT_OUTPUT_BYTES};

/// Apply the global replacement pre-pass under the output-size bound: an
/// amplification overflow is `ErrorRepr::ReplacementOutputTooLarge`, and a poisoned
/// replacement registry `ErrorRepr::RegistryPoisoned`.
///
/// Single source for the cap shared by every transliterate entrypoint (#251). On the
/// PyO3 paths the call-site `?` converts the `ErrorRepr` to a `PyErr` (#181).
#[inline]
pub(crate) fn apply_replacements_bounded(text: &str) -> Result<Cow<'_, str>, crate::ErrorRepr> {
    tables::apply_registered_replacements(text, MAX_REPLACEMENT_OUTPUT_BYTES)
}

/// Transliterate the way every public `transliterate` does: the registered replacement
/// pre-pass (bounded), then the engine. `on_unknown` is the engine's error mode, or
/// `None` for `errors="strict"`, which fails on the first untranslatable character.
///
/// `lang` must already be validated ([`validate_lang`]); the caller does it once, so a
/// batch does not repeat it per item. This is the one body `api::Transliterate::try_run`
/// and the Python binding share (`formal/bindings`, E1): the pre-pass used to be applied
/// by the PyO3 glue alone, so `api::register_replacements` was documented as "applied
/// before the tables" and no Rust API function applied it.
///
/// Returns `Cow::Borrowed` only when neither the pre-pass nor the engine changed a byte,
/// so a borrowed result is the input itself.
pub(crate) fn transliterate_after_replacements<'a>(
    text: &'a str,
    lang: Option<&str>,
    on_unknown: Option<ErrorMode>,
    replace_with: &str,
    strict_iso9: bool,
    gost7034: bool,
    tones: bool,
) -> Result<Cow<'a, str>, crate::ErrorRepr> {
    // The engine borrows from whatever it is given, so the replaced text's two shapes
    // are run separately: a borrowed pre-pass keeps the input's lifetime, an owned one
    // has to hand back an owned result.
    fn run<'t>(
        t: &'t str,
        lang: Option<&str>,
        on_unknown: Option<ErrorMode>,
        replace_with: &str,
        strict_iso9: bool,
        gost7034: bool,
        tones: bool,
    ) -> Result<Cow<'t, str>, crate::ErrorRepr> {
        Ok(match on_unknown {
            None => Cow::Owned(transliterate_strict(t, lang, strict_iso9, gost7034, tones)?),
            Some(mode) => {
                transliterate_impl(t, lang, mode, replace_with, strict_iso9, gost7034, tones)
            }
        })
    }
    match apply_replacements_bounded(text)? {
        Cow::Borrowed(t) => run(
            t,
            lang,
            on_unknown,
            replace_with,
            strict_iso9,
            gost7034,
            tones,
        ),
        // When the engine changes nothing it borrows the replaced text, which is already
        // owned here: hand that back rather than copying it (#1046 review).
        Cow::Owned(t) => {
            match run(
                &t,
                lang,
                on_unknown,
                replace_with,
                strict_iso9,
                gost7034,
                tones,
            )? {
                Cow::Owned(out) => Ok(Cow::Owned(out)),
                Cow::Borrowed(_) => Ok(Cow::Owned(t)),
            }
        }
    }
}

/// [`find_untranslatable_impl`] after the registered replacement pre-pass, as
/// [`transliterate_after_replacements`] runs it; offsets are relative to the
/// post-replacement text. `lang` must already be validated.
pub(crate) fn find_untranslatable_after_replacements(
    text: &str,
    lang: Option<&str>,
    strict_iso9: bool,
    gost7034: bool,
    tones: bool,
) -> Result<Vec<(char, usize)>, crate::ErrorRepr> {
    let text = apply_replacements_bounded(text)?;
    Ok(find_untranslatable_impl(
        &text,
        lang,
        strict_iso9,
        gost7034,
        tones,
    ))
}

/// Validate a `lang` argument eagerly (#68).
///
/// An unknown code (typo like `"RU"` or `"russian"`) would otherwise silently
/// fall back to the default tables and produce quietly-wrong output — unlike
/// `errors=`/`form=`, which reject bad values. Returns an error listing the
/// valid codes. The special `"auto"` detection mode, the BCP-47 aliases
/// (`nb`/`nn`/`da`), and any `register_lang()` additions are also accepted.
///
/// Every `lang` makes the engine read the registered tables, which may override a
/// built-in code, so a poisoned registered-language lock fails here for every code.
pub(crate) fn validate_lang(lang: Option<&str>) -> Result<(), crate::ErrorRepr> {
    if let Some(l) = lang {
        tables::check_registered_langs()?;
        if l != "auto" && !tables::is_valid_lang(l) {
            // `list_langs()` already includes any `register_lang()` codes, so
            // we only need to call out the extras it omits: the "auto" mode and
            // the BCP-47 aliases accepted by `is_valid_lang`.
            let valid = tables::list_langs();
            // "did you mean …?" hint against the valid codes + accepted aliases (#186).
            let suggestion = crate::utils::closest_match(
                l,
                valid
                    .iter()
                    .map(String::as_str)
                    .chain(["auto", "nb", "nn", "da"]),
            )
            .map(|s| format!(" (did you mean '{s}'?)"))
            .unwrap_or_default();
            return Err(crate::ErrorRepr::UnknownLang {
                got: l.to_owned(),
                suggestion,
                valid: valid.join(", "),
            });
        }
    }
    Ok(())
}

/// Script class for tracking inter-script word spacing.
///
/// Used to determine whether a space separator should be inserted between
/// adjacent transliterated characters (e.g. between consecutive CJK ideographs,
/// but not between consecutive kana).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScriptClass {
    /// Start-of-string or no character yet.
    None,
    /// CJK Unified Ideograph (Han character).
    Ideograph,
    /// Hangul syllable or jamo.
    Hangul,
    /// Hiragana or Katakana.
    Kana,
    /// ASCII / Latin character.
    Latin,
    /// Indic Brahmic scripts (Devanagari, Bengali, Tamil, etc.).
    Indic,
    /// Any other script (Cyrillic, Arabic, etc.).
    Other,
}

/// `errors="strict"` (#184): raise [`crate::ErrorRepr::Untranslatable`] on the first
/// character with no transliteration; otherwise return the transliteration
/// (which is identical under any error mode when nothing is unmapped). `text` is
/// already post-replacement, so reported offsets are relative to that.
pub(crate) fn transliterate_strict(
    text: &str,
    lang: Option<&str>,
    strict_iso9: bool,
    gost7034: bool,
    tones: bool,
) -> Result<String, crate::ErrorRepr> {
    // #240: single pass with early exit. The former implementation ran the
    // engine twice — once via `find_untranslatable_impl` (which materialised the
    // *complete* Vec of every unmapped char just to read the first) and again to
    // transliterate — so O(u) space and 2× time. Here one pass builds the result
    // while collecting the FIRST untranslatable character and stopping there
    // (`stop_on_first`): on success `result` IS the transliteration (no second
    // pass); on the first offender the partial result is abandoned and reported.
    let mut first: Vec<(char, usize)> = Vec::new();
    let result = transliterate_impl_inner(
        text,
        lang,
        ErrorMode::Ignore,
        "",
        strict_iso9,
        gost7034,
        tones,
        Some(&mut first),
        true, // stop at the first untranslatable character
    );
    if let Some((ch, byte_offset)) = first.into_iter().next() {
        return Err(crate::ErrorRepr::Untranslatable { ch, byte_offset });
    }
    Ok(result.into_owned())
}

/// Validate the *combination* of `transliterate()` keyword arguments (#231).
///
/// The semantic conflict matrix lives in the core (the single source of truth)
/// rather than only in the `python/disarm/_api.py` wrapper, so a second
/// binding enforces the identical contract by calling this one function.
///
/// `target` selects *reverse* transliteration; `context` and `tones` are
/// *forward-only*. The individual `errors` enum value and the `strict_iso9`/
/// `gost7034` exclusivity are validated by the per-operation entrypoints; this
/// function only rejects contradictory *combinations* of otherwise-valid kwargs.
///
/// The default sentinels for `errors` (`"replace"`) and `replace_with`
/// (`"[?]"`) are the documented public-API defaults — a value other than the
/// default means the caller set a forward-only parameter explicitly.
///
/// Returns the core [`crate::ErrorRepr`] so it is unit-testable without a
/// Python interpreter; the PyO3 shim
/// `crate::py::transliterate::_validate_transliterate_args` wraps it.
// Only that shim calls it; compiled for it and for the unit tests.
#[cfg(any(feature = "extension-module", test))]
#[allow(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    reason = "the transliteration options pass through the hot path as separate parameters"
)]
pub(crate) fn validate_transliterate_args(
    lang: Option<&str>,
    target: Option<&str>,
    errors: &str,
    replace_with: &str,
    strict_iso9: bool,
    gost7034: bool,
    tones: bool,
    context: bool,
) -> Result<(), crate::ErrorRepr> {
    if target.is_some() && lang.is_some() {
        return Err(crate::ErrorRepr::LangTargetExclusive);
    }
    if context && target.is_some() {
        return Err(crate::ErrorRepr::ContextTargetExclusive);
    }
    if context && tones {
        return Err(crate::ErrorRepr::TonesWithContext);
    }
    if context && errors == "strict" {
        return Err(crate::ErrorRepr::StrictWithContext);
    }
    if target.is_some() {
        // Collect any forward-only parameter set to a non-default value. Sorted
        // so the rendered list is deterministic (matches the former Python order).
        let mut forward_only: Vec<&str> = Vec::new();
        if errors != "replace" {
            forward_only.push("errors");
        }
        if replace_with != "[?]" {
            forward_only.push("replace_with");
        }
        if strict_iso9 {
            forward_only.push("strict_iso9");
        }
        if gost7034 {
            forward_only.push("gost7034");
        }
        if tones {
            forward_only.push("tones");
        }
        if !forward_only.is_empty() {
            forward_only.sort_unstable();
            return Err(crate::ErrorRepr::ForwardOnlyWithTarget {
                names: forward_only.join(", "),
            });
        }
    }
    Ok(())
}

#[cfg(feature = "extension-module")]
type ContextDictRef = &'static crate::context::ContextDict;

/// Context-aware transliteration using dictionary-based vowel restoration.
///
/// Returns an error if no context dictionary is loaded for the language.
/// Individual words that are absent from a loaded dictionary fall back to
/// context-free transliteration.
///
/// Pure Layer-1 core (#38): returns the native [`crate::ErrorRepr`]; the PyO3
/// shim `crate::py::transliterate::_transliterate_context` converts via `?`.
// Only that shim calls it, and the Rust API has no context transliteration, so
// the pure build leaves it out.
#[cfg(feature = "extension-module")]
pub(crate) fn transliterate_context(
    text: &str,
    lang: Option<&str>,
    errors: &str,
    replace_with: &str,
    strict_iso9: bool,
    gost7034: bool,
) -> Result<String, crate::ErrorRepr> {
    // #130: Defence-in-depth — the PyO3 boundary check in each entry-point guards
    // direct Rust callers; Python callers are covered by the same check.
    if strict_iso9 && gost7034 {
        return Err(crate::ErrorRepr::MutuallyExclusiveBare);
    }
    validate_lang(lang)?;
    let error_mode = ErrorMode::parse(errors)?;
    // Global pre-transliteration replacements (no-op unless registered), applied
    // before context tokenisation so forward transliteration behaves the same
    // with and without context=True. Output of the pre-pass is bounded
    // (amplification guard); raw input size is not capped (#80).
    let text = apply_replacements_bounded(text)?;
    let text = text.as_ref();

    // #1149: the dictionary below, the skeletons and the error's language name all
    // read `lang`, so "auto" has to become a language before any of them.
    let detected;
    let lang = if lang == Some("auto") {
        detected = crate::scripts::resolve_auto_lang(text);
        detected.as_deref()
    } else {
        lang
    };

    // #107: Try to get the appropriate context dictionary, distinguishing
    // "corrupt" (file present but malformed) from "absent" (not found).
    // Persian: the curated vocabulary first, then Arabic for what it lacks, since about
    // 40% of Persian vocabulary is Arabic-origin (#1148).
    let dict_result: Result<(Option<ContextDictRef>, Option<ContextDictRef>), &'static str> =
        match lang {
            Some("he") => crate::context::get_hebrew_dict().map(|d| (d, None)),
            Some("fa") => crate::context::get_persian_dict().and_then(|persian| {
                let arabic = crate::context::get_arabic_dict()?;
                Ok(match persian {
                    Some(persian) => (Some(persian), arabic),
                    None => (arabic, None),
                })
            }),
            _ => crate::context::get_arabic_dict().map(|d| (d, None)),
        };

    let lang_name = match lang {
        Some("he") => "Hebrew",
        Some("fa") => "Arabic/Persian",
        _ => "Arabic",
    };

    match dict_result {
        Ok((Some(d), fallback)) => {
            // Use context-aware transliteration
            let result =
                crate::context::transliterate_context(text, lang, d, fallback, |word, lang| {
                    transliterate_impl(
                        word,
                        lang,
                        error_mode,
                        replace_with,
                        strict_iso9,
                        gost7034,
                        false,
                    )
                    .into_owned()
                });
            Ok(result)
        }
        Ok((None, _)) => {
            // Dictionary not loaded — point the user at a remedy that actually works
            // (#60). Context dictionaries are not shipped in the wheel; build them
            // and expose them via DISARM_DICT_DIR.
            Err(crate::ErrorRepr::ContextDictNotFound {
                lang: lang_name.to_owned(),
            })
        }
        Err(corrupt_msg) => {
            // #107: file was found but is corrupt — different remediation from "not found".
            Err(crate::ErrorRepr::ContextDictCorrupt {
                lang: lang_name.to_owned(),
                reason: corrupt_msg.to_owned(),
            })
        }
    }
}

/// Internal transliteration implementation.
///
/// Returns `Cow::Borrowed` when the input is pure ASCII (zero allocation),
/// `Cow::Owned` otherwise.
pub(crate) fn transliterate_impl<'a>(
    text: &'a str,
    lang: Option<&str>,
    error_mode: ErrorMode,
    replace_with: &str,
    strict_iso9: bool,
    gost7034: bool,
    tones: bool,
) -> Cow<'a, str> {
    // #208: this thin wrapper is a clean boundary — the per-codepoint loop lives
    // in `_inner`, so a single completion record here never logs in the hot path.
    // Gate the timer on the DEBUG level being live (one relaxed atomic load), so
    // `Instant::now()` is not even called when the feature is on but DEBUG is
    // filtered off; nothing is computed at all when the `log` feature is off.
    #[cfg(feature = "log")]
    let start = log::log_enabled!(target: crate::obs::TARGET, log::Level::Debug)
        .then(std::time::Instant::now);
    let out = transliterate_impl_inner(
        text,
        lang,
        error_mode,
        replace_with,
        strict_iso9,
        gost7034,
        tones,
        None,
        false, // not strict — translate the whole input
    );
    // Metadata only — lengths/flags/duration, never the input or output text.
    #[cfg(feature = "log")]
    if let Some(start) = start {
        // H2: `lang` is the one logged field that is fully caller-
        // controlled, so route it through our own log-injection primitive
        // (belt-and-suspenders over `{:?}`'s escaping — consistent with #358).
        // O5: `in_bytes` is a sufficient size signal; the extra `chars().count()`
        // walk is dropped.
        let lang_log =
            lang.map(|l| crate::log_injection::strip_log_injection_str(l, "\u{FFFD}", true));
        tl_debug!(
            "transliterate: in_bytes={} out_bytes={} lang={lang_log:?} mode={error_mode:?} \
             iso9={strict_iso9} gost={gost7034} tones={tones} borrowed={} dur_us={}",
            text.len(),
            out.len(),
            matches!(out, Cow::Borrowed(_)),
            start.elapsed().as_micros(),
        );
    }
    out
}

/// [`transliterate_impl`] under the default scheme, appended to `out` rather than returned.
///
/// For a caller that romanizes many short runs into one buffer, as `sort_key` does: a run
/// costs no buffer of its own unless it holds a character that has to be composed first.
/// It appends exactly what `transliterate_impl` returns, and writes no debug log record.
pub(crate) fn transliterate_append(
    text: &str,
    lang: Option<&str>,
    error_mode: ErrorMode,
    replace_with: &str,
    out: &mut String,
) {
    if text.is_ascii() {
        out.push_str(text);
        return;
    }
    let start = out.len();
    out.reserve(estimate_capacity(text));
    if transliterate_dispatch(
        text,
        lang,
        error_mode,
        replace_with,
        false,
        false,
        false,
        None,
        false,
        true,
        out,
    ) {
        return;
    }
    // The run met a character to compose: drop what it wrote and redo the run over the
    // composed text, as `transliterate_impl_inner` does.
    out.truncate(start);
    let composed: String = crate::compose::composed(text).map(|(ch, _)| ch).collect();
    out.push_str(&transliterate_total(
        &composed,
        lang,
        error_mode,
        replace_with,
        false,
        false,
        false,
        None,
        false,
    ));
}

/// Scan `text` and return every character that has no transliteration —
/// `(char, byte_offset)` in order of appearance (#184). "No transliteration"
/// means the character reaches the unmapped branch of the engine: no table
/// entry (lang override / strict_iso9 / gost7034 / default), and no NFKC
/// recovery of its whole compatibility image (a partial one, U+1F240's, is reported:
/// #1040). Because this drives the *same* engine as `transliterate_impl`, the
/// reported set is exactly what the transform would replace/ignore/preserve, so
/// it cannot drift. ASCII characters are always translatable (identity).
pub(crate) fn find_untranslatable_impl(
    text: &str,
    lang: Option<&str>,
    strict_iso9: bool,
    gost7034: bool,
    tones: bool,
) -> Vec<(char, usize)> {
    let mut out = Vec::new();
    // The error mode is irrelevant to *which* chars are unmapped; Ignore avoids
    // building any replacement output we would discard.
    let _ = transliterate_impl_inner(
        text,
        lang,
        ErrorMode::Ignore,
        "",
        strict_iso9,
        gost7034,
        tones,
        Some(&mut out),
        false, // collect *all* untranslatable characters, not just the first
    );
    out
}

/// Inner transliteration with an optional unmapped-position collector (#184).
/// When `untranslatable` is `Some`, every character reaching the unmapped branch
/// is pushed as `(char, byte_offset)`. All public callers go through
/// `transliterate_impl` (collector `None`); `find_untranslatable_impl` passes a
/// vec.
#[allow(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    reason = "the transliteration options pass through the hot path as separate parameters"
)]
fn transliterate_impl_inner<'a>(
    text: &'a str,
    lang: Option<&str>,
    error_mode: ErrorMode,
    replace_with: &str,
    strict_iso9: bool,
    gost7034: bool,
    tones: bool,
    mut untranslatable: Option<&mut Vec<(char, usize)>>,
    stop_on_first: bool,
) -> Cow<'a, str> {
    // Fast path: pure ASCII input needs no transliteration (and ASCII is always
    // translatable, so the collector stays empty).
    // `str::is_ascii()` is a single SIMD-friendly scan — sub-nanosecond for
    // short strings, and it lets us skip all per-character work + allocation.
    if text.is_ascii() {
        return Cow::Borrowed(text);
    }

    // #477 compose-at-lookup at the boundary. A decomposed homoglyph (`і` U+0456 +
    // combining diaeresis) must transliterate as its precomposed form (`ї` → "yi"), not
    // as the bare base, so the transform — and `find_untranslatable`, which drives the
    // same engine — is invariant to the input's normal form. Compose-only (never
    // decomposes a composition-excluded singleton like `שׂ`); see [`crate::compose`].
    //
    // Fused fast path (#477 perf): run the engine directly on the borrowed input with
    // `detect_compose = true`. The engine bails (returns `None`) the instant it decodes a
    // combining mark or conjoining Hangul **L** jamo (the `could_compose` predicate) —
    // composition has to run first. Detecting it off
    // the scalar the engine already decoded removes the old `needs_composition` pre-scan,
    // a *second* full decode of the whole string that every non-ASCII (mark-free) call
    // used to pay. Mark-free input — the overwhelming common case — completes here in one
    // pass.
    let collector_start = untranslatable.as_ref().map(|c| c.len());
    let mut result = String::with_capacity(estimate_capacity(text));
    if transliterate_dispatch(
        text,
        lang,
        error_mode,
        replace_with,
        strict_iso9,
        gost7034,
        tones,
        untranslatable.as_deref_mut(),
        stop_on_first,
        true,
        &mut result,
    ) {
        return Cow::Owned(result);
    }

    // A combining mark / jamo appeared, so the fast attempt bailed. Drop any partial
    // entries it collected, then redo over the composed buffer, recording each composed
    // char's byte offset back into `text` (a cluster's chars share the cluster start).
    // The engine result is owned to return the `'a` lifetime, and collected offsets are
    // remapped from `composed` back to `text` so `find_untranslatable` / strict-mode
    // diagnostics still point at the original input (#479). `detect_compose` is false on
    // this pass — a leftover lone mark in the composed buffer must not re-trigger a bail.
    if let (Some(collector), Some(start)) = (untranslatable.as_deref_mut(), collector_start) {
        collector.truncate(start);
    }
    let mut composed = String::with_capacity(text.len());
    let mut origin: Vec<(usize, usize)> = Vec::new(); // (offset in `composed`, in `text`)
    for (ch, orig) in crate::compose::composed(text) {
        origin.push((composed.len(), orig));
        composed.push(ch);
    }

    let start = untranslatable.as_ref().map(|collector| collector.len());
    let out = transliterate_total(
        &composed,
        lang,
        error_mode,
        replace_with,
        strict_iso9,
        gost7034,
        tones,
        untranslatable.as_deref_mut(),
        stop_on_first,
    );
    if let (Some(collector), Some(start)) = (untranslatable, start) {
        // The character reported is the input's at that offset, not the composed one,
        // which the input may not contain (#1040).
        for entry in collector.get_mut(start..).unwrap_or_default() {
            entry.1 = remap_composed_offset(entry.1, &origin);
            entry.0 = crate::compose::input_char_at(text, entry.1, entry.0);
        }
    }
    Cow::Owned(out)
}

/// Map a byte offset into the composed buffer back to the originating byte offset in
/// the caller's `text` (#479 review). `origin` is `(composed_offset, original_offset)`
/// per composed char, ascending by composed offset; a collected offset is always a
/// composed char boundary, so the exact-match arm is taken.
fn remap_composed_offset(composed_offset: usize, origin: &[(usize, usize)]) -> usize {
    match origin.binary_search_by_key(&composed_offset, |&(c, _)| c) {
        Ok(i) => origin.get(i).map_or(composed_offset, |&(_, o)| o),
        // Defensive: not a char boundary (never happens) — fall back to the preceding
        // cluster's origin, or the raw offset if there is none.
        Err(i) => origin
            .get(i.wrapping_sub(1))
            .map_or(composed_offset, |&(_, o)| o),
    }
}

/// The transliteration engine: resolve the per-call lookup once and run the
/// monomorphized per-character loop. Callers reach it through
/// [`transliterate_impl_inner`], which composes the input at the boundary (#477)
/// before dispatching here.
///
/// Appends the transliteration to `result` and returns `true`. Returns `false` **only** as a
/// control-flow signal: with `detect_compose = true` the run hit a char needing composition
/// and bailed, leaving part of a run in `result` (the caller must cut it back and redo over
/// the composed buffer). With `detect_compose = false` it always returns `true`.
#[allow(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    reason = "the transliteration options pass through the hot path as separate parameters"
)]
fn transliterate_dispatch(
    text: &str,
    lang: Option<&str>,
    error_mode: ErrorMode,
    replace_with: &str,
    strict_iso9: bool,
    gost7034: bool,
    tones: bool,
    untranslatable: Option<&mut Vec<(char, usize)>>,
    stop_on_first: bool,
    detect_compose: bool,
    result: &mut String,
) -> bool {
    // Resolve lang="auto" to detected language code.
    let resolved: Option<String>;
    let lang = if lang == Some("auto") {
        resolved = crate::scripts::resolve_auto_lang(text);
        resolved.as_deref()
    } else {
        lang
    };

    // #235 item 1+3: resolve the per-call lookup ONCE and dispatch into a
    // monomorphized loop. The built-in language override map is resolved a
    // single time (not via a ~24-arm `match lang` per character), and so is the
    // user-registered table, consulted only on a miss. Taking it once means a
    // registration that lands mid-text cannot give one output two tables. Building the
    // mode-specific `lookup` closure *before* the loop lets `transliterate_run`
    // monomorphize into one tight loop per mode instead of re-testing the
    // loop-invariant strict/gost/lang branches for every character.
    //
    // Lookup priority within each closure:
    // 1. strict_iso9: scholarly ASCII Cyrillic table (ISO 9-style digraphs, NOT
    //    the diacritic ISO 9:1995 standard — #94) → default table.
    // 2. gost7034: GOST 7.0.34 table → default table.
    // 3. otherwise: built-in lang override → user-registered → default table.
    // `tones=true` selects toned pinyin in the default table.
    if strict_iso9 {
        transliterate_run(
            text,
            |ch| {
                tables::lookup_iso9(ch)
                    .map(Cow::Borrowed)
                    .or_else(|| default_lookup(ch, tones))
            },
            error_mode,
            replace_with,
            lang,
            strict_iso9,
            gost7034,
            tones,
            untranslatable,
            stop_on_first,
            detect_compose,
            result,
        )
    } else if gost7034 {
        transliterate_run(
            text,
            |ch| {
                tables::lookup_gost7034(ch)
                    .map(Cow::Borrowed)
                    .or_else(|| default_lookup(ch, tones))
            },
            error_mode,
            replace_with,
            lang,
            strict_iso9,
            gost7034,
            tones,
            untranslatable,
            stop_on_first,
            detect_compose,
            result,
        )
    } else {
        let builtin_lang_map = lang.and_then(tables::resolve_lang_map);
        match lang.and_then(tables::registered_lang_map) {
            // No registered table for this language, the common case: the loop looks
            // nothing up per character beyond the built-in tables.
            None => transliterate_run(
                text,
                |ch| {
                    builtin_lang_map
                        .and_then(|m| m.get(&ch).copied().map(Cow::Borrowed))
                        .or_else(|| default_lookup(ch, tones))
                },
                error_mode,
                replace_with,
                lang,
                strict_iso9,
                gost7034,
                tones,
                untranslatable,
                stop_on_first,
                detect_compose,
                result,
            ),
            Some(registered) => transliterate_run_registered(
                text,
                builtin_lang_map,
                registered,
                error_mode,
                replace_with,
                lang,
                tones,
                untranslatable,
                stop_on_first,
                detect_compose,
                result,
            ),
        }
    }
}

/// [`transliterate_dispatch`] with `detect_compose = false`, into a buffer of its own: a run
/// that never bails, for the compose pass and the NFKC recovery pass.
#[allow(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    reason = "the transliteration options pass through the hot path as separate parameters"
)]
fn transliterate_total(
    text: &str,
    lang: Option<&str>,
    error_mode: ErrorMode,
    replace_with: &str,
    strict_iso9: bool,
    gost7034: bool,
    tones: bool,
    untranslatable: Option<&mut Vec<(char, usize)>>,
    stop_on_first: bool,
) -> String {
    let mut result = String::with_capacity(estimate_capacity(text));
    // The run's only early return sits behind `detect_compose`, which is false here, so
    // the flag is always `true` and `result` always holds the whole transliteration.
    transliterate_dispatch(
        text,
        lang,
        error_mode,
        replace_with,
        strict_iso9,
        gost7034,
        tones,
        untranslatable,
        stop_on_first,
        false,
        &mut result,
    );
    result
}

/// [`transliterate_run`] for a language with a registered table, taken once for the
/// whole text so a registration that lands mid-text cannot give one output two tables.
/// Out of line, so the common path's frame holds no `Arc` to drop.
#[inline(never)]
#[allow(
    clippy::too_many_arguments,
    reason = "the transliteration options pass through the hot path as separate parameters"
)]
fn transliterate_run_registered(
    text: &str,
    builtin_lang_map: Option<&'static phf::Map<char, &'static str>>,
    registered: std::sync::Arc<HashMap<char, String>>,
    error_mode: ErrorMode,
    replace_with: &str,
    lang: Option<&str>,
    tones: bool,
    untranslatable: Option<&mut Vec<(char, usize)>>,
    stop_on_first: bool,
    detect_compose: bool,
    result: &mut String,
) -> bool {
    let completed = transliterate_run(
        text,
        |ch| {
            builtin_lang_map
                .and_then(|m| m.get(&ch).copied().map(Cow::Borrowed))
                .or_else(|| registered.get(&ch).map(|s| Cow::Owned(s.clone())))
                .or_else(|| default_lookup(ch, tones))
        },
        error_mode,
        replace_with,
        lang,
        false, // only the default scheme reads the language tables
        false,
        tones,
        untranslatable,
        stop_on_first,
        detect_compose,
        result,
    );
    // The table is released here, after the whole text.
    drop(registered);
    completed
}

/// Default-table lookup, honouring the `tones` flag (toned vs toneless pinyin).
#[inline]
fn default_lookup(ch: char, tones: bool) -> Option<Cow<'static, str>> {
    if tones {
        tables::lookup_default_toned(ch).map(Cow::Borrowed)
    } else {
        tables::lookup_default(ch).map(Cow::Borrowed)
    }
}

/// Index of the first non-ASCII byte in `bytes`, or `bytes.len()` if all ASCII.
///
/// Scans eight bytes at a time, testing the high bit of each lane in one
/// `u64 & 0x8080…` (the technique `str::is_ascii` uses), then refines to the
/// exact byte (#235 item 4). Lets the transliteration loop find ASCII-run
/// boundaries far faster than a byte-by-byte check on the common ASCII-heavy
/// mixed-script input.
#[inline]
fn first_non_ascii(bytes: &[u8]) -> usize {
    const CHUNK: usize = 8;
    const HIGH_BITS: u64 = 0x8080_8080_8080_8080;
    let (chunks, _) = bytes.as_chunks::<CHUNK>();
    let mut i = 0;
    for &chunk in chunks {
        if u64::from_ne_bytes(chunk) & HIGH_BITS != 0 {
            break; // a non-ASCII byte lives in this chunk; pinpoint it below
        }
        i += CHUNK;
    }
    i + bytes
        .get(i..)
        .unwrap_or_default()
        .iter()
        .take_while(|&&b| b < 0x80)
        .count()
}

/// The per-character transliteration loop, generic over the resolved per-call
/// `lookup` so LLVM emits one tight, branch-lean loop per lookup mode (#235
/// item 3). `lookup` returns the primary mapping for a character (mode-specific
/// table, falling back to the default table), or `None` if unmapped.
///
/// Appends to `result`, which may already hold text: nothing here reads what was there
/// before (the Indic pop only follows a consonant this run appended). Returns `false`
/// when `detect_compose` bails, `true` otherwise.
#[allow(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    reason = "the transliteration options pass through the hot path as separate parameters"
)]
fn transliterate_run<F>(
    text: &str,
    lookup: F,
    error_mode: ErrorMode,
    replace_with: &str,
    lang: Option<&str>,
    strict_iso9: bool,
    gost7034: bool,
    tones: bool,
    mut untranslatable: Option<&mut Vec<(char, usize)>>,
    stop_on_first: bool,
    detect_compose: bool,
    result: &mut String,
) -> bool
where
    F: Fn(char) -> Option<Cow<'static, str>>,
{
    let mut prev_class = ScriptClass::None;
    // Track last char appended to `result` — avoids O(n) `result.chars().last()` scan.
    let mut last_appended: Option<char> = None;
    // Indic virama/mātrā context: when the previous character was an Indic
    // consonant (whose table entry includes the inherent "a"), a following
    // virama or dependent vowel must strip that trailing "a" first.
    let mut last_was_indic_consonant = false;

    let bytes = text.as_bytes();
    let mut i = 0;
    // `i` only ever advances past a whole ASCII run or a whole character, so it is a
    // character boundary, and every `get` below finds its slice.
    while let Some(&lead) = bytes.get(i) {
        // #235 item 4: bulk-skip ASCII runs. Scan word-at-a-time to the next
        // non-ASCII byte and copy the whole run with one `push_str` (memcpy)
        // instead of a per-character push + capacity check. The ideograph/
        // Hangul → ASCII-alnum spacing rule only depends on the run's *first*
        // character, so it is applied once at the run boundary; every later
        // character in the run has `prev_class == Latin` and never inserts a
        // space.
        if lead < 0x80 {
            let run_end = i + first_non_ascii(bytes.get(i..).unwrap_or_default());
            let run = text.get(i..run_end).unwrap_or_default();
            last_was_indic_consonant = false;
            let first = char::from(lead);
            if matches!(prev_class, ScriptClass::Ideograph | ScriptClass::Hangul)
                && first.is_ascii_alphanumeric()
            {
                if let Some(last) = last_appended {
                    if last.is_alphanumeric() {
                        result.push(' ');
                    }
                }
            }
            result.push_str(run);
            // `run` is non-empty and all ASCII, so its last byte is its last char.
            if let Some(&last) = run.as_bytes().last() {
                last_appended = Some(char::from(last));
            }
            prev_class = ScriptClass::Latin;
            i = run_end;
            continue;
        }

        // Non-ASCII: decode one scalar and advance `i` immediately, so the
        // mid-body `continue` on NFKC recovery cannot skip the increment.
        let Some(ch) = text.get(i..).and_then(|rest| rest.chars().next()) else {
            break;
        };
        let byte_offset = i;
        i += ch.len_utf8();

        // #477 fusion: on the fast (borrowed-input) attempt, bail the moment a combining
        // mark or conjoining Hangul **L** jamo appears (the `could_compose` predicate) —
        // composition must run first. Detecting it here,
        // off the scalar we already decoded, replaces the separate `needs_composition`
        // pre-scan (a second full decode of the whole string) for the common mark-free
        // case. The caller discards this partial result and redoes the work over the
        // composed buffer. `detect_compose` is false on that compose-buffer pass, so a
        // leftover lone mark there does not re-trigger the bail.
        if detect_compose && crate::compose::could_compose(ch) {
            return false;
        }

        let char_class = classify_char(ch);
        let is_cjk = matches!(
            char_class,
            ScriptClass::Ideograph | ScriptClass::Hangul | ScriptClass::Kana
        );

        let mut mapped: Option<Cow<'static, str>> = lookup(ch);

        // Indic virama/mātrā handling: strip the inherent "a" from the
        // previous consonant when followed by virama or a dependent vowel
        // sign.  This runs *before* the mapped/unmapped branch so that
        // virama stripping is not contingent on the character having a table
        // entry — correctness must not depend on table completeness.
        if char_class == ScriptClass::Indic {
            let role = indic_char_role(ch as u32);
            match role {
                IndicRole::Virama | IndicRole::DependentVowel if last_was_indic_consonant => {
                    // Pop the trailing inherent 'a' from the previous consonant.
                    if result.ends_with('a') {
                        result.pop();
                    }
                    last_was_indic_consonant = false;
                    // Correctness must not depend on table completeness (see the
                    // comment above). A virama (and, defensively, a dependent
                    // vowel) absent from the tables must still be *consumed* like
                    // the empty mapping a complete table would carry — otherwise
                    // release builds fall through to the error handler and emit it
                    // as `replace_with` / preserve the raw mark: silent output
                    // corruption for any script whose virama is missing (#200).
                    // Debug builds previously only `debug_assert!`'d this; promote
                    // it to a runtime fallback so debug and release agree.
                    if mapped.is_none() {
                        mapped = Some(Cow::Borrowed(""));
                    }
                }
                IndicRole::Consonant => {
                    // The role is read from the code point's offset in its block, which
                    // an unassigned code point has too: U+0BDF sits where Devanagari keeps
                    // a nukta consonant. Only a consonant that wrote its inherent "a" opens
                    // the context. Otherwise the sign that follows strips an "a" the text
                    // before it wrote (`ba` + U+09A9 + U+093F gave `bi` under `Ignore`),
                    // and an unmapped sign is erased instead of reaching the error mode, one
                    // per call: `search_key` of U+0BDF U+0BC4 U+0BC4 kept one U+0BC4 and
                    // its next call dropped it.
                    last_was_indic_consonant = mapped.as_deref().is_some_and(|s| s.ends_with('a'));
                }
                _ => {
                    last_was_indic_consonant = false;
                }
            }
        } else {
            last_was_indic_consonant = false;
        }

        // An empty-string mapping means "this character has no ASCII representation —
        // drop it". That is a decision the table already made, so it is *mapped*, and
        // every error mode honours it (#602).
        //
        // `Preserve` used to except itself here, on the reading that an empty mapping is
        // a kind of failure the user asked to keep. It is not: `ErrorMode` governs what
        // happens to characters the table has nothing to say about, and this one has an
        // explicit entry. The exception made `search_key`/`catalog_key`/`sort_key` (the
        // three `Preserve` callers) keep 134 code points that `transliterate()` deletes,
        // while `TextPipeline(transliterate=True)` — which passes `Ignore` — dropped them
        // correctly. `catalog_key` then ran confusables over the leak, folding a Cyrillic
        // soft sign onto Latin `b` and turning `Пьеса` into `pbesa`.
        //
        // Genuinely unmapped characters (`None`) still reach `handle_unmapped`, so
        // `Preserve` keeps doing its job for them.
        if let Some(s) = mapped.as_deref() {
            if is_cjk && prev_class != ScriptClass::None && needs_cjk_space(prev_class, char_class)
            {
                if let Some(last) = last_appended {
                    if last.is_alphanumeric() {
                        result.push(' ');
                        last_appended = Some(' ');
                    }
                }
            }
            result.push_str(s);
            // Track last char of the appended transliteration string
            if let Some(c) = s.chars().next_back() {
                last_appended = Some(c);
            }
            prev_class = char_class;
        } else {
            // Cold path (#235 item 5): NFKC recovery + error handling are rare
            // relative to the mapped path, so they live in a `#[cold]`/
            // `#[inline(never)]` helper to keep the common loop body in the µop
            // cache.
            let genuinely_untranslatable = handle_unmapped(
                ch,
                byte_offset,
                result,
                &mut last_appended,
                &mut prev_class,
                untranslatable.as_deref_mut(),
                lang,
                error_mode,
                replace_with,
                strict_iso9,
                gost7034,
                tones,
            );
            // #240: strict mode stops at the first untranslatable character —
            // single pass, O(1) extra space. The partial `result` is discarded
            // by the caller (it returns an error in that case).
            if stop_on_first && genuinely_untranslatable {
                break;
            }
        }
    }

    true
}

/// Handle a character with no table mapping: attempt NFKC compatibility
/// recovery, otherwise apply the error mode. Split out and marked `#[cold]` so
/// the hot mapped path stays tight (#235 item 5).
///
/// Returns `true` when the character is **genuinely untranslatable** (no table
/// entry, and no NFKC recovery of its whole image — the single point that defines the
/// untranslatable set, #184, #1040), `false` when NFKC recovery handled it. The caller uses this to
/// early-exit the strict single-pass on the first offender (#240).
#[cold]
#[inline(never)]
#[allow(
    clippy::too_many_arguments,
    reason = "the transliteration options pass through the hot path as separate parameters"
)]
fn handle_unmapped(
    ch: char,
    byte_offset: usize,
    result: &mut String,
    last_appended: &mut Option<char>,
    prev_class: &mut ScriptClass,
    mut untranslatable: Option<&mut Vec<(char, usize)>>,
    lang: Option<&str>,
    error_mode: ErrorMode,
    replace_with: &str,
    strict_iso9: bool,
    gost7034: bool,
    tones: bool,
) -> bool {
    // #81: before the error fallback, try NFKC compatibility decomposition.
    // Mathematical Alphanumerics (𝕳→H) and presentation ligatures (ﬁ→fi) are
    // pure-Latin content NFKC folds to ASCII — both unidecode and anyascii
    // recover them, and they are a real filter-evasion vector. A char whose NFKC
    // form is itself falls straight through to the error handler below.
    //
    // #235 item 6: single-scalar NFKC is bounded (≤18 scalars, U+FDFA), so encode
    // it into a small stack buffer instead of allocating a heap `String` per
    // unmapped char. The heap fallback only triggers on the Unicode-impossible
    // case of the expansion overflowing the buffer.
    const NFKC_STACK_BYTES: usize = 80; // ≥ 18 scalars × 4 bytes
    let mut buf = [0u8; NFKC_STACK_BYTES];
    let mut blen = 0usize;
    let mut overflow = false;
    for d in ch.nfkc() {
        let Some(free) = buf
            .get_mut(blen..)
            .filter(|free| free.len() >= d.len_utf8())
        else {
            overflow = true;
            break;
        };
        blen += d.encode_utf8(free).len();
    }
    // The stack bytes are whole encoded scalars, so they are valid UTF-8.
    let stack = buf
        .get(..blen)
        .filter(|_| !overflow)
        .and_then(|bytes| std::str::from_utf8(bytes).ok());
    let heap: String;
    let decomposed: &str = if let Some(stack) = stack {
        stack
    } else {
        heap = ch.nfkc().collect();
        heap.as_str()
    };

    // #110: derive nfkc_unchanged by comparing the decomposition against the
    // original char, avoiding a second decomposition pass.
    let nfkc_unchanged = decomposed.len() == ch.len_utf8() && decomposed.starts_with(ch);
    if !nfkc_unchanged {
        // Re-transliterate the NFKC decomposition through the engine *without*
        // compose-at-lookup (#481, defense-in-depth). NFKC already maximally composes the
        // canonical part, so any base+mark it leaves is a composition exclusion; routing
        // back through `transliterate_impl` would let the widening map recompose it. The
        // primary guard is the build-time gate (the map only composes toward scalars a
        // recovery table maps, so an unmapped excluded composite is never rebuilt), but
        // skipping the boundary compose here means a future map entry can't reintroduce
        // the recovery loop either.
        //
        // The recovery can be partial: U+1F240 is NFKC `\u{3014}\u{672C}\u{3015}`, whose
        // ideograph romanizes and whose brackets do not, so `run` replaces the brackets.
        // Those are replacements `run` makes on account of this character, so when a
        // collector is listening the recovery pass collects too, and a character whose
        // recovery left anything unmapped is reported, as the input's character at its
        // own offset (#1040). Before, it was counted as recovered, and
        // `find_untranslatable` reported nothing for input that `run` did not translate.
        let mut unrecovered: Vec<(char, usize)> = Vec::new();
        let sub = transliterate_total(
            decomposed,
            lang,
            error_mode,
            replace_with,
            strict_iso9,
            gost7034,
            tones,
            untranslatable.is_some().then_some(&mut unrecovered),
            false,
        );
        if !sub.is_empty() {
            result.push_str(&sub);
            *last_appended = sub.chars().next_back();
            *prev_class = ScriptClass::Latin;
            if unrecovered.is_empty() {
                return false; // NFKC-recovered → translatable
            }
            if let Some(v) = untranslatable.as_mut() {
                v.push((ch, byte_offset));
            }
            return true; // recovered in part: still untranslatable
        }
    }

    // The character is genuinely untranslatable (no table entry, no NFKC
    // recovery): this is the single point that defines the set (#184).
    if let Some(v) = untranslatable.as_mut() {
        v.push((ch, byte_offset));
    }
    match error_mode {
        ErrorMode::Replace => {
            // An empty replace_with is intentionally equivalent to
            // ErrorMode::Ignore — the char is silently dropped. This matches
            // Unidecode's default behaviour and is used by the unidecode() shim.
            result.push_str(replace_with);
            *last_appended = replace_with.chars().next_back();
        }
        ErrorMode::Ignore => {}
        ErrorMode::Preserve => {
            result.push(ch);
            *last_appended = Some(ch);
        }
    }
    *prev_class = ScriptClass::Other;
    true // genuinely untranslatable
}

/// Number of leading characters sampled to estimate output expansion.
///
/// Bounds the scan so a multi-megabyte input is not walked end-to-end just to
/// size a buffer (#235 item 8): the old `filter(!is_ascii).take(5)` traversed
/// the *entire* string whenever it held fewer than five non-ASCII characters.
const CAPACITY_SAMPLE_CHARS: usize = 256;
/// Extra output bytes reserved per expanding (CJK/Hangul) input byte: each such
/// character romanizes to a multi-letter syllable plus a separator (~4× total).
const CJK_EXTRA_BYTES_PER_BYTE: usize = 3;

fn estimate_capacity(text: &str) -> usize {
    // Sample a bounded prefix and measure what fraction of it is CJK/Hangul,
    // which expand ~4× to pinyin/romaji syllables; everything else is ~1:1.
    // We then weight the reservation by that *sampled fraction* rather than
    // applying 4× to the whole length, so "Hello 北京" followed by megabytes of
    // ASCII no longer reserves 4× the input (#235 item 8). Capacity-only — an
    // under-estimate just costs at most one reallocation, never wrong output.
    let mut sampled = 0usize;
    let mut expanding = 0usize;
    for c in text.chars().take(CAPACITY_SAMPLE_CHARS) {
        sampled += 1;
        let cp = c as u32;
        if ur::CJK_CAPACITY_RANGE.contains(&cp)
            || ur::HANGUL_SYLLABLES.contains(&cp)
            || ur::CJK_COMPAT.contains(&cp)
        {
            expanding += 1;
        }
    }
    if expanding == 0 {
        return text.len().min(MAX_CAPACITY_HINT);
    }
    // extra ≈ len × (expanding/sampled) × 3. Pure-CJK input still reserves ~4×
    // (expanding == sampled); sparse CJK reserves close to 1×.
    let extra = text
        .len()
        .saturating_mul(CJK_EXTRA_BYTES_PER_BYTE)
        .saturating_mul(expanding)
        / sampled.max(1);
    text.len().saturating_add(extra).min(MAX_CAPACITY_HINT)
}

/// Lowest / highest code point any `classify_char` script range covers
/// (`INDIC.start()` … `KATAKANA_HALFWIDTH.end()`). A code point outside
/// `[CLASSIFY_LO, CLASSIFY_HI]` is `Other` with no table probe — one comparison
/// pair replaces the whole range-check tree for the common Latin-supplement,
/// punctuation, and SMP input that dominates real text (#235 item 2).
const CLASSIFY_LO: u32 = *ur::INDIC.start();
const CLASSIFY_HI: u32 = *ur::KATAKANA_HALFWIDTH.end();

/// Per-256-codepoint-block script class, indexed by `cp >> 8`. A block that
/// holds more than one class (e.g. 0x30xx: Kana + Hangul-compat-jamo;
/// 0xFFxx: half-width Kana + Other) is `Mixed` and defers to the range chain.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum BlockClass {
    Other,
    Ideograph,
    Hangul,
    Kana,
    Indic,
    Mixed,
}

const fn in_r(cp: u32, r: &std::ops::RangeInclusive<u32>) -> bool {
    cp >= *r.start() && cp <= *r.end()
}

/// `classify_char`, as a `const fn` over a raw code point, so [`BLOCK_CLASS`] is
/// generated at compile time from the **same** range constants the runtime
/// chain (`is_cjk_ideograph` … `is_indic`) uses. The two therefore cannot drift;
/// the exhaustive `classify_char_matches_slow` test enforces it regardless.
const fn class_of_cp_const(cp: u32) -> BlockClass {
    if in_r(cp, &ur::CJK_UNIFIED) || in_r(cp, &ur::CJK_EXT_A) || in_r(cp, &ur::CJK_COMPAT) {
        BlockClass::Ideograph
    } else if in_r(cp, &ur::HANGUL_SYLLABLES) || in_r(cp, &ur::HANGUL_COMPAT_JAMO) {
        BlockClass::Hangul
    } else if in_r(cp, &ur::HIRAGANA)
        || in_r(cp, &ur::KATAKANA)
        || in_r(cp, &ur::KATAKANA_HALFWIDTH)
    {
        BlockClass::Kana
    } else if in_r(cp, &ur::INDIC)
        || in_r(cp, &ur::TIBETAN)
        || in_r(cp, &ur::MYANMAR)
        || in_r(cp, &ur::KHMER)
        || in_r(cp, &ur::BALINESE)
        || in_r(cp, &ur::JAVANESE)
        || in_r(cp, &ur::SUNDANESE)
        || in_r(cp, &ur::TAI_THAM)
        || in_r(cp, &ur::CHAM)
        || in_r(cp, &ur::BATAK)
        || in_r(cp, &ur::BUGINESE)
        || in_r(cp, &ur::TAGALOG)
        || in_r(cp, &ur::HANUNOO)
        || in_r(cp, &ur::BUHID)
        || in_r(cp, &ur::TAGBANWA)
        || in_r(cp, &ur::MEETEI_MAYEK)
        || in_r(cp, &ur::MEETEI_MAYEK_EXT)
    {
        BlockClass::Indic
    } else {
        BlockClass::Other
    }
}

#[expect(
    clippy::indexing_slicing,
    reason = "evaluated at compile time: an index out of range fails the build, not a caller"
)]
const BLOCK_CLASS: [BlockClass; 256] = {
    let mut t = [BlockClass::Other; 256];
    let mut b = 0usize;
    while b < 256 {
        let base = (b as u32) << 8;
        let first = class_of_cp_const(base);
        let mut off = 1u32;
        let mut mixed = false;
        while off < 256 {
            if class_of_cp_const(base | off) as u8 != first as u8 {
                mixed = true;
                break;
            }
            off += 1;
        }
        t[b] = if mixed { BlockClass::Mixed } else { first };
        b += 1;
    }
    t
};

/// Guardrail (#235 item 2): every classified range lies within
/// `[CLASSIFY_LO, CLASSIFY_HI]`, so the early-exit cannot drop a classified
/// code point. Adding a script range outside the bound (e.g. SMP Brahmi
/// U+11000) fails an assertion and breaks the build instead of silently
/// misclassifying. New ranges in `class_of_cp_const` must add a line here.
const _: () = {
    macro_rules! within {
        ($r:expr) => {
            assert!(*$r.start() >= CLASSIFY_LO && *$r.end() <= CLASSIFY_HI);
        };
    }
    within!(ur::CJK_UNIFIED);
    within!(ur::CJK_EXT_A);
    within!(ur::CJK_COMPAT);
    within!(ur::HANGUL_SYLLABLES);
    within!(ur::HANGUL_COMPAT_JAMO);
    within!(ur::HIRAGANA);
    within!(ur::KATAKANA);
    within!(ur::KATAKANA_HALFWIDTH);
    within!(ur::INDIC);
    within!(ur::TIBETAN);
    within!(ur::MYANMAR);
    within!(ur::KHMER);
    within!(ur::BALINESE);
    within!(ur::JAVANESE);
    within!(ur::SUNDANESE);
    within!(ur::TAI_THAM);
    within!(ur::CHAM);
    within!(ur::BATAK);
    within!(ur::BUGINESE);
    within!(ur::TAGALOG);
    within!(ur::HANUNOO);
    within!(ur::BUHID);
    within!(ur::TAGBANWA);
    within!(ur::MEETEI_MAYEK);
    within!(ur::MEETEI_MAYEK_EXT);
};

/// Classify a non-ASCII character into a script class for spacing decisions.
///
/// One data-dependent `BLOCK_CLASS` load replaces the up-to-25 chained range
/// checks for the ~99% of input whose block is uniform; only the handful of
/// `Mixed` blocks fall through to [`classify_char_slow`] (#235 item 2).
#[inline]
fn classify_char(ch: char) -> ScriptClass {
    let cp = ch as u32;
    if !(CLASSIFY_LO..=CLASSIFY_HI).contains(&cp) {
        return ScriptClass::Other;
    }
    // `cp <= CLASSIFY_HI < 0x10000`, so the block is below the table's 256; the slow
    // path gives the same answer for any block in any case.
    match BLOCK_CLASS.get((cp >> 8) as usize) {
        Some(BlockClass::Ideograph) => ScriptClass::Ideograph,
        Some(BlockClass::Hangul) => ScriptClass::Hangul,
        Some(BlockClass::Kana) => ScriptClass::Kana,
        Some(BlockClass::Indic) => ScriptClass::Indic,
        Some(BlockClass::Other) => ScriptClass::Other,
        Some(BlockClass::Mixed) | None => classify_char_slow(ch),
    }
}

/// The original per-range classification chain, used for `Mixed` blocks and as
/// the reference oracle for the exhaustive equivalence test.
#[inline]
fn classify_char_slow(ch: char) -> ScriptClass {
    if is_cjk_ideograph(ch) {
        ScriptClass::Ideograph
    } else if is_hangul(ch) {
        ScriptClass::Hangul
    } else if is_kana(ch) {
        ScriptClass::Kana
    } else if is_indic(ch) {
        ScriptClass::Indic
    } else {
        ScriptClass::Other
    }
}

/// Determine whether a space should be inserted between two adjacent CJK
/// transliterations, given their script classes.
///
/// Spaces are inserted:
/// - Between consecutive ideographs (each is a word): 北京 → "bei jing"
/// - Between consecutive Hangul syllables: 서울 → "seo ul"
/// - At ideograph↔kana boundaries: 東京タワー → "dong jing tawa-"
/// - After Latin/Other before any CJK: "hello東京" → "hello dong jing"
///
/// NOT inserted between consecutive kana (they concatenate to form words).
///
/// Note: this function is only called when `curr` is a CJK class
/// (Ideograph | Hangul | Kana), guarded by the `is_cjk` check at the
/// call site. The last arm is explicitly enumerated to match that
/// constraint rather than using a wildcard.
#[inline]
fn needs_cjk_space(prev: ScriptClass, curr: ScriptClass) -> bool {
    use ScriptClass::{Hangul, Ideograph, Indic, Kana, Latin, Other};
    matches!(
        (prev, curr),
        (Ideograph | Kana | Hangul, Ideograph | Hangul)
            | (Ideograph | Hangul, Kana)
            | (Latin | Other | Indic, Ideograph | Hangul | Kana)
    )
}

/// Check if a character is a CJK Unified Ideograph (Han character).
#[inline]
fn is_cjk_ideograph(ch: char) -> bool {
    let cp = ch as u32;
    ur::CJK_UNIFIED.contains(&cp) || ur::CJK_EXT_A.contains(&cp) || ur::CJK_COMPAT.contains(&cp)
}

/// Check if a character is a Hangul syllable or jamo.
#[inline]
fn is_hangul(ch: char) -> bool {
    let cp = ch as u32;
    ur::HANGUL_SYLLABLES.contains(&cp) || ur::HANGUL_COMPAT_JAMO.contains(&cp)
}

/// Check if a character is in any Brahmic abugida range (Indic, Tibetan, Myanmar, Khmer, etc.).
#[inline]
fn is_indic(ch: char) -> bool {
    let cp = ch as u32;
    ur::INDIC.contains(&cp)
        || ur::TIBETAN.contains(&cp)
        || ur::MYANMAR.contains(&cp)
        || ur::KHMER.contains(&cp)
        || ur::BALINESE.contains(&cp)
        || ur::JAVANESE.contains(&cp)
        || ur::SUNDANESE.contains(&cp)
        || ur::TAI_THAM.contains(&cp)
        || ur::CHAM.contains(&cp)
        || ur::BATAK.contains(&cp)
        || ur::BUGINESE.contains(&cp)
        || ur::TAGALOG.contains(&cp)
        || ur::HANUNOO.contains(&cp)
        || ur::BUHID.contains(&cp)
        || ur::TAGBANWA.contains(&cp)
        || ur::MEETEI_MAYEK.contains(&cp)
        || ur::MEETEI_MAYEK_EXT.contains(&cp)
}

/// Role of an Indic character for virama/mātrā context handling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndicRole {
    /// Not a special Indic role (independent vowel, modifier, digit, etc.)
    None,
    /// Consonant (carries inherent "a" in the transliteration table).
    Consonant,
    /// Dependent vowel sign (mātrā) — replaces the inherent "a".
    DependentVowel,
    /// Virama (halant) — suppresses the inherent "a".
    Virama,
}

/// Classify a Brahmic codepoint's role for virama/mātrā context handling.
///
/// Dispatches on the `cp >> 8` block byte (#235 item 2 addition): the common
/// scripts — Devanagari…Malayalam (the shared core layout), Tibetan, Myanmar,
/// Javanese, Meetei Mayek — resolve in one jump instead of walking the rare
/// scripts first via the old ordered `if` chain. Blocks shared by more than one
/// script (0x0D Malayalam+Sinhala, 0x17 Khmer+Philippine, 0x1A Buginese+Tai Tham,
/// 0x1B Balinese+Sundanese+Batak, 0xAA Cham+Meetei-Ext) keep the chain. Output
/// is identical to the chain for every code point, enforced exhaustively by
/// `indic_role_matches_chain`.
#[inline]
pub fn indic_char_role(cp: u32) -> IndicRole {
    match cp >> 8 {
        0x09..=0x0C => core_indic_role(cp),
        0x0F => tibetan_char_role(cp),
        0x10 => myanmar_char_role(cp),
        0xA9 => javanese_char_role(cp),
        0xAB => meetei_mayek_char_role(cp),
        _ => indic_char_role_chain(cp),
    }
}

/// Role by offset within the shared core Indic layout (Devanagari…Malayalam,
/// U+0900–U+0D7F), where consonants, mātrās, and virama sit at consistent
/// offsets modulo 0x80.
#[inline]
fn core_indic_role(cp: u32) -> IndicRole {
    match cp & 0x7F {
        0x15..=0x39 | 0x58..=0x5F => IndicRole::Consonant,
        0x3E..=0x4C => IndicRole::DependentVowel,
        0x4D => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// The original ordered range chain. Retained as the fallback for `Mixed`/shared
/// blocks and as the reference oracle for the exhaustive equivalence test.
#[inline]
fn indic_char_role_chain(cp: u32) -> IndicRole {
    if (0x0D80..=0x0DFF).contains(&cp) {
        return sinhala_char_role(cp);
    }
    if (0x0F00..=0x0FFF).contains(&cp) {
        return tibetan_char_role(cp);
    }
    if (0x1000..=0x109F).contains(&cp) {
        return myanmar_char_role(cp);
    }
    if (0x1780..=0x17FF).contains(&cp) {
        return khmer_char_role(cp);
    }
    if (0x1B00..=0x1B7F).contains(&cp) {
        return balinese_char_role(cp);
    }
    if (0xA980..=0xA9DF).contains(&cp) {
        return javanese_char_role(cp);
    }
    if ur::SUNDANESE.contains(&cp) {
        return sundanese_char_role(cp);
    }
    if ur::TAI_THAM.contains(&cp) {
        return tai_tham_char_role(cp);
    }
    if ur::CHAM.contains(&cp) {
        return cham_char_role(cp);
    }
    if ur::BATAK.contains(&cp) {
        return batak_char_role(cp);
    }
    if ur::BUGINESE.contains(&cp) {
        return buginese_char_role(cp);
    }
    if ur::TAGALOG.contains(&cp) {
        return tagalog_char_role(cp);
    }
    if ur::HANUNOO.contains(&cp) {
        return hanunoo_char_role(cp);
    }
    if ur::BUHID.contains(&cp) {
        return buhid_char_role(cp);
    }
    if ur::TAGBANWA.contains(&cp) {
        return tagbanwa_char_role(cp);
    }
    if ur::MEETEI_MAYEK.contains(&cp) || ur::MEETEI_MAYEK_EXT.contains(&cp) {
        return meetei_mayek_char_role(cp);
    }
    if !(0x0900..=0x0D7F).contains(&cp) {
        return IndicRole::None;
    }
    core_indic_role(cp)
}

/// Classify a Sinhala codepoint's role. Sinhala consonants, dependent vowels,
/// and virama (al-lakuna) occupy different offsets from the other Indic scripts.
#[inline]
pub fn sinhala_char_role(cp: u32) -> IndicRole {
    match cp {
        0x0D9A..=0x0DC6 => IndicRole::Consonant,
        0x0DCF..=0x0DDF | 0x0DF2..=0x0DF3 => IndicRole::DependentVowel,
        0x0DCA => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Tibetan codepoint's role.
///
/// Tibetan consonants (U+0F40–U+0F69) and subjoined consonants (U+0F90–U+0FBC)
/// carry an inherent 'a'. Vowel signs (U+0F71–U+0F7D) replace it.
/// The halanta mark (U+0F84) suppresses it.
#[inline]
pub fn tibetan_char_role(cp: u32) -> IndicRole {
    match cp {
        0x0F40..=0x0F69 | 0x0F90..=0x0FBC => IndicRole::Consonant,
        0x0F71..=0x0F7D => IndicRole::DependentVowel,
        0x0F84 => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Myanmar codepoint's role.
///
/// Myanmar consonants (U+1000–U+1021) carry an inherent 'a'.
/// Dependent vowels (U+102B–U+1035) and medial consonants (U+103B–U+103E) replace it.
/// Virama (U+1039) and asat (U+103A) suppress it.
#[inline]
pub fn myanmar_char_role(cp: u32) -> IndicRole {
    match cp {
        0x1000..=0x1021 => IndicRole::Consonant,
        0x102B..=0x1035 | 0x103B..=0x103E => IndicRole::DependentVowel,
        0x1039 | 0x103A => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Khmer codepoint's role.
///
/// Khmer consonants (U+1780–U+17A2) carry an inherent vowel.
/// Dependent vowels (U+17B6–U+17C5) replace it.
/// The coeng mark (U+17D2) stacks consonants (virama equivalent).
#[inline]
pub fn khmer_char_role(cp: u32) -> IndicRole {
    match cp {
        0x1780..=0x17A2 => IndicRole::Consonant,
        0x17B6..=0x17C5 => IndicRole::DependentVowel,
        0x17D2 => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Balinese codepoint's role. Balinese is a Brahmic abugida with
/// consonants carrying inherent 'a', dependent vowels, and adeg-adeg (virama).
#[inline]
pub fn balinese_char_role(cp: u32) -> IndicRole {
    match cp {
        0x1B13..=0x1B33 => IndicRole::Consonant,
        0x1B35..=0x1B43 => IndicRole::DependentVowel,
        0x1B44 => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Javanese codepoint's role. Javanese is a Brahmic abugida with
/// consonants carrying inherent 'a', dependent vowels, and pangkon (virama).
#[inline]
pub fn javanese_char_role(cp: u32) -> IndicRole {
    match cp {
        0xA990..=0xA9B2 => IndicRole::Consonant,
        0xA9B4..=0xA9BC => IndicRole::DependentVowel,
        0xA9C0 => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Sundanese codepoint's role. Sundanese consonants carry
/// inherent 'a', with dependent vowels and virama (U+1BAB).
#[inline]
pub fn sundanese_char_role(cp: u32) -> IndicRole {
    match cp {
        0x1B8A..=0x1BA0 => IndicRole::Consonant,
        0x1BA1..=0x1BA9 => IndicRole::DependentVowel,
        0x1BAB => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Tai Tham (Lanna) codepoint's role. Consonants carry
/// inherent 'a', with sakot (U+1A60) as virama.
#[inline]
pub fn tai_tham_char_role(cp: u32) -> IndicRole {
    match cp {
        0x1A20..=0x1A54 => IndicRole::Consonant,
        0x1A55..=0x1A5E | 0x1A61..=0x1A72 => IndicRole::DependentVowel,
        0x1A60 => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Cham codepoint's role. Consonants carry inherent 'a',
/// with virama at U+AA4D.
#[inline]
pub fn cham_char_role(cp: u32) -> IndicRole {
    match cp {
        0xAA00..=0xAA28 => IndicRole::Consonant,
        0xAA29..=0xAA36 => IndicRole::DependentVowel,
        0xAA4D => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Batak codepoint's role. Consonants carry inherent 'a',
/// with pangolat virama at U+1BF2–U+1BF3.
#[inline]
pub fn batak_char_role(cp: u32) -> IndicRole {
    match cp {
        0x1BC0..=0x1BE3 => IndicRole::Consonant,
        0x1BE7..=0x1BEE => IndicRole::DependentVowel,
        0x1BF2 | 0x1BF3 => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Buginese (Lontara) codepoint's role. Consonants carry
/// inherent 'a', with vowel killers at U+1A17–U+1A18.
#[inline]
pub fn buginese_char_role(cp: u32) -> IndicRole {
    match cp {
        0x1A00..=0x1A16 => IndicRole::Consonant,
        0x1A17..=0x1A1B => IndicRole::DependentVowel,
        _ => IndicRole::None,
    }
}

/// Classify a Tagalog codepoint's role. Consonants carry inherent 'a',
/// with virama at U+1714.
#[inline]
pub fn tagalog_char_role(cp: u32) -> IndicRole {
    match cp {
        0x1703..=0x1711 | 0x171F => IndicRole::Consonant,
        0x1712 | 0x1713 => IndicRole::DependentVowel,
        0x1714 => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Hanunoo codepoint's role. Consonants carry inherent 'a',
/// with virama at U+1734.
#[inline]
pub fn hanunoo_char_role(cp: u32) -> IndicRole {
    match cp {
        0x1723..=0x1731 => IndicRole::Consonant,
        0x1732 | 0x1733 => IndicRole::DependentVowel,
        0x1734 => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Buhid codepoint's role. Consonants carry inherent 'a',
/// with virama at U+1753.
#[inline]
pub fn buhid_char_role(cp: u32) -> IndicRole {
    match cp {
        0x1743..=0x1751 => IndicRole::Consonant,
        0x1752 => IndicRole::DependentVowel,
        0x1753 => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Tagbanwa codepoint's role. Consonants carry inherent 'a',
/// with virama at U+1773.
#[inline]
pub fn tagbanwa_char_role(cp: u32) -> IndicRole {
    match cp {
        0x1763..=0x1770 => IndicRole::Consonant,
        0x1772 => IndicRole::DependentVowel,
        0x1773 => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Classify a Meetei Mayek codepoint's role. Consonants carry inherent 'a',
/// with apun iyek (virama) at U+ABED.
#[inline]
pub fn meetei_mayek_char_role(cp: u32) -> IndicRole {
    match cp {
        0xABC0..=0xABE2 => IndicRole::Consonant,
        0xABE3..=0xABEA => IndicRole::DependentVowel,
        0xABED => IndicRole::Virama,
        _ => IndicRole::None,
    }
}

/// Check if a character is Hiragana or Katakana.
/// Used for spacing: kanji→kana and kana→kanji transitions get spaces.
#[inline]
fn is_kana(ch: char) -> bool {
    let cp = ch as u32;
    ur::HIRAGANA.contains(&cp) || ur::KATAKANA.contains(&cp) || ur::KATAKANA_HALFWIDTH.contains(&cp)
}

/// Combining marks that carry **negation** rather than pronunciation (#749).
///
/// `strip_accents` removes every `Mn`, which is right for an accent and wrong for these
/// two *on a symbol*: they are the stroke through a relation, so dropping one leaves the
/// **positive** operator. `≠` became `=`, and every surface running the step emitted
/// output asserting the opposite of its input — 45 code points across eight surfaces.
const NEGATION_OVERLAYS: [char; 2] = ['\u{0338}', '\u{20D2}'];

/// True when `mark` negates `base` rather than decorating it (#749).
///
/// The base decides. All 45 composed negations decompose to a base in `Sm` (44) or `So`
/// (1) — `=`, `←`, `∃`, `⫝` — while the same `U+0338` on a *letter* is strikethrough
/// obfuscation, which `strip_obfuscation` exists to remove: `H̸a̸t̸e̸` must still come back
/// as `Hate`. A blanket exemption for the code point would have preserved both, and the
/// second is a moderation bypass.
/// Whether `b` is a base a negation overlay can outlive.
///
/// `!is_alphanumeric()` alone was the original test, on the grounds that std exposes no
/// general-category API and the 45 composed negations all sit on `Sm`/`So`. It also admits
/// every base the pipeline *deletes*, and that is the bug: the overlay is kept because it
/// has a base, the base is then stripped by a later step, and the orphan is removed on the
/// next pass. `ml_normalize("\u{0}\u{338}")` gave `"\u{338}"` and then `""` — not
/// idempotent, on 141 (base, overlay) pairs.
///
/// The failing bases do not share a category — `U+0000` (Cc), `U+0020` (Zs), `U+00A8` (Sk,
/// which NFKC-decomposes to space + diaeresis), `U+2800` (So, removed as a blank render).
/// What they share is that **none of them survives**. So the question is survival, not
/// category:
///
/// - not a control, whitespace, or noncharacter — those are stripped outright;
/// - not something that renders as nothing (#643's fillers, the Braille blank);
/// - not a compatibility form whose NFKC image *starts with* a space, which is how
///   `U+00A8` and `U+2017` lose their base without ever being stripped themselves.
fn survives_as_a_negation_base(b: char) -> bool {
    use unicode_normalization::UnicodeNormalization;
    if b.is_control() || b.is_whitespace() || crate::invisibles::is_noncharacter(b) {
        return false;
    }
    if crate::invisibles::is_invisible_filler(b)
        || crate::invisibles::is_zero_width(b)
        || crate::invisibles::is_other_default_ignorable(b)
        || crate::invisibles::is_tag(b)
    {
        return false;
    }
    // NFKC first: the base the later steps see is the decomposed one.
    matches!(b.nfkc().next(), Some(first) if !first.is_whitespace() && !first.is_control())
}

#[inline]
pub(crate) fn is_negation_of(mark: char, base: Option<char>) -> bool {
    // The base decides, and it must both be a non-letter (strikethrough obfuscation
    // targets letters, and `H\u{338}a\u{338}t\u{338}e\u{338}` must still come back as
    // `Hate`) AND survive the pipeline — see `survives_as_a_negation_base`.
    NEGATION_OVERLAYS.contains(&mark)
        && base.is_some_and(|b| !b.is_alphanumeric() && survives_as_a_negation_base(b))
}

pub(crate) fn strip_accents(text: &str) -> String {
    let mut out = String::new();
    strip_accents_into(text, &mut out);
    out
}

/// Borrowing form of [`strip_accents`](crate::api::strip_accents) (#352): returns `Cow::Borrowed` when there
/// is nothing to strip, so the no-op case (incl. all ASCII) never allocates. The scans
/// are iterator-only (no allocation).
///
/// "Nothing to strip" takes two conditions, not one. With no combining mark in the NFD
/// form the strip removes nothing, so the transform reduces to NFD then NFC, which is
/// NFC. That is the identity only when the text is already NFC. A character with a
/// singleton canonical decomposition is not: NFC maps `U+037E` GREEK QUESTION MARK to
/// `;`, `U+2126` OHM SIGN to `U+03A9`, `U+F900` to `U+8C48`. Testing the marks alone
/// returned `U+037E` unchanged when it stood alone and `;` when an unrelated accent
/// elsewhere sent the string down the owning path, so the same character folded or did
/// not depending on the rest of the string, and the bindings (which call this) disagreed
/// with Python (which called the owning path) on 1,401 inputs (`formal/bindings`, S1).
pub(crate) fn strip_accents_cow(text: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    use unicode_normalization::{is_nfc_quick, IsNormalized, UnicodeNormalization};
    if text.is_ascii()
        || (!crate::normalize::mark_runs(text).any(|run| {
            text.get(run.start..run.end)
                .unwrap_or_default()
                .nfd()
                .any(unicode_normalization::char::is_combining_mark)
        })
            // Only the borrowing path pays for this scan; `Maybe` takes the owning
            // path, which is correct for every input.
            && is_nfc_quick(text.chars()) == IsNormalized::Yes)
    {
        return Cow::Borrowed(text);
    }
    Cow::Owned(strip_accents(text))
}

/// In-place form of [`strip_accents`](crate::api::strip_accents) writing into `out` (cleared first), so
/// the pipeline can reuse one buffer across steps (#236 item 7).
pub fn strip_accents_into(text: &str, out: &mut String) {
    use unicode_normalization::UnicodeNormalization;

    out.clear();
    // ASCII has no combining marks, so NFD→strip→NFC is the identity — skip the
    // normalization passes entirely (#236 item 6, matching `_strip_accents_batch`).
    if text.is_ascii() {
        out.push_str(text);
        return;
    }

    // An explicit walk rather than `.filter()`: whether a mark is strippable depends on
    // the base it sits on (#749), which a stateless filter cannot see. A `String` rather
    // than a `Vec<char>`: the NFD walk of a long input is the hot path here, and four
    // bytes per scalar buys nothing that `str::nfc()` cannot read back.
    //
    // Only the mark runs are decomposed (`normalize::mark_runs`): the characters between
    // them are their own NFD and carry no mark, and each run starts on the base before it
    // with no overlay kept, which is where the walk over the whole NFD stood.
    let mut kept = String::with_capacity(text.len());
    let mut copied = 0;
    // `mark_runs` yields ascending, non-overlapping runs on character boundaries, so
    // every `get` below finds its slice.
    for run in crate::normalize::mark_runs(text) {
        kept.push_str(text.get(copied..run.start).unwrap_or_default());
        let mut base = run.base;
        let mut negation_kept = false;
        for ch in text.get(run.start..run.end).unwrap_or_default().nfd() {
            if unicode_normalization::char::is_combining_mark(ch) {
                // Exactly one negation overlay per base, matching `strip_zalgo_into`. A
                // relation carries a single stroke; a run of them is stacking, and this
                // walk has no cap of its own to fall back on.
                if !negation_kept && is_negation_of(ch, base) {
                    negation_kept = true;
                    kept.push(ch);
                }
            } else {
                base = Some(ch);
                negation_kept = false;
                kept.push(ch);
            }
        }
        copied = run.end;
    }
    kept.push_str(text.get(copied..).unwrap_or_default());
    crate::normalize::nfc_into(&kept, out);
}

/// Register or override a transliteration mapping for a language code (#38).
///
/// Pure Layer-1 core of the `_register_lang` shim: takes the registration gate, which
/// enforces the seal latch (see `tables::unsealed_gate`), and delegates to
/// `tables::register_lang`, which enforces the registered-language cap under it. The
/// PyO3 wrapper lives in `crate::py::transliterate`.
pub(crate) fn register_lang(
    code: &str,
    mappings: HashMap<String, String>,
) -> Result<(), crate::ErrorRepr> {
    let gate = tables::unsealed_gate("register_lang")?;
    tables::register_lang(&gate, code, mappings)
}

/// Register global pre-transliteration replacements (#38).
///
/// Pure Layer-1 core of the `_register_replacements` shim.
pub(crate) fn register_replacements(
    replacements: HashMap<String, String>,
) -> Result<(), crate::ErrorRepr> {
    let gate = tables::unsealed_gate("register_replacements")?;
    tables::register_replacements(&gate, replacements)
}

/// Remove a single global pre-transliteration replacement by key (#38).
///
/// Returns `Ok(true)` if the key was present, `Ok(false)` otherwise. Pure
/// Layer-1 core of the `_remove_replacement` shim.
pub(crate) fn remove_replacement(key: &str) -> Result<bool, crate::ErrorRepr> {
    let gate = tables::unsealed_gate("remove_replacement")?;
    tables::remove_replacement(&gate, key)
}

/// Clear all global pre-transliteration replacements (#38).
///
/// Pure Layer-1 core of the `_clear_replacements` shim.
pub(crate) fn clear_replacements() -> Result<(), crate::ErrorRepr> {
    let gate = tables::unsealed_gate("clear_replacements")?;
    tables::clear_replacements(&gate)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #477: compose-at-lookup makes the transform invariant to the input's normal
    /// form, while never *decomposing* a composition-excluded singleton.
    #[test]
    fn transliterate_compose_at_lookup_form_invariance() {
        use unicode_normalization::UnicodeNormalization;
        let t = |s: &str| {
            transliterate_impl(s, None, ErrorMode::Ignore, "", false, false, false).into_owned()
        };

        // ї (U+0457) → "yi"; its NFD is і (U+0456) + combining diaeresis (U+0308). The
        // decomposed form must romanize identically (else the base alone → "i").
        let yi = "\u{0457}";
        let yi_nfd: String = yi.nfd().collect();
        assert_ne!(yi, yi_nfd.as_str(), "ї must actually decompose");
        assert_eq!(t(yi), "yi");
        assert_eq!(t(&yi_nfd), "yi", "transliterate not form-invariant on ї");

        // Multi-mark cluster: Vietnamese ệ (U+1EC7) decomposed (e + ◌̣ + ◌̂) must reach
        // the same output as the precomposed scalar.
        let e_nfd = "e\u{0323}\u{0302}";
        assert_eq!(t(e_nfd), t("\u{1EC7}"));

        // A bare presentation form is never decomposed (the #478 regression class): raw
        // שׂ U+FB2B → "s", with no following mark to trigger a cluster.
        assert_eq!(t("\u{FB2B}"), "s");

        // #481: a composition-EXCLUDED base+mark now composes via the widening map, so the
        // decomposed form recovers the precomposed romanization. Devanagari KA U+0915 +
        // nukta U+093C → QA U+0958 → "qa" (was the degraded "ka"); shin + sin dot → "s".
        assert_eq!(t("\u{0915}\u{093C}"), "qa");
        assert_eq!(t("\u{0958}"), "qa");
        assert_eq!(t("\u{05E9}\u{05C2}"), "s");

        // #481: a composition exclusion whose precomposed scalar is *unmapped* (FORKING
        // U+2ADC = NONFORKING U+2ADD + U+0338) is gated out of the widening map, so the
        // NFKC-recovery loop cannot form. This must terminate, not stack-overflow.
        let _ = t("\u{2ADC}");
        assert_eq!(t("\u{2ADD}\u{0338}"), t("\u{2ADC}"));
    }

    /// #483: conjoining Hangul jamo (NFD) must romanize identically to the precomposed
    /// syllables (NFC). The divergence is multi-syllable — the inter-syllable space — so
    /// the test uses runs, not single syllables (`t("가")` == `t(NFD)` either way).
    #[test]
    fn transliterate_hangul_jamo_form_invariant() {
        use unicode_normalization::UnicodeNormalization;
        let t = |s: &str| {
            transliterate_impl(s, None, ErrorMode::Ignore, "", false, false, false).into_owned()
        };
        // 처리 = U+CC98 U+B9AC (LV + LV); NFD = ᄎ ᅥ ᄅ ᅵ
        for (precomposed, want) in [
            ("\u{CC98}\u{B9AC}", "cheo ri"),
            ("\u{D55C}\u{AE00}", "han geul"),
        ] {
            let nfd: String = precomposed.nfd().collect();
            assert_ne!(precomposed, nfd.as_str(), "must decompose to jamo");
            assert_eq!(t(precomposed), want);
            assert_eq!(
                t(&nfd),
                want,
                "jamo (NFD) must romanize like the precomposed run"
            );
        }
    }

    /// #479 review: composing at the boundary must not shift the byte offsets that
    /// `find_untranslatable` reports — they must stay anchored to the caller's `text`,
    /// not the internal composed buffer, even for decomposed input.
    #[test]
    fn find_untranslatable_offsets_are_in_original_text() {
        // "x" (ASCII) + і+◌̈ (decomposed ї, composes & is translatable) + 🦀 (U+1F980,
        // never translatable). The crab must be reported at its real byte offset in the
        // *original* string: 'x'(1) + 'і'(2) + '◌̈'(2) = 5.
        let s = "x\u{0456}\u{0308}\u{1F980}";
        let crab_offset = s.char_indices().last().unwrap().0;
        assert_eq!(crab_offset, 5);
        let found = find_untranslatable_impl(s, None, false, false, false);
        assert_eq!(found, vec![('\u{1F980}', crab_offset)]);
    }

    /// #240 — the single-pass strict transliteration must (a) succeed with the
    /// Ignore-mode output when everything is translatable, and (b) error on the
    /// exact first untranslatable character that `find_untranslatable_impl`
    /// reports, never running the engine twice.
    #[test]
    fn strict_single_pass_matches_reference() {
        // All-translatable input: strict succeeds with the normal output.
        assert_eq!(
            transliterate_strict("café Москва", None, false, false, false).unwrap(),
            transliterate_impl(
                "café Москва",
                None,
                ErrorMode::Ignore,
                "",
                false,
                false,
                false
            )
            .into_owned()
        );

        // Inputs containing untranslatable characters: whatever
        // `find_untranslatable_impl` reports first, strict must report identically
        // (same char and byte offset), and agree on the translatable case. U+E000
        // is in the Private Use Area — guaranteed to have no transliteration and
        // no NFKC recovery, ever — so the error branch is definitely exercised
        // (U+1F980 also reaches it: the emoji tables drive `demojize`, not
        // `transliterate`).
        let mut hit_error_branch = false;
        for s in [
            "a\u{E000}b\u{E000}",
            "café\u{E000}",
            "\u{1F980}x",
            "abc",
            "Привет",
        ] {
            let reference = find_untranslatable_impl(s, None, false, false, false)
                .into_iter()
                .next();
            match (
                transliterate_strict(s, None, false, false, false),
                reference,
            ) {
                (Err(crate::ErrorRepr::Untranslatable { ch, byte_offset }), Some((ech, eoff))) => {
                    assert_eq!(
                        (ch, byte_offset),
                        (ech, eoff),
                        "strict first-untranslatable mismatch for {s:?}"
                    );
                    hit_error_branch = true;
                }
                (Ok(_), None) => {} // both agree the whole input is translatable
                (got, exp) => panic!("strict/reference disagree for {s:?}: {got:?} vs {exp:?}"),
            }
        }
        assert!(
            hit_error_branch,
            "test never exercised the strict Error::Untranslatable branch"
        );
    }

    /// #235 item 2 — the `BLOCK_CLASS` early-exit/table path must agree with the
    /// original per-range chain for **every** scalar value. Exhaustive over the
    /// whole Unicode scalar space; the block table cannot misclassify silently.
    #[test]
    fn classify_char_matches_slow() {
        for cp in 0u32..=0x10_FFFF {
            if let Some(ch) = char::from_u32(cp) {
                assert_eq!(
                    classify_char(ch),
                    classify_char_slow(ch),
                    "classify_char disagrees with chain at U+{cp:04X}"
                );
            }
        }
    }

    /// #235 item 2 (Indic addition) — the block-dispatch `indic_char_role` must
    /// agree with the original ordered chain for every scalar value.
    #[test]
    fn indic_role_matches_chain() {
        for cp in 0u32..=0x10_FFFF {
            assert_eq!(
                indic_char_role(cp),
                indic_char_role_chain(cp),
                "indic_char_role disagrees with chain at U+{cp:04X}"
            );
        }
    }

    // #231: the conflict matrix now lives in the core. These exercise the pure
    // validator so the contract holds regardless of the (Python) binding, and
    // without needing an initialized Python interpreter in the test build.
    #[allow(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "mirrors `validate_transliterate_args`"
    )]
    fn validate(
        lang: Option<&str>,
        target: Option<&str>,
        errors: &str,
        replace_with: &str,
        strict_iso9: bool,
        gost7034: bool,
        tones: bool,
        context: bool,
    ) -> Result<(), crate::ErrorRepr> {
        validate_transliterate_args(
            lang,
            target,
            errors,
            replace_with,
            strict_iso9,
            gost7034,
            tones,
            context,
        )
    }

    fn err_msg(r: Result<(), crate::ErrorRepr>) -> String {
        r.unwrap_err().to_string()
    }

    #[test]
    fn validate_accepts_defaults() {
        assert!(validate(None, None, "replace", "[?]", false, false, false, false).is_ok());
        assert!(validate(
            Some("ru"),
            None,
            "replace",
            "[?]",
            false,
            false,
            false,
            false
        )
        .is_ok());
        // target= with every forward-only param at its default is fine.
        assert!(validate(
            None,
            Some("ru"),
            "replace",
            "[?]",
            false,
            false,
            false,
            false
        )
        .is_ok());
    }

    #[test]
    fn validate_rejects_lang_and_target() {
        let r = validate(
            Some("ru"),
            Some("ru"),
            "replace",
            "[?]",
            false,
            false,
            false,
            false,
        );
        assert!(err_msg(r).contains("'lang' and 'target' are mutually exclusive"));
    }

    #[test]
    fn validate_rejects_context_with_target() {
        let r = validate(
            None,
            Some("ar"),
            "replace",
            "[?]",
            false,
            false,
            false,
            true,
        );
        assert!(err_msg(r).contains("'context' and 'target' are mutually exclusive"));
    }

    #[test]
    fn validate_rejects_tones_with_context() {
        let r = validate(None, None, "replace", "[?]", false, false, true, true);
        assert!(err_msg(r).contains("'tones' cannot be used with 'context'"));
    }

    #[test]
    fn validate_rejects_strict_with_context() {
        let r = validate(None, None, "strict", "[?]", false, false, false, true);
        assert!(err_msg(r).contains("errors='strict' cannot be used with 'context'"));
    }

    #[test]
    fn validate_rejects_forward_only_with_target_sorted() {
        // tones + gost7034 + errors set alongside target: names rendered sorted.
        let r = validate(None, Some("ru"), "ignore", "[?]", false, true, true, false);
        let msg = err_msg(r);
        assert!(msg.contains(
            "forward-only parameters (errors, gost7034, tones) cannot be used with 'target'"
        ));
    }

    #[test]
    fn validate_rejects_replace_with_override_with_target() {
        let r = validate(None, Some("ru"), "replace", "X", false, false, false, false);
        assert!(err_msg(r)
            .contains("forward-only parameters (replace_with) cannot be used with 'target'"));
    }

    #[test]
    fn test_ascii_passthrough() {
        let result = transliterate_impl(
            "hello",
            None,
            ErrorMode::Replace,
            "[?]",
            false,
            false,
            false,
        );
        assert_eq!(result, "hello");
    }

    #[test]
    fn test_is_ascii() {
        assert!("hello".is_ascii());
        assert!(!"héllo".is_ascii());
    }

    mod proptest_properties {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(1000))]

            /// With ErrorMode::Ignore, output is always pure ASCII.
            #[test]
            fn transliterate_ignore_is_ascii(s in "\\PC*") {
                let result = transliterate_impl(&s, None, ErrorMode::Ignore, "", false, false, false);
                prop_assert!(
                    result.is_ascii(),
                    "Non-ASCII in Ignore output: {:?}",
                    result.chars().filter(|c: &char| !c.is_ascii()).collect::<Vec<_>>()
                );
            }

            /// `Preserve` never yields less text than `Ignore`.
            ///
            /// This used to assert `Preserve` output is simply non-empty, which held
            /// only because `Preserve` excepted itself from the table's empty mappings
            /// — the #602 bug. It could not have been true in general anyway: a string
            /// of nothing but empty-mapped characters (`"\u{044C}"`) legitimately
            /// transliterates to nothing, which is why the generator had to exclude
            /// `\p{M}` before.
            ///
            /// The invariant that actually defines the mode is comparative. `Ignore`
            /// drops both the unmapped and the empty-mapped; `Preserve` differs only in
            /// keeping the unmapped verbatim. So its output can never be shorter, and
            /// no generator exclusions are needed to say so.
            #[test]
            fn transliterate_preserve_keeps_at_least_as_much_as_ignore(s in "\\PC{1,50}") {
                let preserve = transliterate_impl(&s, None, ErrorMode::Preserve, "", false, false, false);
                let ignore = transliterate_impl(&s, None, ErrorMode::Ignore, "", false, false, false);
                prop_assert!(
                    preserve.chars().count() >= ignore.chars().count(),
                    "preserve {preserve:?} shorter than ignore {ignore:?} for {s:?}"
                );
            }

            /// strip_accents is idempotent.
            #[test]
            fn strip_accents_idempotent(s in "\\PC*") {
                let once = strip_accents(&s);
                let twice = strip_accents(&once);
                prop_assert_eq!(&once, &twice);
            }

            /// strip_accents output is always NFC (docstring: NFD → filter → NFC).
            #[test]
            fn strip_accents_output_is_nfc(s in "\\PC*") {
                let result = strip_accents(&s);
                prop_assert!(
                    unicode_normalization::is_nfc(&result),
                    "strip_accents output not NFC"
                );
            }

            /// ASCII input passes through transliterate unchanged.
            #[test]
            fn transliterate_ascii_passthrough(s in "[a-zA-Z0-9 ]{0,100}") {
                let result = transliterate_impl(&s, None, ErrorMode::Replace, "[?]", false, false, false);
                prop_assert_eq!(&result, &s);
            }

            /// `transliterate_append` adds exactly what `transliterate_impl` returns, after
            /// whatever `out` already held. The alphabet reaches each path that writes
            /// `out` in an unusual way: a mark or a leading jamo makes the run start over on
            /// composed text, a virama after a consonant takes back the consonant's `a`, an
            /// unmapped character goes to the error mode, and an ideograph after a letter
            /// adds a space. The prefix ends in a letter and an `a`, so a run that read or
            /// cut back the text before it would show here.
            #[test]
            fn transliterate_append_adds_what_transliterate_returns(
                prefix in prop::sample::select(vec!["", "ka", "北京", "x\u{0915}"]),
                s in proptest::collection::vec(
                    prop_oneof![
                        3 => prop::sample::select(
                            "Москва ко\u{0301}т कि\u{094D}षा 北京 서울 \u{1100}\u{1161} ǅ ① \u{E000} \u{0378}é a"
                                .chars()
                                .collect::<Vec<_>>(),
                        ),
                        1 => any::<char>(),
                    ],
                    0..24,
                ).prop_map(|cs| cs.into_iter().collect::<String>()),
                lang in prop::sample::select(vec![None, Some("ru"), Some("hi"), Some("ja"), Some("auto")]),
                mode in prop::sample::select(vec![ErrorMode::Preserve, ErrorMode::Ignore, ErrorMode::Replace]),
            ) {
                let mut got = prefix.to_owned();
                transliterate_append(&s, lang, mode, "[?]", &mut got);
                let want = format!(
                    "{prefix}{}",
                    transliterate_impl(&s, lang, mode, "[?]", false, false, false)
                );
                prop_assert_eq!(got, want, "{:?} under {:?} {:?}", s, lang, mode);
            }
        }
    }
}
