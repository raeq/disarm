"""A keycap is read as the preset will output it, with either selector (#1280, #1281, #1282).

The comparison presets remove a keycap's selector together with its `U+20E3` (#1158). The rule
runs inside `StripInvisible`, and some presets change the text after it:

- #1280: a later step folds a character into a keycap base. `skeleton_key` runs `Nfkc` after
  the step (fullwidth `U+FF11` becomes `1`), `canonicalize` folds `U+01A7` to `2`, `sort_key`
  transliterates `U+0660` to `0`. The rule saw no keycap base and left a bare `U+20E3`.
- #1281: `sort_key`'s transliteration removes 445 code points between two digits that
  `canonicalize` keeps, so they hid the base or the mark. Eight more become a space there
  (`U+30FB`, `U+FF65` and six others), and a space is kept text, so they are not covered.
- #1282: `U+FE0E` writes the same keycap in a text font. The detector now exempts it as it
  does `U+FE0F`, and the comparison rule pairs it with the mark as well; otherwise a clean
  input would come out of `canonicalize` as a bare, reported keycap.

The facts are per preset and per `digit_policy`, in `src/tables/data/keycap_later_steps.tsv`,
measured from the presets by `scripts/gen_keycap_later_steps.py` and keyed by the character the
step sees. The tests here read every row a step sees as typed, which is cheap. Whether the table
still holds every such character is the generator's `--check`, which CI runs as a step; the
`formal` tier runs it too, and checks the rule itself over every scalar.

- #1285: the table is measured with no language, and `sort_key` romanizes under the caller's
  `lang`. Under `ja`, `U+30FC` maps to nothing where the default gives `-`, so it hid the base;
  under `bg`, `ru` and `uk`, a hard or soft sign the default removes is kept, and the rule
  paired a selector with a keycap the key did not have. The step now asks the language for the
  character it reads. The generator's `--check` sweeps every language in `list_langs()`.

Characters are spelled with `chr`, so this file holds no invisible character of its own.
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

import pytest

import disarm

ROOT = Path(__file__).resolve().parent.parent
TABLE = ROOT / "src" / "tables" / "data" / "keycap_later_steps.tsv"
FE0E, FE0F, KEYCAP = chr(0xFE0E), chr(0xFE0F), chr(0x20E3)
KEYCAP_BASES = "0123456789#*"
PRESETS = ["canonicalize", "canonicalize_strict", "sort_key", "skeleton_key"]
POLICIES = ["numeric", "tr39", "preserve"]
CASES = [
    (k, name, p, policy) for k, name in enumerate(PRESETS) for p, policy in enumerate(POLICIES)
]
IDS = [f"{name}-{policy}" for _, name, _, policy in CASES]


def fold_bit(k: int, p: int) -> int:
    return 1 << (3 * k + p)


def removal_bit(k: int, p: int) -> int:
    return 1 << (12 + 3 * k + p)


def rows() -> list[tuple[str, int]]:
    out = []
    for line in TABLE.read_text(encoding="utf-8").splitlines():
        if line and not line.startswith("#"):
            cp, bits = line.split("\t")
            out.append((chr(int(cp, 16)), int(bits, 16)))
    return out


ROWS = rows()

_spec = importlib.util.spec_from_file_location(
    "gen_keycap_rows", ROOT / "scripts" / "gen_keycap_later_steps.py"
)
assert _spec is not None and _spec.loader is not None
_gen = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_gen)


def own(name: str, policy: str) -> list[tuple[str, int]]:
    """The rows a preset's step sees as typed. A row keyed by what the step sees of another
    character (`U+044C`, which `sort_key` sees of `U+A69D` under `tr39`) is left to the full
    sweep below."""
    return [(x, b) for x, b in ROWS if _gen.head(name, policy, x) == x]


def kinds(text: str) -> set[str]:
    return set(disarm.inspect_anomalies(text).kinds)


@pytest.mark.parametrize(("k", "name", "p", "policy"), CASES, ids=IDS)
def test_every_fold_row_still_folds(k: int, name: str, p: int, policy: str) -> None:
    f = getattr(disarm, name)
    stale = [
        f"U+{ord(x):04X}"
        for x, b in own(name, policy)
        if b & fold_bit(k, p) and f(x, digit_policy=policy)[-1:] not in set(KEYCAP_BASES)
    ]
    assert not stale, f"{name} ({policy}) no longer folds these into a keycap base: regenerate"


@pytest.mark.parametrize(("p", "policy"), list(enumerate(POLICIES)))
def test_every_removal_row_is_still_removed(p: int, policy: str) -> None:
    def key(t: str) -> str:
        return disarm.sort_key(t, digit_policy=policy)

    stale = [
        f"U+{ord(x):04X}"
        for x, b in own("sort_key", policy)
        if b & removal_bit(2, p) and key("1" + x + "2") != key("12")
    ]
    assert not stale, f"sort_key ({policy}) no longer removes these: regenerate: {stale[:5]}"


@pytest.mark.parametrize(("k", "name", "p", "policy"), CASES, ids=IDS)
@pytest.mark.parametrize("selector", [FE0F, FE0E], ids=["FE0F", "FE0E"])
def test_a_folded_base_makes_the_same_keycap_as_its_fold(
    k: int, name: str, p: int, policy: str, selector: str
) -> None:
    """#1280: f(X sel U+20E3) is f(f(X) sel U+20E3) for every X the preset folds."""

    def f(t: str) -> str:
        return getattr(disarm, name)(t, digit_policy=policy)

    differ = [
        f"U+{ord(x):04X}"
        for x, b in own(name, policy)
        if b & fold_bit(k, p) and f(x + selector + KEYCAP) != f(f(x) + selector + KEYCAP)
    ]
    assert not differ, f"{name} ({policy}): {differ[:8]}"


@pytest.mark.parametrize(("p", "policy"), list(enumerate(POLICIES)))
@pytest.mark.parametrize("where", ["before", "after"])
@pytest.mark.parametrize("selector", [FE0F, FE0E], ids=["FE0F", "FE0E"])
def test_a_sort_key_removal_hides_neither_base_nor_mark(
    p: int, policy: str, where: str, selector: str
) -> None:
    """#1281, in both positions, with either selector, under each digit policy."""

    def key(t: str) -> str:
        return disarm.sort_key(t, digit_policy=policy)

    want = key("1" + selector + KEYCAP)
    differ = []
    for x, b in own("sort_key", policy):
        if not b & removal_bit(2, p):
            continue
        text = "1" + x + selector + KEYCAP if where == "before" else "1" + selector + x + KEYCAP
        if key(text) != want:
            differ.append(f"U+{ord(x):04X}")
    assert not differ, differ[:8]


def test_the_issues_examples() -> None:
    plain = disarm.skeleton_key("1" + FE0F + KEYCAP)
    assert disarm.skeleton_key(chr(0xFF11) + FE0F + KEYCAP) == plain
    assert disarm.canonicalize(chr(0x1A7) + FE0F + KEYCAP) == "2"
    assert disarm.canonicalize(chr(0x1A7) + FE0E + KEYCAP) == "2"
    assert disarm.sort_key(chr(0x660) + FE0F + KEYCAP) == "0"
    assert disarm.sort_key("1" + chr(0x44A) + FE0F + KEYCAP) == "1"
    # Under `preserve`, `canonicalize` keeps `U+0660`, so its keycap is no keycap on a digit.
    preserved = disarm.canonicalize(chr(0x660) + FE0F + KEYCAP, digit_policy="preserve")
    assert preserved == chr(0x660) + KEYCAP
    text = ("1" + chr(0x660) + FE0F + KEYCAP) * 2
    assert not kinds(disarm.canonicalize(text)) - kinds(text)
    # NFKC turns U+A69D into U+044C after the tr39 pre-fold, so the step sees a soft sign that
    # sort_key then removes; typed directly, U+044C is pre-folded to b first.
    for policy in POLICIES:
        want = disarm.sort_key("1" + FE0F + KEYCAP, digit_policy=policy)
        assert disarm.sort_key("1" + chr(0xA69D) + FE0F + KEYCAP, digit_policy=policy) == want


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
def test_the_rule_holds_for_every_scalar() -> None:
    """#1280 and #1281 over every scalar, preset and policy, read from the library and not the
    table (about 30 s of CPU in one process)."""
    failures = []
    for cp in range(0x110000):
        if 0xD800 <= cp <= 0xDFFF:
            continue
        x = chr(cp)
        for name in PRESETS:
            f = getattr(disarm, name)
            for policy in POLICIES:
                out = f(x, digit_policy=policy)
                if x not in KEYCAP_BASES and out[-1:] in set(KEYCAP_BASES):
                    if f(x + FE0F + KEYCAP, digit_policy=policy) != f(
                        out + FE0F + KEYCAP, digit_policy=policy
                    ):
                        failures.append(("fold", name, policy, cp))
                removed = f("1" + x + "2", digit_policy=policy) == f("12", digit_policy=policy)
                kept = disarm.canonicalize(
                    "1" + x + "2", digit_policy=policy
                ) != disarm.canonicalize("12", digit_policy=policy)
                if removed and kept:
                    want = f("1" + FE0F + KEYCAP, digit_policy=policy)
                    before = f("1" + x + FE0F + KEYCAP, digit_policy=policy)
                    after = f("1" + FE0F + x + KEYCAP, digit_policy=policy)
                    if before != want or after != want:
                        failures.append(("remove", name, policy, cp))
    assert not failures, failures[:10]


LANG_KEEPS = [
    ("bg", 0x42A),
    ("bg", 0x44A),
    ("bg", 0x1C86),
    ("ru", 0x42A),
    ("ru", 0x42C),
    ("ru", 0x44A),
    ("ru", 0x44C),
    ("ru", 0x1C86),
    ("uk", 0x42C),
    ("uk", 0x44C),
]


@pytest.mark.parametrize("policy", POLICIES)
@pytest.mark.parametrize("x", [chr(0x30FC), chr(0xFF70)], ids=["U+30FC", "U+FF70"])
def test_a_character_a_language_removes_hides_no_keycap(x: str, policy: str) -> None:
    """#1285: `ja` removes the prolonged sound mark, which the default turns into `-`."""

    def key(t: str) -> str:
        return disarm.sort_key(t, lang="ja", digit_policy=policy)

    for sel in (FE0F, FE0E):
        want = key("1" + sel + KEYCAP)
        assert want == "1"
        assert key("1" + x + sel + KEYCAP) == want
        assert key("1" + sel + x + KEYCAP) == want


@pytest.mark.parametrize(
    ("lang", "cp"), LANG_KEEPS, ids=[f"{lg}-U+{c:04X}" for lg, c in LANG_KEEPS]
)
def test_a_character_a_language_keeps_ends_the_keycap(lang: str, cp: int) -> None:
    """#1285, the mirror: the default removes the sign and the language romanizes it, so the
    key has a letter between the digit and the mark, and the selector goes alone."""

    def key(t: str) -> str:
        return disarm.sort_key(t, lang=lang)

    x = chr(cp)
    assert key("1" + x + "2") != key("12")
    for sel in (FE0F, FE0E):
        assert key("1" + x + sel + KEYCAP) == key("1" + x + KEYCAP)
        assert key("1" + sel + x + KEYCAP) == key("1" + x + KEYCAP)


def test_what_a_language_leaves_alone() -> None:
    # No language: the default keeps the mark on `-`.
    assert disarm.sort_key("1" + chr(0x30FC) + FE0F + KEYCAP) == "1-" + KEYCAP
    assert disarm.sort_key("a" + FE0F + KEYCAP, lang="ja") == "a" + KEYCAP
    assert disarm.sort_key("1" + chr(0x30FC) + "2", lang="ja") == "12"
    # A language without a row for the character leaves the table to decide.
    assert disarm.sort_key("1" + chr(0x44A) + FE0F + KEYCAP, lang="ja") == "1"
    assert disarm.sort_key(chr(0x660) + FE0F + KEYCAP, lang="ru") == "0"


def test_the_language_sweep_reads_the_scalars_once_per_process(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """#1285 review: the scan of every scalar and its default romanization are the same for
    every language. Recomputed per language, `--check` repeated them 83 times; a worker now
    computes them once for all the languages it sweeps."""
    monkeypatch.syspath_prepend(str(ROOT / "scripts"))
    import gen_keycap_later_steps as gen

    calls = []

    def seen() -> list[tuple[str, str]]:
        calls.append(1)
        return [(chr(0x30FC), chr(0x30FC)), (chr(0x44A), chr(0x44A))]

    monkeypatch.setattr(gen, "_seen", seen)
    gen._language_base.cache_clear()
    try:
        for lang in ("ja", "ru", "bg"):
            assert gen.lang_failures(lang) == {name: [] for name in gen.LANG_CHECKS}
    finally:
        gen._language_base.cache_clear()
    assert len(calls) == 1


@pytest.mark.formal
def test_every_language_keeps_the_rule(monkeypatch: pytest.MonkeyPatch) -> None:
    """The language sweep the generator's `--check` runs in CI: every scalar each language in
    `list_langs()` romanizes differently, through `LANG_CHECKS`."""
    monkeypatch.syspath_prepend(str(ROOT / "scripts"))
    import gen_keycap_later_steps as gen

    assert gen.lang_report() == {}


@pytest.mark.formal
def test_the_table_is_complete(monkeypatch: pytest.MonkeyPatch) -> None:
    """Every scalar through four presets under three policies, as the generator's `--check`
    does in CI (about 30 s of CPU across processes)."""
    # Imported by its own name, so the generator's process pool can import it in a worker.
    monkeypatch.syspath_prepend(str(ROOT / "scripts"))
    import gen_keycap_later_steps as gen

    assert gen.compute() == [(ord(x), b) for x, b in ROWS]
