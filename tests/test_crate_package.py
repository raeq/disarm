"""Every file a packaged Rust source embeds is packaged too.

The crate's `Cargo.toml` names what it publishes in an `include` list, and `tests/*.rs` is
on it. A test that embeds a file with `include_str!` or `include_bytes!` compiles only
where that file exists, so if the file is not on the list, `cargo test` on the published
crate fails to compile, and nothing here notices: `cargo package` verifies the library,
not the tests.

The list is read as cargo reads it (gitignore-style patterns: `/` anchors to the crate
root, `*` stays within a directory, `**` crosses them, `!` excludes, and the last match
wins) and applied to the tracked files. `test_the_matcher_agrees_with_cargo` holds that
reading to `cargo package --list` wherever cargo can list the package offline.
"""

from __future__ import annotations

import posixpath
import re
import shutil
import subprocess
import tomllib
from pathlib import Path

import pytest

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


def test_the_matcher_agrees_with_cargo() -> None:
    """The reading above is cargo's, on this tree, wherever cargo can list it offline."""
    if shutil.which("cargo") is None:
        pytest.skip("cargo is not installed")
    result = subprocess.run(  # noqa: S603 - fixed argv, no shell
        ["cargo", "package", "--list", "--allow-dirty", "--offline"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        pytest.skip(f"cargo cannot list the package offline: {result.stderr.strip()[:200]}")
    tracked = set(_tracked_files())
    by_cargo = {p.replace("\\", "/") for p in result.stdout.split()} & tracked
    # Cargo adds the lockfile to every package whatever the list says.
    assert by_cargo - {"Cargo.lock"} == _packaged() - {"Cargo.lock"}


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
