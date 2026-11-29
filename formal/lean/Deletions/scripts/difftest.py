#!/usr/bin/env python3
"""Differential test: the Lean models of `resolve_deletions_into` against the real library.

    python3 scripts/difftest.py [--random N] [--exhaustive LEN] [--seed S]

Needs the model's driver built (`lake build` in `formal/lean/Deletions`) and an
importable `disarm`. Every case is run under `cr=False` and `cr=True`, through the public
surface a user reaches: `TextPipeline(resolve_deletions=True)` and
`TextPipeline(resolve_deletions=True, resolve_cr=True)`.

The abstract alphabet maps to concrete characters through injective tables, so equal
strings mean equal abstract outputs. The library implements the terminal model of #1252, in
columns since #1255 (`Deletions/Terminal.lean`, `resolveT`), so that is the model it must agree
with; the two
`bec93cf` models are reported for the record. Exit status is 0 only when every case agrees
with `resolveT`.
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

#: `v<n>`: glyphs of one column.
#:
#: U+0605 is gone since #1255: a prepended number sign joins the cluster after it, which no class
#: of the model does.
VIS = [chr(ord("a") + i) for i in range(26)]
#: `w<n>`: glyphs of two columns (#1255). Not an emoji: a ZWJ before one makes a single cluster
#: of both, which the model, one token per glyph, cannot express.
WIDE = ["中", "\uff21"]
#: `c<n>`: the characters of #1252's rule 3, which take no cell, do not move the cursor,
#: and join the line's last cell: controls no display draws, and U+1160.
CTL = ["\x00", "\x07", "\x1b", "\x1c", "\x9b", "\u1160"]
#: `z<n>`: clusters of no width: one per predicate `occupies_cell` used to OR, and SOFT HYPHEN,
#: a deprecated format character and a noncharacter, which joined it in the review on #1262.
ZW = [
    "\u200b",
    "\u0301",
    "\u200d",
    "\ufe0f",
    "\u2060",
    "\u202e",
    "\U000e0041",
    "\u034f",
    "\u00ad",
    "\u206a",
    "\ufdd0",
]
#: `n<n>`: the UAX #14 mandatory breaks other than CR/LF.
BRK = ["\x0b", "\x0c", "\x85", "\u2028", "\u2029"]
CTRL = {"B": "\b", "D": "\x7f", "R": "\r", "L": "\n", "T": "\t"}


def concrete(toks: list[str]) -> str:
    out = []
    for t in toks:
        if t in CTRL:
            out.append(CTRL[t])
        else:
            table = {"v": VIS, "w": WIDE, "z": ZW, "n": BRK, "c": CTL}[t[0]]
            out.append(table[int(t[1:])])
    return "".join(out)


def random_case(rng: random.Random) -> list[str]:
    n = rng.randint(0, 18)
    toks = []
    for _ in range(n):
        r = rng.random()
        if r < 0.16:
            toks.append("B")
        elif r < 0.22:
            toks.append("D")
        elif r < 0.36:
            toks.append("R")
        elif r < 0.44:
            toks.append("L")
        elif r < 0.48:
            toks.append(f"n{rng.randrange(len(BRK))}")
        elif r < 0.52:
            toks.append("T")
        elif r < 0.56:
            toks.append(f"c{rng.randrange(len(CTL))}")
        elif r < 0.62:
            toks.append(f"z{rng.randrange(len(ZW))}")
        elif r < 0.70:
            toks.append(f"w{rng.randrange(len(WIDE))}")
        else:
            toks.append(f"v{rng.randrange(len(VIS))}")
    return toks


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--random", type=int, default=200_000)
    ap.add_argument("--exhaustive", type=int, default=6)
    ap.add_argument("--seed", type=int, default=937)
    args = ap.parse_args()

    rng = random.Random(args.seed)
    cases: list[list[str]] = []
    small = ["B", "D", "R", "L", "T", "c0", "v0", "v1", "w0", "z0", "n0"]
    for n in range(args.exhaustive + 1):
        cases.extend(list(p) for p in itertools.product(small, repeat=n))
    cases.extend(random_case(rng) for _ in range(args.random))

    lines = [f"{f} {' '.join(c)}" for c in cases for f in (0, 1)]
    proc = subprocess.run(
        [str(EXE)], input="\n".join(lines) + "\n", capture_output=True, text=True, check=True
    )
    answers = proc.stdout.splitlines()
    assert len(answers) == len(lines), (len(answers), len(lines))

    pipes = {
        0: disarm.TextPipeline(resolve_deletions=True),
        1: disarm.TextPipeline(resolve_deletions=True, resolve_cr=True),
    }
    compared = agree = old_differs = 0
    failures = []
    i = 0
    for c in cases:
        text = concrete(c)
        for f in (0, 1):
            _old, fixed, terminal = (s.split() for s in answers[i].split("|"))
            i += 1
            real = pipes[f](text)
            compared += 1
            if concrete(terminal) == real:
                agree += 1
            elif len(failures) < 20:
                failures.append((f, c, real, concrete(terminal)))
            if concrete(fixed) != real:
                old_differs += 1

    print(f"cases compared: {compared} ({len(cases)} inputs x 2 flags)")
    print(f"terminal model == library: {agree}/{compared}")
    print(f"bec93cf fixed model differs from the library on: {old_differs}/{compared}")
    for f, c, real, model in failures:
        print(f"DISAGREE cr={bool(f)} {c} real={real!r} model={model!r}")
    return 0 if agree == compared else 1


if __name__ == "__main__":
    sys.exit(main())
