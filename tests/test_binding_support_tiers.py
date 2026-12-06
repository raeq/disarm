"""The support tiers are written down, and `ci.yml` enforces what they say.

Before this, every binding job that ran was required by `All checks passed`, so a Node,
Ruby or C ABI failure blocked a core pull request exactly as a Java one did, and nothing
said which bindings the project supports at which level. CI also covered less than the
packages ship: one CPython (3.12) on Linux, and Java on Linux only.

The decision (D6): the Rust core, Python and Java are fully supported. They run on every
pull request that touches the core or the binding, on Linux, macOS and Windows and on every
language version they ship for, and the roll-up requires them. Node, Ruby and the C ABI are
best effort: they run on the same changes and report, but do not block the roll-up, and
their failure in the weekly run on `main` opens an issue.

The roll-up's script is run here under bash with the `${{ }}` expressions filled in, so
these tests read what the gate decides rather than what its source looks like.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
CI = ROOT / ".github" / "workflows" / "ci.yml"

FULL = ("java",)
BEST_EFFORT = ("node", "ruby", "cabi")
OSES = {"ubuntu-latest", "macos-latest", "windows-latest"}


def _workflow() -> dict:
    return yaml.safe_load(CI.read_text(encoding="utf-8"))


def _jobs() -> dict:
    return _workflow()["jobs"]


def _shipped_pythons() -> list[str]:
    """The CPython versions pyproject's classifiers claim, which is what PyPI shows."""
    pyproject = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))
    versions = [
        m.group(1)
        for c in pyproject["project"]["classifiers"]
        if (m := re.fullmatch(r"Programming Language :: Python :: (3\.\d+)", c))
    ]
    assert versions, "pyproject.toml claims no Python version"
    return versions


# ---------------------------------------------------------------------------
# The roll-up, run
# ---------------------------------------------------------------------------


def _gate(results: dict[str, str], event: str = "pull_request") -> subprocess.CompletedProcess:
    """Run `all-ok`'s script with every job green and every filter matched, then `results`."""
    if shutil.which("bash") is None:
        pytest.skip("bash is not installed")
    if sys.platform == "win32":
        pytest.skip("the roll-up runs on a Linux runner; bash.exe on Windows is WSL")
    (step,) = _jobs()["all-ok"]["steps"]

    def value(match: re.Match[str]) -> str:
        expr = match.group(1).strip()
        if expr == "github.event_name":
            return event
        job = re.match(r"needs(?:\.([\w-]+)|\['([\w-]+)'\])\.(result|outputs\.\w+)", expr)
        assert job, f"unexpected expression in all-ok: {expr}"
        name = job.group(1) or job.group(2)
        if job.group(3) == "result":
            return results.get(name, "success")
        return "true"

    script = re.sub(r"\$\{\{(.+?)\}\}", value, step["run"])
    return subprocess.run(  # noqa: S603 — fixed argv, the script is the workflow's own
        ["bash", "-c", script], capture_output=True, text=True, check=False
    )


def test_the_gate_passes_when_everything_passes() -> None:
    result = _gate({})
    assert result.returncode == 0, result.stdout + result.stderr


@pytest.mark.parametrize("job", BEST_EFFORT)
def test_a_best_effort_binding_does_not_block(job: str) -> None:
    result = _gate({job: "failure"})
    assert result.returncode == 0, result.stdout + result.stderr
    assert "::warning" in result.stdout, "a best-effort failure must still be visible"


@pytest.mark.parametrize("job", [*FULL, "python", "python-wheel", "rust-os", "test", "msrv"])
def test_a_fully_supported_surface_blocks(job: str) -> None:
    result = _gate({job: "failure"})
    assert result.returncode == 1, result.stdout + result.stderr


def test_a_manual_run_passes_without_the_audit() -> None:
    """A manual run skips the RustSec audit; `ci.yml` and test_cache_sweep.py say why."""
    result = _gate({"cargo-audit": "skipped", "changelog": "skipped"}, event="workflow_dispatch")
    assert result.returncode == 0, result.stdout + result.stderr


@pytest.mark.parametrize("event", ["schedule", "pull_request"])
def test_every_other_run_requires_the_audit(event: str) -> None:
    result = _gate({"cargo-audit": "skipped"}, event=event)
    assert result.returncode == 1, result.stdout + result.stderr


def test_a_failed_audit_fails_a_manual_run_too() -> None:
    result = _gate({"cargo-audit": "failure"}, event="workflow_dispatch")
    assert result.returncode == 1, result.stdout + result.stderr


def test_every_fully_supported_job_is_awaited() -> None:
    needs = _jobs()["all-ok"]["needs"]
    for job in (*FULL, "python", "python-wheel", "rust-os", "test", "msrv"):
        assert job in needs, job


# ---------------------------------------------------------------------------
# Platforms and versions
# ---------------------------------------------------------------------------


def test_python_runs_every_shipped_version_on_every_os() -> None:
    matrix = _jobs()["python"]["strategy"]["matrix"]
    assert set(matrix["os"]) == OSES
    assert matrix["python"] == _shipped_pythons()
    # The `test` job already runs 3.12 on Linux, with coverage; nothing else may drop out.
    assert matrix.get("exclude", []) == [{"os": "ubuntu-latest", "python": "3.12"}]
    assert "3.12" in _jobs()["test"]["name"]


def test_one_wheel_per_os_serves_every_python() -> None:
    """The wheel is abi3, so it is built once per OS and every version tests that build."""
    wheel = _jobs()["python-wheel"]
    assert set(wheel["strategy"]["matrix"]["os"]) == OSES
    assert "python-wheel" in _jobs()["python"]["needs"]
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    assert "abi3-py311" in cargo["dependencies"]["pyo3"]["features"]


def test_java_runs_on_every_os() -> None:
    matrix = _jobs()["java"]["strategy"]["matrix"]
    assert set(matrix["os"]) == OSES
    assert matrix["java"] == ["21", "25"]


def _gradle_cache_step() -> dict:
    steps = _jobs()["java"]["steps"]
    (step,) = [s for s in steps if str(s.get("uses", "")).startswith("actions/cache/restore@")]
    gradle = [i for i, s in enumerate(steps) if "./gradlew" in str(s.get("run", ""))]
    assert gradle and steps.index(step) < gradle[0], "the cache must be restored before Gradle runs"
    return step


def test_java_restores_what_gradle_downloads() -> None:
    """A required Java leg failed on a 429 from Maven Central and on a plugin-portal miss,
    while Gradle downloaded its distribution, the Kotlin plugin and the test dependencies.
    Those come from the cache, keyed on the files that choose them."""
    step = _gradle_cache_step()
    paths = step["with"]["path"].split()
    assert "~/.gradle/caches/modules-2" in paths
    assert "~/.gradle/wrapper/dists" in paths
    key = step["with"]["key"]
    assert "runner.os" in key and "runner.arch" in key
    for chooses in ("bindings/java/**/*.gradle.kts", "gradle-wrapper.properties"):
        assert chooses in key, f"the key does not follow {chooses}"
    assert "matrix.java" not in key, "both JDK legs on one OS download the same files"


def test_the_weekly_run_saves_the_gradle_cache_for_every_pull_request() -> None:
    """A pull request reads the default branch's cache and not another pull request's, and
    this workflow runs on the default branch only on its schedule."""
    workflow = _workflow()
    triggers = workflow.get(True, workflow.get("on"))  # YAML 1.1 reads a bare `on` as True
    assert "schedule" in triggers
    assert "github.event_name == 'schedule'" in _jobs()["java"]["if"]


def test_the_rust_core_is_tested_off_linux() -> None:
    job = _jobs()["rust-os"]
    assert set(job["strategy"]["matrix"]["os"]) == OSES - {"ubuntu-latest"}
    runs = "\n".join(step.get("run", "") for step in job["steps"])
    # Every feature group, so the code behind each one runs off Linux too.
    assert "cargo test --features keys,emoji,fuzzy,encoding" in runs


# ---------------------------------------------------------------------------
# A best-effort failure on main opens an issue
# ---------------------------------------------------------------------------

_HARNESS = """
const script = require('fs').readFileSync(process.argv[2], 'utf8');
const AsyncFunction = (async () => {}).constructor;
const calls = [];
const listForRepo = async () => ({data: JSON.parse(process.env.OPEN_ISSUES)});
const github = {
  paginate: async (fn, args) => (await fn(args)).data,
  rest: {issues: {
    listForRepo,
    createComment: async (args) => calls.push({kind: 'comment', ...args}),
    create: async (args) => calls.push({kind: 'create', ...args}),
  }},
};
const context = {
  serverUrl: 'https://github.com',
  runId: 1,
  sha: 'abcdef0123456',
  repo: {owner: 'o', repo: 'r'},
};
new AsyncFunction('github', 'context', 'require', script)(github, context, require)
  .then(() => console.log(JSON.stringify(calls)));
"""

TITLE = "Best-effort binding failed on main"


def _report() -> dict:
    return _jobs()["best-effort-report"]


def test_the_report_runs_only_on_the_weekly_run_after_a_failure() -> None:
    report = _report()
    condition = report["if"]
    assert "github.event_name == 'schedule'" in condition, condition
    for job in BEST_EFFORT:
        assert f"needs.{job}.result == 'failure'" in condition, condition
        assert job in report["needs"]
    triggers = _workflow().get("on", _workflow().get(True))
    assert "schedule" in triggers


def test_only_the_report_can_write_issues() -> None:
    assert "issues" not in (_workflow().get("permissions") or {})
    assert _report()["permissions"] == {"issues": "write"}


def _file(tmp_path: Path, results: dict[str, str], open_issues: list[dict] | None = None):
    node = shutil.which("node")
    if node is None:
        pytest.skip("node is not installed")
    (step,) = [s for s in _report()["steps"] if "github-script" in str(s.get("uses", ""))]
    for key, expr in step["env"].items():
        job = re.search(r"needs\.(\w+)\.result", expr)
        assert job and key == f"{job.group(1).upper()}_RESULT", (key, expr)
    script = tmp_path / "script.js"
    script.write_text(step["with"]["script"], encoding="utf-8")
    harness = tmp_path / "harness.js"
    harness.write_text(_HARNESS, encoding="utf-8")
    env = {f"{job.upper()}_RESULT": results.get(job, "success") for job in BEST_EFFORT}
    result = subprocess.run(  # noqa: S603 — fixed argv, no shell
        [node, str(harness), str(script)],
        cwd=tmp_path,
        env={**os.environ, **env, "OPEN_ISSUES": json.dumps(open_issues or [])},
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stdout + result.stderr
    return json.loads(result.stdout)


def test_the_issue_names_the_failed_jobs(tmp_path: Path) -> None:
    (call,) = _file(tmp_path, {"node": "failure", "cabi": "failure"})
    assert call["kind"] == "create"
    assert call["title"] == TITLE
    assert "Node binding" in call["body"] and "C ABI" in call["body"]
    assert "Ruby binding" not in call["body"]
    assert call["labels"] == ["bug", "ci"]


def test_a_repeat_failure_comments_on_the_open_issue(tmp_path: Path) -> None:
    (call,) = _file(tmp_path, {"ruby": "failure"}, [{"number": 9, "title": TITLE}])
    assert (call["kind"], call["issue_number"]) == ("comment", 9)
    assert "Ruby binding" in call["body"]


# ---------------------------------------------------------------------------
# Where contributors read it
# ---------------------------------------------------------------------------


def test_bindings_md_states_both_tiers() -> None:
    text = (ROOT / "BINDINGS.md").read_text(encoding="utf-8")
    match = re.search(r"^## Support tiers\n(.*?)(?=^## )", text, re.M | re.S)
    assert match, "BINDINGS.md has no `## Support tiers` section"
    section = match.group(1)
    for name in ("Rust core", "Python", "Java", "Node", "Ruby", "C ABI"):
        assert name in section, name
    assert "Full" in section and "Best effort" in section


def test_the_readme_links_the_tiers() -> None:
    text = (ROOT / "README.md").read_text(encoding="utf-8")
    assert "BINDINGS.md#support-tiers" in text
