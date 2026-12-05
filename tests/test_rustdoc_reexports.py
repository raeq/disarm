"""A doc comment on a re-export of several items lands on every one of them.

rustdoc copies a ``pub use`` statement's doc comment onto each item the statement names.
One block above ``pub use crate::smuggled::{decode_smuggled, Payload, PayloadScheme};``
described ``decode_smuggled``, so the ``Payload`` and ``PayloadScheme`` pages on docs.rs
opened with the function's description. A re-export of several items carries no doc
comment; each item is documented where it is defined.
"""

from __future__ import annotations

import re
from pathlib import Path

SRC = Path(__file__).resolve().parent.parent / "src"

#: A ``pub use`` statement up to its semicolon, possibly over several lines.
REEXPORT = re.compile(r"^[ \t]*pub use [^;]*;", re.MULTILINE)


def _documented_multi_reexports(source: str) -> list[str]:
    found = []
    for m in REEXPORT.finditer(source):
        statement = m.group(0)
        names = re.search(r"\{([^}]*)\}", statement)
        if not names or len([n for n in names.group(1).split(",") if n.strip()]) < 2:
            continue
        above = [
            line.strip()
            for line in source[: m.start()].rstrip("\n").splitlines()[-3:]
            if not line.strip().startswith("#[")
        ]
        if above and above[-1].startswith("///"):
            found.append(" ".join(statement.split()))
    return found


def _multi_reexports() -> list[str]:
    return [
        m.group(0)
        for path in SRC.rglob("*.rs")
        for m in REEXPORT.finditer(path.read_text(encoding="utf-8"))
        if re.search(r"\{[^}]*,[^}]*\}", m.group(0))
    ]


def test_no_reexport_of_several_items_carries_a_doc_comment() -> None:
    offenders = [
        f"{path.relative_to(SRC.parent)}: {statement}"
        for path in sorted(SRC.rglob("*.rs"))
        for statement in _documented_multi_reexports(path.read_text(encoding="utf-8"))
    ]
    assert not offenders, "\n".join(offenders)


def test_the_scan_sees_reexports() -> None:
    """A pattern that matched nothing would make the gate above vacuous."""
    assert len(_multi_reexports()) >= 3, _multi_reexports()


def test_the_scan_finds_the_shape_it_is_for() -> None:
    documented = "/// Decode a run.\npub use crate::smuggled::{decode_smuggled, Payload};\n"
    attributed = "/// Decode a run.\n#[doc(inline)]\npub use crate::m::{a, b};\n"
    single = "/// Decode a run.\npub use crate::smuggled::decode_smuggled;\n"
    bare = "pub use crate::smuggled::{decode_smuggled, Payload};\n"
    assert _documented_multi_reexports(documented)
    assert _documented_multi_reexports(attributed)
    assert not _documented_multi_reexports(single)
    assert not _documented_multi_reexports(bare)
