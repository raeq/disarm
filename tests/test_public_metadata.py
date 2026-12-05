"""The surfaces an evaluator reads first agree with each other and with the code.

The docs.rs crate page, the two package manifests, the Python package docstring and
the CLI's ``--help`` each say in one line what disarm is. They had drifted apart: the
manifests led with canonicalization and confusable analysis for text security, while
the crate page, the docstring and the CLI still said "Fast Unicode transliteration and
text normalization". The README said disarm "performs no escaping" while the API
exported ``escape_html`` and ``percent_encode``; a module doc called the shipped C ABI
"planned"; and the classifiers paired ``OS Independent`` with three platforms.
"""

from __future__ import annotations

import ast
import pathlib
import re
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent

#: The clause every one-line description of disarm starts with.
LEAD = "Unicode canonicalization and TR39 visual confusable analysis"

#: The README bullet that says where escaping belongs, and its generated copy.
SINK_DOCS = ("README.md", "docs/index.md")
ENCODERS = ("escape_html", "percent_encode")


def _crate_doc_first_line() -> str:
    first = (ROOT / "src" / "lib.rs").read_text(encoding="utf-8").splitlines()[0]
    assert first.startswith("//! "), first
    return first.removeprefix("//! ")


def _toml_description(path: str) -> str:
    data = tomllib.loads((ROOT / path).read_text(encoding="utf-8"))
    section = data["package"] if "package" in data else data["project"]
    return section["description"]


def _package_docstring() -> str:
    tree = ast.parse((ROOT / "python" / "disarm" / "__init__.py").read_text(encoding="utf-8"))
    doc = ast.get_docstring(tree)
    assert doc, "python/disarm/__init__.py has no module docstring"
    return doc.splitlines()[0].removeprefix("disarm: ")


def _cli_description() -> str:
    tree = ast.parse((ROOT / "python" / "disarm" / "__main__.py").read_text(encoding="utf-8"))
    for node in ast.walk(tree):
        if isinstance(node, ast.Call) and getattr(node.func, "attr", "") == "ArgumentParser":
            for kw in node.keywords:
                if kw.arg == "description" and isinstance(kw.value, ast.Constant):
                    return str(kw.value.value)
    raise AssertionError("no ArgumentParser(description=...) in python/disarm/__main__.py")


def test_every_one_line_description_leads_with_the_same_clause() -> None:
    surfaces = {
        "src/lib.rs line 1 (docs.rs)": _crate_doc_first_line(),
        "Cargo.toml description": _toml_description("Cargo.toml"),
        "pyproject.toml description": _toml_description("pyproject.toml"),
        "python/disarm/__init__.py docstring": _package_docstring(),
        "disarm --help": _cli_description(),
    }
    wrong = {where: text for where, text in surfaces.items() if not text.startswith(LEAD)}
    assert not wrong, f"these do not start with {LEAD!r}: {wrong}"


def test_no_public_doc_calls_the_c_abi_planned() -> None:
    assert (ROOT / "bindings" / "cabi" / "Cargo.toml").exists(), "the C ABI no longer ships"
    pattern = re.compile(r"planned\s+C[- ]?ABI", re.IGNORECASE)
    files = [*ROOT.joinpath("src").rglob("*.rs"), *ROOT.joinpath("docs").rglob("*.md")]
    files.append(ROOT / "README.md")
    hits = [
        f"{path.relative_to(ROOT)}:{n}"
        for path in files
        for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1)
        if pattern.search(line)
    ]
    assert not hits, f"the C ABI ships as bindings/cabi, but these call it planned: {hits}"


def test_classifiers_do_not_pair_os_independent_with_a_platform() -> None:
    project = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))["project"]
    systems = [c for c in project["classifiers"] if c.startswith("Operating System ::")]
    platforms = [c for c in systems if c != "Operating System :: OS Independent"]
    assert platforms, "the wheels are per-platform builds; name the platforms"
    assert "Operating System :: OS Independent" not in systems, systems


def _sink_bullet(path: str) -> str:
    text = (ROOT / path).read_text(encoding="utf-8")
    start = text.index("**Not an output sanitizer.**")
    end = text.find("\n> - ", start)
    return text[start : end if end != -1 else len(text)]


def test_the_readme_names_the_encoders_it_ships() -> None:
    api = (ROOT / "src" / "api" / "text.rs").read_text(encoding="utf-8")
    shipped = [name for name in ENCODERS if f"pub fn {name}(" in api]
    # Both halves: the encoders exist, and every copy of the bullet names them and no
    # longer says disarm as a whole does no escaping.
    assert shipped == list(ENCODERS), f"src/api/text.rs no longer defines {ENCODERS}"
    for path in SINK_DOCS:
        bullet = _sink_bullet(path)
        assert "It performs no escaping" not in bullet, path
        missing = [name for name in ENCODERS if f"`{name}`" not in bullet]
        assert not missing, f"{path} does not name {missing}"
