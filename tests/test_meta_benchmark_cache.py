"""A cache entry with no bytes in it, and a baseline rewrite that would lose rows (#1338).

A sweep of an old `/tmp` deletes the files and keeps their directories. Each such
tree used to read as a cached corpus: nothing was fetched, four suites skipped on
the digest of nothing, two reported a parser fault, and `--update-baseline` then
rewrote the baseline without the rows of all six. Nothing here reaches the
network: `urlopen` is stubbed wherever a download is reached.
"""

from __future__ import annotations

import io
import json
import tarfile
from contextlib import nullcontext
from pathlib import Path
from urllib.error import URLError

import pytest

from benchmarks.meta import __main__ as cli
from benchmarks.meta import base, fetch
from benchmarks.meta import baseline as baseline_module
from benchmarks.meta.base import SuiteBase, add
from benchmarks.meta.protocol import (
    Availability,
    Family,
    Measurement,
    Method,
    Outcome,
    Provenance,
    Status,
)

SRC = fetch.Source(
    url="https://example.invalid/trojan-source.tar.gz",
    filename="trojan-source",
    licence="MIT",
    kind="tar.gz",
    member="trojan-source-main",
)
FILE_SRC = fetch.Source(url="https://example.invalid/x.json", filename="x.json", licence="MIT")
PROVENANCE = Provenance(
    origin="test",
    citation="test-corpus",
    url="https://example.invalid",
    version="1",
    licence="n/a",
    issues=(1,),
)


def _tar_gz(files: dict[str, bytes]) -> bytes:
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as tar:
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
    return buf.getvalue()


def _serving(monkeypatch, body: bytes) -> None:
    monkeypatch.setattr(fetch, "urlopen", lambda *_a, **_k: nullcontext(io.BytesIO(body)))


def _unreachable(monkeypatch) -> None:
    def refuse(*_a, **_k):
        raise URLError("unreachable")

    monkeypatch.setattr(fetch, "urlopen", refuse)


ARCHIVE = _tar_gz({"trojan-source-main/c/bidi.c": b"int main(void) { return 0; }\n"})


@pytest.fixture(params=["empty directories", "0-byte files"])
def hollow(request, tmp_path) -> Path:
    """`cache / src.filename / src.member` as a cleaner of `/tmp` leaves it."""
    for sub in ("c", "go"):
        (tmp_path / SRC.filename / SRC.member / sub).mkdir(parents=True)
    if request.param == "0-byte files":
        (tmp_path / SRC.filename / SRC.member / "c" / "bidi.c").touch()
    return tmp_path


# --- ensure / provision -----------------------------------------------------


def test_a_hollow_tree_is_not_a_cached_copy_offline(hollow, monkeypatch):
    _unreachable(monkeypatch)
    assert fetch.ensure(SRC, hollow, offline=True) is None


def test_provision_reports_a_hollow_tree_as_not_cached_offline(hollow, monkeypatch):
    _unreachable(monkeypatch)
    got = fetch.provision([SRC], hollow, offline=True)
    assert got.skipped_offline == [SRC]
    assert got.reused == []
    assert [source for source, _why in got.stale] == [SRC]


def test_the_stale_reason_counts_the_files(tmp_path):
    (tmp_path / SRC.filename / SRC.member / "c").mkdir(parents=True)
    got = fetch.provision([SRC], tmp_path, offline=True)
    assert got.stale == [(SRC, "0 files under the cached tree")]


def test_a_hollow_tree_is_fetched_again(hollow, monkeypatch):
    _serving(monkeypatch, ARCHIVE)
    got = fetch.ensure(SRC, hollow)
    assert got is not None
    assert got.from_cache is False
    assert got.bytes > 0
    assert (got.path / "c" / "bidi.c").read_bytes().startswith(b"int main")


def test_a_hollow_tree_with_an_unreachable_host_is_a_failed_fetch(hollow, monkeypatch):
    _unreachable(monkeypatch)
    with pytest.raises(URLError):
        fetch.ensure(SRC, hollow)
    got = fetch.provision([SRC], hollow)
    assert [source for source, _why in got.failed] == [SRC]
    assert got.reused == []


def test_a_zero_byte_file_is_fetched_again(tmp_path, monkeypatch):
    (tmp_path / FILE_SRC.filename).touch()
    _serving(monkeypatch, b'{"rows": []}')
    got = fetch.ensure(FILE_SRC, tmp_path)
    assert got is not None
    assert got.from_cache is False
    assert (tmp_path / FILE_SRC.filename).read_bytes() == b'{"rows": []}'


def test_a_zero_byte_file_is_not_cached_offline(tmp_path, monkeypatch):
    (tmp_path / FILE_SRC.filename).touch()
    _unreachable(monkeypatch)
    assert fetch.ensure(FILE_SRC, tmp_path, offline=True) is None
    got = fetch.provision([FILE_SRC], tmp_path, offline=True)
    assert got.skipped_offline == [FILE_SRC]
    assert got.stale == [(FILE_SRC, "a 0-byte file")]


def test_a_tree_that_holds_bytes_is_still_left_intact(tmp_path, monkeypatch):
    """The operator's copy is kept, and no download is tried."""
    placed = tmp_path / SRC.filename / SRC.member / "c" / "bidi.c"
    placed.parent.mkdir(parents=True)
    placed.write_bytes(b"operator's revision")
    _unreachable(monkeypatch)
    got = fetch.ensure(SRC, tmp_path)
    assert got is not None and got.from_cache and got.bytes == len(b"operator's revision")
    assert fetch.provision([SRC], tmp_path).stale == []


def test_an_interrupted_expansion_leaves_nothing_under_the_final_name(tmp_path, monkeypatch):
    """Expansion used to write into the final directory, and the next run reused the part."""
    _serving(monkeypatch, ARCHIVE)

    def interrupted(_tar, dest):
        part = Path(dest) / SRC.member / "c" / "bidi.c"
        part.parent.mkdir(parents=True)
        part.write_bytes(b"x")
        raise tarfile.TarError("truncated")

    monkeypatch.setattr(fetch, "_safe_extract", interrupted)
    with pytest.raises(tarfile.TarError):
        fetch.ensure(SRC, tmp_path)
    assert fetch.ensure(SRC, tmp_path, offline=True) is None
    assert not (tmp_path / SRC.filename).exists()
    assert list(tmp_path.iterdir()) == []


# --- what a run prints ------------------------------------------------------


class _Provisioned(SuiteBase):
    name = "provisioned"
    family = Family.ACADEMIC
    availability = Availability.NETWORK
    provenance = PROVENANCE
    summary = "test double"
    SOURCES = (SRC,)

    def measure(self, outcome, limit):  # pragma: no cover - the artifact is never usable here
        raise AssertionError("measure() must not run on an empty artifact")


@pytest.fixture
def cache(tmp_path, monkeypatch) -> Path:
    root = tmp_path / "cache"
    for sub in ("c", "go"):
        (root / SRC.filename / SRC.member / sub).mkdir(parents=True)
    monkeypatch.setattr(fetch, "CACHE", root)
    monkeypatch.setattr(base, "FETCH_CACHE", root)
    monkeypatch.setattr(cli, "select", lambda **_k: [_Provisioned()])
    return root


def test_the_run_says_why_a_present_path_was_not_reused(cache, monkeypatch, capsys):
    _unreachable(monkeypatch)
    assert cli.main(["--run", "--no-baseline"]) == 0
    err = capsys.readouterr().err
    assert "  stale    trojan-source: 0 files under the cached tree, re-fetching" in err
    assert "  FAILED   trojan-source: URLError" in err
    assert "left intact" not in err


def test_an_offline_run_tells_an_empty_cached_copy_from_a_missing_one(cache, monkeypatch, capsys):
    """Both are skipped offline, and "not cached" is wrong for the one that is there."""

    class _Two(_Provisioned):
        SOURCES = (SRC, FILE_SRC)

    monkeypatch.setattr(cli, "select", lambda **_k: [_Two()])
    _unreachable(monkeypatch)
    assert cli.main(["--run", "--no-baseline", "--offline"]) == 0
    err = capsys.readouterr().err
    assert "  offline  x.json: not cached" in err
    assert "trojan-source: not cached" not in err
    [said] = [line for line in err.splitlines() if line.startswith("  offline  trojan-source: ")]
    assert "empty" in said
    assert "--refresh" in said


class _Located(SuiteBase):
    """A suite pointed at `root`, which parses nothing from it."""

    name = "located"
    family = Family.ACADEMIC
    availability = Availability.MANUAL
    provenance = PROVENANCE
    summary = "test double"

    def __init__(self, root: Path) -> None:
        self.root = root

    def locate(self):
        return self.root

    def measure(self, outcome, limit):
        outcome.population = 0


class _LocatedNoCheck(_Located):
    """One whose own `available` never looks at the artifact, as some suites' do."""

    def available(self):
        return True, ""


def _said(outcome: Outcome) -> str:
    return outcome.skip_reason or outcome.error or ""


@pytest.mark.parametrize("suite", [_Located, _LocatedNoCheck])
def test_an_empty_artifact_is_named_empty_and_points_at_refresh(tmp_path, suite):
    (tmp_path / "tree" / "c").mkdir(parents=True)
    outcome = suite(tmp_path / "tree").run()
    assert outcome.status is not Status.OK
    said = _said(outcome)
    assert "empty" in said
    assert "--refresh" in said
    assert "parser fault" not in said


def test_an_artifact_that_holds_files_and_parses_nothing_is_still_a_parser_fault(tmp_path):
    (tmp_path / "tree").mkdir()
    (tmp_path / "tree" / "rows.txt").write_text("a row\n", encoding="utf-8")
    outcome = _LocatedNoCheck(tmp_path / "tree").run()
    assert outcome.status is Status.ERROR
    assert "parser fault" in outcome.error


def test_a_suite_that_needs_every_source_counts_a_0_byte_one_as_absent(tmp_path, monkeypatch):
    first = fetch.Source(url="https://example.invalid/a", filename="a.txt", licence="MIT")
    second = fetch.Source(url="https://example.invalid/b", filename="b.txt", licence="MIT")
    (tmp_path / "a.txt").write_text("rows\n", encoding="utf-8")
    (tmp_path / "b.txt").touch()
    monkeypatch.setattr(base, "FETCH_CACHE", tmp_path)

    class _Both(_Provisioned):
        SOURCES = (first, second)
        NEEDS_EVERY_SOURCE = True

    ready, reason = _Both().available()
    assert not ready
    assert "b.txt" in reason


# --- --update-baseline ------------------------------------------------------


class _Fake(SuiteBase):
    family = Family.ACADEMIC
    availability = Availability.VENDORED
    provenance = PROVENANCE
    summary = "test double"

    def __init__(self, name: str, mode: str = "ok", value: float = 1) -> None:
        self.name = name
        self.mode = mode
        self.value = value
        if mode == "skip":
            self.availability = Availability.MANUAL

    def locate(self):
        return None

    def measure(self, outcome, limit):
        if self.mode == "error":
            raise RuntimeError("boom")
        outcome.population = 2
        add(outcome, "k", self.value, of=2, higher_is_better=True)
        add(outcome, "j", 0, of=2, higher_is_better=False)


@pytest.fixture
def baseline_dir(tmp_path, monkeypatch) -> Path:
    monkeypatch.setattr(baseline_module, "BASELINE_DIR", tmp_path)
    return tmp_path


def _main(monkeypatch, suites, *flags: str) -> int:
    monkeypatch.setattr(cli, "select", lambda **_k: suites)
    return cli.main(["--run", "--quiet", "--baseline", "b", "--update-baseline", *flags])


def _seeded(baseline_dir, monkeypatch) -> bytes:
    assert _main(monkeypatch, [_Fake("kept"), _Fake("lost")]) == 0
    return (baseline_dir / "b.json").read_bytes()


def _rows(baseline_dir) -> list[str]:
    suites = json.loads((baseline_dir / "b.json").read_text(encoding="utf-8"))["suites"]
    return sorted(key.rpartition("::")[2] for key in suites)


def test_an_errored_run_does_not_rewrite_the_baseline(baseline_dir, monkeypatch, capsys):
    before = _seeded(baseline_dir, monkeypatch)
    suites = [_Fake("kept", value=2), _Fake("lost", mode="error")]
    assert _main(monkeypatch, suites) != 0
    assert (baseline_dir / "b.json").read_bytes() == before
    assert "baseline not updated" in capsys.readouterr().err


def test_an_errored_run_does_not_write_even_with_the_drop_flag(baseline_dir, monkeypatch):
    before = _seeded(baseline_dir, monkeypatch)
    suites = [_Fake("kept", value=2), _Fake("lost", mode="error")]
    assert _main(monkeypatch, suites, "--drop-rows") != 0
    assert (baseline_dir / "b.json").read_bytes() == before


def test_a_skipped_suite_keeps_its_rows_and_the_run_lists_them(baseline_dir, monkeypatch, capsys):
    before = _seeded(baseline_dir, monkeypatch)
    capsys.readouterr()
    suites = [_Fake("kept", value=2), _Fake("lost", mode="skip")]
    assert _main(monkeypatch, suites) != 0
    assert (baseline_dir / "b.json").read_bytes() == before
    err = capsys.readouterr().err
    assert "baseline not updated" in err
    assert "::lost (2 measurements)" in err
    assert "::kept" not in err
    assert "--drop-rows" in err


def test_the_drop_flag_drops_them(baseline_dir, monkeypatch):
    _seeded(baseline_dir, monkeypatch)
    suites = [_Fake("kept", value=2), _Fake("lost", mode="skip")]
    assert _main(monkeypatch, suites, "--drop-rows") == 0
    assert _rows(baseline_dir) == ["kept"]


def test_a_suite_left_out_of_the_selection_keeps_its_rows(baseline_dir, monkeypatch):
    before = _seeded(baseline_dir, monkeypatch)
    assert _main(monkeypatch, [_Fake("kept", value=2)]) != 0
    assert (baseline_dir / "b.json").read_bytes() == before


def test_a_run_where_every_suite_with_rows_is_ok_rewrites_the_baseline(baseline_dir, monkeypatch):
    before = _seeded(baseline_dir, monkeypatch)
    suites = [_Fake("kept", value=2), _Fake("lost", value=2), _Fake("new")]
    assert _main(monkeypatch, suites) == 0
    after = (baseline_dir / "b.json").read_bytes()
    assert after != before
    assert _rows(baseline_dir) == ["kept", "lost", "new"]


def test_the_drop_flag_needs_update_baseline(monkeypatch, capsys):
    monkeypatch.setattr(cli, "select", lambda **_k: [_Fake("kept")])
    with pytest.raises(SystemExit) as exc:
        cli.main(["--run", "--quiet", "--no-baseline", "--drop-rows"])
    assert exc.value.code == 2
    assert "--drop-rows needs --update-baseline" in capsys.readouterr().err


def _ok(suite: str, version: str, subject: str = "disarm", status: Status = Status.OK) -> Outcome:
    return Outcome(
        suite=suite,
        family=Family.ACADEMIC,
        provenance=PROVENANCE,
        method=Method(subject=subject, subject_version=version),
        status=status,
        population=2,
        measurements=[Measurement(key="k", value=1, of=2, higher_is_better=True)],
    )


def test_another_build_of_the_same_subject_replaces_a_row_without_dropping_it(baseline_dir):
    """A release refresh runs a new build, so its keys never equal the recorded ones."""
    baseline_module.save([_ok("s", "0.20.0+gaaaaaaa")], "0.20.0")
    assert baseline_module.dropped_rows([_ok("s", "0.21.0+gbbbbbbb")]) == {}


@pytest.mark.parametrize(
    "run",
    [
        _ok("s", "0.21.0", status=Status.SKIPPED),
        _ok("s", "0.21.0", status=Status.ERROR),
        _ok("t", "0.21.0"),
        _ok("s", "0.21.0", subject="ftfy"),
        _ok("s", "0.21.0+composed.22222222"),
    ],
    ids=["skipped", "errored", "another suite", "another tool", "another composition"],
)
def test_a_row_this_run_did_not_reproduce_is_one_it_would_drop(baseline_dir, run):
    baseline_module.save([_ok("s", "0.20.0")], "0.20.0")
    assert baseline_module.dropped_rows([run]) == {"disarm@0.20.0::s": 1}


def test_an_absent_baseline_drops_nothing(baseline_dir):
    assert baseline_module.dropped_rows([_ok("s", "0.21.0", status=Status.SKIPPED)]) == {}
