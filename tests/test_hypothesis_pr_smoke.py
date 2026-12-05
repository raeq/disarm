"""Every pull request runs the Hypothesis tier, small and replayable.

Until this, the property tests ran in one place: `nightly-hypothesis.yml`, at 03:17 UTC.
A pull request that broke a property found out the next morning, from an issue, and the
marker read "run locally not in CI", so a reader concluded the tier never ran at all.

The `test` job in `ci.yml` now runs `pytest -m hypothesis --hypothesis-profile=pr`. The
`pr` profile is derandomized, so every push of a pull request replays the same examples
and a red run reproduces from its command line alone. It also caps the example budget.
Most tests pin `max_examples` in their own `@settings`, which a profile cannot lower, so
`tests/conftest.py` lowers them itself under this profile and no other. The nightly keeps
the full budget and a fresh seed.

These tests hold the profile, the cap, the workflow step and the marker text together.
"""

from __future__ import annotations

import os
import shlex
import subprocess
import sys
import tomllib
from pathlib import Path

import pytest
import yaml
from conftest import PR_MAX_EXAMPLES
from hypothesis import settings

ROOT = Path(__file__).resolve().parent.parent
CI = ROOT / ".github" / "workflows" / "ci.yml"

#: More than the cap, so a probe that draws this many shows that nothing capped it.
PINNED = 80

_PROBE = f"""
import os
from hypothesis import given, settings, strategies as st

@settings(max_examples={PINNED}, database=None)
@given(st.integers())
def test_draw(x):
    with open(os.environ["PROBE_OUT"], "a") as fh:
        fh.write(f"{{x}}\\n")
"""


def _draws(tmp_path: Path, *options: str) -> list[str]:
    """Run the probe under CI, with this suite's conftest loaded, and return its draws."""
    (tmp_path / "test_probe.py").write_text(_PROBE, encoding="utf-8")
    out = tmp_path / f"draws-{len(list(tmp_path.iterdir()))}.txt"
    env = {k: v for k, v in os.environ.items() if not k.startswith("PYTEST_")}
    env |= {
        "CI": "true",
        "GITHUB_ACTIONS": "true",
        "PROBE_OUT": str(out),
        "PYTHONPATH": str(ROOT / "tests"),
    }
    result = subprocess.run(  # noqa: S603 — fixed argv, no shell
        [
            sys.executable,
            "-m",
            "pytest",
            str(tmp_path / "test_probe.py"),
            "-q",
            "-p",
            "no:cacheprovider",
            "-p",
            "conftest",  # tests/conftest.py: the profile and the cap
            "--rootdir",
            str(tmp_path),
            *options,
        ],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stdout + result.stderr
    return out.read_text(encoding="utf-8").split()


def test_the_pr_profile_is_registered() -> None:
    profile = settings.get_profile("pr")
    assert profile.derandomize is True, "a pull request must replay the same examples"
    assert profile.deadline is None, "a shared runner's timing is not a property"
    assert profile.max_examples == PR_MAX_EXAMPLES
    assert PR_MAX_EXAMPLES < PINNED


def test_a_pinned_budget_is_capped_under_the_pr_profile(tmp_path: Path) -> None:
    draws = _draws(tmp_path, "--hypothesis-profile=pr")
    assert 0 < len(draws) <= PR_MAX_EXAMPLES, len(draws)


def test_the_pr_profile_replays_the_same_examples(tmp_path: Path) -> None:
    """Derandomized: the seed is ignored, so two pushes draw the same inputs."""
    first = _draws(tmp_path, "--hypothesis-profile=pr", "--hypothesis-seed=1")
    second = _draws(tmp_path, "--hypothesis-profile=pr", "--hypothesis-seed=2")
    assert first == second


def test_the_nightly_keeps_the_pinned_budget(tmp_path: Path) -> None:
    """The cap belongs to the pull-request run alone."""
    draws = _draws(tmp_path, "--hypothesis-profile=nightly", "--hypothesis-seed=7")
    assert len(draws) == PINNED, len(draws)


def _test_job_hypothesis_commands() -> list[list[str]]:
    workflow = yaml.safe_load(CI.read_text(encoding="utf-8"))
    jobs = workflow["jobs"]
    assert "test" in jobs["all-ok"]["needs"], "the rollup no longer requires the test job"
    commands = []
    for step in jobs["test"]["steps"]:
        for line in str(step.get("run", "")).splitlines():
            if line.strip().startswith("pytest "):
                argv = shlex.split(line, comments=True)
                if "-m" in argv and argv[argv.index("-m") + 1].startswith("hypothesis"):
                    commands.append(argv)
    return commands


def test_the_required_test_job_runs_the_tier_under_the_profile() -> None:
    (argv,) = _test_job_hypothesis_commands()
    assert "--hypothesis-profile=pr" in argv, argv
    assert argv[argv.index("--dist") + 1] == "loadfile", "register_lang needs per-file workers"


@pytest.mark.parametrize("phrase", ["nightly", "pull request"])
def test_the_marker_names_both_runs(phrase: str) -> None:
    pyproject = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))
    markers = pyproject["tool"]["pytest"]["ini_options"]["markers"]
    (marker,) = [m for m in markers if m.startswith("hypothesis:")]
    assert phrase in marker, marker
    assert "not in CI" not in marker, marker


def test_the_testing_guide_no_longer_says_ci_runs_tier_1_only() -> None:
    text = (ROOT / "docs" / "contributing" / "testing.md").read_text(encoding="utf-8")
    assert "CI runs Tier 1 only" not in text
    assert "--hypothesis-profile=pr" in text
