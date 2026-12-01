#!/usr/bin/env python3
"""Differential test: the Lean models against the real library.

    python3 scripts/difftest.py [--only F|L|E|D] [--exhaustive N] [--random N] [--seed S]

Needs the model's driver built (`lake build difftest` in `formal/lean/Sanitizers`) and an
importable `disarm`. Each model is fed the same cases as the library, through the public
Python surface, and the outputs are compared as strings. Exit status is 0 only when every
comparison agrees and, for F, every output comes back unchanged (see below).

Model tags (one per line of the driver protocol, see `Main.lean`):

  F  sanitize_filename            L  strip_log_injection
  E  escape_html / percent_encode D  edit_distance

F compares the library with `sanitizeNow`, the model of the code as it is now, and also
reports how many cases the model of the code as found at `595fbda` (`sanitize`) and the
proposed fix (`sanitizeFixed`) answer differently. A separator the library refuses is
compared as `REJECT`. Besides the grid and the random words, F runs three fixed probes that
draw nothing from the RNG (so the random cases of F, E and D do not move): the separator
check, every ASCII character in a few positions, and every reserved name in four casings.

"F outputs" then feeds each distinct (output, arguments) pair of the F cases back through
the library and `sanitizeNow`, compares the two, and counts how many each returns
unchanged. With the grid's own comparison and `now_filename_idem`, that makes P9 on the
grid a statement about the library, not only about the model.

The exhaustive alphabets are the ones `Sanitizers/Bounded.lean` quantifies over, so a
bounded theorem about `sanitizeNow` is also a statement about the library as it is now on
those words (and one about `sanitize` was about the library at `595fbda`). Non-ASCII test
data is written as escapes only.
"""

from __future__ import annotations

import argparse
import itertools
import pathlib
import random
import subprocess
import sys

import disarm

HERE = pathlib.Path(__file__).resolve().parent.parent
EXE = HERE / ".lake" / "build" / "bin" / "difftest"

PLAT = {"u": "universal", "w": "windows", "p": "posix"}

# For the summary line: what the driver's first field is, and what its later fields are.
# L and E print the model twice, which says nothing, so they get no label.
MODEL = {"F": "sanitizeNow", "D": "the DP"}
SECOND = {
    "F": ("the model as found at 595fbda", "the proposed fix"),
    "D": ("the specification (lev)",),
}


def enc(s: str) -> str:
    return ".".join(str(ord(c)) for c in s)


def dec(s: str) -> str:
    return (
        "".join(chr(int(t)) if t.isdecimal() else "<" + t + ">" for t in s.split(".")) if s else ""
    )


def words(alpha, n):
    for k in range(n + 1):
        for w in itertools.product(alpha, repeat=k):
            yield "".join(w)


class Runner:
    """Feeds cases to the Lean driver in chunks and compares with the library."""

    def __init__(self) -> None:
        self.total = 0
        self.agree = 0
        self.changed: list[int] = []
        self.mismatches: list = []
        self.batch: list = []
        # F: each accepted (output, separator, max_length, platform, preserve) seen.
        self.outputs: set = set()
        # F outputs: how many cases the library and the model return unchanged.
        self.lib_same = 0
        self.model_same = 0

    def add(self, line: str, expected: str, label, same: str | None = None) -> None:
        """`same`, when given, is the input itself, encoded: the case is an output fed
        back, and the runner counts whether each side returns it unchanged."""
        self.batch.append((line, expected, label, same))
        if len(self.batch) >= 100_000:
            self.flush()

    def flush(self) -> None:
        if not self.batch:
            return
        inp = "".join(line + "\n" for line, _, _, _ in self.batch)
        res = subprocess.run([str(EXE)], input=inp, capture_output=True, text=True, check=True)
        outs = res.stdout.split("\n")
        for (line, expected, label, same), out in zip(
            self.batch, outs[: len(self.batch)], strict=True
        ):
            self.total += 1
            model, *others = out.split("\t")
            if model.startswith("ERR"):
                raise SystemExit(f"driver error {model} on {line!r}")
            if model == expected:
                self.agree += 1
            else:
                if len(self.mismatches) < 20:
                    self.mismatches.append((label, ascii(dec(model)), ascii(dec(expected))))
            if same is not None:
                self.lib_same += expected == same
                self.model_same += model == same
            if len(self.changed) < len(others):
                self.changed.extend([0] * (len(others) - len(self.changed)))
            for i, other in enumerate(others):
                if other != model:
                    self.changed[i] += 1
        self.batch = []

    def summary(self, tag: str) -> str:
        line = f"{tag}: {self.agree} of {self.total} agree"
        diffs = [
            f"{name} differs from {MODEL[tag]} on {n}"
            for name, n in zip(SECOND.get(tag, ()), self.changed, strict=False)
        ]
        return "; ".join([line, ", ".join(diffs)]) if diffs else line


# ---------------------------------------------------------------- F: sanitize_filename

F_ALPHA = [".", " ", "/", "*", "_", "c", "o", "n", "x"]
F_SEPS = ["_", "", "-", " "]
F_MAX = [0, 1, 2, 3, 4, 5, 6, 8]
F_RAND_ALPHA = list('abcCONnulAUX.. //\\:*?"<>|_-%$1') + [
    "\t",
    "\x00",
    "\x01",
    "\x1f",
    "\x7f",
    "\n",
    "\r",
    "\x0b",
]


# Separators for the validation probe: every printable ASCII character and space, and a
# few the library must refuse or accept as a whole (a control, DEL, a bidi override, a
# no-break space, a space inside a longer separator, a path separator after a legal one).
F_SEP_PROBE = [chr(c) for c in range(0x20, 0x7F)] + [
    "",
    "\x00",
    "\t",
    "\x7f",
    "\u202e",
    "\u00a0",
    "_ ",
    " _",
    "  ",
    "-/",
    "ab",
]


# Every ASCII character, alone and doubled, inside a stem, before and after a device name,
# and inside and after an extension.
F_ASCII_PATTERNS = [
    "{c}",
    "{c}{c}",
    "a{c}b.txt",
    "x{c}{c}y",
    "{c}.con",
    "CON{c}",
    "a.{c}",
    "{c}a.{c}b",
]
F_ASCII_SEPS = ["_", "", "-", " ", "."]

# Every name in `WINDOWS_RESERVED` (src/filename.rs), in four casings, alone, with an
# extension, as the extension, and with trailing dots, spaces, separators and letters.
F_RESERVED = [
    "CON",
    "PRN",
    "AUX",
    "NUL",
    *[f"COM{i}" for i in range(10)],
    *[f"LPT{i}" for i in range(10)],
    "CLOCK$",
    "KEYBD$",
    "SCREEN$",
]
F_RESERVED_PATTERNS = [
    "{r}",
    "{r}.txt",
    "*.{r}",
    "_.{r}",
    "{r}.",
    "{r} ",
    "{r} .txt",
    "{r}*",
    "{r} _",
    "{r}x",
    "{r}.a.b",
    "{r}.tar.gz",
]
F_RESERVED_SEPS = ["_", " ", ""]


def casings(name: str) -> list[str]:
    """The name in upper case, lower case, title case and with only its first letter
    lowered, each once."""
    return list(dict.fromkeys([name, name.lower(), name.title(), name[:1].lower() + name[1:]]))


def f_case(r: Runner, text: str, sep: str, ml: int, pl: str, pe: bool) -> None:
    try:
        out = disarm.sanitize_filename(
            text, separator=sep, max_length=ml, platform=PLAT[pl], preserve_extension=pe
        )
    except disarm.InvalidArgumentError:
        expected = "REJECT"
    else:
        expected = enc(out)
        r.outputs.add((out, sep, ml, pl, pe))
    line = "\t".join(["F", enc(text), enc(sep), str(ml), pl, "1" if pe else "0"])
    r.add(line, expected, ("F", text, sep, ml, pl, pe))


def run_f(r: Runner, n_exh: int, n_rand: int, rng: random.Random) -> None:
    for w in words(F_ALPHA, n_exh):
        for sep, ml, pl, pe in itertools.product(F_SEPS, F_MAX, "up", (False, True)):
            f_case(r, w, sep, ml, pl, pe)
    for _ in range(n_rand):
        w = "".join(rng.choice(F_RAND_ALPHA) for _ in range(rng.randint(0, 16)))
        f_case(
            r,
            w,
            rng.choice(F_SEPS + ["--", ".", "ab"]),
            rng.choice([0, 1, 2, 3, 4, 5, 7, 9, 12, 20]),
            rng.choice("uwp"),
            rng.random() < 0.5,
        )
    # No draws from `rng` below, so the cases above and the other models' are unchanged.
    for sep, pl, text in itertools.product(F_SEP_PROBE, "uwp", ["a b.c", "con *x"]):
        f_case(r, text, sep, 0, pl, True)
    for c, pat in itertools.product(map(chr, range(128)), F_ASCII_PATTERNS):
        for sep, pl, ml, pe in itertools.product(F_ASCII_SEPS, "uwp", [0, 3, 5], (False, True)):
            f_case(r, pat.format(c=c), sep, ml, pl, pe)
    for name, pat in itertools.product(F_RESERVED, F_RESERVED_PATTERNS):
        for text in (pat.format(r=n) for n in casings(name)):
            for sep, pl, ml, pe in itertools.product(
                F_RESERVED_SEPS, "uwp", [0, 3, 4, 5, 6, 8], (False, True)
            ):
                f_case(r, text, sep, ml, pl, pe)


def run_f_outputs(r: Runner, outputs: set) -> None:
    """Each distinct accepted (output, arguments) of the F run, sanitized again."""
    for out, sep, ml, pl, pe in sorted(outputs):
        again = disarm.sanitize_filename(
            out, separator=sep, max_length=ml, platform=PLAT[pl], preserve_extension=pe
        )
        line = "\t".join(["F", enc(out), enc(sep), str(ml), pl, "1" if pe else "0"])
        r.add(line, enc(again), ("F outputs", out, sep, ml, pl, pe), same=enc(out))


# ---------------------------------------------------------------- L, H, P, D

L_ALPHA = [
    "a",
    "\t",
    "\r",
    "\n",
    "\x00",
    "\x1b",
    "\x7f",
    "\x85",
    "\x9b",
    "\u2028",
    "\u2029",
    "\u202e",
    "\u200b",
    "\u00e9",
]


def run_l(r: Runner, n_exh: int, n_rand: int, rng: random.Random) -> None:
    for w in words(L_ALPHA, min(n_exh, 4)):
        for rep, kt in itertools.product(["\ufffd", "", "?", "ab"], (False, True)):
            exp = disarm.strip_log_injection(w, replacement=rep, keep_tab=kt)
            r.add(
                "\t".join(["L", enc(w), enc(rep), "1" if kt else "0"]), enc(exp), ("L", w, rep, kt)
            )


E_ALPHA = ["a", "&", "<", ">", '"', "'", " ", "+", "%", "/", "~", "\u00e9", "\U0001f600", "\x00"]


def run_e(r: Runner, n_exh: int, n_rand: int, rng: random.Random) -> None:
    for w in words(E_ALPHA, min(n_exh, 4)):
        r.add("\t".join(["H", enc(w)]), enc(disarm.escape_html(w)), ("H", w))
        for comp in ("path", "segment", "query", "form"):
            r.add(
                "\t".join(["P", comp, enc(w)]),
                enc(disarm.percent_encode(w, component=comp)),
                ("P", comp, w),
            )
    for _ in range(n_rand // 4):
        w = "".join(chr(rng.randint(0, 0x2FF)) for _ in range(rng.randint(0, 12)))
        r.add("\t".join(["H", enc(w)]), enc(disarm.escape_html(w)), ("H", w))
        comp = rng.choice(("path", "segment", "query", "form"))
        r.add(
            "\t".join(["P", comp, enc(w)]),
            enc(disarm.percent_encode(w, component=comp)),
            ("P", comp, w),
        )


D_ALPHA = ["a", "b", "\u00e9", "\u0301"]


def run_d(r: Runner, n_exh: int, n_rand: int, rng: random.Random) -> None:
    ws = list(words(D_ALPHA, min(n_exh, 4)))
    for a in ws:
        for b in ws[:: max(1, len(ws) // 60)]:
            r.add("\t".join(["D", enc(a), enc(b)]), str(disarm.edit_distance(a, b)), ("D", a, b))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", default="")
    ap.add_argument("--exhaustive", type=int, default=5)
    ap.add_argument("--random", type=int, default=200_000)
    ap.add_argument("--seed", type=int, default=1016)
    a = ap.parse_args()
    rng = random.Random(a.seed)
    tags = a.only or "FLED"
    ok = True
    for tag, fn in (
        ("F", run_f),
        ("L", run_l),
        ("E", run_e),
        ("D", run_d),
    ):
        if tag not in tags:
            continue
        r = Runner()
        fn(r, a.exhaustive, a.random, rng)
        r.flush()
        print(r.summary(tag))
        for m in r.mismatches:
            print("   MISMATCH", m)
        ok &= r.agree == r.total
        if tag == "F":
            o = Runner()
            run_f_outputs(o, r.outputs)
            o.flush()
            print(
                f"F outputs: {o.agree} of {o.total} agree; the library returns {o.lib_same} "
                f"unchanged, sanitizeNow {o.model_same}"
            )
            for m in o.mismatches:
                print("   MISMATCH", m)
            ok &= o.agree == o.total == o.lib_same == o.model_same
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
