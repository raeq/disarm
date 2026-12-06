//! Integration tests for emoji processing (demojize_rust).

use disarm::emoji::demojize_rust;

// --- Basic demojize ---

#[test]
fn demojize_single_emoji() {
    let result = demojize_rust("😀", false);
    assert_eq!(result, "grinning face");
}

#[test]
fn demojize_emoji_in_text() {
    let result = demojize_rust("Hello 😀 world", false);
    assert_eq!(result, "Hello grinning face world");
}

#[test]
fn demojize_multiple_emoji() {
    let result = demojize_rust("😀😂", false);
    assert!(
        result.contains("grinning face"),
        "should contain first emoji name: {result:?}"
    );
    assert!(
        result.contains("face with tears of joy"),
        "should contain second emoji name: {result:?}"
    );
}

#[test]
fn demojize_no_emoji() {
    let result = demojize_rust("Hello world", false);
    assert_eq!(result, "Hello world");
}

#[test]
fn demojize_empty() {
    assert_eq!(demojize_rust("", false), "");
}

// --- PERF-1: ASCII fast-path ---

#[test]
fn demojize_ascii_fast_path() {
    // Pure ASCII should return an identical copy without scanning
    let input = "The quick brown fox jumps over the lazy dog 12345!@#";
    let result = demojize_rust(input, false);
    assert_eq!(result, input);
}

#[test]
fn demojize_ascii_with_special_chars() {
    // ASCII punctuation, digits, control-like chars — all fast-path
    let input = "hello\tworld\n123 <>&\"'";
    let result = demojize_rust(input, false);
    assert_eq!(result, input);
}

// --- strip_modifiers ---

#[test]
fn demojize_strip_modifiers() {
    // With strip_modifiers=true, skin tone suffixes like ": light skin tone"
    // should be stripped from the CLDR name
    let with_mods = demojize_rust("👋", true);
    let without_mods = demojize_rust("👋", false);
    // Both should produce a name; with strip_modifiers they should be equal
    // for a base emoji (no modifier), but the function should not panic
    assert!(!with_mods.is_empty());
    assert!(!without_mods.is_empty());
}

/// `strip_modifiers` drops the skin tones and the hair components from a name and keeps
/// every other part of its qualifier: a flag's country, a keycap's key, a family's members.
#[test]
#[cfg(feature = "emoji")]
fn strip_modifiers_drops_only_the_modifier_parts() {
    let strip = disarm::api::Demojize::new().strip_modifiers(true);
    for (input, expected) in [
        // The issue's acceptance rows.
        ("\u{1F1FA}\u{1F1F8}", "flag: United States"),
        ("1\u{FE0F}\u{20E3}", "keycap: 1"),
        ("\u{1F44D}\u{1F3FD}", "thumbs up"),
        ("\u{1F9D4}\u{200D}\u{2642}\u{FE0F}", "man: beard"),
        // A family, and a kiss and a couple with two skin tones.
        (
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
            "family: man, woman, girl",
        ),
        (
            "\u{1F468}\u{1F3FB}\u{200D}\u{2764}\u{FE0F}\u{200D}\u{1F48B}\u{200D}\u{1F468}\u{1F3FC}",
            "kiss: man, man",
        ),
        (
            "\u{1F468}\u{1F3FB}\u{200D}\u{2764}\u{FE0F}\u{200D}\u{1F468}\u{1F3FC}",
            "couple with heart: man, man",
        ),
        // A skin tone before a part that stays.
        (
            "\u{1F3C3}\u{1F3FB}\u{200D}\u{27A1}\u{FE0F}",
            "person running: facing right",
        ),
        // A hair component goes with the skin tone; blond hair and beard name base emoji.
        ("\u{1F468}\u{1F3FB}\u{200D}\u{1F9B0}", "man"),
        ("\u{1F471}\u{1F3FD}", "person: blond hair"),
        ("\u{1F9D4}\u{1F3FB}\u{200D}\u{2642}\u{FE0F}", "man: beard"),
    ] {
        assert_eq!(strip.run(input), expected, "{input:?}");
    }
    // The names in full, so the rows above are not passing on a different name.
    let keep = disarm::api::Demojize::new();
    assert_eq!(
        keep.run("\u{1F44D}\u{1F3FD}"),
        "thumbs up: medium skin tone"
    );
    assert_eq!(
        keep.run("\u{1F3C3}\u{1F3FB}\u{200D}\u{27A1}\u{FE0F}"),
        "person running: light skin tone, facing right"
    );
}

// --- Non-ASCII non-emoji text ---

#[test]
fn demojize_non_ascii_non_emoji() {
    // Accented Latin, CJK, Cyrillic — none are emoji, should pass through
    let input = "café 中文 Москва";
    let result = demojize_rust(input, false);
    assert_eq!(
        result, input,
        "non-emoji text should pass through unchanged"
    );
}

// --- Mixed emoji and non-ASCII ---

#[test]
fn demojize_mixed_emoji_and_unicode() {
    let result = demojize_rust("café 😀 résumé", false);
    assert!(
        result.contains("café"),
        "non-emoji text preserved: {result:?}"
    );
    assert!(
        result.contains("grinning face"),
        "emoji expanded: {result:?}"
    );
    assert!(
        result.contains("résumé"),
        "non-emoji text preserved: {result:?}"
    );
}
