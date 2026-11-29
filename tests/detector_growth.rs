//! The detector's cost grows with its input, not with the square of it (#1246).
//!
//! The Rust half of `tests/test_detector_growth.py`, over the API every binding calls. Four
//! rules rescanned their context once per character, or inserted at the front of a vector
//! once per payload, so four times the input cost sixteen times the time. The bound is the
//! Python file's: under 8x for 4x the input, loose enough for shared hardware and far below
//! what a quadratic rule gives. Each `n` is where the rule was measured.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use disarm::api;

const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
const ZH: &str = "\u{6211}\u{4EEC}\u{4ECA}\u{5929}\u{53BB}\u{516C}\u{56ED}\u{73A9}\u{FF0C}\u{5929}\u{6C14}\u{5F88}\u{597D}\u{FF01}";

fn cost(f: &dyn Fn(&str), text: &str) -> Duration {
    (0..5)
        .map(|_| {
            let start = Instant::now();
            f(text);
            start.elapsed()
        })
        .min()
        .unwrap_or_default()
}

fn assert_linear(name: &str, f: &dyn Fn(&str), prefix: &str, unit: &str, n: usize) {
    let small = cost(f, &format!("{prefix}{}", unit.repeat(n)));
    let large = cost(f, &format!("{prefix}{}", unit.repeat(4 * n)));
    assert!(
        large < small * 8,
        "{name}: 4x input cost {:.1}x time",
        large.as_secs_f64() / small.as_secs_f64().max(f64::MIN_POSITIVE)
    );
}

#[test]
fn has_anomalies_is_linear_in_its_input() {
    let lexicon = HashSet::new();
    let has = |t: &str| {
        let _ = api::has_anomalies(t, &lexicon);
    };
    assert_linear("invisible run", &has, "", "\u{200B}", 2000);
    assert_linear("digit and invisible", &has, "", "1\u{200B}", 2000);
    assert_linear("emoji ZWJ sequence", &has, "", FAMILY, 500);
    assert_linear("Chinese prose", &has, "", ZH, 250);
    assert_linear("enclosing marks", &has, "a", "\u{20DD}", 5000);
}

#[test]
fn inspect_anomalies_is_linear_in_its_payloads() {
    let lexicon = HashSet::new();
    let inspect = |t: &str| {
        let _ = api::inspect_anomalies(t, &lexicon);
    };
    assert_linear(
        "smuggled payloads",
        &inspect,
        "",
        "x\u{E0041}\u{E0042} ",
        2500,
    );
    assert_linear("invisible run", &inspect, "", "\u{200B}", 2000);
}
