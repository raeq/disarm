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

`sort_key`'s `lang` is not in the table: each language folds and removes its own characters,
and a bit per language does not fit. The step asks the language for the one character it reads
and uses the table only where the language gives what the default gives (#1285). `--check` also
sweeps every language in `list_langs()` through `sort_key` with four checks per character the
language moves (`LANG_CHECKS`), and exits 1 on any failure.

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
import functools
import sys
from collections.abc import Callable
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


#: The checks of the language sweep, each on a character `x` that `sort_key` sees as typed and
#: that the language romanizes differently from the default, with either selector:
#:
#: - fold:   `x` is no keycap base, the language turns it into text ending in one, and the key
#:           of `x` sel `U+20E3` is not the key of that text sel `U+20E3`
#: - over:   the default turns `x` into text ending in a keycap base and the language does not,
#:           with the same comparison
#: - remove: the language removes `x` between two digits, `canonicalize` keeps it, and `1` `x`
#:           sel `U+20E3` or `1` sel `x` `U+20E3` has another key than `1` sel `U+20E3`
#: - keep:   the default removes `x` between two digits, the language keeps it, and either
#:           order has another key than `1` `x` `U+20E3`: no keycap is left to pair the
#:           selector with, so it goes alone, as it does after a letter
LANG_CHECKS = ("fold", "over", "remove", "keep")
SEP = "\n"


def _batched(f: Callable[[str], str], items: list[str], size: int = 2048) -> list[str]:
    """`f` on each item, called once per batch joined by a newline. A newline is ASCII, which
    every step here keeps and no romanization crosses, so each item is its own run. A batch
    whose output does not split back into as many items is redone one item at a time."""
    out: list[str] = []
    for lo in range(0, len(items), size):
        chunk = items[lo : lo + size]
        parts = f(SEP.join(chunk)).split(SEP)
        out.extend(parts if len(parts) == len(chunk) else [f(item) for item in chunk])
    return out


def _seen() -> list[tuple[str, str]]:
    """Every scalar that `sort_key`'s step sees as typed under the default policy, with its
    case fold: what the romanization reads."""
    import disarm

    xs = [chr(cp) for cp in range(0x110000) if not 0xD800 <= cp <= 0xDFFF and cp != 0x0A]
    heads = _batched(lambda t: disarm.normalize(t, form="NFKC"), xs)
    kept = [x for x, h in zip(xs, heads, strict=True) if h == x]
    return list(zip(kept, _batched(disarm.fold_case, kept), strict=True))


@functools.cache
def _language_base() -> tuple[list[tuple[str, str]], list[str], list[str]]:
    """[`_seen`], its folds and their romanization with no language. The same for every
    language, so a worker of [`lang_report`]'s pool computes them once for all the languages
    it sweeps rather than once per language."""
    import disarm

    seen = _seen()
    folded = [f for _, f in seen]
    default = _batched(lambda t: disarm.transliterate(t, errors="preserve"), folded)
    return seen, folded, default


def lang_failures(lang: str) -> dict[str, list[int]]:
    """The `LANG_CHECKS` that fail under `lang`, by code point."""
    import disarm

    seen, folded, default = _language_base()
    moved = _batched(lambda t: disarm.transliterate(t, lang=lang, errors="preserve"), folded)
    out: dict[str, set[int]] = {name: set() for name in LANG_CHECKS}

    def f(t: str) -> str:
        return disarm.sort_key(t, lang=lang)

    for (x, _), a, b in zip(seen, default, moved, strict=True):
        if a == b or x in KEYCAP_BASES:
            continue
        fx, dx = f(x), disarm.sort_key(x)
        removed = f("1" + x + "2") == f("12")
        removed_default = disarm.sort_key("1" + x + "2") == disarm.sort_key("12")
        kept = disarm.canonicalize("1" + x + "2") != disarm.canonicalize("12")
        for sel in ("\ufe0f", "\ufe0e"):
            k = "\u20e3"
            if fx[-1:] in KEYCAP_BASES and f(x + sel + k) != f(fx + sel + k):
                out["fold"].add(ord(x))
            if dx[-1:] in KEYCAP_BASES and fx[-1:] not in KEYCAP_BASES:
                if f(x + sel + k) != f(fx + sel + k):
                    out["over"].add(ord(x))
            if removed and kept:
                want = f("1" + sel + k)
                if f("1" + x + sel + k) != want or f("1" + sel + x + k) != want:
                    out["remove"].add(ord(x))
            if removed_default and not removed:
                want = f("1" + x + k)
                if f("1" + x + sel + k) != want or f("1" + sel + x + k) != want:
                    out["keep"].add(ord(x))
    return {name: sorted(cps) for name, cps in out.items()}


def lang_report() -> dict[str, dict[str, list[int]]]:
    """[`lang_failures`] for every language in `list_langs()` that has a failure."""
    import disarm

    langs = sorted(disarm.list_langs())
    with Pool() as pool:
        results = pool.map(lang_failures, langs)
    return {lang: r for lang, r in zip(langs, results, strict=True) if any(r.values())}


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

        def strip(s: str) -> list[str]:
            return [line for line in s.splitlines() if not line.startswith("#")]

        if strip(current) != strip(text):
            print(f"{OUT} is out of date: regenerate it", file=sys.stderr)
            return 1
        print(f"{OUT}: {len(rows)} rows, up to date")
        failing = lang_report()
        for lang, checks in failing.items():
            for name, cps in checks.items():
                if cps:
                    listed = " ".join(f"U+{cp:04X}" for cp in cps[:20])
                    print(f"sort_key lang={lang} {name}: {len(cps)} ({listed})", file=sys.stderr)
        if failing:
            return 1
        print("sort_key keeps the keycap rule under every language in list_langs()")
        return 0
    OUT.write_text(text, encoding="utf-8")
    print(f"wrote {len(rows)} rows to {OUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
