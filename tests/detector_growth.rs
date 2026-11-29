//! The detector's cost grows with its input, not with the square of it (#1246).
//!
//! The Rust half of `tests/test_growth_census.py`, over the API every binding calls, with the
//! same probe: one call on the large input against sixteen on an input a sixteenth its size.
//! Linear work gives a ratio of about one and quadratic work about sixteen; the bound is four.
//! A probe that looks like a failure is measured twice more and fails only if the best of the
//! three does, so a busy test thread does not fail it.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use disarm::api;

const SIZE: usize = 8192;
const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
const ZH: &str = "\u{6211}\u{4EEC}\u{53BB}\u{516C}\u{56ED}\u{FF0C}\u{5929}\u{6C14}\u{FF01}";

fn time(f: &dyn Fn(&str), text: &str, calls: u32) -> Duration {
    let start = Instant::now();
    for _ in 0..calls {
        f(text);
    }
    start.elapsed()
}

fn ratio(f: &dyn Fn(&str), prefix: &str, unit: &str) -> f64 {
    let reps = (SIZE / unit.chars().count()).max(1);
    let large = format!("{prefix}{}", unit.repeat(reps));
    let small = format!("{prefix}{}", unit.repeat((reps / 16).max(1)));
    let mut best = f64::INFINITY;
    for _ in 0..3 {
        let r = time(f, &large, 1).as_secs_f64() / time(f, &small, 16).as_secs_f64().max(1e-9);
        best = best.min(r);
        if best <= 4.0 {
            break;
        }
    }
    best
}

fn assert_linear(f: &dyn Fn(&str), shapes: &[(&str, &str, &str)]) {
    let failing: Vec<String> = shapes
        .iter()
        .filter_map(|&(name, prefix, unit)| {
            let r = ratio(f, prefix, unit);
            (r > 4.0).then(|| format!("{name}: {r:.1}x"))
        })
        .collect();
    assert!(
        failing.is_empty(),
        "super-linear on: {}",
        failing.join(", ")
    );
}

#[test]
fn has_anomalies_is_linear_in_its_input() {
    let lexicon = HashSet::new();
    let has = |t: &str| {
        let _ = api::has_anomalies(t, &lexicon);
    };
    assert_linear(
        &has,
        &[
            ("zero-width run", "", "\u{200B}"),
            ("digit and zero-width", "", "1\u{200B}"),
            ("emoji ZWJ sequence", "", FAMILY),
            ("Chinese prose", "", ZH),
            ("enclosing marks", "a", "\u{20DD}"),
        ],
    );
}

#[test]
fn inspect_anomalies_is_linear_in_its_payloads() {
    let lexicon = HashSet::new();
    let inspect = |t: &str| {
        let _ = api::inspect_anomalies(t, &lexicon);
    };
    assert_linear(&inspect, &[("tag payloads", "", "\u{E0041} ")]);
}
