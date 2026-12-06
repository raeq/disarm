//! The build script generates the same source on every toolchain (#1380).
//!
//! Two parts of it asked the compiling toolchain's Unicode tables. `is_latin_letter`
//! (`codegen/confusables.rs`) decides which non-ASCII fold targets `confusables_to_latin.tsv`
//! may hold, and `build.rs` fails the build on any other. It called `char::is_alphabetic`.
//! U+A7CE is a Unicode 17.0 letter, so every rustc before 1.92 called it a non-letter and
//! the build failed below the `rust-version` the manifest declares. A newer toolchain moved
//! it the other way: on a Unicode 18.0 rustc the check also admitted U+A7DD and U+AB6C,
//! which Unicode 17.0 does not assign. The check now reads a pinned list. The tests below
//! hold it to what `is_alphabetic` answers on a Unicode 17.0 toolchain inside the blocks the
//! check names, less the letters `Scripts.txt` 17.0 gives to another script, and keep the
//! rejections it exists for. Those blocks hold 17 Greek letters, 2 Cyrillic letters and a
//! `Common` modifier letter, which `is_alphabetic` alone accepted.
//!
//! `phf_codegen` wrote each table key with `Debug`, which prints a character raw or as a
//! `\u{..}` escape by asking the same tables whether it is printable. Rustc 1.88 and a
//! current stable wrote the same tables as different source. Keys are now spelled by
//! `codegen/literals.rs`, whose rule reads no Unicode property.

// The build script's own modules, so the tests call the code the build runs. `readers` is
// what `confusables` imports, and what reads the assigned ranges below.
#[path = "../codegen/confusables.rs"]
#[allow(dead_code)]
mod confusables;
#[path = "../codegen/literals.rs"]
mod literals;
#[path = "../codegen/readers.rs"]
#[allow(dead_code)]
mod readers;

use std::path::Path;

use confusables::{is_latin_letter, COMMON_SCRIPT_TARGETS};
use literals::{char_literal, str_literal};

/// The blocks the check accepted letters from when it asked `is_alphabetic`.
const BLOCKS: &[(u32, u32)] = &[
    (0x00C0, 0x024F), // Latin-1 Supplement letters, Latin Extended-A/B
    (0x0250, 0x02AF), // IPA Extensions
    (0x1D00, 0x1DBF), // Phonetic Extensions (+ Supplement)
    (0x1E00, 0x1EFF), // Latin Extended Additional
    (0x2C60, 0x2C7F), // Latin Extended-C
    (0xA720, 0xA7FF), // Latin Extended-D
    (0xAB30, 0xAB6F), // Latin Extended-E
];

fn ch(cp: u32) -> char {
    char::from_u32(cp).expect("a scalar value")
}

fn in_blocks(cp: u32) -> bool {
    BLOCKS.iter().any(|&(lo, hi)| (lo..=hi).contains(&cp))
}

/// The code points Unicode 17.0 assigns, from the table the library ships.
fn assigned() -> Vec<(u32, u32)> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tables/data/assigned_ranges.tsv");
    readers::read_range_tsv(&path)
}

fn in_ranges(ranges: &[(u32, u32)], cp: u32) -> bool {
    let i = ranges.partition_point(|&(_, end)| end < cp);
    ranges.get(i).is_some_and(|&(start, _)| start <= cp)
}

/// UCD 17.0 `Scripts.txt` for the scripts `src/scripts.rs` curates, Latin among them. It is
/// the independent answer to "is this Latin": the build script has no script property.
const SCRIPTS: &str = include_str!("fixtures/ucd_script_ranges.tsv");

/// The `Script=Latin` ranges of the fixture, sorted.
fn latin_ranges() -> Vec<(u32, u32)> {
    let mut ranges = Vec::new();
    for line in SCRIPTS.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let [start, end, script] = fields[..] else {
            panic!("not a `start\\tend\\tscript` row: {line:?}");
        };
        if script.trim() == "Latin" {
            let hex = |h: &str| u32::from_str_radix(h.trim(), 16).expect("a hex code point");
            ranges.push((hex(start), hex(end)));
        }
    }
    ranges.sort_unstable();
    // A misread fixture would make every test below that reads it pass, so check the
    // reading on letters whose script is not in doubt.
    for (cp, latin) in [
        (0x0041, true),
        (0x1E00, true),
        (0x03BF, false),
        (0x043E, false),
    ] {
        assert_eq!(in_ranges(&ranges, cp), latin, "U+{cp:04X} in the fixture");
    }
    ranges
}

fn assert_rejected(lo: u32, hi: u32, script: &str) {
    for cp in lo..=hi {
        assert!(
            !is_latin_letter(ch(cp)),
            "U+{cp:04X} is {script} in Scripts.txt 17.0, not Latin"
        );
    }
}

#[test]
fn the_greek_small_capitals_in_phonetic_extensions_are_not_latin() {
    // U+1D26 GREEK LETTER SMALL CAPITAL GAMMA .. U+1D2A GREEK LETTER SMALL CAPITAL PSI.
    assert_rejected(0x1D26, 0x1D2A, "Greek");
}

#[test]
fn the_greek_modifier_letters_in_phonetic_extensions_are_not_latin() {
    // U+1D5D MODIFIER LETTER SMALL BETA .. U+1D61 MODIFIER LETTER SMALL CHI.
    assert_rejected(0x1D5D, 0x1D61, "Greek");
}

#[test]
fn the_greek_subscript_letters_in_phonetic_extensions_are_not_latin() {
    // U+1D66 GREEK SUBSCRIPT SMALL LETTER BETA .. U+1D6A GREEK SUBSCRIPT SMALL LETTER CHI.
    assert_rejected(0x1D66, 0x1D6A, "Greek");
}

#[test]
fn modifier_letter_small_theta_is_not_latin() {
    // U+1DBF, the last letter of Phonetic Extensions Supplement.
    assert_rejected(0x1DBF, 0x1DBF, "Greek");
}

#[test]
fn greek_letter_small_capital_omega_is_not_latin() {
    // U+AB65, inside Latin Extended-E.
    assert_rejected(0xAB65, 0xAB65, "Greek");
}

#[test]
fn cyrillic_letter_small_capital_el_is_not_latin() {
    assert_rejected(0x1D2B, 0x1D2B, "Cyrillic");
}

#[test]
fn modifier_letter_cyrillic_en_is_not_latin() {
    assert_rejected(0x1D78, 0x1D78, "Cyrillic");
}

#[test]
fn a_common_modifier_letter_passes_only_by_name() {
    // U+A788 MODIFIER LETTER LOW CIRCUMFLEX ACCENT is `Lm` in Latin Extended-D, and its
    // script is `Common`. A `Common` target is admitted by COMMON_SCRIPT_TARGETS, and that
    // list does not name it.
    assert_rejected(0xA788, 0xA788, "Common");
    assert!(!COMMON_SCRIPT_TARGETS.contains(&ch(0xA788)));
}

#[test]
fn the_latin_letters_beside_the_removed_ones_are_still_latin() {
    // U+A7CE is the target of the U+0295 row; U+0250 and U+1D00 open the IPA and Phonetic
    // Extensions blocks. The rest are the neighbours of each removed code point.
    for cp in [
        0xA7CE, 0x0250, 0x1D00, 0x1D25, 0x1D2C, 0x1D5C, 0x1D62, 0x1D65, 0x1D6B, 0x1D77, 0x1D79,
        0x1DBE, 0xA787, 0xA78B, 0xAB64, 0xAB66,
    ] {
        assert!(
            is_latin_letter(ch(cp)),
            "U+{cp:04X} is a Unicode 17.0 Latin letter"
        );
    }
}

#[test]
fn every_letter_the_check_accepts_beyond_ascii_is_latin() {
    // Derived from the fixture rather than from a list of the letters to leave out, so a
    // range widened later cannot take in another script's letter unnoticed.
    let latin = latin_ranges();
    let wrong: Vec<String> = (0x80..=0x10_FFFF_u32)
        .filter_map(char::from_u32)
        .filter(|&c| is_latin_letter(c) && !in_ranges(&latin, c as u32))
        .map(|c| format!("U+{:04X}", c as u32))
        .collect();
    assert!(
        wrong.is_empty(),
        "is_latin_letter accepts {} code points that Scripts.txt 17.0 does not call \
         Latin: {}",
        wrong.len(),
        wrong.join(" ")
    );
}

#[test]
fn the_unicode_17_letters_in_latin_extended_d_are_latin() {
    // U+A7CE is the target of the U+0295 row, the one that failed the build on 1.88.
    for cp in [0xA7CE, 0xA7CF, 0xA7D2, 0xA7D4, 0xA7F1] {
        assert!(
            is_latin_letter(ch(cp)),
            "U+{cp:04X} is a Unicode 17.0 Latin letter"
        );
    }
}

#[test]
fn the_mathematical_operators_inside_latin_1_are_not_letters() {
    for cp in [0x00D7, 0x00F7] {
        assert!(!is_latin_letter(ch(cp)), "U+{cp:04X} is `Sm`, not a letter");
    }
    // U+00F7 passes only because it is named, and U+00D7 is not.
    assert!(COMMON_SCRIPT_TARGETS.contains(&ch(0x00F7)));
    assert!(!COMMON_SCRIPT_TARGETS.contains(&ch(0x00D7)));
}

#[test]
fn nothing_in_a_greek_or_cyrillic_block_is_latin() {
    let greek_and_cyrillic = [
        (0x0370, 0x03FF), // Greek and Coptic
        (0x0400, 0x052F), // Cyrillic, Cyrillic Supplement
        (0x1C80, 0x1C8F), // Cyrillic Extended-C
        (0x1F00, 0x1FFF), // Greek Extended
        (0x2DE0, 0x2DFF), // Cyrillic Extended-A
        (0xA640, 0xA69F), // Cyrillic Extended-B
    ];
    for (lo, hi) in greek_and_cyrillic {
        for c in (lo..=hi).filter_map(char::from_u32) {
            assert!(
                !is_latin_letter(c),
                "U+{:04X} is Greek or Cyrillic",
                c as u32
            );
        }
    }
    // U+03BF GREEK SMALL LETTER OMICRON and U+043E CYRILLIC SMALL LETTER O, by name.
    assert!(!is_latin_letter(ch(0x03BF)));
    assert!(!is_latin_letter(ch(0x043E)));
}

#[test]
fn the_check_accepts_the_latin_letters_is_alphabetic_finds_on_unicode_17() {
    let assigned = assigned();
    let latin = latin_ranges();
    // A toolchain older than Unicode 17.0 cannot say what Unicode 17.0 calls a letter;
    // it can only confirm that every letter it knows is still accepted.
    let toolchain_knows_17 = char::UNICODE_VERSION >= (17, 0, 0);
    let mut wrong = Vec::new();
    for cp in 0..=0x10_FFFF_u32 {
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        let pinned = is_latin_letter(c);
        if !in_ranges(&assigned, cp) {
            if pinned {
                wrong.push(format!(
                    "U+{cp:04X} is accepted and Unicode 17.0 does not assign it"
                ));
            }
            continue;
        }
        // The letters of the blocks, less those `Scripts.txt` gives to another script.
        let toolchain =
            c.is_ascii() || (in_blocks(cp) && c.is_alphabetic() && in_ranges(&latin, cp));
        if pinned != toolchain && (toolchain_knows_17 || toolchain) {
            wrong.push(format!(
                "U+{cp:04X}: the check says {pinned}, `is_alphabetic` on the Latin code \
                 points of the blocks says {toolchain}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "is_latin_letter disagrees with Unicode 17.0 (toolchain Unicode {:?}):\n  {}",
        char::UNICODE_VERSION,
        wrong.join("\n  ")
    );
}

#[test]
fn a_non_ascii_key_is_spelled_as_an_escape_whatever_its_age() {
    // U+11DD9 and U+A7CE are newer than rustc 1.88's tables, so `Debug` escaped them there
    // and wrote them raw on a Unicode 17.0 toolchain. U+0430 is old enough that every
    // toolchain wrote it raw. The rule treats all three alike.
    for (cp, literal) in [
        (0x11DD9, "'\\u{11dd9}'"),
        (0xA7CE, "'\\u{a7ce}'"),
        (0x0430, "'\\u{430}'"),
        (0x00E9, "'\\u{e9}'"),
    ] {
        assert_eq!(char_literal(ch(cp)), literal, "U+{cp:04X}");
    }
    assert_eq!(str_literal("\u{915}\u{93C}"), "\"\\u{915}\\u{93c}\"");
}

#[test]
fn a_bidi_control_is_never_written_raw() {
    // Raw in a literal, U+202E trips the deny-by-default `text_direction_codepoint_in_literal`.
    assert_eq!(char_literal('\u{202E}'), "'\\u{202e}'");
    assert_eq!(str_literal("a\u{202E}b"), "\"a\\u{202e}b\"");
}

#[test]
fn an_ascii_key_is_spelled_as_debug_writes_it() {
    // ASCII escapes are fixed in the standard library, not read from a Unicode table, so a
    // table whose keys are all ASCII generates exactly the source it did before.
    for c in (0u8..=0x7F).map(char::from) {
        assert_eq!(char_literal(c), format!("{c:?}"), "U+{:04X}", u32::from(c));
    }
    for s in [
        "",
        "abc",
        "it's",
        "a\"b",
        "back\\slash",
        "tab\tnew\nline\r",
        "\u{0}\u{7F}",
    ] {
        assert_eq!(str_literal(s), format!("{s:?}"), "{s:?}");
    }
}

#[test]
fn every_escape_names_its_character() {
    for c in ['\u{80}', '\u{A7CE}', '\u{FFFD}', '\u{10FFFF}'] {
        let literal = char_literal(c);
        let hex = literal
            .strip_prefix("'\\u{")
            .and_then(|rest| rest.strip_suffix("}'"))
            .unwrap_or_else(|| panic!("{literal} is not a \\u{{..}} escape"));
        assert_eq!(u32::from_str_radix(hex, 16), Ok(u32::from(c)), "{literal}");
    }
}
