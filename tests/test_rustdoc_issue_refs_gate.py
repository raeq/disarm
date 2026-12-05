"""CI fails a public Rust doc that cites an issue number, and a broken rustdoc link.

`scripts/check_rustdoc_issue_refs.py` reads the pages `cargo doc --no-deps` renders, so it
sees what docs.rs shows, including the doc comment rustdoc copies from a `pub use` onto
each item it re-exports. The `rustdoc` job in `ci.yml` builds the docs with
`RUSTDOCFLAGS="-D warnings"`, which rejects a broken intra-doc link, then runs the
checker; `all-ok` requires the job. The Python half of the rule is
`tests/test_public_docstrings.py`.

Building the docs takes minutes, so these tests run the checker on pages written here and
read the workflow as text; the job itself runs the real build.
"""

from __future__ import annotations

import importlib.util
import re
import sys
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
CHECKER = ROOT / "scripts" / "check_rustdoc_issue_refs.py"
WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"


def _checker():
    spec = importlib.util.spec_from_file_location("check_rustdoc_issue_refs", CHECKER)
    assert spec and spec.loader, f"{CHECKER} is missing"
    module = importlib.util.module_from_spec(spec)
    sys.modules["check_rustdoc_issue_refs"] = module
    spec.loader.exec_module(module)
    return module


def _site(root: Path, body: str, *, pages: int | None = None) -> Path:
    """A rendered crate: `pages` clean item pages and one page carrying `body`."""
    checker = _checker()
    n = checker.MIN_PAGES if pages is None else pages
    for i in range(n):
        (root / f"fn.clean_{i}.html").write_text(
            f"<html><body><p>Fold the case of item {i}.</p></body></html>", encoding="utf-8"
        )
    (root / "fn.subject.html").write_text(
        f"<html><head><style>a {{ color: #333; }}</style></head><body>{body}</body></html>",
        encoding="utf-8",
    )
    return root


def _run(root: Path) -> int:
    return _checker().main(["check_rustdoc_issue_refs.py", str(root)])


def test_a_clean_crate_passes(tmp_path: Path) -> None:
    assert _run(_site(tmp_path, "<p>Strip bidi controls from <code>text</code>.</p>")) == 0


@pytest.mark.parametrize(
    "body",
    [
        "<p>Strip bidi controls. See #9999.</p>",
        "<p>Strip bidi controls (<a href='x'>#9999</a>).</p>",
        "<p>Folded since #12, widened by #34.</p>",
    ],
)
def test_an_issue_reference_fails(tmp_path: Path, body: str, capsys) -> None:
    assert _run(_site(tmp_path, body)) == 1
    assert "fn.subject.html" in capsys.readouterr().out


@pytest.mark.parametrize("standard", ["UAX #9", "UTS #39", "UTR #36", "TR #15"])
def test_a_unicode_standard_number_is_not_an_issue(tmp_path: Path, standard: str) -> None:
    assert _run(_site(tmp_path, f"<p>Reads the {standard} classes.</p>")) == 0


def test_a_missing_build_fails_rather_than_passing_empty(tmp_path: Path) -> None:
    assert _run(_site(tmp_path, "<p>Clean.</p>", pages=0)) == 1


def test_markup_is_not_text() -> None:
    text = _checker().page_text("<style>p{color:#123}</style><p title='#5'>A &amp; B</p>")
    assert text == "A & B"


def _jobs() -> dict:
    return yaml.safe_load(WORKFLOW.read_text(encoding="utf-8"))["jobs"]


def test_ci_builds_the_docs_with_warnings_denied_and_runs_the_checker() -> None:
    steps = _jobs()["rustdoc"]["steps"]
    (build,) = [s for s in steps if "cargo doc --no-deps" in str(s.get("run", ""))]
    assert build.get("env", {}).get("RUSTDOCFLAGS") == "-D warnings", build
    runs = [str(s.get("run", "")) for s in steps]
    assert any("scripts/check_rustdoc_issue_refs.py" in r for r in runs), runs
    assert runs.index(build["run"]) < next(
        i for i, r in enumerate(runs) if "check_rustdoc_issue_refs" in r
    ), "the checker must read the pages after they are built"


def test_all_ok_requires_the_rustdoc_job() -> None:
    all_ok = _jobs()["all-ok"]
    assert "rustdoc" in all_ok["needs"]
    script = all_ok["steps"][0]["run"]
    assert "needs.rustdoc.result" in script
    assert re.search(r'\[\[ "\$RUSTDOC" == "success" \]\] \|\| fail', script), script
