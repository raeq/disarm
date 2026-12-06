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
//! check names, which is how strict it was on rustc 1.92, and keep the rejections it exists
//! for.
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

fn is_assigned(ranges: &[(u32, u32)], cp: u32) -> bool {
    let i = ranges.partition_point(|&(_, end)| end < cp);
    ranges.get(i).is_some_and(|&(start, _)| start <= cp)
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
fn the_check_is_as_strict_as_is_alphabetic_on_unicode_17() {
    let assigned = assigned();
    // A toolchain older than Unicode 17.0 cannot say what Unicode 17.0 calls a letter;
    // it can only confirm that every letter it knows is still accepted.
    let toolchain_knows_17 = char::UNICODE_VERSION >= (17, 0, 0);
    let mut wrong = Vec::new();
    for cp in 0..=0x10_FFFF_u32 {
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        let pinned = is_latin_letter(c);
        if !is_assigned(&assigned, cp) {
            if pinned {
                wrong.push(format!(
                    "U+{cp:04X} is accepted and Unicode 17.0 does not assign it"
                ));
            }
            continue;
        }
        let toolchain = c.is_ascii() || (in_blocks(cp) && c.is_alphabetic());
        if pinned != toolchain && (toolchain_knows_17 || toolchain) {
            wrong.push(format!(
                "U+{cp:04X}: the check says {pinned}, `is_alphabetic` in the blocks says \
                 {toolchain}"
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
