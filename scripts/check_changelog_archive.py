#!/usr/bin/env python3
"""Is a `CHANGELOG.md` edit only released sections moved, verbatim, to `docs/changelog/`?

CI's *CHANGELOG.md is written only by a release* step fails a pull request that edits
`CHANGELOG.md` without consuming fragments, because that is what a hand-written entry
looks like. Moving an older minor series out to its archive page consumes no fragment
either, so the step asks this script whether the edit is that move and nothing else:

* the text above the first release is unchanged, except the one `Releases before …`
  line, which may be rewritten to name the new cut;
* every section still in the file is unchanged, and in the same order;
* at least one section left, and every one that left is a released section
  (`## [X.Y.Z] — YYYY-MM-DD`);
* each one that left is found, line for line, on `docs/changelog/<X.Y>.md` at the pull
  request's head, more times than on the base: the same pull request added or extended
  that page with it. Sections of one series appear there in the order they left.

Blank lines between sections are separators, not content, so the release now last in
the file may lose the blank line that used to precede the next one.

    python scripts/check_changelog_archive.py [BASE-REF]   # default: origin/main

compares `HEAD` with its merge base with `BASE-REF`, prints what moved where, and exits 0
for a pure move, 1 otherwise.
"""

from __future__ import annotations

import re
import subprocess
import sys
from collections.abc import Mapping

CHANGELOG = "CHANGELOG.md"
ARCHIVE = "docs/changelog"

#: Any level-2 bracketed heading starts a section: `## [0.21.0] — …`, `## [Unreleased]`.
SECTION = re.compile(r"## \[")
#: A section that may move: a release with its version and date.
RELEASED = re.compile(r"## \[(\d+)\.(\d+)\.(\d+)\] — \d{4}-\d{2}-\d{2}\n")
#: The one line above the releases that a move may rewrite.
POINTER = "Releases before "


def split(text: str) -> tuple[list[str], list[list[str]]]:
    """The lines above the first section, and each section's lines (heading first)."""
    preamble: list[str] = []
    sections: list[list[str]] = []
    for line in text.splitlines(keepends=True):
        if SECTION.match(line):
            sections.append([line])
        elif sections:
            sections[-1].append(line)
        else:
            preamble.append(line)
    return preamble, sections


def content(section: list[str]) -> str:
    """The section without the blank lines that separate it from the next one."""
    end = len(section)
    while end > 1 and section[end - 1] in ("\n", "\r\n"):
        end -= 1
    text = "".join(section[:end])
    return text if text.endswith("\n") else text + "\n"


def page_for(heading: str) -> str | None:
    """`docs/changelog/0.20.md` for `## [0.20.0] — …`; `None` for an unreleased heading."""
    m = RELEASED.fullmatch(heading if heading.endswith("\n") else heading + "\n")
    return f"{ARCHIVE}/{m[1]}.{m[2]}.md" if m else None


def occurrences(text: str, page: str) -> list[int]:
    """Where `text` starts a line of `page`, as offsets into `page`."""
    haystack, needle = "\n" + page + ("" if page.endswith("\n") else "\n"), "\n" + text
    found, start = [], haystack.find(needle)
    while start != -1:
        found.append(start)
        start = haystack.find(needle, start + 1)
    return found


def problems(
    old: str, new: str, old_pages: Mapping[str, str], new_pages: Mapping[str, str]
) -> list[str]:
    """Why `old` → `new` is not a pure move into the pages; empty when it is one.

    `old_pages` and `new_pages` map `docs/changelog/<X.Y>.md` paths to their text on the
    base and at the head; a page absent from a mapping does not exist there.
    """
    found: list[str] = []
    old_pre, old_sections = split(old)
    new_pre, new_sections = split(new)

    changed = [i for i, (a, b) in enumerate(zip(old_pre, new_pre, strict=False)) if a != b]
    pointer_only = len(changed) <= 1 and all(
        old_pre[i].startswith(POINTER) and new_pre[i].startswith(POINTER) for i in changed
    )
    if len(old_pre) != len(new_pre) or not pointer_only:
        found.append(
            f"{CHANGELOG}: the text above the first release changed; a move may rewrite only "
            f"the `{POINTER}…` line"
        )

    index = {section[0]: i for i, section in enumerate(old_sections)}
    kept: set[int] = set()
    last = -1
    for section in new_sections:
        heading = section[0].rstrip("\n")
        i = index.get(section[0])
        if i is None:
            found.append(f"{heading}: not in the base {CHANGELOG}; a move adds no section")
            continue
        if i <= last:
            found.append(f"{heading}: out of order; a move reorders nothing")
        elif content(section) != content(old_sections[i]):
            found.append(f"{heading}: edited; a move leaves the sections it keeps unchanged")
        kept.add(i)
        last = max(last, i)

    removed = [section for i, section in enumerate(old_sections) if i not in kept]
    if not removed and not found:
        found.append(f"{CHANGELOG}: no released section left the file, so this is not a move")

    previous: dict[str, int] = {}
    for section in removed:
        heading = section[0].rstrip("\n")
        path = page_for(section[0])
        if path is None:
            found.append(f"{heading}: not a released section, so it cannot move to the archive")
            continue
        text = content(section)
        here = occurrences(text, new_pages.get(path, ""))
        if len(here) <= len(occurrences(text, old_pages.get(path, ""))):
            found.append(
                f"{heading}: not added to {path} verbatim; every removed line has to arrive "
                "there unchanged, in the same pull request"
            )
            continue
        if path in previous and here[-1] < previous[path]:
            found.append(f"{heading}: on {path} in a different order from {CHANGELOG}'s")
        previous[path] = here[-1]
    return found


def git(*args: str) -> str:
    return subprocess.run(  # noqa: S603 — fixed argv
        ["git", "--no-optional-locks", *args], check=True, capture_output=True, text=True
    ).stdout


def file_at(rev: str, path: str) -> str | None:
    result = subprocess.run(  # noqa: S603 — fixed argv
        ["git", "--no-optional-locks", "show", f"{rev}:{path}"],
        capture_output=True,
        text=True,
        check=False,
    )
    return result.stdout if result.returncode == 0 else None


def pages_at(rev: str) -> dict[str, str]:
    """Every file under `docs/changelog/` at `rev`, by path."""
    paths = git("ls-tree", "--name-only", rev, "--", f"{ARCHIVE}/").split("\n")
    pages = {path: file_at(rev, path) for path in paths if path}
    return {path: text for path, text in pages.items() if text is not None}


def main(argv: list[str]) -> int:
    base_ref = argv[1] if len(argv) > 1 else "origin/main"
    base = git("merge-base", base_ref, "HEAD").strip()
    old, new = file_at(base, CHANGELOG) or "", file_at("HEAD", CHANGELOG) or ""
    found = problems(old, new, pages_at(base), pages_at("HEAD"))
    if found:
        print(f"{CHANGELOG} is not only released sections moved to {ARCHIVE}/:")
        for problem in found:
            print(f"  {problem}")
        return 1
    _, old_sections = split(old)
    kept = {section[0] for section in split(new)[1]}
    for section in old_sections:
        if section[0] not in kept:
            print(f"moved verbatim: {section[0].rstrip()} -> {page_for(section[0])}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
