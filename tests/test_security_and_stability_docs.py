"""#725/#733/#735/#744 — the security and stability pages say what the library does.

Four corrections, one shape: a page stated a property that was true of a *neighbour* of
the thing it described. The CVE matrix answered for a line where the CVE is about a file,
`catalog_key` exempted two scripts that are not exempt, the printable-ASCII rewrites lived
only in a Rust comment, and the stability contract covered three of the eight functions its
own gate watches.
"""

from __future__ import annotations

import ast
from pathlib import Path

import pytest

import disarm

ROOT = Path(__file__).resolve().parent.parent
LIMITATIONS = ROOT / "docs" / "limitations.md"
RUST_API = ROOT / "docs" / "RUST_API.md"

#: The printable ASCII characters TR39 lists as sources, and what they fold to (#725).
#: Since #1236 they fold in `skeleton_key` only.
ASCII_REWRITES = {"|": "l", '"': "''", "`": "'"}

#: The surfaces that applied them until #1236, and those that never did.
TEXT_SURFACES = {
    "canonicalize": disarm.canonicalize,
    "canonicalize_strict": disarm.canonicalize_strict,
    "strip_obfuscation": disarm.strip_obfuscation,
    "normalize_confusables": disarm.normalize_confusables,
    "catalog_key": disarm.catalog_key,
    "search_key": disarm.search_key,
    "sort_key": disarm.sort_key,
    "ml_normalize": disarm.ml_normalize,
    # A non-default policy ran the whole latin table on the raw text, the three included.
    "search_key(tr39)": lambda t: disarm.search_key(t, digit_policy="tr39"),
    "sort_key(preserve)": lambda t: disarm.sort_key(t, digit_policy="preserve"),
}


def test_no_text_surface_rewrites_printable_ascii() -> None:
    """#725, then #1236 — the set's completeness, not just its rows.

    #725 listed the three a text surface rewrote. #1236 moved them to the skeleton, so the
    set a text surface rewrites is empty, and a row that joins it fails here before the
    limitations page goes silently stale.
    """
    found: dict[str, set[str]] = {}
    for name, fn in TEXT_SURFACES.items():
        for code in range(0x21, 0x7F):
            char = chr(code)
            out = fn(char)
            if out != char and out != char.lower():
                found.setdefault(char, set()).add(name)
    assert found == {}


def test_skeleton_key_rewrites_those_three_and_its_prototype_classes() -> None:
    """The skeleton is where the three went, beside `I` and, under `tr39`, `0` and `1`."""
    for policy, extra in (("numeric", {"I"}), ("tr39", {"I", "0", "1"})):
        rewritten = {
            chr(code)
            for code in range(0x21, 0x7F)
            if disarm.skeleton_key(chr(code), digit_policy=policy)
            not in (chr(code), chr(code).lower())
        }
        assert rewritten == set(ASCII_REWRITES) | extra, policy


@pytest.mark.parametrize(("char", "expected"), sorted(ASCII_REWRITES.items()))
def test_the_skeleton_rewrites(char: str, expected: str) -> None:
    assert disarm.skeleton_key(char) == expected


@pytest.mark.parametrize("name", sorted(TEXT_SURFACES))
@pytest.mark.parametrize("char", sorted(ASCII_REWRITES))
def test_the_text_surfaces_do_not(name: str, char: str) -> None:
    assert TEXT_SURFACES[name](char) == char


def test_the_limitations_page_names_all_three() -> None:
    """Each character in its own row, by code point.

    The first version of this asserted ``... or "U+007C" in page``, which is true for
    every iteration once the `|` row exists — so it would have passed with `"` and
    `` ` `` missing entirely (#856 review). Matching on the code point also side-steps
    the `\\|` the Markdown table needs for the pipe.
    """
    page = LIMITATIONS.read_text(encoding="utf-8")
    section = page[page.index("Only `skeleton_key` rewrites printable ASCII") :]
    section = section[: section.index("\n## ")]
    for char, becomes in ASCII_REWRITES.items():
        code_point = f"U+{ord(char):04X}"
        assert code_point in section, f"the #725 table no longer names {char!r} ({code_point})"
        assert f"`{becomes}`" in section, (
            f"the table names {code_point} but not what it becomes ({becomes!r})"
        )


@pytest.mark.parametrize(
    ("spoof", "latin", "keys_as"),
    [("раураl", "paypal", "raural"), ("аррlе", "apple", "arrle")],
)
def test_catalog_key_does_not_collide_cyrillic_with_its_latin_lookalike(
    spoof: str, latin: str, keys_as: str
) -> None:
    """#735 — the docstring claimed these collide. They do not.

    A romanization is a *sound*, not a shape, so a letter that looks like one Latin
    letter routinely keys as a different one.
    """
    assert disarm.catalog_key(spoof) == keys_as
    assert disarm.catalog_key(spoof) != disarm.catalog_key(latin)


def test_the_catalog_key_warning_no_longer_claims_the_exemption() -> None:
    """#735 — the sentence that was wrong, asserted gone rather than assumed fixed."""
    doc = disarm.catalog_key.__doc__ or ""
    assert "Cyrillic and Greek lookalikes do collide" not in doc
    assert "not the exception this warning used to claim" in doc


def test_every_watched_function_carries_a_stability_note() -> None:
    """#733 — the fixture watches eight and the contract covered three.

    Derived from the generator's own list, so a ninth function added there is covered on
    the day it is added rather than whenever someone next reads the page.
    """
    # Loaded by path rather than by mutating `sys.path`, which never gets restored and
    # leaks into every later test in the session. The rest of this suite loads scripts
    # the same way (#856 review).
    import importlib.util

    spec = importlib.util.spec_from_file_location(
        "gen_key_fixture", ROOT / "scripts" / "gen_key_fixture.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    functions = module.FUNCTIONS

    documented: dict[str, bool] = {}
    for path in (
        ROOT / "python" / "disarm" / "_presets.py",
        *sorted((ROOT / "python" / "disarm").glob("_api*.py")),
    ):
        tree = ast.parse(path.read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if isinstance(node, ast.FunctionDef):
                doc = ast.get_docstring(node) or ""
                documented[node.name] = documented.get(node.name, False) or (
                    "**Stability.**" in doc
                )

    missing = [name for name in functions if not documented.get(name)]
    assert not missing, (
        f"watched by tests/test_key_stability.py and carrying no stability note: {missing}. "
        "A reader asking 'may I store this?' gets no answer for these."
    )


def test_the_contract_says_it_covers_all_eight() -> None:
    """#733 — the page, not only the docstrings."""
    page = RUST_API.read_text(encoding="utf-8")
    assert "The contract extends to all eight" in page
    assert "the contract did not cover" in page
