"""`unicode-normalization` is pinned exactly, and only a deliberate change moves it.

Every stored key passes through `unicode-normalization`, and `Cargo.toml` asked for it
with a caret requirement, `"0.1.26"`. 0.1.26 itself moved normalization from UCD 17.0.0
to 18.0.0 with no commit in disarm, which #1121 took on purpose and recorded with a
`KEY_SCHEMA_VERSION` bump. In this repository `tests/normalization_ucd_drift.rs` catches
the next move; a downstream build does not run it. It resolves its own 0.1.x, and a newer
one changes its keys while `KEY_SCHEMA_VERSION` stays put.

So the requirement is exact (`=0.1.26`), Dependabot never proposes the bump, and a bump
is its own pull request that moves `KEY_SCHEMA_VERSION` when keys move.
`tests/normalizers_agree.rs` holds the other normalizer in the tree, `icu_normalizer`
through `idna`, to the same answers on the code points the current UCD adds.
"""

from __future__ import annotations

import re
import tomllib
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parent.parent
CRATE = "unicode-normalization"


def _manifest() -> dict:
    return tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))


def _requirement(table: str) -> str:
    spec = _manifest()[table][CRATE]
    return spec if isinstance(spec, str) else spec["version"]


def test_the_requirement_is_exact_wherever_it_is_declared() -> None:
    runtime, build = _requirement("dependencies"), _requirement("build-dependencies")
    assert re.fullmatch(r"=\d+\.\d+\.\d+", runtime), runtime
    assert build == runtime, "the build script reads UNICODE_VERSION from another version"


def test_the_committed_lockfile_holds_the_pinned_version() -> None:
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    versions = [p["version"] for p in lock["package"] if p["name"] == CRATE]
    assert versions == [_requirement("dependencies").lstrip("=")]


def test_dependabot_never_proposes_the_bump() -> None:
    config = yaml.safe_load((ROOT / ".github" / "dependabot.yml").read_text(encoding="utf-8"))
    (cargo,) = [u for u in config["updates"] if u["package-ecosystem"] == "cargo"]
    ignored = [entry for entry in cargo.get("ignore", []) if entry["dependency-name"] == CRATE]
    assert ignored == [{"dependency-name": CRATE}], "ignore every update, not some"


def test_the_key_stability_contract_states_the_pin_and_the_bump() -> None:
    text = (ROOT / "docs" / "RUST_API.md").read_text(encoding="utf-8")
    section = " ".join(text.split("## Key stability", 1)[1].split("\n## ", 1)[0].split())
    assert f'{CRATE} = "{_requirement("dependencies")}"' in section
    assert "KEY_SCHEMA_VERSION" in section
    assert "fails to resolve" in section, "the pin's cost to a downstream graph is not stated"
