"""A keycap is read as the preset will output it, with either selector (#1280, #1281, #1282).

The comparison presets remove a keycap's selector together with its `U+20E3` (#1158). The rule
runs inside `StripInvisible`, and some presets change the text after it:

- #1280: a later step folds a character into a keycap base. `skeleton_key` runs `Nfkc` after
  the step (fullwidth `U+FF11` becomes `1`), `canonicalize` folds `U+01A7` to `2`, `sort_key`
  transliterates `U+0660` to `0`. The rule saw no keycap base and left a bare `U+20E3`.
- #1281: `sort_key`'s transliteration removes 445 code points beside a keycap that
  `canonicalize` keeps, so they hid the base or the mark.
- #1282: `U+FE0E` writes the same keycap in a text font. The detector now exempts it as it
  does `U+FE0F`, and the comparison rule pairs it with the mark as well; otherwise a clean
  input would come out of `canonicalize` as a bare, reported keycap.

The per-preset facts are in `src/tables/data/keycap_later_steps.tsv`, measured from the
presets by `scripts/gen_keycap_later_steps.py`. The tests here read every row of it, which is
cheap. Whether the table still holds every such character is the generator's `--check`, a
sweep of every scalar through four presets, run in the `formal` tier below.

Characters are spelled with `chr`, so this file holds no invisible character of its own.
"""

from __future__ import annotations

import sys
from pathlib import Path

import pytest

import disarm

ROOT = Path(__file__).resolve().parent.parent
TABLE = ROOT / "src" / "tables" / "data" / "keycap_later_steps.tsv"
FE0E, FE0F, KEYCAP = chr(0xFE0E), chr(0xFE0F), chr(0x20E3)
KEYCAP_BASES = "0123456789#*"
PRESETS = ["canonicalize", "canonicalize_strict", "sort_key", "skeleton_key"]


def rows() -> list[tuple[str, int]]:
    out = []
    for line in TABLE.read_text(encoding="utf-8").splitlines():
        if line and not line.startswith("#"):
            cp, bits = line.split("\t")
            out.append((chr(int(cp, 16)), int(bits, 16)))
    return out


ROWS = rows()


def kinds(text: str) -> set[str]:
    return set(disarm.inspect_anomalies(text).kinds)


def test_the_table_is_the_size_it_was_measured() -> None:
    folds = [sum(1 for _, b in ROWS if b & (1 << k)) for k in range(4)]
    removes = [sum(1 for _, b in ROWS if b & (0x10 << k)) for k in range(4)]
    assert folds == [284, 284, 606, 288]
    assert removes == [0, 0, 445, 0]


@pytest.mark.parametrize(("k", "name"), list(enumerate(PRESETS)))
def test_every_fold_row_still_folds(k: int, name: str) -> None:
    f = getattr(disarm, name)
    stale = [
        f"U+{ord(x):04X}" for x, b in ROWS if b & (1 << k) and f(x)[-1:] not in set(KEYCAP_BASES)
    ]
    assert not stale, f"{name} no longer folds these into a keycap base: regenerate the table"


def test_every_removal_row_is_still_removed() -> None:
    stale = [
        f"U+{ord(x):04X}"
        for x, b in ROWS
        if b & 0x40 and (disarm.sort_key("1" + x + "2") != disarm.sort_key("12"))
    ]
    assert not stale, f"sort_key no longer removes these: regenerate the table: {stale[:5]}"


@pytest.mark.parametrize(("k", "name"), list(enumerate(PRESETS)))
@pytest.mark.parametrize("selector", [FE0F, FE0E], ids=["FE0F", "FE0E"])
def test_a_folded_base_makes_the_same_keycap_as_its_fold(k: int, name: str, selector: str) -> None:
    """#1280: f(X sel U+20E3) is f(f(X) sel U+20E3) for every X the preset folds."""
    f = getattr(disarm, name)
    differ = [
        f"U+{ord(x):04X}"
        for x, b in ROWS
        if b & (1 << k) and f(x + selector + KEYCAP) != f(f(x) + selector + KEYCAP)
    ]
    assert not differ, f"{name}: {differ[:8]}"


@pytest.mark.parametrize("where", ["before", "after"])
def test_a_sort_key_removal_hides_neither_base_nor_mark(where: str) -> None:
    """#1281, in both positions."""
    want = disarm.sort_key("1" + FE0F + KEYCAP)
    differ = []
    for x, b in ROWS:
        if not b & 0x40:
            continue
        text = "1" + x + FE0F + KEYCAP if where == "before" else "1" + FE0F + x + KEYCAP
        if disarm.sort_key(text) != want:
            differ.append(f"U+{ord(x):04X}")
    assert not differ, differ[:8]


def test_the_issues_examples() -> None:
    assert disarm.skeleton_key(chr(0xFF11) + FE0F + KEYCAP) == disarm.skeleton_key(
        "1" + FE0F + KEYCAP
    )
    assert disarm.canonicalize(chr(0x1A7) + FE0F + KEYCAP) == "2"
    assert disarm.sort_key(chr(0x660) + FE0F + KEYCAP) == "0"
    assert disarm.sort_key("1" + chr(0x44A) + FE0F + KEYCAP) == "1"
    added = kinds(disarm.canonicalize(("1" + chr(0x660) + FE0F + KEYCAP) * 2)) - kinds(
        ("1" + chr(0x660) + FE0F + KEYCAP) * 2
    )
    assert not added


@pytest.mark.parametrize("base", list(KEYCAP_BASES))
def test_a_text_style_keycap_is_a_keycap(base: str) -> None:
    """#1282: exempt like the emoji form, and no surface adds a kind to either spelling."""
    text, doubled = (base + FE0E + KEYCAP) * 2, (base + FE0E + FE0F + KEYCAP) * 2
    assert "enclosing_mark" not in kinds(text)
    assert "enclosing_mark" not in kinds((base + FE0F + KEYCAP) * 2)
    marks = disarm.TextPipeline(strip_invisible_marks=True)
    for clean in (disarm.strip_format, disarm.canonicalize, marks):
        for t in (text, doubled):
            assert not kinds(clean(t)) - kinds(t), (clean, ascii(t))
    assert disarm.canonicalize(text) == base * 2


def test_a_letter_is_still_not_a_keycap_base() -> None:
    for selector in (FE0F, FE0E):
        assert "enclosing_mark" in kinds(("a" + selector + KEYCAP) * 2)


@pytest.mark.formal
def test_the_table_is_complete() -> None:
    """Every scalar through four presets, as the generator's `--check` does (about a minute
    of CPU across processes)."""
    # Imported by its own name, so the generator's process pool can import it in a worker.
    sys.path.insert(0, str(ROOT / "scripts"))
    import gen_keycap_later_steps as gen

    assert gen.compute() == [(ord(x), b) for x, b in ROWS]
