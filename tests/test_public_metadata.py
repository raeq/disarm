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
import itertools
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


# ── How the project presents itself ────────────────────────────────────────────────

#: The heading of the table in SECURITY.md that lists the runtime dependencies.
DEPENDENCY_TABLE = "| Crate | Used for |"

#: What each directory under ``bindings/`` is called in prose. A new binding directory
#: fails ``test_citation_names_every_binding`` until it has a name here.
BINDING_NAMES = {"cabi": "C ABI", "java": "Java", "node": "Node.js", "ruby": "Ruby"}

#: Phrases that describe a team. disarm has one maintainer.
TEAM_PHRASES = re.compile(r"small\s+team|many\s+of\s+us|maintainers\s+configure")

#: An issue or pull request number, but not a standard's name such as ``UTS#39``.
ISSUE_NUMBER = re.compile(r"(?<![A-Za-z])#\d+")


#: Optional dependencies SECURITY.md names below its table: the Python extension's and the
#: logging facade's. The others are optional only because a feature group brings them, and
#: the table lists them.
OUTSIDE_THE_TABLE = {"pyo3", "log"}


def _runtime_dependencies() -> set[str]:
    deps = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["dependencies"]
    return set(deps) - OUTSIDE_THE_TABLE


def _dependency_table(text: str) -> set[str]:
    lines = text[text.index(DEPENDENCY_TABLE) :].splitlines()[2:]
    rows = []
    for line in lines:
        if not line.startswith("|"):
            break
        rows.append(line.split("|")[1].strip().strip("`"))
    return set(rows)


def _published_prose() -> list[pathlib.Path]:
    """The Markdown a reader meets as the project's own voice: the root files and the
    docs site, without the changelog, which is history."""
    pages = [ROOT / name for name in ("README.md", "SECURITY.md", "CONTRIBUTING.md")]
    pages += [ROOT / "THREAT_MODEL.md", ROOT / "RELEASING.md", ROOT / "AGENTS.md"]
    for path in sorted((ROOT / "docs").rglob("*.md")):
        rel = path.relative_to(ROOT / "docs")
        if rel.parts[0] == "changelog" or path.is_symlink():
            continue
        pages.append(path)
    return pages


def test_security_md_lists_every_runtime_dependency() -> None:
    expected = _runtime_dependencies()
    assert len(expected) >= 9, f"Cargo.toml [dependencies] parsed to {sorted(expected)}"
    listed = _dependency_table((ROOT / "SECURITY.md").read_text(encoding="utf-8"))
    # Both halves: every runtime dependency is named, and nothing else is.
    assert listed == expected, (
        f"SECURITY.md misses {sorted(expected - listed)} and names {sorted(listed - expected)}"
    )


def test_no_page_describes_a_team() -> None:
    hits = [
        f"{path.relative_to(ROOT)}:{n}"
        for path in _published_prose()
        for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1)
        if TEAM_PHRASES.search(line)
    ]
    # A phrase can wrap across a line break, so check each page joined as well.
    hits += [
        str(path.relative_to(ROOT))
        for path in _published_prose()
        if TEAM_PHRASES.search(" ".join(path.read_text(encoding="utf-8").split()))
    ]
    assert not hits, f"disarm has one maintainer, but these pages say otherwise: {hits}"


def test_no_page_says_disarm_has_no_runtime_dependencies() -> None:
    pattern = re.compile(r"no\s+runtime\s+dependencies")
    hits = [
        str(path.relative_to(ROOT))
        for path in _published_prose()
        if pattern.search(path.read_text(encoding="utf-8"))
    ]
    assert not hits, f"Cargo.toml has {len(_runtime_dependencies())}, but: {hits}"


def test_citation_names_every_binding() -> None:
    dirs = {p.name for p in (ROOT / "bindings").iterdir() if p.is_dir()}
    assert dirs == set(BINDING_NAMES), f"bindings/ holds {sorted(dirs)}; name each one"
    abstract = " ".join(_citation_abstract().split())
    missing = [name for name in [*BINDING_NAMES.values(), "Python"] if name not in abstract]
    assert not missing, f"CITATION.cff's abstract does not name {missing}: {abstract!r}"


def _citation_abstract() -> str:
    """The folded ``abstract: >-`` block: its indented lines, up to the next key."""
    text = (ROOT / "CITATION.cff").read_text(encoding="utf-8")
    block = text[text.index("abstract:") :].splitlines()[1:]
    return "\n".join(itertools.takewhile(lambda line: line.startswith("  "), block))


def test_no_doc_calls_a_shipped_binding_future() -> None:
    pattern = re.compile(
        r"more language bindings will be added|Python is the first binding|as bindings land",
        re.IGNORECASE,
    )
    hits = [
        name
        for name in ("AGENTS.md", "RELEASING.md")
        if pattern.search(" ".join((ROOT / name).read_text(encoding="utf-8").split()))
    ]
    assert not hits, f"these describe a binding that already ships as future: {hits}"


def test_threat_model_carries_no_issue_numbers() -> None:
    text = (ROOT / "THREAT_MODEL.md").read_text(encoding="utf-8")
    hits = [
        f"THREAT_MODEL.md:{n}: {m.group()}"
        for n, line in enumerate(text.splitlines(), 1)
        for m in ISSUE_NUMBER.finditer(line)
    ]
    assert not hits, f"the threat model states each fact in words, not by number: {hits}"


def test_the_readme_shows_ci_status() -> None:
    badge = "https://github.com/raeq/disarm/actions/workflows/ci.yml/badge.svg?branch=main"
    for path in SINK_DOCS:
        head = (ROOT / path).read_text(encoding="utf-8").split("\n## ", 1)[0]
        assert badge in head, f"{path} shows no CI status badge above its first section"


def test_the_code_of_conduct_is_the_covenant_and_contributing_links_it() -> None:
    conduct = (ROOT / "CODE_OF_CONDUCT.md").read_text(encoding="utf-8")
    assert "Contributor Covenant" in conduct and "version 2.1" in conduct
    assert "[INSERT CONTACT METHOD]" not in conduct, "the enforcement contact is unset"
    contributing = (ROOT / "CONTRIBUTING.md").read_text(encoding="utf-8")
    assert "CODE_OF_CONDUCT.md" in contributing, "CONTRIBUTING.md does not link the code"
