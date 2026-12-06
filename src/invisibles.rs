//! Layer 1 (pure-Rust core): stripping of invisible and non-interchange code
//! point classes that survive NFKC and the existing zero-width/bidi passes
//! (#413). No pyo3.
//!
//! These are the "ASCII smuggling" surface — Unicode Tags and variation
//! selectors weaponized as covert channels into LLMs (2024–25) — plus the
//! adjacent non-interchange classes (Combining Grapheme Joiner, noncharacters,
//! Private Use Area). The crates.io surface is
//! `crate::api::{strip_tags, strip_variation_selectors, strip_noncharacters, strip_pua}`.
//!
//! None of this is a blanket delete: a well-formed emoji **subdivision flag**
//! (`U+1F3F4` + tag letters + `U+E007F`, e.g. the Scotland flag) is preserved,
//! and a rendering-context policy keeps the emoji/text presentation selectors
//! `U+FE0E`/`U+FE0F` after a base character.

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

/// Per-preset policy for [`strip_invisible_classes`].
#[derive(Clone, Copy)]
pub(crate) struct StripPolicy {
    /// Strip Private Use Area code points. Comparison presets do; the rendering
    /// preset (`display_clean`) preserves them (private agreement / icon fonts).
    pub strip_pua: bool,
    /// Keep `U+FE0E`/`U+FE0F` (text/emoji presentation selectors) when they
    /// follow a base character — a rendering-context carve-out. Comparison
    /// presets strip every variation selector.
    pub keep_presentation_vs: bool,
    /// This preset's bit in [`crate::tables::keycap_later_steps`] under `digit_policy="numeric"`
    /// (one of the `LATER_*` constants), or `0`: which characters a later step of the preset
    /// folds into a keycap base (the bit) or removes (the bit shifted left by 12), so the keycap
    /// rule can read the keycap the preset will output (#1280, #1281). [`StripPolicy::under`]
    /// moves it to the call's digit policy.
    pub later: u32,
    /// Whether a later step of the preset transliterates under the caller's `lang`. The table
    /// is measured with no language, and a language folds and removes its own characters, so
    /// the step reads the language's answer where it differs (#1285). `sort_key` only.
    pub later_lang: bool,
}

/// What a preset's later steps do to a character under the caller's language, where that
/// differs from what they do with none (#1285). The keycap rule reads this in place of
/// [`crate::tables::keycap_later_steps`], which is measured with no language: under
/// `lang="ja"`, `sort_key` removes `U+30FC`, which the default turns into `-`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LangFate {
    /// The language removes it.
    Removed,
    /// The language turns it into text that ends in a keycap base.
    KeycapBase,
    /// The language keeps it as text that ends in no keycap base.
    Kept,
}

/// The caller's language as the keycap rule reads it: a character's [`LangFate`] where the
/// language moves it, `None` where the table decides. [`no_lang`] for every preset whose policy
/// has no [`StripPolicy::later_lang`].
///
/// A type parameter rather than `Option<&dyn Fn>`, so each kind of caller gets its own copy of
/// the step. With a trait object, the `None` that `canonicalize` passed left the vtable slot
/// undefined, LLVM filled it with the one vtable in the crate, and `canonicalize` linked
/// `sort_key`'s rows and the pinyin table behind them: 690 KB on `wasm32`, against 408 KB.
pub(crate) trait LangRows: Fn(char) -> Option<LangFate> {}
impl<F: Fn(char) -> Option<LangFate>> LangRows for F {}

/// The [`LangRows`] of a preset with no language to read: the table decides every character.
pub(crate) fn no_lang(_: char) -> Option<LangFate> {
    None
}

/// The `later` bits of the four presets whose later steps move a keycap, under the `numeric`
/// digit policy. `tr39` is the next bit up and `preserve` the one after, as
/// `scripts/gen_keycap_later_steps.py` writes them.
pub(crate) const LATER_CANONICALIZE: u32 = 1;
pub(crate) const LATER_CANONICALIZE_STRICT: u32 = 1 << 3;
pub(crate) const LATER_SORT_KEY: u32 = 1 << 6;
pub(crate) const LATER_SKELETON_KEY: u32 = 1 << 9;

impl StripPolicy {
    /// The policy for a call under `digits`: a preset folds and removes different characters
    /// under each digit policy (`tr39` folds `0` to `O`, so fewer bases end in a digit).
    #[must_use]
    pub(crate) const fn under(self, digits: crate::confusables::DigitPolicy) -> Self {
        let shift = match digits {
            crate::confusables::DigitPolicy::Numeric => 0,
            crate::confusables::DigitPolicy::Tr39 => 1,
            crate::confusables::DigitPolicy::Preserve => 2,
        };
        Self {
            later: self.later << shift,
            ..self
        }
    }
}

/// Unicode Tags block (`U+E0000`–`U+E007F`) — the "ASCII smuggling" channel.
#[inline]
pub(crate) fn is_tag(ch: char) -> bool {
    matches!(ch, '\u{E0000}'..='\u{E007F}')
}

/// Tag *letters* `U+E0061`–`U+E007A` — the payload of an emoji tag sequence.
#[inline]
fn is_tag_letter(ch: char) -> bool {
    matches!(ch, '\u{E0061}'..='\u{E007A}')
}

/// The code points Unicode marks `Default_Ignorable_Code_Point=Yes` that no other
/// predicate here covers (#813, #1103).
///
/// - `U+1BCA0`–`U+1BCA3` Duployan shorthand format letters
/// - `U+1D173`–`U+1D17A` musical symbol BEGIN/END BEAM, TIE, SLUR, PHRASE
/// - `U+2065`, `U+FFF0`–`U+FFF8`, `U+E0080`–`U+E00FF`, `U+E01F0`–`U+E0FFF`: the 3,738
///   reserved ones, with no character yet
///
/// The reserved ones are here by the property and with no filter on assignment, so a
/// Unicode version that assigns a character in one of these ranges changes nothing. UAX
/// #44 reserves them so that a program can ignore characters assigned later, and a
/// renderer that follows it, as HarfBuzz does, shows nothing for them today. `U+E01F0`
/// follows directly on VS256, so until #1103 the payload #413 closed in the variation
/// selectors went through `canonicalize` moved up by 240 code points, and reported clean.
///
/// Invisible by **property** rather than by convention, which is why they were missed:
/// they are not zero-width by name, not in the Tags block, not fillers, and not bidi. They
/// render as nothing, and they split a token for any consumer comparing strings — so
/// `pay` + `U+1D173` + `pal` survived `strip_format`, `canonicalize`, `strip_obfuscation`
/// and `llm_guardrail` untouched while reporting clean, which is the exact shape the
/// `paypal`-split-by-`U+200B` example in the anomaly guide is about.
///
/// The other 29 surviving `Cf` code points are deliberately absent: `U+0600`–`U+0605`,
/// `U+06DD`, `U+070F`, `U+0890`, `U+0891`, `U+08E2` are Arabic number signs that render,
/// `U+110BD`/`U+110CD` are Kaithi number signs, and `U+13430`–`U+1343F` are Egyptian
/// hieroglyph layout controls. None is `Default_Ignorable`, and all carry meaning.
#[inline]
pub(crate) fn is_other_default_ignorable(ch: char) -> bool {
    // Every strip path asks this for every character, so ordinary text has to leave early:
    // six range checks moved `strip_obfuscation` by +5.9% on the perf gate (#1103). One
    // member lies below `U+FFF0`.
    let cp = ch as u32;
    if cp < 0xFFF0 {
        return cp == 0x2065;
    }
    matches!(
        cp,
        0xFFF0..=0xFFF8
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0080..=0xE00FF
            | 0xE01F0..=0xE0FFF
    )
}

/// The deprecated format controls and the interlinear annotation characters: the one
/// set of invisible `Cf` code points that only the bidi strip used to know about.
///
/// - `U+206A`-`U+206F` INHIBIT/ACTIVATE SYMMETRIC SWAPPING, INHIBIT/ACTIVATE ARABIC FORM
///   SHAPING, NATIONAL/NOMINAL DIGIT SHAPES. Deprecated since Unicode 3.0, and
///   `Default_Ignorable_Code_Point=Yes`: they render as nothing.
/// - `U+FFF9`-`U+FFFB` INTERLINEAR ANNOTATION ANCHOR, SEPARATOR, TERMINATOR. Not
///   `Default_Ignorable`, but invisible formatting by definition, and the Core Spec
///   (section 23.8) reserves them for use under prior agreement.
///
/// One predicate, used by both of its readers, which is the reason it lives here. The set
/// used to be restated inside `presets::is_bidi_or_format` (#67.2), so `strip_bidi`,
/// `strip_format` and `canonicalize` deleted `pay` + `U+206A` + `pal` down to `paypal`
/// while the anomaly detector, which reads only this module, reported it clean. That is
/// the shape #813 closed for `U+1D173` and #700 for `U+2064`, found again by the Lean
/// model in `formal/lean/Detection` (Finding 1).
#[inline]
pub(crate) fn is_deprecated_or_annotation_format(ch: char) -> bool {
    matches!(ch, '\u{206A}'..='\u{206F}' | '\u{FFF9}'..='\u{FFFB}')
}

/// Variation selectors: VS1–VS16 (`U+FE00`–`U+FE0F`) and the Variation
/// Selectors Supplement VS17–VS256 (`U+E0100`–`U+E01EF`).
#[inline]
pub(crate) fn is_variation_selector(ch: char) -> bool {
    matches!(ch, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
}

/// Unicode noncharacters: `U+FDD0`–`U+FDEF` and the last two code points of
/// every plane (`U+FFFE`/`U+FFFF`, `U+1FFFE`/`U+1FFFF`, … `U+10FFFE`/`U+10FFFF`).
/// Permanently reserved, invalid for open interchange (Core Spec §23.7).
#[inline]
pub(crate) fn is_noncharacter(ch: char) -> bool {
    let cp = ch as u32;
    matches!(cp, 0xFDD0..=0xFDEF) || (cp & 0xFFFF) >= 0xFFFE
}

/// Private Use Area: BMP (`U+E000`–`U+F8FF`), plane 15 (`U+F0000`–`U+FFFFD`),
/// plane 16 (`U+100000`–`U+10FFFD`). Renders as arbitrary, font-defined glyphs.
#[inline]
pub(crate) fn is_pua(ch: char) -> bool {
    matches!(ch, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{FFFFD}' | '\u{100000}'..='\u{10FFFD}')
}

/// Zero-width and invisible-format characters that carry no direction, so
/// [`crate::scripts::is_bidi_control`] does not cover them (#605).
///
/// Deliberately excludes the bidi controls themselves: `is_bidi_control` is the
/// single definition of that set, and a hostname carrying one is already reported
/// through `bidi_control` (#603). The two predicates partition the format space
/// rather than overlap.
#[inline]
pub(crate) fn is_zero_width(ch: char) -> bool {
    matches!(
        ch,
        '\u{200B}'                 // ZWSP  Zero Width Space
        | '\u{200C}'               // ZWNJ  Zero Width Non-Joiner
        | '\u{200D}'               // ZWJ   Zero Width Joiner
        | '\u{2060}'               // WJ    Word Joiner
        | '\u{2061}'
            ..='\u{2064}'  // FUNCTION APPLICATION .. INVISIBLE PLUS
        | '\u{FEFF}'               // BOM   Zero Width No-Break Space
        | '\u{180E}' // MVS   Mongolian Vowel Separator (Zs -> Cf in Unicode 6.3)
    )
}

/// The default-ignorable **fillers** — invisible characters that are `Lo`, not `Cf`, so
/// no format-character predicate covers them (#643).
///
/// `U+3164 HANGUL FILLER` and its relatives render as nothing and are the standard
/// characters behind invisible usernames on Discord, Twitter and similar platforms.
/// `ad\u{3164}min` renders as `admin`. `U+200B` is used for identical attacks and is
/// already reported; the inconsistency is what makes this a defect rather than a
/// coverage gap.
///
/// `U+2800 BRAILLE PATTERN BLANK` is `So` rather than `Lo` and is included for the same
/// reason: a blank Braille cell is genuinely invisible, and it is not exotic.
/// `U+1680 OGHAM SPACE MARK` is deliberately **absent** — it is `Zs`, so it is a token
/// separator everywhere in this library, and it renders visibly in most fonts.
#[inline]
pub(crate) fn is_invisible_filler(ch: char) -> bool {
    matches!(
        ch,
        '\u{115F}'      // HANGUL CHOSEONG FILLER
        | '\u{1160}'    // HANGUL JUNGSEONG FILLER
        | '\u{3164}'    // HANGUL FILLER
        | '\u{FFA0}'    // HALFWIDTH HANGUL FILLER
        | '\u{2800}' // BRAILLE PATTERN BLANK
    )
}

/// Whether `chars` (positioned at a [`FLAG_BASE`]) opens a well-formed emoji subdivision
/// flag, and if so how many code points it spans.
///
/// The detector needs the same allowlist the stripper uses (#700 §3): a valid flag is not
/// an anomaly, and there are exactly three of them. Exposed here rather than restated in
/// `anomalies.rs` so the two cannot drift — which is the failure #700 is about.
pub(crate) fn subdivision_flag_len(chars: &[char]) -> Option<usize> {
    if chars.first() != Some(&FLAG_BASE) {
        return None;
    }
    let mut decoded = String::new();
    for (i, &c) in chars.iter().enumerate().skip(1) {
        if is_tag_letter(c) {
            decoded.push(char::from_u32(c as u32 - 0xE0000)?);
        } else if c == CANCEL_TAG {
            return VALID_SUBDIVISION_FLAGS
                .contains(&decoded.as_str())
                .then_some(i + 1);
        } else {
            return None;
        }
    }
    None
}

/// Combining Grapheme Joiner — invisible; blocks normalization/collation and so
/// splits a confusable/denylisted run while staying unseen.
const CGJ: char = '\u{034F}';

/// Emoji flag base (`U+1F3F4` WAVING BLACK FLAG) and tag terminator
/// (`U+E007F` CANCEL TAG).
const FLAG_BASE: char = '\u{1F3F4}';
const CANCEL_TAG: char = '\u{E007F}';

/// Called with `chars` positioned just after a [`FLAG_BASE`]. If a well-formed
/// emoji subdivision flag tail follows — one or more tag letters terminated by a
/// single [`CANCEL_TAG`] — consume it and return it (letters + terminator) so the
/// caller can re-emit the whole flag. Otherwise consume only the tag letters
/// (which are stray smuggling payload, dropped) and return `None`, leaving the
/// non-tag character that ended the run in the iterator. Streams over the input
/// with at most a small buffer for the tail — no `Vec<char>` of the whole string.
/// The complete set of RGI emoji subdivision-flag payloads — the ASCII the tag
/// letters decode to (England / Scotland / Wales). These are the *only*
/// well-formed `U+1F3F4` + tag-letters + `U+E007F` sequences; any other tail is
/// the Tags "ASCII smuggling" channel wearing a flag base, so it is stripped
/// (review D-6). Bounding to the region-subtag *shape* alone would still pass a
/// ≤6-letter lowercase payload; matching the exact allowlist closes the channel.
const VALID_SUBDIVISION_FLAGS: [&str; 3] = ["gbeng", "gbsct", "gbwls"];

fn consume_flag_tail(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<String> {
    let mut tail = String::new();
    let mut decoded = String::new();
    while let Some(&c) = chars.peek() {
        if is_tag_letter(c) {
            tail.push(c);
            // Tag letters U+E0061..=U+E007A decode to ASCII a..z.
            if let Some(ascii) = char::from_u32(c as u32 - 0xE0000) {
                decoded.push(ascii);
            }
            chars.next();
        } else {
            break;
        }
    }
    if chars.peek() == Some(&CANCEL_TAG) && VALID_SUBDIVISION_FLAGS.contains(&decoded.as_str()) {
        tail.push(CANCEL_TAG);
        chars.next();
        Some(tail)
    } else {
        None
    }
}

/// Public helper: strip the Unicode Tags block, **preserving** well-formed emoji
/// subdivision flag sequences (`U+1F3F4` … `U+E007F`).
pub(crate) fn strip_tags(text: &str) -> String {
    // Fast path: every tag-block character and the flag base is non-ASCII.
    if text.is_ascii() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == FLAG_BASE {
            out.push(FLAG_BASE);
            if let Some(tail) = consume_flag_tail(&mut chars) {
                out.push_str(&tail); // a valid flag: re-emit its tag sequence
            }
            continue;
        }
        if !is_tag(ch) {
            out.push(ch);
        }
    }
    out
}

/// Public helper: strip every variation selector (VS1–VS256).
pub(crate) fn strip_variation_selectors(text: &str) -> String {
    text.chars()
        .filter(|&c| !is_variation_selector(c))
        .collect()
}

/// Public helper: strip every Unicode noncharacter.
pub(crate) fn strip_noncharacters(text: &str) -> String {
    text.chars().filter(|&c| !is_noncharacter(c)).collect()
}

/// Public helper: strip every Private Use Area code point.
pub(crate) fn strip_pua(text: &str) -> String {
    text.chars().filter(|&c| !is_pua(c)).collect()
}

/// Strip the #413 invisible / non-interchange classes in a single pass,
/// according to `policy`. Always strips: stray Tags-block characters (keeping
/// valid flag sequences), the Combining Grapheme Joiner, and noncharacters.
/// Variation selectors and Private Use Area are governed by `policy`.
// Returning form is used only by this module's unit tests now (the presets call
// `strip_invisible_classes_into`), so it is compiled only into test builds —
// keeping the non-test extension-module build free of a dead-code allow (#453).
#[cfg(test)]
pub(crate) fn strip_invisible_classes(text: &str, policy: StripPolicy) -> String {
    let mut out = String::new();
    if policy.later == 0 {
        strip_invisible_classes_into::<false, _>(text, policy, &no_lang, &mut out);
    } else {
        strip_invisible_classes_into::<true, _>(text, policy, &no_lang, &mut out);
    }
    out
}

/// Mongolian free variation selectors. Kept out of [`is_variation_selector`] because the
/// comparison presets keep them: they spell a Mongolian word (`docs/limitations.md`).
#[inline]
fn is_mongolian_selector(ch: char) -> bool {
    matches!(ch, '\u{180B}'..='\u{180D}' | '\u{180F}')
}

/// Remove the marks that show nothing and carry data between letters, and no other (#1137).
///
/// `strip_zalgo(0)` and `strip_accents` remove these too, and take every diacritic with them, so
/// a pipeline that has to keep accents had no way to do it. Three of them stay, directly after a
/// base where they mean something:
/// * `U+FE0E` and `U+FE0F` after a base Unicode registers them for;
/// * a Mongolian selector after a Mongolian letter, which is the reason the comparison presets
///   give for keeping them everywhere.
///
/// A selector's base is the last character written to `out` that `removed_later` does not take.
/// The pipeline passes what its strips that run after this step remove wherever it stands
/// (`strip_bidi`, `strip_plane14`, `strip_control`, `strip_zero_width`, `strip_pua`), so the
/// selector rules read the pipeline's output rather than this step's. Read as the raw last
/// character, a NUL before `U+FE0F` hid the base `#` under `strip_control`: the selector went
/// here and the NUL went later, and a keycap that lost its selector this way reported
/// `enclosing_mark` (#1279). With nothing removed later, the base is the raw last character.
///
/// An ideographic selector goes even after an ideograph, registered or not: a caller naming this
/// step gives up the variant, and a carrier that keeps to registered sequences is still a carrier.
/// Reading the base from `out` is what makes this a fixed point: a removed selector is never a
/// base, and a selector that stayed is the base of the next one, which no character registers a
/// selector after, so the first selector wins and a second pass keeps what the first kept.
pub(crate) fn strip_invisible_marks_into(
    text: &str,
    removed_later: impl Fn(char) -> bool,
    out: &mut String,
) {
    out.clear();
    if text.is_ascii() {
        out.push_str(text);
        return;
    }
    out.reserve(text.len());
    let mut base = None;
    let mut base_seen = 0;
    for ch in text.chars() {
        let keep = if ch == CGJ {
            false
        } else if is_mongolian_selector(ch) {
            selector_base(out, &mut base_seen, &mut base, &removed_later).is_some_and(|base| {
                base.is_alphabetic() && crate::scripts::detect_char_script(base) == "Mongolian"
            })
        } else if is_variation_selector(ch) {
            matches!(ch, '\u{FE0E}' | '\u{FE0F}')
                && selector_base(out, &mut base_seen, &mut base, &removed_later)
                    .is_some_and(|base| crate::tables::is_registered_variation(base, ch))
        } else {
            true
        };
        if keep {
            out.push(ch);
        }
    }
}

/// Whether a step that every preset running [`strip_invisible_classes_into`] runs too removes
/// `ch` wherever it stands: `StripControl` takes the controls that are not fold whitespace, and
/// `StripZeroWidth` the zero-width set. Some presets run those steps before this one and some
/// after, so the selector rules below treat these characters as already gone (#1273).
/// `src/presets/tests.rs` checks that every step list with `StripInvisible` has both steps.
#[inline]
fn removed_by_every_preset(ch: char) -> bool {
    crate::whitespace::is_stripped_control(ch) || crate::whitespace::is_zero_width(ch)
}

/// Whether a later step of `policy`'s preset removes `ch`: every preset's control and
/// zero-width strips, and the removals the preset makes on its own after this step, such as
/// `sort_key`'s transliteration (#1281).
///
/// `LATER` is the const half of `policy.later != 0`: with it false, this never names the table,
/// so a preset that has no later bits does not link it (#1287).
///
/// Under a language that moves `ch`, its answer replaces the table's (#1285).
#[inline]
fn removed_later<const LATER: bool, L: LangRows>(ch: char, policy: StripPolicy, lang: &L) -> bool {
    removed_by_every_preset(ch)
        || (LATER
            && policy.later != 0
            && match lang(ch) {
                Some(fate) => fate == LangFate::Removed,
                None => crate::tables::keycap_later_steps(ch) & (policy.later << 12) != 0,
            })
}

/// Whether the keycap the preset outputs has `base` as its base: a keycap base itself, or a
/// character a later step of the preset folds into one, such as `skeleton_key`'s `Nfkc` on a
/// fullwidth digit (#1280). Under a language that moves `base`, its answer replaces the
/// table's (#1285).
#[inline]
fn keycap_base<const LATER: bool, L: LangRows>(base: char, policy: StripPolicy, lang: &L) -> bool {
    crate::emoji::is_keycap_base(base)
        || (LATER
            && policy.later != 0
            && match lang(base) {
                Some(fate) => fate == LangFate::KeycapBase,
                None => crate::tables::keycap_later_steps(base) & policy.later != 0,
            })
}

/// Whether the comparison policy's preset drops `ch` wherever it stands: this step under
/// `policy`, which removes every variation selector, or a later step of the preset.
#[inline]
fn dropped_under_comparison<const LATER: bool, L: LangRows>(
    ch: char,
    policy: StripPolicy,
    lang: &L,
) -> bool {
    is_tag(ch)
        || ch == CGJ
        || is_noncharacter(ch)
        || is_other_default_ignorable(ch)
        || (policy.strip_pua && is_pua(ch))
        || is_variation_selector(ch)
        || removed_later::<LATER, L>(ch, policy, lang)
}

/// The character a selector attaches to: the last one written to `out` that `removed` does not
/// take, because a step that runs later deletes it. `seen` is how much of `out` an earlier call
/// read and `base` what it found, so each byte is read once and a run of selectors after a run
/// of removed characters stays linear. The preset step below passes what its preset removes later
/// (`removed_later` under its policy), and [`strip_invisible_marks_into`] what its pipeline
/// removes later.
fn selector_base(
    out: &str,
    seen: &mut usize,
    base: &mut Option<char>,
    removed: impl Fn(char) -> bool,
) -> Option<char> {
    // `*seen` is an earlier `out.len()`, and `out` only grows between calls.
    if let Some(ch) = out
        .get(*seen..)
        .and_then(|fresh| fresh.chars().rev().find(|&c| !removed(c)))
    {
        *base = Some(ch);
    }
    *seen = out.len();
    *base
}

/// `strip_invisible_classes`, writing into a caller-owned buffer (ping-pong form).
/// Clears `out` first, like every other `*_into` leaf.
///
/// The selector rules read what the preset will output, not the raw neighbours. A selector's
/// base is the last character written that the preset keeps, and the keycap rule's `U+20E3`
/// is the next input character the preset keeps. A control, a zero-width character, a tag, a
/// noncharacter or another selector between them used to hide the base or the mark, and left
/// a bare keycap that reports `enclosing_mark` (#1273).
///
/// `LATER` says whether `policy.later` may be nonzero. A preset's step passes
/// `policy.later != 0` of its const policy, so the presets whose later steps move no keycap
/// (`strip_format`, `strip_obfuscation`, `search_key`, `catalog_key`) instantiate the copy
/// that never reads [`crate::tables::keycap_later_steps`], and the linker drops the table from
/// them. As a runtime field alone, `later` kept the table in every surface that links this
/// step, about 9 KB on `wasm32` (#1287).
///
/// `lang` is the caller's language for a preset whose later steps transliterate under it
/// ([`StripPolicy::later_lang`]), and [`no_lang`] otherwise.
pub(crate) fn strip_invisible_classes_into<const LATER: bool, L: LangRows>(
    text: &str,
    policy: StripPolicy,
    lang: &L,
    out: &mut String,
) {
    debug_assert!(LATER || policy.later == 0, "a later bit with LATER false");
    out.clear();
    // Fast path: every class handled here (tags, CGJ, noncharacters, PUA,
    // default-ignorable formats, variation selectors, the flag base) is non-ASCII, so
    // ASCII passes through.
    if text.is_ascii() {
        out.push_str(text);
        return;
    }
    out.reserve(text.len());
    let mut base = None;
    let mut base_seen = 0;
    // For the current run of characters the comparison preset drops: whether the character
    // after the run is `U+20E3`. Cached so a run of selectors scans the run once.
    let mut keycap_ahead: Option<bool> = None;
    // Set when a keycap's selector went: the `U+20E3` that ends the run goes with it.
    let mut drop_keycap = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if (drop_keycap || keycap_ahead.is_some())
            && !dropped_under_comparison::<LATER, L>(ch, policy, lang)
        {
            keycap_ahead = None;
            if std::mem::take(&mut drop_keycap) && ch == crate::emoji::KEYCAP {
                continue;
            }
        }
        // Emoji subdivision flag: preserve the whole well-formed sequence.
        if ch == FLAG_BASE {
            out.push(FLAG_BASE);
            if let Some(tail) = consume_flag_tail(&mut chars) {
                out.push_str(&tail);
            }
            continue;
        }
        if is_tag(ch) || ch == CGJ || is_noncharacter(ch) || is_other_default_ignorable(ch) {
            continue;
        }
        if policy.strip_pua && is_pua(ch) {
            continue;
        }
        if is_variation_selector(ch) {
            // Only the presentation selectors read their base, so a language's answer is asked
            // for no other (#1285). The base search reads on from where the last one stopped,
            // so skipping it here keeps it linear.
            if !matches!(ch, '\u{FE0E}' | '\u{FE0F}') {
                continue;
            }
            let base = selector_base(out, &mut base_seen, &mut base, |c| {
                removed_later::<LATER, L>(c, policy, lang)
            });
            // Rendering carve-out: keep VS15/VS16 after a base Unicode registers for it, where
            // it changes the glyph. After `a` it changes nothing, which is what makes it a free
            // channel (#1135). No registered base is removed by a later strip, and the base
            // skips what a later strip removes, so the selector ends up directly after it and
            // the preset stays a fixed point.
            let keep = policy.keep_presentation_vs
                && base.is_some_and(|b| crate::tables::is_registered_variation(b, ch));
            if keep {
                out.push(ch);
            } else if !policy.keep_presentation_vs
                && base.is_some_and(|b| keycap_base::<LATER, L>(b, policy, lang))
                && *keycap_ahead.get_or_insert_with(|| {
                    chars
                        .clone()
                        .find(|&c| !dropped_under_comparison::<LATER, L>(c, policy, lang))
                        == Some(crate::emoji::KEYCAP)
                })
            {
                // A keycap's selector and mark go together (#1158). Removing the selector
                // alone left `1` + `U+20E3`, a bare enclosing mark, so the output of a
                // sanitizer reported what its input did not. Either presentation selector:
                // `U+FE0E` writes the same keycap in a text font, and the detector exempts
                // both (#1282).
                drop_keycap = true;
            }
            continue;
        }
        out.push(ch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_default_ignorable_set_is_twelve_formats_and_the_reserved_3738() {
        let reserved = (0..=0x0010_FFFF_u32)
            .filter_map(char::from_u32)
            .filter(|&c| is_other_default_ignorable(c))
            .filter(|&c| !matches!(c, '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}'))
            .count();
        assert_eq!(reserved, 3_738);
    }

    #[test]
    fn the_reserved_ranges_stop_where_their_neighbours_start() {
        for ch in ['\u{2064}', '\u{2066}', '\u{FFEF}', '\u{FFF9}', '\u{E0FFF}'] {
            let expected = ch == '\u{E0FFF}';
            assert_eq!(
                is_other_default_ignorable(ch),
                expected,
                "U+{:04X}",
                ch as u32
            );
        }
        // The tags and the selectors keep their own predicates, and each policy with them.
        for ch in ['\u{E007F}', '\u{E0100}', '\u{E01EF}'] {
            assert!(!is_other_default_ignorable(ch), "U+{:04X}", ch as u32);
        }
        for ch in [
            '\u{2065}',
            '\u{FFF0}',
            '\u{FFF8}',
            '\u{E0080}',
            '\u{E00FF}',
            '\u{E01F0}',
        ] {
            assert!(is_other_default_ignorable(ch), "U+{:04X}", ch as u32);
        }
        assert!(!is_other_default_ignorable('\u{E1000}'));
    }

    fn comparison() -> StripPolicy {
        StripPolicy {
            strip_pua: true,
            keep_presentation_vs: false,
            later: 0,
            later_lang: false,
        }
    }
    fn rendering() -> StripPolicy {
        StripPolicy {
            strip_pua: false,
            keep_presentation_vs: true,
            later: 0,
            later_lang: false,
        }
    }

    #[test]
    fn a_keycap_selector_and_mark_go_together_under_the_comparison_policy() {
        // #1158: the selector alone left a bare enclosing mark, which the detector reports.
        for (text, want) in [
            ("1\u{FE0F}\u{20E3}", "1"),
            ("#\u{FE0F}\u{20E3}", "#"),
            ("1\u{FE0F}\u{20E3}2\u{FE0F}\u{20E3}", "12"),
            ("x\u{FE0F}\u{20E3}", "x\u{20E3}"),
            ("1\u{20E3}", "1\u{20E3}"),
            ("\u{FE0F}\u{20E3}", "\u{20E3}"),
        ] {
            assert_eq!(
                strip_invisible_classes(text, comparison()),
                want,
                "{text:?}"
            );
        }
        assert_eq!(
            strip_invisible_classes("1\u{FE0F}\u{20E3}", rendering()),
            "1\u{FE0F}\u{20E3}"
        );
    }

    #[test]
    fn a_removed_character_does_not_hide_a_keycap_base_or_mark() {
        // #1273: the selector rules read what the preset outputs. A control or zero-width
        // character is still in this step's output, because `StripControl` and
        // `StripZeroWidth` remove it; a tag, a noncharacter or another selector is not.
        for (text, want) in [
            ("1\u{0}\u{FE0F}\u{20E3}", "1\u{0}"),
            ("1\u{200B}\u{FE0F}\u{20E3}", "1\u{200B}"),
            ("#\u{1}\u{0}\u{FE0F}\u{20E3}", "#\u{1}\u{0}"),
            ("1\u{FE0F}\u{0}\u{20E3}", "1\u{0}"),
            ("1\u{FE0F}\u{E0041}\u{20E3}", "1"),
            ("1\u{FE0F}\u{FE00}\u{20E3}", "1"),
            ("1\u{FE0F}\u{FFFE}\u{20E3}", "1"),
            ("1\u{FE0F}\u{34F}\u{200B}\u{20E3}", "1\u{200B}"),
            // A kept character ends the search either way.
            ("1\u{FE0F}a\u{20E3}", "1a\u{20E3}"),
            ("1a\u{FE0F}\u{20E3}", "1a\u{20E3}"),
            ("1 \u{FE0F}\u{20E3}", "1 \u{20E3}"),
            // Only a keycap base starts the pair, with either selector (#1282).
            ("x\u{0}\u{FE0F}\u{20E3}", "x\u{0}\u{20E3}"),
            ("1\u{0}\u{FE0E}\u{20E3}", "1\u{0}"),
            ("1\u{FE0E}\u{FE0F}\u{20E3}", "1"),
            // One mark goes with one selector: the next `U+20E3` is not part of the pair.
            ("1\u{FE0F}\u{20E3}\u{20E3}", "1\u{20E3}"),
            ("1\u{FE0F}\u{FE0F}\u{20E3}", "1"),
        ] {
            assert_eq!(
                strip_invisible_classes(text, comparison()),
                want,
                "{text:?}"
            );
        }
        for (text, want) in [
            ("#\u{0}\u{FE0F}", "#\u{0}\u{FE0F}"),
            ("\u{2764}\u{200B}\u{FE0E}", "\u{2764}\u{200B}\u{FE0E}"),
            ("1\u{0}\u{FE0F}\u{20E3}", "1\u{0}\u{FE0F}\u{20E3}"),
            ("a\u{0}\u{FE0F}", "a\u{0}"),
            ("#\u{E0041}\u{FE0F}", "#\u{FE0F}"),
            ("# \u{FE0F}", "# "),
        ] {
            assert_eq!(strip_invisible_classes(text, rendering()), want, "{text:?}");
        }
    }

    #[test]
    fn a_language_answers_where_it_moves_a_character_and_the_table_elsewhere() {
        // #1285: the table is measured with no language. Where the caller's language moves a
        // character, its answer replaces the table's, in both directions.
        fn run(text: &str, policy: StripPolicy, lang: &impl LangRows) -> String {
            let mut out = String::new();
            strip_invisible_classes_into::<true, _>(text, policy, lang, &mut out);
            out
        }
        let policy = StripPolicy {
            later: LATER_SORT_KEY,
            later_lang: true,
            ..comparison()
        };
        let rows = |ch: char| match ch {
            '\u{30FC}' => Some(LangFate::Removed),
            '\u{44A}' | '\u{660}' => Some(LangFate::Kept),
            '\u{3042}' => Some(LangFate::KeycapBase),
            _ => None,
        };
        for (text, with, without) in [
            // Removed under the language, kept (as `-`) without it.
            (
                "1\u{30FC}\u{FE0F}\u{20E3}",
                "1\u{30FC}",
                "1\u{30FC}\u{20E3}",
            ),
            (
                "1\u{FE0F}\u{30FC}\u{20E3}",
                "1\u{30FC}",
                "1\u{30FC}\u{20E3}",
            ),
            // Kept under the language, removed by the table: no keycap is left to pair with.
            ("1\u{44A}\u{FE0F}\u{20E3}", "1\u{44A}\u{20E3}", "1\u{44A}"),
            // Kept as no keycap base, where the table folds it into one.
            ("\u{660}\u{FE0F}\u{20E3}", "\u{660}\u{20E3}", "\u{660}"),
            // Folded into a keycap base by the language only.
            ("\u{3042}\u{FE0F}\u{20E3}", "\u{3042}", "\u{3042}\u{20E3}"),
            // A character the language does not move: the table decides either way.
            ("1\u{44C}\u{FE0F}\u{20E3}", "1\u{44C}", "1\u{44C}"),
        ] {
            assert_eq!(
                run(text, policy, &rows),
                with,
                "{text:?} under the language"
            );
            assert_eq!(run(text, policy, &no_lang), without, "{text:?} without one");
        }
    }

    #[test]
    fn a_presets_later_steps_decide_what_a_keycap_base_is() {
        // #1280: `sort_key` transliterates `U+0660` to `0` and `skeleton_key` runs `Nfkc` on a
        // fullwidth `U+FF11` after this step, so under their policies those are keycap bases.
        // Under the plain comparison policy they are not.
        let with = |later| StripPolicy {
            later,
            ..comparison()
        };
        for (text, later, want) in [
            ("\u{660}\u{FE0F}\u{20E3}", LATER_SORT_KEY, "\u{660}"),
            ("\u{660}\u{FE0F}\u{20E3}", 0, "\u{660}\u{20E3}"),
            ("\u{FF11}\u{FE0F}\u{20E3}", LATER_SKELETON_KEY, "\u{FF11}"),
            ("\u{FF11}\u{FE0F}\u{20E3}", 0, "\u{FF11}\u{20E3}"),
            ("\u{1A7}\u{FE0F}\u{20E3}", LATER_CANONICALIZE, "\u{1A7}"),
            // #1281: `sort_key` removes the hard sign later, so it hides neither the base nor
            // the mark under that policy, and stays in this step's output for it to remove.
            ("1\u{44A}\u{FE0F}\u{20E3}", LATER_SORT_KEY, "1\u{44A}"),
            ("1\u{FE0F}\u{44A}\u{20E3}", LATER_SORT_KEY, "1\u{44A}"),
            (
                "1\u{44A}\u{FE0F}\u{20E3}",
                LATER_CANONICALIZE,
                "1\u{44A}\u{20E3}",
            ),
        ] {
            assert_eq!(
                strip_invisible_classes(text, with(later)),
                want,
                "{text:?} under {later:#x}"
            );
        }
        // Under `digit_policy="preserve"` `canonicalize` keeps `U+0660`, so its keycap stays a
        // bare mark on a non-keycap base, as it was before the table.
        let preserve = with(LATER_CANONICALIZE).under(crate::confusables::DigitPolicy::Preserve);
        assert_eq!(
            strip_invisible_classes("\u{660}\u{FE0F}\u{20E3}", preserve),
            "\u{660}\u{20E3}"
        );
    }

    #[test]
    fn a_presentation_selector_stays_only_after_a_registered_base() {
        // #1135: after `a` the selector changes no glyph, which is what makes it a channel.
        for (text, want) in [
            ("a\u{FE0F}x", "ax"),
            ("a\u{FE0E}x", "ax"),
            ("\u{430}\u{FE0F}x", "\u{430}x"),
            ("\u{2764}\u{FE0F}", "\u{2764}\u{FE0F}"),
            ("\u{A9}\u{FE0E}", "\u{A9}\u{FE0E}"),
            ("1\u{FE0F}\u{20E3}", "1\u{FE0F}\u{20E3}"),
        ] {
            assert_eq!(strip_invisible_classes(text, rendering()), want, "{text:?}");
        }
    }

    #[test]
    fn invisible_marks_go_and_other_marks_stay() {
        // #1137: `want` is what stays. The first group is the point of the step, the second
        // what it must not touch, the third the bases that keep a selector.
        for (text, want) in [
            ("a\u{FE01}b", "ab"),
            ("a\u{E0100}b", "ab"),
            ("a\u{34F}b", "ab"),
            ("a\u{180B}b", "ab"),
            ("a\u{FE0F}b", "ab"),
            ("e\u{301}", "e\u{301}"),
            ("a\u{E0041}b", "a\u{E0041}b"),
            ("plain", "plain"),
            ("\u{2764}\u{FE0F}", "\u{2764}\u{FE0F}"),
            ("\u{2764}\u{FE01}\u{FE0F}", "\u{2764}\u{FE0F}"),
            ("\u{2764}\u{FE0F}\u{FE0F}", "\u{2764}\u{FE0F}"),
            ("0\u{FE00}", "0"),
            ("\u{1820}\u{180B}", "\u{1820}\u{180B}"),
            ("\u{1820}\u{180B}\u{180B}", "\u{1820}\u{180B}"),
            ("\u{1810}\u{180B}", "\u{1810}"),
        ] {
            let mut out = String::new();
            strip_invisible_marks_into(text, |_| false, &mut out);
            assert_eq!(out, want, "{text:?}");
        }
    }

    #[test]
    fn a_character_a_later_step_removes_does_not_hide_a_selector_base() {
        // #1279: the base is the last character written that `removed_later` does not take.
        // `want` is with controls and PUA removed later, `bare` with nothing removed later,
        // where the raw last character is the base, as it was before.
        let later = |c: char| crate::whitespace::is_stripped_control(c) || is_pua(c);
        for (text, want, bare) in [
            ("#\u{0}\u{FE0F}", "#\u{0}\u{FE0F}", "#\u{0}"),
            ("#\u{E000}\u{FE0E}", "#\u{E000}\u{FE0E}", "#\u{E000}"),
            (
                "1\u{0}\u{1}\u{FE0F}\u{20E3}",
                "1\u{0}\u{1}\u{FE0F}\u{20E3}",
                "1\u{0}\u{1}\u{20E3}",
            ),
            (
                "\u{1820}\u{0}\u{180B}",
                "\u{1820}\u{0}\u{180B}",
                "\u{1820}\u{0}",
            ),
            // A base with no registered selector, or a character no later step removes, still
            // ends with the selector gone.
            ("a\u{0}\u{FE0F}", "a\u{0}", "a\u{0}"),
            ("\u{1810}\u{0}\u{180B}", "\u{1810}\u{0}", "\u{1810}\u{0}"),
            ("# \u{FE0F}", "# ", "# "),
            ("#\u{200B}\u{FE0F}", "#\u{200B}", "#\u{200B}"),
            // A selector that stayed is the next one's base, so the first one wins.
            (
                "#\u{0}\u{FE0F}\u{0}\u{FE0F}",
                "#\u{0}\u{FE0F}\u{0}",
                "#\u{0}\u{0}",
            ),
            ("#\u{FE0E}\u{0}\u{FE0F}", "#\u{FE0E}\u{0}", "#\u{FE0E}\u{0}"),
        ] {
            let mut out = String::new();
            strip_invisible_marks_into(text, later, &mut out);
            assert_eq!(out, want, "{text:?}");
            strip_invisible_marks_into(text, |_| false, &mut out);
            assert_eq!(out, bare, "{text:?}");
        }
    }

    #[test]
    fn classifiers_cover_the_ranges() {
        assert!(is_tag('\u{E0001}') && is_tag('\u{E0050}') && is_tag('\u{E007F}'));
        assert!(!is_tag('\u{1F3F4}')); // the flag base is not a tag char
        assert!(is_variation_selector('\u{FE00}') && is_variation_selector('\u{FE0F}'));
        assert!(is_variation_selector('\u{E0100}') && is_variation_selector('\u{E01EF}'));
        assert!(
            is_noncharacter('\u{FDD0}')
                && is_noncharacter('\u{FFFE}')
                && is_noncharacter('\u{FFFF}')
        );
        assert!(is_noncharacter('\u{1FFFE}') && is_noncharacter('\u{10FFFF}'));
        assert!(is_noncharacter('\u{FDEF}')); // FDEF is the last noncharacter in the range
        assert!(!is_noncharacter('\u{FDF0}')); // FDF0 is assigned (Arabic), not a noncharacter
        assert!(
            is_pua('\u{E000}') && is_pua('\u{F8FF}') && is_pua('\u{F0000}') && is_pua('\u{100000}')
        );
        assert!(!is_pua('a'));
    }

    #[test]
    fn strips_tag_smuggling_payload() {
        // "hi" + tag-encoded "PWN"
        let payload: String = "hi"
            .chars()
            .chain(
                "PWN"
                    .chars()
                    .map(|c| char::from_u32(0xE0000 + c as u32).unwrap()),
            )
            .collect();
        assert_eq!(strip_tags(&payload), "hi");
        assert_eq!(strip_invisible_classes(&payload, comparison()), "hi");
    }

    #[test]
    fn fixes_deprecated_language_tag() {
        // U+E0001 LANGUAGE TAG must be stripped (the #413 "E0001 survives" defect).
        assert_eq!(strip_tags("hi\u{E0001}bye"), "hibye");
    }

    #[test]
    fn preserves_well_formed_emoji_flag() {
        // Scotland flag: U+1F3F4 + gbsct (tag letters) + U+E007F.
        let scotland = "\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}";
        assert_eq!(strip_tags(scotland), scotland);
        assert_eq!(strip_invisible_classes(scotland, comparison()), scotland);
        // …but a malformed tag run (no terminator) after the flag is stripped.
        let bad = "\u{1F3F4}\u{E0067}\u{E0062}"; // no CANCEL TAG
        assert_eq!(strip_tags(bad), "\u{1F3F4}");
    }

    #[test]
    fn rejects_flag_base_with_non_subdivision_tag_payload() {
        // Review D-6: a well-*shaped* sequence (flag base + tag letters +
        // terminator) whose payload is not a real RGI subdivision (England /
        // Scotland / Wales) is the Tags smuggling channel, and must be stripped
        // to the bare flag base — not preserved.
        // "pwn" tag-encoded: U+E0070 U+E0077 U+E006E, then CANCEL TAG.
        let smuggled = "\u{1F3F4}\u{E0070}\u{E0077}\u{E006E}\u{E007F}";
        assert_eq!(strip_tags(smuggled), "\u{1F3F4}");
        assert_eq!(strip_invisible_classes(smuggled, comparison()), "\u{1F3F4}");
        // Wales (gbwls) is a real subdivision flag and is preserved.
        let wales = "\u{1F3F4}\u{E0067}\u{E0062}\u{E0077}\u{E006C}\u{E0073}\u{E007F}";
        assert_eq!(strip_tags(wales), wales);
    }

    #[test]
    fn variation_selector_policy() {
        // Comparison: strip every VS (VS2 and VS17).
        assert_eq!(
            strip_invisible_classes("g\u{FE01}data", comparison()),
            "gdata"
        );
        assert_eq!(
            strip_invisible_classes("g\u{E0100}data", comparison()),
            "gdata"
        );
        // Rendering: keep VS15/VS16 after a base, strip the rest.
        assert_eq!(
            strip_invisible_classes("\u{2764}\u{FE0F}", rendering()),
            "\u{2764}\u{FE0F}"
        );
        assert_eq!(
            strip_invisible_classes("g\u{FE01}data", rendering()),
            "gdata"
        ); // VS2 still stripped
           // A leading VS16 (no base) is stripped even in rendering context.
        assert_eq!(strip_invisible_classes("\u{FE0F}x", rendering()), "x");
    }

    #[test]
    fn strips_cgj_noncharacters_and_pua() {
        assert_eq!(
            strip_invisible_classes("ad\u{034F}min", comparison()),
            "admin"
        );
        assert_eq!(
            strip_invisible_classes("a\u{FFFE}b\u{FDD0}c", comparison()),
            "abc"
        );
        assert_eq!(strip_noncharacters("a\u{FFFF}b"), "ab");
        assert_eq!(strip_pua("a\u{E000}b\u{F0000}c"), "abc");
        // Rendering preserves PUA.
        assert_eq!(
            strip_invisible_classes("a\u{E000}b", rendering()),
            "a\u{E000}b"
        );
    }

    #[test]
    fn idempotent() {
        let s = "hi\u{E0001}\u{FE01}ad\u{034F}min\u{FFFE}\u{E000}";
        let once = strip_invisible_classes(s, comparison());
        assert_eq!(once, strip_invisible_classes(&once, comparison()));
    }

    #[test]
    fn strip_invisible_classes_into_matches_returning() {
        let mut out = String::new();
        for s in [
            "",
            "abc",
            "a\u{200D}b",
            "\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}",
            "x\u{E0041}y",
            "z\u{FE0F}",
        ] {
            strip_invisible_classes_into::<false, _>(s, comparison(), &no_lang, &mut out);
            assert_eq!(
                out,
                strip_invisible_classes(s, comparison()),
                "comparison: {s:?}"
            );
            strip_invisible_classes_into::<false, _>(s, rendering(), &no_lang, &mut out);
            assert_eq!(
                out,
                strip_invisible_classes(s, rendering()),
                "rendering: {s:?}"
            );
        }
        // Buffer reuse: a previous non-empty value must be fully overwritten.
        out.push_str("STALE");
        strip_invisible_classes_into::<false, _>("abc", comparison(), &no_lang, &mut out);
        assert_eq!(out, "abc");
    }
}
