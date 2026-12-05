"""Checks the compiled extension `disarm._core` against a checked-in list of what it exports.

The `#[pymodule]` registers every shim by hand, one `add_function` / `add_class` / `add`
line per name, and the Python wrapper reaches each one as `_core._name`. A registration
line lost in a refactor of the module does not fail the build; it fails only the
wrapper call that needs the name, and only if a test happens to make that call.

This file pins the whole list: each name, what kind of object it is, and for a class or
exception the module it reports and the class it derives from. `disarm.__all__` is
pinned separately, both ways, by `tests/test_api_stability.py`.

Run as a script, this file rewrites `tests/fixtures/core_module_surface.tsv`. Do that
only for an intended change to the extension's surface, and review the diff.
"""

from __future__ import annotations

import sys
from pathlib import Path

from disarm import _core

ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "tests" / "fixtures" / "core_module_surface.tsv"

HEADER = [
    "# Every name the compiled extension disarm._core exports, with its kind.",
    "# Written by tests/test_core_module_surface.py; compared by the same file.",
    "# Regenerate (only for an intended surface change): python tests/test_core_module_surface.py",
]


def _describe(obj: object) -> str:
    """The kind of one exported object, in a form stable across Python versions."""
    if isinstance(obj, type):
        where = f"{obj.__module__}.{obj.__qualname__}"
        if issubclass(obj, BaseException):
            base = obj.__bases__[0]
            return f"exception\t{where}({base.__module__}.{base.__qualname__})"
        return f"class\t{where}"
    if callable(obj):
        return "function"
    return type(obj).__name__


def _surface() -> list[str]:
    rows = [
        f"{name}\t{_describe(getattr(_core, name))}"
        for name in sorted(dir(_core))
        if not name.startswith("__")
    ]
    # The module docstring comes from the doc comment on the `#[pymodule]` fn.
    doc = _core.__doc__ or ""
    rows.append(f"__doc__\t{doc.splitlines()[0] if doc else ''}")
    return rows


def _fixture() -> list[str]:
    return [
        line
        for line in FIXTURE.read_text(encoding="utf-8").splitlines()
        if line and not line.startswith("#")
    ]


def test_the_extension_exports_exactly_the_checked_in_names() -> None:
    expected = _fixture()
    actual = _surface()
    missing = sorted(set(expected) - set(actual))
    unexpected = sorted(set(actual) - set(expected))
    assert (missing, unexpected) == ([], []), (
        f"disarm._core lost {missing} and gained {unexpected}; if that is intended, "
        "regenerate with: python tests/test_core_module_surface.py"
    )


def test_the_module_all_lists_every_exported_name() -> None:
    names = sorted(name for name in dir(_core) if not name.startswith("__"))
    assert sorted(_core.__all__) == names


def _write_fixture() -> None:
    FIXTURE.write_text("\n".join([*HEADER, *_surface()]) + "\n", encoding="utf-8")
    print(f"wrote {FIXTURE.relative_to(ROOT)}", file=sys.stderr)


if __name__ == "__main__":
    _write_fixture()
