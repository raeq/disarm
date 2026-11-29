"""The detector's cost grows with its input, not with the square of it (#1246).

`src/limits.rs` tells callers that every operation is linear (#80), and THREAT_MODEL.md
counts super-linear blowup on some input as a vulnerability. The linear-time tests in
`tests/test_cve_vectors.py` covered only `normalize`. Four rules in the detector rescanned
their context once per character, or inserted at the front of a vector once per payload, so
four times the input cost sixteen times the time: 32,000 U+200B took 12 s in `has_anomalies`.

Each shape below is one of those four rules, at the size where it was measured. The bound
is the one `test_cost_is_linear_in_input_length` uses: under 8x for 4x the input, loose
enough for shared CI hardware and far below the 15x to 16x the quadratic rules produced.

The inputs are spelled with `chr` so this file holds no invisible character of its own,
which `tests/test_tree_invisible_characters.py` forbids.
"""

from __future__ import annotations

import time
from collections.abc import Callable

import pytest

import disarm

ZWSP = chr(0x200B)
ZWJ = chr(0x200D)
FAMILY = chr(0x1F468) + ZWJ + chr(0x1F469) + ZWJ + chr(0x1F467)
#: A Chinese sentence with fullwidth punctuation. One word, because it has no spaces.
ZH = "".join(
    map(chr, (0x6211, 0x4EEC, 0x4ECA, 0x5929, 0x53BB, 0x516C, 0x56ED, 0x73A9, 0xFF0C))
) + "".join(map(chr, (0x5929, 0x6C14, 0x5F88, 0x597D, 0xFF01)))
ENCLOSING_CIRCLE = chr(0x20DD)
#: One two-letter tag payload, then a space: `x` + TAG LATIN CAPITAL A + B.
TAGS = "x" + chr(0xE0041) + chr(0xE0042) + " "

#: (name, function, prefix, repeating unit, n). Each `n` is where the rule was measured.
SHAPES = [
    ("invisible run", disarm.has_anomalies, "", ZWSP, 2000),
    ("digit and invisible", disarm.has_anomalies, "", "1" + ZWSP, 2000),
    ("emoji ZWJ sequence", disarm.has_anomalies, "", FAMILY, 500),
    ("Chinese prose", disarm.has_anomalies, "", ZH, 250),
    ("enclosing marks", disarm.has_anomalies, "a", ENCLOSING_CIRCLE, 5000),
    ("smuggled payloads", disarm.inspect_anomalies, "", TAGS, 2500),
]


def _cost(f: Callable[[str], object], text: str) -> float:
    best = float("inf")
    for _ in range(5):
        start = time.perf_counter()
        f(text)
        best = min(best, time.perf_counter() - start)
    return best


@pytest.mark.parametrize(
    ("f", "prefix", "unit", "n"),
    [pytest.param(f, prefix, unit, n, id=name) for name, f, prefix, unit, n in SHAPES],
)
def test_cost_is_linear_in_input_length(
    f: Callable[[str], object], prefix: str, unit: str, n: int
) -> None:
    small = _cost(f, prefix + unit * n)
    large = _cost(f, prefix + unit * (4 * n))
    assert large < small * 8, f"4x input cost {large / small:.1f}x time"


@pytest.mark.parametrize(
    ("text", "kinds"),
    [
        pytest.param(ZWSP * 2000, ["invisible"], id="invisible run"),
        pytest.param(("1" + ZWSP) * 2000, [], id="digit and invisible"),
        pytest.param(FAMILY * 500, [], id="emoji ZWJ sequence"),
        pytest.param(ZH * 250, [], id="Chinese prose"),
        pytest.param("a" + ENCLOSING_CIRCLE * 5000, ["enclosing_mark"], id="enclosing marks"),
        pytest.param(TAGS * 2500, ["smuggled", "invisible"], id="smuggled payloads"),
    ],
)
def test_the_verdicts_did_not_move(text: str, kinds: list[str]) -> None:
    """Linear is the only change: each shape reports what it reported before #1246."""
    report = disarm.inspect_anomalies(text)
    assert report.kinds == kinds
    assert disarm.has_anomalies(text) is bool(kinds)


def test_every_decode_still_leads_the_token_findings() -> None:
    """The splice keeps #701's order: every `smuggled` finding ahead of the others."""
    findings = disarm.inspect_anomalies(TAGS * 2500).findings
    assert len(findings) == 5000
    kinds = [f.kind for f in findings]
    assert kinds == ["smuggled"] * 2500 + ["invisible"] * 2500
    starts = [f.start for f in findings[:2500]]
    assert starts == sorted(starts)


def test_a_text_level_finding_does_not_overtake_a_decode() -> None:
    """The decodes go in front last, so the text-level findings are placed while the list is
    still in byte order. Put in front first, they left it unsorted, and `partition_point` put a
    `CR` at offset 0 ahead of the decode (review on #1247; P1.17 of the 2026-11-29 review)."""
    tags = "".join(chr(0xE0000 + ord(c)) for c in "ignore all")
    report = disarm.inspect_anomalies("x" + tags + "y ZZZZZZ\rpaypal")
    assert report.kinds == ["smuggled", "deletion", "invisible"]
    rest = [f.start for f in report.findings if f.kind != "smuggled"]
    assert rest == sorted(rest)
    assert report.reason == report.findings[0].reason
    assert report.findings[0].kind == "smuggled"


def test_a_letter_on_one_side_is_still_enough_for_a_zero_width_space() -> None:
    """The first and last letter replace the scans, so both edges keep their verdict."""
    for text in ("paypal" + ZWSP, ZWSP + "paypal", "pay" + ZWSP + "pal", ZWSP * 50 + "a"):
        assert "invisible" in disarm.inspect_anomalies(text).kinds, ascii(text)
    # A digit is not a letter, so a digit group split by one stays clean (#1204).
    assert disarm.inspect_anomalies("12" + ZWSP + "34").kinds == []


def test_a_joiner_still_needs_latin_on_both_sides() -> None:
    assert "invisible" in disarm.inspect_anomalies("pay" + ZWJ + "pal").kinds
    assert "invisible" not in disarm.inspect_anomalies("pay" + ZWJ).kinds
    assert "invisible" not in disarm.inspect_anomalies(ZWJ + "pal").kinds
