"""`disarm check`: one text on stdin, its anomalies by line and column (#1253).

`disarm scan` chose, opened and decoded files itself, and most of what the 2026-11-29
reviews found was in that layer: a binary over 2 MiB failed every run, padding took a source
file out of `--fail`, a relative root hid tracked files, and the scanned tree's own git
configuration ran a command. `check` reads one stream. Choosing files is the caller's job,
and `git ls-files` does it better.

Most tests run the CLI in this process with a stand-in stdin, so the file stays fast. Two run
it as a real process: the pipe, and the documented recipe.

The inputs are built with `chr` and `.encode()`, so this file holds no invisible character of
its own, which `tests/test_tree_invisible_characters.py` forbids.
"""

from __future__ import annotations

import hashlib
import io
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

import disarm
import disarm.__main__ as cli

RLO = chr(0x202E)
ESC = chr(0x1B)
#: One line holding U+202E, which `inspect_anomalies` reports as `bidi` on the token that
#: starts at column 5, the opening quote.
B = ('x = "user' + RLO + '"\n').encode()
EXIT_OK, EXIT_FINDINGS, EXIT_USAGE, EXIT_READ_ERROR = 0, 1, 2, 3


class _Stdin:
    """What `check` reads: `sys.stdin.buffer`, and `isatty()` to refuse a terminal."""

    def __init__(self, data: bytes, *, tty: bool) -> None:
        self.buffer = io.BytesIO(data)
        self._tty = tty

    def isatty(self) -> bool:
        return self._tty


def _run(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    data: bytes,
    *args: str,
    tty: bool = False,
) -> tuple[int, str, str]:
    monkeypatch.setattr(sys, "stdin", _Stdin(data, tty=tty))
    monkeypatch.setattr(sys, "argv", ["disarm", *args])
    try:
        cli.main()
        code = 0
    except SystemExit as exc:
        code = exc.code if isinstance(exc.code, int) else 1
    out, err = capsys.readouterr()
    return code, out, err


@pytest.fixture
def check(monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]):  # type: ignore[no-untyped-def]
    def call(data: bytes, *args: str, tty: bool = False) -> tuple[int, str, str]:
        return _run(monkeypatch, capsys, data, "check", *args, tty=tty)

    return call


def _fingerprint(name: str, kind: str, detail: str, occurrence: int) -> str:
    """The #705 identity, written out: a baseline taken by `disarm scan` must still apply."""
    ident = f"{name}\0{kind}\0{detail}\0{occurrence}".encode("utf-8", "surrogatepass")
    return hashlib.sha256(ident).hexdigest()[:24]


class TestOneText:
    def test_a_finding_is_named_by_line_and_column(self, check) -> None:  # type: ignore[no-untyped-def]
        code, out, _ = check(B, "--name", "a.py")
        assert code == EXIT_OK
        lines = out.splitlines()
        assert lines[0].startswith("a.py:1:5: bidi: ")
        assert lines[-1] == "1 finding(s)"

    def test_fail_exits_1_on_a_finding(self, check) -> None:  # type: ignore[no-untyped-def]
        assert check(B, "--fail")[0] == EXIT_FINDINGS

    def test_the_default_name_is_stdin(self, check) -> None:  # type: ignore[no-untyped-def]
        assert check(B)[1].startswith("<stdin>:1:5: bidi: ")

    def test_empty_input_is_clean(self, check) -> None:  # type: ignore[no-untyped-def]
        code, out, _ = check(b"", "--fail")
        assert (code, out.strip()) == (EXIT_OK, "0 finding(s)")

    def test_a_nul_is_read_and_reported(self, check) -> None:  # type: ignore[no-untyped-def]
        """A NUL is not a reason to skip anything: it is a `control` finding."""
        code, out, _ = check(b"a\0b\n", "--fail")
        assert code == EXIT_FINDINGS
        assert ": control: " in out

    def test_columns_count_characters_not_bytes(self, check) -> None:  # type: ignore[no-untyped-def]
        """`Finding.start` is a byte offset; an editor's gutter is not (#940)."""
        code, out, _ = check(("caf" + chr(0xE9) + " ").encode() + B, "--name", "a.py")
        assert code == EXIT_OK
        assert out.startswith("a.py:1:10: bidi: ")

    def test_lines_are_counted_from_one(self, check) -> None:  # type: ignore[no-untyped-def]
        assert check(b"clean\n\n" + B)[1].startswith("<stdin>:3:5: ")

    def test_positions_hold_when_the_findings_are_not_in_byte_order(self, check) -> None:  # type: ignore[no-untyped-def]
        """The decodes lead a report (#701), so the offsets do not arrive in byte order, and
        every line and column must still be right (review on #1251)."""
        tags = "".join(chr(0xE0000 + ord(c)) for c in "hi")
        text = "ok\nZZZZZZ\rpaypal\nx" + tags + "y " + RLO + "z\n"
        report = disarm.inspect_anomalies(text).findings
        starts = [g.start for g in report]
        assert starts != sorted(starts), "the case needs a decode out of byte order"
        data = text.encode()
        expected = []
        for g in report:
            prefix = data[: g.start].decode()
            expected.append((prefix.count("\n") + 1, len(prefix) - prefix.rfind("\n")))
        found = json.loads(check(text.encode(), "--json")[1])["findings"]
        assert [(f["line"], f["column"]) for f in found] == expected


class TestDecoding:
    def test_input_that_is_not_utf8_exits_3_and_prints_no_findings(self, check) -> None:  # type: ignore[no-untyped-def]
        code, out, err = check(b"caf\xe9\n" + B, "--fail")
        assert code == EXIT_READ_ERROR
        assert "not UTF-8 at byte 3" in err
        assert "finding" not in out

    def test_a_leading_bom_is_not_a_finding(self, check) -> None:  # type: ignore[no-untyped-def]
        """One leading UTF-8 BOM is the file's encoding mark, not text (P2.5)."""
        code, out, _ = check(b"\xef\xbb\xbfhello\n", "--fail")
        assert (code, out.strip()) == (EXIT_OK, "0 finding(s)")

    def test_a_bom_inside_the_text_still_reports(self, check) -> None:  # type: ignore[no-untyped-def]
        code, out, _ = check(b"\xef\xbb\xbfab\xef\xbb\xbfcd\n", "--fail")
        assert code == EXIT_FINDINGS
        assert ": invisible: " in out

    def test_columns_after_a_stripped_bom_start_at_the_text(self, check) -> None:  # type: ignore[no-untyped-def]
        assert check(b"\xef\xbb\xbf" + B)[1].startswith("<stdin>:1:5: ")


class TestOutput:
    def test_the_name_is_escaped_in_text_output(self, check) -> None:  # type: ignore[no-untyped-def]
        """A hostile name cannot recolour or erase the report line (P3.1)."""
        code, out, _ = check(B, "--name", "a" + ESC + "[2Kb" + RLO)
        assert code == EXIT_OK
        assert ESC not in out and RLO not in out
        assert out.startswith("a\\u{1b}[2Kb\\u{202e}:1:5: ")

    def test_only_line_and_paragraph_separators_are_escaped(self, check) -> None:  # type: ignore[no-untyped-def]
        """`Zl` and `Zp` break a report line, and are escaped; a `Zs` draws as a space, and is
        kept (review on #1261)."""
        out = check(B, "--name", "a" + chr(0x2028) + "b" + chr(0x2003) + "c")[1]
        assert out.startswith("a\\u{2028}b" + chr(0x2003) + "c:1:5: ")

    def test_json_is_ascii_and_carries_the_fingerprint(self, check) -> None:  # type: ignore[no-untyped-def]
        code, out, _ = check(B, "--json", "--name", "a.py")
        assert code == EXIT_OK
        assert out.isascii()
        doc = json.loads(out)
        assert doc["name"] == "a.py"
        [f] = doc["findings"]
        assert set(f) == {
            "path",
            "line",
            "column",
            "kind",
            "reason",
            "token",
            "detail",
            "fingerprint",
        }
        assert (f["path"], f["line"], f["column"], f["kind"]) == ("a.py", 1, 5, "bidi")
        assert f["fingerprint"] == _fingerprint("a.py", "bidi", f["detail"], 0)

    def test_sarif_uri_is_percent_encoded_and_columns_are_code_points(self, check) -> None:  # type: ignore[no-untyped-def]
        code, out, _ = check(B, "--sarif", "--name", "dir/a b#1.py")
        assert code == EXIT_OK
        [run] = json.loads(out)["runs"]
        assert run["columnKind"] == "unicodeCodePoints"
        [result] = run["results"]
        location = result["locations"][0]["physicalLocation"]
        assert location["artifactLocation"]["uri"] == "dir/a%20b%231.py"
        assert location["region"] == {"startLine": 1, "startColumn": 5}
        assert result["level"] == disarm.anomaly_severity("bidi")
        [f] = json.loads(check(B, "--json", "--name", "dir/a b#1.py")[1])["findings"]
        assert result["partialFingerprints"]["disarm/v1"] == f["fingerprint"]
        rules = {r["id"] for r in run["tool"]["driver"]["rules"]}
        assert rules == {"bidi"}

    def test_json_and_sarif_are_exclusive(self, check) -> None:  # type: ignore[no-untyped-def]
        assert check(B, "--json", "--sarif")[0] == EXIT_USAGE


class TestFingerprints:
    """Name, what was found, and which occurrence, never the line (#705)."""

    def test_an_inserted_paragraph_above_does_not_change_it(self, check) -> None:  # type: ignore[no-untyped-def]
        [before] = json.loads(check(b"intro\n" + B, "--json")[1])["findings"]
        [after] = json.loads(check(b"new\nand more\n\nintro\n" + B, "--json")[1])["findings"]
        assert after["line"] != before["line"]
        assert after["fingerprint"] == before["fingerprint"]

    def test_two_kinds_at_one_place_are_two_fingerprints(self, check) -> None:  # type: ignore[no-untyped-def]
        text = ("ad" + chr(0x200B) + "min ").encode() + B
        found = json.loads(check(text, "--json")[1])["findings"]
        assert len({f["fingerprint"] for f in found}) == 2


class TestBaseline:
    def _baseline(self, tmp_path: Path, check, data: bytes, name: str = "a.py") -> Path:  # type: ignore[no-untyped-def]
        found = json.loads(check(data, "--json", "--name", name)[1])["findings"]
        path = tmp_path / "base.json"
        path.write_text(
            json.dumps({"version": 1, "fingerprints": [f["fingerprint"] for f in found]})
        )
        return path

    def test_a_recorded_finding_is_counted_and_not_shown(self, tmp_path: Path, check) -> None:  # type: ignore[no-untyped-def]
        base = self._baseline(tmp_path, check, B)
        code, out, _ = check(B, "--fail", "--name", "a.py", "--baseline", str(base))
        assert code == EXIT_OK
        assert out.strip() == "0 finding(s), 1 baselined"

    def test_something_new_still_fails(self, tmp_path: Path, check) -> None:  # type: ignore[no-untyped-def]
        base = self._baseline(tmp_path, check, B)
        newer = B + ("ad" + chr(0x200B) + "min\n").encode()
        code, out, _ = check(newer, "--fail", "--name", "a.py", "--baseline", str(base))
        assert code == EXIT_FINDINGS
        assert ": invisible: " in out

    def test_a_baseline_for_another_name_does_not_apply(self, tmp_path: Path, check) -> None:  # type: ignore[no-untyped-def]
        base = self._baseline(tmp_path, check, B, name="a.py")
        assert check(B, "--fail", "--name", "b.py", "--baseline", str(base))[0] == EXIT_FINDINGS

    def test_an_unreadable_baseline_is_a_read_error(self, tmp_path: Path, check) -> None:  # type: ignore[no-untyped-def]
        code, _, err = check(B, "--baseline", str(tmp_path / "missing.json"))
        assert code == EXIT_READ_ERROR
        assert "missing.json" in err

    def test_an_unknown_version_is_a_read_error_not_a_finding(self, tmp_path: Path, check) -> None:  # type: ignore[no-untyped-def]
        """`disarm scan` exited 1 for this, the findings code (P2.18)."""
        base = tmp_path / "base.json"
        base.write_text(json.dumps({"version": 99, "fingerprints": []}))
        code, _, err = check(B, "--fail", "--baseline", str(base))
        assert code == EXIT_READ_ERROR
        assert "version 99" in err


class TestWhatCheckDoesNot:
    def test_a_terminal_on_stdin_is_a_usage_error(self, check) -> None:  # type: ignore[no-untyped-def]
        code, _, err = check(b"", tty=True)
        assert code == EXIT_USAGE
        assert "stdin" in err

    def test_scan_is_removed_and_points_at_check(
        self, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
    ) -> None:
        code, _, err = _run(monkeypatch, capsys, b"", "scan", ".")
        assert code == EXIT_USAGE
        assert "disarm check" in err

    def test_check_starts_no_subprocess(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch, check
    ) -> None:  # type: ignore[no-untyped-def]
        """The scanned tree's own git configuration ran a command under `disarm scan`
        (A1.2 of the security re-check). `check` reads stdin and nothing else."""

        def refuse(*args: object, **kwargs: object) -> None:
            raise AssertionError(f"check started a subprocess: {args!r}")

        monkeypatch.setattr(subprocess, "Popen", refuse)
        monkeypatch.setattr(subprocess, "run", refuse)
        monkeypatch.chdir(tmp_path)
        assert check(B, "--fail")[0] == EXIT_FINDINGS


@pytest.mark.skipif(
    not all(shutil.which(tool) for tool in ("git", "sh", "xargs")),
    reason="the recipe needs git, sh and xargs",
)
def test_the_documented_recipe_gates_a_repository(tmp_path: Path) -> None:
    """The docs/cli.md recipe, run as a real pipeline: one process per tracked file."""
    env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull, "HOME": str(tmp_path)}
    subprocess.run(["git", "init", "-q", str(tmp_path)], check=True, env=env)
    (tmp_path / "clean.py").write_text("print('hello')\n", encoding="utf-8")
    (tmp_path / "hidden.py").write_bytes(B)
    # A tracked symlink to an endless device: `< "$1"` would read it forever, so the recipe
    # skips symlinks, as `disarm scan` did. A tracked target is checked under its own path.
    (tmp_path / "endless.py").symlink_to("/dev/zero")
    subprocess.run(["git", "-C", str(tmp_path), "add", "."], check=True, env=env)
    recipe = (
        "git ls-files -z -- '*.py' | "
        'xargs -0 -n 1 sh -c \'test -L "$1" || exec "$0" -m disarm check --fail --name "$1" < "$1"\' '
        f'"{sys.executable}"'
    )
    result = subprocess.run(
        ["sh", "-c", recipe], cwd=tmp_path, capture_output=True, text=True, env=env, timeout=30
    )
    # A command that exits 1 to 125 makes xargs fail: 123 with GNU xargs, 1 with BSD xargs.
    assert result.returncode in (1, 123), (result.returncode, result.stderr)
    assert "hidden.py:1:5: bidi: " in result.stdout
    assert "clean.py" not in result.stdout.replace("0 finding(s)", "")


ROOT = Path(__file__).resolve().parent.parent
#: The heart of the documented recipe, as `test_the_documented_recipe_gates_a_repository` runs it.
RECIPE = """sh -c 'test -L "$1" || exec disarm check --fail --name "$1" < "$1"' _"""


def test_the_docs_and_the_scan_stub_show_the_tested_recipe() -> None:
    """A recipe in the docs that no test runs drifts. This one is the tested one."""
    docs = (ROOT / "docs" / "cli.md").read_text(encoding="utf-8")
    assert RECIPE in docs
    assert RECIPE in cli.SCAN_REMOVED


@pytest.mark.skipif(shutil.which("jq") is None, reason="the SARIF merge needs jq")
def test_the_documented_sarif_merge_makes_one_run(tmp_path: Path, check) -> None:  # type: ignore[no-untyped-def]
    """Code scanning wants one run per tool, so the docs merge one SARIF per file with jq.
    The program is taken from docs/cli.md, so the one tested is the one published."""
    docs = (ROOT / "docs" / "cli.md").read_text(encoding="utf-8")
    block = docs[docs.index("- name: Merge the SARIF files into one run") :]
    program = block[block.index("jq -s '") + len("jq -s '") :]
    program = " ".join(program[: program.index("'")].split())
    a = check(B, "--sarif", "--name", "a.py")[1]
    b = check(("ad" + chr(0x200B) + "min\n").encode(), "--sarif", "--name", "b.py")[1]
    (tmp_path / "a.sarif").write_text(a, encoding="utf-8")
    (tmp_path / "b.sarif").write_text(b, encoding="utf-8")
    merged = subprocess.run(
        ["jq", "-s", program, str(tmp_path / "a.sarif"), str(tmp_path / "b.sarif")],
        capture_output=True,
        text=True,
        check=True,
    )
    [run] = json.loads(merged.stdout)["runs"]
    uris = {
        r["locations"][0]["physicalLocation"]["artifactLocation"]["uri"] for r in run["results"]
    }
    assert uris == {"a.py", "b.py"}
    assert {r["id"] for r in run["tool"]["driver"]["rules"]} == {"bidi", "invisible"}
