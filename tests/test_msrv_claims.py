"""No comment may state an MSRV that `Cargo.toml` does not (#941).

A comment in `src/anomalies.rs` gave the crate's MSRV as 1.81 and justified an explicit
match on the grounds that `is_none_or` (Rust 1.82) was unavailable. The MSRV moved to
1.88 and the comment did not. It then read as a standing convention, and was cited in
review against code that was correct — so the cost of the drift was a reviewer's time and
nearly a needless rewrite.

A version in prose is a claim like any other. This is the cheapest gate that keeps it
true: the number a comment states must be the number the manifest states.

The same holds for the documentation, which is where a user reads the floor. The second
half of this file applies the rule to the README, `docs/`, the binding READMEs,
CONTRIBUTING and the crate's rustdoc, and to the `rust-version` each binding crate
declares. The last part checks that CI builds the library at the declared version.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
#: Prose forms that name the crate's minimum Rust version.
CLAIM = re.compile(r"MSRV\s+(?:is\s+)?(?:=\s*)?(\d+\.\d+)", re.IGNORECASE)


def _declared_msrv() -> str:
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'^rust-version\s*=\s*"(\d+\.\d+)"', manifest, re.MULTILINE)
    assert match, "Cargo.toml no longer declares rust-version — update this gate"
    return match.group(1)


def test_no_source_comment_states_a_stale_msrv() -> None:
    declared = _declared_msrv()
    stale: list[str] = []
    for path in sorted((ROOT / "src").rglob("*.rs")):
        for lineno, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if "//" not in line:
                continue
            for claimed in CLAIM.findall(line.split("//", 1)[1]):
                if claimed != declared:
                    rel = path.relative_to(ROOT)
                    stale.append(f"{rel}:{lineno} claims MSRV {claimed}, manifest says {declared}")
    assert not stale, "comments state an MSRV the manifest does not:\n  " + "\n  ".join(stale)


def test_the_gate_can_actually_fail() -> None:
    """A gate anchored to nothing passes forever — #806's lesson, applied here."""
    declared = _declared_msrv()
    assert CLAIM.findall(f"// the crate's MSRV is {declared}") == [declared]
    bogus = "1.0" if declared != "1.0" else "1.1"
    assert CLAIM.findall(f"// MSRV {bogus}") == [bogus] != [declared]


# ---------------------------------------------------------------------------
# The prose a user reads states the same floor (#718 follow-up)
# ---------------------------------------------------------------------------
#
# The gate above reads source comments. The README said "Rust 1.81+" in two places long
# after #718 moved the manifest to 1.88, and `docs/rust/getting-started.md` said
# the same, because nothing read the documentation. `tests/msrv_declared.rs` guards the
# manifest against the resolved graph; these guard the prose against the manifest.

#: Forms that state the crate's Rust floor in prose. Each one is anchored to a word that
#: makes it a *Rust* floor, and to a two-digit minor, so "Python 3.10+", "cargo +1.81"
#: (a measurement, not a claim) and "criterion needs 1.86" do not match.
DOC_CLAIMS = (
    re.compile(r"\bRust\s+(1\.\d{2})(?:\.\d+)?\+"),  # Rust 1.88+
    re.compile(  # toolchain (>= 1.88   /   rustc at least 1.88
        r"\b(?:Rust|rustc|toolchain|MSRV)\b[^\n.]{0,24}?(?:>=|\u2265|at least)\s*(1\.\d{2})\b",
        re.IGNORECASE,
    ),
    re.compile(r"\brustc\s+(1\.\d{2})\b"),  # rustc 1.88
    re.compile(r"\bMSRV\)?\s*(?:is\s+|of\s+|:\s*|=\s*)?(1\.\d{2})\b"),  # MSRV 1.88, (MSRV) is 1.88
    re.compile(
        r"\bminimum supported Rust version\b(?:\s*\(MSRV\))?\s+(?:is\s+)?(1\.\d{2})\b",
        re.IGNORECASE,
    ),
    re.compile(r"\b(?:msrv|rust)-v?(1\.\d{2})\b", re.IGNORECASE),  # shields.io badge
    re.compile(r"\brust-version\s*=\s*\"(1\.\d{2})"),  # a manifest snippet in a doc
)

#: "1.88 or later" only counts on a line that is about Rust; on its own it is too loose.
OR_LATER = re.compile(r"\b(1\.\d{2})(?:\.\d+)?\s+or\s+(?:later|newer|above)\b")
RUST_LINE = re.compile(r"\b(?:Rust|rustc|MSRV|cargo|toolchain)\b", re.IGNORECASE)

#: Binding crates depend on the core, so none of them can build below its floor.
BINDING_MANIFESTS = (
    "bindings/node/Cargo.toml",
    "bindings/ruby/ext/disarm/Cargo.toml",
    "bindings/cabi/Cargo.toml",
    "bindings/java/rust/Cargo.toml",
)


def _doc_claims(line: str) -> list[str]:
    found = [claim for pattern in DOC_CLAIMS for claim in pattern.findall(line)]
    if RUST_LINE.search(line):
        found += OR_LATER.findall(line)
    return found


def _user_facing_docs() -> list[Path]:
    """Every Markdown page a user or contributor reads, plus the crate's rustdoc.

    `CHANGELOG.md`, its archive under `docs/changelog/` and `changelog.d/` are history: an
    entry saying the floor *was* 1.81 is true. Symlinks are skipped so
    `docs/CONTRIBUTING.md` is not read twice.
    """
    archive = ROOT / "docs" / "changelog"
    pages = [p for p in ROOT.glob("*.md") if p.name != "CHANGELOG.md"]
    pages += [p for p in (ROOT / "docs").rglob("*.md") if archive not in p.parents]
    pages += [p for p in (ROOT / "bindings").rglob("*.md") if "node_modules" not in p.parts]
    return sorted(p for p in set(pages) if not p.is_symlink())


def _rustdoc_lines(path: Path) -> list[tuple[int, str]]:
    lines = path.read_text(encoding="utf-8").splitlines()
    return [(n, ln) for n, ln in enumerate(lines, 1) if ln.lstrip().startswith(("//!", "///"))]


def test_no_user_facing_doc_states_a_different_rust_floor() -> None:
    declared = _declared_msrv()
    stale: list[str] = []
    for path in _user_facing_docs():
        for lineno, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            for claimed in _doc_claims(line):
                if claimed != declared:
                    rel = path.relative_to(ROOT)
                    stale.append(f"{rel}:{lineno} states Rust {claimed}: {line.strip()[:90]}")
    for path in sorted((ROOT / "src").rglob("*.rs")):
        for lineno, line in _rustdoc_lines(path):
            for claimed in _doc_claims(line):
                if claimed != declared:
                    rel = path.relative_to(ROOT)
                    stale.append(f"{rel}:{lineno} (rustdoc) states Rust {claimed}")
    assert not stale, (
        f"Cargo.toml declares rust-version = {declared!r}, but these say otherwise:\n  "
        + "\n  ".join(stale)
    )


def test_the_docs_scan_reads_the_pages_that_drifted() -> None:
    """Anchored to the pages that were wrong, so a narrowed glob cannot pass vacuously."""
    scanned = {p.relative_to(ROOT).as_posix() for p in _user_facing_docs()}
    for page in ("README.md", "CONTRIBUTING.md", "docs/index.md", "docs/rust/getting-started.md"):
        assert page in scanned, f"{page} is no longer scanned for a Rust floor"
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    assert _doc_claims(readme), "README.md states no Rust floor the patterns recognise"


def test_the_doc_patterns_can_fail_and_stay_tight() -> None:
    """Every stale form the review named is caught; unrelated versions are not."""
    for stale in (
        "cargo add disarm        # Rust 1.81+     (pure Rust)",
        "The minimum supported Rust version (MSRV) is 1.81.",
        "- Rust stable toolchain (>= 1.70): `rustup update stable`",
        "Requires rustc 1.81.",
        "MSRV 1.81",
        "Rust 1.81 or later is required.",
        "![MSRV](https://img.shields.io/badge/msrv-1.81-blue)",
    ):
        assert _doc_claims(stale), f"not recognised as a Rust floor: {stale!r}"
    for unrelated in (
        "pip install disarm      # Python 3.10+",
        "`cargo +1.81`, `+1.85` and `+1.87` all fail to build a consumer",
        "criterion 0.8 requires 1.86 for its benches",
        "Java 1.8 or later",
        "Ruby 3.1 or later",
    ):
        assert not _doc_claims(unrelated), f"matched an unrelated version: {unrelated!r}"


@pytest.mark.parametrize("manifest", BINDING_MANIFESTS)
def test_every_binding_crate_declares_the_core_floor(manifest: str) -> None:
    """A binding that declares less than the core promises a build no toolchain can do."""
    text = (ROOT / manifest).read_text(encoding="utf-8")
    match = re.search(r'^rust-version\s*=\s*"(\d+\.\d+)"', text, re.MULTILINE)
    assert match, f"{manifest} declares no rust-version"
    assert match.group(1) == _declared_msrv(), (
        f"{manifest} declares rust-version {match.group(1)}; the core it wraps needs "
        f"{_declared_msrv()}, so the binding cannot build below that either"
    )


# ---------------------------------------------------------------------------
# CI builds at the declared floor (#1380)
# ---------------------------------------------------------------------------
#
# The gates above hold the prose to the manifest, and `tests/msrv_declared.rs` holds the
# manifest to the dependency graph. None of them builds anything, so a floor the crate's
# own build script set went unseen: `build.rs` asked the toolchain's Unicode tables whether
# a fold target was a letter, and every rustc below 1.92 failed the build while the
# manifest said 1.88. The `msrv` job in ci.yml builds the library at the declared version.
# These check that it reads the version from the manifest, builds both feature sets, and
# that the roll-up waits for it.

CI = ROOT / ".github" / "workflows" / "ci.yml"
MSRV_JOB = "msrv"
#: The step that reads `rust-version` and hands it to the toolchain step.
VERSION_STEP = "Read rust-version from Cargo.toml"

runs_bash = pytest.mark.skipif(
    sys.platform == "win32" or shutil.which("bash") is None,
    reason="the step is a bash script; CI runs it on ubuntu",
)


def _ci_jobs() -> dict:
    return yaml.safe_load(CI.read_text(encoding="utf-8"))["jobs"]


def _msrv_job() -> dict:
    jobs = _ci_jobs()
    assert MSRV_JOB in jobs, "ci.yml has no job that builds at the declared rust-version"
    return jobs[MSRV_JOB]


def _run_version_step(cwd: Path, out: Path) -> subprocess.CompletedProcess:
    """Run the version step in `cwd` with the shell options GitHub gives a `run:` step."""
    (step,) = [s for s in _msrv_job()["steps"] if s.get("name") == VERSION_STEP]
    env = {**os.environ, "GITHUB_OUTPUT": str(out)}
    return subprocess.run(  # noqa: S603 — fixed argv, the script is the workflow's own
        ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", step["run"]],  # noqa: S607
        cwd=cwd,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )


@runs_bash
def test_ci_reads_the_floor_from_the_manifest(tmp_path: Path) -> None:
    out = tmp_path / "github_output"
    result = _run_version_step(ROOT, out)
    assert result.returncode == 0, result.stdout + result.stderr
    assert f"version={_declared_msrv()}" in out.read_text(encoding="utf-8").splitlines()


@runs_bash
@pytest.mark.parametrize(
    "manifest",
    [
        '[package]\nname = "x"\n',
        '[package]\nname = "x"\nrust-version = "stable"\n',
        '[package]\nname = "x"\nrust-version = "1.88; touch pwned"\n',
    ],
    ids=["missing", "not-a-version", "injected"],
)
def test_the_version_step_refuses_a_manifest_without_a_floor(tmp_path: Path, manifest: str) -> None:
    """A step that printed nothing would install the action's default, stable, and pass."""
    (tmp_path / "Cargo.toml").write_text(manifest, encoding="utf-8")
    out = tmp_path / "github_output"
    result = _run_version_step(tmp_path, out)
    assert result.returncode != 0, result.stdout + result.stderr
    # Refused by the check, not by a crash that would also stop a good manifest.
    assert "declares no usable rust-version" in result.stdout, result.stdout + result.stderr
    assert not out.exists() or "version=" not in out.read_text(encoding="utf-8")


def test_the_msrv_job_builds_both_feature_sets_at_that_version() -> None:
    job = _msrv_job()
    steps = job["steps"]
    (version_step,) = [s for s in steps if s.get("name") == VERSION_STEP]
    toolchains = [s for s in steps if str(s.get("uses", "")).startswith("dtolnay/rust-toolchain@")]
    assert len(toolchains) == 1, "the job installs one toolchain"
    expected = "${{ steps." + version_step["id"] + ".outputs.version }}"
    assert toolchains[0].get("with", {}).get("toolchain") == expected, (
        "the toolchain step must install the version the manifest declares"
    )
    builds = [s["run"] for s in steps if "cargo build" in s.get("run", "")]
    assert any("--no-default-features" in run for run in builds), "no --no-default-features build"
    assert any("--no-default-features" not in run and "--features" not in run for run in builds), (
        "no build with the default features"
    )
    for run in builds:
        assert "--lib" in run, "dev-dependencies may need a newer toolchain; build the library"
        assert "--locked" in run, "build the committed lockfile, as the release packages it"


def test_the_msrv_job_denies_warnings_like_every_other_build() -> None:
    """A warning only the floor's rustc emits is a warning a contributor never sees.

    The job first ran with `RUSTFLAGS: ""`, because 1.88 called `HANGUL_SYLLABLE_COUNT`
    dead (only a `const _` assertion read it) and 1.91 did not. The lookup now reads the
    constant, so the job keeps the workflow's `-D warnings`.
    """
    workflow_flags = yaml.safe_load(CI.read_text(encoding="utf-8"))["env"]["RUSTFLAGS"]
    assert "-D warnings" in workflow_flags
    job_env = _msrv_job().get("env", {})
    assert "RUSTFLAGS" not in job_env, (
        f"the msrv job overrides RUSTFLAGS with {job_env['RUSTFLAGS']!r}; "
        "fix the warning at the floor instead"
    )


def test_the_roll_up_waits_for_the_msrv_job() -> None:
    rollup = _ci_jobs()["all-ok"]
    assert MSRV_JOB in rollup["needs"]
    assert "needs.msrv.result" in rollup["steps"][0]["run"]
