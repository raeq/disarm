"""Every file a packaged Rust source embeds is packaged too.

The crate's `Cargo.toml` names what it publishes in an `include` list, and `tests/*.rs` is
on it. A test that embeds a file with `include_str!` or `include_bytes!` compiles only
where that file exists, so if the file is not on the list, `cargo test` on the published
crate fails to compile, and nothing here notices: `cargo package` verifies the library,
not the tests.

The list is read as cargo reads it (gitignore-style patterns: `/` anchors to the crate
root, `*` stays within a directory, `**` crosses them, `!` excludes, and the last match
wins) and applied to the tracked files. `test_the_matcher_agrees_with_cargo` holds that
reading to `cargo package --list` wherever cargo can list the package offline. CI's Test
job is the one leg that can, so it sets `DISARM_REQUIRE_CARGO_LIST=1`, and there the check
fails instead of skipping.
"""

from __future__ import annotations

import os
import posixpath
import re
import shutil
import subprocess
import tomllib
from pathlib import Path
from typing import NoReturn

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent

_EMBED = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+)"\s*\)')


def _pattern_regex(pattern: str) -> re.Pattern[str]:
    """A cargo `include` pattern as a regex over a root-relative POSIX path."""
    anchored = pattern.startswith("/")
    body = pattern.lstrip("/")
    out = []
    i = 0
    while i < len(body):
        if body.startswith("**/", i):
            out.append("(?:.*/)?")
            i += 3
        elif body.startswith("**", i):
            out.append(".*")
            i += 2
        elif body[i] == "*":
            out.append("[^/]*")
            i += 1
        elif body[i] == "?":
            out.append("[^/]")
            i += 1
        else:
            out.append(re.escape(body[i]))
            i += 1
    prefix = "" if anchored or "/" in body.rstrip("/") else "(?:.*/)?"
    # A pattern that names a directory takes everything under it.
    return re.compile(prefix + "".join(out) + "(?:/.*)?")


def included(path: str, patterns: list[str]) -> bool:
    """Whether `path` is in the package: the last pattern that matches decides."""
    verdict = False
    for pattern in patterns:
        negated = pattern.startswith("!")
        if _pattern_regex(pattern.removeprefix("!")).fullmatch(path):
            verdict = not negated
    return verdict


def embedded_paths(source: str, file: str) -> list[str]:
    """The root-relative paths a Rust source embeds, resolved against its directory."""
    directory = posixpath.dirname(file)
    return [posixpath.normpath(posixpath.join(directory, p)) for p in _EMBED.findall(source)]


def _include_patterns() -> list[str]:
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    return list(manifest["package"]["include"])


def _tracked_files() -> list[str]:
    if shutil.which("git") is None:
        pytest.skip("git is not installed")
    result = subprocess.run(  # noqa: S603 - fixed argv, no shell
        ["git", "--no-optional-locks", "-C", str(ROOT), "ls-files", "-z"],
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        pytest.skip("not a git checkout")
    return [p for p in result.stdout.decode("utf-8").split("\0") if p]


def _packaged() -> set[str]:
    patterns = _include_patterns()
    return {path for path in _tracked_files() if included(path, patterns)}


#: Embedded files the published crate need not carry, and why.
NOT_PACKAGED = {
    path: "a context dictionary: built by scripts/bootstrap_dicts.sh, never committed, and "
    "embedded only with `embed-dicts` and `extension-module`, which build the Python wheel"
    for path in ("data/arabic_dict.bin", "data/persian_dict.bin", "data/hebrew_dict.bin")
}


def _embeds() -> dict[str, list[str]]:
    """Each packaged Rust source and the files it embeds."""
    embeds = {}
    for path in sorted(_packaged()):
        if path.endswith(".rs"):
            source = (ROOT / path).read_text(encoding="utf-8")
            embeds[path] = embedded_paths(source, path)
    return embeds


def test_every_embedded_file_is_packaged() -> None:
    packaged = _packaged()
    missing = [
        f"{path} embeds {e}"
        for path, embedded in _embeds().items()
        for e in embedded
        if e not in packaged and e not in NOT_PACKAGED
    ]
    assert not missing, (
        "the published crate would not compile these; add the file to `include` in "
        f"Cargo.toml, or leave the source out of the package with a `!` pattern: {missing}"
    )


def test_every_exemption_is_still_embedded() -> None:
    embedded = {e for files in _embeds().values() for e in files}
    assert set(NOT_PACKAGED) <= embedded, set(NOT_PACKAGED) - embedded


def test_the_check_reaches_the_tests() -> None:
    """A list that stopped packaging `tests/*.rs` would make the check above vacuous."""
    packaged = _packaged()
    assert "tests/normalizers_agree.rs" in packaged
    assert "src/lib.rs" in packaged


def _cannot_list(reason: str) -> NoReturn:
    """Skip, or fail where CI requires the listing (`DISARM_REQUIRE_CARGO_LIST=1`)."""
    if os.environ.get("DISARM_REQUIRE_CARGO_LIST") == "1":
        pytest.fail(f"DISARM_REQUIRE_CARGO_LIST=1, but {reason}")
    pytest.skip(reason)


def test_the_matcher_agrees_with_cargo() -> None:
    """The reading above is cargo's, on this tree, wherever cargo can list it offline."""
    if shutil.which("cargo") is None:
        _cannot_list("cargo is not installed")
    result = subprocess.run(  # noqa: S603 - fixed argv, no shell
        ["cargo", "package", "--list", "--allow-dirty", "--offline"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        _cannot_list(f"cargo cannot list the package offline: {result.stderr.strip()[:200]}")
    tracked = set(_tracked_files())
    by_cargo = {p.replace("\\", "/") for p in result.stdout.split()} & tracked
    # Cargo adds the lockfile to every package whatever the list says.
    assert by_cargo - {"Cargo.lock"} == _packaged() - {"Cargo.lock"}


def _outcome() -> str:
    """How `test_the_matcher_agrees_with_cargo` ended, so a skip cannot pass for a fail."""
    try:
        test_the_matcher_agrees_with_cargo()
    except pytest.fail.Exception as e:
        return f"failed: {e}"
    except pytest.skip.Exception as e:
        return f"skipped: {e}"
    return "ran"


def test_a_required_listing_fails_where_cargo_is_missing(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("DISARM_REQUIRE_CARGO_LIST", "1")
    monkeypatch.setattr(shutil, "which", lambda _name: None)
    outcome = _outcome()
    assert outcome.startswith("failed: "), outcome
    assert "cargo is not installed" in outcome


def test_a_required_listing_fails_where_cargo_cannot_list(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("DISARM_REQUIRE_CARGO_LIST", "1")
    monkeypatch.setattr(shutil, "which", lambda name: f"/usr/bin/{name}")
    failed = subprocess.CompletedProcess(
        args=[], returncode=101, stdout="", stderr="error: offline"
    )
    monkeypatch.setattr(subprocess, "run", lambda *_a, **_k: failed)
    outcome = _outcome()
    assert outcome.startswith("failed: "), outcome
    assert "cannot list the package offline" in outcome


def test_an_unrequired_listing_skips_where_cargo_is_missing(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.delenv("DISARM_REQUIRE_CARGO_LIST", raising=False)
    monkeypatch.setattr(shutil, "which", lambda _name: None)
    assert _outcome() == "skipped: cargo is not installed"


def test_ci_requires_the_listing_on_the_leg_that_can_list() -> None:
    """The Test job's `maturin build` fills cargo's cache; no matrix leg builds the crate.

    So `cargo package --list --offline` succeeds on that one leg and skips on the other
    fourteen. Without the requirement, a change to the job's steps would make it skip
    there too, and nothing would report it.
    """
    jobs = yaml.safe_load((ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8"))[
        "jobs"
    ]
    (step,) = [s for s in jobs["test"]["steps"] if s.get("name") == "Run tests"]
    assert "maturin build" in str(
        next(s for s in jobs["test"]["steps"] if s.get("name") == "Build wheel and install")["run"]
    )
    assert step.get("env", {}).get("DISARM_REQUIRE_CARGO_LIST") == "1"


@pytest.mark.parametrize(
    ("path", "patterns", "expected"),
    [
        ("tests/a.rs", ["/tests/*.rs"], True),
        ("tests/fixtures/a.rs", ["/tests/*.rs"], False),
        ("src/a/b/c.rs", ["/src/**/*"], True),
        ("tests/a.rs", ["/tests/*.rs", "!/tests/a.rs"], False),
        ("tests/a.rs", ["!/tests/a.rs", "/tests/*.rs"], True),
        ("docs/RUST_API.md", ["/docs/RUST_API.md"], True),
        ("other/docs/RUST_API.md", ["/docs/RUST_API.md"], False),
        ("tests/fixtures/x.txt", ["/tests/fixtures"], True),
    ],
)
def test_the_matcher_reads_patterns_as_cargo_does(
    path: str, patterns: list[str], expected: bool
) -> None:
    assert included(path, patterns) is expected


def test_embedded_paths_resolve_against_the_file() -> None:
    source = 'const A: &str = include_str!("fixtures/a.txt");\nlet b = include_bytes!(\n    "../docs/b.md"\n);\n'
    assert embedded_paths(source, "tests/x.rs") == ["tests/fixtures/a.txt", "docs/b.md"]
