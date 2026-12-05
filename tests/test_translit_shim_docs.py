"""The translit-rs shim's README names every 0.8.1 name that disarm no longer exports.

``packaging/translit-rs-deprecation`` is the ``translit-rs`` 0.8.2 shim: it depends on
``disarm>=0.9.0,<1`` and re-exports ``disarm.__all__``. Its README said the transform API,
``slugify()`` included, was unchanged. Three names had been gone since disarm 0.9.1, and
#1268 removed eleven more in 0.21.0, so a new install of ``translit-rs`` could not import
14 of them, and nothing noticed.

``tests/fixtures/translit_rs_0_8_1_all.json`` is ``translit.__all__`` from
``translit-rs==0.8.1``, the last functional release, as PyPI serves it (165 names). That
release is frozen, so the list never changes. Each name must either still import from the
shim, loaded from this tree over the disarm under test, or appear in the shim's README, which
says what to use instead.
"""

from __future__ import annotations

import importlib.util
import json
import tomllib
import warnings
from pathlib import Path
from types import ModuleType

ROOT = Path(__file__).resolve().parent.parent
SHIM = ROOT / "packaging" / "translit-rs-deprecation"
OLD_NAMES: list[str] = json.loads(
    (ROOT / "tests" / "fixtures" / "translit_rs_0_8_1_all.json").read_text(encoding="utf-8")
)


def load_shim() -> ModuleType:
    """The shim's ``translit`` package, under a private name so no ``translit`` is cached."""
    spec = importlib.util.spec_from_file_location(
        "_translit_shim_under_test", SHIM / "translit" / "__init__.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", DeprecationWarning)
        spec.loader.exec_module(module)
    return module


def gone() -> list[str]:
    shim = load_shim()
    return [name for name in OLD_NAMES if not hasattr(shim, name)]


def test_the_shim_keeps_its_own_alias() -> None:
    shim = load_shim()
    assert shim.TranslitError is shim.DisarmError
    assert "TranslitError" not in gone()


def test_the_fixture_is_translit_rs_0_8_1() -> None:
    assert len(OLD_NAMES) == 165
    assert "slugify" in OLD_NAMES
    assert "transliterate" in OLD_NAMES


def test_the_readme_names_every_removed_name() -> None:
    readme = (SHIM / "README.md").read_text(encoding="utf-8")
    assert [name for name in gone() if f"`{name}`" not in readme] == []


def test_the_readme_counts_the_removed_names() -> None:
    readme = " ".join((SHIM / "README.md").read_text(encoding="utf-8").split())
    assert f"{len(gone())} of the {len(OLD_NAMES)} names" in readme


def test_the_shim_docs_do_not_call_the_api_unchanged() -> None:
    for page in (SHIM / "README.md", SHIM / "translit" / "__init__.py"):
        text = " ".join(page.read_text(encoding="utf-8").split())
        assert "unchanged" not in text, page


def test_every_place_names_the_same_shim_version() -> None:
    """A half-done bump publishes a wheel whose warning and README name another release."""
    project = tomllib.loads((SHIM / "pyproject.toml").read_text(encoding="utf-8"))
    version = project["project"]["version"]
    shim = load_shim()
    assert shim.__version__ == version
    readme = (SHIM / "README.md").read_text(encoding="utf-8")
    assert f"`translit-rs {version}` is a thin compatibility shim" in readme
    init = (SHIM / "translit" / "__init__.py").read_text(encoding="utf-8")
    assert f"This {version} release is a thin compatibility shim" in init
    assert f"This translit-rs {version} shim re-exports disarm" in init
    workflow = (ROOT / ".github" / "workflows" / "publish-translit-rs.yml").read_text(
        encoding="utf-8"
    )
    assert f"name: Build translit-rs {version}" in workflow
    assert f"name: Publish translit-rs {version}" in workflow
