//! Build-time checks and fixes for the confusable fold tables: which non-ASCII
//! targets the Latin table may hold, and the canonical-singleton rows (#481, #831).

use std::collections::BTreeMap;
use std::path::Path;

use super::readers::read_str_str_tsv;

/// Non-ASCII targets that are not Latin letters and are allowed anyway.
///
/// `Script=Common` characters belong to no script, so the "stay inside the script this
/// table folds toward" rule has nothing to say about them; they are neither the Greek nor
/// the Cyrillic target the assert exists to reject. The list is explicit and short so that
/// admitting one is a decision with a name on it, rather than a side effect of a block
/// range — U+00F7 was reachable only because it sits inside Latin-1 Supplement, which is
/// not all letters (#847 review).
///
/// Each entry is also checked against the source set below: a target that is itself a
/// source would chain the fold whatever its script.
pub(crate) const COMMON_SCRIPT_TARGETS: &[char] = &[
    // U+2797 HEAVY DIVISION SIGN folds here. Both are `Sm`, neither is a letter, and
    // there is no ASCII division sign to prefer — `/` is a solidus and means something
    // else.
    '\u{00F7}',
];

/// The letters [`is_latin_letter`] accepts beyond ASCII, as inclusive code point ranges:
/// every letter Unicode 17.0 assigns to `Script=Latin` in the blocks named below.
///
/// A pinned list, not `char::is_alphabetic`. That answer comes from the compiling
/// toolchain's Unicode tables, so it moved with the compiler: U+A7CE, the target of the
/// U+0295 row, is a Unicode 17.0 letter, and every rustc before 1.92 called it a
/// non-letter and failed the build below the declared `rust-version` (#1380). These ranges
/// are what `is_alphabetic` answers inside the same blocks on a Unicode 17.0 toolchain,
/// less the letters `Scripts.txt` 17.0 gives to Greek, Cyrillic or `Common`, so the check
/// gives one answer on every toolchain. `tests/codegen_toolchain_independence.rs` holds the
/// list to both sources: `is_alphabetic`, and the `Script=Latin` ranges of
/// `tests/fixtures/ucd_script_ranges.tsv`.
const LATIN_LETTERS: &[(u32, u32)] = &[
    // Latin-1 Supplement letters, then Latin Extended-A and -B. The block is not all
    // letters: U+00D7 MULTIPLICATION SIGN and U+00F7 DIVISION SIGN sit inside it and are
    // `Sm`, so a block test alone would admit a mathematical operator as a fold target and
    // weaken the assert this exists to make.
    (0x00C0, 0x00D6),
    (0x00D8, 0x00F6),
    (0x00F8, 0x024F),
    (0x0250, 0x02AF), // IPA Extensions
    // Phonetic Extensions and its Supplement, less the Greek letters U+1D26..=U+1D2A,
    // U+1D5D..=U+1D61, U+1D66..=U+1D6A and U+1DBF, and the Cyrillic letters U+1D2B and
    // U+1D78.
    (0x1D00, 0x1D25),
    (0x1D2C, 0x1D5C),
    (0x1D62, 0x1D65),
    (0x1D6B, 0x1D77),
    (0x1D79, 0x1DBE),
    (0x1E00, 0x1EFF), // Latin Extended Additional
    (0x2C60, 0x2C7F), // Latin Extended-C
    // Latin Extended-D, less the modifier symbols (`Sk`) U+A720, U+A721, U+A789 and
    // U+A78A, less U+A788 MODIFIER LETTER LOW CIRCUMFLEX ACCENT, a letter (`Lm`) whose
    // script is `Common`, and less U+A7DD..=U+A7F0, which Unicode 17.0 does not assign.
    (0xA722, 0xA787),
    (0xA78B, 0xA7DC),
    (0xA7F1, 0xA7FF),
    // Latin Extended-E, less the modifier symbols (`Sk`) U+AB5B, U+AB6A and U+AB6B, less
    // U+AB65 GREEK LETTER SMALL CAPITAL OMEGA, and less U+AB6C..=U+AB6F, which Unicode
    // 17.0 does not assign.
    (0xAB30, 0xAB5A),
    (0xAB5C, 0xAB64),
    (0xAB66, 0xAB69),
];

/// True for a Latin **letter** (#831).
///
/// `build.rs` has no script property and no dependency that supplies one, so this is a
/// range list ([`LATIN_LETTERS`]). It is narrower than `Script=Latin` in one direction
/// only: a Latin letter outside the list, in a block it does not name or assigned after
/// Unicode 17.0, fails the build rather than passing quietly, which is the safe direction
/// for an assert whose job is to keep a Greek or Cyrillic target out of a table that folds
/// toward Latin. Widen it when a row needs it, and look at the row.
///
/// Beyond ASCII, every code point it accepts is `Script=Latin` in `Scripts.txt` 17.0. The
/// Latin blocks also hold 17 Greek letters, 2 Cyrillic letters and the `Common` modifier
/// letter U+A788; the list leaves them out, so a row that targets one fails the build. A
/// non-ASCII `Common` character passes the build's check only where
/// [`COMMON_SCRIPT_TARGETS`] names it.
pub(crate) fn is_latin_letter(ch: char) -> bool {
    let cp = ch as u32;
    ch.is_ascii()
        || LATIN_LETTERS
            .iter()
            .any(|&(lo, hi)| (lo..=hi).contains(&cp))
}

/// #481: inject "real" canonical-singleton rows into a char→str fold table. For each
/// singleton `s → g` (from `canonical_singletons.tsv`), give `s` the same value as `g`
/// **only when `g` already folds** (has an entry). That is the real recovery gap — the
/// raw singleton should fold exactly as its canonical target (U+1F77 GREEK IOTA WITH
/// OXIA → "i", like its tonos form U+03AF). When `g` does not fold, `s` is a benign
/// passthrough re-encoding (same non-target letter, two encodings); a row there would
/// put a foreign-script value in the table and turn the fold into a partial normalizer,
/// so it is skipped (carved out in the form-invariance oracle instead). Never overrides
/// a curated row.
pub(crate) fn inject_folding_singleton_rows(
    singletons_path: &Path,
    entries: &mut BTreeMap<u32, String>,
) {
    for (s_hex, g_hex) in read_str_str_tsv(singletons_path) {
        let s = u32::from_str_radix(s_hex.trim(), 16)
            .unwrap_or_else(|e| panic!("bad singleton hex '{s_hex}': {e}"));
        let g = u32::from_str_radix(g_hex.trim(), 16)
            .unwrap_or_else(|e| panic!("bad singleton hex '{g_hex}': {e}"));
        if entries.contains_key(&s) {
            continue;
        }
        if let Some(value) = entries.get(&g).cloned() {
            entries.insert(s, value);
        }
    }
}

/// Fail the build if any character of any value in `table` is itself a source of `table`
/// (#831, #723).
///
/// A chained row makes the fold take more than one step, so a single-pass caller stops
/// one step short of the fixed point the iterating ones reach. Every character of the
/// target, not just a single-character one: `044B` -> `\u{0185}i` passed a `len() == 1`
/// form of this check, and `0185` is itself a source that folds to `b`.
///
/// Run on every table and every value, ASCII included. The cyrillic, hebrew and arabic
/// tables hold ASCII sources, so an ASCII character in one of their values can chain.
pub(crate) fn assert_no_chained_rows(table: &str, entries: &BTreeMap<u32, String>) {
    for (&cp, value) in entries {
        for (i, ch) in value.chars().enumerate() {
            assert!(
                !entries.contains_key(&(ch as u32)),
                "{table}: U+{cp:04X} maps to {value:?}, whose character {i} (U+{:04X}) is \
                 itself a source. That chains the fold, so a single-pass caller stops one \
                 step short of the fixed point the iterating ones reach (#831, #723).",
                ch as u32
            );
        }
    }
}
