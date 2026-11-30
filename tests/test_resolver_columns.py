"""The resolver counts terminal columns, as the CR detector does (#1255).

Since #1242 the CR rule counts columns: two CJK ideographs take four, so two spaces after a CR
leave the second one showing, and `has_anomalies` calls the text clean. The resolver behind
`TextPipeline(resolve_deletions=True, resolve_cr=True)` overwrote one character per space, so
it deleted the text a terminal still shows. It now measures each grapheme cluster with the
detector's routine, in columns, and a TAB moves to the next stop of eight.

These are the acceptance criteria of #1255, then what follows from them.
"""

from __future__ import annotations

import pytest

import disarm

BS, CR, TAB = chr(8), chr(13), chr(9)
WIDE, WIDE2, GRIN = chr(0x4E2D), chr(0x6587), chr(0x1F600)
p = disarm.TextPipeline(resolve_deletions=True, resolve_cr=True)

#: The three rows of the issue's table: a line the detector calls clean, because two spaces
#: do not reach the glyph that starts at column 2 or 8.
CLEAN_BY_COLUMNS = [
    (WIDE + WIDE2 + CR + "  \n", WIDE2),
    (GRIN + "x" + CR + "  \n", "x"),
    (TAB + "x" + CR + "  \n", "x"),
]


@pytest.mark.parametrize(("text", "shown"), CLEAN_BY_COLUMNS)
def test_the_resolver_keeps_what_two_spaces_do_not_reach(text: str, shown: str) -> None:
    assert shown in p(text), ascii(p(text))


@pytest.mark.parametrize(("text", "shown"), CLEAN_BY_COLUMNS)
def test_the_detector_still_calls_it_clean(text: str, shown: str) -> None:
    assert not disarm.has_anomalies(text)


def test_a_third_space_reaches_the_second_ideograph() -> None:
    """The other half of the claim: the resolver blanks the glyph once the spaces reach it,
    and the detector reports it."""
    text = WIDE + WIDE2 + CR + "   \n"
    assert WIDE2 not in p(text)
    assert disarm.has_anomalies(text)


def test_a_destroyed_half_is_emptied_not_filled() -> None:
    """A narrow character written into one half of a wide one clears both halves. The other
    half holds its column and emits nothing, so the resolver invents no space."""
    assert disarm.TextPipeline(resolve_deletions=True)("a" + WIDE + BS + BS + "X") == "aX"


def test_a_tab_stop_inside_the_line_is_where_the_cursor_lands() -> None:
    """Before #1255 a TAB moved to the end of the line, which is the stop only while the line
    is shorter than one."""
    assert p("abcdefghij" + CR + TAB + "X") == "abcdefghXj"
