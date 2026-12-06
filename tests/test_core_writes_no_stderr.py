"""The Rust core writes nothing to stdout or stderr.

A library that prints owns a stream its caller owns. The one `eprintln!` the core had was
the poisoned-lock warning, and a poisoned registry lock is now an error the caller gets
back instead. The Python extension (`src/py/`) keeps a stderr fallback for warnings that
`warnings.warn` could not deliver; nothing else may print.

The census is read from the source, so a new print fails here on the commit that adds it.
"""

from __future__ import annotations

import re
from pathlib import Path

SRC = Path(__file__).resolve().parent.parent / "src"
PRINT = re.compile(r"\b(?:e?println|e?print|dbg)!\s*\(|\bstd::io::std(?:err|out)\b")


def _prints_outside_the_extension() -> list[str]:
    found = []
    for path in sorted(SRC.rglob("*.rs")):
        rel = path.relative_to(SRC).as_posix()
        if rel.startswith("py/"):
            continue
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            code = line.strip()
            if not code.startswith("//") and PRINT.search(code):
                found.append(f"src/{rel}:{number}: {code}")
    return found


def test_the_core_prints_nothing() -> None:
    found = _prints_outside_the_extension()
    assert not found, (
        "the core must not write to stdout or stderr; return an error, or record it with "
        f"tl_warn!/tl_error!: {found}"
    )


def test_the_extension_keeps_its_stderr_fallback() -> None:
    """The scan above reads `src/py/`'s neighbours, not an empty tree."""
    text = (SRC / "py" / "mod.rs").read_text(encoding="utf-8")
    assert "eprintln!(" in text
