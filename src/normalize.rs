//! Layer 1 (pure-Rust core): Unicode normalization (NFC/NFD/NFKC/NFKD). No pyo3.
//!
//! Shims in `src/py/normalize.rs`; crates.io surface is
//! `crate::api::{normalize, is_normalized}` (typed `NormalizationForm`).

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

use unicode_normalization::UnicodeNormalization;

// disarm does not cap input size — bounding untrusted input is the caller's
// responsibility (normalization is linear time/memory; see #80). The functions in this
// module are unbounded in output too: `normalize(text, form)` is a caller naming the
// expansion they want.
//
// The preset path is not. NFKC widens `U+FDFA` by 18×, which is an amplification an
// input-size check cannot foresee, so the preset runners refuse a step that leaves the text
// more than `MAX_NORMALIZE_OUTPUT_BYTES` longer than the preset's input (#768,
// `presets::check_growth`). This comment claimed there was no cap until #768; the cap sat
// on the `Nfkc` arm alone until the Lean model in `formal/lean/Presets` found the steps
// after it growing unchecked.

// `UNICODE_VERSION`: the UCD release `unicode-normalization` implements. Emitted by
// build.rs from the crate's own const, so it cannot drift from the tables it names — the
// same discipline `CONFUSABLES_VERSION` uses. The doc comment lives on the generated item
// (a doc comment cannot attach to an `include!`). Re-exported as
// `crate::api::UNICODE_VERSION` (#642, #645).
include!(concat!(env!("OUT_DIR"), "/unicode_version.rs"));

/// Validate normalization form string. Returns an error for invalid forms.
#[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
#[inline]
pub(crate) fn validate_form(form: &str) -> Result<(), crate::ErrorRepr> {
    Form::parse(form).map(|_| ())
}

/// Unicode normalization (NFC, NFD, NFKC, NFKD). Validates `form`.
#[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
pub(crate) fn normalize(text: &str, form: &str) -> Result<String, crate::ErrorRepr> {
    let mut out = String::new();
    normalize_into(text, form, &mut out)?;
    Ok(out)
}

/// In-place form of [`normalize`] writing into `out` (cleared first), so the
/// pipeline can reuse one buffer across steps (#236 item 7).
pub(crate) fn normalize_into(
    text: &str,
    form: &str,
    out: &mut String,
) -> Result<(), crate::ErrorRepr> {
    // `form` is parsed before the ASCII fast path below, so a typo'd form fails on
    // ASCII input too (#185: the Python wrapper's fast path once sat before its own
    // validation).
    normalize_form_into(text, Form::parse(form)?, out);
    Ok(())
}

/// [`normalize_into`] for a form already parsed: it cannot fail.
pub(crate) fn normalize_form_into(text: &str, form: Form, out: &mut String) {
    out.clear();
    // ASCII is invariant under all four normalization forms (no decomposition,
    // no composition), so skip the normalizer for pure-ASCII input.
    if text.is_ascii() {
        out.push_str(text);
        return;
    }
    normalize_segmented(text, form, out);
}

/// A normalization form, parsed once from its token.
#[derive(Clone, Copy)]
pub(crate) enum Form {
    Nfc,
    Nfd,
    Nfkc,
    Nfkd,
}

impl Form {
    /// Parse `"NFC"` / `"NFD"` / `"NFKC"` / `"NFKD"`.
    ///
    /// # Errors
    ///
    /// [`crate::ErrorRepr::InvalidNormForm`] for any other token.
    #[inline]
    pub(crate) fn parse(form: &str) -> Result<Self, crate::ErrorRepr> {
        match form {
            "NFC" => Ok(Self::Nfc),
            "NFD" => Ok(Self::Nfd),
            "NFKC" => Ok(Self::Nfkc),
            "NFKD" => Ok(Self::Nfkd),
            _ => Err(crate::ErrorRepr::InvalidNormForm {
                got: form.to_owned(),
            }),
        }
    }
}

// `NFC_BOUNDARY`, `NFD_BOUNDARY`, `NFKC_BOUNDARY`, `NFKD_BOUNDARY`: one bit per BMP code
// point, set where `is_boundary_lookup` is true (codegen/norm_boundary.rs).
include!(concat!(env!("OUT_DIR"), "/norm_boundary.rs"));

/// Whether a normalization boundary sits before `c` (see [`is_boundary_lookup`]).
///
/// A bit test for the BMP, generated at build time from the same rule; the two table
/// lookups the rule costs made the check dearer than normalizing on scripts where almost
/// every character is non-ASCII and unchanged (`search_key` on Cyrillic, +10%).
#[inline]
fn is_boundary(c: char, form: Form) -> bool {
    let cp = u32::from(c);
    if cp > 0xFFFF {
        return is_boundary_lookup(c, form);
    }
    let table = match form {
        Form::Nfc => &NFC_BOUNDARY,
        Form::Nfd => &NFD_BOUNDARY,
        Form::Nfkc => &NFKC_BOUNDARY,
        Form::Nfkd => &NFKD_BOUNDARY,
    };
    // `cp <= 0xFFFF` here, so the word index is below the table's 1024.
    table
        .get((cp >> 6) as usize)
        .is_some_and(|word| word >> (cp & 63) & 1 == 1)
}

/// Whether a normalization boundary sits before `c`: a starter that passes `form`'s quick
/// check.
///
/// Quick check Yes means `c` is already in `form` and, for the composing forms, never
/// composes with what precedes it (a character that can is `Maybe`). Combining class 0
/// means canonical reordering cannot move a mark across it. So the text before `c`
/// normalizes the same whether or not anything follows it, and `c` itself is left as it
/// is: normalizing the pieces between boundaries and concatenating them is normalizing
/// the whole. `tests/normalize_segmented.rs` holds the two equal.
fn is_boundary_lookup(c: char, form: Form) -> bool {
    use unicode_normalization::{
        char::canonical_combining_class, is_nfc_quick, is_nfd_quick, is_nfkc_quick, is_nfkd_quick,
        IsNormalized,
    };
    if canonical_combining_class(c) != 0 {
        return false;
    }
    let one = std::iter::once(c);
    let quick = match form {
        Form::Nfc => is_nfc_quick(one),
        Form::Nfd => is_nfd_quick(one),
        Form::Nfkc => is_nfkc_quick(one),
        Form::Nfkd => is_nfkd_quick(one),
    };
    quick == IsNormalized::Yes
}

/// Whether `c` is its own NFD and not a combining mark: a character that ends the base
/// before it, which NFD leaves in place and never reorders a mark across.
///
/// The mark walks in `crate::zalgo` step over these without decomposing anything, since
/// the NFD of a text split before each of them is the NFD of the pieces.
#[inline]
pub(crate) fn is_nfd_plain(c: char) -> bool {
    let cp = u32::from(c);
    if cp > 0xFFFF {
        return is_nfd_plain_lookup(c);
    }
    NFD_PLAIN
        .get((cp >> 6) as usize)
        .is_some_and(|word| word >> (cp & 63) & 1 == 1)
}

/// The character that starts at byte `i` of `text`: `None` past the end, or where `i` is
/// not a character boundary.
#[inline]
fn char_at(text: &str, i: usize) -> Option<char> {
    text.get(i..)?.chars().next()
}

fn is_nfd_plain_lookup(c: char) -> bool {
    is_boundary_lookup(c, Form::Nfd) && !unicode_normalization::char::is_combining_mark(c)
}

/// A maximal run of characters that are not [plain](is_nfd_plain): `start..end` in the
/// text, and `base`, the plain character just before it (`None` at the start of the text).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MarkRun {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) base: Option<char>,
}

/// The [`MarkRun`]s of `text`, in order.
///
/// What the per-base NFD walks (`crate::zalgo`, `strip_accents`) have to look at. A plain
/// character is its own NFD and NFD never reorders across it, so the NFD of the text is
/// the plain characters as they are with the NFD of each run between them; and it is not a
/// mark, so it ends the base before it: a walk entering a run holds exactly the state a
/// fresh one has after reading `base`. So a walk over the runs alone, each started from
/// `base`, sees at every run what the walk over the whole text's NFD saw there, and the
/// text between runs, nearly all of ordinary text, is never decomposed. ASCII is plain
/// and is never decoded.
pub(crate) fn mark_runs(text: &str) -> MarkRuns<'_> {
    MarkRuns {
        text,
        i: 0,
        base: None,
    }
}

pub(crate) struct MarkRuns<'a> {
    text: &'a str,
    i: usize,
    base: Option<char>,
}

impl Iterator for MarkRuns<'_> {
    type Item = MarkRun;

    fn next(&mut self) -> Option<MarkRun> {
        let text = self.text;
        let bytes = text.as_bytes();
        // Locals rather than fields in the loops, written back once per run.
        let (mut i, mut base) = (self.i, self.base);
        // Skip plain characters, remembering the last as the base.
        let start = loop {
            let Some(&b) = bytes.get(i) else {
                self.i = i;
                self.base = base;
                return None;
            };
            if b < 0x80 {
                base = Some(char::from(b));
                i += 1;
                continue;
            }
            // `i` only ever advances by a whole character, so it is a boundary.
            let Some(c) = char_at(text, i) else {
                self.i = text.len();
                self.base = base;
                return None;
            };
            if !is_nfd_plain(c) {
                break i;
            }
            base = Some(c);
            i += c.len_utf8();
        };
        // Extend the run to the next plain character.
        while let Some(&b) = bytes.get(i) {
            if b < 0x80 {
                break;
            }
            let Some(c) = char_at(text, i) else {
                break;
            };
            if is_nfd_plain(c) {
                break;
            }
            i += c.len_utf8();
        }
        self.i = i;
        self.base = base;
        Some(MarkRun {
            start,
            end: i,
            base,
        })
    }
}

/// NFC of `text` into `out` (cleared first): [`normalize_into`] for a caller that has no
/// form string to validate.
pub(crate) fn nfc_into(text: &str, out: &mut String) {
    out.clear();
    if text.is_ascii() {
        out.push_str(text);
    } else {
        normalize_segmented(text, Form::Nfc, out);
    }
}

fn append_normalized(segment: &str, form: Form, out: &mut String) {
    match form {
        Form::Nfc => out.extend(segment.nfc()),
        Form::Nfd => out.extend(segment.nfd()),
        Form::Nfkc => out.extend(segment.nfkc()),
        Form::Nfkd => out.extend(segment.nfkd()),
    }
}

/// Normalize `text` into `out`, running the normalizer only over the segments that need
/// it and copying everything else.
///
/// The full-string iterator decomposed and recomposed every character, although in
/// ordinary text almost every one is a boundary that normalization leaves alone: mixed
/// web text changes at a quote, an ellipsis or a trademark sign. A segment runs from one
/// boundary to the next; a segment holding only its boundary is copied, any other is
/// normalized on its own. ASCII bytes are boundaries in every form and are never decoded.
fn normalize_segmented(text: &str, form: Form, out: &mut String) {
    let bytes = text.as_bytes();
    out.reserve(text.len());
    let mut copied = 0; // text[..copied] is in `out`
    let mut segment = 0; // start of the segment being read: a boundary, or 0
    let mut dirty = false; // text[segment..i] needs the normalizer
                           // `i`, `segment` and `copied` only ever sit on character boundaries, with
                           // `copied <= segment <= i`, so every `get` below finds its slice.
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let (boundary, len) = if b < 0x80 {
            (true, 1)
        } else {
            let Some(c) = char_at(text, i) else {
                break;
            };
            (is_boundary(c, form), c.len_utf8())
        };
        if boundary {
            if dirty {
                out.push_str(text.get(copied..segment).unwrap_or_default());
                append_normalized(text.get(segment..i).unwrap_or_default(), form, out);
                copied = i;
                dirty = false;
            }
            segment = i;
        } else {
            dirty = true;
        }
        i += len;
    }
    if dirty {
        out.push_str(text.get(copied..segment).unwrap_or_default());
        append_normalized(text.get(segment..).unwrap_or_default(), form, out);
    } else {
        out.push_str(text.get(copied..).unwrap_or_default());
    }
}

/// Check if text is already in the specified normalization form.
///
/// Uses the `unicode-normalization` quick-check first.  If the quick-check
/// returns `false` we fall back to a full normalize-and-compare, because the
/// crate's quick-check tables can be stricter than the normalizer itself for
/// certain unassigned codepoints (e.g. U+1CCD6 in Unicode 15/16 gaps).
#[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
pub(crate) fn is_normalized(text: &str, form: &str) -> Result<bool, crate::ErrorRepr> {
    Ok(is_normalized_form(text, Form::parse(form)?))
}

/// [`is_normalized`] for a form already parsed: it cannot fail.
pub(crate) fn is_normalized_form(text: &str, form: Form) -> bool {
    let quick = match form {
        Form::Nfc => unicode_normalization::is_nfc(text),
        Form::Nfd => unicode_normalization::is_nfd(text),
        Form::Nfkc => unicode_normalization::is_nfkc(text),
        Form::Nfkd => unicode_normalization::is_nfkd(text),
    };
    if quick {
        return true;
    }
    // Quick-check said no — verify with a full normalization pass. Compare the
    // normalizer's char stream against the input's element-wise (`Iterator::eq`)
    // rather than collecting a whole `String`: this allocates nothing and exits
    // on the first differing char (O6). Char-sequence equality is equivalent to
    // the former byte equality for valid UTF-8.
    match form {
        Form::Nfc => text.nfc().eq(text.chars()),
        Form::Nfd => text.nfd().eq(text.chars()),
        Form::Nfkc => text.nfkc().eq(text.chars()),
        Form::Nfkd => text.nfkd().eq(text.chars()),
    }
}

/// Apply the Unicode Stream-Safe Text Format (UAX #15).
///
/// Inserts `U+034F COMBINING GRAPHEME JOINER` to break any run of more than 30
/// non-starters, which is the bound the standard defines so an implementation can process
/// text in fixed-size buffers without a normalization boundary falling inside one.
///
/// This is an **interop** bound, and it is worth being plain about what it is not:
///
/// - Not canonically equivalent. It inserts a character, so `stream_safe(s) != s` and
///   `NFC(stream_safe(s)) != NFC(s)`. Never use it on a comparison key.
/// - Not a zalgo control. [`crate::zalgo`] answers that question, with a different bound
///   and a different purpose; 30 non-starters is far above anything a reader would call
///   stacking abuse.
/// - Not a size bound on the presets. `MAX_NORMALIZE_OUTPUT_BYTES` (#768) bounds how far
///   a preset may grow its input, and it already applies.
pub(crate) fn stream_safe(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    text.chars().stream_safe().collect()
}

/// True if `text` is **both** in normalization form `form` **and** Stream-Safe.
///
/// The upstream predicate is a conjunction — its own doc says "is Stream-Safe NFC" — and
/// the name here says so rather than leaving a reader to discover it. A string can be
/// stream-safe and not normalized; this returns `false` for it.
///
/// `NFKC`/`NFKD` are answered by their canonical counterparts, since compatibility folding
/// does not change how long a non-starter run is.
#[cfg_attr(not(feature = "extension-module"), allow(dead_code))]
pub(crate) fn is_normalized_stream_safe(text: &str, form: &str) -> Result<bool, crate::ErrorRepr> {
    Ok(is_stream_safe_form(text, Form::parse(form)?))
}

/// [`is_normalized_stream_safe`] for a form already parsed: it cannot fail.
pub(crate) fn is_stream_safe_form(text: &str, form: Form) -> bool {
    match form {
        Form::Nfc | Form::Nfkc => unicode_normalization::is_nfc_stream_safe(text),
        Form::Nfd | Form::Nfkd => unicode_normalization::is_nfd_stream_safe(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The build-time bitmaps say what the rule says, for every BMP scalar and form. This
    /// is also what catches a build-dependency copy of `unicode-normalization` that
    /// disagrees with the runtime one.
    #[test]
    fn boundary_bitmaps_match_the_lookup() {
        for form in [Form::Nfc, Form::Nfd, Form::Nfkc, Form::Nfkd] {
            for c in (0u32..0x1_0000).filter_map(char::from_u32) {
                assert_eq!(
                    is_boundary(c, form),
                    is_boundary_lookup(c, form),
                    "U+{:04X}",
                    u32::from(c)
                );
            }
        }
    }

    #[test]
    fn plain_bitmap_matches_the_lookup() {
        for c in (0u32..0x1_0000).filter_map(char::from_u32) {
            assert_eq!(
                is_nfd_plain(c),
                is_nfd_plain_lookup(c),
                "U+{:04X}",
                u32::from(c)
            );
        }
    }

    #[test]
    fn test_nfc_roundtrip() {
        let text = "caf\u{0065}\u{0301}"; // e + combining accent
        let normalized = normalize(text, "NFC").unwrap();
        assert_eq!(normalized, "caf\u{00e9}"); // single é
    }

    #[test]
    fn test_normalize_accepts_input_without_size_cap() {
        // There is no input/output size cap (#80); normal and large inputs alike
        // normalize without error.
        assert!(normalize("Héllo wörld", "NFKD").is_ok());
        let large = "é".repeat(2 * 1024 * 1024); // ~4 MiB, formerly cap-relevant
        assert!(normalize(&large, "NFKD").is_ok());
    }

    mod proptest_properties {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(1000))]

            /// Normalizing twice in any form gives the same result as once.
            #[test]
            fn normalize_idempotent(
                s in "\\PC*",
                form in prop_oneof!["NFC", "NFD", "NFKC", "NFKD"],
            ) {
                // Skip inputs that could expand beyond the output cap.
                let once = normalize(&s, &form);
                if let Ok(once) = once {
                    let twice = normalize(&once, &form).unwrap();
                    prop_assert_eq!(&once, &twice);
                }
            }

            /// After normalizing, is_normalized must confirm the result.
            #[test]
            fn normalize_then_is_normalized(
                s in "\\PC*",
                form in prop_oneof!["NFC", "NFD", "NFKC", "NFKD"],
            ) {
                if let Ok(normalized) = normalize(&s, &form) {
                    prop_assert!(is_normalized(&normalized, &form).unwrap());
                }
            }

            /// NFKC output is always also valid NFC.
            #[test]
            fn nfkc_implies_nfc(s in "\\PC*") {
                if let Ok(nfkc) = normalize(&s, "NFKC") {
                    prop_assert!(is_normalized(&nfkc, "NFC").unwrap());
                }
            }

            /// NFKD output is always also valid NFD.
            #[test]
            fn nfkd_implies_nfd(s in "\\PC*") {
                if let Ok(nfkd) = normalize(&s, "NFKD") {
                    prop_assert!(is_normalized(&nfkd, "NFD").unwrap());
                }
            }
        }
    }
}
