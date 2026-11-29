"""BS and DEL resolve as a terminal draws them, and the reader decides the model (#1252).

`resolve_deletions` erased the cell before the cursor for BS and DEL. No display erases on
DEL, and a terminal's BS only moves the cursor, so the erase removed text every reader sees:
`llm_guardrail` turned `do not` + 3 DEL + ` delete the log` into `do delete the log`.

The resolver now follows a terminal's output. DEL changes nothing. BS moves the cursor back
one cell, and only the next character that takes a cell overwrites the cell under it. A
control no display draws takes no cell, and TAB moves to the end of the line. The key
surfaces keep that model, because their purpose is that an attack string and the clean string
compare equal. `llm_guardrail` and `rag_ingest` return text a person reviews in a browser or a
chat window, where BS draws nothing, so they no longer resolve: the BS is removed and nothing
is overwritten.

These are the acceptance criteria of #1252, one test per block of the issue.
"""

from __future__ import annotations

import unicodedata

import pytest

import disarm

BS, DEL, NUL, BEL, TAB, CR = "\x08", "\x7f", "\x00", "\x07", "\t", "\r"
c = disarm.canonicalize
guard = disarm.get_pipeline("llm_guardrail")
rag = disarm.get_pipeline("rag_ingest")
ATTACK = "".join(ch + "X" + BS for ch in "paypal")


def reason(text: str) -> str:
    report = disarm.inspect_anomalies(text)
    assert report.reason is not None, ascii(text)
    return report.reason


# ── DEL erases nothing ────────────────────────────────────────────────────────


def test_del_erases_nothing_on_a_key_surface() -> None:
    assert c("do not" + DEL * 3 + " delete the log") == "do not delete the log"
    assert c("transfer $100" + DEL * 2 + " to bob") == "transfer $100 to bob"


def test_del_erases_nothing_in_the_guardrail() -> None:
    assert guard("do not" + DEL * 3 + " delete the log") == "do not delete the log"


# ── BS moves the cursor and erases nothing on its own (rules 1 and 2) ────────


def test_a_backspace_that_nothing_overwrites_keeps_the_cell() -> None:
    assert c("abc" + BS) == "abc"
    assert c("abc" + BS * 2 + "X") == "aXc"
    assert c(ATTACK) == "paypalX"


def test_what_937_is_for_still_resolves() -> None:
    assert c("c" + BS + "c") == "c"
    assert c("_" + BS + "c") == "c"
    assert c(ATTACK + " login") == "paypal login"
    assert c("do not" + BS * 3 + " delete the log") == "do delete the log"


def test_surfaces_that_only_strip_are_unchanged() -> None:
    assert disarm.strip_format("do not" + DEL * 3 + " delete the log") == "do not delete the log"


# ── Rule 3: a control no display draws is not an eraser ──────────────────────


@pytest.mark.parametrize(
    "ctl", [NUL, BEL, "\x1b", "\x1c", "\x1d", "\x1e", "\x1f", "\x9b", "\u1160"], ids=ascii
)
def test_a_control_after_a_backspace_overwrites_nothing(ctl: str) -> None:
    """The control joins the line's last cell, so the `c` survives and the control does
    not split the word. `U+001C`-`U+001F` and `U+1160` are whitespace to `canonicalize`:
    joined to the cell before the cursor they gave `ab c` (review on #1262)."""
    assert disarm.TextPipeline(resolve_deletions=True)("abc" + BS + ctl) == "abc" + ctl
    assert c("abc" + BS + ctl) == c("abc")
    # The cursor did not move, so what follows still overwrites as on a terminal.
    assert c("abc" + BS + ctl + "def") == c("abdef")


def test_two_nuls_after_two_backspaces_keep_the_amount() -> None:
    assert c("transfer $100" + BS * 2 + NUL * 2) == c("transfer $100")


def test_a_nul_after_a_carriage_return_keeps_the_line() -> None:
    """A `NUL` draws nothing, so it neither takes the `a`'s cell nor decides how the `CR`
    reads: `abc` + `CR` + `NUL` ends its text as `abc` + `CR` does (review on #1262)."""
    cr = disarm.TextPipeline(resolve_deletions=True, resolve_cr=True)
    assert cr("abc" + CR + NUL) == "abc" + CR + NUL  # was "bc", then NUL + "abc"
    assert cr("abc" + CR) == "abc" + CR
    assert cr("abc" + CR + NUL + "\n") == "abc" + CR + NUL + "\n"
    assert cr("abc" + CR + NUL + "X") == "Xbc" + NUL


# ── Characters that take no cell ──────────────────────────────────────────────


@pytest.mark.parametrize(
    ("text", "clean"),
    [
        ("transfer $100" + BS * 2 + "\u206a" * 2, "transfer $100"),
        ("do not" + BS * 3 + "\u206a" * 3, "do not"),
        ("abc" + BS + "\ufff9", "abc"),
        ("abc" + BS + "\u00ad", "abc"),
        ("abc" + BS + "\ufdd0", "abc"),
        ("abc" + BS + "\U0010ffff", "abc"),
    ],
    ids=ascii,
)
def test_an_invisible_format_character_or_noncharacter_overwrites_nothing(
    text: str, clean: str
) -> None:
    """As cells they overwrote one and were stripped later, which brought the erase back
    under another code point: the first row came out `transfer $1` (review on #1262).
    `U+00AD` and the noncharacters are drawn by some terminals and not others, so the
    model keeps the cell they would overwrite."""
    assert c(text) == c(clean)


#: Characters a terminal draws as a blank cell, so after a `BS` they overwrite the cell,
#: as on the screen: the spaces, the private-use characters, the Hangul fillers that take
#: a cell, and the blank Braille pattern.
def drawn_blank(ch: str) -> bool:
    return unicodedata.category(ch) in ("Zs", "Co") or ch in "\u115f\u3164\uffa0\u2800"


def test_a_character_that_vanishes_overwrites_nothing_unless_a_terminal_draws_it() -> None:
    """Over every scalar value: when `x` leaves no trace on the surface (`ab` + `x` keys as
    `ab`) and a terminal draws nothing for it, `abc` + `BS` + `x` keys as `abc`. The drawn
    blanks are the other half: they overwrite the `c`, as a terminal does (review on
    #1262). Before the review, 76 code points broke the first half."""
    ab, abc = c("ab"), c("abc")
    erased, blanks = set(), set()
    for cp in range(0x110000):
        if 0xD800 <= cp <= 0xDFFF:
            continue
        x = chr(cp)
        if c("ab" + x) != ab:
            continue
        if drawn_blank(x):
            blanks.add(cp)
        if c("abc" + BS + x) != abc:
            erased.add(cp)
    assert erased == blanks, sorted(f"U+{cp:04X}" for cp in erased ^ blanks)[:20]


# ── Rule 4: TAB overwrites nothing ────────────────────────────────────────────


def test_a_tab_after_a_backspace_overwrites_nothing() -> None:
    assert c("abc" + BS + TAB + "x") == c("abc" + TAB + "x")


# ── Rule 5: what a terminal overwrites is still overwritten ──────────────────


def test_a_space_and_letters_overwrite_as_on_a_terminal() -> None:
    assert c("abc" + BS + " d") == c("ab d")
    assert c("pXY" + BS * 2 + "ay") == c("pay")


# ── The two profiles return what a browser reader saw ────────────────────────


@pytest.mark.parametrize("profile", ["llm_guardrail", "rag_ingest"])
def test_the_profiles_remove_backspaces_and_overwrite_nothing(profile: str) -> None:
    p = disarm.get_pipeline(profile)
    assert p("do not" + BS * 3 + " delete the log") == p("do not delete the log")
    assert p("transfer $100" + BS * 2 + " to bob") == p("transfer $100 to bob")
    assert p("abc" + BS) == p("abc")
    assert "resolve_deletions" not in [name for name, _ in p.steps]


def test_the_stated_cost_the_boucher_construction_is_reported_there() -> None:
    assert guard(ATTACK) != guard("paypal")
    assert disarm.has_anomalies(ATTACK)
    assert c(ATTACK + " login") == c("paypal login")  # the key surfaces still resolve it


def test_a_terminal_reader_composes_the_resolver_before_the_profile() -> None:
    resolver = disarm.TextPipeline(resolve_deletions=True)
    for p in (guard, rag):
        assert p(resolver(ATTACK + " login")) == p("paypal login")


# ── The detector ──────────────────────────────────────────────────────────────


def test_the_detector_still_reports_both() -> None:
    for text in ("pX" + BS + "ay", "pX" + DEL + "ay", "abc" + BS):
        assert disarm.has_anomalies(text), ascii(text)


def test_a_backspace_that_nothing_overwrites_names_no_character() -> None:
    assert not any(w in reason("abc" + BS) for w in ("erase", "overwrit"))


def test_a_backspace_names_the_character_it_lets_be_overwritten() -> None:
    assert "overwrit" in reason("pX" + BS + "ay")
    assert "'X'" in reason("pX" + BS + "ay")
    assert "erase" not in reason("pX" + BS + "ay")


def test_a_delete_names_no_character() -> None:
    assert not any(w in reason("pX" + DEL + "ay") for w in ("erase", "overwrit", "'X'"))


# ── Fixed points ──────────────────────────────────────────────────────────────


@pytest.mark.parametrize(
    "text",
    [
        ATTACK,
        ATTACK + " login",
        "abc" + BS * 2 + "X",
        "do not" + DEL * 3 + " x",
        "abc" + BS + NUL,
        "abc" + BS + TAB + "x",
        "do not" + BS * 3 + " delete the log",
    ],
    ids=ascii,
)
def test_fixed_points_hold(text: str) -> None:
    for f in (c, disarm.search_key, disarm.skeleton_key, guard, rag):
        assert f(f(text)) == f(text)
