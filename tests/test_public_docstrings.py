"""Public docstrings say what an item does, not which issue changed it.

``help(disarm.canonicalize)`` and an IDE hover show the docstring, so it is the first thing a
reader sees. An issue number there sends the reader to a tracker to learn what the sentence
should have said; the history belongs in the changelog, commit messages and ``#`` comments.

Two surfaces are read. At runtime, every name in ``disarm.__all__`` and the public members of
every public class, as ``help()`` shows them, whether the docstring was written in Python or
in a Rust ``///`` comment. Statically, the docstrings in the ``.pyi`` stubs, because an IDE
hover reads the stub before the module.

Each docstring's summary (its text up to the first blank line) is one sentence. Unicode
standards keep their own numbering: ``UAX #9`` is not an issue reference.
"""

from __future__ import annotations

import ast
import inspect
import re
from collections.abc import Iterator
from pathlib import Path

import pytest

import disarm
import disarm.codec
import disarm.files
import disarm.normalization
import disarm.security

PACKAGE = Path(__file__).resolve().parent.parent / "python" / "disarm"

#: ``#1298`` is an issue; ``UAX #9`` and ``UTS #39`` are Unicode standards.
ISSUE_REF = re.compile(r"(?<!UAX )(?<!UTS )(?<!UTR )(?<!TR )#\d+")

#: A sentence ends at ``.``, ``!`` or ``?`` followed by a space and a capital, a backtick
#: or a parenthesis. The abbreviations are masked first, so ``e.g. NFC`` is one sentence.
SENTENCE_BREAK = re.compile(r"[.!?]\s+[A-Z`(]")
ABBREVIATIONS = re.compile(r"\b(?:e\.g|i\.e|etc|vs|cf)\.")

PUBLIC_MODULES = (disarm, disarm.codec, disarm.files, disarm.normalization, disarm.security)


def _own_doc(member: object) -> str | None:
    """The docstring written for ``member``, not the one its type carries."""
    doc = getattr(member, "__doc__", None)
    if not isinstance(doc, str) or doc == type(member).__doc__:
        return None
    return inspect.cleandoc(doc)


def _runtime_docs() -> Iterator[tuple[str, str]]:
    for module in PUBLIC_MODULES:
        yield module.__name__, inspect.cleandoc(module.__doc__ or "")
    for name in disarm.__all__:
        obj = getattr(disarm, name)
        if not (inspect.isclass(obj) or callable(obj)):
            continue  # a constant's __doc__ is its type's
        yield name, inspect.getdoc(obj) or ""
        if inspect.isclass(obj):
            for attr, member in vars(obj).items():
                if attr.startswith("_"):
                    continue
                doc = _own_doc(member)
                if doc and doc != inspect.getdoc(obj):
                    yield f"{name}.{attr}", doc


def _stub_docs() -> Iterator[tuple[str, str]]:
    """Docstrings of the public definitions in the stubs, nested ones included."""

    def walk(nodes: list[ast.stmt], prefix: str) -> Iterator[tuple[str, str]]:
        for node in nodes:
            if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
                continue
            if node.name.startswith("_"):
                continue
            doc = ast.get_docstring(node)
            if doc:
                yield f"{prefix}{node.name}", doc
            if isinstance(node, ast.ClassDef):
                yield from walk(node.body, f"{prefix}{node.name}.")

    for stub in sorted(PACKAGE.glob("*.pyi")):
        tree = ast.parse(stub.read_text(encoding="utf-8"))
        yield from walk(tree.body, f"{stub.name}::")


def _all_docs() -> list[tuple[str, str]]:
    return [*_runtime_docs(), *_stub_docs()]


def _summary(doc: str) -> str:
    return " ".join(doc.strip().split("\n\n")[0].split())


def test_no_public_docstring_cites_an_issue() -> None:
    offenders = {name: ISSUE_REF.findall(doc) for name, doc in _all_docs() if ISSUE_REF.search(doc)}
    total = sum(len(refs) for refs in offenders.values())
    assert not offenders, (
        f"{total} issue references in {len(offenders)} public docstrings. Say in words what "
        f"the reference carried, or delete it; the history is in the changelog: {offenders}"
    )


def test_every_public_summary_is_one_sentence() -> None:
    offenders = {}
    for name, doc in _all_docs():
        summary = _summary(doc)
        if not summary:
            continue
        masked = ABBREVIATIONS.sub("eg", summary)
        if SENTENCE_BREAK.search(masked) or not summary.endswith((".", ":")):
            offenders[name] = summary
    assert not offenders, f"a summary is one sentence ending in a full stop: {offenders}"


def test_the_check_reads_both_surfaces() -> None:
    """A walk that found nothing would pass both tests above forever."""
    runtime = dict(_runtime_docs())
    stubs = dict(_stub_docs())
    assert len(runtime) > 150, len(runtime)
    assert "canonicalize" in runtime and "Text.canonicalize" in runtime
    assert "transliterate" in runtime  # a Rust `///` docstring
    assert any(name.startswith("_text.pyi::Text.") for name in stubs), sorted(stubs)


@pytest.mark.parametrize(
    ("text", "found"),
    [
        ("Fold case (#433).", ["#433"]),
        ("See #1298 and #1299.", ["#1298", "#1299"]),
        ("All twelve UAX #9 controls.", []),
        ("The UTS #39 skeleton and UTS #46 mapping.", []),
    ],
)
def test_the_issue_pattern_matches_what_it_is_for(text: str, found: list[str]) -> None:
    assert ISSUE_REF.findall(text) == found


@pytest.mark.parametrize(
    ("summary", "one"),
    [
        ("Fold case.", True),
        ("Reject a value, e.g. NFX, that names no form.", True),
        ("Base exception. Subclass of ValueError.", False),
        ("Strip `U+202E`. `strip_bidi` keeps order.", False),
    ],
)
def test_the_sentence_pattern_matches_what_it_is_for(summary: str, one: bool) -> None:
    masked = ABBREVIATIONS.sub("eg", summary)
    assert (SENTENCE_BREAK.search(masked) is None) is one
