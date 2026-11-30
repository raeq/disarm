"""Tests for terminal column width: terminal_width / grapheme_width (#224).

Golden vectors and the I_w1–I_w5 invariants run in CI; the property sweep is
Hypothesis (tier 2) and the differential against ``wcwidth`` is formal (tier 3).
"""

from __future__ import annotations

import unicodedata
from pathlib import Path

import pytest
from hypothesis import assume, given
from hypothesis import strategies as st

from disarm import grapheme_len, grapheme_width, normalize, terminal_width

# --- Golden vectors (A2–A6) -------------------------------------------------


@pytest.mark.parametrize(
    "text,width",
    [
        ("", 0),
        ("hello", 5),
        ("世", 2),  # CJK wide
        ("世界", 4),
        ("한", 2),  # composed Hangul syllable
        ("Ａ", 2),  # U+FF21 fullwidth
        ("ｱ", 1),  # U+FF71 halfwidth katakana
        ("café", 4),  # NFC
        ("café", 4),  # NFD (combining acute is 0)
        ("́", 0),  # lone combining mark (I_w5)
        ("😀", 2),  # Emoji_Presentation
        ("☺️", 2),  # VS16 → emoji
        ("\u00a9\ufe0f", 2),  # VS16 on an Emoji=Yes, text-default base
        ("\u2605\ufe0f", 1),  # VS16 on Extended_Pictographic alone: no emoji presentation (#992)
        ("☺︎", 1),  # VS15 → text presentation
        ("🇫🇷", 2),  # regional-indicator flag
        ("1️⃣", 2),  # keycap
        ("👨‍👩‍👧‍👦", 2),  # ZWJ family
        ("\t", 0),  # tab not expanded (A5)
        ("\u200b", 0),  # ZWSP
        ("a\x00b", 2),  # NUL is 0
    ],
)
def test_golden(text: str, width: int) -> None:
    assert terminal_width(text) == width


def test_grapheme_width_basics() -> None:
    assert grapheme_width("A") == 1
    assert grapheme_width("世") == 2
    assert grapheme_width("👨‍👩‍👧‍👦") == 2


def test_ambiguous_policy() -> None:
    # U+00A1 is East Asian Ambiguous: narrow by default, wide on request (A3).
    assert terminal_width("¡") == 1
    assert terminal_width("¡", ambiguous_wide=True) == 2
    assert grapheme_width("¡", ambiguous_wide=True) == 2


# --- A cluster led by a zero-width scalar is measured composed (#1259) -------

#: Each decomposes to a sign of no width followed by another, so measured by its first
#: scalar it took a column composed and none decomposed.
SPLIT_VOWEL_SIGNS = (0xCC0, 0xCC7, 0xCC8, 0xCCA, 0xCCB, 0x1B3B, 0x1B3D, 0x1B43)


def _spellings(s: str) -> set[str]:
    # disarm's own normalizer, not `unicodedata`: the host's UCD can differ from the core's.
    return {s, normalize(s, form="NFC"), normalize(s, form="NFD")}


@pytest.mark.parametrize("cp", SPLIT_VOWEL_SIGNS, ids=lambda cp: f"U+{cp:04X}")
@pytest.mark.parametrize("ambiguous_wide", [False, True])
def test_a_vowel_sign_measures_one_column_in_every_spelling(cp: int, ambiguous_wide: bool) -> None:
    spellings = _spellings(chr(cp))
    assert len(spellings) == 2
    assert {terminal_width(s, ambiguous_wide=ambiguous_wide) for s in spellings} == {1}
    assert {grapheme_width(s, ambiguous_wide=ambiguous_wide) for s in spellings} == {1}


@pytest.mark.parametrize(
    "text,width",
    [
        # Intermediate spellings: U+0CCA + U+0CD5 is canonically U+0CCB, and
        # U+0CC6 + U+0CD5 + U+0CC2 composes to U+0CC7 + U+0CC2.
        (chr(0xCCA) + chr(0xCD5), 1),
        (chr(0xCC6) + chr(0xCD5) + chr(0xCC2), 1),
        # W1 skips a zero-width Prepend, then the rest is composed.
        (chr(0x600) + chr(0xCBF) + chr(0xCD5), 1),
        # Composed, this one still starts with a mark, so it draws nothing in any spelling.
        (chr(0x301) + chr(0xCBF) + chr(0xCD5), 0),
        # Nothing composes, so a mark-led cluster stays 0 (I_w5).
        (chr(0x941) + chr(0x93E), 0),
    ],
    ids=ascii,
)
def test_a_mark_led_cluster_measures_as_its_composed_spelling(text: str, width: int) -> None:
    assert {terminal_width(s) for s in _spellings(text)} == {width}


def test_every_scalar_measures_as_its_canonical_spellings() -> None:
    split = []
    for cp in range(0x110000):
        if 0xD800 <= cp <= 0xDFFF:
            continue
        spellings = _spellings(chr(cp))
        if len(spellings) > 1 and len({terminal_width(s) for s in spellings}) > 1:
            split.append(f"U+{cp:04X}")
    assert split == []


# --- Invariants I_w1–I_w5 ---------------------------------------------------


@pytest.mark.parametrize("s", ["", "hello world", "a-b_c.123!"])
def test_iw1_ascii_equals_len(s: str) -> None:
    assert terminal_width(s) == len(s.encode("ascii"))


def test_iw5_zero_width_clusters() -> None:
    assert grapheme_width("́") == 0  # combining
    assert grapheme_width("\u200d") == 0  # ZWJ
    assert grapheme_width("️") == 0  # lone VS16


@given(st.text(max_size=200))
def test_iw2_bounds(s: str) -> None:
    assert 0 <= terminal_width(s) <= 2 * grapheme_len(s)


@given(st.text(max_size=100), st.text(max_size=100))
def test_iw3_additivity_across_space(a: str, b: str) -> None:
    """I_w3: width is additive across an inserted space — *when that space
    forms its own grapheme cluster*.

    A space does **not** unconditionally create a cluster boundary on its
    right. By UAX #29 (GB9/GB9a) a leading ``Extend`` / ``ZWJ`` /
    ``SpacingMark`` scalar at the start of ``b`` attaches *leftward* across
    the space, merging ``" " + b[0]`` into one cluster. The canonical case is
    a lone Fitzpatrick modifier (U+1F3FB, GCB=Extend): ``" 🏻"`` is a single
    cluster of width 1 (space base + zero-width extender), whereas ``"🏻"``
    alone is width 2 (its base has Emoji_Presentation). So additivity cannot
    hold there — and that is grapheme-cluster-accurate, not a width bug
    (see issue #279 and docs/limitations.md).

    The honest precondition is therefore that inserting the space genuinely
    splits into independent clusters, i.e. segmentation is itself additive:
    ``grapheme_len(joined) == grapheme_len(a) + 1 + grapheme_len(b)``. Under
    that precondition — and only then — width additivity holds. (We gate on a
    segmentation fact, not on ``terminal_width`` itself, so this stays a
    genuine conditional invariant rather than a tautology.)
    """
    joined = f"{a} {b}"
    # Discard (don't vacuously pass) examples where the inserted space merged
    # into a neighbouring cluster — a leading Extend/ZWJ/SpacingMark in b. Using
    # assume() lets Hypothesis keep generating satisfying inputs instead of
    # spending budget on cases the invariant does not cover.
    assume(grapheme_len(joined) == grapheme_len(a) + 1 + grapheme_len(b))
    assert terminal_width(joined) == terminal_width(a) + 1 + terminal_width(b)


def test_iw3_leading_extend_absorbs_space() -> None:
    """Regression for #279: a part beginning with a grapheme-Extend scalar
    absorbs the inserted space into its cluster, so width is *not* additive.

    This pins the precondition boundary of I_w3 with the exact falsifying
    example from the issue: the naive additive identity fails, yet each side is
    individually grapheme-cluster-accurate.
    """
    fitzpatrick = "\U0001f3fb"  # EMOJI MODIFIER FITZPATRICK TYPE-1-2 (GCB=Extend)
    joined = f" {fitzpatrick}"
    # The space and the modifier form ONE cluster (UAX #29 GB9).
    assert grapheme_len(joined) == 1
    assert terminal_width(joined) == 1  # space base (1) + zero-width extender (0)
    # Whereas the modifier alone is its own cluster, width 2 (Emoji_Presentation).
    assert terminal_width(fitzpatrick) == 2
    # Hence the naive additive identity does NOT hold across the space here:
    assert terminal_width(joined) != terminal_width("") + 1 + terminal_width(fitzpatrick)


@given(st.text(max_size=200))
def test_iw4_determinism(s: str) -> None:
    assert terminal_width(s) == terminal_width(s)


# --- Differential vs wcwidth (independent oracle), classified by UCD --------


def _load_emoji_presentation() -> set[int]:
    """Emoji_Presentation code points, from the committed generated table."""
    path = (
        Path(__file__).resolve().parents[1] / "src" / "tables" / "data" / "emoji_presentation.tsv"
    )
    cps: set[int] = set()
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        start, end = (int(x, 16) for x in line.split("\t"))
        cps.update(range(start, end + 1))
    return cps


@pytest.mark.formal
def test_differential_vs_wcwidth() -> None:
    """Every divergence from wcwidth must be explained by a UCD property.

    wcwidth is an independent value oracle; unicodedata classifies whether a
    divergence is one of disarm's documented policies — controls/format
    zeroed (A4/A5), emoji-presented widened (A6), isolated spacing marks kept
    narrow (A4), or disarm following UCD East Asian Width where wcwidth's own
    table over-widens a symbol. Anything else is a real bug.
    """
    wcwidth = pytest.importorskip("wcwidth").wcwidth
    # Default_Ignorable_Code_Point from the authoritative UCD (independent of
    # disarm's own generated table) so a wrongly-zeroed printable char is caught.
    from scripts.gen_width_data import _fetch, _parse_property

    dcp = _fetch("DerivedCoreProperties.txt")
    default_ignorable = _parse_property(dcp, "Default_Ignorable_Code_Point")
    grapheme_extend = _parse_property(dcp, "Grapheme_Extend")
    zero_props = default_ignorable | grapheme_extend
    emoji_pres = _load_emoji_presentation()
    undocumented: list[tuple[str, int, int, str, str]] = []
    for cp in range(0x110000):
        if 0xD800 <= cp <= 0xDFFF:
            continue
        c = chr(cp)
        tw = grapheme_width(c)
        ww = wcwidth(c)
        if tw == ww:
            continue
        cat = unicodedata.category(c)
        eaw = unicodedata.east_asian_width(c)
        allowed = (
            # A4/A5: only documented zero-width classes may be 0 — controls (Cc),
            # format (Cf), combining marks (Mn/Me), conjoining Hangul Jamo, and
            # default-ignorable code points. A printable char reported 0 is a bug.
            (
                tw == 0
                and (cat in ("Cc", "Cf", "Mn", "Me") or 0x1160 <= cp <= 0x11FF or cp in zero_props)
            )
            or (cp in emoji_pres and tw == 2)  # A6: emoji presentation widened
            or cat == "Mc"  # A4: spacing marks not zeroed (width follows EAW)
            or (eaw not in ("W", "F") and tw == 1)  # follow UCD EAW; wcwidth over-wide
        )
        if not allowed:
            undocumented.append((hex(cp), tw, ww, cat, eaw))
    assert not undocumented, (
        f"{len(undocumented)} undocumented width divergences from wcwidth: {undocumented[:20]}"
    )
