"""Every crate that ships commits its `Cargo.lock`, and releases build from it.

`.gitignore` ignored `Cargo.lock` repo-wide, so no lockfile was tracked: not the core's,
nor any binding's. Wheels, the crate, gems, npm addons and the Maven jar were built at
publish time from a fresh resolve, and `cargo deny` and `cargo audit` checked whatever
graph CI resolved that day. Neither could say what a given release shipped.

Now the core and the four binding workspaces commit their lockfiles. The publish path
builds with `--locked`, so a release is the committed graph with the core pinned to the
version it releases (`scripts/pin_published_core.sh`). `cargo audit` reads all five
lockfiles and `cargo deny` the core's, and Dependabot updates each of them.
`scripts/check_lockfiles.py` fails a pull request whose lockfile no longer matches its
manifest, rather than leaving that to the release.
"""

from __future__ import annotations

import importlib.util
import re
import shutil
import subprocess
import sys
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"
PIN = ROOT / "scripts" / "pin_published_core.sh"

#: The cargo workspaces that ship, by directory: the core and the four bindings. Ruby's
#: workspace root is `bindings/ruby`, not `ext/disarm`.
SHIPPED = (".", "bindings/node", "bindings/ruby", "bindings/java/rust", "bindings/cabi")
BINDINGS = SHIPPED[1:]

#: The condition every publish workflow uses for "this run publishes".
PUBLISHING = "github.event_name == 'release' || github.event_name == 'workflow_dispatch'"

_spec = importlib.util.spec_from_file_location(
    "check_lockfiles", ROOT / "scripts" / "check_lockfiles.py"
)
assert _spec and _spec.loader
check_lockfiles = importlib.util.module_from_spec(_spec)
sys.modules["check_lockfiles"] = check_lockfiles
_spec.loader.exec_module(check_lockfiles)


def _workflow(name: str) -> dict:
    return yaml.safe_load((WORKFLOWS / name).read_text(encoding="utf-8"))


def _lock(directory: str) -> str:
    """The lockfile's path as `git ls-files` prints it: POSIX separators on every OS."""
    return (Path(directory) / "Cargo.lock").as_posix()


# ---------------------------------------------------------------------------
# Committed, and kept current
# ---------------------------------------------------------------------------


def test_every_shipped_workspace_commits_its_lockfile() -> None:
    if shutil.which("git") is None or not (ROOT / ".git").exists():
        pytest.skip("not a git checkout")
    tracked = subprocess.run(  # noqa: S603 — fixed argv, no shell
        ["git", "-C", str(ROOT), "ls-files", "--", "Cargo.lock", "**/Cargo.lock"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.split()
    assert sorted(tracked) == sorted(_lock(d) for d in SHIPPED)


def test_dependabot_updates_every_lockfile() -> None:
    config = yaml.safe_load((ROOT / ".github" / "dependabot.yml").read_text(encoding="utf-8"))
    (cargo,) = [u for u in config["updates"] if u["package-ecosystem"] == "cargo"]
    watched = {d.strip("/") or "." for d in cargo["directories"]}
    assert set(SHIPPED) <= watched


def test_no_workflow_resolves_a_lockfile_afresh() -> None:
    """`cargo generate-lockfile` throws the committed graph away; nothing may run it."""
    for path in [*WORKFLOWS.glob("*.yml"), PIN]:
        text = path.read_text(encoding="utf-8")
        code = "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))
        assert "generate-lockfile" not in code, path.name


# ---------------------------------------------------------------------------
# The audits read the committed graph
# ---------------------------------------------------------------------------


def test_cargo_audit_reads_every_committed_lockfile() -> None:
    job = _workflow("ci.yml")["jobs"]["cargo-audit"]
    audited = [
        step["with"].get("working-directory", ".")
        for step in job["steps"]
        if str(step.get("uses", "")).startswith("rustsec/audit-check@")
    ]
    assert sorted(audited) == sorted(SHIPPED)


def test_cargo_deny_reads_the_committed_lockfile() -> None:
    job = _workflow("ci.yml")["jobs"]["cargo-deny"]
    (step,) = [
        s for s in job["steps"] if str(s.get("uses", "")).startswith("EmbarkStudios/cargo-deny")
    ]
    assert "--locked" in step["with"]["arguments"].split()


def test_ci_fails_a_lockfile_that_no_longer_matches_its_manifest() -> None:
    runs = [step.get("run", "") for step in _workflow("ci.yml")["jobs"]["lint"]["steps"]]
    assert any("scripts/check_lockfiles.py" in run for run in runs)


# ---------------------------------------------------------------------------
# The publish path builds what is committed
# ---------------------------------------------------------------------------


def test_the_wheels_and_the_crate_build_locked() -> None:
    jobs = _workflow("publish.yml")["jobs"]
    builds = [
        step
        for job in jobs.values()
        for step in job.get("steps", [])
        if str(step.get("uses", "")).startswith("PyO3/maturin-action@")
        and step["with"].get("command", "build") == "build"
    ]
    assert len(builds) >= 3, "the wheel builds were not found"
    for step in builds:
        assert "--locked" in step["with"]["args"].split(), step
    runs = "\n".join(step.get("run", "") for job in jobs.values() for step in job.get("steps", []))
    for command in ("cargo package", "cargo publish"):
        lines = [line for line in runs.splitlines() if command in line]
        assert lines, command
        assert all("--locked" in line for line in lines), lines


#: Commands that compile binding glue (as `tests/test_publish_core_pairing.py` lists them).
_COMPILES = re.compile(r"cargo (check|build)\b|napi build|rake compile")


@pytest.mark.parametrize("name", ["publish-node.yml", "publish-ruby.yml", "publish-java.yml"])
def test_every_binding_compile_on_the_publish_path_is_locked(name: str) -> None:
    """Locked when publishing; unlocked on validation runs, whose redirect moves the core.

    A validation run appends `[patch.crates-io]` to point the core at the in-repo crate,
    which rewrites the lockfile's core entry, so `--locked` there would always fail.
    """
    workflow = _workflow(name)
    assert workflow["env"]["CARGO_LOCKED"] == f"${{{{ ({PUBLISHING}) && 'true' || '' }}}}"
    checked = 0
    for job in workflow["jobs"].values():
        publish_only = job.get("if") == PUBLISHING
        for step in job.get("steps", []):
            run = step.get("run") or ""
            if not _COMPILES.search(run):
                continue
            checked += 1
            if "rake compile" in run:
                assert (step.get("env") or {}).get("RB_SYS_EXTRA_CARGO_ARGS") == (
                    "${{ env.CARGO_LOCKED && '--locked' || '' }}"
                ), step
            elif publish_only:
                assert "--locked" in run, step
            else:
                assert re.search(r"\$\{CARGO_LOCKED:\+(-- )?--locked\}", run), step
                # A POSIX expansion: on a Windows host the default shell is PowerShell.
                assert (
                    step.get("shell") == "bash"
                    or job.get("defaults", {}).get("run", {}).get("shell") == "bash"
                ), step
    assert checked, f"{name}: no compiling step found"


def test_the_pin_keeps_the_committed_lockfile_and_checks_it() -> None:
    """The cross-gem container runs cargo itself; the pin step is what holds it."""
    code = "\n".join(
        line
        for line in PIN.read_text(encoding="utf-8").splitlines()
        if not line.lstrip().startswith("#")
    )
    assert "cargo update" in code and "--precise" in code
    assert "cargo metadata --locked" in code


# ---------------------------------------------------------------------------
# The PR check's decisions
# ---------------------------------------------------------------------------


LOCK_WITH_CORE = """
version = 4

[[package]]
name = "disarm"
version = "0.0.0"

[[package]]
name = "disarm"
version = "{core}"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "00"
"""


def test_the_check_reads_the_registry_core_not_the_glue_crate() -> None:
    assert check_lockfiles.registry_core(LOCK_WITH_CORE.format(core="0.21.0")) == "0.21.0"
    redirected = LOCK_WITH_CORE.split('[[package]]\nname = "disarm"\nversion = "{core}"')[0]
    assert check_lockfiles.registry_core(redirected) is None


def test_the_check_reads_the_glue_requirement() -> None:
    manifest = '[dependencies]\ndisarm_core = { package = "disarm", version = "0.22", default-features = false }\n'
    assert check_lockfiles.core_requirement(manifest) == "0.22"


@pytest.mark.parametrize(
    ("version", "requirement", "met"),
    [
        ("0.21.0", "0.21", True),
        ("0.21.3", "0.21", True),
        ("0.21.3", "0.21.2", True),
        ("0.21.1", "0.21.2", False),
        ("0.21.0", "0.22", False),
        ("0.22.0", "0.21", False),
        ("1.2.0", "1.1", True),
        ("2.0.0", "1.1", False),
    ],
)
def test_caret_requirements(version: str, requirement: str, met: bool) -> None:
    assert check_lockfiles.satisfies(version, requirement) is met


def test_in_a_release_window_a_binding_is_left_to_the_publish_path() -> None:
    """A minor bump asks for a core that is not on crates.io until the release publishes it."""
    lock = LOCK_WITH_CORE.format(core="0.21.0")
    manifest = 'disarm_core = { package = "disarm", version = "0.22", default-features = false }\n'
    assert check_lockfiles.binding_verdict(lock, manifest) == "release-window"
    manifest = manifest.replace("0.22", "0.21")
    assert check_lockfiles.binding_verdict(lock, manifest) == "check"


def test_a_lockfile_committed_with_the_redirect_fails() -> None:
    redirected = '[[package]]\nname = "disarm"\nversion = "0.0.0"\n'
    manifest = 'disarm_core = { package = "disarm", version = "0.21" }\n'
    assert check_lockfiles.binding_verdict(redirected, manifest) == "no-registry-core"


#: What `cargo metadata --locked` prints when the glue asks the locked core for a feature
#: that core does not have.
MISSING_FEATURE = """error: failed to select a version for `disarm`.
    ... required by package `disarm-cabi v0.0.0 (/repo/bindings/cabi)`
versions that meet the requirements `^0.21` (locked to 0.21.0) are: 0.21.0

package `disarm-cabi` depends on `disarm` with feature `emoji` but `disarm` does not have that feature.
help: available features: default, embed-dicts, extension-module, log
"""

CORE_WITH_GROUPS = """[package]
name = "disarm"
version = "0.21.0"

[features]
default = ["hostname"]
hostname = []
keys = []
emoji = []
fuzzy = []
"""

GLUE_ASKING = (
    'disarm_core = { package = "disarm", version = "0.21", default-features = false, '
    'features = ["hostname", "keys", "emoji", "fuzzy"] }\n'
)


def test_the_check_reads_the_features_the_glue_asks_for() -> None:
    assert check_lockfiles.requested_features(GLUE_ASKING) == ["hostname", "keys", "emoji", "fuzzy"]
    plain = 'disarm_core = { package = "disarm", version = "0.21", default-features = false }\n'
    assert check_lockfiles.requested_features(plain) == []


def test_a_feature_the_next_core_adds_is_left_to_the_publish_path() -> None:
    """The published core predates the feature; the in-repo core, which the release
    publishes, declares every feature the glue asks for."""
    assert check_lockfiles.feature_window(MISSING_FEATURE, GLUE_ASKING, CORE_WITH_GROUPS)


def test_a_feature_no_core_declares_still_fails() -> None:
    """A misspelt feature is not a release window: the in-repo core does not have it either."""
    glue = GLUE_ASKING.replace('"fuzzy"', '"fuzy"')
    assert not check_lockfiles.feature_window(MISSING_FEATURE, glue, CORE_WITH_GROUPS)


def test_any_other_resolver_failure_still_fails() -> None:
    stale = "error: the lock file needs to be updated but --locked was passed to prevent this\n"
    assert not check_lockfiles.feature_window(stale, GLUE_ASKING, CORE_WITH_GROUPS)
