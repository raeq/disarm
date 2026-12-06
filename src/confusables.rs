//! Layer 1 (pure-Rust core): TR39 confusable folding. No pyo3.
//!
//! The PyO3 shims for these functions live in `src/py/confusables.rs`; the
//! idiomatic crates.io surface is `crate::api::{normalize_confusables,
//! is_confusable}`. This module is the algorithm, returning the native
//! [`crate::ErrorRepr`] (never a `PyErr`).
//!
//! These fns are `pub(crate)` while [`crate::ErrorRepr`] is `pub(crate)` (avoiding a
//! private-in-public leak). They are promoted to `pub` together with the opaque
//! public `Error` in the first fallible-module extraction sub-PR (#38).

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

use crate::tables;
/// Whether a *detection* should ignore `ch`: printable ASCII that is not a letter the
/// target's table can fold (#957).
///
/// `"` (U+0022), `` ` `` (U+0060) and `|` (U+007C) are TR39 confusable **sources**, and
/// the latin table folded them to `''`, `'` and `l` until #1236 moved them to
/// `skeleton_key`. While it did, `is_confusable` returned `true` for any quoted sentence or
/// JSON document. Measured over this repository's own prose: 588 of 1,342 pure-ASCII lines.
/// The rule covers all printable punctuation, symbols and digits rather than those three
/// code points, so a row added to a table later cannot quietly turn ordinary punctuation
/// into a detection. The hebrew and arabic tables map 13 such sources between them.
///
/// ASCII **letters** are the exception, under `letters_detect`. The cyrillic, hebrew and
/// arabic tables fold 44 of them (Latin `o` to Cyrillic `о`), and a Latin `o` in a
/// Cyrillic word is exactly the spoof those targets exist to catch; skipping it made the
/// fold and the detectors disagree on the characters that matter most there. The latin
/// table holds no ASCII source, so under it the whole printable range is still skipped,
/// and ASCII text keeps its fast path. `ascii_letters_are_detections_and_ascii_punctuation_is_not`
/// in the tests below sweeps U+0021–U+007E under every target to hold both halves.
///
/// **This is not the ASCII fast path #252 O6.1 rejected.** That one would have skipped
/// ASCII in `normalize_confusables`, which the non-latin targets still rewrite.
///
/// Tested before the table probe rather than after, so ASCII text — the common case for a
/// screen — pays a range check instead of a PHF lookup per character.
#[inline]
fn skipped_by_detection(ch: char, letters_detect: bool) -> bool {
    ch.is_ascii_graphic() && !(letters_detect && ch.is_ascii_alphabetic())
}

/// Whether an ASCII letter can be a detection under `target_script`: every table but the
/// latin one maps some ([`skipped_by_detection`]).
fn ascii_letters_detect(target_script: &str) -> bool {
    target_script != "latin"
}

/// The three digit policies, as a type rather than a string (#646 §2).
///
/// `digit_policy` was a `&str` on one public function and nowhere else, so
/// `Step::Confusables` could not carry it and no preset could express the setting. As a
/// `Copy` enum it lives on the step, which is where the decision in
/// `docs/architecture/prototype-policy.md` §3 puts it: the policy is a property of the
/// fold, not of one function's signature.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DigitPolicy {
    /// disarm's reading: a non-Latin digit folds to the ASCII digit, so a number in
    /// running prose stays a number. The default, and what every preset used before the
    /// step could express anything else.
    Numeric,
    /// Upstream TR39's: most non-Latin digits fold to a Latin letter (Devanagari zero →
    /// `o`). Correct for an identifier skeleton, ruinous for a field carrying a number.
    Tr39,
    /// Leave the numeral in its own script (#648).
    Preserve,
}

/// Safety bound on the confusables fixed-point loop, shared by the owned and borrowing
/// forms. Far above the observed maximum. A loop that uses it up while the text is still
/// changing returns [`crate::ErrorRepr::FoldDidNotConverge`], never its last iterate.
const MAX_CONFUSABLE_PASSES: usize = 8;

/// The pass budget of one fixed-point loop over the fold: `cap`, unless a test on this
/// thread has set a smaller one ([`with_pass_budget`]) to reach the error path.
///
/// Every such loop, here, in the presets and in the pipeline, reads its budget through
/// this, so a test can exhaust each of them with input a real budget settles.
#[inline]
pub(crate) fn pass_budget(cap: usize) -> usize {
    #[cfg(test)]
    if let Some(budget) = TEST_PASS_BUDGET.with(std::cell::Cell::get) {
        return budget;
    }
    cap
}

#[cfg(test)]
thread_local! {
    static TEST_PASS_BUDGET: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Run `f` with every fold loop on this thread limited to `budget` passes. The budget in
/// force before the call, if any, applies again when it returns or unwinds.
#[cfg(test)]
pub(crate) fn with_pass_budget<T>(budget: usize, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<usize>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST_PASS_BUDGET.with(|b| b.set(self.0));
        }
    }
    let _restore = Restore(TEST_PASS_BUDGET.with(|b| b.replace(Some(budget))));
    f()
}

/// What a fixed-point loop over the fold returns when `passes` run out with the text still
/// changing. The last iterate is not a fixed point, so `is_confusable` may still flag it;
/// handing it back as success would break the contract every caller relies on.
pub(crate) fn did_not_converge(passes: usize) -> crate::ErrorRepr {
    crate::ErrorRepr::FoldDidNotConverge { passes }
}

/// Validate the `digit_policy` parameter (#561).
///
/// `"numeric"` (default) keeps disarm's reading: a non-Latin digit folds to the ASCII
/// digit, so a number in running prose stays a number. `"tr39"` selects upstream's, which
/// folds most of them to a Latin letter (Devanagari zero → `o`) — correct for an
/// identifier skeleton, where the only job is to make two confusable identifiers collide.
/// Three of the 47 divergent rows do not land on a letter: `٠` and `۰` fold to `.`, and
/// `𑣣` folds to the two characters `rn`. A skeleton feeding a label- or path-shaped key
/// has to allow for that extra `.`.
fn validate_digit_policy(digit_policy: &str) -> Result<(), crate::ErrorRepr> {
    DigitPolicy::from_token(digit_policy).map(|_| ())
}

impl DigitPolicy {
    /// The token `from_token` accepts for this value; what `steps()` reports (#646).
    pub(crate) fn as_token(self) -> &'static str {
        match self {
            Self::Numeric => "numeric",
            Self::Tr39 => "tr39",
            Self::Preserve => "preserve",
        }
    }

    /// The one place the wire token maps to the enum.
    ///
    /// The `&str` and enum forms of the fold grew up separately — `normalize_confusables_cow`
    /// compares tokens, `normalize_confusables_into` matches variants — so the accepted set
    /// was written twice. `validate_digit_policy` now delegates here, which makes a new
    /// policy one edit rather than two that can disagree.
    ///
    /// # Errors
    ///
    /// [`crate::ErrorRepr::InvalidDigitPolicy`] naming the offending token.
    pub(crate) fn from_token(token: &str) -> Result<Self, crate::ErrorRepr> {
        match token {
            "numeric" => Ok(Self::Numeric),
            "tr39" => Ok(Self::Tr39),
            "preserve" => Ok(Self::Preserve),
            _ => Err(crate::ErrorRepr::InvalidDigitPolicy {
                got: token.to_owned(),
            }),
        }
    }
}

/// Resolve one character under the chosen digit policy (#561).
///
/// `tr39_digits` is `digit_policy == "tr39" && target_script == "latin"`: the override set
/// is generated from the **Latin** table and its values are TR39's Latin targets, so it is
/// meaningless — and actively wrong — for any other target. Consulting it under
/// `target_script = "cyrillic"` would emit a Latin letter into a Cyrillic skeleton, and
/// would invent folds for sources the Cyrillic table deliberately has no row for.
///
/// The override map is consulted only when that flag is set. The numeric path therefore
/// costs one predictable, loop-invariant `bool` test per lookup and never touches the
/// override map — not literally free, but the branch predicts perfectly and the map probe
/// (the part that would actually cost something) is skipped entirely. Splitting the fold
/// into two loops to remove the test was considered and rejected: it duplicates the
/// borrow-on-no-op logic for a branch that is already free in practice.
///
/// `preserve_digits` is the third policy (#648) and needs no table of its own. "The digit
/// rows" are exactly the rows whose target is one ASCII digit, which the bundled map
/// already states, so the set is read off the live table instead of duplicated beside it
/// — and therefore cannot drift from it. The two tables disagree about which sources
/// those are (157 rows in the Latin map, 66 in the Cyrillic, neither a subset of the
/// other), so a separate file would have had to be per-target as well.
#[inline]
fn lookup_with_policy(
    map: Option<tables::ConfusableMap>,
    ch: char,
    tr39_digits: bool,
    preserve_digits: bool,
) -> Option<&'static str> {
    if tr39_digits {
        if let Some(over) = crate::tables::confusable_digit_tr39_override(ch) {
            return Some(over);
        }
    }
    let hit = map.and_then(|m| m.get(&ch).copied())?;
    if preserve_digits && matches!(hit.as_bytes(), [b] if b.is_ascii_digit()) {
        return None;
    }
    Some(hit)
}

/// Validate the `target_script` parameter.
///
/// Supported values: `"latin"`, `"cyrillic"`, `"arabic"`, `"hebrew"` (#792).
///
/// This list and the `match` below are the same list written twice, so they are checked
/// against each other: `crate::api::TargetScript` enumerates the supported values, and
/// `every_target_script_variant_validates` asserts each variant passes here and that
/// nothing outside it does.
fn validate_target_script(target_script: &str) -> Result<(), crate::ErrorRepr> {
    match target_script {
        "latin" | "cyrillic" | "arabic" | "hebrew" => Ok(()),
        _ => Err(crate::ErrorRepr::InvalidTargetScript {
            got: target_script.to_owned(),
        }),
    }
}

/// Replace Unicode confusable homoglyphs with target-script equivalents.
///
/// The public fold/detect entrypoints compose each base + combining-mark cluster at
/// lookup time (#475/#477, see [`crate::compose`]) so a *decomposed* homoglyph (`і`
/// U+0456 + combining diaeresis U+0308) reaches the bundled table's *precomposed*
/// entry (`ї` U+0457 → `i`) instead of mapping only the base and leaving the mark —
/// otherwise the recovery is evadable, and detection flips, by sending the decomposed
/// form. Compose-only (never decompose), so a composition-excluded presentation form
/// (`שׂ` U+FB2B) keeps its own table entry, and the result is invariant to the input's
/// normal form. The preset-internal `normalize_confusables_into` stays pure — the
/// presets canonicalize their own input upstream.
///
/// # NFKC interaction warning
/// Compose-at-lookup applies only **canonical** composition, never **NFKC**
/// (compatibility) mappings. NFKC must not be added: ~31 codepoints in the TR39
/// confusables table conflict with NFKC mappings (e.g. ſ U+017F: TR39→f but NFKC→s).
/// Canonical composition is safe because it never applies a compatibility mapping. If
/// NFKC is ever needed, `gen_confusables.py` must filter entries where the TR39 target
/// differs from `unicodedata.normalize('NFKC', chr(cp))`.
/// See: <https://paultendo.github.io/posts/unicode-confusables-nfkc-conflict/>
///
/// # Valid `target_script` values
/// `"latin"`, `"cyrillic"`, `"arabic"` or `"hebrew"` (#792). Any other value returns
/// [`crate::ErrorRepr`].
#[cfg_attr(
    not(any(feature = "hostname", feature = "extension-module")),
    allow(dead_code)
)]
pub(crate) fn normalize_confusables(
    text: &str,
    target_script: &str,
    digit_policy: &str,
) -> Result<String, crate::ErrorRepr> {
    // Owned wrapper over the borrowing fixed-point form, which is where the loop and its
    // rationale live. `_fixed_cow` borrows on a no-op (#352), so pure-ASCII or
    // already-folded input never allocates a rebuilt string — only this final owned
    // conversion copies a borrow.
    Ok(normalize_confusables_fixed_cow(text, target_script, digit_policy)?.into_owned())
}

/// Borrowing form of [`normalize_confusables`] (#352): returns `Cow::Borrowed`
/// when `text` contains no confusable for the target (the common case), so a
/// no-op never allocates. A single pass — it only starts building an owned
/// string at the first character that actually folds.
pub(crate) fn normalize_confusables_cow<'a>(
    text: &'a str,
    target_script: &str,
    digit_policy: &str,
) -> Result<std::borrow::Cow<'a, str>, crate::ErrorRepr> {
    use std::borrow::Cow;

    validate_target_script(target_script)?;
    validate_digit_policy(digit_policy)?;
    let map = tables::resolve_confusable_map(target_script);
    // Resolved once, not per character: the default path must not pay for the option.
    // Latin-only: the override set carries TR39's *Latin* targets, so it must never be
    // consulted for another target script (see `lookup_with_policy`).
    let tr39_digits = digit_policy == "tr39" && target_script == "latin";
    // Unlike `tr39`, this is target-agnostic: it declines to fold a digit at all, so
    // there is no Latin-target restriction to honour.
    let preserve_digits = digit_policy == "preserve";

    // #475/#477: a base + combining-mark cluster (or a conjoining Hangul jamo run, #483)
    // must fold as its precomposed form. Compose-at-lookup can only change something when
    // such input is present, so gate on that: it is folded into an owned buffer, while
    // input with neither (the common case — ASCII, CJK, precomposed letters) falls
    // through to the single-pass borrow-on-no-op path, which never allocates on a no-op.
    // ASCII can carry neither a combining mark nor a conjoining jamo, so skip the
    // `needs_composition` char-decode scan on it entirely (M-3) — `is_ascii` is a cheap
    // byte scan that short-circuits on the first non-ASCII byte, so non-ASCII pays ~nothing
    // extra, but pure-ASCII input no longer runs a second full trie-lookup pass.
    if !text.is_ascii() && crate::compose::needs_composition(text) {
        let mut out = String::with_capacity(text.len());
        for (ch, _) in crate::compose::composed(text) {
            match lookup_with_policy(map, ch, tr39_digits, preserve_digits) {
                Some(replacement) => out.push_str(replacement),
                None => out.push(ch),
            }
        }
        return Ok(Cow::Owned(out));
    }

    let mut chars = text.char_indices();
    while let Some((i, ch)) = chars.next() {
        if let Some(replacement) = lookup_with_policy(map, ch, tr39_digits, preserve_digits) {
            // First fold found: copy the borrowed prefix (`i` is a char boundary, so the
            // `get` cannot miss), then fold the rest.
            let mut out = String::with_capacity(text.len());
            out.push_str(text.get(..i).unwrap_or_default());
            out.push_str(replacement);
            for ch in chars.as_str().chars() {
                match lookup_with_policy(map, ch, tr39_digits, preserve_digits) {
                    Some(replacement) => out.push_str(replacement),
                    None => out.push(ch),
                }
            }
            return Ok(Cow::Owned(out));
        }
    }
    Ok(Cow::Borrowed(text))
}

/// [`normalize_confusables_cow`] iterated to a fixed point (#522) — the borrowing form
/// of [`normalize_confusables`], and the one every public surface must call.
///
/// Confusable folding and canonical composition expose work for each other in *both*
/// directions, so one pass is not stable:
///   * a fold can expose a composition — `¥`+◌̀ folds to `Y`+◌̀, which composes to `Ỳ`;
///   * a composition can expose a *new* fold — `Ҫ`+◌̧ composes to `Ç`, itself a
///     confusable that folds to `C`.
///
/// Re-running `_cow` (which composes-at-lookup on its input each pass) until the output
/// stops changing makes the result idempotent by construction, and complete: the loop can
/// only exit once no char folds, i.e. `is_confusable` is false. That holds under `numeric`
/// and `tr39`. Under `preserve` the digit rows never fold, by design (#648), and
/// `is_confusable`, which takes no policy, still flags them (the Lean model in
/// `formal/lean/Confusables`, F2). That completeness is the
/// point — #586 was the Layer-2 API calling the single-pass form, so `normalize` returned
/// strings that `is_confusable` still flagged, and the five non-Python bindings all
/// inherited it.
///
/// Most input settles in two or three passes. A fold cycle takes one pass per mark:
/// `C` with U+0327 composes to `Ç`, which folds back to `C`, ready for the next
/// cedilla: nine use up [`MAX_CONFUSABLE_PASSES`] and ten outlast it (found by the nightly
/// fuzz run). So does a fold that moves a mark: `g` with U+0327 composes to `ģ`, which
/// folds to `ġ`, and the next pass composes the next cedilla. Input still changing at the
/// cap goes to [`converge_slow`], which finishes it span by span and skips the repeats of
/// both: a few passes, not one per mark. If that runs out of passes too, the result is
/// [`crate::ErrorRepr::FoldDidNotConverge`].
///
/// Borrows on a no-op exactly as `_cow` does (#352): input with nothing to fold is
/// already a fixed point, so the common case still never allocates.
pub(crate) fn normalize_confusables_fixed_cow<'a>(
    text: &'a str,
    target_script: &str,
    digit_policy: &str,
) -> Result<std::borrow::Cow<'a, str>, crate::ErrorRepr> {
    let mut cur = match normalize_confusables_cow(text, target_script, digit_policy)? {
        // Borrowed ⇒ nothing folded ⇒ the input is already a fixed point (the common case).
        std::borrow::Cow::Borrowed(s) => return Ok(std::borrow::Cow::Borrowed(s)),
        std::borrow::Cow::Owned(s) => s,
    };
    for _ in 0..pass_budget(MAX_CONFUSABLE_PASSES) {
        match normalize_confusables_cow(&cur, target_script, digit_policy)? {
            std::borrow::Cow::Borrowed(_) => return Ok(std::borrow::Cow::Owned(cur)),
            std::borrow::Cow::Owned(next) if next == cur => {
                return Ok(std::borrow::Cow::Owned(cur));
            }
            std::borrow::Cow::Owned(next) => cur = next,
        }
    }
    let tr39_digits = digit_policy == "tr39" && target_script == "latin";
    converge_slow(
        cur,
        &fold_pass(target_script, digit_policy),
        &folds(target_script, tr39_digits, digit_policy == "preserve"),
    )
    .map(std::borrow::Cow::Owned)
}

/// A run of one combining mark at least this long loses the same number of copies to a
/// pass at every length ([`skip_cycle`]). Composition takes at most three marks into a
/// starter, since no character's NFD is longer than four, and the excluded-composition
/// map can touch only a run's first and last copy. Eight leaves copies between them.
const CYCLE_RUN_MIN: usize = 8;

/// The pass budget of one span in [`converge_span`], whatever the span's length.
///
/// A pass over a span folds or composes something new, or changes only the lengths of
/// runs of marks. The first kind is bounded by the longest chain of compositions and folds
/// the tables allow, which is short ([`MAX_CONFUSABLE_PASSES`] covers it, as it does for
/// the whole string). The second is a fold cycle taking copies of a mark (`C` + U+0327
/// composes to `Ç`, which folds back to `C`), or a fold moving them to another mark (`g` +
/// U+0327 composes to `ģ`, which folds to `ġ`, `g` + U+0307). [`skip_cycle`] skips those
/// passes once every run they change holds [`CYCLE_RUN_MIN`] copies: a run that grows gets
/// there in at most that many passes, and a run that shrinks has fewer than that left
/// after the skip, and loses a copy a pass. `every_fold_cycle_is_a_self_loop` and
/// `every_span_whose_passes_grow_with_a_run_is_skipped` hold the two.
const MAX_SPAN_PASSES: usize = MAX_CONFUSABLE_PASSES + 2 * CYCLE_RUN_MIN;

/// The fold's own pass, for [`converge_slow`].
fn fold_pass<'p>(
    target_script: &'p str,
    digit_policy: &'p str,
) -> impl Fn(&str) -> Result<String, crate::ErrorRepr> + 'p {
    move |text| Ok(normalize_confusables_cow(text, target_script, digit_policy)?.into_owned())
}

/// Whether the fold rewrites `ch`, under the policy flags `normalize_confusables_cow`
/// and `normalize_confusables_into` resolve.
fn folds(target_script: &str, tr39_digits: bool, preserve_digits: bool) -> impl Fn(char) -> bool {
    let map = tables::resolve_confusable_map(target_script);
    move |ch| lookup_with_policy(map, ch, tr39_digits, preserve_digits).is_some()
}

/// Finish a presets loop of the confusable fold and then `form`, `normalize_into` style,
/// which its cap of passes did not settle. The presets and the pipeline iterate the
/// fold that way, rather than through compose-at-lookup, and meet the same cycles.
pub(crate) fn converge_fold_then_normalize(
    text: String,
    target_script: &str,
    digit_policy: DigitPolicy,
    form: &str,
) -> Result<String, crate::ErrorRepr> {
    let tr39_digits = digit_policy == DigitPolicy::Tr39 && target_script == "latin";
    let preserve_digits = digit_policy == DigitPolicy::Preserve;
    let pass = |text: &str| {
        let mut buf = String::new();
        let folded = if normalize_confusables_into(text, target_script, digit_policy, &mut buf)? {
            buf.as_str()
        } else {
            text
        };
        let mut out = String::with_capacity(folded.len());
        crate::normalize::normalize_into(folded, form, &mut out)?;
        Ok(out)
    };
    converge_slow(
        text,
        &pass,
        &folds(target_script, tr39_digits, preserve_digits),
    )
}

/// Can a span begin at `ch`? It starts a unit ([`crate::compose::starts_unit`]), and so
/// does the first character of its compatibility decomposition: U+FF9E starts a unit,
/// and NFKC turns it into U+3099, which composes with the character before.
fn cuts_before(ch: char) -> bool {
    // A mark never starts a span, so it skips the decomposition.
    if !crate::compose::starts_unit(ch) {
        return false;
    }
    let mut first = None;
    unicode_normalization::char::decompose_compatible(ch, |c| {
        first.get_or_insert(c);
    });
    first.is_some_and(crate::compose::starts_unit)
}

/// The fixed point of `pass` from `text`, which a capped loop of it did not settle.
///
/// Only a fold cycle keeps a string changing that long, and each pass over the whole
/// string would cost its full length, once per mark. So the string is cut before every
/// character a span can begin at ([`cuts_before`]): no cluster, Hangul syllable or
/// compatibility decomposition crosses a cut, and every fold output starts a unit, so
/// each span folds on its own as it does in place. The spans converge one at a time, and
/// the whole is checked with one more pass.
///
/// `folds` says whether the pass's fold rewrites a character, for [`skip_cycle`].
///
/// # Errors
///
/// [`crate::ErrorRepr::FoldDidNotConverge`] when the text, or one of its spans, is still
/// changing when its pass budget runs out; and whatever `pass` returns.
pub(crate) fn converge_slow(
    mut text: String,
    pass: &dyn Fn(&str) -> Result<String, crate::ErrorRepr>,
    folds: &dyn Fn(char) -> bool,
) -> Result<String, crate::ErrorRepr> {
    let budget = pass_budget(MAX_CONFUSABLE_PASSES);
    for _ in 0..budget {
        let mut next = String::with_capacity(text.len());
        let mut start = 0;
        // `start` and `i` are char boundaries of `text`, so neither `get` can miss.
        for (i, ch) in text.char_indices().skip(1) {
            if cuts_before(ch) {
                let span = text.get(start..i).unwrap_or_default();
                next.push_str(&converge_span(span, pass, folds)?);
                start = i;
            }
        }
        let last = text.get(start..).unwrap_or_default();
        next.push_str(&converge_span(last, pass, folds)?);
        if pass(&next)? == next {
            return Ok(next);
        }
        text = next;
    }
    Err(did_not_converge(budget))
}

/// The fixed point of `pass` on one span, skipping the repeats of a fold cycle or of a fold
/// that moves a mark ([`skip_cycle`]), in at most [`MAX_SPAN_PASSES`] passes at any length.
fn converge_span(
    span: &str,
    pass: &dyn Fn(&str) -> Result<String, crate::ErrorRepr>,
    folds: &dyn Fn(char) -> bool,
) -> Result<String, crate::ErrorRepr> {
    span_fixed_point(span, pass, folds).map(|(text, _)| text)
}

/// [`converge_span`], with the passes it took, the last one confirming.
fn span_fixed_point(
    span: &str,
    pass: &dyn Fn(&str) -> Result<String, crate::ErrorRepr>,
    folds: &dyn Fn(char) -> bool,
) -> Result<(String, usize), crate::ErrorRepr> {
    let mut cur = span.to_owned();
    let budget = pass_budget(MAX_SPAN_PASSES);
    for passes in 1..=budget {
        let next = pass(&cur)?;
        if next == cur {
            return Ok((cur, passes));
        }
        cur = match skip_cycle(&cur, &next, pass, folds)? {
            Some(skipped) => skipped,
            None => next,
        };
    }
    Err(did_not_converge(budget))
}

/// `text` as runs of one character: `(char, count)`.
fn runs(text: &str) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = Vec::new();
    for ch in text.chars() {
        match out.last_mut() {
            Some((c, n)) if *c == ch => *n += 1,
            _ => out.push((ch, 1)),
        }
    }
    out
}

fn from_runs(runs: &[(char, usize)]) -> String {
    runs.iter()
        .flat_map(|&(c, n)| std::iter::repeat_n(c, n))
        .collect()
}

/// When the pass `prev` → `next` only changes the lengths of runs of marks, the string the
/// same pass leaves once a run it shortens is shorter than [`CYCLE_RUN_MIN`]: every pass
/// whose input still has that many copies in each run it changes is skipped, and ordinary
/// passes take it from there. A fold cycle shortens one run: `C` + U+0327 composes to `Ç`,
/// which folds back to `C`. A fold that moves a mark shortens one run and lengthens
/// another: `g` + U+0327 composes to `ģ`, which folds to `ġ`, and the U+0307 of `ġ` sorts
/// after the cedillas, so each pass turns one cedilla of the run into a U+0307 after it.
///
/// Every run must keep its character, and at least one must get shorter. The mark `m` of
/// each run that changes has a nonzero combining class, is its own NFKD and does not fold.
/// A run that gets shorter loses fewer than [`CYCLE_RUN_MIN`] copies and keeps at least
/// that many; a run that gets longer has at least that many going in. Then the copies in
/// the middle of each of those runs pass through a pass unchanged, and what the pass does
/// at a run's ends does not depend on its length:
///
/// * canonical ordering keeps a run's copies together, and composition takes at most three
///   of them, a prefix, into the starter; the first copy it leaves blocks the rest, and
///   blocks nothing a copy would not;
/// * the excluded-composition map of compose-at-lookup can take only a run's first or
///   last copy, since no key holds a character twice in a row;
/// * the fold leaves every copy alone.
///
/// So for any lengths of those runs of at least [`CYCLE_RUN_MIN`], a pass gives the same
/// string around them, and moves each run's length by the same amount.
///
/// That holds for every pass [`converge_slow`] is given: compose-at-lookup then the
/// fold; the fold then NFC or NFKC; and `skeleton_key`'s case fold, fold and NFKC.
/// `folds` then covers a case fold as well.
///
/// Where the middle of each run lands is checked, not assumed: one more pass per run that
/// changes, on `prev` with that run one copy longer, must give `next` with it one copy
/// longer. Then the pass is applied as many times at once as every run it shortens still
/// has [`CYCLE_RUN_MIN`] copies going in.
fn skip_cycle(
    prev: &str,
    next: &str,
    pass: &dyn Fn(&str) -> Result<String, crate::ErrorRepr>,
    folds: &dyn Fn(char) -> bool,
) -> Result<Option<String>, crate::ErrorRepr> {
    use unicode_normalization::char::{canonical_combining_class, decompose_compatible};

    let (before, mut after) = (runs(prev), runs(next));
    if before.len() != after.len() {
        return Ok(None);
    }
    // `(run, mark, copies before, copies after)` for each run whose length the pass changed.
    let mut changed = Vec::new();
    for (run, (&(mark, was), &(still, now))) in before.iter().zip(&after).enumerate() {
        if mark != still {
            return Ok(None);
        }
        if was != now {
            changed.push((run, mark, was, now));
        }
    }
    // The passes to skip: each needs `CYCLE_RUN_MIN` copies of every run it shortens going in.
    let mut passes = None::<usize>;
    for &(_, mark, was, now) in &changed {
        let mut own_nfkd = true;
        decompose_compatible(mark, |c| own_nfkd &= c == mark);
        if canonical_combining_class(mark) == 0 || !own_nfkd || folds(mark) {
            return Ok(None);
        }
        if now < was {
            let taken = was - now;
            if taken >= CYCLE_RUN_MIN || now < CYCLE_RUN_MIN {
                return Ok(None);
            }
            let here = (now - CYCLE_RUN_MIN) / taken + 1;
            passes = Some(passes.map_or(here, |p| p.min(here)));
        } else if was < CYCLE_RUN_MIN {
            return Ok(None);
        }
    }
    // A pass that shortens no run is not one that ends.
    let Some(passes) = passes else {
        return Ok(None);
    };

    // `run` indexes `before` and `after`, which have one length, so no `get_mut` below
    // misses; if one did, not skipping is the answer that cannot be wrong.
    for &(run, _, _, _) in &changed {
        let mut longer = before.clone();
        let mut want = after.clone();
        let (Some(l), Some(w)) = (longer.get_mut(run), want.get_mut(run)) else {
            return Ok(None);
        };
        l.1 += 1;
        w.1 += 1;
        if pass(&from_runs(&longer))? != from_runs(&want) {
            return Ok(None);
        }
    }
    for &(run, _, was, now) in &changed {
        let Some(slot) = after.get_mut(run) else {
            return Ok(None);
        };
        slot.1 = if now < was {
            now - passes * (was - now)
        } else {
            now + passes * (now - was)
        };
    }
    Ok(Some(from_runs(&after)))
}

/// In-place form of [`normalize_confusables`]: one pass of the table, written into `out`
/// so the pipeline can reuse one buffer across steps (#236 item 7).
///
/// Returns whether the pass changed anything. On `true`, `out` holds the folded text
/// (cleared first). On `false`, `text` is its own result and `out` is left as it was, so a
/// caller that keeps `text` pays for the scan and for no copy.
pub(crate) fn normalize_confusables_into(
    text: &str,
    target_script: &str,
    digit_policy: DigitPolicy,
    out: &mut String,
) -> Result<bool, crate::ErrorRepr> {
    validate_target_script(target_script)?;
    // The cyrillic, hebrew and arabic tables map ASCII sources, so ASCII input is not
    // identity for them. The latin table has held none since #1236, under any digit policy
    // (`no_ascii_character_folds_under_the_latin_target`), so ASCII text is its own result
    // there: a byte scan instead of a table lookup per character.
    if target_script == "latin" && text.is_ascii() {
        return Ok(false);
    }
    // Resolve the confusables map once (#236 / #233 review item) instead of
    // re-dispatching `target_script` for every character. `validate_target_script`
    // above guarantees `Some`.
    let map = tables::resolve_confusable_map(target_script);

    // The policy is applied here rather than assumed (#646 §2). Until this took a
    // `DigitPolicy` it did a bare map lookup, so `Step::Confusables` — and through it
    // every preset — was pinned to `numeric` while the public `normalize_confusables`
    // could be told otherwise. Two call paths into the same fold, one of which could not
    // express the security-relevant setting.
    let tr39_digits = digit_policy == DigitPolicy::Tr39 && target_script == "latin";
    let preserve_digits = digit_policy == DigitPolicy::Preserve;

    // Text before the first character the table rewrites is copied as it stands, and text
    // with no such character is not copied at all.
    let mut chars = text.char_indices();
    let Some((start, first)) = chars.by_ref().find_map(|(at, ch)| {
        lookup_with_policy(map, ch, tr39_digits, preserve_digits).map(|to| (at, to))
    }) else {
        return Ok(false);
    };
    out.clear();
    out.reserve(text.len());
    out.push_str(text.get(..start).unwrap_or_default());
    out.push_str(first);
    for (_, ch) in chars {
        match lookup_with_policy(map, ch, tr39_digits, preserve_digits) {
            Some(replacement) => out.push_str(replacement),
            None => out.push(ch),
        }
    }

    Ok(true)
}

// ── Coverage introspection (#563) ────────────────────────────────────────────────
//
// `find_untranslatable` has existed for transliteration since #184; there was no
// confusables analogue, so the only way to ask "which sources go uncovered?" was to
// rebuild the capability outside the library against a cached copy of the upstream
// file. A defender needs the answer because that set is precisely where an adaptive
// attacker moves: a tool at 0.949 per-source coverage is not 95% safe, it is one query
// away from the other 5%.

/// Every upstream confusable source the bundled `target_script` table does not map,
/// sorted by codepoint.
///
/// # Valid `target_script` values
/// `"latin"`, `"cyrillic"`, `"arabic"` or `"hebrew"` (#792). Any other value returns
/// [`crate::ErrorRepr`].
#[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
pub(crate) fn unmapped_confusables(target_script: &str) -> Result<Vec<char>, crate::ErrorRepr> {
    validate_target_script(target_script)?;
    Ok(tables::unmapped_confusable_sources(target_script))
}

/// Scan `text` for characters upstream marks as confusable that the bundled
/// `target_script` table does **not** fold, as `(char, byte_offset)` in order of
/// appearance — the confusables analogue of `find_untranslatable`.
///
/// Composes at lookup exactly as the fold does (#475/#477/#483), so a decomposed
/// homoglyph whose *precomposed* form is mapped is correctly reported as covered
/// rather than as a gap. Each report is a character of the caller's `text` at its own
/// offset ([`crate::compose::input_char_at`]), never one of the composed intermediate.
///
/// # Valid `target_script` values
/// `"latin"`, `"cyrillic"`, `"arabic"` or `"hebrew"` (#792). Any other value returns
/// [`crate::ErrorRepr`].
#[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
pub(crate) fn find_unmapped_confusables(
    text: &str,
    target_script: &str,
) -> Result<Vec<(char, usize)>, crate::ErrorRepr> {
    validate_target_script(target_script)?;
    Ok(scan_unmapped(text, target_script))
}

/// The scan behind [`find_unmapped_confusables`], for a `target_script` already
/// validated (a `crate::api::TargetScript` always is). It cannot fail.
pub(crate) fn scan_unmapped(text: &str, target_script: &str) -> Vec<(char, usize)> {
    let map = tables::resolve_confusable_map(target_script);

    let mut out = Vec::new();
    // Always iterate through `composed`: it is identity on input with nothing to
    // compose, and going through one path keeps this scan and the fold in lockstep by
    // construction. A character is a gap iff the fold would leave it alone AND upstream
    // considers it confusable — the second half is what separates "disarm does not
    // touch this" from "disarm cannot neutralize this".
    for (ch, offset) in crate::compose::composed(text) {
        let mapped = map.is_some_and(|m| m.contains_key(&ch));
        if !mapped && tables::is_upstream_confusable_source(ch) {
            out.push((crate::compose::input_char_at(text, offset, ch), offset));
        }
    }
    out
}

/// Every **mapped** confusable in `text`, with its byte offset and its fold target (#737).
///
/// The mirror of [`find_unmapped_confusables`]: the two read the same table from opposite
/// sides. That one answers *"what would survive the fold?"* — exposure. This one answers
/// *"what did the fold change, and to what?"* — evidence.
///
/// `is_confusable` returns a bare `bool` and `normalize_confusables` returns the folded
/// string; neither says **where**. A caller that wants to highlight the impersonated
/// character, or log which one it was, had to diff the two strings and hope the fold was
/// length-preserving, which it is not (`ﬁ` -> `fi`).
///
/// Offsets are anchored in the caller's `text`, and iterate through `composed` for the
/// same reason the sibling does: one path keeps this scan and the fold in lockstep by
/// construction. The character reported is the input's at that offset
/// ([`crate::compose::input_char_at`]); the target is the fold of what the scan looked up.
///
/// # Valid `target_script` values
/// `"latin"`, `"cyrillic"`, `"arabic"` or `"hebrew"` (#792). Any other value returns
/// [`crate::ErrorRepr`].
pub(crate) fn find_confusables(
    text: &str,
    target_script: &str,
    allowed_scripts: &[&str],
) -> Result<Vec<(char, usize, &'static str)>, crate::ErrorRepr> {
    validate_target_script(target_script)?;
    let allowed = canonical_scripts(allowed_scripts)?;
    Ok(scan_mapped(text, target_script, &allowed))
}

/// The scan behind [`find_confusables`], for a `target_script` already validated (a
/// `crate::api::TargetScript` always is) and `allowed` scripts already canonical. It
/// cannot fail.
pub(crate) fn scan_mapped(
    text: &str,
    target_script: &str,
    allowed: &[&'static str],
) -> Vec<(char, usize, &'static str)> {
    let map = tables::resolve_confusable_map(target_script);
    let letters_detect = ascii_letters_detect(target_script);

    let mut out = Vec::new();
    for (ch, offset) in crate::compose::composed(text) {
        if skipped_by_detection(ch, letters_detect) {
            continue;
        }
        if let Some(target) = map.and_then(|m| m.get(&ch)) {
            if !allowed.is_empty() && is_allowed(ch, allowed) {
                continue;
            }
            out.push((
                crate::compose::input_char_at(text, offset, ch),
                offset,
                *target,
            ));
        }
    }
    out
}

/// Whether `ch` belongs to a script the caller declared legitimate (#900).
///
/// **`Common` and `Inherited` are never allowed, whatever the caller passes**, and that
/// is what keeps this from costing recall. The characters that carry a spoof without
/// belonging to any script — `ℐ` U+2110, `Ⅰ` U+2160, `𝐈` U+1D408, the mathematical
/// alphanumerics — all resolve to `Common` here, so no declaration can suppress them.
/// A caller who says "Cyrillic is legitimate" exempts Cyrillic letters and nothing else.
fn is_allowed(ch: char, allowed: &[&'static str]) -> bool {
    let script = crate::scripts::detect_char_script(ch);
    if script == "Common" || script == "Inherited" {
        return false;
    }
    allowed.contains(&script)
}

/// Resolve caller-supplied script names to their canonical spelling, case-insensitively.
///
/// `detect_scripts` returns `Cyrillic`; `target_script` on this same function takes
/// `cyrillic`. Rather than make the caller remember which parameter wants which, both
/// spellings are accepted here and resolved against [`crate::metadata::SCRIPTS`].
///
/// # Errors
///
/// [`crate::ErrorRepr::UnknownScript`] naming the first unrecognised entry.
fn canonical_scripts(names: &[&str]) -> Result<Vec<&'static str>, crate::ErrorRepr> {
    names
        .iter()
        .map(|name| {
            crate::metadata::SCRIPTS
                .iter()
                .find(|known| known.eq_ignore_ascii_case(name))
                .copied()
                .ok_or_else(|| crate::ErrorRepr::UnknownScript {
                    got: (*name).to_owned(),
                })
        })
        .collect()
}

/// True if text contains any characters confusable with target-script characters.
///
/// # Valid `target_script` values
/// `"latin"`, `"cyrillic"`, `"arabic"` or `"hebrew"` (#792). Any other value returns
/// [`crate::ErrorRepr`].
#[cfg_attr(
    not(any(feature = "hostname", feature = "extension-module")),
    allow(dead_code)
)]
pub(crate) fn is_confusable(text: &str, target_script: &str) -> Result<bool, crate::ErrorRepr> {
    validate_target_script(target_script)?;
    Ok(scan_is_confusable(text, target_script))
}

/// The scan behind [`is_confusable`], for a `target_script` already validated (a
/// `crate::api::TargetScript` always is). It cannot fail.
pub(crate) fn scan_is_confusable(text: &str, target_script: &str) -> bool {
    // #475/#477: detect on the compose-at-lookup form so a decomposed homoglyph can't
    // evade detection (a composed `ç` is confusable; its decomposed `c`+cedilla
    // otherwise is not). See [`crate::compose`].
    let map = tables::resolve_confusable_map(target_script);
    let letters_detect = ascii_letters_detect(target_script);
    for (ch, _) in crate::compose::composed(text) {
        // #957: the range check comes first, so ASCII punctuation skips the table probe.
        if skipped_by_detection(ch, letters_detect) {
            continue;
        }
        if map.is_some_and(|m| m.contains_key(&ch)) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule, swept over printable ASCII under every target, both halves. An ASCII
    /// letter the table folds is a detection under the cyrillic, hebrew and arabic
    /// targets, so a Latin `o` in a Cyrillic word is reported as well as folded.
    /// Punctuation, symbols and digits never are, whatever the table maps them to, so
    /// quoted prose and JSON stay clean under every target.
    #[test]
    fn ascii_letters_are_detections_and_ascii_punctuation_is_not() {
        let mut letters = std::collections::BTreeMap::new();
        let mut others = std::collections::BTreeMap::new();
        for target in crate::api::TargetScript::ALL {
            let map = tables::resolve_confusable_map(target.as_str()).unwrap();
            for cp in 0x21u32..0x7Fu32 {
                let ch = char::from_u32(cp).expect("ASCII is always a scalar value");
                let s = ch.to_string();
                let detected = is_confusable(&s, target.as_str()).unwrap();
                let found = find_confusables(&s, target.as_str(), &[]).unwrap();
                if !map.contains_key(&ch) {
                    assert!(!detected, "U+{cp:04X} {ch:?} ({target:?}) has no row");
                    assert!(
                        found.is_empty(),
                        "U+{cp:04X} {ch:?} ({target:?}) has no row"
                    );
                } else if ch.is_ascii_alphabetic() {
                    assert!(detected, "U+{cp:04X} {ch:?} is not reported ({target:?})");
                    assert_eq!(found, [(ch, 0, map[&ch])], "{ch:?} ({target:?})");
                    *letters.entry(target.as_str()).or_insert(0) += 1;
                } else {
                    assert!(!detected, "U+{cp:04X} {ch:?} is reported ({target:?})");
                    assert!(
                        found.is_empty(),
                        "U+{cp:04X} {ch:?} is located ({target:?})"
                    );
                    *others.entry(target.as_str()).or_insert(0) += 1;
                }
            }
        }
        // Neither half is vacuous: the tables hold both kinds of ASCII source.
        assert_eq!(
            letters,
            [("arabic", 4), ("cyrillic", 36), ("hebrew", 4)].into(),
            "letter rows"
        );
        assert_eq!(
            others,
            [("arabic", 8), ("cyrillic", 1), ("hebrew", 5)].into(),
            "punctuation rows"
        );
    }

    /// Moscow in Cyrillic with one Latin `o`: the fold makes it all Cyrillic, and the
    /// detectors say so.
    #[test]
    fn a_latin_letter_in_a_cyrillic_word_is_detected_under_the_cyrillic_target() {
        let word = "\u{43C}o\u{441}\u{43A}\u{432}\u{430}";
        assert_eq!(
            normalize_confusables(word, "cyrillic", "numeric").unwrap(),
            "\u{43C}\u{43E}\u{441}\u{43A}\u{432}\u{430}"
        );
        assert!(is_confusable(word, "cyrillic").unwrap());
        assert_eq!(
            find_confusables(word, "cyrillic", &[]).unwrap(),
            [('o', 2, "\u{43E}")]
        );
        // English against a non-Latin target reports its look-alike letters.
        assert!(is_confusable("hello", "cyrillic").unwrap());
        assert!(!is_confusable("hello", "latin").unwrap());
        assert!(find_confusables("hello", "latin", &[]).unwrap().is_empty());
    }

    /// Both halves. #1236 took the three rows out of the text fold and gave them to the
    /// skeleton; #957 already kept them out of the detectors. Asserting only the text half
    /// would pass if the rows had been dropped everywhere, which #1236 did not ask for.
    #[test]
    fn the_three_rows_fold_in_the_skeleton_and_nowhere_else() {
        for (source, folded) in [('|', "l"), ('"', "''"), ('`', "'")] {
            let s = source.to_string();
            assert_eq!(normalize_confusables(&s, "latin", "numeric").unwrap(), s);
            assert!(!is_confusable(&s, "latin").unwrap());
            let mut out = String::new();
            assert!(prototype_fold_into(&s, DigitPolicy::Numeric, &mut out));
            assert_eq!(out, folded);
        }
    }

    /// The skip must not become a way of turning the detector off.
    #[test]
    fn a_homoglyph_beside_ascii_punctuation_is_still_detected() {
        assert!(is_confusable("say \"p\u{0430}ypal\"", "latin").unwrap());
        let hits = find_confusables("say \"p\u{0430}ypal\"", "latin", &[]).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, '\u{0430}');
    }

    /// The target list is written twice, once as the `match` arms of
    /// `validate_target_script` and once as `TargetScript`'s variants, so hold them
    /// together rather than relying on both being edited.
    #[test]
    fn every_target_script_variant_validates() {
        for variant in crate::api::TargetScript::ALL {
            assert!(
                validate_target_script(variant.as_str()).is_ok(),
                "TargetScript::{variant:?} ({:?}) is not accepted by validate_target_script",
                variant.as_str(),
            );
        }
    }

    /// The third copy of the same list: the error message (#888).
    ///
    /// It read `"target_script must be 'latin' or 'cyrillic'"` and stayed that way when
    /// #792 added Arabic and Hebrew — naming two of the four values it accepts, on all
    /// three entry points. A caller who trusted it could not discover the two targets
    /// that cycle existed to add.
    ///
    /// The two tests around this one hold the validator and the enum together; nothing
    /// held the message. It is now derived from `TargetScript::ALL`, and this asserts the
    /// derivation names every accepted token and nothing else — so a fifth target updates
    /// the message by construction rather than by someone remembering.
    #[test]
    fn the_error_message_names_exactly_the_accepted_scripts() {
        // A `got` value that is not itself a script name, so the absence checks below
        // cannot trip over the rejected value being echoed back.
        let message = crate::ErrorRepr::InvalidTargetScript {
            got: "klingon".to_owned(),
        }
        .to_string();
        for variant in crate::api::TargetScript::ALL {
            let quoted = format!("'{}'", variant.as_str());
            assert!(
                message.contains(&quoted),
                "the error does not name the accepted script {quoted}: {message:?}",
            );
        }
        // And nothing it does not accept — including the three largest unsupported
        // targets in the table, which is what makes the list informative rather than
        // decorative (#888).
        for absent in ["'greek'", "'han'", "'hangul'"] {
            assert!(
                !message.contains(absent),
                "the error names {absent}, which is not accepted: {message:?}",
            );
        }
        assert!(
            message.contains("got 'klingon'"),
            "the error must still report the offending value: {message:?}",
        );
    }

    /// And the other direction: the validator must not accept a token the type cannot
    /// express, or the enum stops being the definition of what is supported.
    #[test]
    fn the_validator_accepts_nothing_outside_the_enum() {
        let known: Vec<&str> = crate::api::TargetScript::ALL
            .iter()
            .map(|v| v.as_str())
            .collect();
        for candidate in [
            "greek", "klingon", "Latin", "LATIN", "", "arabic ", "hebrew\n", "han",
        ] {
            if known.contains(&candidate) {
                continue;
            }
            assert!(
                validate_target_script(candidate).is_err(),
                "validate_target_script accepted {candidate:?}, which TargetScript cannot \
                 express",
            );
        }
    }

    /// Tier-3 exhaustive gate for the fold/compose idempotency invariant (#522).
    ///
    /// The `\PC*` proptest below is a *random* walk, so the specific two-code-point
    /// adjacency that breaks idempotency — a confusable base immediately followed by a
    /// combining mark that composes with the *folded* base — is astronomically unlikely
    /// to be generated, and indeed slipped through 1000-case runs until one unlucky CI
    /// seed hit `¥\u{340}`. The bug class is *local* (base + mark), so it is bounded and
    /// deterministically enumerable: cross every confusable source code point with every
    /// combining mark and assert both invariants hold for every pair. This caught 61
    /// residual failures that the one-shot recompose missed. Every target, not the first
    /// two: the arabic and hebrew tables hold ASCII sources and marks of their own script.
    /// `#[ignore]` (Tier 3): ~10M pairs, a few seconds in release — too slow for per-PR CI,
    /// run pre-release.
    #[test]
    #[ignore = "exhaustive: ~10M (confusable × mark) pairs; run in Tier 3 / pre-release"]
    fn exhaustive_fold_compose_idempotent_and_complete() {
        use unicode_normalization::char::is_combining_mark;
        let marks: Vec<char> = (0u32..=0x0010_FFFF)
            .filter_map(char::from_u32)
            .filter(|&c| is_combining_mark(c))
            .collect();
        for target in crate::api::TargetScript::ALL {
            let script = target.as_str();
            let map = tables::resolve_confusable_map(script).unwrap();
            for &base in map.keys() {
                for &m in &marks {
                    let s: String = [base, m].iter().collect();
                    let once = normalize_confusables(&s, script, "numeric").unwrap();
                    let twice = normalize_confusables(&once, script, "numeric").unwrap();
                    assert_eq!(
                        once, twice,
                        "not idempotent: base U+{:04X} + mark U+{:04X} ({script})",
                        base as u32, m as u32
                    );
                    assert!(
                        !is_confusable(&once, script).unwrap(),
                        "residual confusable after normalize: base U+{:04X} + mark U+{:04X} ({script}) → {once:?}",
                        base as u32, m as u32
                    );
                }
            }
        }
    }

    #[test]
    fn test_normalize_confusables_cyrillic() {
        // Cyrillic 'а' (U+0430) → Latin 'a'
        let result = normalize_confusables("\u{0430}", "latin", "numeric").unwrap();
        assert_eq!(result, "a");
    }

    #[test]
    fn test_normalize_confusables_passthrough() {
        let result = normalize_confusables("hello", "latin", "numeric").unwrap();
        assert_eq!(result, "hello");
    }

    #[test]
    fn test_normalize_confusables_empty() {
        let result = normalize_confusables("", "latin", "numeric").unwrap();
        assert_eq!(result, "");
    }

    #[test]
    fn test_is_confusable_true() {
        // Cyrillic 'а' is confusable with Latin 'a'
        assert!(is_confusable("\u{0430}", "latin").unwrap());
    }

    #[test]
    fn test_is_confusable_false() {
        assert!(!is_confusable("hello", "latin").unwrap());
    }

    #[test]
    fn test_is_confusable_empty() {
        assert!(!is_confusable("", "latin").unwrap());
    }

    #[test]
    fn fold_and_detect_are_form_invariant() {
        // #475/#477: compose-at-lookup, so a decomposed homoglyph folds/detects the
        // same as its precomposed form. `ї` (U+0457) → "i"; NFD is `і` + U+0308.
        use unicode_normalization::UnicodeNormalization;
        for ch in ['\u{0457}', '\u{00E7}', '\u{03AF}', '\u{0625}'] {
            let nfc: String = std::iter::once(ch).collect();
            let nfd: String = std::iter::once(ch).nfd().collect();
            assert_ne!(nfc, nfd, "{ch:?} must actually decompose for this test");
            assert_eq!(
                normalize_confusables(&nfc, "latin", "numeric").unwrap(),
                normalize_confusables(&nfd, "latin", "numeric").unwrap(),
                "fold not form-invariant on {ch:?}"
            );
            assert_eq!(
                is_confusable(&nfc, "latin").unwrap(),
                is_confusable(&nfd, "latin").unwrap(),
                "detection not form-invariant on {ch:?}"
            );
        }
    }

    #[test]
    fn nfc_form_preserves_existing_output() {
        // Already-NFC / ASCII input is unchanged by compose-at-lookup (mark-free gate).
        assert_eq!(
            normalize_confusables("\u{0430}ll", "latin", "numeric").unwrap(),
            "all"
        );
        assert_eq!(
            normalize_confusables("hello", "latin", "numeric").unwrap(),
            "hello"
        );
    }

    #[test]
    fn composition_excluded_presentation_form_is_form_invariant() {
        // #477/#481: the input is never decomposed (the #478 regression class), so a bare
        // presentation form `שׂ` U+FB2B passes through unchanged. Its decomposition `ש`
        // U+05E9 + sin dot U+05C2 now *composes* to U+FB2B via the widening map (#481)
        // rather than staying split, so both forms agree on U+FB2B — form-invariant, and
        // neither is a Latin confusable, so both pass through to the same scalar.
        assert_eq!(
            normalize_confusables("\u{FB2B}", "latin", "numeric").unwrap(),
            "\u{FB2B}"
        );
        assert_eq!(
            normalize_confusables("\u{05E9}\u{05C2}", "latin", "numeric").unwrap(),
            "\u{FB2B}"
        );
    }

    #[test]
    fn test_validate_target_script_invalid() {
        assert!(validate_target_script("greek").is_err());
        assert!(validate_target_script("").is_err());
        // Case-sensitive, under every target.
        for target in crate::api::TargetScript::ALL {
            let token = target.as_str();
            let mut title = token.to_owned();
            title[..1].make_ascii_uppercase();
            assert!(validate_target_script(&title).is_err(), "{title:?}");
            assert!(
                validate_target_script(&token.to_ascii_uppercase()).is_err(),
                "{token:?}"
            );
        }
    }

    #[test]
    fn test_normalize_confusables_mixed_long() {
        // String with confusable Cyrillic chars interspersed with ASCII
        let input = "h\u{0435}ll\u{043E} w\u{043E}rld"; // Cyrillic е and о
        let result = normalize_confusables(input, "latin", "numeric").unwrap();
        // Cyrillic е→e, о→o
        assert_eq!(result, "hello world");
    }

    #[test]
    fn test_normalize_confusables_nfc_vs_nfd() {
        // Confusable lookup operates on individual codepoints; NFC and NFD
        // should both work (combining marks aren't confusable targets).
        let nfc = "\u{00e9}"; // é as single codepoint
        let result = normalize_confusables(nfc, "latin", "numeric").unwrap();
        // é is not a confusable — it should pass through unchanged
        assert_eq!(result, nfc);
    }

    #[test]
    fn normalize_confusables_idempotent_when_fold_and_compose_interact() {
        // #522 regression, both interaction directions.
        //
        // (a) a fold exposes a composition. `¥` (U+00A5) folds to `Y`, carrying a combining
        //     grave (U+0340, which canonically decomposes to U+0300). The cluster composes
        //     to `¥`+U+0300 (yen has no precomposed grave); folding `¥`→`Y` leaves `Y`+U+0300,
        //     which composes to `Ỳ` (U+1EF2) — a non-confusable, so that is the fixed point.
        let once = normalize_confusables("\u{a5}\u{340}", "latin", "numeric").unwrap();
        assert_eq!(once, "\u{1ef2}"); // Ỳ
        assert_eq!(
            normalize_confusables(&once, "latin", "numeric").unwrap(),
            once
        );

        // (b) a composition exposes a *new* fold. `Ҫ` (U+04AA) folds to `C`, carrying a
        //     combining cedilla (U+0327); `C`+cedilla composes to `Ç` (U+00C7) — which is
        //     *itself* a confusable that folds to `C`. Only iterating to a fixed point
        //     reaches `C`; a single recompose would stop at the still-confusable `Ç`.
        let once = normalize_confusables("\u{04AA}\u{0327}", "latin", "numeric").unwrap();
        assert_eq!(once, "C");
        assert_eq!(
            normalize_confusables(&once, "latin", "numeric").unwrap(),
            once
        );
        assert!(!is_confusable(&once, "latin").unwrap());
    }

    /// The fixed point taken one pass at a time with no cap: what the fold must equal.
    fn fixed_point_by_passes(text: &str, script: &str, policy: &str) -> String {
        let mut cur = text.to_owned();
        loop {
            let next = normalize_confusables_cow(&cur, script, policy)
                .unwrap()
                .into_owned();
            if next == cur {
                return cur;
            }
            cur = next;
        }
    }

    /// The nightly fuzz run's input, as the `confusables` target decodes it: `Ҫ` folds
    /// to `C`, and then each pass composes one of the eight cedillas into `Ç` and folds
    /// it back to `C`. The eighth pass took the last one, so the loop ended with no pass
    /// left to confirm it and tripped its debug assertion. A ninth cedilla would have
    /// come back in the output, still confusable.
    #[test]
    fn a_fold_cycle_converges_past_the_pass_cap() {
        let text = "A. \u{FFFD}\u{FFFD}\u{3AA}\u{4AA}\u{327}\u{32A}\u{327}\u{327}\u{327}\
                    \u{327}\u{32A}\u{327}\u{327}\u{327}\u{32C}\u{FFFD}\u{F37C}\u{FFFD}\
                    \u{FFFD}\u{F37C}\u{FFFD}\u{FFFD}";
        let once = normalize_confusables(text, "latin", "numeric").unwrap();
        assert_eq!(
            once,
            "A. \u{FFFD}\u{FFFD}\u{3AA}C\u{32A}\u{32A}\u{32C}\u{FFFD}\u{F37C}\u{FFFD}\
             \u{FFFD}\u{F37C}\u{FFFD}\u{FFFD}"
        );
        assert_eq!(once, fixed_point_by_passes(text, "latin", "numeric"));
        assert_eq!(
            normalize_confusables(&once, "latin", "numeric").unwrap(),
            once
        );
        assert!(!is_confusable(&once, "latin").unwrap());
    }

    /// `skip_cycle` jumps over passes; the result must be the one the passes reach. The
    /// three cycles the tables hold ([`every_fold_cycle_is_a_self_loop`]), plus a
    /// precomposed and a cross-script way in, and the fold that moves a cedilla of a run
    /// after `g` to a U+0307 after the run, at run lengths either side of
    /// `CYCLE_RUN_MIN` and the pass cap, with context the skip must carry unchanged: a
    /// mark of a higher class after the run, a second run the first one blocks, a
    /// spacing mark that starts a run of its own, and a second cluster. The texts hold no
    /// digit, so the digit policy cannot change them.
    #[test]
    fn skipping_a_fold_cycle_matches_the_pass_by_pass_fixed_point() {
        let cycles = [
            ('C', '\u{327}'),
            ('c', '\u{327}'),
            ('i', '\u{309}'),
            ('\u{C7}', '\u{327}'),
            ('\u{4AA}', '\u{327}'),
            ('g', '\u{327}'),
        ];
        for (base, mark) in cycles {
            for n in 0..40 {
                let run: String = std::iter::repeat_n(mark, n).collect();
                for text in [
                    format!("{base}{run}"),
                    format!("x{base}{run}\u{301}\u{32A}y"),
                    format!("{base}{run}\u{328}{run}"),
                    format!("{base}{run}\u{9BE}{run}"),
                    format!("{base}{run} {base}{run}{run}\u{301}"),
                ] {
                    assert_eq!(
                        normalize_confusables(&text, "latin", "numeric").unwrap(),
                        fixed_point_by_passes(&text, "latin", "numeric"),
                        "{text:?}"
                    );
                }
            }
        }
    }

    /// The presets' and the pipeline's form of the loop, the fold then a normal form, must
    /// reach the fixed point its passes reach too.
    #[test]
    fn the_presets_slow_path_matches_their_passes() {
        let cycles = [
            ('C', '\u{327}'),
            ('c', '\u{327}'),
            ('i', '\u{309}'),
            ('g', '\u{327}'),
        ];
        for (base, mark) in cycles {
            for n in [0, 7, 8, 9, 17, 39] {
                let run: String = std::iter::repeat_n(mark, n).collect();
                for text in [
                    format!("{base}{run}"),
                    format!("x{base}{run}\u{301}\u{32A}y {base}{run}{run}"),
                    format!("{base}{run}\u{9BE}{run}\u{FF9E}"),
                ] {
                    for policy in [
                        DigitPolicy::Numeric,
                        DigitPolicy::Tr39,
                        DigitPolicy::Preserve,
                    ] {
                        for form in ["NFC", "NFKC"] {
                            let mut want = text.clone();
                            loop {
                                let mut buf = String::new();
                                let folded =
                                    if normalize_confusables_into(&want, "latin", policy, &mut buf)
                                        .unwrap()
                                    {
                                        buf.as_str()
                                    } else {
                                        want.as_str()
                                    };
                                let mut next = String::new();
                                crate::normalize::normalize_into(folded, form, &mut next).unwrap();
                                if next == want {
                                    break;
                                }
                                want = next;
                            }
                            let got =
                                converge_fold_then_normalize(text.clone(), "latin", policy, form)
                                    .unwrap();
                            assert_eq!(got, want, "{text:?} ({policy:?}, {form})");
                        }
                    }
                }
            }
        }
    }

    /// One pass per mark would make this quadratic: 200,000 passes over 400 KB.
    #[test]
    fn a_long_mark_stack_folds_in_a_few_passes() {
        let cedillas = format!("C{}", "\u{327}".repeat(200_000));
        assert_eq!(
            normalize_confusables(&cedillas, "latin", "numeric").unwrap(),
            "C"
        );
        let two = format!("{cedillas} i{}", "\u{309}".repeat(200_000));
        assert_eq!(
            normalize_confusables(&two, "latin", "numeric").unwrap(),
            "C i"
        );
    }

    /// A pass that never settles: the first character flips between `a` and `b`. Counts
    /// its calls.
    fn never_settles(
        calls: &std::cell::Cell<usize>,
    ) -> impl Fn(&str) -> Result<String, crate::ErrorRepr> + '_ {
        move |text| {
            calls.set(calls.get() + 1);
            let mut chars = text.chars();
            let first = if chars.next() == Some('a') { 'b' } else { 'a' };
            Ok(std::iter::once(first).chain(chars).collect())
        }
    }

    /// The error a loop returns when its budget runs out, as a caller sees it.
    #[track_caller]
    fn assert_did_not_converge<T: std::fmt::Debug>(result: Result<T, crate::ErrorRepr>) {
        let err = crate::Error::from(result.expect_err("an exhausted budget must be an error"));
        assert_eq!(err.kind(), crate::ErrorKind::ResourceLimit, "{err}");
        assert_eq!(err.code(), "fold_did_not_converge", "{err}");
    }

    /// A budget set inside another one gives the outer budget back when it ends, and the
    /// outer one gives back the real cap.
    #[test]
    fn a_nested_pass_budget_restores_the_outer_one() {
        with_pass_budget(3, || {
            assert_eq!(pass_budget(99), 3);
            with_pass_budget(1, || assert_eq!(pass_budget(99), 1));
            assert_eq!(pass_budget(99), 3);
        });
        assert_eq!(pass_budget(99), 99);
    }

    /// Running out of passes is an error in every build, not a debug assertion and the
    /// last iterate in release.
    #[test]
    fn a_fold_that_does_not_converge_is_an_error() {
        let calls = std::cell::Cell::new(0);
        assert_did_not_converge(converge_slow(
            "abc".to_owned(),
            &never_settles(&calls),
            &|_| false,
        ));
        let calls = std::cell::Cell::new(0);
        assert_did_not_converge(converge_span("abc", &never_settles(&calls), &|_| false));
    }

    /// A span's budget is `MAX_SPAN_PASSES` at every length, and a pass that never settles
    /// uses all of it and no more.
    #[test]
    fn a_span_has_the_same_pass_budget_at_every_length() {
        let counts: Vec<usize> = [1, 10, 1_000]
            .into_iter()
            .map(|len| {
                let calls = std::cell::Cell::new(0);
                let span = "a".repeat(len);
                assert_did_not_converge(converge_span(&span, &never_settles(&calls), &|_| false));
                calls.get()
            })
            .collect();
        assert_eq!(counts, [MAX_SPAN_PASSES; 3]);
    }

    /// The presets' pass: the fold, then the normal form `form`.
    fn fold_then(
        script: &'static str,
        form: &'static str,
        policy: DigitPolicy,
    ) -> impl Fn(&str) -> Result<String, crate::ErrorRepr> {
        move |text| {
            let mut buf = String::new();
            let folded = if normalize_confusables_into(text, script, policy, &mut buf)? {
                buf.as_str()
            } else {
                text
            };
            let mut out = String::new();
            crate::normalize::normalize_into(folded, form, &mut out)?;
            Ok(out)
        }
    }

    /// The passes `pass` takes from `span` one at a time with no cap, the last one
    /// confirming, and the fixed point they reach.
    fn passes_by_hand(
        span: &str,
        pass: &dyn Fn(&str) -> Result<String, crate::ErrorRepr>,
    ) -> (usize, String) {
        let mut cur = span.to_owned();
        let mut passes = 0;
        loop {
            passes += 1;
            let next = pass(&cur).unwrap();
            if next == cur {
                return (passes, cur);
            }
            cur = next;
        }
    }

    /// `g` + U+0327 composes to `ģ`, which folds to `ġ`: each pass turns one cedilla of a
    /// stack into a U+0307, so a pass changes two runs. The passes a stack takes, and the
    /// calls of the pass, are the same at every length, under the fold's own pass and the
    /// presets' fold-then-NFC pass.
    #[test]
    fn a_fold_that_moves_a_mark_takes_the_same_passes_at_every_length() {
        let folds = folds("latin", false, false);
        let fold = fold_pass("latin", "numeric");
        let then_nfc = fold_then("latin", "NFC", DigitPolicy::Numeric);
        let passes: [&dyn Fn(&str) -> Result<String, crate::ErrorRepr>; 2] = [&fold, &then_nfc];
        for pass in passes {
            let cost = |n: usize| {
                let span: String = std::iter::once('g')
                    .chain(std::iter::repeat_n('\u{327}', n))
                    .collect();
                let calls = std::cell::Cell::new(0);
                let counted = |text: &str| {
                    calls.set(calls.get() + 1);
                    pass(text)
                };
                let (settled, taken) = span_fixed_point(&span, &counted, &folds)
                    .unwrap_or_else(|e| panic!("g + {n} cedillas: {e:?}"));
                let dots: String = std::iter::repeat_n('\u{307}', n - 1).collect();
                assert_eq!(settled, format!("\u{121}{dots}"), "g + {n} cedillas");
                (taken, calls.get())
            };
            let costs: Vec<(usize, usize)> = [40, 400, 4_000].into_iter().map(cost).collect();
            assert_eq!(costs, [costs[0]; 3]);
        }
        let settled =
            normalize_confusables(&format!("g{}", "\u{327}".repeat(200)), "latin", "numeric")
                .unwrap();
        assert_eq!(settled, format!("\u{121}{}", "\u{307}".repeat(199)));
        assert!(!is_confusable(&settled, "latin").unwrap());
    }

    /// Every span of a base and a run of one mark that the tables allow and whose passes
    /// grow with the run, under the fold's own pass or the presets' fold-then-NFC pass:
    /// `(script, base, mark)`. A base is a table key, the key with one of its marks left
    /// out, or a key that folds to one of those.
    fn growing_spans() -> &'static [(&'static str, char, char)] {
        static SPANS: std::sync::OnceLock<Vec<(&'static str, char, char)>> =
            std::sync::OnceLock::new();
        SPANS.get_or_init(|| {
            use std::collections::{BTreeMap, BTreeSet};
            use unicode_normalization::UnicodeNormalization;

            let mut growing = Vec::new();
            for script in ["latin", "cyrillic", "arabic", "hebrew"] {
                let map = tables::resolve_confusable_map(script).unwrap();
                let mut marks: BTreeMap<char, BTreeSet<char>> = BTreeMap::new();
                for (&key, _) in map.entries() {
                    let nfd: Vec<char> = std::iter::once(key).nfd().collect();
                    for (i, &mark) in nfd.iter().enumerate().skip(1) {
                        let rest: String = nfd
                            .iter()
                            .enumerate()
                            .filter(|&(j, _)| j != i)
                            .map(|(_, &c)| c)
                            .nfc()
                            .collect();
                        let mut chars = rest.chars();
                        if let (Some(base), None) = (chars.next(), chars.next()) {
                            marks.entry(base).or_default().insert(mark);
                            marks.entry(key).or_default().insert(mark);
                        }
                    }
                }
                let mut spans: BTreeSet<(char, char)> = marks
                    .iter()
                    .flat_map(|(&base, ms)| ms.iter().map(move |&m| (base, m)))
                    .collect();
                for (&key, value) in map.entries() {
                    if let Some(ms) = value.chars().last().and_then(|v| marks.get(&v)) {
                        spans.extend(ms.iter().map(|&m| (key, m)));
                    }
                }
                let fold = fold_pass(script, "numeric");
                let then_nfc = fold_then(script, "NFC", DigitPolicy::Numeric);
                let passes: [&dyn Fn(&str) -> Result<String, crate::ErrorRepr>; 2] =
                    [&fold, &then_nfc];
                for (base, mark) in spans {
                    let span = |n: usize| -> String {
                        std::iter::once(base)
                            .chain(std::iter::repeat_n(mark, n))
                            .collect()
                    };
                    if passes.iter().any(|pass| {
                        passes_by_hand(&span(16), pass).0 > passes_by_hand(&span(8), pass).0
                    }) {
                        growing.push((script, base, mark));
                    }
                }
            }
            growing
        })
    }

    /// The tables' spans whose passes grow with a run of one mark, and the budget. Each
    /// folds to one of the three fold cycles ([`every_fold_cycle_is_a_self_loop`]) or to
    /// the fold that moves a mark, `g` + U+0327, by way of a precomposed or cross-script
    /// base. [`skip_cycle`] skips every one, under the fold's own pass and the presets'
    /// fold-then-NFC pass: each settles at the fixed point its passes reach at each length
    /// either side of where a run reaches [`CYCLE_RUN_MIN`] and of where the skip can start,
    /// and in no more passes at 64 marks than at 40. The spans hold no digit, so the digit
    /// policy cannot change them.
    ///
    /// The worst takes 19 passes, under the fold-then-NFC pass, on `g` and 17 cedillas or
    /// more. The cedillas go one a pass until the run of U+0307 holds [`CYCLE_RUN_MIN`]
    /// copies, and the fewer than [`CYCLE_RUN_MIN`] left then, after a skip or without one,
    /// go one a pass too.
    #[test]
    fn every_span_whose_passes_grow_with_a_run_is_skipped() {
        use std::collections::BTreeSet;
        use unicode_normalization::UnicodeNormalization;

        let spans = growing_spans();
        let roots: BTreeSet<(&str, char, char)> = spans
            .iter()
            .map(|&(script, base, mark)| {
                let folded = passes_by_hand(&base.to_string(), &fold_pass(script, "numeric")).1;
                let last = folded.chars().last().unwrap();
                (script, std::iter::once(last).nfd().next().unwrap(), mark)
            })
            .collect();
        assert_eq!(
            roots.into_iter().collect::<Vec<_>>(),
            [
                ("latin", 'C', '\u{327}'),
                ("latin", 'c', '\u{327}'),
                ("latin", 'g', '\u{327}'),
                ("latin", 'i', '\u{309}'),
            ]
        );
        assert_eq!(spans.len(), 150);

        let mut worst = (0, String::new());
        for &(script, base, mark) in spans {
            let folds = folds(script, false, false);
            let fold = fold_pass(script, "numeric");
            let then_nfc = fold_then(script, "NFC", DigitPolicy::Numeric);
            let passes: [(&str, &dyn Fn(&str) -> Result<String, crate::ErrorRepr>); 2] =
                [("fold", &fold), ("fold then NFC", &then_nfc)];
            for (name, pass) in passes {
                let mut taken_at = |n: usize| {
                    let span: String = std::iter::once(base)
                        .chain(std::iter::repeat_n(mark, n))
                        .collect();
                    let (got, taken) = span_fixed_point(&span, pass, &folds).unwrap_or_else(|e| {
                        panic!("{base:?} + {n} x {mark:?} ({script}, {name}): {e:?}")
                    });
                    if n < 40 {
                        assert_eq!(
                            got,
                            passes_by_hand(&span, pass).1,
                            "{base:?} + {n} x {mark:?} ({script}, {name})"
                        );
                    }
                    if taken > worst.0 {
                        worst = (taken, format!("{span:?} ({name})"));
                    }
                    taken
                };
                for n in [0, 1, 2, 7, 8, 9, 15, 16, 17, 18, 24] {
                    taken_at(n);
                }
                assert_eq!(taken_at(64), taken_at(40), "{base:?} x {mark:?} ({name})");
            }
        }
        assert_eq!(worst.0, 19, "{worst:?}");
        assert!(worst.0 < MAX_SPAN_PASSES);
    }

    /// With a budget of one pass, each loop over the fold meets input that needs more, and
    /// returns the error rather than the text it had reached. With the real budget the
    /// same input settles.
    mod a_budget_of_one {
        use super::*;

        const STACK: &str = "C\u{327}\u{327}\u{327}";

        fn both<T: std::fmt::Debug>(call: impl Fn() -> Result<T, crate::ErrorRepr>) {
            assert_did_not_converge(with_pass_budget(1, &call));
            call().expect("the real budget settles this input");
        }

        /// `normalize_confusables_fixed_cow`, `converge_slow` and `converge_span`.
        #[test]
        fn the_fold() {
            both(|| normalize_confusables(STACK, "latin", "numeric"));
        }

        /// The public Rust functions, which the Node, Ruby, Java and C bindings call:
        /// the error comes back to the caller, not a panic and not the last iterate.
        #[test]
        fn the_public_functions() {
            use crate::api::{self, DisarmStr, TargetScript};

            fn public<T: std::fmt::Debug>(call: impl Fn() -> Result<T, crate::Error>) {
                let err = with_pass_budget(1, &call).expect_err("an exhausted budget is an error");
                assert_eq!(err.kind(), crate::ErrorKind::ResourceLimit, "{err}");
                assert_eq!(err.code(), "fold_did_not_converge", "{err}");
                call().expect("the real budget settles this input");
            }

            public(|| api::normalize_confusables(STACK, TargetScript::Latin));
            for policy in [
                api::DigitPolicy::Numeric,
                api::DigitPolicy::Tr39,
                api::DigitPolicy::Preserve,
            ] {
                public(|| {
                    api::NormalizeConfusables::new()
                        .digit_policy(policy)
                        .try_run(STACK)
                });
            }
            public(|| STACK.normalize_confusables(TargetScript::Latin));
        }

        /// The presets' confusables-then-NFC loop: U+04AA folds to `C`, which composes
        /// with the cedilla into a source the next pass folds. (The cedilla stack would
        /// not reach it: `canonicalize` drops a repeated mark first.)
        #[test]
        fn the_presets_fold_then_nfc() {
            both(|| crate::presets::canonicalize("\u{4AA}\u{327}"));
        }

        /// The outer loop of the cross-script mark strip: removing U+0489 exposes a
        /// composition the fold must take on another pass.
        #[test]
        fn the_mark_strip() {
            both(|| crate::presets::canonicalize_strict("C\u{489}\u{327}"));
        }

        /// A key builder iterated under a digit policy other than the default.
        #[test]
        fn a_policy_key_builder() {
            both(|| crate::presets::search_key_with("\u{A760}", None, DigitPolicy::Tr39));
        }

        /// `Step::FixedPoint` with the cycle skip, in `skeleton_key`.
        #[test]
        fn a_fixed_point_step_with_the_cycle_skip() {
            both(|| crate::presets::skeleton_key(STACK, "numeric"));
        }

        /// `Step::FixedPoint` without it, in `catalog_key`: the fold turns U+1D14 into
        /// U+01DD `o`, and the next pass romanizes U+01DD.
        #[test]
        fn a_fixed_point_step_without_the_cycle_skip() {
            both(|| crate::presets::catalog_key("\u{1D14}", None, false));
        }

        /// A profile's whole-pipeline loop: the control strip lets the next pass compose.
        #[test]
        fn a_profile() {
            let web = crate::pipeline::get_pipeline("normalize_web_input")
                .unwrap()
                .unwrap();
            both(|| web.process("e\u{8}\u{301}"));
        }

        /// A profile's confusables step, iterated against the profile's normal form.
        #[test]
        fn a_profile_fold_step() {
            let web = crate::pipeline::get_pipeline("normalize_web_input")
                .unwrap()
                .unwrap();
            both(|| web.process(STACK));
        }
    }

    /// A fold cycle that took two passes to come round would change the string in two
    /// places, or change the starter, and `skip_cycle` would not recognize it: the fold
    /// would take one pass per mark and run out of them on a long run. So every cycle in
    /// the graph of "marks compose onto this fold output, and the result folds to that
    /// one" must be a self loop, and the longest path through it must leave the span
    /// budget room for a cycle's run. These are the ones the tables hold.
    ///
    /// The marks compose one at a time, several at once (U+1E09 is `c` with a cedilla
    /// and an acute), or through the excluded-composition map compose-at-lookup reads
    /// (U+05E9 U+05C2 to U+FB2B).
    #[test]
    fn every_fold_cycle_is_a_self_loop() {
        use std::collections::{BTreeMap, BTreeSet};
        use unicode_normalization::char::canonical_combining_class;
        use unicode_normalization::UnicodeNormalization;

        let marks: Vec<char> = (0u32..=0x10_FFFF)
            .filter_map(char::from_u32)
            .filter(|&c| canonical_combining_class(c) > 0)
            .collect();
        // Every primary composite of more than one mark, with its decomposition.
        let multi: Vec<(Vec<char>, char)> = (0u32..=0x10_FFFF)
            .filter_map(char::from_u32)
            .filter_map(|x| {
                let nfd: Vec<char> = std::iter::once(x).nfd().collect();
                let primary = nfd.iter().copied().nfc().eq(std::iter::once(x));
                (nfd.len() > 2 && primary).then_some((nfd, x))
            })
            .collect();
        assert!(multi.len() > 500, "{}", multi.len());
        let excluded: Vec<(Vec<char>, char)> = crate::compose::EXCLUDED_COMPOSITIONS
            .entries()
            .map(|(key, &x)| (key.chars().collect(), x))
            .collect();
        assert!(excluded.len() > 50, "{}", excluded.len());

        let mut self_loops = Vec::new();
        let (mut considered, mut reached) = ([0usize; 3], [0usize; 3]);
        for script in ["latin", "cyrillic", "arabic", "hebrew"] {
            let map = tables::resolve_confusable_map(script).unwrap();
            let starters: BTreeSet<char> = map
                .entries()
                .filter_map(|(_, value)| value.chars().last())
                .collect();
            let mut edges: BTreeMap<char, BTreeSet<char>> = BTreeMap::new();
            for &v in &starters {
                let base: Vec<char> = std::iter::once(v).nfd().collect();
                // `(how, the marks, the composite)`.
                let mut composites: Vec<(usize, String, char)> = Vec::new();
                for &m in &marks {
                    let composed: Vec<char> = [v, m].into_iter().nfc().collect();
                    if let [x] = composed[..] {
                        composites.push((0, m.to_string(), x));
                    }
                }
                for (how, list) in [(1, &multi), (2, &excluded)] {
                    for (key, x) in list {
                        if key.len() > base.len() + usize::from(how == 1) && key.starts_with(&base)
                        {
                            composites.push((how, key[base.len()..].iter().collect(), *x));
                        }
                    }
                }
                for (how, added, x) in composites {
                    considered[how] += 1;
                    let Some(w) = map.get(&x).and_then(|value| value.chars().last()) else {
                        continue;
                    };
                    reached[how] += 1;
                    if w == v {
                        self_loops.push((script, v, added));
                    } else {
                        edges.entry(v).or_default().insert(w);
                    }
                }
            }
            // Kahn's algorithm: an acyclic graph empties, and the order it empties in
            // gives the longest path.
            let mut indegree: BTreeMap<char, usize> = BTreeMap::new();
            for (&v, ws) in &edges {
                indegree.entry(v).or_default();
                for &w in ws {
                    *indegree.entry(w).or_default() += 1;
                }
            }
            let mut ready: Vec<char> = indegree
                .iter()
                .filter(|&(_, &n)| n == 0)
                .map(|(&v, _)| v)
                .collect();
            let mut depth: BTreeMap<char, usize> = BTreeMap::new();
            let mut removed = 0;
            while let Some(v) = ready.pop() {
                removed += 1;
                let here = depth.get(&v).copied().unwrap_or(0);
                for w in edges.get(&v).into_iter().flatten() {
                    let d = depth.entry(*w).or_default();
                    *d = (*d).max(here + 1);
                    let n = indegree.get_mut(w).unwrap();
                    *n -= 1;
                    if *n == 0 {
                        ready.push(*w);
                    }
                }
            }
            assert_eq!(removed, indegree.len(), "a longer fold cycle ({script})");
            let longest = depth.values().copied().max().unwrap_or(0);
            assert!(longest <= 1, "a chain of {longest} folds ({script})");
        }
        assert_eq!(
            self_loops,
            [
                ("latin", 'C', "\u{327}".to_owned()),
                ("latin", 'c', "\u{327}".to_owned()),
                ("latin", 'i', "\u{309}".to_owned()),
            ]
        );
        // Each way of composing meets the starters, and today no composite of several
        // marks, and no excluded composition, folds at all.
        assert!(considered.iter().all(|&n| n > 0), "{considered:?}");
        assert_eq!(reached[1..], [0, 0]);
    }

    /// `skip_cycle` assumes a pass takes fewer than `CYCLE_RUN_MIN - 2` copies of a run:
    /// at most one less than the longest canonical decomposition by composition, and two
    /// more at the ends.
    #[test]
    fn the_cycle_run_minimum_clears_what_one_pass_can_take() {
        use unicode_normalization::UnicodeNormalization;
        let longest = (0u32..=0x10_FFFF)
            .filter_map(char::from_u32)
            .map(|c| std::iter::once(c).nfd().count())
            .max()
            .unwrap();
        assert_eq!(longest, 4);
        assert!(CYCLE_RUN_MIN > (longest - 1) + 2);
    }

    /// `converge_slow` folds span by span. That is the whole-string fold only if what a
    /// span folds to never joins the span before it. A span's output starts with a table
    /// value, or with the NFC of the character that starts it, grown by composition. So
    /// every table value, every such NFC, and every primary composite built on a
    /// character that starts a unit must start one.
    #[test]
    fn a_span_folds_as_it_does_in_place() {
        use crate::compose::starts_unit;
        use unicode_normalization::UnicodeNormalization;
        for script in ["latin", "cyrillic", "arabic", "hebrew"] {
            let map = tables::resolve_confusable_map(script).unwrap();
            for (&key, value) in map.entries() {
                let first = value.chars().next().unwrap();
                assert!(starts_unit(first), "U+{:04X} ({script})", key as u32);
            }
        }
        for c in (0u32..=0x10_FFFF).filter_map(char::from_u32) {
            if starts_unit(c) {
                let first = std::iter::once(c).nfc().next().unwrap();
                assert!(starts_unit(first), "NFC of U+{:04X}", c as u32);
            }
            let nfd: Vec<char> = std::iter::once(c).nfd().collect();
            if nfd.len() > 1 && starts_unit(nfd[0]) && nfd.into_iter().nfc().eq(std::iter::once(c))
            {
                assert!(starts_unit(c), "composite U+{:04X}", c as u32);
            }
        }
    }

    #[test]
    fn confusable_table_values_are_non_empty() {
        // The fold never deletes content because every table value is non-empty — a
        // lookup always yields at least one output char. Asserted directly over the
        // tables (deterministic), replacing the former char-count proptest which no
        // longer holds once fold∘compose iterates to a fixed point (#522).
        for target in crate::api::TargetScript::ALL {
            let script = target.as_str();
            let map = tables::resolve_confusable_map(script).unwrap();
            for (&key, &value) in map.entries() {
                assert!(
                    !value.is_empty(),
                    "empty confusable mapping for U+{:04X} ({script})",
                    key as u32
                );
            }
        }
    }

    // ── Property-based tests ─────────────────────────────────────────

    mod proptest_properties {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(1000))]

            /// Normalizing confusables is idempotent: applying it twice
            /// yields the same result as applying it once. It holds because the
            /// fold iterates to a fixed point (#522), not because of the table's
            /// shape: 35 Latin rows map to a non-ASCII value (U+0101 to U+00E3),
            /// and the non-latin tables hold ASCII sources. The Lean
            /// model in `formal/lean/Confusables` proves idempotence from
            /// convergence alone.
            #[test]
            fn normalize_confusables_idempotent(s in "\\PC*") {
                let once = normalize_confusables(&s, "latin", "numeric").unwrap();
                let twice = normalize_confusables(&once, "latin", "numeric").unwrap();
                prop_assert_eq!(&once, &twice,
                    "normalize_confusables is not idempotent on: {:?}", s);
            }

            /// After normalizing confusables, is_confusable must return false.
            /// This is the completeness invariant: if the table is self-consistent,
            /// no confusable characters survive normalization.
            #[test]
            fn normalized_is_not_confusable(s in "\\PC*") {
                let normalized = normalize_confusables(&s, "latin", "numeric").unwrap();
                let still_confusable = is_confusable(&normalized, "latin").unwrap();
                prop_assert!(!still_confusable,
                    "is_confusable returned true after normalize_confusables on: {:?} → {:?}",
                    s, normalized);
            }

            /// The fold never *annihilates* content: non-empty input yields non-empty
            /// output. A stronger char-count guarantee (`result >= composed input`) no
            /// longer holds since #522 — iterating fold∘compose to a fixed point can
            /// legitimately shorten the string (`Ҫ`+◌̧ → `Ç` → `C`, the cedilla absorbed
            /// then discarded because completeness forces the confusable `Ç` to fold to
            /// `C`). The "no table value is empty" guarantee that underpinned the old
            /// count check is asserted directly and deterministically by
            /// [`confusable_table_values_are_non_empty`].
            #[test]
            fn fold_never_annihilates_content(s in "\\PC+") {
                let result = normalize_confusables(&s, "latin", "numeric").unwrap();
                prop_assert!(!result.is_empty(),
                    "non-empty input {:?} normalized to empty", s);
            }

            /// The in-place fold is one pass of the table over each character, and it
            /// says so exactly when that pass changes the text: `false` means the input is
            /// the result and `out` was not touched, `true` means `out` holds it. Drawn
            /// from text with the table's own sources mixed in, under every target and
            /// policy, so the no-op answer is tested where it could be wrong.
            #[test]
            fn the_fold_into_reports_exactly_the_text_it_changes(
                parts in prop::collection::vec(
                    prop_oneof![
                        "\\PC{0,4}",
                        "[ -~]{0,6}",
                        prop::sample::select(latin_sources()).prop_map(String::from),
                    ],
                    0..12,
                ),
                target in prop::sample::select(vec!["latin", "cyrillic", "arabic", "hebrew"]),
                policy in prop::sample::select(vec![
                    DigitPolicy::Numeric,
                    DigitPolicy::Tr39,
                    DigitPolicy::Preserve,
                ]),
            ) {
                let text = parts.concat();
                let map = tables::resolve_confusable_map(target);
                let tr39 = policy == DigitPolicy::Tr39 && target == "latin";
                let preserve = policy == DigitPolicy::Preserve;
                let mut want = String::new();
                for ch in text.chars() {
                    match lookup_with_policy(map, ch, tr39, preserve) {
                        Some(to) => want.push_str(to),
                        None => want.push(ch),
                    }
                }
                let mut out = String::from("spare");
                let changed = normalize_confusables_into(&text, target, policy, &mut out).unwrap();
                if changed {
                    prop_assert_eq!(&out, &want);
                    prop_assert_ne!(&want, &text);
                } else {
                    prop_assert_eq!(&want, &text);
                    prop_assert_eq!(out.as_str(), "spare");
                }
            }
        }

        /// Every source of the latin table, for the strategy above.
        fn latin_sources() -> Vec<char> {
            tables::resolve_confusable_map("latin")
                .map(|map| map.entries().map(|(&source, _)| source).collect())
                .unwrap_or_default()
        }
    }

    /// The in-place fold names a pass that changes nothing, and leaves `out` alone then.
    #[test]
    fn the_fold_into_reports_a_pass_that_changes_nothing() {
        for policy in [
            DigitPolicy::Numeric,
            DigitPolicy::Tr39,
            DigitPolicy::Preserve,
        ] {
            let mut out = String::from("spare");
            for text in ["", "paypal", "日本語 café"] {
                assert!(
                    !normalize_confusables_into(text, "latin", policy, &mut out).unwrap(),
                    "{policy:?} {text:?}"
                );
                assert_eq!(out, "spare");
            }
            assert!(
                normalize_confusables_into("p\u{0430}ypal", "latin", policy, &mut out).unwrap()
            );
            assert_eq!(out, "paypal");
            // The cyrillic table maps ASCII sources, so ASCII is a change there.
            assert!(normalize_confusables_into("a", "cyrillic", policy, &mut out).unwrap());
            assert_eq!(out, "\u{0430}");
        }
        // The target is still validated when nothing would change.
        let mut out = String::new();
        assert!(normalize_confusables_into("", "klingon", DigitPolicy::Numeric, &mut out).is_err());
    }

    /// No ASCII character is a latin-table source under any digit policy, which is what
    /// lets the in-place fold answer "no change" for ASCII text without a lookup per byte.
    #[test]
    fn no_ascii_character_folds_under_the_latin_target() {
        let map = tables::resolve_confusable_map("latin");
        for policy in [
            DigitPolicy::Numeric,
            DigitPolicy::Tr39,
            DigitPolicy::Preserve,
        ] {
            let tr39 = policy == DigitPolicy::Tr39;
            let preserve = policy == DigitPolicy::Preserve;
            let folded: Vec<char> = (0u8..0x80)
                .map(char::from)
                .filter(|&ch| lookup_with_policy(map, ch, tr39, preserve).is_some())
                .collect();
            assert!(folded.is_empty(), "{policy:?}: {folded:?}");
        }
    }
}

/// The TR39 prototype classes disarm's table deliberately keeps apart (#650).
///
/// `confusables_to_latin.tsv` maps every member of the capital-I family to `I` — fullwidth
/// `Ｉ`, math `𝓘`, Cyrillic `І`, Greek `Ι`, Cherokee `Ꮥ` all arrive there. TR39 goes one
/// step further and puts `I`, `l` and `1` in a single class, with `O` and `0` in another.
/// disarm stops short on purpose: those last merges are between *ASCII* characters, so
/// they cost nothing to spot and everything to apply — `paypaI` and `paypal` become one
/// token, and so do `SKU-100` and `SKU-1O0`.
///
/// This applies that last step, for the one caller that wants it: a key whose only job is
/// to make two confusable identifiers collide, and whose output is never displayed.
///
/// TR39's three printable ASCII rows live here for the same reason (#1236): `"` to `''`,
/// the backtick to `'`, and `|` to `l`. The latin table carried them until 0.20.0, and
/// every text surface applied them, so 0 of the 13 pure-ASCII JSON files in the repository
/// parsed after `canonicalize` and `<|im_end|>` reached a model as `<lim_endl>`. UTS #39
/// section 6.1: a skeleton "should definitely not be used as a normalization". None of the
/// three has case, so the rule below does not constrain them.
///
/// **It must run on cased text.** Applied before a case fold the letter half costs six
/// collision groups in the 235,976 entries of `/usr/share/dict/words`; applied after, when
/// `I ≡ l` has become `i ≡ l`, it costs 264 — `boiling`/`bolling`, `doit`/`dolt`,
/// `ail`/`all`. A factor of 44, and the reason this is a separate builder rather than a
/// flag on `catalog_key`, which folds case at step 3 and cannot be reordered (#419).
///
/// The digit half rides on [`DigitPolicy::Tr39`], which is the same reading it already
/// selects elsewhere — non-Latin digits fold toward letters, "correct for an identifier
/// skeleton, ruinous for a field carrying a number". Under `Numeric` and `Preserve` the
/// digits stay digits and only the letter half applies.
pub(crate) fn prototype_fold_into(input: &str, digits: DigitPolicy, out: &mut String) -> bool {
    let fold_digits = matches!(digits, DigitPolicy::Tr39);
    // Nothing here is multi-byte, so a scan for the sources is exact and cheap.
    let hit = input.bytes().any(|b| {
        matches!(b, b'I' | b'"' | b'`' | b'|') || (fold_digits && (b == b'1' || b == b'0'))
    });
    if !hit {
        return false;
    }
    out.clear();
    out.reserve(input.len());
    for c in input.chars() {
        match c {
            // TR39's prototype for the I-family is `l`, not `I`, and `|` is in that class.
            'I' | '|' => out.push('l'),
            '1' if fold_digits => out.push('l'),
            '0' if fold_digits => out.push('O'),
            // Two apostrophes, as TR39 writes the prototype.
            '"' => out.push_str("''"),
            '`' => out.push('\''),
            other => out.push(other),
        }
    }
    true
}

#[cfg(test)]
mod prototype_fold_tests {
    use super::*;

    fn fold(s: &str, d: DigitPolicy) -> String {
        let mut out = String::new();
        if prototype_fold_into(s, d, &mut out) {
            out
        } else {
            s.to_owned()
        }
    }

    /// The letter half is unconditional; the digit half is not.
    #[test]
    fn the_two_halves_are_separately_gated() {
        for policy in [DigitPolicy::Numeric, DigitPolicy::Preserve] {
            assert_eq!(
                fold("paypaI", policy),
                "paypal",
                "letter half is unconditional"
            );
            assert_eq!(fold("SKU-1O0", policy), "SKU-1O0", "digits untouched");
        }
        assert_eq!(fold("paypaI", DigitPolicy::Tr39), "paypal");
        assert_eq!(fold("SKU-1O0", DigitPolicy::Tr39), "SKU-lOO");
    }

    /// The borrow signal must be exact: `false` means the caller keeps its input.
    #[test]
    fn it_reports_whether_it_changed_anything() {
        let mut out = String::new();
        assert!(!prototype_fold_into("paypal", DigitPolicy::Tr39, &mut out));
        assert!(!prototype_fold_into(
            "no digits here",
            DigitPolicy::Numeric,
            &mut out
        ));
        assert!(!prototype_fold_into(
            "SKU-100",
            DigitPolicy::Numeric,
            &mut out
        ));
        assert!(prototype_fold_into("SKU-100", DigitPolicy::Tr39, &mut out));
        assert!(prototype_fold_into(
            "paypaI",
            DigitPolicy::Numeric,
            &mut out
        ));
    }

    /// Lowercase `o` is NOT in the O class here, because this runs before the case fold
    /// that merges it with `O` anyway. Adding it would be the 264-collision version.
    #[test]
    fn lowercase_o_is_left_alone() {
        assert_eq!(fold("book", DigitPolicy::Tr39), "book");
        assert_eq!(fold("BOOK", DigitPolicy::Tr39), "BOOK");
    }

    /// TR39's three printable ASCII rows fold here, for the skeleton, and under every digit
    /// policy, since none of the three is a digit (#1236).
    #[test]
    fn the_three_ascii_rows_fold_here() {
        for policy in [
            DigitPolicy::Numeric,
            DigitPolicy::Preserve,
            DigitPolicy::Tr39,
        ] {
            assert_eq!(fold(r#"{"q": "a | b"}"#, policy), "{''q'': ''a l b''}");
            assert_eq!(fold("`x`", policy), "'x'");
            assert_eq!(fold("paypa|", policy), "paypal");
        }
        let mut out = String::new();
        for s in ["a|b", "a\"b", "a`b"] {
            assert!(
                prototype_fold_into(s, DigitPolicy::Numeric, &mut out),
                "{s}"
            );
        }
    }

    /// And the latin table holds no ASCII source, so no text surface rewrites printable
    /// ASCII: 0 of the 13 pure-ASCII JSON files in the repository parsed after
    /// `canonicalize` while it held the three (#1236).
    #[test]
    fn the_latin_table_has_no_ascii_source() {
        let rewritten: Vec<char> = (0u8..0x80)
            .filter(|&b| crate::tables::is_ascii_confusable_latin(b))
            .map(char::from)
            .collect();
        assert!(rewritten.is_empty(), "{rewritten:?}");
        for c in (0u8..0x80).map(char::from) {
            let s = format!("x{c}y");
            assert_eq!(normalize_confusables(&s, "latin", "numeric").unwrap(), s);
        }
    }

    /// Non-ASCII passes through untouched — the confusables fold ran before this.
    #[test]
    fn non_ascii_is_not_this_steps_business() {
        assert_eq!(fold("Ω→café", DigitPolicy::Tr39), "Ω→café");
    }
}
