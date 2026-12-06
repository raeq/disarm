//! Layer 1 (pure-Rust core): Unicode script detection + auto-language
//! inspection. No pyo3. Shims in `src/py/scripts.rs`; crates.io surface is
//! `crate::api::{detect_scripts, is_mixed_script, inspect_auto_lang}`.

// Every caller's text reaches these lookups, so they have no panic path outside the tests
// (#1308).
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

/// Detect Unicode scripts present in text, in order of first appearance, by
/// [`detect_char_script`] (the UCD `Script` property; Common and Inherited are skipped).
///
/// Returns `&'static str` script names, avoiding per-character String
/// allocation. Real text mixes only a handful of scripts, so the output `Vec`
/// is deduped with a linear `contains` rather than a heap-allocated `HashSet`
/// (review M-P3) — for ≤~3 distinct scripts the scan is cheaper than the hash.
pub(crate) fn detect_scripts(text: &str) -> Vec<&'static str> {
    let mut scripts: Vec<&'static str> = Vec::new();

    for ch in text.chars() {
        let script = detect_char_script(ch);
        if script != "Common" && script != "Inherited" && !scripts.contains(&script) {
            scripts.push(script);
        }
    }

    scripts
}

/// Membership of the UTS #39 §5.1 augmented script sets, as a bitmask (#776).
///
/// Han, Hiragana, Katakana, Hangul and Bopomofo do not resolve to one script for this
/// purpose: writing systems combine them, and treating `例え` as two scripts calls
/// ordinary Japanese mixed. UTS #39 expands each character to a *set* and asks whether
/// the intersection over the string is non-empty.
mod augmented {
    /// Japanese: Han + Hiragana + Katakana.
    pub(super) const JPAN: u8 = 1 << 0;
    /// Korean: Han + Hangul.
    pub(super) const KORE: u8 = 1 << 1;
    /// Chinese with phonetics: Han + Bopomofo.
    pub(super) const HANB: u8 = 1 << 2;
    /// Han standing on its own, so that Han-only text is not claimed by one of the above.
    pub(super) const HANI: u8 = 1 << 3;
}

/// The augmented script set for `script`, or `None` if it is not one of the five.
///
/// A script outside this family is its own set of one, compared by name — there is no
/// gain in giving every script a bit when only these five overlap.
fn augmented_set(script: &str) -> Option<u8> {
    use augmented::{HANB, HANI, JPAN, KORE};
    match script {
        // Han is in all three writing systems and also stands alone.
        "Han" => Some(HANI | JPAN | KORE | HANB),
        "Hiragana" | "Katakana" => Some(JPAN),
        "Hangul" => Some(KORE),
        "Bopomofo" => Some(HANB),
        _ => None,
    }
}

/// The running answer to "have these scripts stayed within one writing system?".
///
/// One implementation, fed two ways (#867 review). `is_mixed_script` pushes characters as
/// it walks them and stops at the first `false`; `is_single_augmented_script` pushes a
/// list a caller already has. An earlier version had the intersection written out twice
/// and a comment claiming they were shared, which is the drift this type removes.
struct AugmentedState<'a> {
    /// The intersection of the augmented sets seen so far. All bits until a CJK script
    /// narrows it; zero means two CJK scripts with no writing system in common.
    cjk_mask: u8,
    saw_cjk: bool,
    other: Option<&'a str>,
}

impl<'a> AugmentedState<'a> {
    const fn new() -> Self {
        Self {
            cjk_mask: u8::MAX,
            saw_cjk: false,
            other: None,
        }
    }

    /// Push one script. Returns `false` once the answer is settled as *mixed*, so a
    /// caller walking text can stop.
    fn accept(&mut self, script: &'a str) -> bool {
        if script == "Common" || script == "Inherited" {
            return true;
        }
        if let Some(set) = augmented_set(script) {
            self.saw_cjk = true;
            self.cjk_mask &= set;
            if self.cjk_mask == 0 {
                // e.g. Hiragana + Hangul: Japanese and Korean share no augmented set.
                return false;
            }
        } else {
            match self.other {
                None => self.other = Some(script),
                Some(s) if s != script => return false,
                _ => {}
            }
        }
        // A CJK script beside a non-CJK one is mixed under every augmented set.
        !(self.saw_cjk && self.other.is_some())
    }
}

/// True if `scripts` resolve to a single writing system under the UTS #39 §5.1 augmented
/// sets (#776).
///
/// Takes the already-computed script names so a caller that has them — the hostname path
/// works label by label and keeps a list — does not re-scan the text.
#[cfg(feature = "hostname")]
pub(crate) fn is_single_augmented_script(scripts: &[&str]) -> bool {
    let mut state = AugmentedState::new();
    scripts.iter().all(|&script| state.accept(script))
}

/// True if text contains characters from more than one Unicode **writing system**
/// (excluding Common/Inherited).
///
/// **Resolves the UTS #39 §5.1 augmented script sets** (#776), so `例え` (Han + Hiragana)
/// is Japanese rather than two scripts. Before this, `inspect_anomalies` applied them and
/// this function did not, so ordinary Japanese was clean to the detector, mixed-script
/// here, and suspicious as a hostname — three surfaces answering one question three ways.
///
/// Mixing a CJK script with a non-CJK one is still mixed: `例えa` is Japanese **and**
/// Latin, and no augmented set contains both. That is the case the mixed-script rule
/// exists for, and widening the exemption to reach it would cost the Latin homoglyph
/// detection this is here to provide.
///
/// `inspect_anomalies` is deliberately wider still — it exempts CJK beside Latin too,
/// because it runs over prose. It does **not** share this resolver, and that is the
/// design rather than an oversight; see `CJK_SCRIPTS` in `crate::anomalies`.
///
/// Each character's script is [`detect_char_script`], the UCD `Script` property, so the
/// byte order mark and the dandas are Common rather than Arabic and Devanagari. UTS #39
/// section 5.1 resolves through `Script_Extensions` instead, which is not bundled: this
/// is section 5.1 over `Script`, a known limitation spelled out on [`detect_char_script`]
/// and in `docs/limitations.md`.
///
/// Short-circuits as soon as the answer is settled.
pub(crate) fn is_mixed_script(text: &str) -> bool {
    let mut state = AugmentedState::new();
    !text.chars().all(|ch| state.accept(detect_char_script(ch)))
}

/// [`is_mixed_script`] asked of each **word** rather than of the whole string (#901).
///
/// The string-level answer is the right one for its own question and the wrong one for
/// the question callers actually compose it into. `hello мир` is two words in two
/// scripts — a sentence — and `hellо` is one word carrying a Cyrillic `о`. Both are
/// "mixed script"; only the second is a spoof, and a reject rule built from the primitive
/// turns away every bilingual user.
///
/// **Words, not whitespace tokens.** #901 proposed splitting on whitespace; measured, that
/// fires on five ordinary shapes — `IT-специалист`, `email:почта`, `user@почта.рф`,
/// `Tokyo/東京`, `ru_текст` — and disagrees with [`crate::api::has_anomalies`] on every one
/// of them, which would re-create the false positive the parameter exists to remove.
/// [`crate::anomalies::word_parts`] is the detector's own splitter, borrowed rather than
/// restated so the two cannot drift.
pub(crate) fn is_mixed_script_per_word(text: &str) -> bool {
    crate::anomalies::word_parts(text).any(is_mixed_script)
}

include!(concat!(env!("OUT_DIR"), "/assigned_ranges.rs"));
include!(concat!(env!("OUT_DIR"), "/bidi_strong_ranges.rs"));
include!(concat!(env!("OUT_DIR"), "/script_common_carveouts.rs"));

/// True if `cp` is an assigned code point in the bundled Unicode snapshot (#774).
///
/// [`SCRIPT_RANGES`] is a curated table of **block** ranges, and a block has holes:
/// `U+05EB` is unassigned inside the Hebrew block, `U+FDD0` is a noncharacter inside
/// Arabic Presentation Forms-A. Without this gate both inherited the surrounding block's
/// script, so a code point that does not exist reported as Hebrew or Arabic — and
/// `"hello" + U+FDD0` came back as `bidi_mixed`, because a phantom Arabic character is a
/// strong-RTL character to [`strong_dir`].
///
/// The gate deliberately does not widen what disarm claims to cover. The block table
/// encodes a curated script scope; this only stops it answering for code points that are
/// not there.
fn is_assigned(cp: u32) -> bool {
    in_ranges(ASSIGNED_RANGES, cp)
}

/// Sorted table of (range_start, range_end_inclusive, script_name) for binary search.
/// Sorted by range_start. All ranges are non-overlapping.
static SCRIPT_RANGES: &[(u32, u32, &str)] = &[
    // Latin
    (0x0041, 0x005A, "Latin"),
    (0x0061, 0x007A, "Latin"),
    (0x00C0, 0x024F, "Latin"),
    (0x0250, 0x02AF, "Latin"), // IPA Extensions
    // Bopomofo tone marks in Spacing Modifier Letters: MODIFIER LETTER YIN DEPARTING and
    // YANG DEPARTING TONE MARK. The UCD gives these two `Script=Bopomofo`; the rest of the
    // block is Common.
    (0x02EA, 0x02EB, "Bopomofo"),
    // Inherited — Combining Diacritical Marks
    (0x0300, 0x036F, "Inherited"),
    // Greek
    (0x0370, 0x03E1, "Greek"),
    // Coptic letters sitting *inside* the Greek block (#819). The UCD gives
    // U+03E2..U+03EF `Script=Coptic`; the block does not, and a block table that
    // says Greek here contradicts the standard rather than declining to answer.
    (0x03E2, 0x03EF, "Coptic"),
    (0x03F0, 0x03FF, "Greek"),
    // Cyrillic
    (0x0400, 0x04FF, "Cyrillic"),
    (0x0500, 0x052F, "Cyrillic"), // Cyrillic Supplement
    // Armenian
    (0x0530, 0x058F, "Armenian"),
    // Hebrew
    (0x0590, 0x05FF, "Hebrew"),
    // Arabic
    (0x0600, 0x06FF, "Arabic"),
    // Syriac
    (0x0700, 0x074F, "Syriac"),
    // Arabic Supplement
    (0x0750, 0x077F, "Arabic"),
    // Thaana
    (0x0780, 0x07BF, "Thaana"),
    // NKo
    (0x07C0, 0x07FF, "NKo"),
    // Syriac Supplement
    (0x0860, 0x086F, "Syriac"),
    // Arabic Extended-A
    (0x08A0, 0x08FF, "Arabic"),
    // Devanagari
    (0x0900, 0x097F, "Devanagari"),
    // Bengali
    (0x0980, 0x09FF, "Bengali"),
    // Gurmukhi
    (0x0A00, 0x0A7F, "Gurmukhi"),
    // Gujarati
    (0x0A80, 0x0AFF, "Gujarati"),
    // Oriya
    (0x0B00, 0x0B7F, "Oriya"),
    // Tamil
    (0x0B80, 0x0BFF, "Tamil"),
    // Telugu
    (0x0C00, 0x0C7F, "Telugu"),
    // Kannada
    (0x0C80, 0x0CFF, "Kannada"),
    // Malayalam
    (0x0D00, 0x0D7F, "Malayalam"),
    // Sinhala
    (0x0D80, 0x0DFF, "Sinhala"),
    // Thai
    (0x0E00, 0x0E7F, "Thai"),
    // Lao
    (0x0E80, 0x0EFF, "Lao"),
    // Tibetan
    (0x0F00, 0x0FFF, "Tibetan"),
    // Myanmar
    (0x1000, 0x109F, "Myanmar"),
    // Georgian
    (0x10A0, 0x10FF, "Georgian"),
    // Hangul Jamo
    (0x1100, 0x11FF, "Hangul"),
    // Ethiopic
    (0x1200, 0x137F, "Ethiopic"),
    (0x1380, 0x139F, "Ethiopic"), // Ethiopic Supplement
    // Cherokee
    (0x13A0, 0x13FF, "Cherokee"),
    // Canadian Aboriginal Syllabics
    (0x1400, 0x167F, "CanadianAboriginal"),
    // Ogham
    (0x1680, 0x169F, "Ogham"),
    // Runic
    (0x16A0, 0x16FF, "Runic"),
    // Tagalog, Hanunoo, Buhid, Tagbanwa
    (0x1700, 0x171F, "Tagalog"),
    (0x1720, 0x173F, "Hanunoo"),
    (0x1740, 0x175F, "Buhid"),
    (0x1760, 0x177F, "Tagbanwa"),
    // Khmer
    (0x1780, 0x17FF, "Khmer"),
    // Mongolian
    (0x1800, 0x18AF, "Mongolian"),
    // Canadian Aboriginal Syllabics Extended
    (0x18B0, 0x18FF, "CanadianAboriginal"),
    // Tai Le
    (0x1950, 0x197F, "TaiLe"),
    // New Tai Lue
    (0x1980, 0x19DF, "NewTaiLue"),
    // Khmer Symbols
    (0x19E0, 0x19FF, "Khmer"),
    // Buginese (Lontara)
    (0x1A00, 0x1A1F, "Buginese"),
    // Tai Tham (Lanna)
    (0x1A20, 0x1AAF, "TaiTham"),
    // Inherited — Combining Diacritical Marks Extended
    (0x1AB0, 0x1AFF, "Inherited"),
    // Balinese
    (0x1B00, 0x1B7F, "Balinese"),
    // Sundanese
    (0x1B80, 0x1BBF, "Sundanese"),
    // Batak
    (0x1BC0, 0x1BFF, "Batak"),
    // Ol Chiki
    (0x1C50, 0x1C7F, "OlChiki"),
    // Georgian Extended
    (0x1C90, 0x1CBF, "Georgian"),
    // Latin — Phonetic Extensions.
    //
    // The block is mostly Latin and carries nineteen letters that are not (#819). Each
    // is a *letter of another script* the UCD names, and calling them Latin is what let
    // `is_mixed_script("a\u{1d26}")` return false — a Greek small capital gamma beside
    // ASCII read as single-script. Split out rather than left to the block.
    (0x1D00, 0x1D25, "Latin"),
    (0x1D26, 0x1D2A, "Greek"),    // GREEK LETTER SMALL CAPITAL GAMMA..PSI
    (0x1D2B, 0x1D2B, "Cyrillic"), // CYRILLIC LETTER SMALL CAPITAL EL
    (0x1D2C, 0x1D5C, "Latin"),
    (0x1D5D, 0x1D61, "Greek"), // MODIFIER LETTER SMALL BETA..CHI
    (0x1D62, 0x1D65, "Latin"),
    (0x1D66, 0x1D6A, "Greek"), // GREEK SUBSCRIPT SMALL LETTER BETA..CHI
    (0x1D6B, 0x1D77, "Latin"),
    (0x1D78, 0x1D78, "Cyrillic"), // MODIFIER LETTER CYRILLIC EN
    (0x1D79, 0x1D7F, "Latin"),
    // Latin — Phonetic Extensions Supplement
    (0x1D80, 0x1DBE, "Latin"),
    (0x1DBF, 0x1DBF, "Greek"), // MODIFIER LETTER SMALL THETA
    // Inherited — Combining Diacritical Marks Supplement
    (0x1DC0, 0x1DFF, "Inherited"),
    // Latin Extended Additional
    (0x1E00, 0x1EFF, "Latin"),
    // Greek Extended
    (0x1F00, 0x1FFF, "Greek"),
    // Inherited — Combining Diacritical Marks for Symbols
    (0x20D0, 0x20FF, "Inherited"),
    // Latin Extended-C
    (0x2C60, 0x2C7F, "Latin"),
    // Coptic
    (0x2C80, 0x2CFF, "Coptic"),
    // Georgian Supplement
    (0x2D00, 0x2D2F, "Georgian"),
    // Tifinagh
    (0x2D30, 0x2D7F, "Tifinagh"),
    // Ethiopic Extended
    (0x2D80, 0x2DDF, "Ethiopic"),
    // Cyrillic Extended-A
    (0x2DE0, 0x2DFF, "Cyrillic"),
    // CJK Radicals Supplement
    (0x2E80, 0x2EFF, "Han"),
    // Kangxi Radicals
    (0x2F00, 0x2FDF, "Han"),
    // Hiragana
    (0x3040, 0x309F, "Hiragana"),
    // Katakana
    (0x30A0, 0x30FF, "Katakana"),
    // Bopomofo. It had no range, so no code point resolved to it and the `HANB` augmented
    // set could never be reached: `a` + `U+3105` read as single-script (Finding 5 of the
    // Lean detection model).
    (0x3100, 0x312F, "Bopomofo"),
    // Hangul Compatibility Jamo
    (0x3130, 0x318F, "Hangul"),
    // Bopomofo Extended
    (0x31A0, 0x31BF, "Bopomofo"),
    // Katakana Phonetic Extensions
    (0x31F0, 0x31FF, "Katakana"),
    // CJK Unified Ext A
    (0x3400, 0x4DBF, "Han"),
    // CJK Unified
    (0x4E00, 0x9FFF, "Han"),
    // Lisu (Fraser)
    (0xA4D0, 0xA4FF, "Lisu"),
    // Vai
    (0xA500, 0xA63F, "Vai"),
    // Cyrillic Extended-B
    (0xA640, 0xA69F, "Cyrillic"),
    // Bamum
    (0xA6A0, 0xA6FF, "Bamum"),
    // Latin Extended-D
    (0xA720, 0xA7FF, "Latin"),
    // Devanagari Extended
    (0xA8E0, 0xA8FF, "Devanagari"),
    // Hangul Jamo Extended-A
    (0xA960, 0xA97F, "Hangul"),
    // Javanese
    (0xA980, 0xA9DF, "Javanese"),
    // Cham
    (0xAA00, 0xAA5F, "Cham"),
    // Myanmar Extended-A
    (0xAA60, 0xAA7F, "Myanmar"),
    // Meetei Mayek Extensions
    (0xAAE0, 0xAAFF, "MeeteiMayek"),
    // Ethiopic Extended-A
    (0xAB00, 0xAB2F, "Ethiopic"),
    // Latin Extended-E
    (0xAB30, 0xAB64, "Latin"),
    (0xAB65, 0xAB65, "Greek"), // GREEK LETTER SMALL CAPITAL OMEGA (#819)
    (0xAB66, 0xAB6F, "Latin"),
    // Cherokee Supplement
    (0xAB70, 0xABBF, "Cherokee"),
    // Meetei Mayek
    (0xABC0, 0xABFF, "MeeteiMayek"),
    // Hangul Syllables
    (0xAC00, 0xD7AF, "Hangul"),
    // Hangul Jamo Extended-B
    (0xD7B0, 0xD7FF, "Hangul"),
    // CJK Compatibility Ideographs
    (0xF900, 0xFAFF, "Han"),
    // Latin ligatures in Alphabetic PF
    (0xFB00, 0xFB06, "Latin"),
    // Armenian ligatures in Alphabetic PF
    (0xFB13, 0xFB17, "Armenian"),
    // Hebrew presentation forms
    (0xFB1D, 0xFB4F, "Hebrew"),
    // Arabic Presentation Forms-A
    (0xFB50, 0xFDFF, "Arabic"),
    // Inherited — Combining Half Marks
    (0xFE20, 0xFE2F, "Inherited"),
    // Arabic Presentation Forms-B
    (0xFE70, 0xFEFF, "Arabic"),
    // Halfwidth Katakana
    (0xFF65, 0xFF9F, "Katakana"),
    // Linear B Syllabary
    (0x10000, 0x1007F, "LinearB"),
    // Linear B Ideograms
    (0x10080, 0x100FF, "LinearB"),
    // Gothic
    (0x10330, 0x1034F, "Gothic"),
    // Old Persian
    (0x103A0, 0x103DF, "OldPersian"),
    // Cuneiform
    (0x12000, 0x123FF, "Cuneiform"),
    (0x12400, 0x1247F, "Cuneiform"), // Cuneiform Numbers and Punctuation
    // CJK Unified Ext B
    (0x20000, 0x2A6DF, "Han"),
    // CJK Unified Ext C
    (0x2A700, 0x2B73F, "Han"),
    // CJK Unified Ext D
    (0x2B740, 0x2B81F, "Han"),
    // CJK Unified Ext E
    (0x2B820, 0x2CEAF, "Han"),
    // CJK Unified Ext F
    (0x2CEB0, 0x2EBEF, "Han"),
    // CJK Unified Ext G
    (0x30000, 0x3134F, "Han"),
];

/// Detect the Unicode script (UAX #24 `Script`) of a single character.
///
/// [`block_script`], less the code points the UCD gives `Script=Common` although the
/// block they sit in belongs to a script: the Arabic comma, the Devanagari dandas every
/// Indic script writes with, `U+00D7` MULTIPLICATION SIGN in Latin-1, the katakana middle
/// dot and prolonged sound mark, `U+FEFF` in Arabic Presentation Forms-B. The block table
/// gave each its block's script, so a byte order mark made English "mixed script" and a
/// Bengali sentence ending in a danda read as Bengali plus Devanagari (Finding 5 of the
/// Lean detection model). The carve-outs are `SCRIPT_COMMON_CARVEOUTS`, generated from the
/// vendored `data/Scripts.txt` by `scripts/gen_script_common_carveouts.py`.
///
/// `Script=Inherited` marks inside a script's block keep that script, deliberately: see
/// `CONTEXT_DEPENDENT` in `tests/test_script_table_agrees_with_ucd.py`, and
/// `crate::zalgo::strip_cross_script_marks_into`, which relies on an Arabic shadda
/// resolving to Arabic.
///
/// **`Script`, not `Script_Extensions`.** UTS #39 section 5.1 resolves through
/// `Script_Extensions`, which the crate does not bundle. A character whose `Script` is
/// Common is therefore compatible with every script here, including the ones its
/// extensions exclude (the Arabic comma beside Latin), and a character whose extensions
/// name several scripts resolves to its one `Script` (the Arabic-Indic digits beside
/// Thaana).
pub(crate) fn detect_char_script(ch: char) -> &'static str {
    let script = block_script(ch);
    // ASCII is never carved out, and skipping the search keeps the ASCII path as it was.
    if !ch.is_ascii()
        && script != "Common"
        && script != "Inherited"
        && in_ranges(SCRIPT_COMMON_CARVEOUTS, ch as u32)
    {
        return "Common";
    }
    script
}

/// True if `cp` falls in one of the sorted, non-overlapping inclusive `ranges`.
fn in_ranges(ranges: &[(u32, u32)], cp: u32) -> bool {
    match ranges.binary_search_by(|&(start, _)| start.cmp(&cp)) {
        Ok(_) => true,
        Err(0) => false,
        // `idx` is at least 1 here, so the range before it exists.
        Err(idx) => ranges.get(idx - 1).is_some_and(|&(_, end)| cp <= end),
    }
}

/// The script of the **block** `ch` sits in, per [`SCRIPT_RANGES`], without the
/// `Script=Common` carve-outs [`detect_char_script`] applies.
///
/// This answers a different question from `Script`: which script's transliteration owns a
/// code point. `transliterate_preserving_latin_into` groups characters into runs by it,
/// and there the katakana prolonged sound mark `U+30FC` has to stay inside the katakana run
/// it lengthens (`U+30B3 U+30FC` is `ko-`), even though the UCD calls it Common because
/// Hiragana writes it too. Everything that asks "which writing system is this" asks
/// [`detect_char_script`].
///
/// Uses binary search over sorted, non-overlapping ranges. O(log n) where n = number of
/// ranges (~100), vs the previous linear chain which was O(n) worst-case.
pub(crate) fn block_script(ch: char) -> &'static str {
    let cp = ch as u32;

    // Fast path for ASCII (very common).
    if ch.is_ascii() {
        if (0x0041..=0x005A).contains(&cp) || (0x0061..=0x007A).contains(&cp) {
            return "Latin";
        }
        // Digits, punctuation, whitespace, and control chars are all Common.
        return "Common";
    }

    // #774: an unassigned code point has no script. Without this the block table gives
    // it the surrounding block's, so `U+FDD0` — a noncharacter — resolved to Arabic and
    // made `"hello" + U+FDD0` a bidi conflict. `"Common"` is what an out-of-table code
    // point already returns, so `detect_scripts` keeps yielding `[]` and `strong_dir`
    // keeps yielding `None`: no new enum member, no signature change.
    if !is_assigned(cp) {
        return "Common";
    }

    // Binary search: find the rightmost range whose start <= cp
    match SCRIPT_RANGES.binary_search_by(|&(start, _, _)| start.cmp(&cp)) {
        // Exact match on a range start
        Ok(idx) => SCRIPT_RANGES
            .get(idx)
            .map_or("Common", |&(_, _, script)| script),
        // cp would be inserted at `idx`; check if it falls within the range before it
        Err(0) => {
            // cp is below all ranges
            "Common"
        }
        // `idx` is at least 1 here, so the range before it exists.
        Err(idx) => match SCRIPT_RANGES.get(idx - 1) {
            Some(&(_, end, script)) if cp <= end => script,
            _ => "Common",
        },
    }
}

/// Strong bidirectional direction of a character, for direction-conflict
/// detection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum StrongDir {
    /// Strong left-to-right: `Bidi_Class` `L`, from the bundled UAX #9 table.
    Ltr,
    /// Strong right-to-left: `Bidi_Class` `R` or `AL`, from the bundled UAX #9 table.
    Rtl,
}

/// Resolve a character's strong bidi direction, or `None` when it has none.
///
/// This is `Bidi_Class` itself, from the bundled UAX #9 snapshot: `L` is
/// [`StrongDir::Ltr`], `R` and `AL` are [`StrongDir::Rtl`], and everything else —
/// `EN`/`AN` digits, whitespace, the neutrals, the explicit formatting controls — has no
/// strong direction and returns `None`.
///
/// It used to be a script-name lookup against a five-element `RTL_SCRIPTS` list, which
/// answered a different question. 1,786 of the 3,018 assigned code points with
/// `Bidi_Class` in {R, AL} resolved to no script at all, so they were bidi-neutral to
/// disarm while reordering normally on screen — two entire Arabic blocks among them
/// (#773).
///
/// The old form also excluded numerics explicitly, so that Arabic-Indic digits — which
/// sit in the Arabic block but are `AN` — could not create a conflict by themselves. That
/// special case is gone because it is no longer needed: `AN` is simply not a strong class.
/// Digits that genuinely are `L`, such as the Devanagari ones, now resolve as `L`, which
/// is what UAX #9 says they are.
pub(crate) fn strong_dir(ch: char) -> Option<StrongDir> {
    let cp = ch as u32;
    let idx = match BIDI_STRONG_RANGES.binary_search_by(|&(start, _, _)| start.cmp(&cp)) {
        Ok(i) => i,
        Err(0) => return None,
        Err(i) => i - 1,
    };
    // A `binary_search_by` index, or one less than a nonzero one.
    let &(_, end, class) = BIDI_STRONG_RANGES.get(idx)?;
    if cp > end {
        return None;
    }
    Some(if class == 1 {
        StrongDir::Rtl
    } else {
        StrongDir::Ltr
    })
}

/// True iff `text` contains at least one strong-left-to-right character **and**
/// at least one strong-right-to-left character — the precondition for Unicode
/// Bidi display-reordering (UAX #9).
///
/// This is the structural signal behind "BiDi Swap"-style spoofs, where an LTR
/// brand label sits beside an RTL domain (e.g. `varonis.com.ו.קום`): the
/// reordering happens in the *real letters*, with **no** U+202x override
/// involved, so [`crate::whitespace`]-style override stripping is a no-op on it.
/// A `false` result is not a safety guarantee — it only means no strong-LTR and
/// strong-RTL letters coexist in this string.
///
/// # This is not the RLO check
///
/// It reads **letters**, so it is structurally blind to the U+202x overrides —
/// `"invoice\u{202E}gpj.exe"`, the best-known bidi spoof, returns `false` here
/// (#599). The two conditions are disjoint and a string can satisfy either, both
/// or neither. For an override:
///
/// - detect with [`has_bidi_control`], or [`crate::anomalies`] kind `bidi`;
/// - remove with `strip_bidi`.
///
/// [`has_bidi_control`]: crate::scripts::has_bidi_control
pub(crate) fn has_bidi_conflict(text: &str) -> bool {
    bidi_conflict(text, false)
}

/// [`has_bidi_conflict`] asked of each **word** rather than of the whole string (#901).
///
/// The sharpest case of the same problem: `שלום world` is a Hebrew word followed by an
/// English one, which is what a sentence in Tel Aviv looks like, and the string-level
/// answer is `true` for it and for `varonis.com.ו.קום` alike. Per word, only the token
/// that actually mixes directions answers `true`.
///
/// Splits with [`crate::anomalies::word_parts`], for the reason
/// [`is_mixed_script_per_word`] gives.
pub(crate) fn has_bidi_conflict_per_word(text: &str) -> bool {
    crate::anomalies::word_parts(text).any(has_bidi_conflict)
}

/// [`has_bidi_conflict`] restricted to strong-directional **letters** (#773).
///
/// The `bidi_mixed` anomaly kind has always described itself as "a single token mixing
/// strong-LTR and strong-RTL *letters*", and while direction came from a script-name
/// lookup it got that for free: `U+200F` RIGHT-TO-LEFT MARK is category `Cf`, resolved to
/// script `Common`, and so had no direction. Reading `Bidi_Class` properly makes it strong
/// `R`, which is what UAX #9 says it is — so the restriction the detector always meant now
/// has to be stated rather than inherited from an approximation.
///
/// Whether the detector *should* spare a bare mark is #741's question, not this one. This
/// keeps the documented behaviour exactly as it was.
pub(crate) fn has_bidi_letter_conflict(text: &str) -> bool {
    bidi_conflict(text, true)
}

fn bidi_conflict(text: &str, letters_only: bool) -> bool {
    let mut ltr = false;
    let mut rtl = false;
    for ch in text.chars() {
        if letters_only && !ch.is_alphabetic() {
            continue;
        }
        match strong_dir(ch) {
            Some(StrongDir::Ltr) => ltr = true,
            Some(StrongDir::Rtl) => rtl = true,
            None => continue,
        }
        if ltr && rtl {
            return true;
        }
    }
    false
}

/// The explicit bidirectional formatting characters of UAX #9 §2.6–2.7: the
/// implicit marks (`U+200E` LRM, `U+200F` RLM, `U+061C` ALM), the embeddings and
/// overrides (`U+202A`–`U+202E`) and the isolates (`U+2066`–`U+2069`).
///
/// This is the **single definition** of the set for the crate.
/// [`crate::presets::bidi::is_bidi_or_format`] builds on it by adding the soft hyphen and
/// the deprecated format controls, so the two cannot drift apart.
pub(crate) fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch,
        // Unicode 1.0 — implicit marks
        '\u{200E}'             // LRM  Left-to-Right Mark
        | '\u{200F}'           // RLM  Right-to-Left Mark
        // Unicode 1.0 — explicit embeddings / overrides
        | '\u{202A}'           // LRE  Left-to-Right Embedding
        | '\u{202B}'           // RLE  Right-to-Left Embedding
        | '\u{202C}'           // PDF  Pop Directional Formatting
        | '\u{202D}'           // LRO  Left-to-Right Override
        | '\u{202E}'           // RLO  Right-to-Left Override
        // Unicode 6.3 — Arabic Letter Mark + isolates
        | '\u{061C}'           // ALM  Arabic Letter Mark
        | '\u{2066}'           // LRI  Left-to-Right Isolate
        | '\u{2067}'           // RLI  Right-to-Left Isolate
        | '\u{2068}'           // FSI  First Strong Isolate
        | '\u{2069}' // PDI  Pop Directional Isolate
    )
}

/// True iff `text` contains at least one [`is_bidi_control`] character.
///
/// This is the *override* half of the bidi picture and is disjoint from
/// [`has_bidi_conflict`], which reads only strong-direction **letters**. A string
/// can satisfy either, both, or neither: `"invoice\u{202E}gpj.exe"` has a control
/// and no conflict, `"varonis.com.\u{05D5}"` has a conflict and no control (#599).
pub(crate) fn has_bidi_control(text: &str) -> bool {
    text.chars().any(is_bidi_control)
}

/// Map a detected script name to a default language code (ISO 639-1 where one
/// exists, otherwise ISO 639-3 — e.g. `chr`, `cop`, `vai`, `tzm`).
///
/// For scripts that serve a single language (Thai, Georgian, etc.) the mapping
/// is unambiguous.  For multi-language scripts (Cyrillic → Russian, Han → Chinese)
/// a reasonable default is chosen.  Scripts with no useful language-specific
/// transliteration table (Latin, Runic, Ogham, …) return `None`.
fn script_to_lang(script: &str) -> Option<&'static str> {
    match script {
        "Thai" => Some("th"),
        "Lao" => Some("lo"),
        "Myanmar" => Some("my"),
        "Khmer" => Some("km"),
        "Georgian" => Some("ka"),
        "Armenian" => Some("hy"),
        "Tibetan" => Some("bo"),
        "Ethiopic" => Some("am"),
        "Bengali" => Some("bn"),
        "Tamil" => Some("ta"),
        "Telugu" => Some("te"),
        "Kannada" => Some("kn"),
        "Malayalam" => Some("ml"),
        "Gujarati" => Some("gu"),
        "Gurmukhi" => Some("pa"),
        "Oriya" => Some("or"),
        "Sinhala" => Some("si"),
        "Hangul" => Some("ko"),
        "Hebrew" => Some("he"),
        "Arabic" => Some("ar"),
        "Thaana" => Some("dv"),
        "Javanese" => Some("jv"),
        "Mongolian" => Some("mn"),
        "Devanagari" => Some("hi"),
        "Cyrillic" => Some("ru"),
        "Han" => Some("zh"),
        "Hiragana" | "Katakana" => Some("ja"),
        "Greek" => Some("el"),
        // Scripts added in v0.3.0+
        "Balinese" => Some("ban"),
        "Bamum" => Some("bax"),
        "Buginese" => Some("bug"),
        "Cherokee" => Some("chr"),
        "Cham" => Some("cjm"),
        "Coptic" => Some("cop"),
        "Lisu" => Some("lis"),
        "MeeteiMayek" => Some("mni"),
        "NKo" => Some("nqo"),
        "NewTaiLue" => Some("khb"),
        "OlChiki" => Some("sat"),
        "Sundanese" => Some("su"),
        "Syriac" => Some("syr"),
        "TaiLe" => Some("tdd"),
        "TaiTham" => Some("nod"),
        "Tagalog" => Some("tl"),
        "Tifinagh" => Some("tzm"),
        "Vai" => Some("vai"),
        _ => None,
    }
}

/// True if the script is shared by multiple languages with different
/// transliteration profiles.  Only these scripts trigger discriminator
/// scanning — all other scripts have a 1:1 script→language mapping.
fn is_ambiguous_script(script: &str) -> bool {
    matches!(script, "Cyrillic" | "Arabic")
}

/// Look up whether a character is an exclusive discriminator for a
/// language within the given script.
///
/// Returns `Some(lang_code)` if the character appears exclusively in
/// one language's alphabet among the profiles we support for that
/// script.  Returns `None` for characters shared across languages.
///
/// **Fail-safe property:** only characters with zero ambiguity are
/// included.  False positives are impossible by construction — every
/// entry has been verified against all supported profiles for the
/// script.
fn lookup_discriminator(ch: char, script: &str) -> Option<&'static str> {
    match script {
        "Cyrillic" => match ch {
            // Ukrainian exclusive: ґ Ґ ї Ї є Є і І
            '\u{0491}' | '\u{0490}' | '\u{0457}' | '\u{0407}' | '\u{0454}' | '\u{0404}'
            | '\u{0456}' | '\u{0406}' => Some("uk"),
            // Serbian exclusive: ђ Ђ ћ Ћ љ Љ њ Њ џ Џ ј Ј
            '\u{0452}' | '\u{0402}' | '\u{045B}' | '\u{040B}' | '\u{0459}' | '\u{0409}'
            | '\u{045A}' | '\u{040A}' | '\u{045F}' | '\u{040F}' | '\u{0458}' | '\u{0408}' => {
                Some("sr")
            }
            // Mongolian Cyrillic exclusive: ө Ө ү Ү
            '\u{04E9}' | '\u{04E8}' | '\u{04AF}' | '\u{04AE}' => Some("mn"),
            _ => None,
        },
        "Arabic" => match ch {
            // Persian exclusive: پ چ ژ گ
            '\u{067E}' | '\u{0686}' | '\u{0698}' | '\u{06AF}' => Some("fa"),
            _ => None,
        },
        _ => None,
    }
}

/// Look up whether a Latin-script character is an exclusive discriminator
/// for a language.
///
/// Separated from `lookup_discriminator` because Latin is handled via a
/// different code path (Latin text has no "primary script" in the
/// existing detection flow).
fn lookup_latin_discriminator(ch: char) -> Option<&'static str> {
    match ch {
        // Vietnamese exclusive: ơ Ơ ư Ư
        '\u{01A1}' | '\u{01A0}' | '\u{01B0}' | '\u{01AF}' => Some("vi"),
        // Turkish exclusive: İ (dotted capital I), ı (dotless small i)
        '\u{0130}' | '\u{0131}' => Some("tr"),
        // German exclusive: ß (eszett) and ẞ (capital eszett, rare but unambiguous)
        '\u{00DF}' | '\u{1E9E}' => Some("de"),
        _ => None,
    }
}

/// Scan text for discriminator characters exclusive to a particular language.
///
/// Returns the language of the **first** discriminator character found in scan
/// order (#253), or `None` if no discriminator appears (→ fall back to the
/// script default). The scan stops at the first hit; it does not look ahead for
/// a competing discriminator, so on the rare input mixing two languages'
/// discriminators the first one in the text wins (a documented heuristic, not a
/// conflict-resolution guarantee — see `test_discriminate_first_hit_wins`).
///
/// Because every discriminator is *exclusive* to its language within the script,
/// a hit can only **upgrade** the result from the script default to a more
/// specific profile of the same script — it never selects a wrong-script answer.
fn discriminate_by_chars(text: &str, script: &str) -> Option<&'static str> {
    discriminate_by_chars_detailed(text, script).map(|(lang, _ch)| lang)
}

/// Like `discriminate_by_chars` but also returns the discriminator character
/// that triggered the match.  Used by `inspect_auto_lang` to provide
/// audit-level detail.
fn discriminate_by_chars_detailed(text: &str, script: &str) -> Option<(&'static str, char)> {
    // Cap the scan at `SCAN_LIMIT` characters (centralized in `crate::limits`,
    // #256).  If a discriminator character exists in the text it will almost
    // certainly appear in the opening portion — scanning further is pure
    // overhead for long documents.
    for ch in text.chars().take(crate::limits::SCAN_LIMIT) {
        let hit = if script == "Latin" {
            lookup_latin_discriminator(ch)
        } else {
            lookup_discriminator(ch, script)
        };

        if let Some(lang) = hit {
            return Some((lang, ch));
        }
    }

    None
}

/// Resolve `lang="auto"` by scanning text for the first non-Latin, non-Common script,
/// then refining with character-level discriminators for ambiguous scripts.
///
/// **Detection strategy (two-tier):**
///
/// 1. **Script detection:** find the primary non-Latin script (unchanged from before).
/// 2. **Discriminator refinement:** for ambiguous scripts (Cyrillic, Arabic), scan
///    for characters exclusive to one language and return the language of the
///    **first** such character (#253). If none appears, fall back to the script
///    default. (The scan does not arbitrate between competing discriminators — on
///    rare two-language input the first one in scan order wins.)
/// 3. **Latin fallback:** if the text contains only Latin characters, try Latin-script
///    discriminators (Vietnamese ơ/ư, Turkish İ/ı, German ß).
///
/// **Fail-safe guarantee:** discriminators can only *upgrade* the result (from a
/// generic script default to a more specific language of the same script).  They
/// never select a wrong-script answer; absent any discriminator, the script
/// default is preserved.
///
/// Returns the default language code for that script, or `None` if the text
/// contains only Latin/Common/Inherited characters (or is empty) and no Latin
/// discriminators match.
///
/// **Note:** For mixed-script input (e.g. "Hello 北京 Привет"), the first
/// non-Latin script encountered wins. This is a deliberate simplification —
/// callers needing per-segment transliteration should split the text first.
pub(crate) fn resolve_auto_lang(text: &str) -> Option<String> {
    // Pass 1: Find primary non-Latin, non-Common script.
    let mut primary_script: Option<&str> = None;
    for ch in text.chars() {
        let script = detect_char_script(ch);
        if script != "Common" && script != "Inherited" && script != "Latin" {
            primary_script = Some(script);
            break;
        }
    }

    match primary_script {
        Some(script) if is_ambiguous_script(script) => {
            // Ambiguous script — try discriminators, fall back to script default
            let lang = discriminate_by_chars(text, script).or_else(|| script_to_lang(script));
            lang.map(str::to_owned)
        }
        Some(script) => {
            // Unambiguous script — direct mapping (unchanged)
            script_to_lang(script).map(str::to_owned)
        }
        None => {
            // No non-Latin script — try Latin discriminators if text has
            // non-ASCII characters (accented Latin, special letters)
            if text.is_ascii() {
                None
            } else {
                discriminate_by_chars(text, "Latin").map(str::to_owned)
            }
        }
    }
}

/// Inspect how `lang="auto"` would resolve for the given text.
///
/// Returns the tuple `(script, chosen_lang, reason, discriminators_hit)`:
///   - `script`: primary non-Latin script name, or `None`
///   - `chosen_lang`: resolved language code, or `None`
///   - `reason`: one of `"unambiguous_script"`, `"discriminator"`,
///     `"script_default"`, `"latin_discriminator"`, `"no_detection"`
///   - `discriminators_hit`: the discriminator characters found
///
/// The Layer-2 [`crate::api::inspect_auto_lang`] wraps this in a typed
/// `AutoLangInspection`; the `src/py/scripts.rs` shim marshals it to a Python dict.
pub(crate) fn inspect_auto_lang(
    text: &str,
) -> (
    Option<&'static str>,
    Option<String>,
    &'static str,
    Vec<String>,
) {
    // Pass 1: Find primary non-Latin, non-Common script.
    let mut primary_script: Option<&'static str> = None;
    for ch in text.chars() {
        let script = detect_char_script(ch);
        if script != "Common" && script != "Inherited" && script != "Latin" {
            primary_script = Some(script);
            break;
        }
    }

    match primary_script {
        Some(script) if is_ambiguous_script(script) => {
            match discriminate_by_chars_detailed(text, script) {
                Some((lang, ch)) => (
                    Some(script),
                    Some(lang.to_owned()),
                    "discriminator",
                    vec![ch.to_string()],
                ),
                None => (
                    Some(script),
                    script_to_lang(script).map(str::to_owned),
                    "script_default",
                    vec![],
                ),
            }
        }
        Some(script) => (
            Some(script),
            script_to_lang(script).map(str::to_owned),
            "unambiguous_script",
            vec![],
        ),
        None => {
            if text.is_ascii() {
                (None, None, "no_detection", vec![])
            } else {
                match discriminate_by_chars_detailed(text, "Latin") {
                    Some((lang, ch)) => (
                        None,
                        Some(lang.to_owned()),
                        "latin_discriminator",
                        vec![ch.to_string()],
                    ),
                    None => (None, None, "no_detection", vec![]),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_script_ranges_sorted() {
        for i in 1..SCRIPT_RANGES.len() {
            let (prev_start, prev_end, prev_script) = SCRIPT_RANGES[i - 1];
            let (curr_start, _, _) = SCRIPT_RANGES[i];
            assert!(
                curr_start > prev_end,
                "SCRIPT_RANGES not sorted or overlapping at index {i}: \
                 ({prev_start:#X}..{prev_end:#X}, {prev_script:?}) vs ({curr_start:#X}..)"
            );
        }
    }

    #[test]
    fn test_detect_latin() {
        let scripts = detect_scripts("hello");
        assert_eq!(scripts, vec!["Latin" as &str]);
    }

    #[test]
    fn test_mixed_script() {
        assert!(is_mixed_script("hello мир"));
    }

    #[test]
    fn test_single_script() {
        assert!(!is_mixed_script("hello world"));
    }

    #[test]
    fn test_detect_bengali() {
        let scripts = detect_scripts("বাংলা");
        assert_eq!(scripts, vec!["Bengali"]);
    }

    #[test]
    fn test_detect_tamil() {
        let scripts = detect_scripts("தமிழ்");
        assert_eq!(scripts, vec!["Tamil"]);
    }

    #[test]
    fn test_detect_telugu() {
        let scripts = detect_scripts("తెలుగు");
        assert_eq!(scripts, vec!["Telugu"]);
    }

    #[test]
    fn test_detect_kannada() {
        let scripts = detect_scripts("ಕನ್ನಡ");
        assert_eq!(scripts, vec!["Kannada"]);
    }

    #[test]
    fn test_detect_malayalam() {
        let scripts = detect_scripts("മലയാളം");
        assert_eq!(scripts, vec!["Malayalam"]);
    }

    #[test]
    fn test_detect_gujarati() {
        let scripts = detect_scripts("ગુજરાતી");
        assert_eq!(scripts, vec!["Gujarati"]);
    }

    #[test]
    fn test_detect_gurmukhi() {
        let scripts = detect_scripts("ਗੁਰਮੁਖੀ");
        assert_eq!(scripts, vec!["Gurmukhi"]);
    }

    #[test]
    fn test_detect_thai() {
        let scripts = detect_scripts("ภาษาไทย");
        assert_eq!(scripts, vec!["Thai"]);
    }

    #[test]
    fn test_detect_lao() {
        let scripts = detect_scripts("ພາສາລາວ");
        assert_eq!(scripts, vec!["Lao"]);
    }

    #[test]
    fn test_detect_myanmar() {
        let scripts = detect_scripts("မြန်မာ");
        assert_eq!(scripts, vec!["Myanmar"]);
    }

    #[test]
    fn test_detect_tibetan() {
        let scripts = detect_scripts("བོད་སྐད");
        assert_eq!(scripts, vec!["Tibetan"]);
    }

    #[test]
    fn test_detect_sinhala() {
        let scripts = detect_scripts("සිංහල");
        assert_eq!(scripts, vec!["Sinhala"]);
    }

    #[test]
    fn test_detect_khmer() {
        let scripts = detect_scripts("ភាសាខ្មែរ");
        assert_eq!(scripts, vec!["Khmer"]);
    }

    #[test]
    fn test_detect_georgian() {
        let scripts = detect_scripts("ქართული");
        assert_eq!(scripts, vec!["Georgian"]);
    }

    #[test]
    fn test_detect_armenian() {
        let scripts = detect_scripts("Հայերեն");
        assert_eq!(scripts, vec!["Armenian"]);
    }

    #[test]
    fn test_detect_ethiopic() {
        let scripts = detect_scripts("አማርኛ");
        assert_eq!(scripts, vec!["Ethiopic"]);
    }

    #[test]
    fn test_detect_hangul() {
        let scripts = detect_scripts("한국어");
        assert_eq!(scripts, vec!["Hangul"]);
    }

    #[test]
    fn test_detect_han() {
        let scripts = detect_scripts("中文");
        assert_eq!(scripts, vec!["Han"]);
    }

    #[test]
    fn test_detect_arabic() {
        let scripts = detect_scripts("العربية");
        assert_eq!(scripts, vec!["Arabic"]);
    }

    #[test]
    fn test_detect_hebrew() {
        let scripts = detect_scripts("עברית");
        assert_eq!(scripts, vec!["Hebrew"]);
    }

    #[test]
    fn test_detect_oriya() {
        let scripts = detect_scripts("ଓଡ଼ିଆ");
        assert_eq!(scripts, vec!["Oriya"]);
    }

    #[test]
    fn test_detect_coptic() {
        let scripts = detect_scripts("Ⲙⲉⲧⲣⲉⲙⲛⲕⲏⲙⲉ");
        assert_eq!(scripts, vec!["Coptic"]);
    }

    #[test]
    fn test_inherited_combining_marks() {
        // Combining acute accent alone should be Inherited (filtered by detect_scripts)
        let scripts = detect_scripts("\u{0301}");
        assert!(scripts.is_empty());
    }

    // ── Remaining scripts (ensure no enum member lacks detection) ──

    #[test]
    fn test_detect_syriac() {
        assert_eq!(detect_char_script('\u{0710}'), "Syriac");
        assert_eq!(detect_char_script('\u{074F}'), "Syriac");
    }

    #[test]
    fn test_detect_thaana() {
        assert_eq!(detect_char_script('\u{0780}'), "Thaana");
        assert_eq!(detect_char_script('\u{07B1}'), "Thaana");
        // U+07BF is unassigned; before #774 the block table gave it "Thaana".
        assert_eq!(detect_char_script('\u{07BF}'), "Common");
    }

    #[test]
    fn test_detect_nko() {
        assert_eq!(detect_char_script('\u{07C1}'), "NKo");
        assert_eq!(detect_char_script('\u{07FF}'), "NKo");
    }

    #[test]
    fn test_detect_mongolian() {
        assert_eq!(detect_char_script('\u{1820}'), "Mongolian");
        assert_eq!(detect_char_script('\u{18AA}'), "Mongolian");
        // U+18AF is unassigned; before #774 the block table gave it "Mongolian".
        assert_eq!(detect_char_script('\u{18AF}'), "Common");
    }

    #[test]
    fn test_detect_cherokee() {
        assert_eq!(detect_char_script('\u{13A0}'), "Cherokee");
        assert_eq!(detect_char_script('\u{13FD}'), "Cherokee");
        // U+13FF is unassigned; before #774 the block table gave it "Cherokee".
        assert_eq!(detect_char_script('\u{13FF}'), "Common");
    }

    #[test]
    fn test_detect_canadian_aboriginal() {
        assert_eq!(detect_char_script('\u{1401}'), "CanadianAboriginal");
        assert_eq!(detect_char_script('\u{167F}'), "CanadianAboriginal");
    }

    #[test]
    fn test_detect_ogham() {
        assert_eq!(detect_char_script('\u{1681}'), "Ogham");
        assert_eq!(detect_char_script('\u{169C}'), "Ogham");
        // U+169F is unassigned; before #774 the block table gave it "Ogham".
        assert_eq!(detect_char_script('\u{169F}'), "Common");
    }

    #[test]
    fn test_detect_runic() {
        assert_eq!(detect_char_script('\u{16A0}'), "Runic");
        assert_eq!(detect_char_script('\u{16F8}'), "Runic");
        // U+16FF is unassigned; before #774 the block table gave it "Runic".
        assert_eq!(detect_char_script('\u{16FF}'), "Common");
    }

    #[test]
    fn test_detect_tai_le() {
        assert_eq!(detect_char_script('\u{1950}'), "TaiLe");
        assert_eq!(detect_char_script('\u{1974}'), "TaiLe");
        // U+197F is unassigned; before #774 the block table gave it "TaiLe".
        assert_eq!(detect_char_script('\u{197F}'), "Common");
    }

    #[test]
    fn test_detect_new_tai_lue() {
        assert_eq!(detect_char_script('\u{1980}'), "NewTaiLue");
        assert_eq!(detect_char_script('\u{19DF}'), "NewTaiLue");
    }

    #[test]
    fn test_detect_balinese() {
        assert_eq!(detect_char_script('\u{1B05}'), "Balinese");
        assert_eq!(detect_char_script('\u{1B7F}'), "Balinese");
    }

    #[test]
    fn test_detect_javanese() {
        assert_eq!(detect_char_script('\u{A984}'), "Javanese");
        assert_eq!(detect_char_script('\u{A9DF}'), "Javanese");
    }

    #[test]
    fn test_detect_vai() {
        assert_eq!(detect_char_script('\u{A500}'), "Vai");
        assert_eq!(detect_char_script('\u{A62B}'), "Vai");
        // U+A63F is unassigned; before #774 the block table gave it "Vai".
        assert_eq!(detect_char_script('\u{A63F}'), "Common");
    }

    // ── Boundary codepoint tests ────────────────────────────────

    #[test]
    fn test_latin_block_boundaries() {
        // Basic Latin uppercase start
        assert_eq!(detect_char_script('A'), "Latin"); // U+0041
        assert_eq!(detect_char_script('Z'), "Latin"); // U+005A
                                                      // Basic Latin lowercase
        assert_eq!(detect_char_script('a'), "Latin"); // U+0061
        assert_eq!(detect_char_script('z'), "Latin"); // U+007A
                                                      // Latin-1 Supplement start
        assert_eq!(detect_char_script('\u{00C0}'), "Latin"); // À
                                                             // Latin Extended-B end
        assert_eq!(detect_char_script('\u{024F}'), "Latin");
        // IPA Extensions
        assert_eq!(detect_char_script('\u{0250}'), "Latin");
        assert_eq!(detect_char_script('\u{02AF}'), "Latin");
        // Latin Extended Additional
        assert_eq!(detect_char_script('\u{1E00}'), "Latin");
        assert_eq!(detect_char_script('\u{1EFF}'), "Latin");
    }

    #[test]
    fn test_greek_block_boundaries() {
        assert_eq!(detect_char_script('\u{0370}'), "Greek");
        assert_eq!(detect_char_script('\u{03FF}'), "Greek");
        // Greek Extended
        assert_eq!(detect_char_script('\u{1F00}'), "Greek");
        assert_eq!(detect_char_script('\u{1FFE}'), "Greek");
        // U+1FFF is unassigned; before #774 the block table gave it "Greek".
        assert_eq!(detect_char_script('\u{1FFF}'), "Common");
    }

    #[test]
    fn test_cyrillic_block_boundaries() {
        assert_eq!(detect_char_script('\u{0400}'), "Cyrillic");
        assert_eq!(detect_char_script('\u{04FF}'), "Cyrillic");
        // Cyrillic Supplement
        assert_eq!(detect_char_script('\u{0500}'), "Cyrillic");
        assert_eq!(detect_char_script('\u{052F}'), "Cyrillic");
        // Cyrillic Extended-A
        assert_eq!(detect_char_script('\u{2DE0}'), "Cyrillic");
        assert_eq!(detect_char_script('\u{2DFF}'), "Cyrillic");
        // Cyrillic Extended-B
        assert_eq!(detect_char_script('\u{A640}'), "Cyrillic");
        assert_eq!(detect_char_script('\u{A69F}'), "Cyrillic");
    }

    #[test]
    fn test_arabic_block_boundaries() {
        assert_eq!(detect_char_script('\u{0600}'), "Arabic");
        assert_eq!(detect_char_script('\u{06FF}'), "Arabic");
        // Arabic Supplement
        assert_eq!(detect_char_script('\u{0750}'), "Arabic");
        assert_eq!(detect_char_script('\u{077F}'), "Arabic");
        // Arabic Extended-A
        assert_eq!(detect_char_script('\u{08A0}'), "Arabic");
        assert_eq!(detect_char_script('\u{08FF}'), "Arabic");
        // Arabic Presentation Forms-A
        assert_eq!(detect_char_script('\u{FB50}'), "Arabic");
        // Arabic Presentation Forms-B. Its last letter is U+FEFC; U+FEFF, the byte order
        // mark, sits in the block and is Common (Finding 5 of the Lean detection model).
        // This used to assert Arabic, which is what made a BOM-prefixed file mixed-script.
        assert_eq!(detect_char_script('\u{FE70}'), "Arabic");
        assert_eq!(detect_char_script('\u{FEFC}'), "Arabic");
        assert_eq!(detect_char_script('\u{FEFF}'), "Common");
        assert_eq!(block_script('\u{FEFF}'), "Arabic");
    }

    /// Finding 5 of the Lean detection model: the block table gave a script to code
    /// points the UCD calls Common. One per block the carve-out table touches, by name.
    #[test]
    fn ucd_common_code_points_in_a_script_block_are_common() {
        for (ch, block) in [
            ('\u{00D7}', "Latin"),      // MULTIPLICATION SIGN
            ('\u{00F7}', "Latin"),      // DIVISION SIGN
            ('\u{0387}', "Greek"),      // GREEK ANO TELEIA
            ('\u{060C}', "Arabic"),     // ARABIC COMMA
            ('\u{061F}', "Arabic"),     // ARABIC QUESTION MARK
            ('\u{0640}', "Arabic"),     // ARABIC TATWEEL
            ('\u{0964}', "Devanagari"), // DEVANAGARI DANDA
            ('\u{0965}', "Devanagari"), // DEVANAGARI DOUBLE DANDA
            ('\u{0E3F}', "Thai"),       // THAI CURRENCY SYMBOL BAHT
            ('\u{30FB}', "Katakana"),   // KATAKANA MIDDLE DOT
            ('\u{30FC}', "Katakana"),   // KATAKANA-HIRAGANA PROLONGED SOUND MARK
            ('\u{FEFF}', "Arabic"),     // ZERO WIDTH NO-BREAK SPACE (BOM)
        ] {
            let cp = ch as u32;
            assert_eq!(detect_char_script(ch), "Common", "U+{cp:04X}");
            assert_eq!(block_script(ch), block, "U+{cp:04X} block script");
        }
    }

    /// The consequence that made it a defect: text with one of these was mixed-script.
    #[test]
    fn a_common_code_point_in_a_script_block_does_not_mix_scripts() {
        assert!(
            !is_mixed_script("\u{FEFF}hello"),
            "a BOM-prefixed English file"
        );
        // Bengali word + DEVANAGARI DANDA: Bengali writes the danda too.
        assert!(!is_mixed_script(
            "\u{09AC}\u{09BE}\u{0982}\u{09B2}\u{09BE}\u{0964}"
        ));
        // Thaana word + ARABIC COMMA.
        assert!(!is_mixed_script("\u{078B}\u{07A8}\u{0788}\u{07AC}\u{060C}"));
        // Greek + MULTIPLICATION SIGN.
        assert!(!is_mixed_script("\u{03B1}\u{00D7}\u{03B2}"));
        assert_eq!(detect_scripts("\u{FEFF}hello"), vec!["Latin"]);
        // ...and a real mix still is one.
        assert!(is_mixed_script("hell\u{043E}"));
    }

    /// `Script=Inherited` marks keep their block's script: the exemption the strip of
    /// cross-script marks relies on (CVE-2017-7833, an Arabic shadda on a Latin base).
    #[test]
    fn inherited_marks_keep_the_script_of_their_block() {
        assert_eq!(detect_char_script('\u{0651}'), "Arabic");
        assert!(is_mixed_script("exa\u{0651}mple"));
        assert!(!is_mixed_script("\u{0645}\u{064E}"));
    }

    /// Finding 5: no code point resolved to Bopomofo, so the `HANB` set was unreachable.
    #[test]
    fn bopomofo_is_detected_and_reaches_its_augmented_set() {
        for ch in ['\u{02EA}', '\u{3105}', '\u{312F}', '\u{31A0}', '\u{31BF}'] {
            assert_eq!(detect_char_script(ch), "Bopomofo", "U+{:04X}", ch as u32);
        }
        // Unassigned code points inside the block still resolve to nothing (#774).
        assert_eq!(detect_char_script('\u{3100}'), "Common");
        assert!(is_mixed_script("a\u{3105}"), "Latin + Bopomofo");
        assert!(
            !is_mixed_script("\u{6F22}\u{3105}"),
            "Han + Bopomofo: Chinese"
        );
        assert!(is_mixed_script("\u{3072}\u{3105}"), "Hiragana + Bopomofo");
        assert!(is_mixed_script("\u{D55C}\u{3105}"), "Hangul + Bopomofo");
    }

    /// The carve-out table is sorted, and every span lies inside a range the block
    /// table gives a script to: otherwise it carves nothing and is stale.
    #[test]
    fn the_common_carveouts_sit_inside_script_ranges() {
        assert!(!SCRIPT_COMMON_CARVEOUTS.is_empty());
        for w in SCRIPT_COMMON_CARVEOUTS.windows(2) {
            assert!(w[0].1 < w[1].0, "carve-outs overlap or are unsorted: {w:?}");
        }
        for &(start, end) in SCRIPT_COMMON_CARVEOUTS {
            let inside = SCRIPT_RANGES.iter().any(|&(s, e, script)| {
                s <= start && end <= e && script != "Common" && script != "Inherited"
            });
            assert!(inside, "U+{start:04X}..U+{end:04X} is in no script's range");
        }
    }

    #[test]
    fn test_han_supplementary_planes() {
        // CJK Unified Ideographs main block
        assert_eq!(detect_char_script('\u{4E00}'), "Han");
        assert_eq!(detect_char_script('\u{9FFF}'), "Han");
        // CJK Extension A
        assert_eq!(detect_char_script('\u{3400}'), "Han");
        assert_eq!(detect_char_script('\u{4DBF}'), "Han");
        // CJK Extension B (SMP)
        assert_eq!(detect_char_script('\u{20000}'), "Han");
        assert_eq!(detect_char_script('\u{2A6DF}'), "Han");
        // CJK Extension C
        assert_eq!(detect_char_script('\u{2A700}'), "Han");
        // CJK Extension G
        assert_eq!(detect_char_script('\u{30000}'), "Han");
    }

    #[test]
    fn test_hangul_block_boundaries() {
        // Jamo
        assert_eq!(detect_char_script('\u{1100}'), "Hangul");
        assert_eq!(detect_char_script('\u{11FF}'), "Hangul");
        // Compatibility Jamo
        assert_eq!(detect_char_script('\u{3131}'), "Hangul");
        // U+3130 is unassigned; before #774 the block table gave it "Hangul".
        assert_eq!(detect_char_script('\u{3130}'), "Common");
        assert_eq!(detect_char_script('\u{318E}'), "Hangul");
        // U+318F is unassigned; before #774 the block table gave it "Hangul".
        assert_eq!(detect_char_script('\u{318F}'), "Common");
        // Syllables
        assert_eq!(detect_char_script('\u{AC00}'), "Hangul");
        assert_eq!(detect_char_script('\u{D7A3}'), "Hangul");
        // U+D7AF is unassigned; before #774 the block table gave it "Hangul".
        assert_eq!(detect_char_script('\u{D7AF}'), "Common");
    }

    // ── detect_char_script for Common/Inherited ─────────────────

    #[test]
    fn test_common_detection() {
        assert_eq!(detect_char_script('0'), "Common");
        assert_eq!(detect_char_script(' '), "Common");
        assert_eq!(detect_char_script('!'), "Common");
    }

    #[test]
    fn test_inherited_combining_diacriticals() {
        assert_eq!(detect_char_script('\u{0300}'), "Inherited"); // Combining grave
        assert_eq!(detect_char_script('\u{036F}'), "Inherited"); // End of block
    }

    #[test]
    fn test_inherited_combining_extended() {
        assert_eq!(detect_char_script('\u{1AB0}'), "Inherited");
        assert_eq!(detect_char_script('\u{1AEB}'), "Inherited");
        // U+1AFF is unassigned; before #774 the block table gave it "Inherited".
        assert_eq!(detect_char_script('\u{1AFF}'), "Common");
    }

    #[test]
    fn test_inherited_combining_supplement() {
        assert_eq!(detect_char_script('\u{1DC0}'), "Inherited");
        assert_eq!(detect_char_script('\u{1DFF}'), "Inherited");
    }

    #[test]
    fn test_inherited_combining_symbols() {
        assert_eq!(detect_char_script('\u{20D0}'), "Inherited");
        assert_eq!(detect_char_script('\u{20F0}'), "Inherited");
        // U+20FF is unassigned; before #774 the block table gave it "Inherited".
        assert_eq!(detect_char_script('\u{20FF}'), "Common");
    }

    #[test]
    fn test_inherited_combining_half_marks() {
        assert_eq!(detect_char_script('\u{FE20}'), "Inherited");
        assert_eq!(detect_char_script('\u{FE2F}'), "Inherited");
    }

    // ── Mixed-script ordering ───────────────────────────────────

    #[test]
    fn test_script_order_preserved() {
        let scripts = detect_scripts("hello Москва");
        assert_eq!(scripts, vec!["Latin", "Cyrillic"]);
    }

    #[test]
    fn test_three_scripts_detected() {
        let scripts = detect_scripts("abc мир 日本");
        assert_eq!(scripts.len(), 3);
        assert_eq!(scripts[0], "Latin");
        assert_eq!(scripts[1], "Cyrillic");
        assert_eq!(scripts[2], "Han");
    }

    #[test]
    fn test_empty_string_no_scripts() {
        let scripts = detect_scripts("");
        assert!(scripts.is_empty());
    }

    #[test]
    fn test_digits_only_no_scripts() {
        let scripts = detect_scripts("12345");
        assert!(scripts.is_empty());
    }

    // ── Supplementary block edge cases ──────────────────────────

    #[test]
    fn test_syriac_supplement() {
        assert_eq!(detect_char_script('\u{0860}'), "Syriac");
        assert_eq!(detect_char_script('\u{086A}'), "Syriac");
        // U+086F is unassigned; before #774 the block table gave it "Syriac".
        assert_eq!(detect_char_script('\u{086F}'), "Common");
    }

    #[test]
    fn test_latin_ligatures_in_alphabetic_pf() {
        // FB00–FB06 are LATIN ligatures, not Armenian.
        // They share the Alphabetic Presentation Forms block with Armenian
        // ligatures (FB13–FB17), which caused the original misclassification.
        assert_eq!(detect_char_script('\u{FB00}'), "Latin"); // ﬀ  LATIN SMALL LIGATURE FF
        assert_eq!(detect_char_script('\u{FB01}'), "Latin"); // ﬁ  LATIN SMALL LIGATURE FI
        assert_eq!(detect_char_script('\u{FB02}'), "Latin"); // ﬂ  LATIN SMALL LIGATURE FL
        assert_eq!(detect_char_script('\u{FB03}'), "Latin"); // ﬃ  LATIN SMALL LIGATURE FFI
        assert_eq!(detect_char_script('\u{FB04}'), "Latin"); // ﬄ  LATIN SMALL LIGATURE FFL
        assert_eq!(detect_char_script('\u{FB05}'), "Latin"); // ﬅ  LATIN SMALL LIGATURE LONG S T
        assert_eq!(detect_char_script('\u{FB06}'), "Latin"); // ﬆ  LATIN SMALL LIGATURE ST
    }

    #[test]
    fn test_armenian_ligatures_in_alphabetic_pf() {
        // FB13–FB17 are the actual Armenian ligatures in Alphabetic PF.
        assert_eq!(detect_char_script('\u{FB13}'), "Armenian"); // ﬓ  ARMENIAN SMALL LIGATURE MEN NOW
        assert_eq!(detect_char_script('\u{FB14}'), "Armenian"); // ﬔ  ARMENIAN SMALL LIGATURE MEN ECH
        assert_eq!(detect_char_script('\u{FB15}'), "Armenian"); // ﬕ  ARMENIAN SMALL LIGATURE MEN INI
        assert_eq!(detect_char_script('\u{FB16}'), "Armenian"); // ﬖ  ARMENIAN SMALL LIGATURE VEW NOW
        assert_eq!(detect_char_script('\u{FB17}'), "Armenian"); // ﬗ  ARMENIAN SMALL LIGATURE MEN XEH
    }

    #[test]
    fn test_latin_ligature_fi_detected_as_latin_in_text() {
        // Regression: detect_scripts("ﬁ") previously returned [Armenian]
        let scripts = detect_scripts("ﬁ");
        assert_eq!(scripts, vec!["Latin" as &str]);
    }

    #[test]
    fn test_armenian_ligature_detected_in_text() {
        // Regression: detect_scripts("ﬓ") previously returned [] (Common)
        let scripts = detect_scripts("ﬓ");
        assert_eq!(scripts, vec!["Armenian"]);
    }

    #[test]
    fn test_mixed_latin_and_armenian_ligatures() {
        // Text containing both Latin ligature ﬁ and Armenian ligature ﬓ
        let scripts = detect_scripts("ﬁﬓ");
        assert_eq!(scripts, vec!["Latin", "Armenian"]);
    }

    #[test]
    fn test_devanagari_extended_range() {
        assert_eq!(detect_char_script('\u{A8E0}'), "Devanagari");
        assert_eq!(detect_char_script('\u{A8FF}'), "Devanagari");
    }

    #[test]
    fn test_ethiopic_extended() {
        assert_eq!(detect_char_script('\u{2D80}'), "Ethiopic");
        assert_eq!(detect_char_script('\u{2DDE}'), "Ethiopic");
        // U+2DDF is unassigned; before #774 the block table gave it "Ethiopic".
        assert_eq!(detect_char_script('\u{2DDF}'), "Common");
    }

    #[test]
    fn test_ethiopic_extended_a() {
        assert_eq!(detect_char_script('\u{AB01}'), "Ethiopic");
        // U+AB00 is unassigned; before #774 the block table gave it "Ethiopic".
        assert_eq!(detect_char_script('\u{AB00}'), "Common");
        assert_eq!(detect_char_script('\u{AB2E}'), "Ethiopic");
        // U+AB2F is unassigned; before #774 the block table gave it "Ethiopic".
        assert_eq!(detect_char_script('\u{AB2F}'), "Common");
    }

    #[test]
    fn test_cherokee_supplement_range() {
        assert_eq!(detect_char_script('\u{AB70}'), "Cherokee");
        assert_eq!(detect_char_script('\u{ABBF}'), "Cherokee");
    }

    #[test]
    fn test_canadian_aboriginal_extended() {
        assert_eq!(detect_char_script('\u{18B0}'), "CanadianAboriginal");
        assert_eq!(detect_char_script('\u{18F5}'), "CanadianAboriginal");
        // U+18FF is unassigned; before #774 the block table gave it "CanadianAboriginal".
        assert_eq!(detect_char_script('\u{18FF}'), "Common");
    }

    #[test]
    fn test_georgian_extended() {
        assert_eq!(detect_char_script('\u{1C90}'), "Georgian");
        assert_eq!(detect_char_script('\u{1CBF}'), "Georgian");
    }

    #[test]
    fn test_myanmar_extended_a_range() {
        assert_eq!(detect_char_script('\u{AA60}'), "Myanmar");
        assert_eq!(detect_char_script('\u{AA7F}'), "Myanmar");
    }

    #[test]
    fn test_khmer_symbols_range() {
        assert_eq!(detect_char_script('\u{19E0}'), "Khmer");
        assert_eq!(detect_char_script('\u{19FF}'), "Khmer");
    }

    // ── resolve_auto_lang tests ─────────────────────────────────

    #[test]
    fn test_resolve_auto_lang_thai() {
        assert_eq!(resolve_auto_lang("ภาษาไทย"), Some("th".to_owned()));
    }

    #[test]
    fn test_resolve_auto_lang_new_scripts() {
        // One representative LETTER per script added in v0.3.0+, asserting the
        // SCRIPT_RANGES entry and script_to_lang() arm agree end to end. Without
        // this, a typo in either table for a new script would go undetected.
        let cases: &[(char, &str)] = &[
            ('\u{0710}', "syr"), // Syriac letter alaph
            ('\u{07CA}', "nqo"), // NKo letter a
            ('\u{13A0}', "chr"), // Cherokee letter a
            ('\u{1700}', "tl"),  // Tagalog letter a
            ('\u{1950}', "tdd"), // Tai Le letter ka
            ('\u{1980}', "khb"), // New Tai Lue letter high qa
            ('\u{1A00}', "bug"), // Buginese letter ka
            ('\u{1A20}', "nod"), // Tai Tham letter high ka
            ('\u{1B05}', "ban"), // Balinese letter akara
            ('\u{1B83}', "su"),  // Sundanese letter a
            ('\u{1C5A}', "sat"), // Ol Chiki letter la
            ('\u{2C80}', "cop"), // Coptic capital letter alfa
            ('\u{2D30}', "tzm"), // Tifinagh letter ya
            ('\u{A4D0}', "lis"), // Lisu letter ba
            ('\u{A500}', "vai"), // Vai syllable ee
            ('\u{A6A0}', "bax"), // Bamum letter a
            ('\u{AA00}', "cjm"), // Cham letter a
            ('\u{AAE0}', "mni"), // Meetei Mayek letter e
        ];
        for &(ch, lang) in cases {
            assert_eq!(
                resolve_auto_lang(&ch.to_string()),
                Some(lang.to_owned()),
                "U+{:04X} should resolve to {lang}",
                ch as u32
            );
        }
    }

    #[test]
    fn test_resolve_auto_lang_latin_only() {
        assert_eq!(resolve_auto_lang("hello"), None);
    }

    #[test]
    fn test_resolve_auto_lang_empty() {
        assert_eq!(resolve_auto_lang(""), None);
    }

    #[test]
    fn test_resolve_auto_lang_accented_latin() {
        assert_eq!(resolve_auto_lang("café"), None);
    }

    #[test]
    fn test_resolve_auto_lang_mixed_latin_cyrillic() {
        assert_eq!(resolve_auto_lang("Hello Москва"), Some("ru".to_owned()));
    }

    #[test]
    fn test_resolve_auto_lang_hiragana() {
        assert_eq!(resolve_auto_lang("こんにちは"), Some("ja".to_owned()));
    }

    #[test]
    fn test_resolve_auto_lang_han() {
        assert_eq!(resolve_auto_lang("中文"), Some("zh".to_owned()));
    }

    #[test]
    fn test_resolve_auto_lang_hangul() {
        assert_eq!(resolve_auto_lang("한국어"), Some("ko".to_owned()));
    }

    #[test]
    fn test_resolve_auto_lang_arabic() {
        assert_eq!(resolve_auto_lang("العربية"), Some("ar".to_owned()));
    }

    #[test]
    fn test_resolve_auto_lang_hebrew() {
        assert_eq!(resolve_auto_lang("עברית"), Some("he".to_owned()));
    }

    #[test]
    fn test_resolve_auto_lang_georgian() {
        assert_eq!(resolve_auto_lang("ქართული"), Some("ka".to_owned()));
    }

    #[test]
    fn test_resolve_auto_lang_armenian() {
        assert_eq!(resolve_auto_lang("Հայերեն"), Some("hy".to_owned()));
    }

    #[test]
    fn test_resolve_auto_lang_unmapped_script() {
        // Runic character — no language mapping
        assert_eq!(resolve_auto_lang("\u{16A0}"), None);
    }

    // ── Language discriminator tests ──────────────────────────────

    #[test]
    fn test_discriminate_ukrainian_by_exclusive_chars() {
        // ї is exclusively Ukrainian among our Cyrillic profiles
        assert_eq!(
            resolve_auto_lang("Київ — столиця України"),
            Some("uk".to_owned())
        );
    }

    #[test]
    fn test_discriminate_serbian_by_exclusive_chars() {
        // ћ and ђ are exclusively Serbian
        assert_eq!(resolve_auto_lang("Ђорђе и Ћирилица"), Some("sr".to_owned()));
    }

    #[test]
    fn test_discriminate_persian_by_exclusive_chars() {
        // پ چ ژ گ are exclusively Persian among our Arabic profiles
        assert_eq!(resolve_auto_lang("پارسی زبان"), Some("fa".to_owned()));
    }

    #[test]
    fn test_discriminate_vietnamese_by_exclusive_chars() {
        // ơ and ư are exclusively Vietnamese
        assert_eq!(
            resolve_auto_lang("Việt Nam có nhiều người"),
            Some("vi".to_owned())
        );
    }

    #[test]
    fn test_discriminate_turkish_by_exclusive_chars() {
        // İ and ı are exclusively Turkish
        assert_eq!(
            resolve_auto_lang("İstanbul güzel bir şehır"),
            Some("tr".to_owned())
        );
    }

    #[test]
    fn test_discriminate_german_by_exclusive_chars() {
        // ß is exclusively German
        assert_eq!(
            resolve_auto_lang("Straße nach Süden"),
            Some("de".to_owned())
        );
    }

    #[test]
    fn test_discriminate_first_hit_wins() {
        // Mix Ukrainian ї and Serbian ћ — first discriminator (ї → uk) wins
        assert_eq!(resolve_auto_lang("їћ"), Some("uk".to_owned()));
    }

    #[test]
    fn test_discriminate_cyrillic_no_exclusive_chars() {
        // Plain Russian text with no exclusive chars — default to ru
        assert_eq!(resolve_auto_lang("Москва"), Some("ru".to_owned()));
    }

    #[test]
    fn test_discriminate_arabic_no_exclusive_chars() {
        // Plain Arabic text with no Persian chars — default to ar
        assert_eq!(resolve_auto_lang("العربية"), Some("ar".to_owned()));
    }

    #[test]
    fn test_discriminate_latin_no_exclusive_chars() {
        // Accented Latin with no exclusive chars — returns None (no lang)
        assert_eq!(resolve_auto_lang("café"), None);
    }

    #[test]
    fn test_discriminate_latin_ascii_only() {
        // Pure ASCII — returns None
        assert_eq!(resolve_auto_lang("hello"), None);
    }

    #[test]
    fn strong_dir_classifies_ltr_rtl_and_neutral() {
        // Strong LTR: Latin, Cyrillic, Greek, CJK letters.
        for ch in ['a', 'Z', 'д', 'Ω', '中', '한'] {
            assert_eq!(strong_dir(ch), Some(StrongDir::Ltr), "{ch:?}");
        }
        // Strong RTL: Hebrew, Arabic, Syriac, Thaana, N'Ko letters.
        for ch in ['\u{05D5}', '\u{0627}', '\u{0710}', '\u{0780}', '\u{07CA}'] {
            assert_eq!(strong_dir(ch), Some(StrongDir::Rtl), "{ch:?}");
        }
        // Neutral: ASCII digits, Arabic-Indic digits (AN), punctuation, space, mark.
        for ch in ['0', '\u{0664}', '.', '-', ' ', '\u{0301}'] {
            assert_eq!(strong_dir(ch), None, "{ch:?}");
        }
    }

    #[test]
    fn has_bidi_conflict_only_on_ltr_plus_rtl() {
        // LTR + RTL letters => conflict.
        assert!(has_bidi_conflict("varonis\u{05D5}")); // Latin + Hebrew vav
        assert!(has_bidi_conflict("\u{05D5}.\u{05E7}\u{05D5}\u{05DD}com")); // Hebrew + Latin
        assert!(has_bidi_conflict("\u{0430}\u{05D5}")); // Cyrillic + Hebrew (no Latin)
                                                        // Single-direction strings => no conflict.
        assert!(!has_bidi_conflict("varonis.com")); // all LTR
        assert!(!has_bidi_conflict("\u{05D0}\u{05EA}\u{05E8}")); // all Hebrew (RTL)
        assert!(!has_bidi_conflict("google\u{0440}\u{0444}")); // Latin + Cyrillic, both LTR
                                                               // Digits never create a conflict on their own.
        assert!(!has_bidi_conflict("\u{05D5}443")); // Hebrew + ASCII digits
        assert!(!has_bidi_conflict("\u{05D5}\u{0664}")); // Hebrew + Arabic-Indic digit (AN)
    }
}
