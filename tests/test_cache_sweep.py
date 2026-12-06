"""What CI saves on `main` for pull requests survives until a pull request reads it.

A pull request reads the default branch's cache and never another pull request's, and
`ci.yml` runs on `main` only on its weekly schedule. Two caches rest on that: the Gradle
downloads for the Java legs and the Hebrew dictionary. Both were gone within hours, for
two reasons:

- `cache-cleanup.yml` deleted every entry created more than 6 hours ago, on every ref,
  `main` included, so the Monday entries lived at most 12 hours of the week.
- Every pull request saved its own entries, about 2.4 GB per pull request (Rust build
  caches, and Gradle on three OSes), so with four pull requests open the repository passed
  GitHub's 10 GB limit and least-recently-used eviction removed an entry that nobody had
  read for about 25 minutes.

Now the sweep keeps the entries a pull request reads from `main`, and `ci.yml` saves its
Rust build caches and the Gradle downloads on `main` only. Its weekly run saves them, and
so does a manual run (`gh workflow run ci.yml --ref main`), which refills them without
waiting for Monday. The sweep's script runs here under bash with `gh` and `date`
replaced, so these tests read what it deletes rather than what its source looks like.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import stat
import subprocess
import sys
from datetime import UTC, datetime, timedelta
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"
MAIN = "refs/heads/main"
ON_MAIN_ONLY = "${{ github.ref == 'refs/heads/main' }}"
NOW = datetime(2026, 12, 7, 12, 0, 0, tzinfo=UTC)


def _workflow(name: str) -> dict:
    return yaml.safe_load((WORKFLOWS / name).read_text(encoding="utf-8"))


def _sweep_step() -> dict:
    (step,) = _workflow("cache-cleanup.yml")["jobs"]["sweep-stale"]["steps"]
    return step


def _keep_on_main() -> list[str]:
    return _sweep_step()["env"]["KEEP_ON_MAIN"].split()


def _ci_cache_steps(prefix: str) -> list[tuple[str, dict, dict]]:
    """(job id, job, step) for every step in `ci.yml` whose action starts with `prefix`."""
    return [
        (job_id, job, step)
        for job_id, job in _workflow("ci.yml")["jobs"].items()
        for step in job.get("steps", [])
        if str(step.get("uses", "")).startswith(prefix)
    ]


def _literal_prefix(key: str) -> str:
    """The part of a cache key before its first expression."""
    return key.split("${{", 1)[0]


# ---------------------------------------------------------------------------
# What ci.yml saves on main, and only there
# ---------------------------------------------------------------------------


def test_pull_requests_restore_the_rust_build_caches_and_do_not_save_them() -> None:
    """These were most of the 2.4 GB each pull request run saved."""
    steps = _ci_cache_steps("Swatinem/rust-cache@")
    assert steps, "ci.yml has no rust-cache step"
    for job_id, _, step in steps:
        assert (step.get("with") or {}).get("save-if") == ON_MAIN_ONLY, job_id


def test_pull_requests_restore_the_gradle_downloads_and_do_not_save_them() -> None:
    """Each Java run saved about 670 MB of Gradle entries, one per OS."""
    assert not [s for s in _ci_cache_steps("actions/cache@") if s[0] == "java"]
    steps = _workflow("ci.yml")["jobs"]["java"]["steps"]
    (restore,) = [s for s in steps if str(s.get("uses", "")).startswith("actions/cache/restore@")]
    (save,) = [s for s in steps if str(s.get("uses", "")).startswith("actions/cache/save@")]
    (gradle,) = [s for s in steps if "./gradlew" in str(s.get("run", ""))]
    assert steps.index(restore) < steps.index(gradle) < steps.index(save)
    assert restore["uses"].split("@")[1] == save["uses"].split("@")[1]
    assert "github.ref == 'refs/heads/main'" in save["if"]
    assert f"steps.{restore['id']}.outputs.cache-hit != 'true'" in save["if"]
    assert save["with"]["key"] == f"${{{{ steps.{restore['id']}.outputs.cache-primary-key }}}}"
    assert save["with"]["path"] == restore["with"]["path"]


def _saved_on_main() -> set[str]:
    """The key prefixes `ci.yml` saves on `main` for pull requests to read.

    A rust-cache key is `v0-rust-<job id>-<os>-...` unless the step names its own key.
    An `actions/cache` or `actions/cache/save` key is read up to its first expression; a
    save that reuses a restore step's primary key is read from that restore step.
    """
    prefixes = set()
    for job_id, _, step in _ci_cache_steps("Swatinem/rust-cache@"):
        given = step.get("with") or {}
        assert not {"key", "shared-key", "prefix-key"} & set(given), (
            f"{job_id} names its own rust-cache key; teach this test to read it"
        )
        prefixes.add(f"v0-rust-{job_id}-")
    for prefix in ("actions/cache@", "actions/cache/save@"):
        for job_id, job, step in _ci_cache_steps(prefix):
            key = step["with"]["key"]
            if reused := re.fullmatch(
                r"\$\{\{ steps\.([\w-]+)\.outputs\.cache-primary-key \}\}", key
            ):
                (source,) = [s for s in job["steps"] if s.get("id") == reused.group(1)]
                key = source["with"]["key"]
            assert _literal_prefix(key), f"{job_id}: a cache key with no literal head"
            prefixes.add(_literal_prefix(key))
    return prefixes


def _ci_triggers() -> dict:
    workflow = _workflow("ci.yml")
    return workflow.get(True, workflow.get("on"))  # YAML 1.1 reads a bare `on` as True


def test_ci_reaches_main_only_on_its_weekly_run_or_by_hand() -> None:
    """So what it saves on `main` comes from those runs, and every job runs in them."""
    triggers = _ci_triggers()
    assert "schedule" in triggers and "push" not in triggers
    changes = _workflow("ci.yml")["jobs"]["changes"]["steps"]
    (checkout,) = [s for s in changes if str(s.get("uses", "")).startswith("actions/checkout@")]
    # A one-commit checkout has no parent, so on `main` the path filter matches every file
    # and every `needs.changes.outputs.*` condition holds.
    assert "fetch-depth" not in (checkout.get("with") or {})


def test_ci_can_be_run_by_hand_to_seed_main() -> None:
    """A pull request restores only what `main` holds, and the weekly run comes once a
    week. After the caches are lost, `gh workflow run ci.yml --ref main` refills them."""
    assert "workflow_dispatch" in _ci_triggers()


_EXPRESSION = re.compile(r"^\$\{\{(.*)\}\}$", re.S)


def _runs(condition: object, event: str, results: dict[str, str], matched: bool = True) -> bool:
    """A job's `if:` under `event`, with each job in `results` ending that way (others
    succeed) and every path filter `matched` or not. On `main` every filter matches."""
    if condition is None:
        return True
    expr = str(condition).strip()
    if m := _EXPRESSION.match(expr):
        expr = m.group(1)

    def need(m: re.Match[str]) -> str:
        job = m.group(1) or m.group(2)
        if m.group(3).startswith("outputs."):
            return repr(str(matched).lower())
        return repr(results.get(job, "success"))

    expr = re.sub(r"needs(?:\.([\w-]+)|\['([\w-]+)'\])\.(result|outputs\.\w+)", need, expr)
    expr = expr.replace("github.event_name", repr(event))
    expr = re.sub(r"\b(always|success)\(\)", "True", expr)
    expr = re.sub(r"!cancelled\(\)", "True", expr)
    expr = expr.replace("&&", " and ").replace("||", " or ")
    expr = re.sub(r"!(?!=)", " not ", expr)
    assert re.fullmatch(r"[\s\w'()=!.\[\]-]*", expr), f"an expression this test cannot read: {expr}"
    return bool(eval(expr, {"__builtins__": {}}, {"True": True}))  # noqa: S307 - workflow's own


#: Jobs a manual run skips although the weekly run runs them, and why.
MANUAL_RUN_SKIPS = {
    # rustsec/audit-check opens issues only on `schedule`. On any other event it writes a
    # check run, which needs `checks: write`; it falls back to the log only when
    # GITHUB_HEAD_REF is set, as on a pull request. On a manual run it would fail.
    "cargo-audit",
    # Files the rolling issue for an unattended failure. A manual run has someone reading it.
    "best-effort-report",
}


def test_a_manual_run_runs_what_the_weekly_run_runs() -> None:
    """Also with no path filter matched, so a job that names `schedule` to run whatever
    changed has to name the manual run too, rather than rest on the filter."""
    jobs = _workflow("ci.yml")["jobs"]
    assert MANUAL_RUN_SKIPS <= set(jobs)
    failed = {need: "failure" for need in jobs}
    for job_id, job in jobs.items():
        for results, matched in (({}, True), (failed, True), ({}, False)):
            weekly = _runs(job.get("if"), "schedule", results, matched)
            manual = _runs(job.get("if"), "workflow_dispatch", results, matched)
            if job_id in MANUAL_RUN_SKIPS:
                assert not manual, f"{job_id} runs on a manual run"
            else:
                assert manual == weekly, f"{job_id}: weekly {weekly}, manual {manual}"
    assert _runs(jobs["cargo-audit"].get("if"), "schedule", {})
    assert _runs(jobs["best-effort-report"]["if"], "schedule", failed)


@pytest.mark.parametrize(
    "context", ["github.event.pull_request", "github.base_ref", "github.head_ref"]
)
def test_no_job_on_a_manual_run_reads_pull_request_context(context: str) -> None:
    for job_id, job in _workflow("ci.yml")["jobs"].items():
        if context in yaml.safe_dump(job):
            assert not _runs(job.get("if"), "workflow_dispatch", {}), (
                f"{job_id} reads {context}, which a manual run does not have"
            )


def test_the_expression_reader_reads_the_shapes_ci_uses() -> None:
    assert _runs("needs.changes.outputs.code == 'true'", "schedule", {})
    assert not _runs("github.event_name == 'pull_request'", "workflow_dispatch", {})
    assert _runs("github.event_name != 'workflow_dispatch'", "schedule", {})
    assert not _runs("${{ github.event_name != 'workflow_dispatch' }}", "workflow_dispatch", {})
    assert _runs("always() && (needs.ruby.result == 'failure')", "schedule", {"ruby": "failure"})
    assert not _runs("always() && (needs.ruby.result == 'failure')", "schedule", {})


def test_the_sweep_keeps_exactly_what_ci_saves_on_main() -> None:
    keep = _keep_on_main()
    assert len(keep) == len(set(keep)), "KEEP_ON_MAIN repeats a prefix"
    assert set(keep) == _saved_on_main()


def test_no_kept_prefix_reaches_another_workflows_cache() -> None:
    """A prefix that matched another workflow's key would keep that entry on main too."""
    others = {
        f"v0-rust-{job_id}-"
        for path in WORKFLOWS.glob("*.yml")
        if path.name != "ci.yml"
        for job_id, job in (_workflow(path.name).get("jobs") or {}).items()
        for step in job.get("steps", [])
        if str(step.get("uses", "")).startswith("Swatinem/rust-cache@")
    }
    for prefix in _keep_on_main():
        for other in others:
            assert not other.startswith(prefix), (prefix, other)


# ---------------------------------------------------------------------------
# The sweep, run
# ---------------------------------------------------------------------------

_GH = """#!{python}
import json, os, subprocess, sys
args = sys.argv[1:]
if "DELETE" in args:
    with open(os.environ["DELETED"], "a", encoding="utf-8") as log:
        log.write(args[-1].rsplit("/", 1)[1] + "\\n")
    sys.exit(0)
jq = args[args.index("--jq") + 1]
caches = {{"actions_caches": json.loads(os.environ["CACHES"])}}
sys.stdout.write(subprocess.run(
    ["jq", "-r", jq], input=json.dumps(caches), capture_output=True, text=True, check=True
).stdout)
"""

# GNU date's three forms the sweep uses, at a fixed now, so this runs where `date` is BSD.
_DATE = """#!{python}
import re, sys
from datetime import datetime, timedelta, timezone
args = sys.argv[1:]
value, fmt = args[args.index("-d") + 1], args[-1]
now = datetime.fromisoformat("{now}")
if m := re.fullmatch(r"(\\d+) hours ago", value):
    when = now - timedelta(hours=int(m.group(1)))
elif value.startswith("@"):
    when = datetime.fromtimestamp(int(value[1:]), timezone.utc)
else:
    when = datetime.fromisoformat(value.replace("Z", "+00:00"))
print(int(when.timestamp()) if fmt == "+%s" else when.strftime(fmt[1:]))
"""


def _entry(id_: int, ref: str, key: str, hours_old: float) -> dict:
    created = NOW - timedelta(hours=hours_old)
    return {
        "id": id_,
        "ref": ref,
        "key": key,
        "created_at": created.strftime("%Y-%m-%dT%H:%M:%S.123456Z"),
        "last_accessed_at": NOW.strftime("%Y-%m-%dT%H:%M:%S.123456Z"),
    }


def _sweep(tmp_path: Path, caches: list[dict]) -> tuple[set[int], str]:
    if sys.platform == "win32":
        pytest.skip("the sweep runs on a Linux runner; bash.exe on Windows is WSL")
    if shutil.which("bash") is None or shutil.which("jq") is None:
        pytest.skip("bash and jq are needed to run the sweep")
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    for name, body in (("gh", _GH), ("date", _DATE)):
        stub = bin_dir / name
        stub.write_text(body.format(python=sys.executable, now=NOW.isoformat()), encoding="utf-8")
        stub.chmod(stub.stat().st_mode | stat.S_IXUSR)
    deleted = tmp_path / "deleted"
    deleted.touch()
    step = _sweep_step()
    env = {
        **os.environ,
        "PATH": f"{bin_dir}{os.pathsep}{os.environ['PATH']}",
        "REPO": "o/r",
        "MAX_AGE_HOURS": "6",
        "KEEP_ON_MAIN": step["env"]["KEEP_ON_MAIN"],
        "CACHES": json.dumps(caches),
        "DELETED": str(deleted),
    }
    result = subprocess.run(  # noqa: S603 - fixed argv, the script is the workflow's own
        ["bash", "-c", step["run"]],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stdout + result.stderr
    return {int(line) for line in deleted.read_text(encoding="utf-8").split()}, result.stdout


def test_the_sweep_keeps_what_pull_requests_read_on_main(tmp_path: Path) -> None:
    gradle = "gradle-Linux-X64-f2712029"
    lint = "v0-rust-lint-Linux-x64-89e587de-dc4f881b"
    caches = [
        _entry(1, MAIN, gradle, 30),
        _entry(2, MAIN, "hebrew-dict-0a1b2c", 150),
        _entry(3, MAIN, lint, 30),
        # Another workflow's build cache on main: its own pushes to main replace it.
        _entry(4, MAIN, "v0-rust-perf-signals-Linux-x64-0c0b627b-dc4f881b", 30),
        # A pull request's entries are still swept, whatever their key.
        _entry(5, "refs/pull/9/merge", gradle, 30),
        _entry(6, "refs/pull/9/merge", lint, 30),
        # Young entries stay, as before.
        _entry(7, "refs/pull/9/merge", lint, 1),
        _entry(8, MAIN, "v0-rust-perf-signals-Linux-x64-0c0b627b-dc4f881b", 1),
    ]
    deleted, log = _sweep(tmp_path, caches)
    assert deleted == {4, 5, 6}
    assert "Kept 3" in log, log


def test_a_prefix_is_matched_at_the_start_of_the_key(tmp_path: Path) -> None:
    caches = [_entry(1, MAIN, "x-gradle-Linux-X64-f2712029", 30)]
    deleted, _ = _sweep(tmp_path, caches)
    assert deleted == {1}


def test_every_kept_prefix_names_a_key_family() -> None:
    """A bare `v0-rust-` or an empty prefix would keep every entry on main."""
    for prefix in _keep_on_main():
        assert re.fullmatch(r"[a-z0-9]+(-[a-z0-9]+)*-", prefix), prefix
        assert prefix not in {"v0-rust-", "v0-"}, prefix
