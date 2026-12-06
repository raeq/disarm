//! magnus bindings exposing the pure-Rust `disarm` core as the Ruby `Disarm`
//! module (#45). Every method is a thin wrapper over `disarm_core::api`, so the
//! security/transform behaviour is defined once in the core and inherited here.
//!
//! This file is deliberately the *raw* shim: positional arguments, string scheme
//! / target tokens, and standard Ruby exceptions. The idiomatic Ruby surface —
//! keyword arguments, symbol tokens, defaults, the `Disarm::Error` hierarchy, and
//! the single `transliterate(text, scheme:)` entrypoint — is a thin pure-Ruby
//! layer in `lib/disarm.rb` that forwards to the `_`-prefixed methods defined
//! here (#357). Keeping the native side raw avoids fighting magnus's fixed-arity
//! `function!` over keyword handling.
//!
//! Targets magnus 0.8 (Ruby >= 3.1). Build via rake-compiler / rb-sys, not
//! `cargo build` directly (it needs the Ruby headers rb-sys configures).

// S-4: this shim is an FFI boundary that must never panic across into Ruby. Lock
// that in structurally with the no-panic restriction lints (caught by the binding's
// clippy gate). The handful of `Ruby::get().expect(...)` calls are GVL invariants
// (a Ruby callback always holds the GVL) and carry a local `#[allow]` with that
// justification; everything else must return a magnus `Error`, never panic.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented
    )
)]

use std::collections::HashSet;

use disarm_core::api;
use magnus::encoding::EncodingCapable;
use magnus::{
    function, kwargs, method, prelude::*, Error, ExceptionClass, RHash, RModule, RString, Ruby,
};

/// Map a `disarm` error onto the closest standard Ruby exception:
/// `InvalidArgument` → `ArgumentError`, everything else → `RuntimeError`. The
/// pure-Ruby layer (`lib/disarm.rb`) rescues these and re-raises them as
/// `Disarm::InvalidArgument` / `Disarm::Error` so consumers can `rescue
/// Disarm::Error` (#357); raising the built-ins here keeps the native side free
/// of any dependency on Ruby-defined classes existing at call time.
///
/// Named `map_err` (not `raise`) to signal it constructs a magnus `Error` value
/// rather than raising immediately — mirrors the Node shim's convention.
fn map_err(e: &disarm_core::Error) -> Error {
    // magnus 0.8 moved the exception-class constructors onto the `Ruby` handle
    // (Ractor-safety). map_err is only ever called from inside a Ruby method
    // callback, so the GVL is held and `Ruby::get()` cannot fail — a justified
    // exception to the no-panic gate above.
    #[allow(clippy::expect_used)]
    let ruby = Ruby::get().expect("map_err must run while holding the Ruby GVL");
    let class = match e.kind() {
        disarm_core::ErrorKind::InvalidArgument => ruby.exception_arg_error(),
        _ => ruby.exception_runtime_error(),
    };
    Error::new(class, e.to_string())
}

/// The message a caught panic carries, when `panic!` was given one.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no message")
}

/// Run a method's body, and turn a panic in it into `Disarm::Error`, a `StandardError`.
/// magnus would raise Ruby's `fatal` instead, which no `rescue` catches, so the process
/// would exit. Every method's body runs inside one. `Disarm::Error` is defined by
/// `lib/disarm.rb`; if it is absent, the panic is a `RuntimeError`.
fn guard<T>(body: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).unwrap_or_else(|payload| {
        // As in `map_err`: a method body runs while holding the GVL.
        #[allow(clippy::expect_used)]
        let ruby = Ruby::get().expect("a method body must run while holding the Ruby GVL");
        let class = ruby
            .class_object()
            .const_get::<_, RModule>("Disarm")
            .and_then(|module| module.const_get::<_, ExceptionClass>("Error"))
            .unwrap_or_else(|_| ruby.exception_runtime_error());
        Err(Error::new(
            class,
            format!("disarm panicked: {}", panic_message(&*payload)),
        ))
    })
}

/// [`guard`] for a body that cannot fail.
fn guard_ok<T>(body: impl FnOnce() -> T) -> Result<T, Error> {
    guard(|| Ok(body()))
}

// ── Malformed-Unicode boundary (#469 / #472) ──────────────────────────────────
//
// Ruby has no "lone surrogate" scalar; the equivalent malformed input is a String
// tagged UTF-8 whose bytes are not valid UTF-8 — typically WTF-8, where a surrogate
// code point is the (forbidden) 3-byte sequence `ED A0–BF 80–BF`. magnus's
// `String` conversion validates UTF-8 and raises `EncodingError` on such bytes, so
// every entrypoint would reject it. [`Wtf8Text`] takes the raw `RString` bytes
// *before* that validation and brings them to the same WTF-8 → UTF-8 contract the
// Python and Node bindings honor: a well-formed high+low pair recombines into its
// astral scalar, and each genuinely lone surrogate code unit (or non-decodable byte)
// becomes exactly one `U+FFFD`. Valid UTF-8 skips the WTF-8 decoder via a `from_utf8`
// check (it still allocates the owned `String` magnus would have).

/// Decode WTF-8 bytes to valid UTF-8: recombine surrogate pairs into astral scalars,
/// map each lone surrogate — and any byte that is not part of a valid WTF-8 sequence —
/// to one `U+FFFD`. (Per code unit, not Ruby's per-byte `String#scrub`.)
fn wtf8_to_utf8(bytes: &[u8]) -> String {
    // A continuation byte (`10xx_xxxx`); its low 6 bits, or `None` if absent/not a
    // continuation. Slice access is via `get` so the binding's no-panic gate holds.
    #[inline]
    fn cont(b: Option<&u8>) -> Option<u32> {
        b.filter(|&&x| x & 0xC0 == 0x80)
            .map(|&x| u32::from(x & 0x3F))
    }
    // Pass 1: decode to code points, allowing surrogate scalars. A byte that does not
    // begin a *valid* 1–4 byte WTF-8 sequence — including an overlong encoding (e.g. the
    // 2-byte `C0 AF` for `/`) or an out-of-range 4-byte lead (`F5..F7`, > U+10FFFF) —
    // yields one U+FFFD and advances by a single byte, so the following bytes are
    // re-examined individually rather than swallowed.
    let mut cps: Vec<u32> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let c1 = cont(bytes.get(i + 1));
        let c2 = cont(bytes.get(i + 2));
        let c3 = cont(bytes.get(i + 3));
        let (cp, len) = if b < 0x80 {
            (u32::from(b), 1)
        } else if let (0b110, Some(x1)) = (b >> 5, c1) {
            let cp = (u32::from(b & 0x1F) << 6) | x1;
            // reject overlong (a 2-byte form for < U+0080 — lead C0/C1).
            if cp >= 0x80 {
                (cp, 2)
            } else {
                (0xFFFD, 1)
            }
        } else if let (0b1110, Some(x1), Some(x2)) = (b >> 4, c1, c2) {
            let cp = (u32::from(b & 0x0F) << 12) | (x1 << 6) | x2;
            // reject overlong (< U+0800); surrogates U+D800..U+DFFF are valid WTF-8.
            if cp >= 0x800 {
                (cp, 3)
            } else {
                (0xFFFD, 1)
            }
        } else if let (0b11110, Some(x1), Some(x2), Some(x3)) = (b >> 3, c1, c2, c3) {
            let cp = (u32::from(b & 0x07) << 18) | (x1 << 12) | (x2 << 6) | x3;
            // reject overlong (< U+10000) and out-of-range (> U+10FFFF — lead F5..F7).
            if (0x1_0000..=0x10_FFFF).contains(&cp) {
                (cp, 4)
            } else {
                (0xFFFD, 1)
            }
        } else {
            (0xFFFD, 1)
        };
        cps.push(cp);
        i += len;
    }
    // Pass 2: recombine high+low surrogate pairs into the astral scalar; a lone
    // surrogate becomes one U+FFFD.
    let mut out = String::with_capacity(bytes.len());
    let mut j = 0;
    while let Some(&cp) = cps.get(j) {
        let low = cps
            .get(j + 1)
            .copied()
            .filter(|n| (0xDC00..=0xDFFF).contains(n));
        if let (true, Some(lo)) = ((0xD800..=0xDBFF).contains(&cp), low) {
            let astral = 0x1_0000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
            out.push(char::from_u32(astral).unwrap_or('\u{FFFD}'));
            j += 2;
        } else {
            out.push(char::from_u32(cp).unwrap_or('\u{FFFD}')); // surrogate -> None -> U+FFFD
            j += 1;
        }
    }
    out
}

/// A text argument decoded at the boundary by the encoding the String declares (#472,
/// and R1 of `formal/bindings`). Used in place of `String` for every text parameter;
/// `Deref<Target = str>` lets the existing `&text` call sites reach the core unchanged.
///
/// The contract, per `String#encoding`:
///
/// - **UTF-8**: the bytes as they are, with the WTF-8 scrub above for malformed input: a
///   well-formed surrogate pair recombines, each lone surrogate or undecodable byte is
///   one `U+FFFD`.
/// - **US-ASCII**: the bytes as they are; a byte above `0x7F` is not US-ASCII and is one
///   `U+FFFD`.
/// - **ASCII-8BIT (BINARY)**: bytes with no declared encoding, read as UTF-8 under the
///   same scrub as a UTF-8 String. `File.binread` and socket reads return BINARY for
///   what is usually UTF-8, and the C ABI reads its bytes the same way (#1020).
/// - **Any other encoding** (ISO-8859-1, Windows-1251, Shift_JIS, UTF-16LE, ...):
///   transcoded to UTF-8 by Ruby's own `String#encode`, each invalid or unmappable
///   sequence becoming one `U+FFFD`. An encoding Ruby cannot convert from at all (a
///   dummy such as UTF-7) raises `Encoding::ConverterNotFoundError`, which the Ruby
///   layer reports as `Disarm::InvalidArgument`.
///
/// Until R1 every String's bytes were read as UTF-8 whatever it declared, so an
/// ISO-8859-1 `"caf\xE9"` transliterated to `"caf[?]"` and a Windows-1251 word to a row
/// of `[?]`, while the plain `String` parameters of the same functions, which magnus
/// converts, read the same bytes correctly.
struct Wtf8Text(String);

impl std::ops::Deref for Wtf8Text {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl magnus::TryConvert for Wtf8Text {
    fn try_convert(val: magnus::Value) -> Result<Self, Error> {
        let s = RString::try_convert(val)?;
        // GVL invariant: argument conversion runs inside a Ruby method callback.
        #[allow(clippy::expect_used)]
        let ruby = Ruby::get().expect("argument conversion runs while holding the Ruby GVL");
        let encoding = s.enc_get();
        let usascii = encoding == ruby.usascii_encindex();
        let s =
            if encoding == ruby.utf8_encindex() || usascii || encoding == ruby.ascii8bit_encindex()
            {
                s
            } else {
                let options = kwargs!(
                    &ruby,
                    "invalid" => ruby.to_symbol("replace"),
                    "undef" => ruby.to_symbol("replace"),
                    "replace" => "\u{FFFD}"
                );
                s.funcall::<_, _, RString>("encode", (ruby.utf8_encoding(), options))?
            };
        // SAFETY: the bytes are copied out immediately; no Ruby API runs between
        // `as_slice` and `to_vec`, so the string cannot be moved or collected.
        let bytes = unsafe { s.as_slice().to_vec() };
        let decoded = match std::str::from_utf8(&bytes) {
            Ok(valid) if !usascii || valid.is_ascii() => valid.to_owned(),
            // A US-ASCII String carrying a byte above 0x7F: each such byte is invalid in
            // the encoding the String declares, and is one U+FFFD.
            _ if usascii => bytes
                .iter()
                .map(|&b| {
                    if b.is_ascii() {
                        char::from(b)
                    } else {
                        '\u{FFFD}'
                    }
                })
                .collect(),
            _ => wtf8_to_utf8(&bytes),
        };
        Ok(Wtf8Text(decoded))
    }
}

// ── Transliteration ───────────────────────────────────────────────────────────

/// `Disarm._panic_probe` — panics. A test-only entry point: `scripts/measure_binding_panics.py` calls it to
/// measure what this binding turns a Rust panic into. It exists only in a build made
/// with `RUSTFLAGS="--cfg disarm_panic_probe"`, which no release build sets.
#[cfg(disarm_panic_probe)]
#[allow(clippy::panic)]
fn panic_probe() -> Result<String, Error> {
    guard_ok(|| panic!("disarm panic probe"))
}

/// `Disarm._transliterate(text)` — Unicode → ASCII with the default scheme, after the
/// registered replacements (the common case; keeps the core's borrow-on-no-op fast path).
fn transliterate(text: Wtf8Text) -> Result<String, Error> {
    guard(|| {
        api::transliterate(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// `Disarm._transliterate_opts(text, "default" | "strict_iso9" | "gost7034", lang)`
/// — a scheme and/or a language profile via the core's `Transliterate` builder.
/// `lang` is `nil` (no profile) or a code like `"uk"` (Київ → Kyiv); it composes
/// with the scheme. The idiomatic layer routes the bare-default/no-lang case to
/// `_transliterate` so this is only hit when at least one option is set.
fn transliterate_opts(
    text: Wtf8Text,
    scheme: String,
    lang: Option<String>,
) -> Result<String, Error> {
    guard(|| {
        // `try_run` rejects an unknown `lang` (B2) and applies registered replacements.
        transliterate_builder(&scheme, lang)?
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// The core's `Transliterate` builder for a scheme token and an optional `lang`; the
/// `lang` is checked when the builder runs.
fn transliterate_builder(scheme: &str, lang: Option<String>) -> Result<api::Transliterate, Error> {
    let mut builder = api::Transliterate::new();
    if scheme != "default" {
        let scheme: api::Scheme = scheme.parse().map_err(|e| map_err(&e))?;
        builder = builder.scheme(scheme);
    }
    if let Some(lang) = lang {
        builder = builder.lang(lang);
    }
    Ok(builder)
}

// ── Confusables (TR39) ────────────────────────────────────────────────────────

/// `Disarm._normalize_confusables(text, "latin" | "cyrillic" | "arabic" | "hebrew")`.
fn normalize_confusables(
    text: Wtf8Text,
    target: String,
    digit_policy: String,
) -> Result<String, Error> {
    guard(|| {
        let target: api::TargetScript = target.parse().map_err(|e| map_err(&e))?;
        let digit_policy: api::DigitPolicy = digit_policy.parse().map_err(|e| map_err(&e))?;
        api::NormalizeConfusables::new()
            .target(target)
            .digit_policy(digit_policy)
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// The `digit_policy` token every key builder takes (#896): parsed once, at the boundary.
fn parse_policy(digit_policy: &str) -> Result<api::DigitPolicy, Error> {
    digit_policy.parse().map_err(|e| map_err(&e))
}

/// `Disarm._is_canonical?(text, preset)` — already its own canonical form (#730).
fn is_canonical(text: Wtf8Text, preset: String) -> Result<bool, Error> {
    guard(|| {
        let preset: api::Preset = preset.parse().map_err(|e| map_err(&e))?;
        api::IsCanonical::new()
            .preset(preset)
            .try_run(&text)
            .map_err(|e| map_err(&e))
    })
}

/// `Disarm._confusable?(text, "latin" | "cyrillic" | "arabic" | "hebrew")`.
fn is_confusable(text: Wtf8Text, target: String) -> Result<bool, Error> {
    guard(|| {
        let target: api::TargetScript = target.parse().map_err(|e| map_err(&e))?;
        Ok(api::is_confusable(&text, target))
    })
}

/// `Disarm._unmapped_confusables(target)` — every upstream confusable source the
/// bundled table does not fold (#563).
fn unmapped_confusables(target: String) -> Result<Vec<String>, Error> {
    guard(|| {
        let target: api::TargetScript = target.parse().map_err(|e| map_err(&e))?;
        Ok(api::unmapped_confusables(target)
            .into_iter()
            .map(String::from)
            .collect())
    })
}

/// `Disarm._find_unmapped_confusables(text, target)` — unfolded confusable sources in
/// `text`, as `[char, byte_offset]` pairs (the Ruby layer maps these to
/// `{ char:, offset: }` hashes, matching `find_untranslatable`).
fn find_unmapped_confusables(
    text: Wtf8Text,
    target: String,
) -> Result<Vec<(String, usize)>, Error> {
    guard(|| {
        let target: api::TargetScript = target.parse().map_err(|e| map_err(&e))?;
        Ok(api::find_unmapped_confusables(&text, target)
            .into_iter()
            .map(|u| (u.ch.to_string(), u.offset))
            .collect())
    })
}

// ── Canonicalization primitives ───────────────────────────────────────────────

fn strip_accents(text: Wtf8Text) -> Result<String, Error> {
    guard_ok(|| api::strip_accents(&text).into_owned())
}

fn fold_case(text: Wtf8Text) -> Result<String, Error> {
    guard_ok(|| api::fold_case(&text).into_owned())
}

/// `Disarm._is_case_fold_stable?(text)` — whether case folding and simple
/// lowercasing agree, so the value is a stable identity key (#619).
fn is_case_fold_stable(text: Wtf8Text) -> Result<bool, Error> {
    guard_ok(|| api::is_case_fold_stable(&text))
}

/// `Disarm._find_key_collisions(values, key, lang)` — which values share an
/// identity key (#620), as the tuple list `lib/disarm.rb` maps to named hashes.
/// Same rationale as `AnomalyReportTuple`: a tuple beats registering a Ruby class
/// for an internal boundary.
type KeyCollisionTuple = (String, Vec<String>, Vec<usize>);

fn find_key_collisions(
    values: Vec<String>,
    key: String,
    lang: Option<String>,
) -> Result<Vec<KeyCollisionTuple>, Error> {
    guard(|| {
        let key: api::KeyForm = key.parse().map_err(|e| map_err(&e))?;
        Ok(api::find_key_collisions(&values, key, lang.as_deref())
            .map_err(|e| map_err(&e))?
            .into_iter()
            .map(|c| (c.key, c.values, c.indices))
            .collect())
    })
}

/// `Disarm._replace_emoji(text, replacement)` — every emoji replaced, verbatim (#972).
fn replace_emoji(text: Wtf8Text, replacement: String) -> Result<String, Error> {
    guard_ok(|| api::replace_emoji(&text, &replacement))
}

/// `Disarm._demojize(text, strip_modifiers)`. An emoji CLDR cannot name becomes `[?]`,
/// as in every binding.
fn demojize(text: Wtf8Text, strip_modifiers: bool) -> Result<String, Error> {
    guard_ok(|| {
        api::Demojize::new()
            .strip_modifiers(strip_modifiers)
            .run(&text)
    })
}

// ── Security presets (fallible) ───────────────────────────────────────────────

/// Strip the non-interchange and invisible classes while KEEPING the script (#698).
///
/// The seven universal `strip*` primitives cannot be composed into this, and the
/// difference runs in both directions. `strip_format` is *less* destructive where
/// rendering matters — it preserves the Private Use Area for icon fonts and keeps the
/// VS15/VS16 presentation selectors after a base (`RENDERING_STRIP`), both of which the
/// naive chain deletes — and *more* destructive with whitespace, because it ends in
/// `CollapseWs` and folds TAB/LF to a space where the primitives leave them. The policy
/// itself is a private constant, so a caller on this binding could not express it at all.
///
/// Unlike `canonicalize` it does NOT fold confusables, so non-Latin text keeps its script
/// — the point of the preset.
fn canonicalize_strict(text: Wtf8Text, digit_policy: String) -> Result<String, Error> {
    guard(|| {
        api::CanonicalizeStrict::new()
            .digit_policy(parse_policy(&digit_policy)?)
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

fn strip_format(text: Wtf8Text) -> Result<String, Error> {
    guard_ok(|| api::strip_format(&text).into_owned())
}

fn strip_obfuscation(text: Wtf8Text, digit_policy: String) -> Result<String, Error> {
    guard(|| {
        api::StripObfuscation::new()
            .digit_policy(parse_policy(&digit_policy)?)
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

fn canonicalize(text: Wtf8Text, digit_policy: String) -> Result<String, Error> {
    guard(|| {
        api::Canonicalize::new()
            .digit_policy(parse_policy(&digit_policy)?)
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// `Disarm._search_key(text, lang)` — case/accent/script-insensitive lookup key.
/// `lang` is `nil` (no profile) or a code like `"ru"`. Fails on an unknown `lang`.
fn search_key(text: Wtf8Text, lang: Option<String>, digit_policy: String) -> Result<String, Error> {
    guard(|| {
        let mut key = api::SearchKey::new().digit_policy(parse_policy(&digit_policy)?);
        if let Some(lang) = lang {
            key = key.lang(lang);
        }
        key.try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// `Disarm._sort_key(text, lang)` — collation sort key (preserves base accented
/// characters for correct ordering). Fails on an unknown `lang`.
fn sort_key(text: Wtf8Text, lang: Option<String>, digit_policy: String) -> Result<String, Error> {
    guard(|| {
        let mut key = api::SortKey::new().digit_policy(parse_policy(&digit_policy)?);
        if let Some(lang) = lang {
            key = key.lang(lang);
        }
        key.try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// `Disarm._catalog_key(text, lang, strict_iso9)` — catalog deduplication key.
/// `strict_iso9` selects the ISO 9:1995 Cyrillic scheme. Fails on an unknown `lang`.
fn catalog_key(
    text: Wtf8Text,
    lang: Option<String>,
    strict_iso9: bool,
    digit_policy: String,
) -> Result<String, Error> {
    guard(|| {
        let scheme = if strict_iso9 {
            api::Scheme::StrictIso9
        } else {
            api::Scheme::Default
        };
        let mut key = api::CatalogKey::new()
            .scheme(scheme)
            .digit_policy(parse_policy(&digit_policy)?);
        if let Some(lang) = lang {
            key = key.lang(lang);
        }
        key.try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// `Disarm._skeleton_key(text, digit_policy)` — the TR39 identifier skeleton plus the two
/// prototype classes disarm's table keeps apart (#650). A spoof key: never for display.
fn skeleton_key(text: Wtf8Text, digit_policy: String) -> Result<String, Error> {
    guard(|| {
        api::skeleton_key(&text, parse_policy(&digit_policy)?)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

/// `Disarm._edit_distance(a, b)` — Levenshtein distance in characters (#894).
fn edit_distance(a: Wtf8Text, b: Wtf8Text) -> Result<usize, Error> {
    guard_ok(|| api::edit_distance(&a, &b))
}

/// `Disarm._nearest_match(value, candidates, max_distance)` — the closest candidate and
/// its distance as a `(value, distance)` tuple, or `nil` beyond `max_distance` (#894).
/// The Ruby layer maps the tuple to a `{ value:, distance: }` hash.
fn nearest_match(
    value: Wtf8Text,
    candidates: Vec<String>,
    max_distance: usize,
) -> Result<Option<(String, usize)>, Error> {
    guard_ok(|| {
        api::nearest_match(&value, candidates.iter().map(String::as_str), max_distance)
            .map(|m| (m.value, m.distance))
    })
}

/// `Disarm._suspicious_hostname?(host)` — flags mixed-script / confusable IDN
/// spoofs. A false result asserts nothing was *found*, not that the host is safe.
fn suspicious_hostname(host: Wtf8Text) -> Result<bool, Error> {
    guard_ok(|| api::is_suspicious_hostname(&host))
}

/// The full `HostnameAnalysis` (#549) flattened into the tuple shape `lib/disarm.rb`
/// maps to a named hash — same rationale as `AnomalyReportTuple` (avoid registering
/// a Ruby class for an internal boundary). magnus converts the nested
/// `Vec<Vec<String>>` and the `Vec<bool>` to nested Ruby arrays automatically.
///
/// The last two fields are a nested pair rather than two more top-level ones: magnus
/// implements `IntoValue` for tuples up to arity 12 (`r_array.rs`, `seq!(N in 0..12)`),
/// and `compat_fold` (#709) was the thirteenth. Ruby destructures the pair in the same
/// statement, so the hash `analyze_hostname` returns is unchanged. A fourteenth field
/// should register a class or build an `RArray` rather than nest again.
#[allow(clippy::type_complexity)]
type HostnameAnalysisTuple = (
    bool,             // suspicious
    Vec<String>,      // scripts
    bool,             // mixed_script
    bool,             // has_confusables
    bool,             // bidi_conflict
    bool,             // bidi_control
    bool,             // has_invisible
    bool,             // compat_fold (#709)
    bool,             // cross_label_script
    Vec<Vec<String>>, // label_scripts
    bool,             // whole_script_confusable
    // Nested to stay inside magnus's arity-12 ceiling; see the doc comment above.
    (
        Vec<bool>, // label_whole_script_confusable
        String,    // canonical
    ),
);

/// `Disarm._analyze_hostname(host)` — the full analysis behind the
/// `suspicious_hostname?` predicate, as the tuple the Ruby layer maps to a hash.
fn analyze_hostname(host: Wtf8Text, contractions: bool) -> Result<HostnameAnalysisTuple, Error> {
    guard_ok(|| {
        let a = api::AnalyzeHostname::new()
            .contractions(contractions)
            .run(&host);
        (
            a.suspicious,
            a.scripts,
            a.mixed_script,
            a.has_confusables,
            a.bidi_conflict,
            a.bidi_control,
            a.has_invisible,
            a.compat_fold,
            a.cross_label_script,
            a.label_scripts,
            a.whole_script_confusable,
            (a.label_whole_script_confusable, a.canonical),
        )
    })
}

// ── Normalization (#375) ──────────────────────────────────────────────────────

/// `Disarm._normalize(text, "NFC" | "NFD" | "NFKC" | "NFKD")`. The idiomatic
/// layer upcases its `form:` symbol/string before forwarding.
fn normalize(text: Wtf8Text, form: String) -> Result<String, Error> {
    guard(|| {
        let form: api::NormalizationForm = form.parse().map_err(|e| map_err(&e))?;
        Ok(api::normalize(&text, form))
    })
}

/// `Disarm._normalized?(text, form)`.
fn is_normalized(text: Wtf8Text, form: String) -> Result<bool, Error> {
    guard(|| {
        let form: api::NormalizationForm = form.parse().map_err(|e| map_err(&e))?;
        Ok(api::is_normalized(&text, form))
    })
}

// ── Text cleaning (#375) ──────────────────────────────────────────────────────

/// `Disarm._collapse_whitespace(text)` — fold whitespace only (#433).
fn collapse_whitespace(text: Wtf8Text) -> Result<String, Error> {
    guard_ok(|| api::collapse_whitespace(&text))
}

/// `Disarm._strip_control_chars(text)` — remove C0/C1 controls (except tab/newline).
fn strip_control_chars(text: Wtf8Text) -> Result<String, Error> {
    guard_ok(|| api::strip_control_chars(&text))
}

/// `Disarm._strip_zero_width_chars(text)` — remove ZWSP/ZWNJ/ZWJ/word-joiner.
fn strip_zero_width_chars(text: Wtf8Text) -> Result<String, Error> {
    guard_ok(|| api::strip_zero_width_chars(&text))
}

/// `Disarm._strip_bidi(text)` — remove Unicode bidirectional control characters.
fn strip_bidi(text: Wtf8Text) -> Result<String, Error> {
    guard_ok(|| api::strip_bidi(&text))
}

/// `Disarm._strip_tags(text)` — strip the Unicode Tags block, keeping emoji flags (#413).
fn strip_tags(text: Wtf8Text) -> Result<String, Error> {
    guard_ok(|| api::strip_tags(&text))
}

/// `Disarm._strip_variation_selectors(text)` — strip every variation selector (#413).
fn strip_variation_selectors(text: Wtf8Text) -> Result<String, Error> {
    guard_ok(|| api::strip_variation_selectors(&text))
}

/// `Disarm._strip_noncharacters(text)` — strip every Unicode noncharacter (#413).
fn strip_noncharacters(text: Wtf8Text) -> Result<String, Error> {
    guard_ok(|| api::strip_noncharacters(&text))
}

/// `Disarm._strip_pua(text)` — strip every Private Use Area code point (#413).
fn strip_pua(text: Wtf8Text) -> Result<String, Error> {
    guard_ok(|| api::strip_pua(&text))
}

/// `Disarm._strip_zalgo(text, max_marks)` — cap combining marks per base.
fn strip_zalgo(text: Wtf8Text, max_marks: usize) -> Result<String, Error> {
    guard_ok(|| api::strip_zalgo(&text, max_marks))
}

/// `Disarm._zalgo?(text, threshold)` — any base carrying > threshold marks.
fn is_zalgo(text: Wtf8Text, threshold: usize) -> Result<bool, Error> {
    guard_ok(|| api::is_zalgo(&text, threshold))
}

// ── Grapheme clusters (#375) ──────────────────────────────────────────────────

/// `Disarm._grapheme_len(text)` — count of user-perceived characters.
fn grapheme_len(text: Wtf8Text) -> Result<usize, Error> {
    guard_ok(|| api::grapheme_len(&text))
}

/// `Disarm._grapheme_split(text)` — split into grapheme-cluster strings.
fn grapheme_split(text: Wtf8Text) -> Result<Vec<String>, Error> {
    guard_ok(|| api::grapheme_split(&text))
}

/// `Disarm._grapheme_truncate(text, max_graphemes)` — truncate by graphemes,
/// never mid-cluster.
fn grapheme_truncate(text: Wtf8Text, max_graphemes: usize) -> Result<String, Error> {
    guard_ok(|| api::grapheme_truncate(&text, max_graphemes))
}

/// `Disarm._grapheme_width(cluster, ambiguous_wide)` — display columns of one
/// cluster (East Asian Width).
fn grapheme_width(cluster: String, ambiguous_wide: bool) -> Result<usize, Error> {
    guard_ok(|| {
        api::GraphemeWidth::new()
            .ambiguous_width(ambiguous_width(ambiguous_wide))
            .run(&cluster)
    })
}

/// `Disarm._terminal_width(text, ambiguous_wide)` — display columns of the whole
/// string.
fn terminal_width(text: Wtf8Text, ambiguous_wide: bool) -> Result<usize, Error> {
    guard_ok(|| {
        api::TerminalWidth::new()
            .ambiguous_width(ambiguous_width(ambiguous_wide))
            .run(&text)
    })
}

/// The `ambiguous_wide` flag this binding takes, as the core's width mode.
fn ambiguous_width(ambiguous_wide: bool) -> api::AmbiguousWidth {
    if ambiguous_wide {
        api::AmbiguousWidth::Wide
    } else {
        api::AmbiguousWidth::Narrow
    }
}

// ── Filenames (#375) ──────────────────────────────────────────────────────────

/// `Disarm._sanitize_filename(text, separator, max_length, platform, lang,
/// preserve_extension)` — fallible; `platform` is "universal" | "windows" | "posix".
#[allow(clippy::too_many_arguments)]
fn sanitize_filename(
    text: Wtf8Text,
    separator: String,
    max_length: usize,
    platform: String,
    lang: Option<String>,
    preserve_extension: bool,
) -> Result<String, Error> {
    guard(|| {
        let platform: api::Platform = platform.parse().map_err(|e| map_err(&e))?;
        let mut builder = api::SanitizeFilename::new()
            .separator(separator)
            .max_length(max_length)
            .platform(platform)
            .preserve_extension(preserve_extension);
        if let Some(lang) = lang {
            builder = builder.lang(lang);
        }
        builder.try_run(&text).map_err(|e| map_err(&e))
    })
}

// ── Reverse transliteration & untranslatable scan (#375) ──────────────────────

/// `Disarm._reverse_transliterate(text, lang)` — Latin → native; `lang` is
/// "el" | "ru" | "uk".
fn reverse_transliterate(text: Wtf8Text, lang: String) -> Result<String, Error> {
    guard(|| {
        let lang: api::ReverseLang = lang.parse().map_err(|e| map_err(&e))?;
        Ok(api::reverse_transliterate(&text, lang))
    })
}

/// `Disarm._find_untranslatable(text, scheme, lang)` — every character with no
/// romanization, as `[char, byte_offset]` pairs (the Ruby layer maps these to
/// `{ char:, offset: }` hashes).
fn find_untranslatable(
    text: Wtf8Text,
    scheme: String,
    lang: Option<String>,
) -> Result<Vec<(String, usize)>, Error> {
    guard(|| {
        Ok(transliterate_builder(&scheme, lang)?
            .try_find_untranslatable(&text)
            .map_err(|e| map_err(&e))?
            .into_iter()
            .map(|u| (u.ch.to_string(), u.offset))
            .collect())
    })
}

/// `Disarm._ml_normalize(text, lang, emoji_style, fold_case)` — the ML/NLP preset.
fn ml_normalize(
    text: Wtf8Text,
    lang: Option<String>,
    emoji_style: String,
    fold_case: bool,
) -> Result<String, Error> {
    guard(|| {
        let emoji_style: api::EmojiStyle = emoji_style.parse().map_err(|e| map_err(&e))?;
        let mut builder = api::MlNormalize::new()
            .emoji_style(emoji_style)
            .fold_case(fold_case);
        if let Some(lang) = lang {
            builder = builder.lang(lang);
        }
        builder
            .try_run(&text)
            .map(std::borrow::Cow::into_owned)
            .map_err(|e| map_err(&e))
    })
}

// ── Script analysis (#375) ────────────────────────────────────────────────────

/// `Disarm._detect_scripts(text)` — Unicode scripts present, in first-appearance
/// order (Common/Inherited excluded).
fn detect_scripts(text: Wtf8Text) -> Result<Vec<String>, Error> {
    guard_ok(|| {
        api::detect_scripts(&text)
            .into_iter()
            .map(str::to_owned)
            .collect()
    })
}

/// `Disarm._is_mixed_script?(text)` — whether `text` mixes more than one script.
fn is_mixed_script(text: Wtf8Text) -> Result<bool, Error> {
    guard_ok(|| api::is_mixed_script(&text))
}

/// `Disarm._has_bidi_conflict?(text)` — whether `text` mixes strong left-to-right
/// and strong right-to-left characters (the "BiDi Swap" reorder precondition,
/// #412). Fires on the real letters, no `U+202x` override; `false` is not a
/// safety guarantee.
fn has_bidi_conflict(text: Wtf8Text) -> Result<bool, Error> {
    guard_ok(|| api::has_bidi_conflict(&text))
}

/// `Disarm._has_bidi_control?(text)` — All twelve UAX #9 explicit formatting characters, uncontexted (#778).
/// The counterpart to `has_bidi_conflict`, which reads strong-direction letters and is
/// blind to these; the two are disjoint. The anomaly detector's `bidi` kind reports nine
/// of the twelve, holding back LRM, RLM and ALM because a lone directional mark is
/// ordinary in right-to-left text.
fn has_bidi_control(text: Wtf8Text) -> Result<bool, Error> {
    guard_ok(|| api::has_bidi_control(&text))
}

/// `[script, chosen_lang, reason, discriminators_hit]`.
type AutoLangTuple = (Option<String>, Option<String>, String, Vec<String>);

/// `Disarm._inspect_auto_lang(text)` — `[script, chosen_lang, reason,
/// discriminators_hit]` (the Ruby layer maps it to a hash). `script`/`chosen_lang`
/// are nil when nothing was detected.
fn inspect_auto_lang(text: Wtf8Text) -> Result<AutoLangTuple, Error> {
    guard_ok(|| {
        let r = api::inspect_auto_lang(&text);
        (r.script, r.chosen_lang, r.reason, r.discriminators_hit)
    })
}

// ── Metadata introspection (#404 phase 3) ─────────────────────────────────────

/// `Disarm._lang_info(code)` — curated metadata for one language as a Ruby Hash
/// with symbol keys (`{ name:, script:, region:, context: }`), mirroring the
/// hash-building style of `inspect_auto_lang`'s wrapper. Fails (ArgumentError →
/// Disarm::InvalidArgument) on an unknown code.
fn lang_info(code: String) -> Result<RHash, Error> {
    guard(|| {
        let meta = api::lang_info(&code).map_err(|e| map_err(&e))?;
        // GVL invariant: a Ruby method callback always holds the GVL. Justified.
        #[allow(clippy::expect_used)]
        let ruby = Ruby::get().expect("a Ruby method callback always holds the GVL");
        let hash = ruby.hash_new();
        hash.aset(ruby.to_symbol("name"), meta.name)?;
        hash.aset(ruby.to_symbol("script"), meta.script)?;
        hash.aset(ruby.to_symbol("region"), meta.region)?;
        hash.aset(ruby.to_symbol("context"), meta.context)?;
        Ok(hash)
    })
}

/// `Disarm._confusable_coverage(script)` — TR39 sources whose prototype is in `script`
/// and how many the bundled tables fold (#963), as a Ruby Hash with symbol keys
/// (`{ script:, sources:, folded: }`). The denominator `unmapped_confusables` does not
/// have. Fails (ArgumentError → Disarm::InvalidArgument) on an unknown script.
fn confusable_coverage(script: String) -> Result<RHash, Error> {
    guard(|| {
        let row = api::confusable_coverage(&script).map_err(|e| map_err(&e))?;
        // GVL invariant: a Ruby method callback always holds the GVL. Justified.
        #[allow(clippy::expect_used)]
        let ruby = Ruby::get().expect("a Ruby method callback always holds the GVL");
        let hash = ruby.hash_new();
        hash.aset(ruby.to_symbol("script"), row.script)?;
        hash.aset(ruby.to_symbol("sources"), row.sources)?;
        hash.aset(ruby.to_symbol("folded"), row.folded)?;
        Ok(hash)
    })
}

/// `Disarm._script_info(name)` — curated metadata for one script as a Ruby Hash
/// with symbol keys (`{ name:, default_lang:, example:, context_aware: }`);
/// `default_lang` is `nil` when the core has none. Fails (ArgumentError →
/// Disarm::InvalidArgument) on an unknown script.
fn script_info(name: String) -> Result<RHash, Error> {
    guard(|| {
        let meta = api::script_info(&name).map_err(|e| map_err(&e))?;
        // GVL invariant: a Ruby method callback always holds the GVL. Justified.
        #[allow(clippy::expect_used)]
        let ruby = Ruby::get().expect("a Ruby method callback always holds the GVL");
        let hash = ruby.hash_new();
        hash.aset(ruby.to_symbol("name"), meta.name)?;
        // `Option<&str>` maps to the string or `nil`, matching the core's `None`.
        hash.aset(ruby.to_symbol("default_lang"), meta.default_lang)?;
        hash.aset(ruby.to_symbol("example"), meta.example)?;
        hash.aset(ruby.to_symbol("context_aware"), meta.context_aware)?;
        Ok(hash)
    })
}

/// The UCD release disarm's normalizer implements (#645). Not a library-wide Unicode
/// version — the bundled tables track different releases; this is the one integrators ask
/// about, because it decides whether disarm's normalization agrees with the host
/// platform's.
fn unicode_version() -> Result<String, Error> {
    guard_ok(|| api::UNICODE_VERSION.to_owned())
}

/// Whether a key stored under an earlier release still compares equal (#645). A
/// monotonic counter, not a version: two artifacts reporting the same value produce the
/// same key for the same input. Meaningless in isolation, by design.
fn key_schema_version() -> Result<u32, Error> {
    guard_ok(|| api::KEY_SCHEMA_VERSION)
}

/// `Disarm._confusables_version` — the bundled `confusables.txt` release (#560).
fn confusables_version() -> Result<String, Error> {
    guard_ok(|| api::CONFUSABLES_VERSION.to_owned())
}

/// `Disarm._list_scripts` — every script disarm knows, as stable UCD identifiers.
fn list_scripts() -> Result<Vec<String>, Error> {
    guard_ok(|| api::list_scripts().into_iter().map(str::to_owned).collect())
}

/// `Disarm._list_context_langs` — language codes with context-aware support.
fn list_context_langs() -> Result<Vec<String>, Error> {
    guard_ok(|| {
        api::list_context_langs()
            .into_iter()
            .map(str::to_owned)
            .collect()
    })
}

// ── Anomaly detection (#389) ──────────────────────────────────────────────────

/// Collect a `Vec<String>` lexicon into a `HashSet<String>` for O(1) membership
/// lookups. Shared by `has_anomalies` and `inspect_anomalies`.
fn collect_lexicon(lexicon: Vec<String>) -> HashSet<String> {
    // Delegates to api::lexicon, which lowercases entries so a title-cased wordlist
    // still matches the detector's lowercased decoded words.
    api::lexicon(lexicon)
}

/// A reusable, pre-built lexicon (`Disarm::Lexicon`) — the `HashSet<String>` is
/// collected once at construction so repeated `has_anomalies?`/`inspect_anomalies`
/// calls over the same word list skip the per-call Array→HashSet rebuild (HAI-SDLC
/// 6.1). Mirrors the Python binding's reusable lexicon handle.
#[magnus::wrap(class = "Disarm::Lexicon", free_immediately, size)]
struct Lexicon {
    inner: HashSet<String>,
}

/// `Disarm::Lexicon.new(words)` — build the internal `HashSet<String>` once from an
/// Array/Set of words (reusing `collect_lexicon`).
fn lexicon_new(words: Vec<String>) -> Result<Lexicon, Error> {
    guard_ok(|| Lexicon {
        inner: collect_lexicon(words),
    })
}

/// `Disarm._has_anomalies?(text, lexicon)` — `lexicon` is an array of common words.
fn has_anomalies(text: Wtf8Text, lexicon: Vec<String>) -> Result<bool, Error> {
    guard_ok(|| api::has_anomalies(&text, &collect_lexicon(lexicon)))
}

/// `Disarm._has_anomalies_lex(text, lexicon)` — the reuse path: takes a pre-built
/// `Disarm::Lexicon`, so the `HashSet` is shared rather than rebuilt per call.
fn has_anomalies_lex(text: Wtf8Text, lex: &Lexicon) -> Result<bool, Error> {
    guard_ok(|| api::has_anomalies(&text, &lex.inner))
}

// The flat tuple return is intentional: `lib/disarm.rb` maps it to a named hash.
// A dedicated magnus struct would require registering a Ruby class just for this
// internal boundary, which is more boilerplate than the tuple costs.
#[allow(clippy::type_complexity)]
type AnomalyReportTuple = (
    bool,
    Vec<String>,
    Vec<(String, String, usize, usize, String, String)>,
    Option<String>,
);

/// Run `api::inspect_anomalies` and flatten its report into the tuple shape the
/// Ruby layer maps to a hash. Shared by the Array and `Disarm::Lexicon` entrypoints.
fn inspect_anomalies_impl(text: &str, lex: &HashSet<String>) -> AnomalyReportTuple {
    let r = api::inspect_anomalies(text, lex);
    let findings = r
        .findings
        .into_iter()
        .map(|f| {
            let reason = f.reason();
            (
                f.kind.as_str().to_string(),
                f.token,
                f.start,
                f.end,
                f.detail,
                reason,
            )
        })
        .collect();
    let kinds = r.kinds.iter().map(|k| k.as_str().to_string()).collect();
    (r.anomalous, kinds, findings, r.reason)
}

/// `Disarm._anomaly_severity(kind)` — the level a finding of this kind carries (#946).
fn anomaly_severity(kind: String) -> Result<String, Error> {
    guard(|| {
        let kind: api::AnomalyKind = kind.parse().map_err(|e| map_err(&e))?;
        Ok(kind.severity().as_str().to_owned())
    })
}

/// `Disarm._inspect_anomalies(text, lexicon)` — `[anomalous, kinds, findings,
/// reason]` where each finding is `[kind, token, start, end, detail, reason]` (the
/// Ruby layer maps it to a hash).
fn inspect_anomalies(text: Wtf8Text, lexicon: Vec<String>) -> Result<AnomalyReportTuple, Error> {
    guard_ok(|| inspect_anomalies_impl(&text, &collect_lexicon(lexicon)))
}

/// `Disarm._inspect_anomalies_lex(text, lexicon)` — the reuse path: the same tuple
/// shape as `inspect_anomalies`, but taking a pre-built `Disarm::Lexicon`.
fn inspect_anomalies_lex(text: Wtf8Text, lex: &Lexicon) -> Result<AnomalyReportTuple, Error> {
    guard_ok(|| inspect_anomalies_impl(&text, &lex.inner))
}

// ── Pipeline (#404 phase 2) ───────────────────────────────────────────────────

/// A reusable, pre-built policy pipeline (`Disarm::Pipeline`) — the profile's
/// steps are validated and assembled once at construction (`get_pipeline`), so
/// repeated `process` calls over the same profile skip the per-call profile
/// lookup/validation. Mirrors the `Disarm::Lexicon` reusable handle (and the
/// Python binding's pipeline handle).
#[magnus::wrap(class = "Disarm::Pipeline", free_immediately, size)]
struct Pipeline {
    inner: api::Pipeline,
}

/// `Disarm::Pipeline#process(text)` — run the pre-built pipeline over `text`.
fn pipeline_process(rb_self: &Pipeline, text: Wtf8Text) -> Result<String, Error> {
    guard(|| rb_self.inner.process(&text).map_err(|e| map_err(&e)))
}

/// `Disarm::Pipeline#purpose` — what the named profile is for, or `nil` (#860).
fn pipeline_purpose(rb_self: &Pipeline) -> Result<Option<String>, Error> {
    guard_ok(|| rb_self.inner.purpose().map(str::to_owned))
}

/// `Disarm::Pipeline#_with_digit_policy(policy)` — a copy of this pipeline whose confusable
/// passes fold under `policy` (#646). Fails when the profile has no confusables step and the
/// policy is not the default: a setting that would never run is refused rather than kept.
/// The Ruby layer wraps it as `#with_digit_policy` so the error arrives as
/// `Disarm::InvalidArgument`, the way every module-level call does.
fn pipeline_with_digit_policy(rb_self: &Pipeline, digit_policy: String) -> Result<Pipeline, Error> {
    guard(|| {
        Ok(Pipeline {
            inner: rb_self
                .inner
                .clone()
                .with_digit_policy(parse_policy(&digit_policy)?)
                .map_err(|e| map_err(&e))?,
        })
    })
}

/// `Disarm._get_pipeline(profile)` — build a reusable `Disarm::Pipeline` for a
/// named policy profile. Fails (Disarm::InvalidArgument) on an unknown profile.
fn get_pipeline(profile: String) -> Result<Pipeline, Error> {
    guard(|| {
        Ok(Pipeline {
            inner: api::get_pipeline(&profile).map_err(|e| map_err(&e))?,
        })
    })
}

// `name = "disarm"` so the exported init symbol is `Init_disarm` (matching the
// `disarm.so` the gem loads), independent of the `disarm-ruby` package name.
#[magnus::init(name = "disarm")]
fn init(ruby: &Ruby) -> Result<(), Error> {
    let module = ruby.define_module("Disarm")?;

    // The zalgo defaults, read from the core so the Ruby layer never restates them: it
    // kept a literal cap of 2 after #788 raised the core's to 3 (`formal/bindings`, B1).
    // Defined before `lib/disarm.rb`'s method definitions read them as defaults.
    module.const_set("DEFAULT_ZALGO_THRESHOLD", api::DEFAULT_ZALGO_THRESHOLD)?;
    module.const_set("DEFAULT_ZALGO_MAX_MARKS", api::DEFAULT_ZALGO_MAX_MARKS)?;

    // Raw, `_`-prefixed shims wrapped by the idiomatic Ruby layer (#357).
    #[cfg(disarm_panic_probe)]
    module.define_singleton_method("_panic_probe", function!(panic_probe, 0))?;
    module.define_singleton_method("_transliterate", function!(transliterate, 1))?;
    module.define_singleton_method("_transliterate_opts", function!(transliterate_opts, 3))?;
    module.define_singleton_method(
        "_normalize_confusables",
        function!(normalize_confusables, 3),
    )?;
    module.define_singleton_method("_confusable?", function!(is_confusable, 2))?;
    module.define_singleton_method("_demojize", function!(demojize, 2))?;
    module.define_singleton_method("_replace_emoji", function!(replace_emoji, 2))?;
    module.define_singleton_method("_canonicalize_strict", function!(canonicalize_strict, 2))?;
    module.define_singleton_method("_strip_format", function!(strip_format, 1))?;
    module.define_singleton_method("_strip_obfuscation", function!(strip_obfuscation, 2))?;
    module.define_singleton_method("_canonicalize", function!(canonicalize, 2))?;
    module.define_singleton_method("_is_canonical?", function!(is_canonical, 2))?;

    // Key-derivation presets (#404 Group A parity backfill).
    module.define_singleton_method("_search_key", function!(search_key, 3))?;
    module.define_singleton_method("_sort_key", function!(sort_key, 3))?;
    module.define_singleton_method("_catalog_key", function!(catalog_key, 4))?;
    module.define_singleton_method("_skeleton_key", function!(skeleton_key, 2))?;
    module.define_singleton_method("_edit_distance", function!(edit_distance, 2))?;
    module.define_singleton_method("_nearest_match", function!(nearest_match, 3))?;

    // No options / no symbols, but still wrapped by the Ruby layer so a wrong-type
    // argument surfaces as Disarm::InvalidArgument rather than a raw TypeError —
    // keeping `rescue Disarm::Error` exhaustive across the whole public surface.
    module.define_singleton_method("_strip_accents", function!(strip_accents, 1))?;
    module.define_singleton_method("_fold_case", function!(fold_case, 1))?;
    module.define_singleton_method("_is_case_fold_stable?", function!(is_case_fold_stable, 1))?;
    module.define_singleton_method("_find_key_collisions", function!(find_key_collisions, 3))?;
    module.define_singleton_method("_suspicious_hostname?", function!(suspicious_hostname, 1))?;
    module.define_singleton_method("_analyze_hostname", function!(analyze_hostname, 2))?;

    // Normalization + text-cleaning primitives (#375 parity backfill).
    module.define_singleton_method("_normalize", function!(normalize, 2))?;
    module.define_singleton_method("_normalized?", function!(is_normalized, 2))?;
    module.define_singleton_method("_collapse_whitespace", function!(collapse_whitespace, 1))?;
    module.define_singleton_method("_strip_control_chars", function!(strip_control_chars, 1))?;
    module.define_singleton_method(
        "_strip_zero_width_chars",
        function!(strip_zero_width_chars, 1),
    )?;
    module.define_singleton_method("_strip_bidi", function!(strip_bidi, 1))?;
    module.define_singleton_method("_strip_tags", function!(strip_tags, 1))?;
    module.define_singleton_method(
        "_strip_variation_selectors",
        function!(strip_variation_selectors, 1),
    )?;
    module.define_singleton_method("_strip_noncharacters", function!(strip_noncharacters, 1))?;
    module.define_singleton_method("_strip_pua", function!(strip_pua, 1))?;
    module.define_singleton_method("_strip_zalgo", function!(strip_zalgo, 2))?;
    module.define_singleton_method("_zalgo?", function!(is_zalgo, 2))?;

    // Grapheme-cluster operations (#375 parity backfill).
    module.define_singleton_method("_grapheme_len", function!(grapheme_len, 1))?;
    module.define_singleton_method("_grapheme_split", function!(grapheme_split, 1))?;
    module.define_singleton_method("_grapheme_truncate", function!(grapheme_truncate, 2))?;
    module.define_singleton_method("_grapheme_width", function!(grapheme_width, 2))?;
    module.define_singleton_method("_terminal_width", function!(terminal_width, 2))?;

    // Filenames, reverse transliteration, and script analysis (#375).
    module.define_singleton_method("_sanitize_filename", function!(sanitize_filename, 6))?;
    module.define_singleton_method(
        "_reverse_transliterate",
        function!(reverse_transliterate, 2),
    )?;
    module.define_singleton_method("_find_untranslatable", function!(find_untranslatable, 3))?;
    module.define_singleton_method("_unmapped_confusables", function!(unmapped_confusables, 1))?;
    module.define_singleton_method(
        "_find_unmapped_confusables",
        function!(find_unmapped_confusables, 2),
    )?;
    module.define_singleton_method("_ml_normalize", function!(ml_normalize, 4))?;
    module.define_singleton_method("_detect_scripts", function!(detect_scripts, 1))?;
    module.define_singleton_method("_is_mixed_script?", function!(is_mixed_script, 1))?;
    module.define_singleton_method("_has_bidi_conflict?", function!(has_bidi_conflict, 1))?;
    module.define_singleton_method("_has_bidi_control?", function!(has_bidi_control, 1))?;
    module.define_singleton_method("_inspect_auto_lang", function!(inspect_auto_lang, 1))?;

    // Metadata introspection (#404 phase 3 parity backfill).
    module.define_singleton_method("_lang_info", function!(lang_info, 1))?;
    module.define_singleton_method("_script_info", function!(script_info, 1))?;
    module.define_singleton_method("_confusable_coverage", function!(confusable_coverage, 1))?;
    module.define_singleton_method("_confusables_version", function!(confusables_version, 0))?;
    module.define_singleton_method("_unicode_version", function!(unicode_version, 0))?;
    module.define_singleton_method("_key_schema_version", function!(key_schema_version, 0))?;
    module.define_singleton_method("_list_scripts", function!(list_scripts, 0))?;
    module.define_singleton_method("_list_context_langs", function!(list_context_langs, 0))?;

    module.define_singleton_method("_has_anomalies?", function!(has_anomalies, 2))?;
    module.define_singleton_method("_anomaly_severity", function!(anomaly_severity, 1))?;
    module.define_singleton_method("_inspect_anomalies", function!(inspect_anomalies, 2))?;

    // Reusable lexicon handle (HAI-SDLC 6.1): build the HashSet once, reuse it
    // across calls. `Disarm::Lexicon.new(words)` wraps the Rust `Lexicon`; the
    // `_lex` variants take it directly so the membership set is shared, not rebuilt.
    let lexicon = module.define_class("Lexicon", ruby.class_object())?;
    lexicon.define_singleton_method("new", function!(lexicon_new, 1))?;
    module.define_singleton_method("_has_anomalies_lex", function!(has_anomalies_lex, 2))?;
    module.define_singleton_method(
        "_inspect_anomalies_lex",
        function!(inspect_anomalies_lex, 2),
    )?;

    // Reusable pipeline handle (#404 phase 2): build the profile's steps once via
    // `Disarm.get_pipeline(profile)` (routed through the `_get_pipeline` shim) and
    // reuse the `Disarm::Pipeline` across calls. `process` is the Rust-defined
    // instance method on the wrapped handle. Mirrors `Disarm::Lexicon` above.
    let pipeline = module.define_class("Pipeline", ruby.class_object())?;
    pipeline.define_method("process", method!(pipeline_process, 1))?;
    pipeline.define_method("purpose", method!(pipeline_purpose, 0))?;
    pipeline.define_method("_with_digit_policy", method!(pipeline_with_digit_policy, 1))?;
    module.define_singleton_method("_get_pipeline", function!(get_pipeline, 1))?;
    Ok(())
}
