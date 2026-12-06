"""Every pytest run in a workflow prints why each skipped test skipped.

A skip guard for a missing tool, Windows or the host's Unicode version is correct on a
contributor's machine and wrong on a CI runner that has the tool, and only the reason tells
the two apart. Without `-rs` a log says `73 skipped` and nothing else, so a guard that fires
where it should not reads the same as one that fires where it should.
"""

from __future__ import annotations

import shlex
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"


def _pytest_commands() -> list[tuple[str, str, list[str]]]:
    """(workflow, job, argv) for every shell line in a step that starts pytest."""
    found = []
    for path in sorted(WORKFLOWS.glob("*.yml")):
        jobs = yaml.safe_load(path.read_text(encoding="utf-8")).get("jobs", {})
        for job_id, job in jobs.items():
            for step in job.get("steps", []):
                for line in str(step.get("run", "")).splitlines():
                    stripped = line.strip()
                    if stripped.startswith(("pytest ", "python -m pytest ")):
                        argv = shlex.split(stripped.rstrip("\\"), comments=True)
                        found.append((path.name, job_id, argv))
    return found


def _reports_skips(argv: list[str]) -> bool:
    """Whether `argv` asks pytest's summary for skips: `-r` with `s`, `a` or `A`."""
    chars = ""
    for i, arg in enumerate(argv):
        if arg == "-r" and i + 1 < len(argv):
            chars = argv[i + 1]
        elif arg.startswith("-r") and not arg.startswith("--"):
            chars = arg[2:]
    return any(c in chars for c in "saA")


def test_the_workflows_run_pytest() -> None:
    assert len(_pytest_commands()) >= 5, "the parser no longer finds the workflows' pytest runs"


@pytest.mark.parametrize(
    ("argv", "expected"),
    [
        (["pytest", "tests/", "-q"], False),
        (["pytest", "tests/", "-rs"], True),
        (["pytest", "tests/", "-ra"], True),
        (["pytest", "tests/", "-r", "fEs"], True),
        (["pytest", "tests/", "-rs", "-rf"], False),
        (["pytest", "tests/", "--rootdir=x"], False),
    ],
)
def test_the_check_reads_the_last_report_option(argv: list[str], expected: bool) -> None:
    assert _reports_skips(argv) is expected


def test_every_workflow_pytest_run_reports_its_skips() -> None:
    silent = [
        f"{workflow} job {job}: {shlex.join(argv)}"
        for workflow, job, argv in _pytest_commands()
        if not _reports_skips(argv)
    ]
    assert not silent, "add -rs so the log names each skip's reason:\n" + "\n".join(silent)
