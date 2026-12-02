"""A Markdown table must not be split by a paragraph (#1271 review).

#1271 inserted an upgrade note into ``docs/upgrading.md`` after a table row instead of
after the table. The rows below the note then rendered as a run of pipes with no header,
and ``mkdocs build --strict`` passed: a broken table is valid Markdown, only not a table.

A run of table lines is whole when the line before it is blank (or the run opens the
file) and its second line is the header separator. A paragraph glued above a run, or a
run that resumes after a paragraph without a separator, fails one of the two.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent

#: Every Markdown page the docs site or the repository front page shows.
PAGES = sorted([*ROOT.glob("*.md"), *(ROOT / "docs").rglob("*.md")])

FENCE = re.compile(r"^\s*(```|~~~)")
SEPARATOR = re.compile(r"^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$")


def broken_tables(text: str) -> list[int]:
    """1-based line numbers of table runs that are not whole."""
    lines = text.splitlines()
    bad: list[int] = []
    in_fence = False
    prev = ""
    i = 0
    while i < len(lines):
        line = lines[i]
        if FENCE.match(line):
            in_fence = not in_fence
        if in_fence or not line.lstrip().startswith("|"):
            prev = line
            i += 1
            continue
        start = i
        while i < len(lines) and lines[i].lstrip().startswith("|"):
            i += 1
        opens_cleanly = start == 0 or not prev.strip()
        has_header = i - start >= 2 and bool(SEPARATOR.match(lines[start + 1]))
        if not (opens_cleanly and has_header):
            bad.append(start + 1)
        prev = lines[i - 1]
    return bad


def test_the_check_rejects_a_paragraph_inside_a_table() -> None:
    whole = "| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n"
    split = "| a | b |\n|---|---|\n| 1 | 2 |\n\nA note.\n| 3 | 4 |\n"
    assert broken_tables(whole) == []
    assert broken_tables(split) == [6]


def test_there_are_pages_to_check() -> None:
    assert ROOT / "docs" / "upgrading.md" in PAGES


@pytest.mark.parametrize("page", PAGES, ids=lambda p: str(p.relative_to(ROOT)))
def test_every_table_is_whole(page: Path) -> None:
    assert broken_tables(page.read_text(encoding="utf-8")) == []
