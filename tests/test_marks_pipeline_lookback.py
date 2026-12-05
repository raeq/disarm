"""`strip_invisible_marks` reads a selector's base past what a later strip removes (#1279).

The step keeps `U+FE0E`/`U+FE0F` only after a base Unicode registers for it, and a Mongolian
selector only after a Mongolian letter. `strip_bidi`, `strip_plane14`, `strip_control`,
`strip_zero_width` and `strip_pua` run after it in the same pipeline. Read as the raw last
character, a character one of them removes hid the base: `#` NUL `U+FE0F` lost its selector here
and its NUL later, and a keycap left bare reported `enclosing_mark`, which its input did not.

The step on its own still reads the raw last character: nothing is removed after it.

Every invisible character is spelled with `chr`, which `tests/test_tree_invisible_characters.py`
requires.
"""

from __future__ import annotations

import pytest

import disarm
from disarm import TextPipeline

VS15, VS16 = chr(0xFE0E), chr(0xFE0F)
KEYCAP = chr(0x20E3)
FVS1 = chr(0x180B)
MONGOLIAN_A = chr(0x1820)

#: Each later strip, with characters it removes from every class it covers.
LATER: dict[str, list[int]] = {
    "strip_control": [0x00, 0x01, 0x1B, 0x7F, 0x80, 0x9B, 0x9F],
    "strip_zero_width": [0x200B, 0x200C, 0x200D, 0x2060, 0x2064, 0xFEFF, 0x180E, 0x1D173, 0xE0080],
    "strip_bidi": [0x00AD, 0x061C, 0x200E, 0x202E, 0x2066, 0x2069, 0x206A, 0xFFF9],
    "strip_plane14": [0xE0001, 0xE0020, 0xE0041, 0xE007F],
    "strip_pua": [0xE000, 0xF8FF, 0xF0000, 0x10FFFD],
}
ALL_LATER = {name: True for name in LATER}
CASES = [(name, cp) for name, cps in LATER.items() for cp in cps]
IDS = [f"{name}-U+{cp:04X}" for name, cp in CASES]


def kinds(text: str) -> set[str]:
    return set(disarm.inspect_anomalies(text).kinds)


@pytest.mark.parametrize(("strip", "cp"), CASES, ids=IDS)
def test_a_removed_character_does_not_cost_a_registered_base_its_selector(
    strip: str, cp: int
) -> None:
    x = chr(cp)
    for flags in ({strip: True}, ALL_LATER):
        pipe = TextPipeline(strip_invisible_marks=True, **flags)
        assert pipe("#" + x + VS16) == "#" + VS16
        assert pipe("#" + x + VS15) == "#" + VS15
        assert pipe(MONGOLIAN_A + x + FVS1) == MONGOLIAN_A + FVS1
        # A base with no registered selector still loses it.
        assert pipe("a" + x + VS16) == "a"


@pytest.mark.parametrize(("strip", "cp"), CASES, ids=IDS)
def test_a_keycap_split_by_a_removed_character_reports_nothing_new(strip: str, cp: int) -> None:
    text = ("1" + chr(cp) + VS16 + KEYCAP) * 2
    for flags in ({strip: True}, ALL_LATER):
        out = TextPipeline(strip_invisible_marks=True, **flags)(text)
        assert out == ("1" + VS16 + KEYCAP) * 2
        assert kinds(out) <= kinds(text), kinds(out) - kinds(text)


@pytest.mark.parametrize(("strip", "cp"), CASES, ids=IDS)
def test_the_output_is_a_fixed_point(strip: str, cp: int) -> None:
    pipe = TextPipeline(strip_invisible_marks=True, **{strip: True})
    for text in ("#" + chr(cp) + VS16, ("1" + chr(cp) + VS16 + KEYCAP) * 2):
        once = pipe(text)
        assert pipe(once) == once


@pytest.mark.parametrize(("strip", "cp"), CASES, ids=IDS)
def test_the_step_alone_reads_the_raw_last_character(strip: str, cp: int) -> None:
    """Nothing runs after it, so the character stays and hides the base, as before."""
    x = chr(cp)
    marks = TextPipeline(strip_invisible_marks=True)
    assert marks("#" + x + VS16) == "#" + x
    assert marks(MONGOLIAN_A + x + FVS1) == MONGOLIAN_A + x


@pytest.mark.parametrize("strip", list(LATER))
def test_a_strip_that_keeps_the_character_does_not_read_past_it(strip: str) -> None:
    """Only what the pipeline removes is skipped: `U+00A0` survives every one of the five."""
    pipe = TextPipeline(strip_invisible_marks=True, **{strip: True})
    assert pipe("#" + chr(0xA0) + VS16) == "#" + chr(0xA0)
    other = "strip_pua" if strip == "strip_control" else "strip_control"
    x = chr(LATER[strip][0])
    assert VS16 not in TextPipeline(strip_invisible_marks=True, **{other: True})("#" + x + VS16)


def test_strip_control_and_strip_zero_width_follow_collapse_whitespace_when_unset() -> None:
    """`None` means on when `collapse_whitespace` is, and the look-back follows the step."""
    text = "#" + chr(0) + VS16 + " " + "#" + chr(0x200B) + VS16
    on = TextPipeline(strip_invisible_marks=True, collapse_whitespace=True)
    assert on(text) == "#" + VS16 + " #" + VS16
    off = TextPipeline(
        strip_invisible_marks=True,
        collapse_whitespace=True,
        strip_control=False,
        strip_zero_width=False,
    )
    assert off(text) == "#" + chr(0) + " #" + chr(0x200B)


def test_a_selector_that_stayed_is_the_base_of_the_next() -> None:
    """The first selector wins, with or without a removed character between."""
    pipe = TextPipeline(strip_invisible_marks=True, **ALL_LATER)
    assert pipe("#" + VS15 + VS16) == "#" + VS15
    assert pipe("#" + VS15 + chr(0) + VS16) == "#" + VS15
    assert pipe("#" + chr(0) + VS16 + chr(0) + VS16) == "#" + VS16
