"""A character a preset removes does not hide a keycap's base or its mark (#1273).

A keycap is a base (`0`-`9`, `#`, `*`), `U+FE0F` and `U+20E3`. The comparison presets remove
the selector and the mark together (#1158), because the selector alone leaves a bare `U+20E3`
that reports `enclosing_mark`. The rule read the neighbours in the text as the invisibles step
saw it, so a character the preset removes anyway could hide either one:

- between the base and the selector: a control or a zero-width character, which
  `StripControl` and `StripZeroWidth` remove after the invisibles step;
- between the selector and the mark: those, and anything the invisibles step itself removes
  (a tag, a noncharacter, another selector, CGJ, a private-use character).

Each row places one such character in one position, in two adjacent keycaps, since one bare
keycap alone does not report. A cleaner must not add a kind the input did not report, and a
key must equal the key of the same text without the character.

Three cases are not this defect, and the lists below hold none of them. `BS` and `DEL`
resolve as a terminal draws them (#1252), so a `BS` erases the base itself. `strip_format`
keeps `U+FE0E` directly after `1`, so `1` `U+FE0E` `U+FE0F` `U+20E3` becomes `1` `U+FE0E`
`U+20E3`, which renders the same (the first selector wins) but which the detector flags,
because its keycap exemption reads only `U+FE0F`. And `sort_key` alone removes 449 code
points in its own transliteration step (Cyrillic hard and soft signs, Hebrew accents), which
runs after the invisibles step, so they still hide a base there.

Characters are spelled with `chr`, so this file holds no invisible character of its own.
"""

from __future__ import annotations

import pytest

import disarm

FE0E, FE0F, KEYCAP = chr(0xFE0E), chr(0xFE0F), chr(0x20E3)
CLEAN = ("1" + FE0F + KEYCAP) * 2

#: Characters every comparison preset removes, by class.
CONTROLS = [
    chr(c)
    for c in [
        *range(0x00, 0x09),
        0x0E,
        0x0F,
        *range(0x10, 0x1C),
        *range(0x80, 0x85),
        *range(0x86, 0xA0),
    ]
    if c != 0x08
]
ZERO_WIDTH = [chr(c) for c in (0x200B, 0x200C, 0x200D, 0x2060, 0x2061, 0x2064, 0xFEFF, 0x180E)]
TAGS = [chr(c) for c in range(0xE0000, 0xE0080)]
SELECTORS = [chr(c) for c in [*range(0xFE00, 0xFE10), *range(0xE0100, 0xE01F0, 17)]]
NONCHARACTERS = [chr(c) for c in [*range(0xFDD0, 0xFDF0, 5), 0xFFFE, 0xFFFF, 0x1FFFE, 0x10FFFF]]
OTHERS = [chr(0x034F), chr(0xE000), chr(0xF8FF), chr(0x1D173), chr(0x2065)]

#: The classes a later step removes: they may stand before the selector.
BEFORE = CONTROLS + ZERO_WIDTH
#: Everything the comparison presets remove: it may stand after the selector.
AFTER = CONTROLS + ZERO_WIDTH + TAGS + SELECTORS + NONCHARACTERS + OTHERS

#: `strip_obfuscation` is not here: its `Zalgo(0)` removes the `U+20E3` before any of this
#: matters, so it passes on the code before the fix too.
CLEANERS = ["canonicalize", "canonicalize_strict"]
KEYS = ["canonicalize", "canonicalize_strict", "sort_key", "skeleton_key"]


def before(x: str) -> str:
    return ("1" + x + FE0F + KEYCAP) * 2


def after(x: str) -> str:
    return ("1" + FE0F + x + KEYCAP) * 2


def kinds(text: str) -> set[str]:
    return set(disarm.inspect_anomalies(text).kinds)


def test_the_unfixed_shape_is_what_the_issue_measured() -> None:
    """The control case from #1273, and the clean keycap beside it."""
    assert disarm.canonicalize(before(chr(0))) == "11"
    assert disarm.canonicalize(after(chr(0xFE00))) == "11"
    assert disarm.canonicalize(CLEAN) == "11"
    assert disarm.strip_format(before(chr(0))) == CLEAN
    assert disarm.strip_format("#" + chr(0) + FE0F) == "#" + FE0F


@pytest.mark.parametrize("name", CLEANERS)
@pytest.mark.parametrize(
    ("where", "make", "chars"), [("before", before, BEFORE), ("after", after, AFTER)]
)
def test_a_cleaner_adds_no_kind(name: str, where: str, make, chars: list[str]) -> None:
    clean = getattr(disarm, name)
    added = {}
    for x in chars:
        text = make(x)
        new = kinds(clean(text)) - kinds(text)
        if new:
            added[f"U+{ord(x):04X}"] = sorted(new)
    assert not added, f"{name}, {where} the selector: {added}"


@pytest.mark.parametrize(
    ("where", "make", "chars"), [("before", before, BEFORE), ("after", after, AFTER)]
)
def test_strip_format_adds_no_kind(where: str, make, chars: list[str]) -> None:
    added = {}
    for x in chars:
        text = make(x)
        new = kinds(disarm.strip_format(text)) - kinds(text)
        if new:
            added[f"U+{ord(x):04X}"] = sorted(new)
    assert not added, f"strip_format, {where} the selector: {added}"


@pytest.mark.parametrize("name", KEYS)
@pytest.mark.parametrize(
    ("where", "make", "chars"), [("before", before, BEFORE), ("after", after, AFTER)]
)
def test_a_removed_character_does_not_move_a_key(
    name: str, where: str, make, chars: list[str]
) -> None:
    key = getattr(disarm, name)
    want = key(CLEAN)
    moved = [f"U+{ord(x):04X}" for x in chars if key(x) == "" and key(make(x)) != want]
    assert not moved, f"{name}, {where} the selector: {moved}"


def test_a_registered_base_keeps_its_selector_across_a_removed_character() -> None:
    for x in BEFORE:
        assert disarm.strip_format("#" + x + FE0F) == "#" + FE0F, f"U+{ord(x):04X}"
        assert disarm.strip_format(chr(0x2764) + x + FE0E) == chr(0x2764) + FE0E, f"U+{ord(x):04X}"


def test_a_kept_character_still_separates_them() -> None:
    """The look-ahead and look-back stop at the first character the preset keeps."""
    assert disarm.canonicalize("1a" + FE0F + KEYCAP) == "1a" + KEYCAP
    assert disarm.canonicalize("1" + FE0F + "a" + KEYCAP) == "1a" + KEYCAP
    assert disarm.canonicalize("x" + chr(0) + FE0F + KEYCAP) == "x" + KEYCAP
    assert disarm.canonicalize("1" + chr(0) + FE0E + KEYCAP) == "1" + KEYCAP
