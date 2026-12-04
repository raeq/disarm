#!/usr/bin/env python3
"""Generate the keycap table that `strip_invisible_classes_into` reads (#1280, #1281).

The comparison presets remove a keycap's selector together with its `U+20E3` when the base is
a keycap base: `0`-`9`, `#` or `*` (#1158). That rule runs inside `StripInvisible`, and four
presets change the text later in ways that move a keycap:

- a later fold turns a base into a keycap base. `skeleton_key` runs `Nfkc` after the step, so
  a fullwidth `U+FF11` becomes `1`; `canonicalize` folds `U+01A7` to `2`; `sort_key`
  transliterates `U+0660` to `0`. The rule saw no keycap base, so the selector went alone and
  the fold then made a bare keycap (#1280);
- a later step removes a character that stood between the base and its selector, or between
  the selector and the mark. `sort_key` removes 445 code points between two digits in its own
  transliteration step (Cyrillic hard and soft signs, Hebrew accents, `U+070F`), all after
  `StripInvisible` (#1281). Eight more become a space there (`U+30FB`, `U+FF65` and six
  others); a space is a character the text keeps, so they are not in the table.

Both facts are per preset and per `digit_policy`, and the step cannot compute them without
linking the later steps into itself. So they are measured here, from the library, and written
as a table: one row per code point, with a bit per preset, policy and fact. For preset `k` in
`canonicalize`, `canonicalize_strict`, `sort_key`, `skeleton_key` (0 to 3) and policy `p` in
`numeric`, `tr39`, `preserve` (0 to 2):

| bit | meaning |
|---|---|
| `1 << (3k + p)` | the preset, under the policy, maps the character alone to text that ends in a keycap base, and it is not one |
| `1 << (12 + 3k + p)` | the preset, under the policy, removes it between two digits, and `canonicalize` under the same policy does not |

Each row is keyed by the character the step sees, not the one the caller wrote. Before
`StripInvisible`, `canonicalize`, `canonicalize_strict` and `sort_key` run NFKC, and under a
policy other than `numeric` a confusable pre-fold before it; `skeleton_key` runs neither. So
`U+A69D` reaches `sort_key`'s step as `U+044C` under `tr39`, and the fact measured on
`U+A69D` belongs to `U+044C`: typed directly, `U+044C` is pre-folded to `b` and never reaches
the step as itself. A fact is recorded only when the step sees one character.

`sort_key`'s `lang` is not measured: each language's table folds and removes its own
characters, so a `sort_key` with a `lang` can still leave a bare keycap where that table does.

Between two digits, because that is where a keycap's base stands. `canonicalize_strict` removes
890 marks between two Latin letters that `canonicalize` keeps (the cross-script strip of #615),
and none between two digits.

Neither definition reads a keycap, a selector or `U+20E3`, so the table it produces does not
change what it measures: running this on a build that already uses the table gives the same
bytes. `--check` compares the table with a fresh measurement and exits 1 on a difference;
it sweeps every scalar value through four presets under three policies.

Run: ``python scripts/gen_keycap_later_steps.py`` (writes the TSV in place).
"""

from __future__ import annotations

import argparse
import sys
from multiprocessing import Pool
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "src" / "tables" / "data" / "keycap_later_steps.tsv"
PRESETS = ("canonicalize", "canonicalize_strict", "sort_key", "skeleton_key")
POLICIES = ("numeric", "tr39", "preserve")
KEYCAP_BASES = frozenset("0123456789#*")
CHUNK = 0x4000


def head(name: str, policy: str, x: str) -> str:
    """What `name`'s `StripInvisible` sees of `x` under `policy`: the steps before it."""
    import disarm

    if name == "skeleton_key":
        return x
    if policy != "numeric":
        x = disarm.normalize_confusables(x, digit_policy=policy)
    return disarm.normalize(x, form="NFKC")


def measure(rng: tuple[int, int]) -> dict[int, int]:
    import disarm

    fns = [getattr(disarm, name) for name in PRESETS]
    canonicalize = disarm.canonicalize
    rows: dict[int, int] = {}
    for cp in range(*rng):
        if 0xD800 <= cp <= 0xDFFF:
            continue
        x = chr(cp)
        for p, policy in enumerate(POLICIES):
            kept = canonicalize("1" + x + "2", digit_policy=policy) != canonicalize(
                "12", digit_policy=policy
            )
            for k, f in enumerate(fns):
                seen = head(PRESETS[k], policy, x)
                if len(seen) != 1:
                    continue
                bit = 0
                out = f(x, digit_policy=policy)
                if seen not in KEYCAP_BASES and out and out[-1] in KEYCAP_BASES:
                    bit |= 1 << (3 * k + p)
                if kept and f("1" + x + "2", digit_policy=policy) == f("12", digit_policy=policy):
                    bit |= 1 << (12 + 3 * k + p)
                if bit:
                    rows[ord(seen)] = rows.get(ord(seen), 0) | bit
    return rows


def compute() -> list[tuple[int, int]]:
    chunks = [(lo, min(lo + CHUNK, 0x110000)) for lo in range(0, 0x110000, CHUNK)]
    with Pool() as pool:
        parts = pool.map(measure, chunks)
    rows: dict[int, int] = {}
    for part in parts:
        for cp, bits in part.items():
            rows[cp] = rows.get(cp, 0) | bits
    return sorted(rows.items())


def render(rows: list[tuple[int, int]]) -> str:
    import disarm

    head = [
        "# Generated by scripts/gen_keycap_later_steps.py. Do not edit.",
        f"# Measured on disarm {disarm.__version__}, UCD {disarm.UNICODE_VERSION}.",
        "# code point <TAB> bits: 1 << (3k + p) where preset k (canonicalize, canonicalize_strict,",
        "# sort_key, skeleton_key) under digit_policy p (numeric, tr39, preserve) folds it to text",
        "# ending in a keycap base; 1 << (12 + 3k + p) where it removes it between two digits",
        "# and canonicalize under p keeps it.",
    ]
    return "\n".join(head + [f"{cp:04X}\t{bits:06X}" for cp, bits in rows]) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args()
    rows = compute()
    text = render(rows)
    if args.check:
        current = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        strip = lambda s: [line for line in s.splitlines() if not line.startswith("#")]  # noqa: E731
        if strip(current) != strip(text):
            print(f"{OUT} is out of date: regenerate it", file=sys.stderr)
            return 1
        print(f"{OUT}: {len(rows)} rows, up to date")
        return 0
    OUT.write_text(text, encoding="utf-8")
    print(f"wrote {len(rows)} rows to {OUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
