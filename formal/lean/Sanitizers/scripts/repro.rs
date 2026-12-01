// Reproduces the findings of README.md on the Rust core (Layer 2 API), independent of
// any built wheel. Not built by lake. To run: make a scratch crate whose Cargo.toml has
// `disarm = { path = "<repository root>" }` and an empty `[workspace]`, copy this file to
// its `src/main.rs`, and `cargo run`. Labels match `repro.py`, which says, per finding,
// whether it still reproduces.
//
// Only two refusals are the fix a finding asks for, and they print as `refused (<code>)`:
// `invalid_filename_separator` for the separators of Finding 2, and `lossy_decode` from
// `strict=true` for Finding 14. Any other error prints as `UNEXPECTED Err(...)`.

use disarm::api::{self, Platform};

/// The output, or the error: `refused` when its code is `expected`, `UNEXPECTED` otherwise.
fn show<T: std::fmt::Debug>(r: Result<T, disarm::Error>, expected: Option<&str>) -> String {
    match r {
        Ok(o) => format!("{o:?}"),
        Err(e) if Some(e.code()) == expected => format!("refused ({}): {e}", e.code()),
        Err(e) => format!("UNEXPECTED Err({}: {e})", e.code()),
    }
}

fn sf(t: &str, sep: &str, ml: usize, pe: bool) -> Result<String, disarm::Error> {
    api::sanitize_filename(t, sep, ml, Platform::Universal, None, pe)
}

/// The output and the output of a second call on it. No refusal is expected.
fn twice(t: &str, sep: &str, ml: usize, pe: bool) -> String {
    match sf(t, sep, ml, pe) {
        Ok(o) => format!("{:?} -> {}", o, show(sf(&o, sep, ml, pe), None)),
        Err(e) => show::<String>(Err(e), None),
    }
}

fn main() {
    // Finding 1
    for t in ["_.con", "*.con", "/.nul", "../.con", "?.aux", "\u{200b}.com1"] {
        println!("F1 {:?} -> {}", t, twice(t, "_", 255, true));
    }
    let o = api::sanitize_filename("*.NUL", "_", 255, Platform::Windows, None, true);
    println!("F1 windows {}", show(o, None));
    // Finding 2
    let sep_refused = Some("invalid_filename_separator");
    println!("F2 {}", show(sf("con _", " ", 4, false), None));
    println!("F2 {}", show(sf("AUX .txt", " ", 255, false), None));
    println!("F2 {}", show(sf("../etc/passwd", "/", 255, true), sep_refused));
    println!("F2 {}", show(sf("a b", "\0", 255, true), sep_refused));
    // Finding 3
    for (t, ml, pe) in [("_.x.*", 255, true), ("ab_cd", 3, false), ("a.bcd.txt", 6, true), ("a. .b", 255, false)] {
        let sep = if t == "a. .b" { "" } else { "_" };
        println!("F3 {:?} -> {}", t, twice(t, sep, ml, pe));
    }
    // Findings 14 and 15
    let d = api::decode_to_utf8(&[0xFE, 0xFF, 0, b'A'], Some("utf-8"), 0.0, true)
        .map(|d| (d.text, d.had_errors));
    println!("F14 {}", show(d, Some("lossy_decode")));
    println!("F15 {}", show(sf("%\u{ff05}\u{ff12}\u{ff25}\u{ff05}\u{ff12}\u{ff25}\u{ff05}\u{ff12}\u{ff26}etc.txt", "_", 255, true), None));
    // Hostname
    for h in ["e\u{ad}vil.com", "e\u{115f}vil.com", "e\u{34f}vil.com", "e\u{180b}vil.com"] {
        let a = api::is_suspicious_hostname(h);
        println!("F12 {:?} suspicious={} invisible={} canonical={:?}", h, a.suspicious, a.has_invisible, a.canonical);
    }
}
