//! The utility groups and the hostname check are cargo features (#1314, #1330).
//!
//! Four groups carry no security role and compile only when asked for: `keys`, `emoji`,
//! `fuzzy` and `encoding`. `hostname` is a security surface, so it is a default feature,
//! and `default-features = false` leaves it out with `idna` and ICU4X.
//!
//! Absence is checked when this file compiles. Two glob imports that bring the same name
//! are an error only where the name is used and both globs supply it, so each module below
//! imports `disarm::api::*` beside a glob of stand-ins and then uses every stand-in. A
//! build that still exports one of the names fails to compile here with E0659, naming it.
//! A stand-in for a function is a value and one for a type is a type, so each probe reads
//! the namespace the real item lives in.

use std::process::Command;

/// What a stand-in value is, so that using one names no unit value.
#[allow(dead_code)]
struct StandIn;

/// A module that compiles only while `disarm::api` lacks every listed name.
macro_rules! absent_without {
    ($feature:tt, $module:ident, values: [$($value:ident),* $(,)?], types: [$($ty:ident),* $(,)?]) => {
        #[cfg(not(feature = $feature))]
        mod $module {
            mod stand_in {
                $(
                    #[allow(non_upper_case_globals, dead_code)]
                    pub const $value: super::super::StandIn = super::super::StandIn;
                )*
                $(
                    #[allow(dead_code)]
                    pub struct $ty;
                )*
            }

            #[allow(unused_imports)]
            use disarm::api::*;
            use stand_in::*;

            #[test]
            fn every_name_is_absent_from_the_api() {
                $( let _: super::StandIn = $value; )*
                $( let _: Option<$ty> = None; )*
            }
        }
    };
}

absent_without!(
    "keys",
    without_keys,
    values: [
        search_key,
        sort_key,
        catalog_key,
        search_key_with,
        sort_key_with,
        catalog_key_with,
        find_key_collisions,
    ],
    types: [SearchKey, SortKey, CatalogKey, KeyForm, KeyCollision]
);

absent_without!(
    "emoji",
    without_emoji,
    values: [demojize, demojize_with, replace_emoji],
    types: [Demojize]
);

absent_without!(
    "fuzzy",
    without_fuzzy,
    values: [edit_distance, nearest_match],
    types: [NearestMatch]
);

absent_without!(
    "encoding",
    without_encoding,
    values: [detect_encoding, decode_to_utf8],
    types: [DecodeToUtf8, EncodingDetection, DecodedText, OnMalformed]
);

absent_without!(
    "hostname",
    without_hostname,
    values: [is_suspicious_hostname, analyze_hostname, analyze_hostname_with],
    types: [AnalyzeHostname, HostnameAnalysis]
);

/// `ml_normalize` names emoji through the core engine, not through the `emoji` group, so
/// it stays in every build.
#[test]
fn ml_normalize_names_emoji_in_every_build() {
    let named = disarm::api::MlNormalize::new()
        .try_run("ok \u{1F600}")
        .unwrap();
    assert_eq!(named, "ok grinning face");
}

// ── The dependency graph ──────────────────────────────────────────────────────────────

/// The packages in the normal dependency graph under `args`, from `cargo tree`.
fn normal_graph(args: &[&str]) -> Vec<String> {
    let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args(["tree", "-e", "normal", "--prefix", "none"])
        .args(args)
        .output()
        .expect("cargo runs");
    assert!(
        out.status.success(),
        "`cargo tree {}` failed:\n{}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    let mut names: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect();
    names.sort();
    names.dedup();
    // A graph that lists nothing passes every absence check; the core's own automaton
    // crate is in every build.
    assert!(
        names.iter().any(|n| n == "aho-corasick"),
        "`cargo tree {}` listed no aho-corasick: {names:?}",
        args.join(" ")
    );
    names
}

fn has(graph: &[String], name: &str) -> bool {
    graph.iter().any(|n| n == name)
}

#[test]
fn the_bare_core_compiles_no_encoding_or_idna_crate() {
    let graph = normal_graph(&["--no-default-features"]);
    for name in [
        "encoding_rs",
        "chardetng",
        "idna",
        "idna_adapter",
        "icu_normalizer",
    ] {
        assert!(!has(&graph, name), "{name} is in the no-feature graph");
    }
}

#[test]
fn the_default_build_carries_idna_and_no_encoding_crate() {
    let graph = normal_graph(&[]);
    assert!(
        has(&graph, "idna"),
        "the default build lost the hostname check's idna"
    );
    for name in ["encoding_rs", "chardetng"] {
        assert!(!has(&graph, name), "{name} is in the default graph");
    }
}

#[test]
fn the_encoding_feature_brings_its_two_crates_and_nothing_of_hostname() {
    let graph = normal_graph(&["--no-default-features", "--features", "encoding"]);
    for name in ["encoding_rs", "chardetng"] {
        assert!(has(&graph, name), "{name} is missing under `encoding`");
    }
    assert!(!has(&graph, "idna"), "`encoding` pulled in idna");
}
