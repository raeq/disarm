#!/usr/bin/env python3
"""Fail when a rendered rustdoc page of the `disarm` crate cites an issue number.

The public docs say what an item does; which issue changed it belongs in the commit
message, the changelog fragment or a `//` comment. This reads the HTML that
`cargo doc --no-deps` writes, so it sees what docs.rs shows: an item's own `///` text,
the `//!` text of its module, and the doc comment of a `pub use` that rustdoc copies onto
every item the re-export names. A source-level grep would miss the last of those.

A Unicode standard number (`UAX #9`, `UTS #39`, `UTR #36`, `TR #15`) is not an issue
number and is not counted.

Usage:
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
    python scripts/check_rustdoc_issue_refs.py [target/doc/disarm]
"""

from __future__ import annotations

import html
import re
import sys
from pathlib import Path

DEFAULT_ROOT = Path("target") / "doc" / "disarm"

ISSUE_REF = re.compile(r"(?<!UAX )(?<!UTS )(?<!UTR )(?<!TR )#\d+")
_NOT_TEXT = re.compile(r"<(script|style)\b.*?</\1>", re.S | re.I)
_TAG = re.compile(r"<[^>]+>")

# Fewer pages than this means the build is missing or partial, not clean.
MIN_PAGES = 50


def page_text(markup: str) -> str:
    """The text a reader sees on a page: no tags, scripts or styles, entities decoded."""
    return " ".join(html.unescape(_TAG.sub(" ", _NOT_TEXT.sub(" ", markup))).split())


def findings(root: Path) -> tuple[int, list[str]]:
    """The number of pages read, and one line per issue reference found on them."""
    pages = sorted(root.rglob("*.html"))
    found = []
    for page in pages:
        text = page_text(page.read_text(encoding="utf-8"))
        for m in ISSUE_REF.finditer(text):
            context = text[max(0, m.start() - 60) : m.end() + 20]
            found.append(f"{page.relative_to(root)}: {m.group()}: ...{context}...")
    return len(pages), found


def main(argv: list[str]) -> int:
    root = Path(argv[1]) if len(argv) > 1 else DEFAULT_ROOT
    pages, found = findings(root)
    if pages < MIN_PAGES:
        print(f"{root}: {pages} rendered pages, expected at least {MIN_PAGES}; run cargo doc first")
        return 1
    if found:
        print(f"{len(found)} issue reference(s) in the rendered rustdoc of {root}:")
        print("\n".join(found))
        print("Say what the item does instead; the issue belongs in the commit message.")
        return 1
    print(f"{pages} rendered pages, no issue reference")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
