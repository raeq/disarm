"""`demojize` reads a keycap past what a later strip of the pipeline removes (#1286).

The step names a keycap from its base, its selector and `U+20E3`. `strip_control`,
`strip_zero_width` and `strip_pua` run after it in the same pipeline. Read as written, a
character one of them removes, placed inside the keycap, hid it: the step dropped the selector,
the strip dropped the character, and the output was the base and a bare `U+20E3`, which reports
`enclosing_mark`. In replace mode the selector stayed, and the output held the whole keycap.

`strip_accents` runs after the step too and is left out on purpose: what it removes is a mark on
the digit, which a reader sees, so `1` with an acute and a keycap is not the keycap `1`.

Every invisible character is spelled with `chr`, which `tests/test_tree_invisible_characters.py`
requires.
"""

from __future__ import annotations

import pytest

import disarm
from disarm import TextPipeline

VS15, VS16 = chr(0xFE0E), chr(0xFE0F)
KEYCAP = chr(0x20E3)

#: Each strip after `demojize`, with characters it removes from every class it covers.
LATER: dict[str, list[int]] = {
    "strip_control": [0x00, 0x01, 0x1B, 0x7F, 0x80, 0x9F],
    "strip_zero_width": [0x200B, 0x200C, 0x2060, 0x2064, 0xFEFF, 0x180E, 0x1D173, 0xE0080],
    "strip_pua": [0xE000, 0xF8FF, 0xF0000, 0x10FFFD],
}
CASES = [(name, cp) for name, cps in LATER.items() for cp in cps]
IDS = [f"{name}-U+{cp:04X}" for name, cp in CASES]
ALL_THREE = TextPipeline(demojize=True, strip_control=True, strip_zero_width=True, strip_pua=True)


def kinds(text: str) -> set[str]:
    return set(disarm.inspect_anomalies(text).kinds)


@pytest.mark.parametrize(("strip", "cp"), CASES, ids=IDS)
def test_a_removed_character_does_not_hide_a_keycap(strip: str, cp: int) -> None:
    x = chr(cp)
    for p in (TextPipeline(demojize=True, **{strip: True}), ALL_THREE):
        for text in (
            "1" + x + VS16 + KEYCAP,
            "1" + x + VS15 + KEYCAP,
            "1" + x + KEYCAP,
            "1" + VS16 + x + KEYCAP,
            "1" + x + x + VS16 + x + KEYCAP,
        ):
            assert p(text) == "keycap: 1", repr(text)
        assert p("#" + x + VS16 + KEYCAP) == p("#" + VS16 + KEYCAP)


@pytest.mark.parametrize(("strip", "cp"), CASES, ids=IDS)
def test_the_output_reports_no_kind_its_input_does_not(strip: str, cp: int) -> None:
    text = ("1" + chr(cp) + VS16 + KEYCAP) * 2
    p = TextPipeline(demojize=True, **{strip: True})
    assert not kinds(p(text)) - kinds(text)


@pytest.mark.parametrize(("strip", "cp"), CASES, ids=IDS)
def test_replace_mode_removes_the_keycap_it_sees(strip: str, cp: int) -> None:
    """With the character gone, the selector and the mark were the whole keycap emoji again."""
    p = TextPipeline(demojize="", **{strip: True})
    assert p("x1" + chr(cp) + VS16 + KEYCAP + "y") == "xy"


def test_ml_corpus_normalize_names_the_keycap() -> None:
    ml = disarm.get_pipeline("ml_corpus_normalize")
    assert ml("1" + chr(0) + VS16 + KEYCAP) == ml("1" + VS16 + KEYCAP) == "keycap: 1"


def test_what_the_rule_leaves_alone() -> None:
    assert ALL_THREE("a" + chr(0) + VS16 + KEYCAP) == "a" + KEYCAP
    assert ALL_THREE(chr(0x263A) + chr(0) + VS16) == "smiling face"
    # A combining mark on the digit is visible, and `strip_accents` is not a later strip here.
    assert TextPipeline(demojize=True, strip_accents=True)("1" + chr(0x301) + VS16 + KEYCAP) == "1"
    # No later strip, so nothing is read past, and the character stays.
    alone = TextPipeline(demojize=True)
    assert alone("1" + chr(0) + VS16 + KEYCAP) == "1" + chr(0) + KEYCAP
    # Standalone `demojize` runs no later strip.
    assert disarm.demojize("1" + chr(0) + VS16 + KEYCAP) == "1" + chr(0) + KEYCAP


def test_a_run_that_drops_the_keycap_still_drops_it() -> None:
    """Two selectors, or a joiner, decide as they do with nothing between them."""
    for run in (VS16 + VS16, chr(0x200D) + VS16, VS15 + VS16):
        assert ALL_THREE("1" + chr(0) + run + chr(0) + KEYCAP) == ALL_THREE("1" + run + KEYCAP)
