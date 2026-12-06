//! Layer 2 (part of [`crate::api`]) — text measurement (width, graphemes),
//! whitespace / zalgo / case / normalization cleanup, output encoders, and emoji.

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

#[cfg(feature = "emoji")]
use crate::api::OnUnknown;
use crate::Error;

// ── Terminal width (UAX #11 / UAX #29) ───────────────────────────────────────

/// How a width counts an East Asian Ambiguous character (UAX #11), for [`TerminalWidth`]
/// and [`GraphemeWidth`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum AmbiguousWidth {
    /// One cell, as a terminal outside a CJK locale draws it. The default.
    #[default]
    Narrow,
    /// Two cells, as a legacy CJK terminal draws it.
    Wide,
}

impl AmbiguousWidth {
    /// The canonical token: `"narrow"` / `"wide"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            AmbiguousWidth::Narrow => "narrow",
            AmbiguousWidth::Wide => "wide",
        }
    }

    fn is_wide(self) -> bool {
        matches!(self, AmbiguousWidth::Wide)
    }
}

impl std::fmt::Display for AmbiguousWidth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for AmbiguousWidth {
    type Err = Error;

    /// Parse `"narrow"` / `"wide"`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "narrow" => Ok(Self::Narrow),
            "wide" => Ok(Self::Wide),
            _ => Err(Error::from(crate::ErrorRepr::InvalidAmbiguousWidth {
                got: s.to_owned(),
            })),
        }
    }
}

/// Total terminal column width of `text`, summed over UAX #29 grapheme clusters.
/// Measures cells, not pixels; does not expand tabs or model wrapping.
///
/// `ambiguous_wide` selects the East-Asian Ambiguous policy (UAX #11): when
/// `true`, ambiguous-width characters count as 2 cells, otherwise 1.
///
/// With `ambiguous_wide` off, a character and its NFC and NFD spellings measure the same.
/// With it on they can differ: a legacy CJK terminal draws `U+00E0` in two columns
/// and `a` + `U+0300` in one, and so does this.
#[deprecated(
    since = "0.22.0",
    note = "use `TerminalWidth::new().ambiguous_width(..).run(text)`; this signature is \
            removed in 1.0"
)]
#[must_use]
pub fn terminal_width(text: &str, ambiguous_wide: bool) -> usize {
    crate::width::terminal_width_opts(text, ambiguous_wide)
}

/// Builder for the terminal column width of a text: the sum over its UAX #29 grapheme
/// clusters. Measures cells, not pixels; does not expand tabs or model wrapping.
///
/// With [`AmbiguousWidth::Narrow`], the default, a character and its NFC and NFD spellings
/// measure the same. With [`AmbiguousWidth::Wide`] they can differ: a legacy CJK terminal
/// draws `U+00E0` in two columns and `a` + `U+0300` in one, and so does this.
///
/// ```
/// use disarm::api::{AmbiguousWidth, TerminalWidth};
/// assert_eq!(TerminalWidth::new().run("\u{4E16}\u{754C}"), 4);
/// // U+00A1 INVERTED EXCLAMATION MARK is East Asian Ambiguous.
/// assert_eq!(TerminalWidth::new().run("\u{A1}"), 1);
/// assert_eq!(TerminalWidth::new().ambiguous_width(AmbiguousWidth::Wide).run("\u{A1}"), 2);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TerminalWidth {
    ambiguous_width: AmbiguousWidth,
}

impl TerminalWidth {
    /// A new builder: ambiguous characters are [`AmbiguousWidth::Narrow`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How an East Asian Ambiguous character counts.
    #[must_use]
    pub fn ambiguous_width(mut self, ambiguous_width: AmbiguousWidth) -> Self {
        self.ambiguous_width = ambiguous_width;
        self
    }

    /// The column width of `text`.
    #[must_use]
    pub fn run(&self, text: &str) -> usize {
        crate::width::terminal_width_opts(text, self.ambiguous_width.is_wide())
    }
}

/// Column width of a single grapheme cluster (see [`terminal_width`]).
///
/// `ambiguous_wide` selects the East-Asian Ambiguous policy (UAX #11): when
/// `true`, ambiguous-width characters count as 2 cells, otherwise 1.
///
/// A cluster whose base takes no cell is measured composed: `U+0CBF` + `U+0CD5`, the
/// NFD spelling of `U+0CC0`, is one column, as `U+0CC0` is.
#[deprecated(
    since = "0.22.0",
    note = "use `GraphemeWidth::new().ambiguous_width(..).run(cluster)`; this signature is \
            removed in 1.0"
)]
#[must_use]
pub fn grapheme_width(cluster: &str, ambiguous_wide: bool) -> usize {
    crate::width::grapheme_width_opts(cluster, ambiguous_wide)
}

/// Builder for the column width of a single grapheme cluster (see [`TerminalWidth`]).
///
/// A cluster whose base takes no cell is measured composed: `U+0CBF` + `U+0CD5`, the
/// NFD spelling of `U+0CC0`, is one column, as `U+0CC0` is.
///
/// ```
/// use disarm::api::{AmbiguousWidth, GraphemeWidth};
/// assert_eq!(GraphemeWidth::new().run("a"), 1);
/// assert_eq!(GraphemeWidth::new().run("\u{4E16}"), 2);
/// assert_eq!(GraphemeWidth::new().ambiguous_width(AmbiguousWidth::Wide).run("\u{A1}"), 2);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GraphemeWidth {
    ambiguous_width: AmbiguousWidth,
}

impl GraphemeWidth {
    /// A new builder: ambiguous characters are [`AmbiguousWidth::Narrow`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How an East Asian Ambiguous character counts.
    #[must_use]
    pub fn ambiguous_width(mut self, ambiguous_width: AmbiguousWidth) -> Self {
        self.ambiguous_width = ambiguous_width;
        self
    }

    /// The column width of the grapheme cluster `cluster`.
    #[must_use]
    pub fn run(&self, cluster: &str) -> usize {
        crate::width::grapheme_width_opts(cluster, self.ambiguous_width.is_wide())
    }
}

// ── Whitespace ───────────────────────────────────────────────────────────────

/// Fold interior Unicode whitespace runs to a single ASCII space and **strip
/// leading and trailing whitespace**: `"  café   world  "` → `"café world"`.
///
/// Folds **whitespace only** — the line controls (TAB/LF/VT/FF/CR), the
/// information separators (`U+001C`–`U+001F`), NEL, the `Zs`/`Zl`/`Zp` spaces,
/// and the blank-rendering set (Braille blank, the Hangul fillers) each fold to a
/// single space; the result is then trimmed at both ends. It does **not** delete
/// control or zero-width characters — pair it with [`strip_control_chars`] /
/// [`strip_zero_width_chars`] for that. Folding (not deleting) the line controls
/// means `a\rb` → `a b`, never `ab`.
#[must_use]
pub fn collapse_whitespace(text: &str) -> String {
    crate::whitespace::collapse_whitespace(text)
}

/// Remove C0/C1 control characters that are **not** whitespace: NUL, DEL,
/// the C1 block, etc. are stripped, while the line controls (TAB, LF, VT, FF, CR,
/// `U+001C`–`U+001F`, NEL) are preserved for [`collapse_whitespace`] to fold. A
/// composable primitive of [`collapse_whitespace`].
#[must_use]
pub fn strip_control_chars(text: &str) -> String {
    crate::whitespace::strip_control_chars(text)
}

/// Remove zero-width / invisible characters (ZWSP, ZWJ/ZWNJ, BOM, word joiner,
/// the invisible math operators). A composable primitive of [`collapse_whitespace`].
#[must_use]
pub fn strip_zero_width_chars(text: &str) -> String {
    crate::whitespace::strip_zero_width_chars(text)
}

// ── Typographic punctuation (#703) ────────────────────────────────────────────

/// Fold typographic punctuation to its ASCII spelling: the dash family and the minus
/// sign to `-`, the curly, low-9 and reversed-9 quotes and the primes (`U+2032` to
/// `U+2037`, a triple prime to `'''`) to `'` / `"`, the ellipsis to `...`, and every space
/// separator (`Zs`) to a space.
///
/// Nothing else in disarm does this as a stated purpose. [`canonicalize`](crate::api::canonicalize) folds five
/// dashes and skips `U+2014 EM DASH` and `U+2015 HORIZONTAL BAR`; [`transliterate`](crate::api::transliterate) folds
/// those two and rejects the other four — so a key built from `canonicalize` treats `a—b`
/// and `a-b` as distinct while treating `a–b` and `a-b` as the same, and both are the same
/// autocorrect. A separate primitive rather than a change to either: `canonicalize` is a
/// security fold and entitled to map `“` to `''`, a confusable skeleton for a double quote
/// and a poor replacement for one.
///
/// **Not covered, on purpose:** `U+3002 IDEOGRAPHIC FULL STOP` and `U+060C ARABIC COMMA`
/// are those scripts' own full stop and comma; the middle dot `U+00B7` is a letter in
/// Catalan `l·l`; the bullet stays. Spaces fold rather than delete, so words do not glue.
///
/// Borrows when there is nothing to fold. Idempotent. Form-preserving, like the targeted
/// strips: it folds one character class and composes nothing, so a decomposed letter
/// leaves as it arrived; compose it with a preset for boundary normalization.
///
/// ```
/// use disarm::api::fold_punctuation;
/// assert_eq!(fold_punctuation("He said \u{201C}ok\u{201D} \u{2014} then\u{2026}"), "He said \"ok\" - then...");
/// assert_eq!(fold_punctuation("l\u{00B7}l"), "l\u{00B7}l"); // Catalan: a letter, not punctuation
/// ```
#[must_use]
pub fn fold_punctuation(text: &str) -> Cow<'_, str> {
    crate::punctuation::fold_punctuation(text)
}

// ── Invisible / non-interchange code points (#413) ───────────────────────────

/// Remove the Unicode **Tags** block (`U+E0000`–`U+E007F`) — the "ASCII
/// smuggling" covert channel — **preserving** well-formed emoji subdivision flag
/// sequences (`U+1F3F4` + tag letters + `U+E007F`, e.g. the Scotland flag).
#[must_use]
pub fn strip_tags(text: &str) -> String {
    crate::invisibles::strip_tags(text)
}

/// Remove every Unicode **variation selector** (VS1–VS16, `U+FE00`–`U+FE0F`, and
/// the Variation Selectors Supplement VS17–VS256, `U+E0100`–`U+E01EF`) — the
/// arbitrary-byte smuggling channel.
#[must_use]
pub fn strip_variation_selectors(text: &str) -> String {
    crate::invisibles::strip_variation_selectors(text)
}

/// Remove every Unicode **noncharacter** (`U+FDD0`–`U+FDEF` and the last two
/// code points of every plane) — permanently reserved, invalid for interchange.
#[must_use]
pub fn strip_noncharacters(text: &str) -> String {
    crate::invisibles::strip_noncharacters(text)
}

/// Remove every **Private Use Area** code point (BMP `U+E000`–`U+F8FF`, plane 15,
/// plane 16) — renders as arbitrary, font-defined glyphs.
#[must_use]
pub fn strip_pua(text: &str) -> String {
    crate::invisibles::strip_pua(text)
}

// ── Zalgo (combining-mark abuse) ─────────────────────────────────────────────

/// The default `threshold` of [`is_zalgo`]: a base carrying more than this many marks
/// of one combining class is zalgo. Vietnamese `ệ` carries two in NFD.
///
/// Every binding that gives `is_zalgo` a default takes it from here, so they cannot
/// drift from the core.
pub const DEFAULT_ZALGO_THRESHOLD: usize = crate::zalgo::DEFAULT_THRESHOLD;

/// The default `max_marks` of [`strip_zalgo`], equal to [`DEFAULT_ZALGO_THRESHOLD`] on
/// purpose: with a lower cap the transform removed marks from text the predicate had
/// just declined to flag, such as pointed and cantillated Hebrew.
///
/// Every binding that gives `strip_zalgo` a default takes it from here.
pub const DEFAULT_ZALGO_MAX_MARKS: usize = crate::zalgo::DEFAULT_MAX_MARKS;

/// True if any base character carries more than `threshold` marks of one canonical
/// combining class in NFD (zalgo-style abuse). The default the bindings use is
/// [`DEFAULT_ZALGO_THRESHOLD`] (3).
///
/// The count is per class, since zalgo is many marks at *one* position: a base may
/// carry `threshold` marks of each class. It runs over everything up to the next non-mark.
/// Class-0 marks, which a renderer positions rather than stacks, are not counted unless
/// `threshold` is 0, and do not split the count of the marks around them. The first
/// negation overlay (`U+0338`, `U+20D2`) on a symbol is not counted either, matching
/// [`strip_zalgo`](crate::api::strip_zalgo), so that function's output is never
/// zalgo at the same threshold.
///
/// ```
/// use disarm::api::is_zalgo;
/// assert!(!is_zalgo("a\u{0301}\u{0301}\u{0301}\u{0316}\u{0316}\u{0316}", 3)); // two positions
/// assert!(is_zalgo("a\u{0301}\u{0301}\u{0301}\u{034F}\u{0301}\u{0301}\u{0301}", 3)); // one
/// ```
#[must_use]
pub fn is_zalgo(text: &str, threshold: usize) -> bool {
    crate::zalgo::is_zalgo(text, threshold)
}

/// Cap the marks of each canonical combining class at `max_marks` per base character
/// (recomposed to NFC), stripping zalgo stacking while preserving legitimate diacritics.
/// Counted as [`is_zalgo`](crate::api::is_zalgo) counts: class-0 marks are kept, and the
/// first negation overlay on a symbol is kept beyond the cap. `max_marks` of 0
/// strips every combining mark but that overlay. The default the bindings use is
/// [`DEFAULT_ZALGO_MAX_MARKS`] (3).
#[must_use]
pub fn strip_zalgo(text: &str, max_marks: usize) -> String {
    crate::zalgo::strip_zalgo(text, max_marks)
}

// ── Case folding ─────────────────────────────────────────────────────────────

/// Full Unicode case folding per CaseFolding.txt (status C + F) — stronger than
/// `str::to_lowercase` (folds ß→ss, ﬁ→fi, ς→σ, and ~1,500 other mappings). Use
/// for caseless matching, not display.
///
/// Returns `Cow::Borrowed` when `text` is already folded (zero allocation).
#[must_use]
pub fn fold_case(text: &str) -> Cow<'_, str> {
    crate::case_fold::fold_case_cow(text)
}

/// True when `text` is a stable identity key under case folding — when
/// [`fold_case`] and `str::to_lowercase` agree on it.
///
/// `false` means some *other* string folds to the same value, so a table keyed
/// on this one can collide: `groß`/`gross` (CVE-2026-23950), `ſtraße`/`straße`,
/// `ﬁle`/`file`. Every member of that class is ordinary text in some language,
/// so this reports a fact about the string and not suspicion, and it is
/// deliberately **not** folded into [`crate::api::has_anomalies`].
///
/// It compares disarm's bundled CaseFolding table against the `to_lowercase`
/// compiled into the crate, and those two carry their own Unicode versions. The
/// answer turns on whether the two *results* differ, so a code point only one of
/// them has a mapping for reads `false` — the right answer for the same reason,
/// since two functions that disagree build two keys that disagree. A code point
/// neither has a mapping for is left alone by both and reads `true`.
///
/// A `true` answer is not a promise the value is unique; two distinct stable
/// strings can still be equal after some *other* normalization step.
///
/// **Two builds of the same disarm version can disagree here, and today they do.**
/// The `to_lowercase` side is whatever UCD the compiling toolchain shipped
/// (`char::UNICODE_VERSION`), which the crate does not control, while the fold table
/// is pinned at Unicode 16.0. A toolchain on a *newer* Unicode than the table
/// lowercases letters the table does not fold. On a Unicode 17 toolchain the 28 cased
/// letters Unicode 17 added — `U+A7CE`, `U+A7D2`, `U+A7D4` and `U+16EA0..=U+16EB8` —
/// read `false`; a rustc 1.88 build, on Unicode 16, knows none of them and reads
/// `true` (C2 in `formal/lean/Text`).
///
/// An *older* toolchain than the table is not reachable. The smallest this crate can
/// be built on is 1.88 — the crate's own code needs it, and so do the ICU4X crates
/// `idna` pulls in with the default `hostname` feature — and every rustc from 1.88
/// carries Unicode 16 or newer. Measured over Garay
/// (`U+10D50..=U+10D65`), the bicameral block added in Unicode 16: 0 of 22 read
/// unstable on 1.88.
///
/// ```
/// use disarm::api;
/// assert!(api::is_case_fold_stable("gross.txt"));
/// assert!(!api::is_case_fold_stable("groß.txt"));
/// ```
#[must_use]
pub fn is_case_fold_stable(text: &str) -> bool {
    crate::case_fold::is_case_fold_stable_impl(text)
}

// ── Grapheme clusters (UAX #29) ──────────────────────────────────────────────

/// Number of user-perceived characters (extended grapheme clusters): `"👩‍👩‍👧‍👦"` → 1.
#[must_use]
pub fn grapheme_len(text: &str) -> usize {
    crate::grapheme::grapheme_len(text)
}

/// Split `text` into its extended grapheme clusters, one user-perceived
/// character per element. Allocates a `String` per cluster; prefer
/// [`graphemes`] when borrowed slices suffice.
#[must_use]
pub fn grapheme_split(text: &str) -> Vec<String> {
    crate::grapheme::grapheme_split(text)
}

/// Iterate the extended grapheme clusters of `text` as borrowed `&str` slices —
/// no `Vec`, no per-cluster `String`. Callers that only need a count or the
/// first few never pay for the rest; `.collect()` when you want owned data.
///
/// ```
/// use disarm::api;
/// assert_eq!(api::graphemes("a❤️b").count(), 3);
/// ```
pub fn graphemes(text: &str) -> impl Iterator<Item = &str> {
    crate::grapheme::clusters(text)
}

/// Truncate `text` to at most `max_graphemes` clusters without ever splitting a
/// cluster (so emoji / combining sequences stay intact). Returned unchanged if
/// already within the limit. Infallible — `usize` rules out the negative count
/// the Python binding must guard against.
#[must_use]
pub fn grapheme_truncate(text: &str, max_graphemes: usize) -> String {
    crate::grapheme::truncate_to_graphemes(text, max_graphemes)
}

// ── Unicode normalization (UAX #15) ──────────────────────────────────────────

/// Unicode normalization form for [`normalize`] / [`is_normalized`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NormalizationForm {
    /// Canonical composition (NFC).
    Nfc,
    /// Canonical decomposition (NFD).
    Nfd,
    /// Compatibility composition (NFKC).
    Nfkc,
    /// Compatibility decomposition (NFKD).
    Nfkd,
}

impl NormalizationForm {
    /// The canonical token (the inverse of its `FromStr`, and what `Display`
    /// prints): `"NFC"` / `"NFD"` / `"NFKC"` / `"NFKD"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            NormalizationForm::Nfc => "NFC",
            NormalizationForm::Nfd => "NFD",
            NormalizationForm::Nfkc => "NFKC",
            NormalizationForm::Nfkd => "NFKD",
        }
    }
}

/// The core's form for an API value: a direct mapping, not a token round-trip.
impl From<NormalizationForm> for crate::normalize::Form {
    fn from(form: NormalizationForm) -> Self {
        match form {
            NormalizationForm::Nfc => Self::Nfc,
            NormalizationForm::Nfd => Self::Nfd,
            NormalizationForm::Nfkc => Self::Nfkc,
            NormalizationForm::Nfkd => Self::Nfkd,
        }
    }
}

impl std::fmt::Display for NormalizationForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for NormalizationForm {
    type Err = Error;

    /// Parse `"NFC"` / `"NFD"` / `"NFKC"` / `"NFKD"`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "NFC" => Ok(Self::Nfc),
            "NFD" => Ok(Self::Nfd),
            "NFKC" => Ok(Self::Nfkc),
            "NFKD" => Ok(Self::Nfkd),
            _ => Err(Error::from(crate::ErrorRepr::InvalidNormForm {
                got: s.to_owned(),
            })),
        }
    }
}

/// Normalize `text` to the given Unicode normalization form.
///
/// Infallible: a [`NormalizationForm`] is always a valid form.
///
/// # Unicode version
/// Normalization tracks the `unicode-normalization` crate, currently **UCD
/// 18.0.0** — a different version from several bundled tables, and typically a
/// newer one than a host Python's `unicodedata`. Results therefore differ from
/// another implementation for code points assigned in between; disarm is the more
/// current side of any such disagreement. `docs/provenance.md` records the version
/// per surface per release, and [`crate::api::UNICODE_VERSION`] reports this one at
/// runtime, so the comparison against a host's UCD can be made rather than
/// inferred from behaviour.
///
/// The version above is not hand-maintained: `unicode-normalization` is a floating
/// `0.1` requirement, so `tests/normalization_ucd_drift.rs` checks this line, the
/// Python docstring and `docs/provenance.md` against the crate's own
/// `UNICODE_VERSION`. A `cargo update` that moves the data fails there.
#[must_use]
pub fn normalize(text: &str, form: NormalizationForm) -> String {
    let mut out = String::new();
    crate::normalize::normalize_form_into(text, form.into(), &mut out);
    out
}

/// True if `text` is already in the given Unicode normalization form.
///
/// Infallible: a [`NormalizationForm`] is always a valid form.
#[must_use]
pub fn is_normalized(text: &str, form: NormalizationForm) -> bool {
    crate::normalize::is_normalized_form(text, form.into())
}

/// Apply the Unicode Stream-Safe Text Format (UAX #15).
///
/// Inserts `U+034F COMBINING GRAPHEME JOINER` to break any run of more than 30
/// non-starters. That is the bound the standard defines so text can be processed in
/// fixed-size buffers without a normalization boundary landing inside one, which is what
/// makes this an **interoperability** primitive.
///
/// Three things it is not, because each is a plausible misreading:
///
/// - **Not canonically equivalent.** It inserts a character, so `stream_safe(s) != s` and
///   the normalized forms differ too. Never build a comparison key from it — use
///   [`crate::api::search_key`] or [`crate::api::canonicalize`] for that.
/// - **Not a zalgo control.** [`crate::api::strip_zalgo`] answers that question. 30
///   non-starters is far above anything a reader would call stacking abuse, and this makes
///   no judgement about whether the text is abusive — it only bounds the run.
/// - **Not a size bound.** The presets already cap how far a call can grow its input;
///   this does not change how much text a call can return.
///
/// ```
/// use disarm::api;
/// let long_stack: String = "a".to_string() + &"\u{0301}".repeat(40);
/// let safe = api::stream_safe(&long_stack);
/// assert!(safe.contains('\u{034F}'));
/// // The predicate is a conjunction, so normalize before asking.
/// let nfc = api::normalize(&safe, api::NormalizationForm::Nfc);
/// assert!(api::is_normalized_stream_safe(&nfc, api::NormalizationForm::Nfc));
/// ```
#[must_use]
#[cfg_attr(not(feature = "keys"), allow(rustdoc::broken_intra_doc_links))]
pub fn stream_safe(text: &str) -> String {
    crate::normalize::stream_safe(text)
}

/// True if `text` is **both** in normalization form `form` **and** Stream-Safe.
///
/// It is a conjunction, and the name says so. The underlying predicate is upstream's
/// `is_nfc_stream_safe`, whose own documentation reads "is Stream-Safe NFC" — a string can
/// be stream-safe without being normalized, and this returns `false` for it. Naming it
/// `is_stream_safe` would have been wrong in a way only a caller reading the source would
/// find.
///
/// Infallible: a [`NormalizationForm`] is always a valid form. The compatibility forms are
/// answered by their canonical counterparts — compatibility folding does not change how
/// long a non-starter run is.
#[must_use]
pub fn is_normalized_stream_safe(text: &str, form: NormalizationForm) -> bool {
    crate::normalize::is_stream_safe_form(text, form.into())
}

// ── Output encoders (encode once, at the sink) ───────────────────────────────

/// Escape the five HTML metacharacters for element-body (PCDATA) and
/// quoted-attribute context: `&`→`&amp;`, `<`→`&lt;`, `>`→`&gt;`, `"`→`&quot;`,
/// `'`→`&#x27;`. Returns `Cow::Borrowed` (zero-copy) when nothing needs escaping.
///
/// **Not** correct inside `<script>` / `<style>`, unquoted attributes, or URL
/// attributes — there HTML-entity escaping is insufficient or corrupting. Encode
/// once at the output sink; disarm is not a context-aware auto-escaper.
#[must_use]
pub fn escape_html(text: &str) -> Cow<'_, str> {
    crate::encoders::escape_html_str(text)
}

/// URL component whose RFC 3986 safe-character set drives [`percent_encode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum UrlComponent {
    /// A whole path: unreserved + sub-delims + `:` `@` `/`.
    Path,
    /// A single path segment: `Path` without `/`.
    Segment,
    /// A query value: unreserved only (reserved characters are encoded).
    Query,
    /// `Query` plus `application/x-www-form-urlencoded` space → `+`.
    Form,
}

impl UrlComponent {
    /// The canonical token (the inverse of its `FromStr`, and what `Display`
    /// prints): `"path"` / `"segment"` / `"query"` / `"form"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            UrlComponent::Path => "path",
            UrlComponent::Segment => "segment",
            UrlComponent::Query => "query",
            UrlComponent::Form => "form",
        }
    }
}

/// The core's component for an API value: a direct mapping, not a token round-trip.
impl From<UrlComponent> for crate::encoders::Component {
    fn from(component: UrlComponent) -> Self {
        match component {
            UrlComponent::Path => Self::Path,
            UrlComponent::Segment => Self::Segment,
            UrlComponent::Query => Self::Query,
            UrlComponent::Form => Self::Form,
        }
    }
}

impl std::fmt::Display for UrlComponent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for UrlComponent {
    type Err = Error;

    /// Parse `"path"` / `"segment"` / `"query"` / `"form"`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "path" => Ok(Self::Path),
            "segment" => Ok(Self::Segment),
            "query" => Ok(Self::Query),
            "form" => Ok(Self::Form),
            _ => Err(Error::from(crate::ErrorRepr::InvalidUrlComponent {
                got: s.to_owned(),
            })),
        }
    }
}

/// Percent-encode `text` for `component` (RFC 3986): the input is UTF-8 encoded,
/// then every byte outside the component's safe set becomes `%XX`. Output is ASCII.
///
/// **The result is opaque to the rest of the library.** It is valid, NFC,
/// all-ASCII Unicode — it is simply not the Unicode that carries the meaning — and every
/// detector reports it clean rather than unknown: `has_anomalies` is `true` on
/// `ad\u{200B}min` and `false` on its encoding `ad%E2%80%8Bmin`. Apply at the output
/// sink, exactly once; a value that arrives already encoded has to be decoded before
/// disarm can see it, which is the same ordering rule as canonicalize-before-validate.
/// [`decode_smuggled`](crate::api::decode_smuggled) reports what a `%XX` run *spells*,
/// as evidence, for the inspection case.
///
/// Infallible: a [`UrlComponent`] always names a known component.
#[must_use]
pub fn percent_encode(text: &str, component: UrlComponent) -> String {
    crate::encoders::percent_encode_component(text, component.into())
}

// ── Emoji ────────────────────────────────────────────────────────────────────

/// Expand emoji sequences in `text` to their CLDR short-name text descriptions
/// (e.g. `"😀"` → `"grinning face"`). The matching engine handles ZWJ sequences,
/// skin-tone modifiers, flag/keycap sequences, and presentation selectors;
/// `strip_modifiers` drops the skin tones and hair components from each name, as
/// [`Demojize::strip_modifiers`] says. Pure-ASCII input is returned unchanged.
///
/// An emoji the CLDR table cannot name becomes `[?]`, the sentinel
/// [`transliterate`](crate::api::transliterate) writes for a character it cannot
/// romanize: as bundled, the 26 regional indicators standing alone (CLDR names them
/// only in pairs) and the 96 Plane 14 tag characters standing alone.
/// [`Demojize::on_unknown`] picks another policy. It was dropped here and in every binding
/// but Python, whose documented default is the sentinel, so the same call gave `""`
/// in one language and `"[?]"` in another (`formal/bindings`, D1).
///
/// This uses the **built-in CLDR data** (latest English). The custom Python
/// `EmojiProvider` override exposed by the `disarm` package is binding-layer-only
/// (Python-only) and is intentionally **not** part of the Rust surface.
#[deprecated(
    since = "0.22.0",
    note = "use `Demojize::new().strip_modifiers(..).run(text)`; this signature is removed \
            in 1.0"
)]
#[must_use]
#[cfg(feature = "emoji")]
pub fn demojize(text: &str, strip_modifiers: bool) -> String {
    Demojize::new().strip_modifiers(strip_modifiers).run(text)
}

/// [`demojize`] with a policy for an emoji the CLDR table cannot name — the same
/// [`OnUnknown`] [`Transliterate`](crate::api::Transliterate) takes, and Python's
/// `errors=` / `replace_with=`: [`OnUnknown::Replace`] writes the string (the default is
/// `[?]`), [`OnUnknown::Ignore`] drops the emoji, [`OnUnknown::Preserve`] keeps it.
#[deprecated(
    since = "0.22.0",
    note = "use `Demojize::new().strip_modifiers(..).on_unknown(..).run(text)`; removed in 1.0"
)]
#[must_use]
#[cfg(feature = "emoji")]
pub fn demojize_with(text: &str, strip_modifiers: bool, on_unknown: &OnUnknown) -> String {
    // The engine directly, as before: the builder owns its `OnUnknown`, so going through
    // it would clone the replacement string on every call.
    let (mode, replace_with) = on_unknown.parts();
    crate::emoji::demojize_named(text, strip_modifiers, mode, replace_with)
}

/// Builder for expanding emoji sequences to their CLDR short-name text descriptions
/// (`"😀"` → `"grinning face"`).
///
/// The matching engine handles ZWJ sequences, skin-tone modifiers, flag/keycap sequences,
/// and presentation selectors. Pure-ASCII input is returned unchanged. This uses the
/// **built-in CLDR data** (latest English); the custom Python `EmojiProvider` override is
/// Python-only and is not part of the Rust surface.
///
/// An emoji the CLDR table cannot name becomes `[?]` by default, the sentinel
/// [`Transliterate`](crate::api::Transliterate) writes for a character it cannot romanize:
/// as bundled, the 26 regional indicators standing alone (CLDR names them only in pairs)
/// and the 96 Plane 14 tag characters standing alone. [`on_unknown`](Self::on_unknown)
/// picks another policy.
///
/// ```
/// use disarm::api::{Demojize, OnUnknown};
/// assert_eq!(Demojize::new().run("\u{1F600}!"), "grinning face!");
/// assert_eq!(Demojize::new().run("x\u{1F1E6}!"), "x[?]!");
/// assert_eq!(Demojize::new().on_unknown(OnUnknown::Ignore).run("x\u{1F1E6}!"), "x!");
/// assert_eq!(
///     Demojize::new().on_unknown(OnUnknown::Preserve).run("x\u{1F1E6}!"),
///     "x\u{1F1E6}!"
/// );
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg(feature = "emoji")]
pub struct Demojize {
    strip_modifiers: bool,
    // `None` is the default `Replace("[?]")` without allocating the sentinel, as in
    // `Transliterate`.
    on_unknown: Option<OnUnknown>,
}

#[cfg(feature = "emoji")]
impl Demojize {
    /// A new builder: modifiers kept, an unnamed emoji becomes `[?]`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Drop the skin tones and the hair components (`red hair`, `curly hair`, `white hair`,
    /// `bald`) from each name and keep the rest: `"thumbs up: medium skin tone"` becomes
    /// `"thumbs up"`, and `"flag: United States"` stays whole. `blond hair` and `beard`
    /// stay, because they name base emoji (`U+1F471`, `U+1F9D4`), not a modifier.
    #[must_use]
    pub fn strip_modifiers(mut self, strip_modifiers: bool) -> Self {
        self.strip_modifiers = strip_modifiers;
        self
    }

    /// What to do with an emoji the CLDR table cannot name: [`OnUnknown::Replace`] writes
    /// the string, [`OnUnknown::Ignore`] drops the emoji, [`OnUnknown::Preserve`] keeps it.
    #[must_use]
    pub fn on_unknown(mut self, on_unknown: OnUnknown) -> Self {
        self.on_unknown = Some(on_unknown);
        self
    }

    /// Expand the emoji in `text`.
    #[must_use]
    pub fn run(&self, text: &str) -> String {
        let (mode, replace_with) = match &self.on_unknown {
            None => (crate::ErrorMode::Replace, "[?]"),
            Some(on_unknown) => on_unknown.parts(),
        };
        crate::emoji::demojize_named(text, self.strip_modifiers, mode, replace_with)
    }
}

/// Replace every emoji in `text` with `replacement`, verbatim.
///
/// The counterpart to [`demojize`], and a different question of a different table.
/// `demojize` asks *what does CLDR call this?*, so its domain is the CLDR name table,
/// which is wider than the emoji: `demojize("x™y")` is `"x trade mark y"`. This asks
/// *is this an emoji by the UCD's properties?*, so its domain is the emoji-presentation
/// set — `Emoji_Presentation=Yes`, an `Emoji=Yes` base carrying `U+FE0F` (not an
/// `Extended_Pictographic` one, so `★` + `U+FE0F` stays), and the ZWJ, modifier, keycap and
/// flag sequences built on those. Nothing else moves.
///
/// `replacement` is inserted exactly as given, with no padding and no whitespace
/// collapse, because the two useful values want opposite things and neither can be a
/// default:
///
/// ```
/// use disarm::api::replace_emoji;
///
/// // Closing an intra-word split, the Emoji Attack construction (arXiv:2411.01077).
/// assert_eq!(replace_emoji("aa\u{1F525}bb", ""), "aabb");
/// // Keeping two words apart, which the same rule would have fused.
/// assert_eq!(replace_emoji("stop\u{1F6D1}now", " "), "stop now");
/// // Not an emoji without a selector, so not this function's business.
/// assert_eq!(replace_emoji("x\u{00A9}y", ""), "x\u{00A9}y");
/// ```
///
/// No shipped preset or profile does this. `llm_guardrail` keeps a visible emoji on a
/// measured decision: naming writes attacker-chosen English into screened text,
/// and removing fuses the words an emoji separates. Which is right depends on whether
/// the caller's emoji sit inside a word or between two, which the library cannot know.
#[must_use]
#[cfg(feature = "emoji")]
pub fn replace_emoji(text: &str, replacement: &str) -> String {
    crate::emoji::demojize_rust_replace(text, replacement)
}
