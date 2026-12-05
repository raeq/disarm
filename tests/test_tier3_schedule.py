"""Tier 3 runs every week, not only when a release tag is pushed.

`tier3.yml` holds the exhaustive sweeps (every Hangul syllable, the BMP, the CJK
ideographs, the Indic blocks, every scalar through the anomaly detector) and the formal
invariants. Its one trigger was `workflow_call`, from `publish.yml`, so a change that broke
one of them surfaced when a tag was pushed, and the release stopped there.

It now also runs on a weekly `schedule` and on `workflow_dispatch`. A scheduled failure
opens an issue, as `nightly-hypothesis.yml` does. A trigger that fires only on a schedule
breaks unseen, so these tests hold the triggers, the permissions and the issue step
together, and run the step's script under node with `github` stubbed, so they read what
the workflow would file rather than what its source looks like.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"
TIER3 = WORKFLOWS / "tier3.yml"

FAILED = "Weekly Tier 3 run failed"
NO_VERDICT = "Weekly Tier 3 run did not reach a verdict"
JOB_NAME = "Tier 3 (exhaustive + formal)"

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


def _workflow() -> dict:
    return yaml.safe_load(TIER3.read_text(encoding="utf-8"))


def _triggers() -> dict:
    # PyYAML reads the bare key `on` as the boolean True.
    workflow = _workflow()
    return workflow.get("on", workflow.get(True))


def _report_job() -> tuple[str, dict]:
    jobs = _workflow()["jobs"]
    (entry,) = [
        (name, job)
        for name, job in jobs.items()
        if any("github-script" in str(step.get("uses", "")) for step in job.get("steps", []))
    ]
    return entry


def _file(tmp_path: Path, failed: str, open_issues: list[dict] | None = None) -> list[dict]:
    node = shutil.which("node")
    if node is None:
        pytest.skip("node is not installed")
    _, job = _report_job()
    (step,) = [s for s in job["steps"] if "github-script" in str(s.get("uses", ""))]
    script = tmp_path / "script.js"
    script.write_text(step["with"]["script"], encoding="utf-8")
    harness = tmp_path / "harness.js"
    harness.write_text(_HARNESS, encoding="utf-8")
    result = subprocess.run(  # noqa: S603 — fixed argv, no shell
        [node, str(harness), str(script)],
        cwd=tmp_path,
        env={
            **os.environ,
            "FAILED": failed,
            "RESULT": "failure",
            "OPEN_ISSUES": json.dumps(open_issues or []),
        },
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stdout + result.stderr
    return json.loads(result.stdout)


# ---------------------------------------------------------------------------
# Triggers and permissions
# ---------------------------------------------------------------------------


def test_the_release_path_still_calls_it() -> None:
    assert "workflow_call" in _triggers()


def test_it_runs_weekly_off_the_hour() -> None:
    (entry,) = _triggers()["schedule"]
    minute, hour, day_of_month, month, day_of_week = entry["cron"].split()
    assert minute.isdigit() and int(minute) not in (0, 30), (
        f"{entry['cron']}: on the hour or half hour, where GitHub's cron queue is longest"
    )
    assert (day_of_month, month) == ("*", "*") and day_of_week.isdigit(), (
        f"{entry['cron']} is not once a week"
    )


def test_it_can_be_started_by_hand() -> None:
    assert "workflow_dispatch" in _triggers()


def test_only_the_issue_job_can_write_issues() -> None:
    workflow = _workflow()
    assert "issues" not in (workflow.get("permissions") or {}), "issues: write is workflow-wide"
    name, report = _report_job()
    assert report["permissions"] == {"issues": "write"}, report.get("permissions")
    for other, job in workflow["jobs"].items():
        if other != name:
            assert "issues" not in (job.get("permissions") or {}), other


def test_the_issue_job_runs_only_after_a_scheduled_failure() -> None:
    _, report = _report_job()
    condition = report["if"]
    assert "failure()" in condition, condition
    assert "github.event_name == 'schedule'" in condition, condition


def test_the_tests_name_their_failed_steps() -> None:
    """The issue reads the failed steps from the job's output, so every test step has an id."""
    jobs = _workflow()["jobs"]
    _, report = _report_job()
    (needed,) = [report["needs"]] if isinstance(report["needs"], str) else report["needs"]
    job = jobs[needed]
    assert job["name"] == JOB_NAME
    tests = [s for s in job["steps"] if re.search(r"\b(cargo test|pytest)\b", s.get("run", ""))]
    assert tests, "no test step found"
    for step in tests:
        assert step.get("id"), f"test step without an id cannot be named: {step.get('name')}"
    assert "steps.verdict.outputs.failed" in job["outputs"]["failed"]


def test_every_caller_grants_what_the_issue_job_asks_for() -> None:
    """A called workflow cannot hold more than its caller grants.

    GitHub refuses to start a run whose reusable workflow asks for a permission the
    calling job does not have, whether or not the asking job would run. Without the
    grant, `publish.yml` would fail at startup on the next release.
    """
    callers = 0
    for path in sorted(WORKFLOWS.glob("*.yml")):
        document = yaml.safe_load(path.read_text(encoding="utf-8")) or {}
        for name, job in (document.get("jobs") or {}).items():
            if isinstance(job, dict) and "tier3.yml" in str(job.get("uses", "")):
                callers += 1
                granted = job.get("permissions") or {}
                assert granted.get("issues") == "write", f"{path.name}:{name} grants {granted}"
                assert granted.get("contents") == "read", f"{path.name}:{name} grants {granted}"
    assert callers, "nothing calls tier3.yml"


# ---------------------------------------------------------------------------
# What the issue says
# ---------------------------------------------------------------------------


def test_a_failed_test_step_names_the_job_and_the_step(tmp_path: Path) -> None:
    (call,) = _file(tmp_path, "exhaustive-anomalies formal")
    assert call["kind"] == "create"
    assert call["title"] == FAILED
    assert JOB_NAME in call["body"]
    assert "`exhaustive-anomalies`" in call["body"]
    assert "`formal`" in call["body"]
    assert call["labels"] == ["bug", "ci"]


def test_a_setup_failure_does_not_claim_a_test_failed(tmp_path: Path) -> None:
    (call,) = _file(tmp_path, "")
    assert call["kind"] == "create"
    assert call["title"] == NO_VERDICT
    assert JOB_NAME in call["body"]
    assert "No test failed" in call["body"]
    assert call["labels"] == ["ci"]


def test_each_kind_keeps_its_own_rolling_issue(tmp_path: Path) -> None:
    both = [{"number": 1, "title": NO_VERDICT}, {"number": 2, "title": FAILED}]

    (call,) = _file(tmp_path, "formal", both)
    assert (call["kind"], call["issue_number"]) == ("comment", 2)

    (call,) = _file(tmp_path, "", both)
    assert (call["kind"], call["issue_number"]) == ("comment", 1)
