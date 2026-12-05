"""The Rust `SanitizeFilename` builder's defaults are Python's `sanitize_filename` defaults.

`_sanitize_filename` with no keyword argument runs `SanitizeFilename::new().try_run(text)`;
the public function passes every option explicitly. Every string literal in the existing
filename tests is run through both, so the builder's `new()` cannot drift from the
documented Python defaults.
"""

from __future__ import annotations

import ast
from pathlib import Path

import pytest

import disarm
from disarm import _boundary

TESTS = Path(__file__).parent
SOURCES = (
    "test_filename.py",
    "test_filename_formal_findings.py",
    "test_filename_percent_escape.py",
    "test_filename_regressions.py",
    "test_sanitize_filename_idempotence.py",
)


def _literals() -> list[str]:
    found: set[str] = set()
    for name in SOURCES:
        tree = ast.parse((TESTS / name).read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if isinstance(node, ast.Constant) and isinstance(node.value, str):
                found.add(node.value)
    return sorted(found)


CASES = _literals()


def _outcome(fn, text: str) -> tuple[str, str]:
    try:
        return ("ok", fn(text))
    except disarm.DisarmError as exc:
        return (type(exc).__name__, str(exc))


def test_the_corpus_is_the_filename_tests() -> None:
    assert len(CASES) > 200


@pytest.mark.parametrize("text", CASES)
def test_builder_defaults_match_python_defaults(text: str) -> None:
    assert _outcome(_boundary._sanitize_filename, text) == _outcome(disarm.sanitize_filename, text)


@pytest.mark.parametrize(
    "options",
    [
        {"separator": "-"},
        {"max_length": 12},
        {"platform": "posix"},
        {"platform": "windows"},
        {"lang": "de"},
        {"preserve_extension": False},
        {"separator": "", "max_length": 8, "platform": "posix", "preserve_extension": False},
    ],
)
def test_each_option_reaches_the_builder(options: dict[str, object]) -> None:
    for text in ("Gr\u00fc\u00dfe aus M\u00fcnchen.txt", "CON.txt", "a b:c?d.tar.gz", "x" * 40):
        assert _outcome(lambda t: _boundary._sanitize_filename(t, **options), text) == _outcome(
            lambda t: disarm.sanitize_filename(t, **options), text
        )


def test_a_bad_option_reports_as_before() -> None:
    with pytest.raises(disarm.InvalidArgumentError, match="unknown language code 'zz-bogus'"):
        disarm.sanitize_filename("x", lang="zz-bogus", platform="bogus")
    with pytest.raises(disarm.InvalidArgumentError, match="platform"):
        disarm.sanitize_filename("x", platform="bogus")
