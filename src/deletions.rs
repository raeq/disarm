//! Layer 1 (pure-Rust core): resolve the deletion class — `BS`, `DEL`, and a lone `CR`
//! behind its own flag (#937) — the way a terminal draws it (#1252), in columns (#1255).
//!
//! Boucher et al., *Bad Characters* (IEEE S&P 2022) §IV-G names four classes of
//! imperceptible perturbation. #934 named the fourth and taught the detector to see it,
//! and recorded resolving it as out of scope: the class is renderer-dependent, so
//! reproducing one renderer's behaviour risked losing text a reader can see. #937 resolved
//! it anyway by erasing the cell before each `BS` or `DEL`, which recovered every row of the
//! paper's corpus.
//!
//! # What a terminal draws (#1252)
//!
//! No display erases on `DEL`, and a terminal's `BS` only moves the cursor: the screen
//! changes when a later character overwrites the cell. The erase removed text every reader
//! sees — `do not` + 3×`DEL` + ` delete the log` came out as `do delete the log`. So the
//! loop follows a terminal's output:
//!
//! 1. `BS` moves the cursor back one column. At column 0 it does nothing.
//! 2. The next glyph overwrites the columns under the cursor. A `BS` with no glyph after it
//!    on the line leaves the line as it was. This keeps overstrike (`c` + `BS` + `c` is `c`)
//!    and the overwrite construction #937 targets, and it is the model `cr` already uses for
//!    `CR`.
//! 3. A control no display draws takes no column and does not move the cursor: every `Cc`
//!    character other than the line breaks and `TAB`. Without this the erase came back under
//!    another code point, because `strip_control` runs after this step: `abc` + `BS` + `NUL`
//!    resolved to `ab` + `NUL`, and the pipeline returned `ab`. The control joins the line's
//!    last cell, so it never sits between two cells the reader sees: `U+001C`–`U+001F` are
//!    whitespace to `canonicalize`, and inside the line they split a word. Under `cr` it
//!    does not decide whether a `CR` ends its line, as a `DEL` does not.
//! 4. `TAB` moves the cursor to the next stop of eight and draws nothing.
//! 5. Every other glyph overwrites, a space included: `abc` + `BS` + space is `ab` + space,
//!    as on a terminal.
//!
//! [`cluster_columns`] decides which characters take no column. Besides the marks and the
//! zero-width and format characters, those are the deprecated and annotation format
//! characters, `U+00AD`, and the noncharacters, which as cells overwrote one and were then
//! stripped (review on #1262). `U+00AD` and the noncharacters are drawn by some terminals and
//! not others, so they keep the cell they would overwrite.
//!
//! `DEL` changes neither the line nor the cursor.
//!
//! # Columns, the detector's (#1255)
//!
//! A glyph is a grapheme cluster, and it takes [`cluster_columns`] columns: `crate::width`'s
//! width of its composed form, which is also what `anomalies::spaces_to_blank` counts. The
//! two used to count differently. The resolver gave every character one cell and a `TAB`
//! the end of the line, while the CR rule counted columns (#1242), so after `中文` + `CR` +
//! two spaces the detector called the text clean, because `文` still shows, and the resolver
//! returned two spaces. Now one routine measures for both.
//!
//! A glyph written into part of a wider one clears all of it, as on a terminal. The columns
//! it does not take are emptied: they keep their place on the line and emit nothing. A
//! space there would be what the screen shows, and also text the input never held; the
//! resolver invents nothing (`formal/lean/Deletions`, `t_no_invention`).
//!
//! Which reader a surface serves decides whether it runs this step at all. The key builders
//! and `canonicalize` assume a terminal reader, so an attack string and its clean string key
//! alike. `llm_guardrail` and `rag_ingest` return text a person reviews in a browser or a chat
//! window, where a `BS` draws nothing, so they do not resolve, and `strip_control` removes the
//! controls (#1252).
//!
//! # A cursor over columns, not a stack over code points
//!
//! The obvious implementation — push characters, pop one on `BS` — is wrong twice, and
//! #937 says so about its own first draft:
//!
//! * `X` + `ZWSP` + `BS` + `Y`: a format character takes no column, so the `Y` overwrites
//!   the `X` and the zero-width space with it.
//! * `e` + `U+0301` + `BS` + `a` likewise. A combining mark is part of the cluster before it.
//!
//! So the model tracks columns. A cell is a cluster plus whatever no-column character
//! attaches to it, and it starts in one column and covers its width.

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

use unicode_normalization::{is_nfc_quick, IsNormalized, UnicodeNormalization};

use crate::anomalies::is_line_break;

/// Rule 3 of #1252: a control no display draws, which is every `Cc` but `BS`, `DEL`,
/// `TAB` and the line breaks, and `U+1160 HANGUL JUNGSEONG FILLER`. The filler is not a
/// control, but it takes no cell, draws nothing, and is whitespace to `canonicalize`, as
/// `U+001C`–`U+001F` are, so it goes where they go (review on #1262). Canonical
/// decomposition never produces it, so #1245's NFC and NFD spellings still resolve alike.
fn joins_the_last_cell(ch: char) -> bool {
    ch == HANGUL_JUNGSEONG_FILLER
        || (ch.is_control() && !matches!(ch, BS | DEL | '\t' | CR) && !is_line_break(ch))
}

const BS: char = '\u{8}';
const DEL: char = '\u{7F}';
const CR: char = '\r';
const LF: char = '\n';
const HANGUL_JUNGSEONG_FILLER: char = '\u{1160}';

/// The distance between `TAB` stops, as a terminal sets them by default.
const TAB_STOP: usize = 8;

/// The column a `TAB` at `column` moves the cursor to: the next stop of eight.
pub(crate) const fn next_tab_stop(column: usize) -> usize {
    (column / TAB_STOP + 1) * TAB_STOP
}

/// The columns a terminal gives one grapheme cluster that is not a control (#1255).
///
/// [`crate::width`]'s width of the cluster's composed form. `anomalies::spaces_to_blank`
/// and the resolver both measure with this, so the spaces the CR rule counts as blanking a
/// line are the spaces after which the resolved line draws nothing.
///
/// Composed, because the spelling must not decide. `U+0CC0` takes a column, and its NFD
/// spelling starts with a sign of no width, so measured as spelled the two spellings got
/// different verdicts from the CR rule (#1254) and different output from the resolver. Since
/// #1259 `crate::width` composes such a cluster itself; this composes every cluster, as it did
/// before, so the columns are the measure of the composed line. A conjoining Hangul vowel or final
/// is part of its syllable's cluster, so the NFC and NFD spellings of a syllable are one
/// glyph of two columns either way, which #1245 needed a special case for when a cell was a
/// character.
///
/// Zero for a cluster that draws nothing: a lone combining mark, a format character, a
/// variation selector. It also is zero for `U+0605` ARABIC NUMBER MARK ABOVE and the other
/// prepended signs alone, which `crate::width` measures by the character after them; before
/// a digit, the pair is one glyph of the digit's width. #937 gave each sign a cell of its
/// own, on the grounds that it renders, and so split `U+0605` `1` into two cells.
///
/// Two departures from `crate::width`, both from the review on #1262. A noncharacter takes no
/// column, although `crate::width` gives it one: a terminal draws a replacement glyph or
/// nothing, and as a cell it overwrote one after a `BS` and was then stripped. And the Hangul
/// fillers a terminal draws as a blank take the columns it draws, two for `U+115F` and
/// `U+3164` and one for `U+FFA0`, where `crate::width` gives none: a blank on the screen
/// overwrites, as a space does.
pub(crate) fn cluster_columns(cluster: &str) -> usize {
    match cluster.chars().next() {
        Some(c) if crate::invisibles::is_noncharacter(c) => return 0,
        Some('\u{115F}' | '\u{3164}') => return 2,
        Some('\u{FFA0}') => return 1,
        _ => {}
    }
    if cluster.is_ascii() || is_nfc_quick(cluster.chars()) == IsNormalized::Yes {
        crate::width::grapheme_width_opts(cluster, false)
    } else {
        crate::width::grapheme_width_opts(&cluster.nfc().collect::<String>(), false)
    }
}

/// One column of a line.
enum Slot {
    /// The column a cell starts in, with the text it emits. An emptied cell emits nothing.
    Start(String),
    /// A further column of the cell that starts to its left.
    Cont,
}

/// The line under construction: one slot per column, the cursor, and the no-column
/// characters met at column 0.
#[derive(Default)]
struct Line {
    slots: Vec<Slot>,
    col: usize,
    /// No-column characters met at column 0. They have no cell to their left to join, and
    /// must not take one: on an empty line, a `U+200B` that took cell 0 put every overwrite
    /// after a later `CR` a column off, so `"\u{200B}ZZZZZZ\rpaypal"` gave `"paypalZ"` (Lean
    /// model, `formal/lean/Deletions`). They are kept, ahead of the line: they are text the
    /// caller passed, and removing them is `strip_zero_width`'s job.
    lead: String,
}

impl Line {
    /// The column the cell covering `column` starts in.
    fn start_of(&self, mut column: usize) -> usize {
        // A line's first slot is always a `Start`: `push_cell` opens every cell with one.
        while column > 0 && matches!(self.slots.get(column), Some(Slot::Cont)) {
            column -= 1;
        }
        column
    }

    /// The column after the cell that starts in `start`.
    fn end_of(&self, start: usize) -> usize {
        let mut end = start + 1;
        while matches!(self.slots.get(end), Some(Slot::Cont)) {
            end += 1;
        }
        end
    }

    fn push_cell(&mut self, text: String, width: usize) {
        self.slots.push(Slot::Start(text));
        self.slots.extend((1..width).map(|_| Slot::Cont));
    }

    /// Extend the line to `column` with what the cursor crossed to get there: a `TAB` up to
    /// each stop, and emptied columns short of one. Only a `TAB` moves the cursor past the
    /// end of a line, so the `TAB`s are the input's own.
    fn pad_to(&mut self, column: usize) {
        while self.slots.len() < column {
            let stop = next_tab_stop(self.slots.len());
            if stop <= column {
                let width = stop - self.slots.len();
                self.push_cell("\t".to_owned(), width);
            } else {
                self.slots.push(Slot::Start(String::new()));
            }
        }
    }

    /// Rule 2: write a glyph of `width` columns at the cursor and move past it. Every cell it
    /// overlaps is cleared, and the columns of those cells it does not take are emptied —
    /// except what lies after it in a `TAB`'s span, which is still a `TAB` to the same stop.
    ///
    /// Returns the first character of the first cell it cleared that emitted anything.
    fn write(&mut self, text: String, width: usize) -> Option<char> {
        let (from, to) = (self.col, self.col + width);
        self.pad_to(from);
        let mut cleared = None;
        let mut column = from;
        while column < to.min(self.slots.len()) {
            let start = self.start_of(column);
            let end = self.end_of(start);
            // `start <= column < end <= self.slots.len()`, so the `get`s below find their
            // slots.
            let (first, tab) = match self.slots.get(start) {
                Some(Slot::Start(old)) => (old.chars().next(), old.starts_with('\t')),
                Some(Slot::Cont) | None => (None, false),
            };
            cleared = cleared.or(first);
            for slot in self.slots.get_mut(start..end).unwrap_or_default() {
                *slot = Slot::Start(String::new());
            }
            if tab && to < end {
                if let Some(slot) = self.slots.get_mut(to) {
                    *slot = Slot::Start("\t".to_owned());
                }
                for slot in self.slots.get_mut(to + 1..end).unwrap_or_default() {
                    *slot = Slot::Cont;
                }
            }
            column = end;
        }
        // `pad_to` left the line at least `from` long, so a missing slot is the next one.
        match self.slots.get_mut(from) {
            Some(slot) => *slot = Slot::Start(text),
            None => self.slots.push(Slot::Start(text)),
        }
        for k in from + 1..to {
            match self.slots.get_mut(k) {
                Some(slot) => *slot = Slot::Cont,
                None => self.slots.push(Slot::Cont),
            }
        }
        self.col = to;
        cleared
    }

    /// Rule 3, and every no-column cluster: join the cell before the cursor, or the lead at
    /// column 0. Past the end of the line, the cell before the cursor is the last one.
    fn attach(&mut self, text: &str) {
        if self.col == 0 || self.slots.is_empty() {
            self.lead.push_str(text);
            return;
        }
        let start = self.start_of((self.col - 1).min(self.slots.len() - 1));
        if let Some(Slot::Start(cell)) = self.slots.get_mut(start) {
            cell.push_str(text);
        }
    }

    /// Rule 3: join the line's last cell, or the lead on an empty line, and leave the cursor
    /// where it is (review on #1262).
    fn attach_last(&mut self, text: &str) {
        if self.slots.is_empty() {
            self.lead.push_str(text);
            return;
        }
        let start = self.start_of(self.slots.len() - 1);
        if let Some(Slot::Start(cell)) = self.slots.get_mut(start) {
            cell.push_str(text);
        }
    }

    /// Rule 4: the cursor moves to the next stop. At the end of the line the `TAB` is kept, as
    /// a cell up to the stop; inside the line it moves the cursor and changes nothing.
    fn tab(&mut self) {
        let stop = next_tab_stop(self.col);
        if self.col >= self.slots.len() {
            self.pad_to(self.col);
            self.push_cell("\t".to_owned(), stop - self.col);
        }
        self.col = stop;
    }

    /// Rule 1.
    fn back(&mut self) {
        self.col = self.col.saturating_sub(1);
    }

    fn flush_into(&mut self, out: &mut String) {
        out.push_str(&self.lead);
        self.lead.clear();
        for slot in self.slots.drain(..) {
            if let Slot::Start(text) = slot {
                out.push_str(&text);
            }
        }
        self.col = 0;
    }
}

/// Resolve `BS`/`DEL`, and a lone overwriting `CR` when `cr` is set (#937), as a terminal
/// draws them (#1252), in columns (#1255).
///
/// Returns `true` when `out` holds a changed string; `false` leaves `out` untouched and
/// the caller keeps its input, so a string with no erasing control never allocates.
///
/// # `cr` is a separate decision, and defaults off
///
/// `CR` followed by `LF`, or at end of text, is a line ending and passes through either
/// way — the guard `anomalies::overwriting_cr` applies. The resolver reads a `DEL` or a
/// control of rule 3 between the `CR` and the `LF` as nothing (#1252), where the detector
/// reports the `CR`, so the two differ only toward a report. A `CR` followed by anything else
/// returns the cursor to column 0 and later text overwrites earlier text, which is a
/// rendering-overwrite in a terminal and a **classic Mac OS line ending** in a file from
/// before 2001. The two are byte-identical, so resolving them is the caller's call.
pub(crate) fn resolve_deletions_into(text: &str, cr: bool, out: &mut String) -> bool {
    if !text.chars().any(|c| c == BS || c == DEL || (cr && c == CR)) {
        return false;
    }
    out.clear();
    out.reserve(text.len());
    let mut line = Line::default();
    let mut at = 0;
    for cluster in crate::grapheme::clusters(text) {
        let cluster_at = at;
        at += cluster.len();
        let Some(first) = cluster.chars().next() else {
            continue;
        };
        if !(first.is_control() || is_line_break(first)) {
            // `U+1160` goes where the controls of rule 3 go, and a cluster can start with it
            // and carry marks after it, which belong to the cell before the cursor.
            let mut cluster = cluster;
            let mut filler = [0; 4];
            let filler = &*HANGUL_JUNGSEONG_FILLER.encode_utf8(&mut filler);
            while let Some(rest) = cluster.strip_prefix(filler) {
                line.attach_last(filler);
                cluster = rest;
            }
            if cluster.is_empty() {
                continue;
            }
            match cluster_columns(cluster) {
                0 => line.attach(cluster),
                width => {
                    line.write(cluster.to_owned(), width);
                }
            }
            continue;
        }
        // A control is a cluster of its own, except `CR` `LF`, which is one cluster.
        for (i, ch) in cluster.char_indices() {
            // `cluster` starts at `cluster_at` in `text`, so this is a character boundary.
            let rest = text
                .get(cluster_at + i + ch.len_utf8()..)
                .unwrap_or_default();
            if ch == DEL {
                // No display erases on `DEL`, and a terminal ignores it on output (#1252). It
                // changes neither the line nor the cursor, and `strip_control` removes it later.
            } else if ch == BS {
                // Rule 1 (#1252): the cursor moves back one column and the cell keeps its text.
                // A terminal's backspace moves the cursor and erases nothing; what the reader
                // sees changes only when a later glyph overwrites the cell. #937 blanked the
                // cell here, which removed text every reader still sees: `abc` + `BS` gave
                // `ab`, and `do not` + 3×`BS` and nothing after gave `do `.
                line.back();
            } else if (ch != CR && is_line_break(ch))
                // A `DEL` and a control of rule 3 change nothing on screen, so the next
                // character after them decides ([`ends_its_line`]).
                || (ch == CR && (!cr || ends_its_line(rest.chars())))
            {
                // Every line break the detector knows, not only `LF`: VT, FF, NEL, LS and PS
                // start a line for `anomalies::overwriting_cr`, and treated as cells here a
                // `CR` after one overwrote the line above it while the detector saw nothing,
                // and a backspace erased the break and joined two lines (Lean model,
                // `formal/lean/Deletions`).
                line.flush_into(out);
                out.push(ch);
            } else if ch == CR {
                // Only reachable with `cr` set: the cursor returns, the line does not clear.
                line.col = 0;
            } else if ch == '\t' {
                // Rule 4 (#1255): the next stop of eight. Until #1255 a `TAB` went to the end
                // of the line, which is the stop only while the line is shorter than one.
                line.tab();
            } else {
                // Rule 3 (#1252): a control no display draws takes no column and does not
                // move the cursor. As a cell, a `NUL` after a backspace overwrote the cell and
                // `strip_control` then removed the `NUL`: `abc` + `BS` + `NUL` came out `ab`.
                // It joins the line's last cell, not the cell before the cursor, so it never
                // lands between two cells the reader sees: `U+001C`–`U+001F` are whitespace
                // to `canonicalize`, and joined to the cell before the cursor they split
                // `abc` + `BS` + `U+001C` into `ab c` (review on #1262). A later overwrite of
                // that cell takes the control with it, as the terminal's screen would.
                line.attach_last(ch.encode_utf8(&mut [0; 4]));
            }
        }
    }
    line.flush_into(out);
    // `true` means CHANGED, not "the scan ran". Under `cr` the pre-check fires on any
    // `CR`, including the `CRLF` and end-of-text ones this deliberately passes through, so
    // the answer is not known until the output exists (caught in review on #941).
    // Comparing here rather than pre-testing which `CR`s overwrite keeps one copy of that
    // rule — the loop's — instead of a second that can drift from it.
    out != text
}

/// The first character a backspace in `token` lets a later glyph overwrite, if any: the
/// resolver's own line, replayed over one token, for the wording of a `control` finding.
///
/// `BS` moves the cursor back one column, `DEL` and the controls no display draws change
/// nothing, and a glyph clears the cells under the cursor. A `BS` that nothing overwrites,
/// and any `DEL`, change nothing on screen, so this returns `None`. The token never holds a
/// line break or a `TAB`: both split tokens.
pub(crate) fn first_overwritten(token: &str) -> Option<char> {
    let mut line = Line::default();
    for cluster in crate::grapheme::clusters(token) {
        let Some(first) = cluster.chars().next() else {
            continue;
        };
        if first == BS {
            line.back();
        } else if first.is_control() || is_line_break(first) {
            // `DEL`, or a control no display draws: no column and no cursor move.
        } else {
            let width = cluster_columns(cluster);
            if width > 0 {
                if let Some(cleared) = line.write(cluster.to_owned(), width) {
                    return Some(cleared);
                }
            }
        }
    }
    None
}

/// Under `cr`, whether the `CR` before `rest` ends its line: the next character that
/// changes the screen is an `LF`, or there is none. A `DEL` changes nothing, and nor does a
/// character of rule 3 (#1252), so neither decides: `abc` + `CR` + `DEL` and `abc` + `CR` +
/// `NUL` end their text as `abc` + `CR` does, and `CR` + `NUL` + `LF` is a `CRLF`.
///
/// Every `CR` stops the scan, so the scans from two `CR`s never cover the same character
/// and the loop stays linear.
fn ends_its_line(rest: impl Iterator<Item = char>) -> bool {
    let mut rest = rest;
    rest.find(|&n| n != DEL && !joins_the_last_cell(n))
        .is_none_or(|n| n == LF)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(s: &str, cr: bool) -> String {
        let mut out = String::new();
        if resolve_deletions_into(s, cr, &mut out) {
            out
        } else {
            s.to_owned()
        }
    }

    /// A character that takes no cell does not move the cursor, at column 0 included.
    /// After a `CR` it fell through to the overwrite branch and advanced, so the next
    /// letter overwrote a cell the reader can still see (#995 review).
    /// A character that takes no cell never takes one, on an empty line either
    /// (Lean model, `formal/lean/Deletions`). The #1005 guard sent it ahead of the line
    /// only when visible text lay to the right; on an empty line it took cell 0, so every
    /// later overwrite after a `CR` landed a column off and one leading U+200B defeated
    /// resolution: `"\u{200B}ZZZZZZ\rpaypal"` gave `"paypalZ"`.
    #[test]
    fn a_no_cell_character_never_takes_a_cell() {
        assert_eq!(resolve("\u{200B}ZZZZZZ\rpaypal", true), "\u{200B}paypal");
        assert_eq!(resolve("\u{301}ZZZZZZ\rpaypal", true), "\u{301}paypal");
        assert_eq!(resolve("\u{200B}a\ra", true), "\u{200B}a");
        assert_eq!(resolve("\u{200B}\ra", true), "\u{200B}a");
    }

    /// VT, FF, NEL, LS and PS end a line for the detector (`anomalies::is_line_break`),
    /// and the resolver treated them as ordinary cells: a `CR` after one overwrote the
    /// line above it while `has_anomalies` reported nothing, and a backspace erased the
    /// break itself and joined two lines, which it can never do to an `LF` (Lean model).
    #[test]
    fn every_line_break_the_detector_knows_ends_a_line_here_too() {
        for b in ['\u{B}', '\u{C}', '\u{85}', '\u{2028}', '\u{2029}'] {
            assert_eq!(
                resolve(&format!("abc{b}\rX"), true),
                format!("abc{b}X"),
                "{b:?}"
            );
            assert_eq!(
                resolve(&format!("pay{b}\u{8}pal"), false),
                format!("pay{b}pal"),
                "{b:?}"
            );
        }
        // The LF behaviour both now match.
        assert_eq!(resolve("abc\n\rX", true), "abc\nX");
        assert_eq!(resolve("pay\n\u{8}pal", false), "pay\npal");
    }

    #[test]
    fn a_zero_width_at_column_zero_does_not_move_the_cursor() {
        assert_eq!(resolve("abc\r\u{200B}Y", true), "\u{200B}Ybc");
        assert_eq!(resolve("abc\r\u{0301}Y", true), "\u{0301}Ybc");
        assert_eq!(resolve("abc\rX\u{8}\u{200B}Y", true), "\u{200B}Ybc");
        // A no-cell character at column 0 has no cell for a backspace to erase, with or
        // without a `CR`, and whatever lies to the right: the two inputs below agree, which
        // is what Copilot asked of #1005, and both keep the U+200B, as a terminal does.
        assert_eq!(resolve("\u{200B}\u{8}a", false), "\u{200B}a");
        assert_eq!(resolve("ab\u{8}\u{8}\u{200B}\u{8}", false), "\u{200B}ab");
        assert_eq!(resolve("\u{200B}\u{8}", false), "\u{200B}");
        assert_eq!(resolve("ab\u{8}\u{8}\u{200B}Y", false), "\u{200B}Yb");
    }

    /// The paper's §VI-A construction: one printable character, then BKSP. Each `X` is
    /// overwritten by the letter after its backspace, and the last one by what follows the
    /// word. With nothing after it a terminal still shows the last `X`, and so does this
    /// (#1252). Built with `DEL` it overwrites nothing at all: no display erases on `DEL`.
    #[test]
    fn the_attack_construction_resolves_to_the_clean_word() {
        let attack: String = "paypal".chars().flat_map(|c| [c, 'X', BS]).collect();
        assert_eq!(resolve(&format!("{attack} login"), false), "paypal login");
        assert_eq!(resolve(&attack, false), "paypalX");
        let with_del: String = "paypal".chars().flat_map(|c| [c, 'X', DEL]).collect();
        assert_eq!(resolve(&with_del, false), "pXaXyXpXaXlX");
    }

    /// `DEL` changes neither the line nor the cursor (#1252). The erase it used to do
    /// turned a sentence every reader sees into its opposite.
    #[test]
    fn del_changes_neither_the_line_nor_the_cursor() {
        assert_eq!(
            resolve("do not\u{7F}\u{7F}\u{7F} delete the log", false),
            "do not delete the log"
        );
        assert_eq!(
            resolve("transfer $100\u{7F}\u{7F} to bob", false),
            "transfer $100 to bob"
        );
        assert_eq!(resolve("ab\u{7F}c", false), "abc");
        // After a `CR` it does not move the cursor either: `X` still lands on cell 0.
        assert_eq!(resolve("abc\r\u{7F}X", true), "Xbc");
    }

    /// Rules 1 and 2 (#1252): `BS` moves the cursor and erases nothing; the next character
    /// that takes a cell overwrites the cell under it.
    #[test]
    fn a_backspace_moves_the_cursor_and_erases_nothing() {
        assert_eq!(resolve("abc\u{8}", false), "abc");
        assert_eq!(resolve("abc\u{8}\u{8}X", false), "aXc");
        assert_eq!(resolve("pXY\u{8}\u{8}ay", false), "pay");
        // What a terminal shows, which flips the sentence; the detector reports the control.
        assert_eq!(
            resolve("do not\u{8}\u{8}\u{8} delete the log", false),
            "do  delete the log"
        );
    }

    /// Rule 3 (#1252): a control no display draws takes no cell and does not move the
    /// cursor, after a `BS` and after a `CR` alike. Taken as a cell it overwrote one, and
    /// `strip_control` then removed the control, which brought the erase back. It sits after
    /// the line's last cell, so it never lands inside what the reader sees: `U+001C`–`U+001F`
    /// are whitespace to `canonicalize`, and joined to the cell before the cursor they split
    /// `abc` into `ab c` (review on #1262).
    #[test]
    fn a_control_no_display_draws_takes_no_cell() {
        for ctl in ['\0', '\u{7}', '\u{1B}', '\u{1C}', '\u{1F}', '\u{9B}'] {
            assert_eq!(
                resolve(&format!("abc\u{8}{ctl}"), false),
                format!("abc{ctl}"),
                "{ctl:?}"
            );
            // It does not move the cursor, so what follows still overwrites as on a
            // terminal, and the control goes with the cell it sat after.
            assert_eq!(
                resolve(&format!("abc\u{8}{ctl}def"), false),
                "abdef",
                "{ctl:?}"
            );
        }
        assert_eq!(
            resolve("transfer $100\u{8}\u{8}\u{1C}\u{1C}", false),
            "transfer $100\u{1C}\u{1C}"
        );
        // `U+1160 HANGUL JUNGSEONG FILLER` takes no cell and is whitespace to
        // `canonicalize` too, so it goes where the separators go.
        assert_eq!(resolve("abc\u{8}\u{1160}", false), "abc\u{1160}");
        assert_eq!(resolve("\u{1100}\u{1160}\u{8}", false), "\u{1100}\u{1160}");
        // On an empty line it goes ahead of the line, as a mark does.
        assert_eq!(resolve("\u{8}\0a", false), "\0a");
        // The `CR` branch had the same defect: `abc` + `CR` + `NUL` lost the `a`. And like a
        // `DEL`, the control does not decide whether the `CR` ends its line.
        assert_eq!(resolve("abc\r\0", true), "abc\r\0");
        assert_eq!(resolve("abc\r\0X", true), "Xbc\0");
    }

    /// Invisible format characters and the noncharacters take no cell either (review on
    /// #1262). `U+206A`–`U+206F` and `U+FFF9`–`U+FFFB` render as nothing, and terminals
    /// differ on `U+00AD` and the noncharacters, so the model keeps the cell, as it does
    /// wherever it cannot follow a terminal. As cells they overwrote one and were stripped
    /// later: `transfer $100` + 2×`BS` + 2×`U+206A` came out `transfer $1`.
    #[test]
    fn an_invisible_format_character_or_noncharacter_takes_no_cell() {
        for ch in [
            '\u{AD}',
            '\u{206A}',
            '\u{206F}',
            '\u{FFF9}',
            '\u{FFFB}',
            '\u{FDD0}',
            '\u{FFFE}',
            '\u{10FFFF}',
        ] {
            let out = resolve(&format!("abc\u{8}{ch}"), false);
            assert_eq!(out.replace(ch, ""), "abc", "U+{:04X}", ch as u32);
        }
        assert_eq!(
            resolve("transfer $100\u{8}\u{8}\u{206A}\u{206A}", false).replace('\u{206A}', ""),
            "transfer $100"
        );
    }

    /// Rule 4 (#1252, #1255): a `TAB` overwrites nothing. Past the end of the line the cursor
    /// crosses blank columns to the stop, and the `TAB` is kept to hold them.
    #[test]
    fn a_tab_overwrites_nothing() {
        assert_eq!(resolve("abc\u{8}\tX", false), "abc\tX");
        assert_eq!(resolve("abc\r\tX", true), "abc\tX");
        assert_eq!(resolve("ab\u{8}\u{8}\tc", false), "ab\tc");
    }

    /// Rule 5 (#1252): every other character that takes a cell overwrites, a space included,
    /// as on a terminal.
    #[test]
    fn a_space_and_a_private_use_character_overwrite() {
        assert_eq!(resolve("abc\u{8} d", false), "ab d");
        assert_eq!(resolve("abc\u{8}\u{A0}", false), "ab\u{A0}");
        assert_eq!(resolve("abc\u{8}\u{E000}", false), "ab\u{E000}");
    }

    /// An erase removes the cell before the cursor, not everything after it (#995).
    ///
    /// `truncate(col)` is `pop` only while the cursor sits at the end of the line, which
    /// is every input without a `CR`. Once `cr` has returned the cursor to column 0 the
    /// two part company, and the truncate discards the whole rest of the line — the text
    /// a reader can see, which is the loss #934 refused to risk.
    ///
    /// Since #1252 a backspace takes nothing either; it moves the cursor, and the line after
    /// a `CR` keeps every cell nothing overwrites.
    #[test]
    fn a_backspace_after_a_carriage_return_keeps_the_line() {
        assert_eq!(resolve("abc\rX\u{8}", true), "Xbc");
        assert_eq!(resolve("abc\rXY\u{8}", true), "XYc");
        assert_eq!(resolve("abc\rX\u{8}Y", true), "Ybc");
        // Nothing sits before column 0.
        assert_eq!(resolve("abc\r\u{8}", true), "abc");
        // A `DEL` changes nothing, so the `CR` before it still ends the text, and a `CR`,
        // `DEL`, `LF` is still a `CRLF`.
        assert_eq!(resolve("abc\r\u{7F}", true), "abc\r");
        assert_eq!(resolve("abc\r\u{7F}\nx", true), "abc\r\nx");
    }

    /// A backspace at the end of a line, or a run of them, changes nothing (#1252).
    #[test]
    fn a_backspace_at_the_end_of_a_line_changes_nothing() {
        assert_eq!(resolve("abc\u{8}", false), "abc");
        assert_eq!(resolve("abc\u{8}\u{8}", false), "abc");
        assert_eq!(resolve("\u{8}abc", false), "abc");
        assert_eq!(resolve("ab\nc\u{8}", false), "ab\nc");
    }

    /// An overwrite replaces a cell; it does not shift the ones to its right (#995).
    ///
    /// The distinction is invisible without a `CR` — there is nothing right of the cursor
    /// to shift — and this is the shortest input where the two models part company. A
    /// terminal moves the cursor and leaves the screen alone: `"aa"`, return, overwrite
    /// column 0, erase it, overwrite it again, and both columns are still there. Shifting
    /// answers `"a"`, having eaten a character the reader can still see. `remove` was the
    /// first draft of the fix above and this is why it is not the last.
    #[test]
    fn an_erase_does_not_shift_the_rest_of_the_line() {
        assert_eq!(resolve("aa\ra\u{8}a", true), "aa");
        // Same shape, distinguishable cells.
        assert_eq!(resolve("ab\rX\u{8}Y", true), "Yb");
    }

    /// A trailing `BS` or `DEL` costs no cell (#1252), and #995's invariant follows from it.
    ///
    /// #995 stated that an erase takes one cell and never the rest of the line, which is
    /// what `truncate` broke. Since #1252 neither control erases, so the stronger statement
    /// holds: one more `BS` or `DEL` at the end leaves every text cell where it was.
    ///
    /// Fuzzed over an alphabet of everything the cursor model treats differently, with
    /// idempotence and the no-control-survives rule checked on the same corpus.
    #[test]
    fn a_trailing_backspace_or_delete_costs_no_cell() {
        let alphabet = [
            'a', 'b', 'X', BS, DEL, CR, LF, '\u{301}', '\u{200B}', '\t', '\0',
        ];
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        for _ in 0..200_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let len = 1 + (state % 12) as usize;
            let mut probe = String::new();
            let mut bits = state;
            for _ in 0..len {
                bits = bits.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                probe.push(alphabet[(bits >> 33) as usize % alphabet.len()]);
            }
            // The characters of the alphabet that draw or hold a column. `CR` and `LF` are
            // left out: the cursor model consumes the one and passes the other through.
            let text_cell = |c: char| !matches!(c, BS | DEL | CR | LF | '\u{301}' | '\u{200B}');
            for cr in [false, true] {
                let out = resolve(&probe, cr);
                // Compared as text cells, because a trailing `CR` is a line ending that
                // passes through, while the same `CR` before a `BS` overwrites and is
                // consumed: `abc\r` against `abc\r\u{8}` differ by the `CR` only.
                for erase in [BS, DEL] {
                    let erased = resolve(&format!("{probe}{erase}"), cr);
                    let before: String = out.chars().filter(|&c| text_cell(c)).collect();
                    let after: String = erased.chars().filter(|&c| text_cell(c)).collect();
                    assert_eq!(
                        after, before,
                        "{probe:?} cr={cr}: one {erase:?} changed the cells, {out:?} -> {erased:?}"
                    );
                }
                assert!(
                    !out.contains(BS) && !out.contains(DEL),
                    "{probe:?} cr={cr} left a control in {out:?}"
                );
                assert_eq!(
                    resolve(&out, cr),
                    out,
                    "{probe:?} cr={cr} is not idempotent"
                );
            }
        }
    }

    /// Overwriting stays linear in the length of the line (#995).
    ///
    /// Removing the cell instead of blanking it shifts every cell to its right, which is
    /// free only at the end of a line: an intermediate draft of the fix above did that
    /// and measured 4x per doubling. The budget is loose by three orders of magnitude
    /// against the linear answer and an order of magnitude under the quadratic one, so it
    /// catches the regression without being a stopwatch.
    #[test]
    fn erasing_a_long_line_is_not_quadratic() {
        let n = 40_000;
        let probe = format!("{}\r{}", "a".repeat(n), "X\u{8}".repeat(n));
        let started = std::time::Instant::now();
        let out = resolve(&probe, true);
        let elapsed = started.elapsed();
        // Each `X` overwrites cell 0 and each backspace returns the cursor to it, so what
        // is left is the original line with an `X` in its first cell.
        assert_eq!(out.chars().count(), n, "{:?}", &out[..out.len().min(40)]);
        assert!(out.starts_with("Xa"));
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "{n} erases took {elapsed:?} — the shift is back"
        );
    }

    /// The two branches a stack over code points gets wrong (#937's own first draft): the
    /// cell an overwrite replaces carries its marks and format characters with it.
    #[test]
    fn a_format_character_and_a_mark_occupy_no_cell() {
        assert_eq!(
            resolve("X\u{200B}\u{8}Y", false),
            "Y",
            "ZWSP joins the X's cell"
        );
        assert_eq!(
            resolve("e\u{301}\u{8}a", false),
            "a",
            "the mark joins the e's cell"
        );
        assert_eq!(resolve("ab\u{200B}\u{8}c", false), "ac");
        // And nothing overwrites a cell no later character reaches.
        assert_eq!(resolve("e\u{301}\u{8}", false), "e\u{301}");
    }

    /// A conjoining Hangul vowel or final joins the syllable's cell, so one overwrite takes a
    /// syllable whichever way it is spelled (#1245). `DEL` overwrites nothing (#1252).
    #[test]
    fn a_conjoining_vowel_or_final_joins_its_syllable() {
        for syllable in ["\u{AFFF}", "\u{1101}\u{1170}\u{11B6}", "\u{AFF0}\u{11B6}"] {
            let text = format!("ab{syllable}\u{8}c");
            assert_eq!(resolve(&text, false), "abc", "{text:?}");
            let text = format!("ab{syllable}\u{7F}c");
            assert_eq!(resolve(&text, false), format!("ab{syllable}c"), "{text:?}");
        }
        // Extended-B jamo are conjoining too, and a lone vowel joins whatever is before it.
        assert_eq!(resolve("a\u{1100}\u{D7B0}\u{8}b", false), "ab");
        assert_eq!(resolve("ab\u{1161}\u{8}c", false), "ac");
    }

    /// #1255: an overwrite counts columns, as `anomalies::spaces_to_blank` does. A wide
    /// character takes two, and a character written into either half clears all of it. The
    /// half it does not take is emptied rather than filled with a space, so the resolver
    /// still invents nothing.
    #[test]
    fn an_overwrite_counts_columns_not_characters() {
        // Two spaces clear the first ideograph and leave the second, which starts in column 2.
        assert_eq!(resolve("\u{4E2D}\u{6587}\r  \n", true), "  \u{6587}\n");
        assert_eq!(resolve("\u{1F600}x\r  \n", true), "  x\n");
        assert_eq!(resolve("\u{4E2D}\u{6587}\r \n", true), " \u{6587}\n");
        assert_eq!(resolve("\u{4E2D}\u{6587}\r   \n", true), "   \n");
        // A backspace moves back one column, so two of them reach the left half.
        assert_eq!(resolve("a\u{4E2D}\u{8}\u{8}X", false), "aX");
        assert_eq!(resolve("a\u{4E2D}\u{8}X", false), "aX");
        // One grapheme cluster is one glyph: a ZWJ family is two columns, not six.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(resolve(&format!("{family}\r \n"), true), " \n");
        assert_eq!(resolve(&format!("{family}x\r  \n"), true), "  x\n");
    }

    /// #1255: a `TAB` moves the cursor to the next stop of eight, as `spaces_to_blank`
    /// counts, and draws nothing. Before, it moved to the end of the line, which is the
    /// stop only while the line is shorter than one.
    #[test]
    fn a_tab_moves_to_the_next_stop_of_eight() {
        // Two spaces land in the TAB's blank columns, and the `x` at column 8 still shows.
        assert_eq!(resolve("\tx\r  \n", true), "  \tx\n");
        // A stop inside the line: the `X` overwrites the `i` in column 8.
        assert_eq!(resolve("abcdefghij\r\tX", true), "abcdefghXj");
        assert_eq!(resolve("abcdefghij\u{8}\u{8}\u{8}\tX", false), "abcdefghXj");
    }

    /// #1255: both spellings of a vowel sign take the same columns. Each of these
    /// decomposes to a sign of no width and then another, and measured as spelled the NFD
    /// spelling joined the cell before the cursor where the NFC one took a column (#1254).
    #[test]
    fn both_spellings_of_a_cluster_take_the_same_columns() {
        use unicode_normalization::UnicodeNormalization;
        for cp in [
            0x0CC0, 0x0CC7, 0x0CC8, 0x0CCA, 0x0CCB, 0x1B3B, 0x1B3D, 0x1B43,
        ] {
            let nfc = char::from_u32(cp).unwrap().to_string();
            let nfd: String = nfc.nfd().collect();
            let composed: String = resolve(&format!("ab\u{8}{nfc}"), false).nfc().collect();
            let decomposed: String = resolve(&format!("ab\u{8}{nfd}"), false).nfc().collect();
            assert_eq!(composed, format!("a{nfc}"), "U+{cp:04X}");
            assert_eq!(decomposed, composed, "U+{cp:04X}");
        }
    }

    /// #1255: U+0605 ARABIC NUMBER MARK ABOVE and the other prepended signs take the
    /// columns of the character after them, which is how `crate::width` measures them and
    /// how a terminal draws them. Alone, one has no width and joins the cell before it.
    /// #937 gave each a cell of its own, which split `U+0605` `1` into two cells.
    #[test]
    fn a_prepended_number_sign_takes_the_columns_of_what_follows_it() {
        assert_eq!(resolve("a\u{605}1\u{8}X", false), "aX");
        assert_eq!(resolve("a\u{605}\u{8}X", false), "X");
    }

    #[test]
    fn overstrike_bold_resolves_to_the_letter_every_renderer_shows() {
        assert_eq!(resolve("c\u{8}c", false), "c");
        assert_eq!(resolve("b\u{8}bo\u{8}old", false), "bold");
    }

    #[test]
    fn line_endings_pass_through_whatever_the_cr_flag_says() {
        for cr in [false, true] {
            assert_eq!(
                resolve("line1\r\nline2", cr),
                "line1\r\nline2",
                "CRLF, cr={cr}"
            );
            assert_eq!(
                resolve("trailing\r", cr),
                "trailing\r",
                "CR at EOF, cr={cr}"
            );
            assert_eq!(resolve("a\nb\nc", cr), "a\nb\nc", "LF, cr={cr}");
        }
    }

    /// A `CR` overwrites the line; it does not clear it. `abc\rxy` renders `xyc`.
    #[test]
    fn a_lone_cr_overwrites_only_under_its_flag() {
        assert_eq!(resolve("abc\rxy", false), "abc\rxy", "off by default");
        assert_eq!(resolve("abc\rxy", true), "xyc");
        assert_eq!(resolve("ZZZZZZ\rpaypal", true), "paypal");
        // The classic Mac cost, stated rather than hidden.
        assert_eq!(resolve("line1\rline2", true), "line2");
    }

    #[test]
    fn erasing_past_the_start_of_a_line_stops_there() {
        assert_eq!(resolve("\u{8}\u{8}abc", false), "abc");
        assert_eq!(resolve("a\u{8}\u{8}\u{8}b", false), "b");
    }

    /// `true` means changed, and a `CR` this step passes through is not a change.
    ///
    /// Caught in review on #941: the pre-check fires on any `CR` under `cr`, so a
    /// `CRLF`-only string entered the scan, was rebuilt byte-identically, and was reported
    /// as changed — an allocation the caller did not need, and a contract the docstring
    /// did not keep.
    #[test]
    fn a_cr_that_passes_through_is_not_a_change() {
        let mut out = String::new();
        for s in [
            "line1\r\nline2",
            "trailing\r",
            "a\r\nb\r\nc",
            "no cr at all",
        ] {
            assert!(
                !resolve_deletions_into(s, true, &mut out),
                "{s:?} under cr=true"
            );
            assert!(
                !resolve_deletions_into(s, false, &mut out),
                "{s:?} under cr=false"
            );
        }
        // ...while a CR that really overwrites still reports true.
        assert!(resolve_deletions_into("abc\rxy", true, &mut out));
    }

    /// The borrow signal must be exact.
    #[test]
    fn text_with_no_erasing_control_is_left_alone() {
        let mut out = String::new();
        for s in ["paypal", "", "caf\u{e9}", "line1\r\nline2", "\u{1F3F4}"] {
            assert!(!resolve_deletions_into(s, false, &mut out), "{s:?}");
        }
        // A CR is only interesting under the flag.
        assert!(!resolve_deletions_into("a\rb", false, &mut out));
        assert!(resolve_deletions_into("a\rb", true, &mut out));
    }

    #[test]
    fn it_is_idempotent() {
        let probes = [
            "paypal",
            "p\u{8}X",
            "X\u{200B}\u{8}",
            "abc\rxy",
            "line1\r\nline2",
            "e\u{301}\u{8}",
            "c\u{8}c",
            "abc\u{8}\0",
            "abc\u{8}\tX",
            "do not\u{7F}\u{7F} x",
            "abc\r\0",
        ];
        for cr in [false, true] {
            for p in probes {
                let once = resolve(p, cr);
                assert_eq!(resolve(&once, cr), once, "{p:?} cr={cr}");
            }
        }
    }
}
