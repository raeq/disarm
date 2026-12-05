#!/usr/bin/env python3
"""Reproduce every finding in README.md on the installed library.

    python3 scripts/repro.py

Each line prints the call, what the library returned, and whether the finding shows:
REPRODUCED, "fixed" (the library returns something the finding does not describe), or
"fixed by rejection". Only two kinds of refusal count as a fix, each where the finding asks
for it: `InvalidArgumentError` for the separators of Finding 2, and the lossy-decode error
of `strict=True` for the first call of Finding 14. Any other exception stops the script.
A line per finding follows: a finding still reproduces while any of its calls does.

Exit status is the number of findings that still reproduce (0 = all fixed). The library
at `595fbda` reproduced all six. Non-ASCII test data is written as escapes only.
"""

from __future__ import annotations

import sys
from collections.abc import Callable

import disarm

f = disarm.sanitize_filename
reproduced: dict[str, bool] = {}


def check(
    label: str,
    call: Callable[[], object],
    shows: Callable,
    note: str,
    refusal: Callable[[Exception], bool] | None = None,
) -> None:
    """Run `call`; `shows(result)` says whether the result is the finding's behaviour.
    `refusal(e)` says whether an exception is the refusal that fixes this call; without
    it, and for any other exception, the exception propagates."""
    try:
        got = call()
    except Exception as e:
        if refusal is None or not refusal(e):
            raise
        print(f"[{label}] fixed by rejection: {type(e).__name__} ({e})  -- {note}")
        reproduced.setdefault(label, False)
        return
    hit = bool(shows(got))
    print(f"[{label}] {'REPRODUCED' if hit else 'fixed'}: {ascii(got)}  -- {note}")
    reproduced[label] = reproduced.get(label, False) or hit


def bad_separator(e: Exception) -> bool:
    """The refusal Finding 2 asks for: the separator is an invalid argument."""
    return isinstance(e, disarm.InvalidArgumentError) and "separator" in str(e)


def lossy_decode(e: Exception) -> bool:
    """The refusal Finding 14 asks for: `strict=True` reporting a lossy decode. The class is
    `DisarmError` itself, not a subclass such as `InvalidArgumentError` (an unknown label)."""
    return type(e) is disarm.DisarmError and "(lossy)" in str(e)


RESERVED = (
    {"CON", "PRN", "AUX", "NUL"} | {f"COM{i}" for i in range(10)} | {f"LPT{i}" for i in range(10)}
)

# Finding 1
for t in ["_.con", "*.con", " .nul", "/.aux", "../.con", "\x00.com1", "?.LPT1"]:
    check(
        "F1",
        lambda t=t: (t, f(t), f(f(t))),
        lambda g: g[1].upper() in RESERVED,
        "a bare reserved device name; a second call prefixes it",
    )
check(
    "F1",
    lambda: ("*.NUL", "windows", f("*.NUL", platform="windows")),
    lambda g: g[2].upper() in RESERVED,
    "platform='windows' too",
)

# Finding 2
check(
    "F2",
    lambda: f("con _", separator=" ", max_length=4, preserve_extension=False),
    lambda o: o == "con",
    "separator=' ' + truncation yields a bare 'con'",
)
check(
    "F2",
    lambda: f("AUX .txt", separator=" ", preserve_extension=False),
    lambda o: o == "AUX .txt",
    "stem 'AUX ' passes the check; Windows strips the space",
)
check(
    "F2",
    lambda: f("../etc/passwd", separator="/"),
    lambda o: o == "/etc/passwd",
    "separator='/' yields an absolute path",
    refusal=bad_separator,
)
check(
    "F2",
    lambda: f("a b", separator="\x00"),
    lambda o: "\x00" in o,
    "separator='\\x00' puts NUL in the name",
    refusal=bad_separator,
)
try:
    disarm.strip_log_injection("x", replacement="\r")
    print("[F2-contrast] strip_log_injection accepted a bad replacement")
except Exception as e:  # noqa: BLE001
    print(f"[F2-contrast] strip_log_injection rejects a bad replacement: {type(e).__name__}")

# Finding 3
for t, kw in [
    ("_.x.*", {}),
    ("ab_cd", {"max_length": 3, "preserve_extension": False}),
    ("a.bcd.txt", {"max_length": 6}),
    ("a. .b", {"separator": "", "preserve_extension": False}),
    (". ./", {"separator": "-", "preserve_extension": False}),
]:
    check(
        "F3",
        lambda t=t, kw=kw: (t, kw, f(t, **kw), f(f(t, **kw), **kw)),
        lambda g: g[3] != g[2],
        "not a fixed point",
    )

# Finding 12


def _screen(h: str) -> tuple:
    an = disarm.analyze_hostname(h)
    sus = an.suspicious
    return sus, an.has_invisible, an.compat_fold, an.canonical, disarm.has_anomalies(h)


for h in [
    "e\u00advil.com",
    "e\u115fvil.com",
    "e\u034fvil.com",
    "e\u180bvil.com",
    "e\U0001bca0vil.com",
]:
    check(
        "F12",
        lambda h=h: (h, *_screen(h)),
        lambda g: not g[1] and g[4] == "evil.com",
        "UTS #46 deletes it; screens clean",
    )

# Finding 14
check(
    "F14",
    lambda: disarm.decode_to_utf8(b"\xfe\xff\x00A", "utf-8", strict=True),
    lambda o: o == ("A", False),
    "explicit UTF-8 + strict: invalid UTF-8 bytes decoded as UTF-16BE, no error",
    refusal=lossy_decode,
)
check(
    "F14",
    lambda: disarm.decode_to_utf8(b"\xff\xfeA\x00B\x00", "iso-8859-1"),
    lambda o: o == ("AB", False),
    "explicit ISO-8859-1 overridden by a UTF-16LE BOM",
)

# Finding 15
check(
    "F15",
    lambda: f("%\uff05\uff12\uff25\uff05\uff12\uff25\uff05\uff12\uff26etc.txt"),
    lambda o: "%2E%2E%2F" in o,
    "one typed '%' lets the manufactured %2E%2E%2F through",
)

print()
for label, hit in reproduced.items():
    print(f"Finding {label[1:]}: {'still reproduces' if hit else 'fixed'}")
still = sum(reproduced.values())
print(f"\n{still} of {len(reproduced)} findings still reproduce")
sys.exit(still)
