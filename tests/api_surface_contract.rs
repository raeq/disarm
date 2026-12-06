//! Surface-contract guards for the Layer-2 public API (`crate::api`).
//!
//! Two resilience invariants, enforced as tests so a future change that breaks
//! them fails CI rather than silently shipping a hard-to-evolve surface:
//!
//! 1. **Struct returns, not anonymous tuples.** Every public function returns a
//!    named (and `#[non_exhaustive]`) struct instead of a bare tuple, so a field
//!    can be added later without breaking callers. A source-level scan catches
//!    any new `-> (…)` / `-> Wrapper<(…)>` return type.
//! 2. **Uniform `as_str` / `Display` / `FromStr` on every token enum.** Each
//!    string-backed enum round-trips through all three, and an unknown token is a
//!    classified [`ErrorKind::InvalidArgument`].

use disarm::api;
use disarm::ErrorKind;

// ── 1. Named-struct returns ───────────────────────────────────────────────────

#[test]
#[cfg(feature = "encoding")]
fn detect_encoding_returns_named_struct() {
    let d: api::EncodingDetection = api::detect_encoding(b"hello world");
    // Field access pins the named-struct shape (`label: String`, `confidence: f64`).
    assert!(!d.label.is_empty());
    assert!((0.0..=1.0).contains(&d.confidence));
}

#[test]
#[cfg(feature = "encoding")]
fn decode_to_utf8_returns_named_struct() {
    let d: api::DecodedText = api::DecodeToUtf8::new()
        .min_confidence(0.0)
        .try_run(b"hello")
        .unwrap();
    // Field access pins the named-struct shape (`text: String`, `had_errors: bool`).
    assert_eq!(d.text, "hello");
    assert!(!d.had_errors);
}

#[test]
#[cfg(feature = "hostname")]
fn analyze_hostname_returns_analysis_struct() {
    // The analysis is a named struct; the verdict is its `suspicious` field.
    let a: api::HostnameAnalysis = api::analyze_hostname("p\u{0430}ypal.com");
    assert!(a.suspicious);
    assert!(!a.scripts.is_empty());
    let safe = api::analyze_hostname("example.com");
    assert!(!safe.suspicious);
}

#[test]
#[cfg(feature = "hostname")]
fn is_suspicious_hostname_is_a_predicate() {
    // The `is_` prefix promises a `bool`: the verdict, the analysis's own field.
    for host in [
        "p\u{0430}ypal.com",
        "example.com",
        "arnazon.com",
        "\u{FF47}oogle.com",
    ] {
        let verdict: bool = api::is_suspicious_hostname(host);
        assert_eq!(verdict, api::analyze_hostname(host).suspicious, "{host}");
    }
    assert!(api::is_suspicious_hostname("p\u{0430}ypal.com"));
    assert!(!api::is_suspicious_hostname("example.com"));
}

#[test]
fn no_public_tuple_returns_in_api() {
    // Scan every src/api/*.rs for a `pub fn` (public surface only — private
    // helpers may use tuples) whose return type is a tuple: bare (`-> (A, B)`) or
    // wrapped (`Result<(A, B), _>`, `Option<(A, B)>`). The unit `()` is excluded.
    // The contract is "named structs only", so a new tuple return fails here.
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/api");
    let mut offenders = Vec::new();
    for entry in std::fs::read_dir(dir).expect("read src/api") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("read api file");
        let lines: Vec<&str> = src.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            // Only `pub fn` — not `pub(crate) fn`, not private `fn`.
            if !lines[i].trim_start().starts_with("pub fn ") {
                i += 1;
                continue;
            }
            // Accumulate the signature up to the body's opening brace (handles
            // multi-line signatures whose `->` sits on the closing line).
            let start = i;
            let mut sig = String::new();
            while i < lines.len() {
                sig.push_str(lines[i]);
                sig.push(' ');
                if lines[i].contains('{') {
                    break;
                }
                i += 1;
            }
            if let Some(arrow) = sig.find("->") {
                let ret = sig[arrow + 2..].trim_start();
                let bare_tuple = ret.starts_with('(') && !ret.starts_with("()");
                let wrapped_tuple = ret.contains("<(") && !ret.contains("<()");
                if bare_tuple || wrapped_tuple {
                    offenders.push(format!(
                        "{}:{}: {}",
                        path.display(),
                        start + 1,
                        lines[start].trim()
                    ));
                }
            }
            i += 1;
        }
    }
    assert!(
        offenders.is_empty(),
        "public API must return named structs, not tuples:\n{}",
        offenders.join("\n")
    );
}

// ── 2. Uniform token-enum conversions ─────────────────────────────────────────

/// For each variant: `Display` prints `as_str`, and `FromStr` of `as_str` returns
/// the same variant. Then an unknown token must be an `InvalidArgument` error.
macro_rules! assert_token_enum {
    ($ty:ty, [$($variant:expr),+ $(,)?]) => {{
        $(
            let v: $ty = $variant;
            assert_eq!(v.to_string(), v.as_str(), "Display must equal as_str for {v:?}");
            let parsed: $ty = v.as_str().parse().expect("as_str must parse back via FromStr");
            assert_eq!(parsed, v, "FromStr(as_str) must round-trip for {v:?}");
        )+
        let err = "not-a-valid-token-xyz".parse::<$ty>().unwrap_err();
        assert_eq!(
            err.kind(),
            ErrorKind::InvalidArgument,
            "an unknown token must be ErrorKind::InvalidArgument",
        );
    }};
}

#[test]
fn all_token_enums_roundtrip_as_str_display_fromstr() {
    use api::{
        AmbiguousWidth, EmojiStyle, NormalizationForm, Platform, Preset, ReverseLang, Scheme,
        TargetScript, UrlComponent,
    };
    assert_token_enum!(
        TargetScript,
        [
            TargetScript::Latin,
            TargetScript::Cyrillic,
            TargetScript::Arabic,
            TargetScript::Hebrew,
        ]
    );
    // The list above is every target, so a fifth one fails here until it is added there.
    assert_eq!(TargetScript::ALL.len(), 4);
    assert_token_enum!(
        Scheme,
        [Scheme::Default, Scheme::StrictIso9, Scheme::GostR7034]
    );
    assert_token_enum!(
        NormalizationForm,
        [
            NormalizationForm::Nfc,
            NormalizationForm::Nfd,
            NormalizationForm::Nfkc,
            NormalizationForm::Nfkd,
        ]
    );
    assert_token_enum!(
        UrlComponent,
        [
            UrlComponent::Path,
            UrlComponent::Segment,
            UrlComponent::Query,
            UrlComponent::Form,
        ]
    );
    assert_token_enum!(
        Platform,
        [Platform::Universal, Platform::Windows, Platform::Posix]
    );
    assert_token_enum!(
        ReverseLang,
        [
            ReverseLang::Greek,
            ReverseLang::Russian,
            ReverseLang::Ukrainian
        ]
    );
    assert_token_enum!(
        AmbiguousWidth,
        [AmbiguousWidth::Narrow, AmbiguousWidth::Wide]
    );
    assert_token_enum!(EmojiStyle, [EmojiStyle::Cldr, EmojiStyle::None]);
    #[cfg(feature = "encoding")]
    {
        use api::OnMalformed;
        assert_token_enum!(OnMalformed, [OnMalformed::Replace, OnMalformed::Fail]);
    }
    for preset in Preset::ALL {
        assert_token_enum!(Preset, [*preset]);
    }
}

// ── 3. Wide functions get builders (#1300) ───────────────────────────────────

/// Public functions the maintainer exempted from the wide-function rule in
/// `docs/RUST_API.md`, each with its reason: the rule covers options and modes, not plain
/// data parameters. An entry needs a maintainer decision and its reason in the docs. The
/// test fails on an offender that is not listed and on an entry that no longer breaks the
/// rule, so a new wide function cannot land and a fixed one cannot linger here.
const WIDE_FUNCTION_EXEMPTIONS: &[(&str, &str)] = &[
    (
        "find_key_collisions",
        "three data parameters (the values, the `KeyForm` to compare them by, the language) \
         and no mode",
    ),
    (
        "get_pipeline",
        "a preset name the caller may only learn at run time; `Preset` also lists presets \
         it cannot build",
    ),
    (
        "nearest_match",
        "three data parameters (the value, the candidates, the distance limit) and no mode",
    ),
];

fn is_exempt(name: &str) -> bool {
    WIDE_FUNCTION_EXEMPTIONS.iter().any(|(n, _)| *n == name)
}

/// `&str` parameter names that select a behaviour rather than carry a value. Syntax
/// cannot tell `preset: &str` from `separator: &str`, so the rule's `&str` half is read
/// from the names a mode has been given.
fn is_mode_name(name: &str) -> bool {
    matches!(
        name,
        "preset" | "profile" | "mode" | "style" | "policy" | "scheme" | "form" | "kind"
    ) || name.ends_with("_style")
        || name.ends_with("_mode")
        || name.ends_with("_policy")
}

/// Split `src` at commas that are not nested in `()`, `<>` or `[]`.
fn split_top_level(src: &str) -> Vec<String> {
    // `->` would read as a closing angle bracket.
    let src = src.replace("->", "\u{2192}");
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for c in src.chars() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    parts.push(cur);
    parts
        .into_iter()
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty())
        .collect()
}

/// The reasons a signature breaks the rule, empty when it does not.
fn wide_reasons(name: &str, params: &[(String, String)], ret: &str) -> Vec<String> {
    let mut reasons = Vec::new();
    if name.ends_with("_with") {
        reasons.push("a `_with` variant".to_owned());
    }
    if params.len() > 2 {
        reasons.push(format!("{} parameters", params.len()));
    }
    for (pname, ty) in params {
        let ty = ty.replace(' ', "");
        if ty == "bool" {
            reasons.push(format!("`{pname}: bool` selects a mode"));
        }
        let is_str = ty == "&str" || (ty.starts_with("&'") && ty.ends_with("str"));
        if is_str && is_mode_name(pname) {
            reasons.push(format!("`{pname}: &str` selects a mode"));
        }
    }
    let ret = ret.replace(' ', "");
    if name.starts_with("is_") && ret != "bool" && ret != "Result<bool,Error>" {
        reasons.push(format!("a predicate returning `{ret}`"));
    }
    reasons
}

/// Every top-level `pub fn` in `src/api/*.rs` that is not `#[deprecated]` and breaks the
/// rule, by name, with where it is and why.
fn wide_function_offenders() -> std::collections::BTreeMap<String, String> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/api");
    let mut found = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir(dir).expect("read src/api") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("read api file");
        let lines: Vec<&str> = src.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            // Column 0 only: a method in an `impl` or a trait is indented.
            let Some(rest) = line.strip_prefix("pub fn ") else {
                continue;
            };
            // The attributes and doc comment above the item, up to the blank line or
            // closing brace that ends the previous one.
            let deprecated = lines[..i]
                .iter()
                .rev()
                .take_while(|l| !l.trim().is_empty() && **l != "}")
                .any(|l| l.contains("#[deprecated"));
            if deprecated {
                continue;
            }
            // The signature, up to the body's opening brace.
            let mut sig = (*rest).to_owned();
            for more in &lines[i + 1..] {
                if sig.trim_end().ends_with('{') {
                    break;
                }
                sig.push(' ');
                sig.push_str(more.trim());
            }
            // `->` would read as a closing angle bracket.
            let sig = sig.replace("->", "\u{2192}");
            let name: String = sig
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let after_name = &sig[name.len()..];
            // Skip the generic parameter list, if any, to the opening parenthesis.
            let mut depth = 0i32;
            let mut open = None;
            for (j, c) in after_name.char_indices() {
                match c {
                    '<' => depth += 1,
                    '>' => depth -= 1,
                    '(' if depth == 0 => {
                        open = Some(j);
                        break;
                    }
                    _ => {}
                }
            }
            let open = open.expect("a parameter list");
            let mut depth = 0i32;
            let mut close = None;
            for (j, c) in after_name[open..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(open + j);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let close = close.expect("a closing parenthesis");
            let params: Vec<(String, String)> = split_top_level(&after_name[open + 1..close])
                .into_iter()
                .map(|p| {
                    let (n, t) = p.split_once(':').expect("`name: type`");
                    (n.trim().to_owned(), t.trim().to_owned())
                })
                .collect();
            let tail = &after_name[close + 1..];
            let ret = tail
                .split_once('\u{2192}')
                .map(|(_, r)| {
                    r.split(" where ")
                        .next()
                        .unwrap_or(r)
                        .trim_end()
                        .trim_end_matches('{')
                        .trim()
                        .to_owned()
                })
                .unwrap_or_default();
            let reasons = wide_reasons(&name, &params, &ret);
            if !reasons.is_empty() {
                let file = path.file_name().and_then(|f| f.to_str()).unwrap_or("?");
                found.insert(
                    name,
                    format!("src/api/{file}:{}: {}", i + 1, reasons.join("; ")),
                );
            }
        }
    }
    found
}

#[test]
fn wide_functions_have_builders() {
    let found = wide_function_offenders();
    let unlisted: Vec<String> = found
        .iter()
        .filter(|(name, _)| !is_exempt(name))
        .map(|(name, why)| format!("{name} ({why})"))
        .collect();
    assert!(
        unlisted.is_empty(),
        "a public function breaks the wide-function rule in docs/RUST_API.md; give it a \
         builder instead of a wider signature:\n{}",
        unlisted.join("\n")
    );
    let stale: Vec<&str> = WIDE_FUNCTION_EXEMPTIONS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !found.contains_key(*name))
        .collect();
    assert!(
        stale.is_empty(),
        "these no longer break the rule (or are deprecated); remove them from \
         WIDE_FUNCTION_EXEMPTIONS: {stale:?}"
    );
}

/// The exemptions are written down beside the rule, where a reader of the docs finds them.
#[test]
fn each_exemption_is_named_beside_the_rule() {
    let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/RUST_API.md"))
        .expect("read docs/RUST_API.md");
    let section = doc
        .split("### Wide functions get builders")
        .nth(1)
        .and_then(|rest| rest.split("\n## ").next())
        .expect("docs/RUST_API.md states the wide-function rule");
    for (name, reason) in WIDE_FUNCTION_EXEMPTIONS {
        assert!(
            section.contains(&format!("`{name}(")),
            "docs/RUST_API.md does not give the exemption of `{name}` ({reason}) beside the rule"
        );
    }
}

/// The scan itself: a rule test that finds nothing proves nothing.
#[test]
fn wide_function_scan_reads_each_kind_of_offence() {
    let p = |n: &str, t: &str| (n.to_owned(), t.to_owned());
    assert!(!wide_reasons("x_with", &[p("text", "&str")], "String").is_empty());
    assert!(!wide_reasons("x", &[p("a", "&str"), p("b", "u8"), p("c", "u8")], "u8").is_empty());
    assert!(!wide_reasons("x", &[p("text", "&str"), p("flag", "bool")], "u8").is_empty());
    assert!(!wide_reasons("x", &[p("text", "&str"), p("preset", "&str")], "u8").is_empty());
    assert!(!wide_reasons("x", &[p("profile", "&str")], "u8").is_empty());
    assert!(!wide_reasons("is_x", &[p("text", "&str")], "Analysis").is_empty());
    assert!(wide_reasons("x", &[p("text", "&str"), p("separator", "&str")], "u8").is_empty());
    assert!(wide_reasons("is_x", &[p("text", "&str")], "Result<bool, Error>").is_empty());
    assert_eq!(
        split_top_level("text: &'a str, f: impl Fn(char, u8) -> bool, v: Vec<(u8, u8)>").len(),
        3
    );
}
