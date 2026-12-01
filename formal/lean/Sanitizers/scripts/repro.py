#!/usr/bin/env python3
"""Reproduce every finding in README.md on the installed library.

    python3 scripts/repro.py

Each line prints the call, what the library returned, and what the property requires.
Exit status is the number of findings that did NOT reproduce (0 = all reproduced).
Non-ASCII test data is written as escapes only.
"""

from __future__ import annotations

import sys

import disarm

f = disarm.sanitize_filename
failed = 0


def check(label: str, got, reproduced: bool, note: str) -> None:
    global failed
    mark = "REPRODUCED" if reproduced else "not reproduced"
    print(f"[{label}] {mark}: {ascii(got)}  -- {note}")
    if not reproduced:
        failed += 1


RESERVED = (
    {"CON", "PRN", "AUX", "NUL"} | {f"COM{i}" for i in range(10)} | {f"LPT{i}" for i in range(10)}
)

# Finding 1
for t in ["_.con", "*.con", " .nul", "/.aux", "../.con", "\x00.com1", "?.LPT1"]:
    o = f(t)
    check(
        "F1",
        (t, o, f(o)),
        o.upper() in RESERVED,
        "a bare reserved device name; a second call prefixes it",
    )
o = f("*.NUL", platform="windows")
check("F1", ("*.NUL", "windows", o), o.upper() in RESERVED, "platform='windows' too")

# Finding 2
o = f("con _", separator=" ", max_length=4, preserve_extension=False)
check("F2", o, o == "con", "separator=' ' + truncation yields a bare 'con'")
o = f("AUX .txt", separator=" ", preserve_extension=False)
check("F2", o, o == "AUX .txt", "stem 'AUX ' passes the check; Windows strips the space")
o = f("../etc/passwd", separator="/")
check("F2", o, o == "/etc/passwd", "separator='/' yields an absolute path")
o = f("a b", separator="\x00")
check("F2", o, "\x00" in o, "separator='\\x00' puts NUL in the name")
try:
    disarm.strip_log_injection("x", replacement="\r")
    check("F2-contrast", "accepted", False, "strip_log_injection validates its replacement")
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
    o = f(t, **kw)
    o2 = f(o, **kw)
    check("F3", (t, kw, o, o2), o2 != o, "not a fixed point")

# Finding 12
for h in [
    "e\u00advil.com",
    "e\u115fvil.com",
    "e\u034fvil.com",
    "e\u180bvil.com",
    "e\U0001bca0vil.com",
]:
    sus, an = disarm.is_suspicious_hostname(h)
    check(
        "F12",
        (h, sus, an.has_invisible, an.compat_fold, an.canonical, disarm.has_anomalies(h)),
        not sus and an.canonical == "evil.com",
        "UTS #46 deletes it; screens clean",
    )

# Finding 14
o = disarm.decode_to_utf8(b"\xfe\xff\x00A", "utf-8", strict=True)
check(
    "F14",
    o,
    o == ("A", False),
    "explicit UTF-8 + strict: invalid UTF-8 bytes decoded as UTF-16BE, no error",
)
o = disarm.decode_to_utf8(b"\xff\xfeA\x00B\x00", "iso-8859-1")
check("F14", o, o == ("AB", False), "explicit ISO-8859-1 overridden by a UTF-16LE BOM")

# Finding 15
o = f("%\uff05\uff12\uff25\uff05\uff12\uff25\uff05\uff12\uff26etc.txt")
check("F15", o, "%2E%2E%2F" in o, "one typed '%' lets the manufactured %2E%2E%2F through")

print(f"\n{failed} not reproduced")
sys.exit(failed)
