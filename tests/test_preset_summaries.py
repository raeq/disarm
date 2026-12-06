"""Each preset's summary says what the preset is for, in one short sentence.

A function's first doc sentence is its summary on docs.rs, in the ``api`` module's item list
and in an IDE hover. Five of the nine presets used to open with their step pipeline written
in arrows, and two said only how they differed from another preset, so a reader could not
tell which one fits a login form, a moderation queue or a search index. The pipeline is in
each Rust doc's ``# Steps`` section; the summary says what the preset is for.

The Rust summary is the doc comment's first paragraph in ``src/api/presets.rs``; the Python
summary is the docstring's. Both bindings say the same sentence.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

import disarm

PRESETS_RS = Path(__file__).resolve().parent.parent / "src" / "api" / "presets.rs"

PRESETS = (
    "canonicalize",
    "canonicalize_strict",
    "strip_obfuscation",
    "strip_format",
    "ml_normalize",
    "catalog_key",
    "search_key",
    "sort_key",
    "skeleton_key",
)

MAX_WORDS = 25
ISSUE_REF = re.compile(r"(?<!UAX )(?<!UTS )(?<!UTR )(?<!TR )#\d+")
ARROWS = ("→", "->", "=>")


def _rust_doc(name: str, item: str = "fn") -> str:
    """The `///` block directly above `pub <item> <name>`, attributes skipped."""
    lines = PRESETS_RS.read_text(encoding="utf-8").splitlines()
    (at,) = [i for i, line in enumerate(lines) if re.match(rf"pub {item} {name}\b", line)]
    doc: list[str] = []
    in_attribute = False
    for line in reversed(lines[:at]):
        stripped = line.strip()
        # A multi-line `#[deprecated(...)]` sits between the doc and the item.
        if stripped == ")]":
            in_attribute = True
            continue
        if in_attribute:
            in_attribute = not stripped.startswith("#[")
            continue
        if stripped.startswith("#["):
            continue
        if not stripped.startswith("///"):
            break
        doc.append(stripped[3:].removeprefix(" "))
    return "\n".join(reversed(doc))


def _summary(doc: str) -> str:
    return " ".join(doc.strip().split("\n\n")[0].split())


def _plain(sentence: str) -> str:
    """The sentence without its markup: links, code spans and emphasis."""
    sentence = re.sub(r"\[`?([^\]`]+)`?\]\([^)]*\)", r"\1", sentence)
    sentence = re.sub(r"\[`?([^\]`]+)`?\]", r"\1", sentence)
    return sentence.replace("`", "").replace("*", "")


def _summaries() -> list[tuple[str, str]]:
    return [
        *((f"rust {name}", _summary(_rust_doc(name))) for name in PRESETS),
        *((f"python {name}", _summary(getattr(disarm, name).__doc__ or "")) for name in PRESETS),
    ]


@pytest.mark.parametrize(("where", "summary"), [pytest.param(w, s, id=w) for w, s in _summaries()])
def test_the_summary_is_one_short_plain_sentence(where: str, summary: str) -> None:
    assert summary, f"{where} has no summary"
    assert not any(arrow in summary for arrow in ARROWS), f"{where}: an arrow: {summary}"
    assert not ISSUE_REF.search(summary), f"{where}: an issue reference: {summary}"
    words = len(_plain(summary).split())
    assert words <= MAX_WORDS, f"{where}: {words} words: {summary}"
    assert summary.endswith("."), f"{where}: not a sentence: {summary}"


@pytest.mark.parametrize("name", PRESETS)
def test_the_summary_does_not_define_a_preset_by_another(name: str) -> None:
    others = [other for other in PRESETS if other != name]
    python = getattr(disarm, name).__doc__ or ""
    for where, summary in (("rust", _summary(_rust_doc(name))), ("python", _summary(python))):
        named = [other for other in others if re.search(rf"\b{other}\b", summary)]
        assert not named, f"{where} {name} is described by {named}: {summary}"


@pytest.mark.parametrize("name", PRESETS)
def test_both_bindings_say_the_same_sentence(name: str) -> None:
    rust = _plain(_summary(_rust_doc(name)))
    python = _plain(_summary(getattr(disarm, name).__doc__ or ""))
    assert rust == python


@pytest.mark.parametrize("name", PRESETS)
def test_the_rust_steps_are_one_per_line(name: str) -> None:
    doc = _rust_doc(name)
    assert "\n# Steps\n" in f"\n{doc}\n", f"{name} has no # Steps section"
    steps = doc.split("# Steps\n", 1)[1].split("\n\n", 1)[0].splitlines()
    assert len(steps) >= 3, steps
    assert all(not any(arrow in step for arrow in ARROWS) for step in steps), steps


BUILDERS = (
    "Canonicalize",
    "CanonicalizeStrict",
    "StripObfuscation",
    "MlNormalize",
    "CatalogKey",
    "SearchKey",
    "SortKey",
)


@pytest.mark.parametrize("name", BUILDERS)
def test_a_builder_summary_names_its_preset_not_a_pipeline(name: str) -> None:
    """A builder's summary is a docs.rs list entry too; its steps are on the preset's page."""
    summary = _summary(_rust_doc(name, item="struct"))
    assert summary.startswith("Builder for "), summary
    assert not any(arrow in summary for arrow in ARROWS), f"{name}: an arrow: {summary}"
    assert not ISSUE_REF.search(summary), f"{name}: an issue reference: {summary}"


def test_the_api_module_page_has_the_preset_table() -> None:
    module = (PRESETS_RS.parent / "mod.rs").read_text(encoding="utf-8")
    header = re.search(r"^//! \| Preset \| Purpose \| Keeps \| Removes \|$", module, re.M)
    assert header, "the api module docs have no preset table"
    rows = re.findall(r"^//! \| \[`(\w+)`\]", module, re.M)
    assert sorted(rows) == sorted(PRESETS)


def test_the_reader_finds_a_violation() -> None:
    """The checks above would pass vacuously if the parser returned nothing."""
    assert len(_rust_doc("canonicalize").splitlines()) > 5
    assert _rust_doc("ml_normalize").startswith("Normalize text"), (
        "the reader stops at #[deprecated]"
    )
    assert _rust_doc("MlNormalize", item="struct").startswith("Builder for")
    assert _summary("One. Two\n\nThree") == "One. Two"
    assert _plain("[`catalog_key`](crate::api::catalog_key) and `x`") == "catalog_key and x"
