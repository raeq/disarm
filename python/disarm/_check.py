"""One text from stdin, reported by line and column, for `disarm check` (#1253).

`disarm scan` (#704) chose, opened and decoded files itself, and most of what the 2026-11-29
reviews found lived in that layer:
- a binary over 2 MiB failed every run;
- padding took a source file out of `--fail`;
- UTF-16 files were never read;
- a relative root hid tracked files;
- `git check-ignore`, run inside the scanned tree, let that tree's own git configuration run a
  command.

This module reads one stream and does nothing else: no walk, no git, no guess at what is text.
The caller chooses the files, and `git ls-files` is the better judge of which ones a project
holds. Text that is not UTF-8 is an error the caller sees, never a silent skip.

`fingerprint_for` and the baseline format are unchanged from `disarm scan`, so a baseline taken
there applies here when `--name` is the path `git ls-files` prints.
"""

from __future__ import annotations

import hashlib
import json
import unicodedata
import urllib.parse
from collections.abc import Iterable
from dataclasses import dataclass
from pathlib import Path
from typing import TextIO

from disarm import anomaly_severity, inspect_anomalies

#: Exit codes. `2` belongs to argparse: a usage error, which a terminal on stdin is too.
EXIT_OK = 0
EXIT_FINDINGS = 1
EXIT_USAGE = 2
EXIT_READ_ERROR = 3

#: The on-disk shape of a baseline. `version` lets a later rule refuse an old file rather than
#: silently matching nothing.
BASELINE_VERSION = 1

#: A UTF-8 byte order mark. One at the start of a stream is its encoding mark, not its text.
_BOM = bytes((0xEF, 0xBB, 0xBF))
_BACKSLASH = chr(92)
#: Categories a name is escaped for: what a terminal would act on or reorder. Line and paragraph
#: separators (Zl, Zp) are; a space separator (Zs) is not, since it draws as a space.
_UNPRINTABLE = frozenset({"Cc", "Cf", "Zl", "Zp", "Co", "Cs"})


def _escape(text: str) -> str:
    """`text` with every control, format, line or paragraph separator, private-use and
    surrogate character written as `\\u{XXXX}`, the way a finding's `reason` writes its token
    (P3.1). A space separator is kept: it draws as a space."""
    return "".join(
        f"{_BACKSLASH}u{{{ord(c):x}}}" if unicodedata.category(c) in _UNPRINTABLE else c
        for c in text
    )


@dataclass(frozen=True)
class Finding:
    """One anomaly, located for a reader rather than for the library.

    `line` and `column` are 1-based, and `column` counts characters, which is what an editor's
    gutter shows. The library's `start` is a byte offset.
    """

    path: str
    line: int
    column: int
    kind: str
    reason: str
    token: str
    #: The library's evidence string, such as `U+202E`. The "what" half of the fingerprint.
    detail: str
    #: Stable across edits that move the finding: see `fingerprint_for`.
    fingerprint: str

    def as_dict(self) -> dict[str, object]:
        return {
            "path": self.path,
            "line": self.line,
            "column": self.column,
            "kind": self.kind,
            "reason": self.reason,
            "token": self.token,
            "detail": self.detail,
            "fingerprint": self.fingerprint,
        }

    def render(self) -> str:
        return f"{_escape(self.path)}:{self.line}:{self.column}: {self.kind}: {self.reason}"


def fingerprint_for(path: str, kind: str, detail: str, occurrence: int) -> str:
    """The identity of a finding that survives an edit (#705).

    The name, what was found, and which occurrence of it this is, never the line. A line
    number breaks on the first commit that inserts a paragraph above a finding, and an
    occurrence index does not. The limit: two occurrences of one `(kind, detail)` are told
    apart only by their order, so inserting a second above a recorded first accepts the new
    one and reports the old. The count stays right; which one is named can swap.
    """
    ident = f"{path}\0{kind}\0{detail}\0{occurrence}".encode("utf-8", "surrogatepass")
    return hashlib.sha256(ident).hexdigest()[:24]


def load_baseline(path: Path) -> set[str]:
    """The fingerprints a baseline file accepts.

    Refuses, by name, a version it does not know and a shape it does not expect, as a
    `ValueError`. The CLI reports that as a read error, exit 3: a baseline that cannot be used
    must not read as "something was found" (P2.18), and must not be a traceback.
    """
    try:
        doc = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise ValueError(f"{path}: not a baseline file: {exc}") from exc
    if not isinstance(doc, dict):
        raise ValueError(f"{path}: not a baseline file: expected an object")
    if doc.get("version") != BASELINE_VERSION:
        msg = f"{path}: baseline version {doc.get('version')!r}, expected {BASELINE_VERSION}"
        raise ValueError(msg)
    fps = doc.get("fingerprints", [])
    if not isinstance(fps, list) or not all(isinstance(f, str) for f in fps):
        raise ValueError(f"{path}: baseline fingerprints must be a list of strings")
    return set(fps)


def _positions(text: str, byte_offsets: Iterable[int]) -> dict[int, tuple[int, int]]:
    """The 1-based (line, character column) of every byte offset, in one pass over `text`.

    The offsets are walked sorted, because the decodes lead a report (#701) and so do not
    arrive in byte order. Asked one offset at a time, each answer decoded the whole prefix,
    and many findings in one text were quadratic (#1251).
    """
    data = text.encode("utf-8")
    out: dict[int, tuple[int, int]] = {}
    line, column, at = 1, 1, 0
    for offset in sorted(set(byte_offsets)):
        step = data[at:offset]
        breaks = step.count(b"\n")
        if breaks:
            line += breaks
            column = len(step[step.rindex(b"\n") + 1 :].decode("utf-8", errors="ignore")) + 1
        else:
            column += len(step.decode("utf-8", errors="ignore"))
        out[offset] = (line, column)
        at = offset
    return out


class NotUtf8Error(ValueError):
    """The stream is not UTF-8, at `offset` bytes from its start."""

    def __init__(self, offset: int) -> None:
        super().__init__(f"not UTF-8 at byte {offset}")
        self.offset = offset


def decode(raw: bytes) -> str:
    """`raw` as strict UTF-8, without one leading byte order mark.

    Nothing is replaced and nothing is skipped: a byte that is not UTF-8 is the caller's to
    convert (`iconv`), and a NUL is a character like any other, which reports as `control`.
    """
    skipped = len(_BOM) if raw.startswith(_BOM) else 0
    try:
        return raw[skipped:].decode("utf-8")
    except UnicodeDecodeError as exc:
        raise NotUtf8Error(skipped + exc.start) from exc


def findings_of(text: str, name: str) -> list[Finding]:
    """Every anomaly `inspect_anomalies` finds in `text`, located and fingerprinted."""
    report = inspect_anomalies(text)
    positions = _positions(text, (f.start for f in report.findings))
    # Occurrence per (kind, detail), in report order, so "which occurrence" is stable.
    seen: dict[tuple[str, str], int] = {}
    out = []
    for f in report.findings:
        line, column = positions[f.start]
        occurrence = seen.get((f.kind, f.detail), 0)
        seen[(f.kind, f.detail)] = occurrence + 1
        out.append(
            Finding(
                path=name,
                line=line,
                column=column,
                kind=f.kind,
                reason=f.reason,
                token=f.token,
                detail=f.detail,
                fingerprint=fingerprint_for(name, f.kind, f.detail, occurrence),
            )
        )
    return out


def to_sarif(findings: list[Finding], *, name: str, version: str) -> dict[str, object]:
    """A SARIF 2.1.0 document for one stream: one rule per kind seen, one result per finding.

    The `uri` is percent-encoded (P4.13), and `columnKind` says that columns count code points,
    since SARIF's default is UTF-16 code units. `partialFingerprints` carries the disarm
    fingerprint, so a consumer that baselines on its own keys on the same identity.
    """
    uri = urllib.parse.quote(name, safe="/")
    kinds = sorted({f.kind for f in findings})
    return {
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [
            {
                "tool": {
                    "driver": {
                        "name": "disarm",
                        "version": version,
                        "informationUri": "https://github.com/raeq/disarm",
                        "rules": [
                            {
                                "id": k,
                                "shortDescription": {"text": f"disarm anomaly kind `{k}`"},
                                "defaultConfiguration": {"level": anomaly_severity(k)},
                            }
                            for k in kinds
                        ],
                    }
                },
                "columnKind": "unicodeCodePoints",
                "results": [
                    {
                        "ruleId": f.kind,
                        "level": anomaly_severity(f.kind),
                        "message": {"text": f.reason},
                        "locations": [
                            {
                                "physicalLocation": {
                                    "artifactLocation": {"uri": uri},
                                    "region": {"startLine": f.line, "startColumn": f.column},
                                }
                            }
                        ],
                        "partialFingerprints": {"disarm/v1": f.fingerprint},
                    }
                    for f in findings
                ],
            }
        ],
    }


def run(
    raw: bytes,
    *,
    name: str,
    as_json: bool = False,
    as_sarif: bool = False,
    fail: bool = False,
    baseline: Path | None = None,
    out: TextIO,
    err: TextIO,
) -> int:
    """Check one stream and print it. Returns the exit code.

    0 clean, or found without `fail`; 1 found with `fail`; 3 the stream is not UTF-8 or the
    baseline cannot be used. Something found and something unreadable never share a code.
    """
    try:
        accepted = load_baseline(baseline) if baseline is not None else set()
    except OSError as exc:
        print(f"error: {baseline}: {exc.strerror or exc}", file=err)
        return EXIT_READ_ERROR
    except ValueError as exc:
        print(f"error: {exc}", file=err)
        return EXIT_READ_ERROR
    try:
        text = decode(raw)
    except NotUtf8Error as exc:
        print(
            f"error: {_escape(name)}: {exc}; convert it to UTF-8 first, for example with iconv",
            file=err,
        )
        return EXIT_READ_ERROR

    found = findings_of(text, name)
    kept = [f for f in found if f.fingerprint not in accepted]
    baselined = len(found) - len(kept)

    from disarm import __version__

    if as_sarif:
        print(json.dumps(to_sarif(kept, name=name, version=__version__), indent=2), file=out)
    elif as_json:
        doc = {"name": name, "findings": [f.as_dict() for f in kept], "baselined": baselined}
        print(json.dumps(doc, indent=2, ensure_ascii=True), file=out)
    else:
        for f in kept:
            print(f.render(), file=out)
        summary = f"{len(kept)} finding(s)"
        if baselined:
            summary += f", {baselined} baselined"
        print(summary, file=out)
    return EXIT_FINDINGS if kept and fail else EXIT_OK
