"""Nothing in the core is filled by inserting at its front (#1246).

`inspect_anomalies` put each decoded payload at the front of its findings with
`findings.insert(0, f)`, which moves every finding already there. One payload per finding made
it quadratic: 170,000 findings took 12 s. `tests/test_growth_census.py` measures the cost;
this test stops the idiom before anything is measured, and costs milliseconds.

The census of call sites is read from the source, so a new one fails here on the commit that
adds it. A site is allowed only with a reason, and only as often as it occurs.
"""

from __future__ import annotations

import re
from collections import Counter
from pathlib import Path

SRC = Path(__file__).resolve().parent.parent / "src"
FRONT_INSERT = re.compile(r"\.insert\(\s*0\s*,")

#: (file, the line stripped) -> (times it may occur, why it is not a loop that fills a buffer).
ALLOWED: dict[tuple[str, str], tuple[int, str]] = {
    ("filename.rs", "final_name.insert(0, '_');"): (
        2,
        "one `_`, once per name, in front of a stem that is a Windows device name",
    ),
}


def _front_inserts() -> Counter[tuple[str, str]]:
    found: Counter[tuple[str, str]] = Counter()
    for path in sorted(SRC.rglob("*.rs")):
        for line in path.read_text(encoding="utf-8").splitlines():
            code = line.strip()
            if code.startswith("//") or not FRONT_INSERT.search(code):
                continue
            found[(path.relative_to(SRC).as_posix(), code)] += 1
    return found


def test_no_new_insert_at_the_front() -> None:
    found = _front_inserts()
    unexpected = {site: n for site, n in found.items() if n > ALLOWED.get(site, (0, ""))[0]}
    assert not unexpected, (
        "`.insert(0, ..)` moves everything after it, so in a loop it is quadratic (#1246). "
        f"Build in order and reverse, splice once, or use a VecDeque: {unexpected}"
    )


def test_every_allowance_is_still_used() -> None:
    """An allowance for a line that is gone would let the next one in unread."""
    found = _front_inserts()
    stale = {site: n for site, (n, _) in ALLOWED.items() if found.get(site, 0) != n}
    assert not stale, stale
