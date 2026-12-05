"""The `serial` tier must actually run somewhere (#997 review).

A few tests measure wall-clock parallelism — #70's GIL-release guard proves the GIL is
released by finishing two batches on two threads faster than one thread can. Under
`-n auto` every core already has a worker on it, so there is no idle core for the second
thread and the measurement is of the box being full. #997 made `-n auto` the default and
the guard answered by skipping itself, which is correct locally and meant CI never ran it
at all: `2 skipped`, on every run, in a log nobody reads for skips.

So those tests carry `@pytest.mark.serial`, the parallel run deselects them, and CI runs
them in a step of their own with `-n 0`. These tests hold the three pieces together, since
losing any one of them puts the guard back to running nowhere without a single failure.
"""

from __future__ import annotations

import ast
import shlex
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
CI = ROOT / ".github" / "workflows" / "ci.yml"


def _test_job_pytest_commands() -> list[list[str]]:
    """Every `pytest` invocation in the CI job that `All checks passed` requires, split."""
    workflow = yaml.safe_load(CI.read_text(encoding="utf-8"))
    jobs = workflow["jobs"]
    assert "test" in jobs["all-ok"]["needs"], "the rollup no longer requires the test job"
    commands = []
    for step in jobs["test"]["steps"]:
        for line in str(step.get("run", "")).splitlines():
            # Filter before splitting: other steps' shell lines (a trailing `\`
            # continuation, for one) are not valid on their own.
            if line.strip().startswith("pytest "):
                commands.append(shlex.split(line, comments=True))
    return commands


def _option(argv: list[str], flag: str) -> str | None:
    """The value of the last `flag` in `argv` — the one pytest honours."""
    value = None
    for i, arg in enumerate(argv):
        if arg == flag and i + 1 < len(argv):
            value = argv[i + 1]
        elif arg.startswith(f"{flag}="):
            value = arg[len(flag) + 1 :]
    return value


def test_the_marker_is_registered(pytestconfig: pytest.Config) -> None:
    """Read from pytest's parsed config, which is what decides whether the marker exists."""
    markers = pytestconfig.getini("markers")
    assert any(m.split(":", 1)[0].strip() == "serial" for m in markers), markers


def test_the_default_run_deselects_it(pytestconfig: pytest.Config) -> None:
    """Bare `pytest` is `-n auto`, which is exactly where these cannot be measured."""
    addopts = pytestconfig.getini("addopts")
    assert "not serial" in (_option(addopts, "-m") or ""), addopts


def test_ci_parallel_run_deselects_it() -> None:
    """CI's `-m` replaces the one in `addopts`, so it has to say `not serial` itself."""
    main = [argv for argv in _test_job_pytest_commands() if "--cov=disarm" in argv]
    assert len(main) == 1, main
    assert "not serial" in (_option(main[0], "-m") or ""), main[0]


def test_ci_runs_it_serially() -> None:
    serial = [argv for argv in _test_job_pytest_commands() if _option(argv, "-m") == "serial"]
    assert len(serial) == 1, _test_job_pytest_commands()
    assert _option(serial[0], "-n") == "0", serial[0]


# ---------------------------------------------------------------------------
# Every test that reads a wall clock is in the tier
# ---------------------------------------------------------------------------
#
# A test that times itself with a wall clock and asserts on the result measures the
# machine as well as the code. Under xdist every core already has a worker on it, so on a
# loaded runner such a test fails with no change to the code: the linearity bound on
# `normalize` in `test_cve_vectors.py` failed that way on a required matrix leg. So a test
# that reaches a wall clock must carry `serial`, which keeps it off the parallel runs.
#
# The scan reads each test's source with `ast`, follows the calls it makes into the
# helpers of its own module (module functions, the methods of its class, and fixtures it
# names as parameters), and fails a test that reaches one of `WALL_CLOCKS` without the
# marker. It runs nothing and times nothing.
#
# The CPU clocks (`time.thread_time`, `time.process_time`) are not wall clocks: they count
# this thread's or this process's own CPU time, so other workers do not move them.
# `test_growth_census.py` uses `thread_time` for exactly that reason, so it can run in
# parallel.

#: The `time` functions that read elapsed real time.
WALL_CLOCKS = frozenset(
    {"perf_counter", "perf_counter_ns", "monotonic", "monotonic_ns", "time", "time_ns"}
)
#: The `timeit` names that time code with `perf_counter`.
TIMEIT_CLOCKS = frozenset({"timeit", "repeat", "default_timer", "Timer"})


def _is_serial_mark(node: ast.expr) -> bool:
    """`pytest.mark.serial`, `mark.serial`, or a list or tuple holding one."""
    if isinstance(node, (ast.List, ast.Tuple)):
        return any(_is_serial_mark(element) for element in node.elts)
    if isinstance(node, ast.Call):
        node = node.func
    return (
        isinstance(node, ast.Attribute)
        and node.attr == "serial"
        and (
            (isinstance(node.value, ast.Attribute) and node.value.attr == "mark")
            or (isinstance(node.value, ast.Name) and node.value.id == "mark")
        )
    )


class _ModuleScan:
    """What one test module's source says about clocks, helpers and the marker."""

    def __init__(self, source: str) -> None:
        self.tree = ast.parse(source)
        self.module_aliases: dict[str, str] = {}  # local name -> "time" or "timeit"
        self.clock_names: set[str] = set()  # `from time import perf_counter as pc`
        for node in ast.walk(self.tree):
            if isinstance(node, ast.Import):
                for alias in node.names:
                    if alias.name in ("time", "timeit"):
                        self.module_aliases[alias.asname or alias.name] = alias.name
            elif isinstance(node, ast.ImportFrom) and node.module in ("time", "timeit"):
                clocks = WALL_CLOCKS if node.module == "time" else TIMEIT_CLOCKS
                for alias in node.names:
                    if alias.name in clocks:
                        self.clock_names.add(alias.asname or alias.name)
        self.functions = {
            node.name: node
            for node in self.tree.body
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))
        }
        self.classes = {
            node.name: node for node in self.tree.body if isinstance(node, ast.ClassDef)
        }
        self.module_serial = any(
            isinstance(node, ast.Assign)
            and any(isinstance(t, ast.Name) and t.id == "pytestmark" for t in node.targets)
            and _is_serial_mark(node.value)
            for node in self.tree.body
        )

    def _reads_a_clock_directly(self, func: ast.AST) -> bool:
        for node in ast.walk(func):
            if isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name):
                module = self.module_aliases.get(node.value.id)
                if (module == "time" and node.attr in WALL_CLOCKS) or (
                    module == "timeit" and node.attr in TIMEIT_CLOCKS
                ):
                    return True
            if isinstance(node, ast.Name) and node.id in self.clock_names:
                return True
        return False

    def _callees(self, func: ast.FunctionDef | ast.AsyncFunctionDef, owner: str | None):
        """The module functions and methods of `owner` that `func` names or calls."""
        methods = self._methods(owner)
        names = {arg.arg for arg in func.args.args}  # fixtures it asks for
        for node in ast.walk(func):
            if isinstance(node, ast.Name):
                names.add(node.id)
            elif (
                isinstance(node, ast.Attribute)
                and isinstance(node.value, ast.Name)
                and node.value.id in ("self", "cls", owner)
                and node.attr in methods
            ):
                yield methods[node.attr], owner
        for name in names:
            if name in self.functions:
                yield self.functions[name], None

    def _methods(self, owner: str | None) -> dict[str, ast.FunctionDef | ast.AsyncFunctionDef]:
        if owner is None or owner not in self.classes:
            return {}
        return {
            node.name: node
            for node in self.classes[owner].body
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))
        }

    def reaches_a_wall_clock(
        self, func: ast.FunctionDef | ast.AsyncFunctionDef, owner: str | None
    ) -> bool:
        seen: set[int] = set()
        stack = [(func, owner)]
        while stack:
            current, current_owner = stack.pop()
            if id(current) in seen:
                continue
            seen.add(id(current))
            if self._reads_a_clock_directly(current):
                return True
            stack.extend(self._callees(current, current_owner))
        return False

    def unmarked_timed_tests(self) -> list[str]:
        if self.module_serial:
            return []
        found = []
        for name, func in self.functions.items():
            if (
                name.startswith("test")
                and not any(_is_serial_mark(d) for d in func.decorator_list)
                and self.reaches_a_wall_clock(func, None)
            ):
                found.append(name)
        for class_name, cls in self.classes.items():
            if not class_name.startswith("Test") or any(
                _is_serial_mark(d) for d in cls.decorator_list
            ):
                continue
            for name, method in self._methods(class_name).items():
                if (
                    name.startswith("test")
                    and not any(_is_serial_mark(d) for d in method.decorator_list)
                    and self.reaches_a_wall_clock(method, class_name)
                ):
                    found.append(f"{class_name}::{name}")
        return found


def test_every_test_that_reads_a_wall_clock_is_serial() -> None:
    unmarked = []
    for path in sorted((ROOT / "tests").rglob("test_*.py")):
        scan = _ModuleScan(path.read_text(encoding="utf-8"))
        rel = path.relative_to(ROOT).as_posix()
        unmarked += [f"{rel}::{name}" for name in scan.unmarked_timed_tests()]
    assert not unmarked, (
        "these tests read a wall clock and run under xdist; mark them "
        f"`@pytest.mark.serial`, or time them with `time.thread_time`: {unmarked}"
    )


_TIMED = {
    "in the test": "import time\ndef test_a():\n    t = time.perf_counter()\n"
    "    assert time.perf_counter() - t < 1\n",
    "module alias": "import time as t\ndef test_a():\n    assert t.monotonic() > 0\n",
    "imported by name": "from time import perf_counter as pc\ndef test_a():\n    assert pc() > 0\n",
    "timeit": "import timeit\ndef test_a():\n    assert timeit.timeit('1', number=1) < 1\n",
    "nested function": "import time\ndef test_a():\n    def cost():\n"
    "        return time.perf_counter()\n    assert cost() < 1\n",
    "helper two deep": "import time\ndef _t():\n    return time.perf_counter()\n"
    "def _r():\n    return _t()\ndef test_a():\n    assert _r() < 1\n",
    "method of its class": "import time\nclass TestA:\n    def _t(self):\n"
    "        return time.time()\n    def test_a(self):\n        assert self._t() > 0\n",
    "fixture it asks for": "import time\nimport pytest\n@pytest.fixture\ndef started():\n"
    "    return time.perf_counter()\ndef test_a(started):\n    assert started\n",
}

_NOT_FLAGGED = {
    "marked test": "import pytest, time\n@pytest.mark.serial\ndef test_a():\n"
    "    assert time.perf_counter()\n",
    "marked class": "import pytest, time\n@pytest.mark.serial\nclass TestA:\n"
    "    def test_a(self):\n        assert time.perf_counter()\n",
    "marked module": "import pytest, time\npytestmark = [pytest.mark.slow, pytest.mark.serial]\n"
    "def test_a():\n    assert time.perf_counter()\n",
    # A CPU clock is not a wall clock.
    "thread_time": "import time\ndef test_a():\n    assert time.thread_time() >= 0\n",
    "process_time": "import time\ndef test_a():\n    assert time.process_time() >= 0\n",
    # Sleeping reads no clock, and a helper that times something is not reached unless called.
    "sleep": "import time\ndef test_a():\n    time.sleep(0)\n",
    "helper not called": "import time\ndef _t():\n    return time.perf_counter()\n"
    "def test_a():\n    assert True\n",
    # A name that only shares a clock's name.
    "own function named time": "def time():\n    return 1\ndef test_a():\n    assert time() == 1\n",
}


@pytest.mark.parametrize("source", list(_TIMED.values()), ids=list(_TIMED))
def test_the_scan_finds_a_timed_test(source: str) -> None:
    assert _ModuleScan(source).unmarked_timed_tests(), source


@pytest.mark.parametrize("source", list(_NOT_FLAGGED.values()), ids=list(_NOT_FLAGGED))
def test_the_scan_passes_an_untimed_or_marked_test(source: str) -> None:
    assert _ModuleScan(source).unmarked_timed_tests() == [], source


NIGHTLY = ROOT / ".github" / "workflows" / "nightly-hypothesis.yml"


def _hypothesis_commands() -> list[list[str]]:
    """The pull request's and the nightly's `pytest -m hypothesis...` command lines."""
    commands = [argv for argv in _test_job_pytest_commands() if "--hypothesis-profile=pr" in argv]
    workflow = yaml.safe_load(NIGHTLY.read_text(encoding="utf-8"))
    for step in workflow["jobs"]["hypothesis"]["steps"]:
        for line in str(step.get("run", "")).splitlines():
            if line.strip().startswith("pytest "):
                commands.append(shlex.split(line.split("|")[0], comments=True))
    return commands


def test_the_hypothesis_runs_deselect_it() -> None:
    """`-m hypothesis` replaces the `-m` in `addopts` and runs under `-n auto`, so a timed
    test in a Hypothesis module would be back on a full box. The serial step runs it."""
    commands = _hypothesis_commands()
    assert len(commands) == 2, commands
    for argv in commands:
        expression = _option(argv, "-m") or ""
        assert expression.startswith("hypothesis"), argv
        assert "not serial" in expression, argv
