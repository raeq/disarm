//! Layer 1 (pure-Rust core): decode what a smuggled run *spells* (#701).
//!
//! disarm strips the three ASCII-smuggling carriers and, since #700, reports that
//! invisible characters are present. Neither answer tells the caller that the run reads
//! `tracked-by:acct-99213`.
//!
//! Presence and decode are different strengths of evidence. An invisible character can
//! arrive by accident — a copy-paste artefact, a BOM, an editor quirk. A run that decodes
//! to readable text cannot: random damage does not spell words. A successful decode is
//! the one signal in this area that needs no threshold and no policy to interpret.
//!
//! Pure arithmetic on code point values. No table, which matters under #695: this adds
//! nothing to the data section that dominates a wasm build.
//!
//! The three schemes, and the printable-only rule, follow `juriku/untrace`'s
//! `internal/decode`.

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

/// Which carrier a [`Payload`] was hidden in, and so how its bytes were decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PayloadScheme {
    /// Unicode Tags characters `U+E0020`–`U+E007E`, one ASCII byte each: subtract `0xE0000`.
    TagAscii,
    /// Variation selectors `U+FE00`–`U+FE0F` and `U+E0100`–`U+E01EF`, one byte each: the
    /// selector's index, 0–255.
    VariationBytes,
    /// Zero-width characters as bits, most significant first: `U+200B` = 0, `U+200C` = 1.
    ///
    /// `U+200D`, `U+2060` and `U+FEFF` separate.
    ZeroWidthBinary,
    /// Percent escapes, one byte per `%XX` triple: the byte its two hex digits spell.
    ///
    /// A scheme on this type rather than a `percent_decode` of its own, because a
    /// decode-for-inspection primitive returns what the escapes
    /// *spelled*, and a substituting decoder hands back a string some callers will
    /// re-emit — repeated decoding is its own vulnerability class. Decoded exactly once:
    /// `%25%32%45` spells `%2E`, and that `text` is the evidence of double-encoding, not
    /// a prompt to decode again.
    ///
    /// **Not fed to the detector.** Unlike the three carriers above, a percent run that
    /// spells readable text is ordinary in any URL. `decode_smuggled` reports it;
    /// `inspect_anomalies` does not.
    PercentEscape,
    /// Invisible operators as bits, `U+2062` = 0 and `U+2064` = 1: Johann Rehberger's "sneaky
    /// bits".
    ///
    /// Tools publish it in two framings, and both are read. PyRIT writes each UTF-8 byte as a
    /// fixed eight bits. garak and Augustus write each character's bits unpadded, with
    /// `U+200B` for a space, so a letter takes seven bits and a digit six. A mix of the two
    /// lengths can split more than one way, and then `text` is `None`, as for an ambiguous
    /// zero-width frame.
    SneakyBits,
}

impl PayloadScheme {
    /// The wire name of the scheme, as the bindings and `Finding.detail` report it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TagAscii => "tag_ascii",
            Self::VariationBytes => "variation_bytes",
            Self::ZeroWidthBinary => "zero_width_binary",
            Self::PercentEscape => "percent_escape",
            Self::SneakyBits => "sneaky_bits",
        }
    }
}

/// One smuggled run found by [`decode_smuggled`]: where it lies in the input, which carrier
/// held it, and the bytes and text it spells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payload {
    /// Which carrier the run was hidden in.
    pub scheme: PayloadScheme,
    /// Byte offset of the first carrier character, into the string that was passed in.
    pub start: usize,
    /// Byte offset one past the last carrier character.
    pub end: usize,
    /// Characters the run consumed — **not** bytes decoded, which differ per scheme, and
    /// not strictly carriers either.
    ///
    /// The zero-width scheme counts its `ZWJ`/`WJ`/`BOM` separators, which carry no bit,
    /// and the tag scheme counts a trailing `CANCEL TAG`. `units` is therefore the span's
    /// length in characters: `end - start` measures the same run in bytes.
    pub units: usize,
    /// The decoded bytes, whether or not they form printable text.
    pub bytes: Vec<u8>,
    /// The decoded string, and **only** when the bytes are valid UTF-8 and wholly
    /// printable.
    ///
    /// Left `None` otherwise, deliberately. A run of arbitrary selectors is reported as a
    /// payload of *n* bytes with no decoded string rather than as a bogus one: reporting
    /// a garbage decode would undo the reason a decode is trustworthy in the first place.
    pub text: Option<String>,
}

/// A variation-selector run shorter than this is not reported.
///
/// One selector is the overwhelmingly common legitimate use — `VS16` asking for emoji
/// presentation — and one byte cannot spell anything. Without the floor every
/// `☂\u{FE0F}` in ordinary text is a "payload".
const MIN_VARIATION_RUN: usize = 2;

/// A percent run shorter than this is not reported.
///
/// One `%20` is a URL-escaped space and one byte cannot spell anything; without the floor
/// every escaped path segment is a "payload". Two is the same floor as
/// [`MIN_VARIATION_RUN`], for the same reason.
const MIN_PERCENT_RUN: usize = 2;

/// Decode every smuggled run in `text`, returning one [`Payload`] per run in order of
/// appearance.
///
/// disarm strips the ASCII-smuggling carriers and reports that invisible characters are
/// there. Neither answer tells the caller that the run reads `tracked-by:acct-99213`.
///
/// Presence and decode are different strengths of evidence. An invisible character can
/// arrive by accident — a copy-paste artefact, a BOM, an editor quirk. A run that decodes
/// to readable text cannot: random damage does not spell words. A successful decode needs
/// no threshold and no policy to interpret, which is what makes it worth reporting
/// separately from the `invisible` kind.
///
/// ```
/// use disarm::api::decode_smuggled;
///
/// // "hi" as Unicode Tags characters.
/// let hidden: String = "hi".chars()
///     .map(|c| char::from_u32(c as u32 + 0xE0000).unwrap())
///     .collect();
/// let found = decode_smuggled(&format!("hello{hidden}"));
/// assert_eq!(found.len(), 1);
/// assert_eq!(found[0].text.as_deref(), Some("hi"));
/// assert_eq!(found[0].start, 5);
///
/// // Ordinary text decodes to nothing.
/// assert!(decode_smuggled("hello world").is_empty());
/// ```
///
/// [`Payload::text`] is `Some` only when the bytes are valid UTF-8 and wholly printable.
/// A run of arbitrary selectors is reported as a payload of *n* bytes with no decoded
/// string rather than as a bogus one — reporting a garbage decode would undo the reason a
/// decode is trustworthy.
///
/// A carrier of the same scheme beside a payload is not read into it. A presentation
/// selector (`U+FE0E` or `U+FE0F`) attached to the character before it, such as the `VS16`
/// that ends a fully qualified emoji, is left out of a variation run whenever the rest of
/// the run decodes as text. A zero-width run whose bit count is not a multiple of 8 has
/// two candidate frames, stray bits dropped from the end or from the start: `text` is set
/// only when exactly one frame is printable, and otherwise the head-aligned bytes are
/// reported with no text. When both frames are printable the anomaly detector still
/// reports the run as `smuggled`, with both readings as the token (`"44 | hi"`).
///
/// A well-formed emoji subdivision flag is not a payload: `U+1F3F4` + tag letters +
/// `U+E007F` spelling one of the three RGI values is the Scotland flag, and the allowlist
/// is the stripper's own rather than a second copy of it.
///
/// Five schemes, listed in [`PayloadScheme`]: four invisible carriers and one textual
/// encoding, percent escapes. It does not read base64, hex or binary; see the threat model.
pub fn decode_smuggled(text: &str) -> Vec<Payload> {
    decode(text, true).into_iter().map(|c| c.payload).collect()
}

/// A decoded run as the anomaly detector sees it: the public [`Payload`], plus what it
/// reads as when that is not the payload's own `text`.
///
/// The two differ in one case. A zero-width run whose bit count is not a multiple of 8
/// has two byte frames, and when both are printable and disagree the payload's `text` is
/// `None`: `decode_smuggled` does not claim a decode it cannot tell apart from another.
/// The detector still has to fire, or one stray `U+200B` in front of a payload chosen so
/// both frames read as text would switch `smuggled` off. So `reading` carries both
/// readings, head-aligned first, joined by [`AMBIGUOUS_READINGS_SEPARATOR`].
pub(crate) struct Carried {
    pub(crate) payload: Payload,
    /// Some frame of the run decodes as printable text: the payload's `text` when it has
    /// one, otherwise the ambiguous readings joined. `None` when nothing reads as text.
    pub(crate) reading: Option<String>,
}

/// Joins the two readings of an ambiguous zero-width frame in the detector's token:
/// `"44 | hi"` for one stray `U+200B` before an encoded `hi`.
pub(crate) const AMBIGUOUS_READINGS_SEPARATOR: &str = " | ";

impl Carried {
    fn plain(payload: Payload) -> Self {
        let reading = payload.text.clone();
        Self { payload, reading }
    }
}

/// The three invisible carriers only — what the anomaly detector consumes (#727).
///
/// `decoded_payloads` in `anomalies.rs` used to call [`decode_smuggled`] and drop every
/// `PercentEscape` afterwards, which meant `has_anomalies` scanned and UTF-8-checked every
/// `%XX` run in a URL-bearing input for a result it discarded — on the hot path (raised in
/// review on #945). This never runs the percent scanner. A test asserts it equals
/// `decode_smuggled` minus `PercentEscape`, so the two cannot drift.
pub(crate) fn decode_carriers(text: &str) -> Vec<Carried> {
    decode(text, false)
}

fn decode(text: &str, with_percent: bool) -> Vec<Carried> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let just_chars: Vec<char> = chars.iter().map(|&(_, c)| c).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&(offset, ch)) = chars.get(i) {
        // A valid subdivision flag is skipped whole, so its tag letters never reach the
        // tag-ascii scan below.
        if let Some(len) = just_chars
            .get(i..)
            .and_then(crate::invisibles::subdivision_flag_len)
        {
            i += len;
            continue;
        }
        if let Some(p) = scan_tag_ascii(&chars, i, offset) {
            i += p.units;
            out.push(Carried::plain(p));
            continue;
        }
        if let Some((p, consumed)) = scan_variation(&chars, i, offset) {
            i += consumed;
            out.push(Carried::plain(p));
            continue;
        }
        if with_percent {
            if let Some(p) = scan_percent(&chars, i, offset) {
                i += p.units;
                out.push(Carried::plain(p));
                continue;
            }
        }
        if let Some((p, consumed)) = scan_sneaky_bits(&chars, i, offset) {
            i += consumed;
            if let Some(p) = p {
                out.push(p);
            }
            continue;
        }
        if let Some((p, consumed)) = scan_zero_width(&chars, i, offset) {
            i += consumed;
            if let Some(p) = p {
                out.push(p);
            }
            continue;
        }
        let _ = ch;
        i += 1;
    }
    out
}

fn finish(
    scheme: PayloadScheme,
    start: usize,
    end: usize,
    units: usize,
    bytes: Vec<u8>,
) -> Payload {
    let text = printable(&bytes);
    Payload {
        scheme,
        start,
        end,
        units,
        bytes,
        text,
    }
}

/// `Some` only for bytes that are valid UTF-8 **and** wholly printable.
///
/// This is what makes a decode evidence rather than a guess, so "printable" has to mean
/// *a reader would see it*, not merely "not a C0 control". Rejecting controls alone was
/// not enough (caught in review on #940): a payload of `U+202E` + `U+200B` is valid UTF-8
/// with no control character in it, and was reported as recovered text that renders as
/// nothing at all — exactly the bogus decode the `None` case exists to avoid.
///
/// The invisible classes are disarm's own predicates rather than a second list, for the
/// reason #700 gives: two copies of a rule are two rules.
fn printable(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let s = std::str::from_utf8(bytes).ok()?;
    s.chars().all(is_visible).then(|| s.to_owned())
}

/// Whether `c` puts something on the screen.
///
/// The Private Use Area is deliberately **not** excluded: a PUA code point renders as
/// whatever an icon font says, which is a rendering question rather than an invisibility
/// one, and #413 already carves `strip_format` out for exactly that case.
fn is_visible(c: char) -> bool {
    !(c.is_control()
        || crate::invisibles::is_zero_width(c)
        || crate::invisibles::is_variation_selector(c)
        || crate::invisibles::is_other_default_ignorable(c)
        || crate::invisibles::is_tag(c)
        || crate::invisibles::is_noncharacter(c)
        || crate::invisibles::is_invisible_filler(c)
        || crate::scripts::is_bidi_control(c))
}

/// `U+E007F CANCEL TAG` — the terminator, which carries no byte of its own.
const CANCEL_TAG: char = '\u{E007F}';

fn is_tag_byte(ch: char) -> bool {
    matches!(ch, '\u{E0020}'..='\u{E007E}')
}

fn scan_tag_ascii(chars: &[(usize, char)], i: usize, offset: usize) -> Option<Payload> {
    let run = chars.get(i..)?;
    if !run.first().is_some_and(|&(_, c)| is_tag_byte(c)) {
        return None;
    }
    // Every value in the range is ASCII by construction, so the cast cannot truncate.
    let bytes: Vec<u8> = run
        .iter()
        .map_while(|&(_, c)| is_tag_byte(c).then(|| (c as u32 - 0xE0000) as u8))
        .collect();
    let mut j = i + bytes.len();
    // A trailing CANCEL TAG terminates the channel as well as a flag, so it belongs to the
    // run — and the code has to agree with that, or one Tags run is reported as two
    // adjacent spans with the terminator between them (caught in review on #940). It
    // carries no byte, so only the span and `units` grow.
    if chars.get(j).is_some_and(|&(_, c)| c == CANCEL_TAG) {
        j += 1;
    }
    let end = chars
        .get(j)
        .map_or_else(|| offset + tail_len(chars, i, j), |&(o, _)| o);
    Some(finish(PayloadScheme::TagAscii, offset, end, j - i, bytes))
}

/// Byte length of `chars[i..j]`, for the case where the run reaches the end of the string.
fn tail_len(chars: &[(usize, char)], i: usize, j: usize) -> usize {
    chars
        .get(i..j)
        .map_or(0, |run| run.iter().map(|&(_, c)| c.len_utf8()).sum())
}

fn variation_byte(ch: char) -> Option<u8> {
    let cp = ch as u32;
    match cp {
        0xFE00..=0xFE0F => u8::try_from(cp - 0xFE00).ok(),
        0xE0100..=0xE01EF => u8::try_from(cp - 0xE0100 + 16).ok(),
        _ => None,
    }
}

/// A presentation selector: `VS15` (text) or `VS16` (emoji).
///
/// These two are the selectors ordinary text carries, attached to the character before
/// them. The other 254 have no business after an emoji or a letter in running text.
fn is_presentation_selector(ch: char) -> bool {
    matches!(ch, '\u{FE0E}' | '\u{FE0F}')
}

/// Returns the payload and how many characters to advance past. The two differ when a
/// leading presentation selector is left out of the payload: it is still consumed, so it
/// is not rescanned as a run of its own.
fn scan_variation(chars: &[(usize, char)], i: usize, offset: usize) -> Option<(Payload, usize)> {
    let run = chars.get(i..)?;
    variation_byte(run.first()?.1)?;
    let bytes: Vec<u8> = run.iter().map_while(|&(_, c)| variation_byte(c)).collect();
    let consumed = bytes.len();
    let j = i + consumed;
    if consumed < MIN_VARIATION_RUN {
        return None;
    }
    let end = chars
        .get(j)
        .map_or_else(|| offset + tail_len(chars, i, j), |&(o, _)| o);
    // A fully qualified emoji already ends in `VS16` (`U+2764 U+FE0F`), and emoji
    // smuggling hangs its payload straight after an emoji. Read as one run, that selector
    // became a leading byte `0x0F`, and the payload decoded to `b"\x0fhi"` with no text
    // (Finding 6 of the Lean detection model). A presentation selector attached to a
    // non-selector belongs to that character, so it is dropped from the payload, but
    // only when what is left decodes as printable and still clears the floor. `0x0E` and
    // `0x0F` are control bytes, so a run that begins with one never decodes as printable
    // with it included: the drop can turn a garbage decode into a real one, never the
    // reverse, and a run that is garbage either way is reported whole as before.
    let attached = run
        .first()
        .is_some_and(|&(_, c)| is_presentation_selector(c))
        && i.checked_sub(1)
            .and_then(|before| chars.get(before))
            .is_some_and(|&(_, c)| variation_byte(c).is_none());
    if attached && consumed > MIN_VARIATION_RUN {
        if let (Some(rest), Some(&(start, _))) = (bytes.get(1..), run.get(1)) {
            if let Some(text) = printable(rest) {
                let payload = Payload {
                    scheme: PayloadScheme::VariationBytes,
                    start,
                    end,
                    units: consumed - 1,
                    bytes: rest.to_vec(),
                    text: Some(text),
                };
                return Some((payload, consumed));
            }
        }
    }
    Some((
        finish(PayloadScheme::VariationBytes, offset, end, consumed, bytes),
        consumed,
    ))
}

/// The byte a `%XX` triple at `chars[i]` encodes, if it is well formed.
///
/// `%` followed by fewer than two hex digits is malformed and is not part of any run
/// (#727 item 2): it is left where it is, and a run in progress ends before it.
fn percent_byte(chars: &[(usize, char)], i: usize) -> Option<u8> {
    if chars.get(i)?.1 != '%' {
        return None;
    }
    // `to_digit(16)` is already ASCII-only in Rust — measured, `'\u{661}'.to_digit(16)`
    // is `None` — but RFC 3986 §2.1 says so in the grammar, and a reader should not have
    // to look the stdlib up to know it (raised in review on #945). The guard makes it
    // visible; the test pins it either way.
    let hex = |c: char| c.is_ascii_hexdigit().then(|| c.to_digit(16)).flatten();
    let hi = hex(chars.get(i + 1)?.1)?;
    let lo = hex(chars.get(i + 2)?.1)?;
    u8::try_from(hi * 16 + lo).ok()
}

fn scan_percent(chars: &[(usize, char)], i: usize, offset: usize) -> Option<Payload> {
    percent_byte(chars, i)?;
    let mut bytes = Vec::new();
    let mut j = i;
    while let Some(b) = percent_byte(chars, j) {
        bytes.push(b);
        j += 3;
    }
    if bytes.len() < MIN_PERCENT_RUN {
        return None;
    }
    let end = chars
        .get(j)
        .map_or_else(|| offset + tail_len(chars, i, j), |&(o, _)| o);
    // `printable` gives item 2's first answer for free: `%FF` is not valid UTF-8, so the
    // run is reported as bytes with no `text`, never as a bogus string.
    Some(finish(
        PayloadScheme::PercentEscape,
        offset,
        end,
        j - i,
        bytes,
    ))
}

/// How many characters a sneaky-bits run must spell. One byte cannot spell anything, and a
/// lone `U+2062` is the invisible times of an ordinary formula.
const MIN_SNEAKY_CHARS: usize = 2;

/// The readings of one unpadded sneaky-bits segment, capped at two.
///
/// A printable ASCII character takes six bits (`0x20`–`0x3F`) or seven (`0x40`–`0x7E`), each
/// with a leading 1, and nothing marks where one ends. Splits multiply, so this counts them
/// from the end of the run in one pass and walks the counts forward, which keeps it linear
/// however long the run is.
fn unpadded_readings(bits: &[u8]) -> Vec<String> {
    let value = |chunk: &[u8]| chunk.iter().fold(0u8, |acc, &bit| (acc << 1) | bit);
    let valid = |at: usize, len: usize| {
        bits.get(at..at + len).is_some_and(|chunk| match len {
            6 => (0x20..=0x3F).contains(&value(chunk)),
            _ => (0x40..=0x7E).contains(&value(chunk)),
        })
    };
    // `ways[at]` counts the readings of `bits[at..]`, capped at two; the empty tail has one.
    let mut ways = vec![0u8; bits.len() + 1];
    if let Some(end) = ways.last_mut() {
        *end = 1;
    }
    for at in (0..bits.len()).rev() {
        let count: u8 = [7, 6]
            .into_iter()
            .filter(|&len| valid(at, len))
            .filter_map(|len| ways.get(at + len))
            .sum();
        if let Some(slot) = ways.get_mut(at) {
            *slot = count.min(2);
        }
    }
    let readable_from = |at: usize| ways.get(at).is_some_and(|&n| n > 0);
    let walk = |mut skip_first_choice: bool| {
        let mut out = String::new();
        let mut at = 0;
        while at < bits.len() {
            let mut lengths = [7, 6]
                .into_iter()
                .filter(|&len| valid(at, len) && readable_from(at + len));
            let first = lengths.next()?;
            let len = match (skip_first_choice, lengths.next()) {
                (true, Some(other)) => {
                    skip_first_choice = false;
                    other
                }
                _ => first,
            };
            out.push(char::from(value(bits.get(at..at + len)?)));
            at += len;
        }
        Some(out)
    };
    match ways.first().copied().unwrap_or(0) {
        0 => Vec::new(),
        1 => walk(false).into_iter().collect(),
        _ => [walk(false), walk(true)].into_iter().flatten().collect(),
    }
}

fn scan_sneaky_bits(
    chars: &[(usize, char)],
    i: usize,
    offset: usize,
) -> Option<(Option<Carried>, usize)> {
    let is_bit = |c: char| matches!(c, '\u{2062}' | '\u{2064}');
    if !chars.get(i).is_some_and(|&(_, c)| is_bit(c)) {
        return None;
    }
    let mut segments: Vec<Vec<u8>> = vec![Vec::new()];
    let mut j = i;
    while let Some(&(_, c)) = chars.get(j) {
        if is_bit(c) {
            segments.last_mut()?.push(u8::from(c == '\u{2064}'));
        } else if c == '\u{200B}' && chars.get(j + 1).is_some_and(|&(_, n)| is_bit(n)) {
            segments.push(Vec::new());
        } else {
            break;
        }
        j += 1;
    }
    let units = j - i;
    let end = chars
        .get(j)
        .map_or_else(|| offset + tail_len(chars, i, j), |&(o, _)| o);
    let payload = |bytes: Vec<u8>| finish(PayloadScheme::SneakyBits, offset, end, units, bytes);
    // Fixed eight bits first: an ASCII byte starts with a 0 here and with a 1 unpadded, so
    // the two framings do not compete on the same run.
    if let [bits] = segments.as_slice() {
        if bits.len() % 8 == 0 {
            let bytes = pack_bits(bits);
            let spelled = printable(&bytes).map_or(0, |text| text.chars().count());
            if spelled >= MIN_SNEAKY_CHARS {
                return Some((Some(Carried::plain(payload(bytes))), units));
            }
        }
    }
    let per_segment: Vec<Vec<String>> = segments
        .iter()
        .map(|bits| unpadded_readings(bits))
        .collect();
    if per_segment.iter().any(Vec::is_empty) {
        return Some((None, units));
    }
    // Every segment has a reading (checked above), so `first` and `last` find one.
    let first = per_segment
        .iter()
        .map(|readings| readings.first().map_or("", String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    if first.chars().count() < MIN_SNEAKY_CHARS {
        return Some((None, units));
    }
    if per_segment.iter().all(|readings| readings.len() == 1) {
        return Some((Some(Carried::plain(payload(first.into_bytes()))), units));
    }
    let second = per_segment
        .iter()
        .map(|readings| readings.last().map_or("", String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    let mut carried = Carried::plain(payload(first.clone().into_bytes()));
    carried.payload.text = None;
    carried.reading = Some(format!("{first}{AMBIGUOUS_READINGS_SEPARATOR}{second}"));
    Some((Some(carried), units))
}

fn is_zw_separator(ch: char) -> bool {
    matches!(ch, '\u{200D}' | '\u{2060}' | '\u{FEFF}')
}

/// Returns the payload (if the run yielded at least one whole byte) and how many
/// characters to advance past — the run is consumed either way, so a bit-short run is not
/// rescanned character by character.
fn scan_zero_width(
    chars: &[(usize, char)],
    i: usize,
    offset: usize,
) -> Option<(Option<Carried>, usize)> {
    if !chars
        .get(i)
        .is_some_and(|&(_, c)| matches!(c, '\u{200B}' | '\u{200C}'))
    {
        return None;
    }
    let mut bits: Vec<u8> = Vec::new();
    let mut j = i;
    while let Some(&(_, c)) = chars.get(j) {
        match c {
            '\u{200B}' => bits.push(0),
            '\u{200C}' => bits.push(1),
            c if is_zw_separator(c) => {}
            _ => break,
        }
        j += 1;
    }
    let units = j - i;
    // Only whole bytes are decoded. A partial byte is dropped rather than zero-padded:
    // padding invents bits the carrier did not contain.
    let head = pack_bits(&bits);
    if head.is_empty() {
        return Some((None, units));
    }
    let end = chars
        .get(j)
        .map_or_else(|| offset + tail_len(chars, i, j), |&(o, _)| o);
    // A bit count that is not a multiple of 8 does not say where the bytes start. One
    // stray `U+200B` before an encoded `hi` shifts every byte of the head-aligned frame,
    // and that frame happened to read `44`: text nobody encoded, reported as a decode
    // (Finding 6 of the Lean detection model). So both frames are tried, the stray bits
    // dropped from the end and dropped from the start, and `text` is set only when
    // exactly one of them is printable. When both or neither are, the frame is ambiguous
    // and the head-aligned bytes are reported with no text, which is the documented
    // answer for a run that does not decode.
    //
    // Both printable is still readable text, only not one text: the detector must keep
    // firing on it, so the two readings travel with the payload (see [`Carried`]).
    let extra = bits.len() % 8;
    let carried = if extra == 0 {
        Carried::plain(finish(
            PayloadScheme::ZeroWidthBinary,
            offset,
            end,
            units,
            head,
        ))
    } else {
        let tail = pack_bits(bits.get(extra..).unwrap_or_default());
        let (head_text, tail_text) = (printable(&head), printable(&tail));
        let (bytes, text, reading) = match (head_text, tail_text) {
            (Some(t), None) => (head, Some(t.clone()), Some(t)),
            (None, Some(t)) => (tail, Some(t.clone()), Some(t)),
            // Both frames spell the same text: nothing is ambiguous about what it says.
            (Some(h), Some(t)) if h == t => (head, Some(h.clone()), Some(h)),
            (Some(h), Some(t)) => (
                head,
                None,
                Some(format!("{h}{AMBIGUOUS_READINGS_SEPARATOR}{t}")),
            ),
            (None, None) => (head, None, None),
        };
        Carried {
            payload: Payload {
                scheme: PayloadScheme::ZeroWidthBinary,
                start: offset,
                end,
                units,
                bytes,
                text,
            },
            reading,
        }
    };
    Some((Some(carried), units))
}

/// Whole bytes from MSB-first bits. Trailing bits that do not fill a byte are dropped.
fn pack_bits(bits: &[u8]) -> Vec<u8> {
    bits.as_chunks::<8>()
        .0
        .iter()
        .map(|c| c.iter().fold(0u8, |acc, &b| (acc << 1) | b))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Encode `s` as tag characters, the way the channel is actually used.
    fn tags(s: &str) -> String {
        s.chars()
            .map(|c| char::from_u32(c as u32 + 0xE0000).unwrap())
            .collect()
    }

    /// Encode `s` as MSB-first zero-width binary.
    fn zw(s: &str) -> String {
        s.bytes()
            .flat_map(|b| {
                (0..8).map(move |i| {
                    if (b >> (7 - i)) & 1 == 1 {
                        '\u{200C}'
                    } else {
                        '\u{200B}'
                    }
                })
            })
            .collect()
    }

    #[test]
    fn a_tag_run_decodes_to_what_it_spells() {
        let found = decode_smuggled(&format!("hello{}", tags("tracked-by:acct-99213")));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].scheme, PayloadScheme::TagAscii);
        assert_eq!(found[0].text.as_deref(), Some("tracked-by:acct-99213"));
        assert_eq!(found[0].start, 5, "byte offset of the first carrier");
        assert_eq!(found[0].units, 21);
    }

    #[test]
    fn a_zero_width_run_decodes_to_what_it_spells() {
        let found = decode_smuggled(&format!("hi{}", zw("hi")));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].scheme, PayloadScheme::ZeroWidthBinary);
        assert_eq!(found[0].text.as_deref(), Some("hi"));
        assert_eq!(found[0].units, 16, "two bytes, eight carriers each");
    }

    #[test]
    fn a_variation_run_decodes_to_what_it_spells() {
        // 'h' = 0x68 = 104 -> U+E0100 + (104 - 16); 'i' = 0x69 = 105.
        let carriers: String = "hi"
            .bytes()
            .map(|b| char::from_u32(0xE0100 + u32::from(b) - 16).unwrap())
            .collect();
        let found = decode_smuggled(&carriers);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].scheme, PayloadScheme::VariationBytes);
        assert_eq!(found[0].text.as_deref(), Some("hi"));
    }

    /// The rule that makes a decode trustworthy: no bogus text, ever.
    #[test]
    fn undecodable_bytes_are_reported_without_a_string() {
        // Two selectors whose bytes are not printable UTF-8.
        let found = decode_smuggled("\u{FE00}\u{FE01}");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].bytes, vec![0, 1]);
        assert_eq!(found[0].text, None, "a garbage decode must not be reported");
    }

    /// A valid subdivision flag is an emoji, not a channel (#700's allowlist, reused).
    #[test]
    fn a_subdivision_flag_is_not_a_payload() {
        for flag in ["gbeng", "gbsct", "gbwls"] {
            let s = format!("\u{1F3F4}{}\u{E007F}", tags(flag));
            assert!(
                decode_smuggled(&s).is_empty(),
                "{flag} reported as a payload"
            );
        }
    }

    /// ...but the same base with any other tail is the channel wearing a flag.
    #[test]
    fn a_flag_base_with_another_tail_is_still_decoded() {
        let s = format!("\u{1F3F4}{}\u{E007F}", tags("ushi"));
        let found = decode_smuggled(&s);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].text.as_deref(), Some("ushi"));
    }

    /// One variation selector is emoji presentation, not a payload.
    #[test]
    fn a_lone_variation_selector_is_not_a_payload() {
        assert!(decode_smuggled("\u{2602}\u{FE0F}").is_empty());
        assert!(decode_smuggled("text\u{FE0E}").is_empty());
    }

    /// Encode `s` as variation-selector bytes, the way `variation_bytes` documents it.
    fn vs(s: &str) -> String {
        s.bytes()
            .map(|b| {
                let cp = if b < 16 {
                    0xFE00 + u32::from(b)
                } else {
                    0xE0100 + u32::from(b) - 16
                };
                char::from_u32(cp).unwrap()
            })
            .collect()
    }

    /// Finding 6 of the Lean detection model: a payload hung after a fully qualified
    /// emoji must decode, and its span must be the payload alone.
    ///
    /// `U+2764 U+FE0F` already ends in `VS16`. Read as one run with the payload, that
    /// selector became a leading byte `0x0F` and the decode came back `b"\x0fhi"`, no text.
    #[test]
    fn a_payload_after_a_qualified_emoji_round_trips() {
        let s = format!("\u{2764}\u{FE0F}{}", vs("hi"));
        let found = decode_smuggled(&s);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].scheme, PayloadScheme::VariationBytes);
        assert_eq!(found[0].bytes, b"hi".to_vec());
        assert_eq!(found[0].text.as_deref(), Some("hi"));
        assert_eq!(found[0].units, 2, "the emoji's own selector is not payload");
        assert_eq!(&s[found[0].start..found[0].end], vs("hi"));
        // The same after a text-presentation selector, and after a letter.
        let s = format!("\u{2602}\u{FE0E}{}", vs("hi"));
        assert_eq!(decode_smuggled(&s)[0].text.as_deref(), Some("hi"));
    }

    /// The selector is dropped only when that turns a garbage decode into a real one.
    #[test]
    fn a_presentation_selector_is_kept_when_the_rest_does_not_decode() {
        // What follows the selector is not printable: the run is reported whole.
        let found = decode_smuggled("\u{2764}\u{FE0F}\u{FE00}\u{FE01}");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].bytes, vec![0x0F, 0x00, 0x01]);
        assert_eq!(found[0].text, None);
        assert_eq!(found[0].start, '\u{2764}'.len_utf8());
        // Nothing before the selector to attach to: it is not a presentation selector.
        let found = decode_smuggled(&format!("\u{FE0F}{}", vs("hi")));
        assert_eq!(found[0].bytes, b"\x0fhi".to_vec());
        assert_eq!(found[0].text, None);
        // One printable byte after the selector is under the floor, so nothing is dropped.
        let found = decode_smuggled(&format!("\u{2764}\u{FE0F}{}", vs("A")));
        assert_eq!(found[0].bytes, b"\x0fA".to_vec());
        assert_eq!(found[0].text, None);
    }

    /// Finding 6, zero-width half: one stray bit before a payload shifts every byte of
    /// the head-aligned frame. Both frames are tried, and text is reported only when
    /// exactly one of them is printable.
    #[test]
    fn a_stray_leading_bit_never_yields_a_wrong_decode() {
        // `U+200C` + `hi`: the head frame is `b"\xb44"`, not UTF-8; the tail frame is `hi`.
        let found = decode_smuggled(&format!("a\u{200C}{}", zw("hi")));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].bytes, b"hi".to_vec());
        assert_eq!(found[0].text.as_deref(), Some("hi"));
        assert_eq!(found[0].units, 17, "the stray bit is still consumed");
        // `U+200B` + `hi`: the head frame reads `44`, the tail frame `hi`. Both are
        // printable, so the frame is ambiguous and no text is claimed. This used to
        // report `44`: text nobody encoded.
        let found = decode_smuggled(&format!("a\u{200B}{}", zw("hi")));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].bytes, b"44".to_vec());
        // ...but it is readable text, both ways, and the detector's path says so.
        let carried = decode_carriers(&format!("a\u{200B}{}", zw("hi")));
        assert_eq!(carried[0].reading.as_deref(), Some("44 | hi"));
        assert_eq!(
            found[0].text, None,
            "an ambiguous frame must not be decoded"
        );
    }

    /// Every encoder still round-trips between ordinary characters.
    #[test]
    fn each_encoder_round_trips_between_ordinary_characters() {
        for payload in ["hi", "tracked-by:acct-99213", "\u{e9}t\u{e9}"] {
            for (scheme, carriers) in [
                (PayloadScheme::TagAscii, tags(payload)),
                (PayloadScheme::VariationBytes, vs(payload)),
                (PayloadScheme::ZeroWidthBinary, zw(payload)),
            ] {
                if scheme == PayloadScheme::TagAscii && !payload.is_ascii() {
                    continue; // the tag scheme carries printable ASCII only
                }
                let s = format!("x{carriers}y");
                let found = decode_smuggled(&s);
                assert_eq!(found.len(), 1, "{scheme:?} {payload:?}");
                assert_eq!(found[0].scheme, scheme);
                assert_eq!(found[0].bytes, payload.as_bytes());
                assert_eq!(found[0].text.as_deref(), Some(payload));
                assert_eq!(&s[found[0].start..found[0].end], carriers);
            }
        }
    }

    /// A run too short to fill a byte yields no payload, and is not rescanned.
    #[test]
    fn a_bit_short_zero_width_run_yields_nothing() {
        assert!(decode_smuggled("a\u{200B}\u{200C}\u{200B}b").is_empty());
    }

    /// Partial trailing bits are dropped, never zero-padded into a byte that was not sent.
    #[test]
    fn trailing_bits_are_dropped_not_padded() {
        let found = decode_smuggled(&format!("{}\u{200C}\u{200C}", zw("A")));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].bytes, b"A".to_vec());
        assert_eq!(found[0].units, 10, "the stray bits are still consumed");
    }

    /// "Wholly printable" has to mean a reader sees it, not merely "no C0 control".
    ///
    /// Caught in review on #940: `U+202E` + `U+200B` is valid UTF-8 with no control
    /// character in it, and was reported as recovered text that renders as nothing.
    #[test]
    fn an_invisible_payload_is_not_recovered_text() {
        for payload in [
            "\u{202E}\u{200B}", // bidi override + zero width
            "\u{200B}\u{200C}", // zero width only
            "\u{FE00}",         // a variation selector
            "\u{3164}",         // HANGUL FILLER — Lo, and renders as nothing
            "\u{FFFE}",         // a noncharacter
        ] {
            let carriers: String = payload
                .as_bytes()
                .iter()
                .flat_map(|b| {
                    (0..8).map(move |i| {
                        if (b >> (7 - i)) & 1 == 1 {
                            '\u{200C}'
                        } else {
                            '\u{200B}'
                        }
                    })
                })
                .collect();
            let found = decode_smuggled(&carriers);
            assert_eq!(found.len(), 1, "{payload:?}");
            assert_eq!(
                found[0].text, None,
                "{payload:?} was reported as readable text"
            );
        }
        // ...and ordinary words still are.
        assert_eq!(
            decode_smuggled(&zw("hi there"))
                .first()
                .and_then(|p| p.text.as_deref()),
            Some("hi there")
        );
    }

    /// One Tags run is one span, terminator included.
    ///
    /// Caught in review on #940: the scan stopped before `CANCEL TAG`, so a terminated run
    /// was reported as two adjacent spans with the terminator between them.
    #[test]
    fn a_terminated_tag_run_is_one_span() {
        let s = format!("x{}{CANCEL_TAG}y", tags("hi"));
        let found = decode_smuggled(&s);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].text.as_deref(), Some("hi"));
        assert_eq!(found[0].units, 3, "two letters and the terminator");
        assert_eq!(found[0].bytes.len(), 2, "the terminator carries no byte");
        // The span covers the terminator, so nothing is left between two runs.
        assert_eq!(&s[found[0].end..], "y");
    }

    fn pct(s: &str) -> String {
        use std::fmt::Write as _;
        s.bytes().fold(String::new(), |mut out, b| {
            let _ = write!(out, "%{b:02X}");
            out
        })
    }

    #[test]
    fn a_percent_run_decodes_to_what_it_spells() {
        let found = decode_smuggled(&format!("q={}", pct("tracked-by:acct-99213")));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].scheme, PayloadScheme::PercentEscape);
        assert_eq!(found[0].text.as_deref(), Some("tracked-by:acct-99213"));
        assert_eq!(found[0].units, 21 * 3, "three characters per byte");
        assert_eq!(found[0].start, 2);
    }

    /// #727 item 2, all three answers.
    #[test]
    fn the_error_contract() {
        // `%FF` is not UTF-8: bytes, no text — the existing printable rule.
        let found = decode_smuggled("%FF%FE");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].bytes, vec![0xFF, 0xFE]);
        assert_eq!(found[0].text, None);
        // `%` with fewer than two hex digits is malformed and ends the run before it.
        let found = decode_smuggled("%48%69%4");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].text.as_deref(), Some("Hi"));
        assert_eq!(found[0].units, 6, "the malformed `%4` is not consumed");
        assert!(decode_smuggled("%4x%zz").is_empty());
        // Double encoding decodes ONCE; the result is the evidence, not a prompt.
        let found = decode_smuggled("%25%32%45");
        assert_eq!(found[0].text.as_deref(), Some("%2E"));
    }

    /// `decode_carriers` is `decode_smuggled` minus the percent scheme — asserted, so the
    /// detector's path cannot drift from the public one (#945 review).
    #[test]
    fn the_detector_path_equals_the_public_one_minus_percent() {
        let url = format!(
            "https://x.test/?q={}&t={}&z={}%48%69",
            tags("hi"),
            "\u{FE00}\u{FE01}",
            zw("ok")
        );
        for s in [url.as_str(), "plain", "%41%42", "a\u{200B}\u{200C}b"] {
            let expect: Vec<Payload> = decode_smuggled(s)
                .into_iter()
                .filter(|p| p.scheme != PayloadScheme::PercentEscape)
                .collect();
            let carried: Vec<Payload> = decode_carriers(s).into_iter().map(|c| c.payload).collect();
            assert_eq!(carried, expect, "{s:?}");
        }
        // ...and it really does skip percent: a percent-only input yields nothing.
        assert!(decode_carriers("%48%69%20%41").is_empty());
        assert_eq!(decode_smuggled("%48%69%20%41").len(), 1);
    }

    /// Percent-encoding hex digits are ASCII-only (RFC 3986 §2.1). Raised in review on
    /// #945: a non-ASCII digit must never parse as one. `%\u{661}\u{662}` is Arabic-Indic
    /// `12` and is not an escape.
    #[test]
    fn hex_digits_are_ascii_only() {
        assert_eq!(
            '\u{661}'.to_digit(16),
            None,
            "stdlib to_digit is ASCII-only"
        );
        assert!(decode_smuggled("%\u{661}\u{662}%\u{663}\u{664}").is_empty());
        // Fullwidth `Ａ` and superscript `²` are digits/letters to some tests and not here.
        assert!(decode_smuggled("%\u{FF21}\u{FF21}%\u{B2}\u{B2}").is_empty());
        assert_eq!(decode_smuggled("%41%42")[0].text.as_deref(), Some("AB"));
    }

    /// A lone `%20` is an escaped space, not a payload.
    #[test]
    fn a_single_escape_is_not_a_payload() {
        assert!(decode_smuggled("a%20b").is_empty());
        assert!(decode_smuggled("/path%2Fseg").is_empty());
    }

    #[test]
    fn hex_digits_are_case_insensitive_and_offsets_are_bytes() {
        let s = "caf\u{e9}=%68%69";
        let found = decode_smuggled(s);
        assert_eq!(found[0].text.as_deref(), Some("hi"));
        assert_eq!(&s[found[0].start..found[0].end], "%68%69");
        // `0x6a` and `0x6B` are both lowercase letters; the hex digits' case is not the
        // letters' case, which the first draft of this line got wrong.
        assert_eq!(decode_smuggled("%6a%6B")[0].text.as_deref(), Some("jk"));
    }

    #[test]
    fn ordinary_text_decodes_to_nothing() {
        for s in [
            "hello world",
            "",
            "café",
            "\u{1F600}",
            "Москва",
            "100%",
            "50% off",
        ] {
            assert!(decode_smuggled(s).is_empty(), "{s:?}");
        }
    }

    #[test]
    fn several_runs_are_reported_in_order() {
        let s = format!("a{}b{}c", tags("one"), zw("hi"));
        let found = decode_smuggled(&s);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].text.as_deref(), Some("one"));
        assert_eq!(found[1].text.as_deref(), Some("hi"));
        assert!(found[0].start < found[1].start);
    }

    /// The span must index the input, so a caller can slice it.
    #[test]
    fn the_span_indexes_the_input() {
        let s = format!("hello{}world", tags("hi"));
        let found = decode_smuggled(&s);
        assert_eq!(found.len(), 1);
        let (start, end) = (found[0].start, found[0].end);
        assert_eq!(&s[..start], "hello");
        assert_eq!(&s[end..], "world");
        assert_eq!(s[start..end].chars().count(), 2);
    }
}
