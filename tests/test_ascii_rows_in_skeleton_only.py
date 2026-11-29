"""`"`, the backtick and `|` fold in `skeleton_key` only (#1236).

TR39 lists three printable ASCII sources the latin table used to carry: `"` to `''`, the
backtick to `'`, and `|` to `l`. Every text surface applied them, so 0 of the 13 pure-ASCII
JSON files in this repository parsed after `canonicalize`, and `llm_guardrail` turned
`<|im_end|>` into `<lim_endl>`.

UTS #39 section 6.1 says a skeleton "should definitely not be used as a normalization", and
the project already held that line for every other ASCII row: `prototype_fold_into` keeps
TR39's `I`/`l`/`1` and `O`/`0` merges for `skeleton_key` alone, and `m` to `rn` is in no
table. The three rows now live there too. Their non-ASCII members keep their prototypes.
"""

from __future__ import annotations

import json
import subprocess
from collections.abc import Callable
from pathlib import Path

import pytest

import disarm
from disarm import get_pipeline

ROOT = Path(__file__).resolve().parent.parent
J = '{"q": "a | b"}'

TEXT_SURFACES: dict[str, Callable[[str], str]] = {
    "canonicalize": disarm.canonicalize,
    "canonicalize_strict": disarm.canonicalize_strict,
    "strip_obfuscation": disarm.strip_obfuscation,
    "normalize_confusables": disarm.normalize_confusables,
    "catalog_key": disarm.catalog_key,
    "llm_guardrail": get_pipeline("llm_guardrail"),
    "normalize_web_input": get_pipeline("normalize_web_input"),
    "search_key(tr39)": lambda t: disarm.search_key(t, digit_policy="tr39"),
}


@pytest.mark.parametrize("name", sorted(TEXT_SURFACES))
def test_text_surfaces_leave_the_three_alone(name: str) -> None:
    assert TEXT_SURFACES[name](J) == J


def test_a_pipe_delimiter_passes_the_guardrail_unchanged() -> None:
    # #742 recorded the split as chosen; the fold was never a delimiter control.
    assert get_pipeline("llm_guardrail")("<|im_end|>") == "<|im_end|>"


@pytest.mark.parametrize("c", ['"', "`", "|"], ids=ascii)
def test_no_text_surface_rewrites_the_character_alone(c: str) -> None:
    for name, f in TEXT_SURFACES.items():
        assert f(f"a{c}b") == f"a{c}b", name


@pytest.mark.parametrize("policy", ["numeric", "tr39", "preserve"])
def test_the_confusable_fold_leaves_every_ascii_character_alone(policy: str) -> None:
    # Every ASCII row is out of the latin table, so no pure-ASCII text can move.
    changed = [
        ascii(s)
        for c in map(chr, range(0x80))
        for s in (c, f"x{c}y", c * 3)
        if disarm.normalize_confusables(s, digit_policy=policy) != s
    ]
    assert changed == []


#: Every text surface and every profile. `skeleton_key` is the one place the three fold.
EVERY_TEXT_SURFACE: dict[str, Callable[[str], str]] = {
    **TEXT_SURFACES,
    "search_key": disarm.search_key,
    "sort_key": disarm.sort_key,
    "fold_case": disarm.fold_case,
    **{f"profile:{p}": get_pipeline(p) for p in disarm.list_profiles()},
}


def _what_may_happen(c: str) -> set[str]:
    """The only things a text surface may do to ASCII `c` between two letters: keep it,
    fold its case, delete it as a control, fold it to a space as whitespace, or, for `BS`
    and `DEL`, erase the cell before it (#937)."""
    allowed = {f"a{c}b", f"a{c.lower()}b"}
    if c.isspace() or c in "\x1c\x1d\x1e\x1f":
        allowed |= {"a b", "ab"}
    elif not c.isprintable():
        allowed.add("ab")
    if c in "\b\x7f":
        allowed.add("b")
    return allowed


@pytest.mark.parametrize("name", sorted(EVERY_TEXT_SURFACE))
def test_no_text_surface_folds_any_ascii_character(name: str) -> None:
    """All 128 ASCII code points, on every text surface and profile. A confusable fold,
    or any other rewrite, of one ASCII character into another fails this."""
    f = EVERY_TEXT_SURFACE[name]
    folded = {
        ascii(c): ascii(f(f"a{c}b"))
        for c in map(chr, range(0x80))
        if f(f"a{c}b") not in _what_may_happen(c)
    }
    assert folded == {}
    # Printable ASCII other than letters is never touched at all.
    for c in map(chr, range(0x21, 0x7F)):
        if not c.isalpha():
            assert f(f"a{c}b") == f"a{c}b", ascii(c)


def test_skeleton_key_keeps_all_three_rows() -> None:
    assert disarm.skeleton_key(J) == "{''q'': ''a l b''}"
    assert disarm.skeleton_key("paypa|") == disarm.skeleton_key("paypal")
    assert disarm.skeleton_key("`x`") == "'x'"


@pytest.mark.parametrize(
    ("cp", "want"),
    [(0x01C0, "l"), (0x2223, "l"), (0x2033, "''"), (0x05F4, "''"), (0x02CB, "'")],
    ids=lambda v: f"U+{v:04X}" if isinstance(v, int) else ascii(v),
)
def test_non_ascii_members_keep_their_tr39_prototypes(cp: int, want: str) -> None:
    assert disarm.canonicalize(chr(cp)) == want
    assert disarm.skeleton_key(chr(cp)) == disarm.skeleton_key(want)


def test_a_canonical_equivalent_of_the_backtick_folds_as_the_backtick() -> None:
    """U+1FEF GREEK VARIA is U+0060 under NFD. While the backtick folded to `'`, so did it;
    with the backtick's row gone, a row for U+1FEF would give two canonically equivalent
    spellings two answers."""
    varia = chr(0x1FEF)
    assert disarm.normalize(varia, form="NFD") == "`"
    assert disarm.normalize_confusables(varia) == disarm.normalize_confusables("`") == "`"
    assert disarm.normalize_confusables(varia + "́") == "`́"
    assert disarm.skeleton_key(varia) == disarm.skeleton_key("`") == "'"


def test_every_source_canonically_equivalent_to_ascii_folds_as_its_equivalent() -> None:
    """The same rule for the whole space, so a future row cannot reopen it."""
    split = {
        f"U+{cp:04X}"
        for cp in range(0x80, 0x110000)
        if not 0xD800 <= cp <= 0xDFFF
        and len(nfd := disarm.normalize(chr(cp), form="NFD")) == 1
        and nfd.isascii()
        and disarm.normalize_confusables(chr(cp)) != disarm.normalize_confusables(nfd)
    }
    assert split == set()


@pytest.mark.parametrize(
    ("cp", "want"),
    [(0xFF5C, "|"), (0xFF02, '"'), (0xFF40, "`")],
    ids=lambda v: f"U+{v:04X}" if isinstance(v, int) else ascii(v),
)
def test_fullwidth_forms_key_as_their_nfkc_ascii(cp: int, want: str) -> None:
    assert disarm.canonicalize(chr(cp)) == want
    # The skeleton still collides them with what the ASCII character folds to.
    assert disarm.skeleton_key(chr(cp)) == disarm.skeleton_key(want)


def test_non_latin_targets_are_unchanged() -> None:
    assert disarm.normalize_confusables("a|b", target_script="cyrillic") == "".join(
        map(chr, (0x0430, 0x04CF, 0x044C))
    )


def test_the_residue_names_the_three() -> None:
    assert sorted(c for c in disarm.unmapped_confusables() if c.isascii()) == [
        '"',
        "%",
        "0",
        "1",
        "I",
        "`",
        "m",
        "|",
    ]


@pytest.mark.parametrize(
    "s", [J, "<|im_end|>", chr(0xFF5C), chr(0xFF02), chr(0xFF40), 'say "hi" | `x`'], ids=ascii
)
def test_fixed_points_hold(s: str) -> None:
    for f in (disarm.canonicalize, disarm.skeleton_key, disarm.catalog_key):
        assert f(f(s)) == f(s)


def test_the_key_schema_moved() -> None:
    # 14 is #1236's bump; a later key change moves the counter further.
    assert disarm.KEY_SCHEMA_VERSION >= 14


def _tracked(suffix: str) -> list[Path]:
    out = subprocess.run(
        ["git", "--no-optional-locks", "-C", str(ROOT), "ls-files", f"*{suffix}"],
        capture_output=True,
        text=True,
        check=False,
    )
    if out.returncode != 0:
        pytest.skip("not a git checkout")
    return [ROOT / f for f in out.stdout.split()]


@pytest.mark.parametrize("name", ["canonicalize", "strip_obfuscation", "normalize_confusables"])
def test_every_pure_ascii_json_file_still_parses(name: str) -> None:
    """The issue's measurement: 0 of 13 parsed after each of these before the change."""
    docs = []
    for path in _tracked(".json"):
        text = path.read_text(encoding="utf-8", errors="replace")
        if text.isascii():
            try:
                json.loads(text)
            except ValueError:
                continue
            docs.append((path.name, text))
    assert len(docs) >= 10, "the corpus the issue measured has gone"
    f = getattr(disarm, name)
    broken = []
    for file, text in docs:
        try:
            json.loads(f(text))
        except ValueError:
            broken.append(file)
    assert broken == []
