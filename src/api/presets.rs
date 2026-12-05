//! Layer 2 (part of [`crate::api`]) — the precompiled pipeline presets and the
//! named-policy-profile registry.

use std::borrow::Cow;

use crate::Error;

// ── Precompiled pipeline presets ──────────────────────────────────────────────

/// Canonicalize untrusted text so that lookalike and invisible-character variants compare
/// equal; choose it to match a username or other identifier at login.
///
/// Fallible only through the confusables stage, whose target script is fixed internally,
/// so in practice this never errors; the [`Result`] keeps the surface uniform with the
/// other key/clean presets.
///
/// The name describes the mechanism (Unicode canonicalization for matching), not
/// a safety guarantee: this is **not** an output sanitizer — encode at the sink.
///
/// **Two steps introduce ASCII, not one** (#719). The leading NFKC is the obvious one;
/// the confusable fold is the second and reaches characters NFKC leaves alone. `U+2236
/// RATIO` has no decomposition at all and becomes `:`, `U+2044 FRACTION SLASH` becomes
/// `/`, `U+2216 SET MINUS` becomes `\`. 232 code points reach ASCII by the fold alone, 76
/// of them producing one of `: = % & ? # / \`. So a string that carried no delimiter can
/// leave here carrying one — encode at the sink.
///
/// `inspect_anomalies` reports it as `confusable` — when the word also carries an ASCII
/// letter, which is #633's gate and what keeps `Привет` from firing. A delimiter-only
/// string such as `\u{2236}\u{2236}\u{2236}` folds to `:::` and is not reported.
///
/// **Scoped to identifiers, not body text** (#624). The confusable fold runs
/// toward Latin, so it rewrites non-Latin text that has a Latin lookalike: Arabic
/// alef becomes `l`, Hebrew yod becomes `'`, `Ελληνικά` comes back as `Eλλnvikά`.
/// It also removes `U+200C`, which Persian orthography requires. Nothing flags
/// this first, because ordinary Persian is not an anomaly. See `docs/limitations.md`.
///
/// # Steps
///
/// 1. Resolve deletions.
/// 2. NFKC.
/// 3. Strip bidi and format controls.
/// 4. Strip the invisible classes.
/// 5. Strip control characters.
/// 6. Strip zero-width characters.
/// 7. Collapse whitespace.
/// 8. Drop repeated marks.
/// 9. Cap combining marks at 3 (anti-zalgo).
/// 10. NFC.
/// 11. Fold confusables and recompose to NFC, repeated to a fixed point.
/// 12. Drop repeated marks.
/// 13. Cap combining marks again.
///
/// The fold is iterated with NFC so the TR39 skeleton is normalization-stable and the
/// preset is idempotent.
#[inline]
pub fn canonicalize(text: &str) -> Result<Cow<'_, str>, Error> {
    crate::presets::canonicalize(text).map_err(Error::from)
}

/// Deprecated alias for [`canonicalize`]. Renamed in 0.11 because the `*_clean`
/// name overpromised safety (see `THREAT_MODEL.md`); removed in 1.0.
///
/// # Errors
/// Propagates [`canonicalize`]'s error.
#[deprecated(since = "0.11.0", note = "renamed to `canonicalize`; removed in 1.0")]
#[inline]
pub fn security_clean(text: &str) -> Result<Cow<'_, str>, Error> {
    canonicalize(text)
}

/// Normalize text for a language model or tokenizer: strip accents, fold case and name
/// emoji by default, and transliterate when given a language.
///
/// `lang` selects the transliteration table (`None` skips transliteration).
/// `emoji_style` is `"cldr"` (expand emoji to CLDR short names) or `"none"`
/// (leave emoji as-is). Fails ([`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument))
/// on an unknown `lang` or an unsupported `emoji_style`.
///
/// # Case
/// `fold_case` (`true` for the historical behaviour) controls the fold step only;
/// every other stage runs either way. Pass `false` when the downstream model is
/// **cased** — case folding is destructive and cannot be undone downstream, and an
/// uncased evaluation harness cannot measure what it costs. This is the one preset
/// where folding is a side effect rather than the purpose: `catalog_key`,
/// `search_key`, and `sort_key` fold because a key must collide, so they have no
/// such switch.
///
/// Note `fold_case=false` is not "preserve the input's case" — `strip_accents`
/// still runs, so `José` becomes `Jose`, keeping the capital. Reach for
/// [`normalize_confusables`](crate::api::normalize_confusables) if diacritics must
/// survive too.
///
/// ```
/// use disarm::api::ml_normalize;
/// assert_eq!(ml_normalize("José Martínez", None, "cldr", true).unwrap(), "jose martinez");
/// assert_eq!(ml_normalize("José Martínez", None, "cldr", false).unwrap(), "Jose Martinez");
/// ```
///
/// # Steps
///
/// 1. Resolve deletions.
/// 2. NFKC.
/// 3. Name emoji, when `emoji_style` is `"cldr"`.
/// 4. Transliterate, when `lang` is given.
/// 5. Strip accents.
/// 6. Name emoji again.
/// 7. Fold case, when `fold_case` is `true`.
/// 8. Strip control characters.
/// 9. Strip zero-width characters.
/// 10. Collapse whitespace.
/// 11. NFC.
#[inline]
pub fn ml_normalize<'a>(
    text: &'a str,
    lang: Option<&str>,
    emoji_style: &str,
    fold_case: bool,
) -> Result<Cow<'a, str>, Error> {
    crate::presets::ml_normalize(text, lang, emoji_style, fold_case).map_err(Error::from)
}

/// Build a catalog deduplication key that romanizes, strips accents and folds case and
/// confusables, so variant spellings of one record share a key.
///
/// `strict_iso9` selects the ISO 9:1995 Cyrillic scheme. Fails
/// ([`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument)) on an unknown `lang`.
///
/// # Steps
///
/// 1. Resolve deletions.
/// 2. NFKC.
/// 3. Strip bidi controls.
/// 4. Strip the invisible classes.
/// 5. Fold case.
/// 6. Transliterate, fold confusables and strip accents, repeated to a fixed point.
/// 7. Fold case.
/// 8. Strip control characters.
/// 9. Strip zero-width characters.
/// 10. Collapse whitespace.
/// 11. NFC.
///
/// # Stability
/// A patch release never changes this function's output; a minor release may,
/// and is a possible reindex event (#644). Read a minor's *Upgrade notes* before
/// deploying it against stored keys. The contract, and what has moved so far, is
/// in `docs/RUST_API.md` under *Key stability*.
#[inline]
pub fn catalog_key<'a>(
    text: &'a str,
    lang: Option<&str>,
    strict_iso9: bool,
) -> Result<Cow<'a, str>, Error> {
    crate::presets::catalog_key(text, lang, strict_iso9).map_err(Error::from)
}

/// Build a search index key that romanizes, strips accents and folds case, so a query
/// matches across scripts and accents, without a confusable fold.
///
/// Fails ([`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument)) on an unknown
/// `lang`.
///
/// # Steps
///
/// 1. Resolve deletions.
/// 2. NFKC.
/// 3. Strip bidi controls.
/// 4. Strip the invisible classes.
/// 5. Fold case.
/// 6. Transliterate.
/// 7. Strip accents.
/// 8. Fold case.
/// 9. Strip control characters.
/// 10. Strip zero-width characters.
/// 11. Collapse whitespace.
/// 12. NFC.
///
/// # Stability
/// A patch release never changes this function's output; a minor release may,
/// and is a possible reindex event (#644). Read a minor's *Upgrade notes* before
/// deploying it against stored keys. The contract, and what has moved so far, is
/// in `docs/RUST_API.md` under *Key stability*.
#[inline]
pub fn search_key<'a>(text: &'a str, lang: Option<&str>) -> Result<Cow<'a, str>, Error> {
    crate::presets::search_key(text, lang).map_err(Error::from)
}

/// Build a collation key that romanizes non-Latin scripts and folds case but keeps
/// accented Latin letters, so sorted text orders correctly.
///
/// Fails ([`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument)) on an unknown
/// `lang`.
///
/// # Steps
///
/// 1. Resolve deletions.
/// 2. NFKC.
/// 3. Strip bidi controls.
/// 4. Strip the invisible classes.
/// 5. Fold case.
/// 6. Transliterate the non-Latin scripts.
/// 7. Fold case.
/// 8. Strip control characters.
/// 9. Strip zero-width characters.
/// 10. Collapse whitespace.
/// 11. Drop repeated marks.
/// 12. Cap combining marks at 3 (anti-zalgo).
/// 13. NFC.
///
/// # Stability
/// A patch release never changes this function's output; a minor release may,
/// and is a possible reindex event (#644). Read a minor's *Upgrade notes* before
/// deploying it against stored keys. The contract, and what has moved so far, is
/// in `docs/RUST_API.md` under *Key stability*.
#[inline]
pub fn sort_key<'a>(text: &'a str, lang: Option<&str>) -> Result<Cow<'a, str>, Error> {
    crate::presets::sort_key(text, lang).map_err(Error::from)
}

/// Remove bidi controls and invisible characters from user content before it is displayed,
/// keeping its letters, accents and case.
///
/// Infallible. Visual hygiene only — **not** markup-safe; still escape at the output layer.
///
/// # Steps
///
/// 1. Strip bidi and format controls.
/// 2. Strip the invisible classes, under the rendering policy.
/// 3. Strip control characters.
/// 4. Strip zero-width characters.
/// 5. Collapse whitespace.
#[must_use]
#[inline]
pub fn strip_format(text: &str) -> Cow<'_, str> {
    crate::presets::strip_format(text)
}

/// Deprecated alias for [`strip_format`]. Renamed in 0.11 because `display_clean`
/// implied markup-safety it does not provide (see `THREAT_MODEL.md`); removed in 1.0.
#[deprecated(since = "0.11.0", note = "renamed to `strip_format`; removed in 1.0")]
#[must_use]
#[inline]
pub fn display_clean(text: &str) -> Cow<'_, str> {
    strip_format(text)
}

/// Strip bidirectional override and formatting characters (UAX #9 §3.3.2 plus the
/// soft hyphen and deprecated/interlinear format controls). A composable primitive
/// shared by the security/key presets. Infallible.
///
/// **Keeps the logical order.** A pure filter: the controls are deleted, the code-point
/// order is untouched. The result is the order the bytes are in, not the order a reader
/// saw — `RLO + "paypal".reverse() + PDF` renders as `paypal` and comes back as `lapyap`.
///
/// Correct for a compiler, a filesystem or an identifier comparison, which read logical
/// order (the Trojan Source direction, CVE-2021-42574). Wrong for a search index, an NLP
/// model or content moderation, which want what was displayed. No surface here returns
/// display order; the reasoning is in `docs/limitations.md` (#740).
#[must_use]
pub fn strip_bidi(text: &str) -> String {
    crate::presets::strip_bidi(text)
}

/// Canonicalize untrusted input before it is stored or used as a key, also removing
/// combining marks of a script other than their base's.
///
/// Unicode hygiene with no transliteration step. The confusable fold still rewrites
/// individual non-Latin letters.
///
/// Not an output sanitizer (no HTML/JS/SQL escaping). Fallible only through the
/// fixed-target confusables stage; the [`Result`] keeps the surface uniform.
///
/// **Scoped to identifiers, not body text** (#624). The confusable fold runs
/// toward Latin, so it rewrites non-Latin text that has a Latin lookalike: Arabic
/// alef becomes `l`, Hebrew yod becomes `'`, `Ελληνικά` comes back as `Eλλnvikά`.
/// It also removes `U+200C`, which Persian orthography requires. Nothing flags
/// this first, because ordinary Persian is not an anomaly. See `docs/limitations.md`.
///
/// # Steps
///
/// 1. Resolve deletions.
/// 2. NFKC.
/// 3. Strip bidi and format controls.
/// 4. Strip zero-width characters.
/// 5. Strip control characters.
/// 6. Strip the invisible classes.
/// 7. Fold confusables and NFC, then strip cross-script marks, repeated to a fixed point.
/// 8. Drop repeated marks.
/// 9. Cap combining marks (anti-zalgo).
/// 10. Collapse whitespace.
/// 11. NFC.
///
/// The invisibles are stripped before the zalgo cap so they cannot split a mark run, the
/// cap follows the mark strip for the same reason, and the final NFC recomposes any
/// base+mark left adjacent, which keeps the preset idempotent.
#[inline]
pub fn canonicalize_strict(text: &str) -> Result<Cow<'_, str>, Error> {
    crate::presets::canonicalize_strict(text).map_err(Error::from)
}

/// Deprecated alias for [`canonicalize_strict`]. Renamed in 0.11 (the old name
/// conceded itself a relic in `THREAT_MODEL.md`); removed in 1.0.
///
/// # Errors
/// Propagates [`canonicalize_strict`]'s error.
#[deprecated(
    since = "0.11.0",
    note = "renamed to `canonicalize_strict`; removed in 1.0"
)]
#[inline]
pub fn normalize_user_input(text: &str) -> Result<Cow<'_, str>, Error> {
    canonicalize_strict(text)
}

/// Remove as much obfuscation as possible, every accent and combining mark included, to
/// match adversarial text against a blocklist or moderation filter.
///
/// Preserves case; does not transliterate, and leaves emoji where they stand.
///
/// Fallible only through the fixed-target confusables stage; the [`Result`] keeps
/// the surface uniform.
///
/// **Scoped to identifiers, not body text** (#624), and the most destructive of
/// the presets for it. The mark strip takes Indic vowel signs along with Latin
/// accents — both are category `Mn`, but in an Indic script the mark carries the
/// vowel, so `বাংলা` becomes `বল`, which is not a word. The confusable fold then
/// rewrites non-Latin text that has a Latin lookalike: Arabic alef becomes `l`,
/// Hebrew yod becomes `'`, `Ελληνικά` comes back as `Eλλnvikά`. `U+200C`, which
/// Persian orthography requires, goes too. Nothing flags any of it first, because
/// ordinary Bengali is not an anomaly. See `docs/limitations.md`.
///
/// # Steps
///
/// 1. Resolve deletions.
/// 2. NFKC.
/// 3. Strip all combining marks.
/// 4. Strip bidi controls.
/// 5. Strip zero-width characters.
/// 6. Strip the invisible classes.
/// 7. Fold confusables.
/// 8. Strip accents.
/// 9. Strip control characters.
/// 10. Collapse whitespace.
/// 11. NFC.
#[inline]
pub fn strip_obfuscation(text: &str) -> Result<Cow<'_, str>, Error> {
    crate::presets::strip_obfuscation(text).map_err(Error::from)
}

// ── Named policy profiles ─────────────────────────────────────────────────────

/// Sorted names of the available named policy profiles (the registry that the
/// `get_pipeline` Python entrypoint builds from).
///
/// The stateful pipeline builder itself (`_TextPipeline`) stays binding-only for
/// now — exposing it as a pure crates.io type is deferred (see the module-level
/// `src/pipeline.rs` `Pipeline` core), so this read-only registry view is the
/// pipeline surface Layer 2 exposes. Infallible.
#[must_use]
pub fn list_profiles() -> Vec<String> {
    crate::pipeline::profile_names()
}

/// A reusable, read-only handle to a named policy-profile pipeline (#404).
///
/// Built with [`get_pipeline`] from one of the profiles in [`list_profiles`],
/// then applied to any number of inputs via [`Pipeline::process`]. This is the
/// pure crates.io counterpart to the binding-only stateful builder
/// (`_TextPipeline`): a precompiled, immutable handle the Node/Ruby bindings can
/// wrap as a reusable object (mirroring the `Lexicon` handle), not a mutable
/// pipeline builder.
///
/// ```
/// use disarm::api::get_pipeline;
/// let pipe = get_pipeline("search_index").unwrap();
/// assert_eq!(pipe.process("Café").unwrap(), "cafe");
/// ```
#[derive(Debug, Clone)]
pub struct Pipeline {
    inner: crate::pipeline::Pipeline,
}

impl Pipeline {
    /// Run the named pipeline over `text`.
    ///
    /// A profile runs its steps again until the output stops changing (bounded), so
    /// `process(process(x)) == process(x)`. One pass was not always enough: the mark strip
    /// runs before the confusable fold, and the control and zero-width strips after the
    /// normalization, so `llm_guardrail` returned a negation overlay on a letter the next
    /// call removed (Findings 3 and 4 of the Lean model in `formal/lean/Presets`). Text a
    /// first pass leaves unchanged costs one pass.
    ///
    /// # Errors
    /// Propagates the pipeline's error (a profile's steps are validated at
    /// [`get_pipeline`] time, so in practice `process` does not error; the
    /// [`Result`] keeps the surface uniform).
    pub fn process(&self, text: &str) -> Result<String, Error> {
        self.inner.process(text).map_err(Error::from)
    }

    /// What this profile is for, in one sentence — or `None` for a pipeline that was not
    /// built from a named profile (#860).
    ///
    /// [`list_profiles`] returns names and the step list says what a profile *does*;
    /// neither says what it is *for*, which made the profiles the one part of the surface
    /// a reader could not evaluate without leaving the REPL. It matters most where two
    /// profiles look alike and are not — `rag_ingest` recovers by transliteration and
    /// `llm_guardrail` by folding homoglyphs, so choosing wrong fails silently and in the
    /// unsafe direction.
    ///
    /// ```
    /// use disarm::api::get_pipeline;
    /// let guard = get_pipeline("llm_guardrail").unwrap();
    /// assert!(guard.purpose().unwrap().contains("before it reaches a model prompt"));
    /// ```
    #[must_use]
    pub fn purpose(&self) -> Option<&'static str> {
        self.inner.purpose()
    }

    /// Fix the digit policy the profile's confusable passes fold under (#646).
    ///
    /// A profile is a resolved pipeline and [`Pipeline::process`] takes text and nothing
    /// else, so the policy is chosen here, before any text arrives — the position
    /// `digit_policy` holds on [`skeleton_key`]. The default reproduces the profile byte
    /// for byte, and the setting is visible in the steps only when it is not the default.
    ///
    /// ```
    /// use disarm::api::{get_pipeline, DigitPolicy};
    /// // U+0A66 GURMUKHI ZERO standing in for "o": read as the digit it means by
    /// // default, as the letter it resembles under TR39.
    /// let guard = get_pipeline("llm_guardrail").unwrap();
    /// assert_eq!(guard.process("g੦ogle").unwrap(), "g0ogle");
    /// let guard = guard.with_digit_policy(DigitPolicy::Tr39).unwrap();
    /// assert_eq!(guard.process("g੦ogle").unwrap(), "google");
    /// ```
    ///
    /// # Errors
    ///
    /// [`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument) if the profile has no confusables
    /// step and `digit_policy` is not the default. `rag_ingest` recovers by
    /// transliteration, not by a fold, so a policy on it would never run — it is refused
    /// rather than accepted and ignored.
    pub fn with_digit_policy(self, digit_policy: crate::api::DigitPolicy) -> Result<Self, Error> {
        let policy = crate::confusables::DigitPolicy::from(digit_policy);
        Ok(Self {
            inner: self.inner.with_digit_policy(policy).map_err(Error::from)?,
        })
    }
}

/// [`canonicalize`] under `digit_policy` (#896).
///
/// The six key builders take the policy the way [`skeleton_key`] does: fixed at the call,
/// before any text is read. Under [`DigitPolicy::Numeric`](crate::api::DigitPolicy::Numeric) the
/// output is byte-identical to [`canonicalize`]; under `Tr39` a confusable digit is read
/// as the letter it resembles, on the raw text and again in the builder's own fold; under
/// `Preserve` a non-Latin numeral keeps its script.
///
/// # Errors
///
/// Propagates the builder's error.
pub fn canonicalize_with(
    text: &str,
    digit_policy: crate::api::DigitPolicy,
) -> Result<Cow<'_, str>, Error> {
    crate::presets::canonicalize_with(text, digit_policy.into()).map_err(Error::from)
}

/// [`canonicalize_strict`] under `digit_policy` (#896). See [`canonicalize_with`].
///
/// # Errors
///
/// Propagates the builder's error.
pub fn canonicalize_strict_with(
    text: &str,
    digit_policy: crate::api::DigitPolicy,
) -> Result<Cow<'_, str>, Error> {
    crate::presets::canonicalize_strict_with(text, digit_policy.into()).map_err(Error::from)
}

/// [`strip_obfuscation`] under `digit_policy` (#896). See [`canonicalize_with`].
///
/// # Errors
///
/// Propagates the builder's error.
pub fn strip_obfuscation_with(
    text: &str,
    digit_policy: crate::api::DigitPolicy,
) -> Result<Cow<'_, str>, Error> {
    crate::presets::strip_obfuscation_with(text, digit_policy.into()).map_err(Error::from)
}

/// [`search_key`] under `digit_policy` (#896). See [`canonicalize_with`]. This builder
/// has no fold of its own, so the policy's whole reach is the fold on the raw text — and
/// under `Tr39` or `Preserve` that fold is the **whole** confusable table, not only its
/// digit rows: a Cyrillic spelling of `paypal` keys as `paypal` rather than `raural`,
/// and `|`, `"` and `` ` `` are rewritten. The case fold and transliteration then make
/// new sources the fold did not see, so under those policies the builder runs to a fixed
/// point; under `Numeric` it runs once, as [`search_key`] does.
///
/// # Errors
///
/// Propagates the builder's error.
pub fn search_key_with<'a>(
    text: &'a str,
    lang: Option<&str>,
    digit_policy: crate::api::DigitPolicy,
) -> Result<Cow<'a, str>, Error> {
    crate::presets::search_key_with(text, lang, digit_policy.into()).map_err(Error::from)
}

/// [`sort_key`] under `digit_policy` (#896). See [`search_key_with`]: the same whole-table
/// fold on the raw text, and the same fixed point under a non-default policy.
///
/// # Errors
///
/// Propagates the builder's error.
pub fn sort_key_with<'a>(
    text: &'a str,
    lang: Option<&str>,
    digit_policy: crate::api::DigitPolicy,
) -> Result<Cow<'a, str>, Error> {
    crate::presets::sort_key_with(text, lang, digit_policy.into()).map_err(Error::from)
}

/// [`catalog_key`] under `digit_policy` (#896). See [`canonicalize_with`]. The fold on
/// the raw text runs before transliteration consumes the non-Latin digit it exists to read.
/// Under `Tr39` or `Preserve` it is the whole confusable table, so a homoglyph the default
/// romanizes is folded first: a Cyrillic spelling of `paypal` keys as `paypal` rather
/// than `raural`.
///
/// # Errors
///
/// Propagates the builder's error.
pub fn catalog_key_with<'a>(
    text: &'a str,
    lang: Option<&str>,
    strict_iso9: bool,
    digit_policy: crate::api::DigitPolicy,
) -> Result<Cow<'a, str>, Error> {
    crate::presets::catalog_key_with(text, lang, strict_iso9, digit_policy.into())
        .map_err(Error::from)
}

/// Build a spoof key that visually confusable identifiers share, to reject a new name that
/// imitates an existing one; never display it.
///
/// The TR39 identifier skeleton, plus the two prototype classes disarm's table keeps apart.
/// Its only job is to make two confusable identifiers collide.
///
/// TR39 puts `I`, `l` and `1` in one equivalence class and `O`/`0` in another. disarm's
/// table stops short of both — every member of the capital-I family folds to `I` and stops
/// there — so `paypaI` survives every other surface intact.
///
/// # Why it is a builder and not a flag
///
/// The letter half costs six collision groups in the 235,976 entries of
/// `/usr/share/dict/words`, of which `Ione`/`lone` is the only ordinary-word merge. That
/// price holds **only on cased text**: after a case fold, `I ≡ l` becomes `i ≡ l` and the
/// same class costs 264 groups of ordinary vocabulary — `boiling`/`bolling`, `doit`/`dolt`,
/// `ail`/`all`. A factor of 44.
///
/// No existing key builder offers that position. [`catalog_key`] folds case at step 5 and
/// reaches its confusable step at step 6, and the two cannot be swapped: fold-before-
/// transliterate is required for idempotency (#419).
///
/// # `digit_policy`
///
/// `"numeric"` (the default elsewhere in the library) applies the letter half only.
/// `"tr39"` adds the digit half — `1 ≡ l` and `0 ≡ O` — which is what an identifier
/// skeleton wants and what a deduplication key must not have: `SKU-100`, `SKU-1O0`,
/// `SKU-IOO` and `SKU-l00` all become one key, as do `v1.0.1`, `vI.O.I` and `vl.o.l`.
///
/// # Steps
///
/// 1. Resolve deletions.
/// 2. Strip bidi controls.
/// 3. Strip the invisible classes.
/// 4. Strip control characters.
/// 5. Strip zero-width characters.
/// 6. NFKC.
/// 7. Fold confusables.
/// 8. Fold the prototype classes.
/// 9. Fold case, fold confusables and apply NFKC, repeated to a fixed point.
/// 10. Collapse whitespace.
///
/// # Errors
///
/// [`Error`] if `digit_policy` is not `"numeric"`, `"tr39"` or `"preserve"`.
pub fn skeleton_key(
    text: &str,
    digit_policy: crate::api::DigitPolicy,
) -> Result<Cow<'_, str>, Error> {
    crate::presets::skeleton_key(text, digit_policy.as_str()).map_err(Error::from)
}

/// Whether `text` is already its own canonical form under `preset` (#730).
///
/// disarm's surfaces are all *generation path*: text in, normalized text out. This is the
/// *verification path* counterpart — the question a caller asks about bytes that arrive
/// already bound, where silently recomputing the canonical form lets the second
/// representation keep circulating and defends only the comparison, not the stored value.
///
/// **[`crate::api::has_anomalies`] is not this predicate**, and the difference is not
/// small. Measured over every assigned code point, 142,760 of them (5,292 excluding the
/// Private Use Area) are reported clean by the detector and are *not* their own canonical
/// form — CJK compatibility ideographs, Arabic presentation forms, Kangxi radicals,
/// fullwidth and halfwidth forms. Zero go the other way. A caller who writes "reject if `has_anomalies`,
/// otherwise take the bytes" admits every one of them.
///
/// Making the detector fire on those is the wrong fix and would undo #633: `ＮＨＫ` is how
/// a Japanese broadcaster is written, and a detector that reports it is one a caller
/// switches off. Two questions, two answers.
///
/// Equivalent to `preset(text) == text` and defined by that, but it does not build the
/// normalized copy to answer a boolean: the pipeline's `Guard::Inert` classification
/// returns a borrowed `Cow` without running any step, which is the common case on the hot
/// path, and nothing crosses an FFI boundary either way.
///
/// `preset` accepts any name in the preset registry or any profile from
/// [`crate::api::list_profiles`].
///
/// # Errors
///
/// [`Error`] if `preset` names neither a preset nor a profile, or if the underlying
/// preset itself errors.
pub fn is_canonical(text: &str, preset: &str) -> Result<bool, Error> {
    crate::presets::is_canonical(text, preset).map_err(Error::from)
}

/// Build the reusable [`Pipeline`] handle for a named policy profile (#404).
///
/// `profile` is one of the names returned by [`list_profiles`]. Fails
/// ([`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument)) on an unknown profile,
/// naming the offending value and the available profiles.
///
/// # Errors
/// Returns an [`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument) error if
/// `profile` is not a known profile name.
pub fn get_pipeline(profile: &str) -> Result<Pipeline, Error> {
    match crate::pipeline::get_pipeline(profile).map_err(Error::from)? {
        Some(inner) => Ok(Pipeline { inner }),
        None => Err(Error::from(crate::ErrorRepr::UnknownProfile {
            got: profile.to_owned(),
            available: crate::pipeline::profile_names().join(", "),
        })),
    }
}
