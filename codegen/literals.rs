//! Rust literals for the generated tables, spelled the same on every toolchain.
//!
//! `Debug` decides between writing a character raw and writing it as a `\u{..}` escape by
//! asking the compiling toolchain's Unicode tables whether it is printable, so a character
//! newer than the toolchain comes out escaped. `phf_codegen` writes table keys with
//! `Debug`, and rustc 1.88 and a current stable wrote the same tables as different source
//! (#1380). The rule here reads no Unicode property: ASCII as `Debug` writes it, whose
//! escapes are fixed in the standard library, and every other character as `\u{..}`. That
//! also keeps a bidi control out of the source raw, where it would trip the
//! `text_direction_codepoint_in_literal` lint.

use std::fmt::Write as _;

/// A `char` literal, quotes included.
pub(crate) fn char_literal(c: char) -> String {
    if c.is_ascii() {
        format!("{c:?}")
    } else {
        format!("'\\u{{{:x}}}'", u32::from(c))
    }
}

/// A `&str` literal, quotes included. An all-ASCII string comes out as `Debug` writes it.
pub(crate) fn str_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            // `Debug` for `str` leaves an apostrophe alone; `char::escape_debug` does not.
            '\'' => out.push(c),
            _ if c.is_ascii() => out.extend(c.escape_debug()),
            _ => write!(out, "\\u{{{:x}}}", u32::from(c)).unwrap(),
        }
    }
    out.push('"');
    out
}
