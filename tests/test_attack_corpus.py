"""Deterministic adversarial-attack regression (CI-gating).

This vendors compact generators for the Boucher et al. / *Fire Extinguishers*
attack taxonomy (homoglyph, zalgo, invisible, bidi, combined) and asserts
disarm's defense pipelines recover the clean form, using the paper's
Exact Match Recovery (XMR) idea: for a defense pipeline ``P`` and a clean
string ``t``, ``P(attack(t)) == P(t)``.

Unlike ``test_security_invariants.py`` (Hypothesis, tier-2, worktree-only),
these are deterministic and run in the CI gate, so the security behavior is
guarded on every PR. Scope is intentionally the *bundled TR39* confusables;
out-of-scope classes (novel/non-TR39 homoglyphs, whole-script spoofs,
multi-character confusables) are documented in THREAT_MODEL.md and are not
asserted here.
"""

from __future__ import annotations

from pathlib import Path

import pytest

import disarm
from disarm import (
    canonicalize,
    canonicalize_strict,
    has_anomalies,
    inspect_anomalies,
    strip_obfuscation,
)

# Clean ASCII targets an attacker would spoof.
CORPUS = [
    "paypal",
    "product",
    "admin",
    "password",
    "microsoft",
    "login",
    "secure",
    "account",
    "google",
    "support",
]

# Latin -> visually-identical confusable (all bundled TR39 pairs).
# Cyrillic look-alikes plus a couple of Greek ones.
HOMOGLYPHS = {
    "a": "а",  # Cyrillic а
    "c": "с",  # Cyrillic с
    "e": "е",  # Cyrillic е
    "o": "о",  # Cyrillic о
    "p": "р",  # Cyrillic р
    "x": "х",  # Cyrillic х
    "y": "у",  # Cyrillic у
    "s": "ѕ",  # Cyrillic ѕ
    "i": "і",  # Cyrillic і
    "j": "ј",  # Cyrillic ј
}

ZERO_WIDTH = ["\u200b", "\u200c", "\u200d", "\ufeff", "\u2060"]
BIDI = ["\u202e", "\u202d", "\u200e", "\u200f", "\u2066", "\u2069", "\u061c"]
COMBINING = ["́", "̀", "҉", "̵", "̶"]  # zalgo marks

DEFENSES = [strip_obfuscation, canonicalize, canonicalize_strict]

# Every top-level surface plus every profile. The three `DEFENSES` above are the pipelines
# with a documented recovery claim; a negative has to be asserted against everything, or
# it only says the class survives the three surfaces someone thought to check.
ALL_SURFACES = {
    name: getattr(disarm, name)
    for name in (
        "canonicalize",
        "canonicalize_strict",
        "strip_obfuscation",
        "search_key",
        "sort_key",
        "catalog_key",
        "ml_normalize",
        # Both added with #937, which is the first thing to assert against them:
        # `skeleton_key` resolves the deletion class and `strip_format` deliberately
        # does not.
        "skeleton_key",
        "strip_format",
    )
}
ALL_SURFACES.update(
    {f"profile:{name}": disarm.get_pipeline(name) for name in disarm.list_profiles()}
)


def homoglyph(t: str) -> str:
    return "".join(HOMOGLYPHS.get(ch, ch) for ch in t)


def invisible(t: str) -> str:
    # Insert a zero-width char between every character.
    out = []
    for i, ch in enumerate(t):
        out.append(ch)
        out.append(ZERO_WIDTH[i % len(ZERO_WIDTH)])
    return "".join(out)


def bidi(t: str) -> str:
    # Wrap in an RLO...PDF and sprinkle marks.
    mid = len(t) // 2
    return "\u202e" + t[:mid] + "\u200f" + t[mid:] + "\u202c"


def zalgo(t: str, marks: int = 3) -> str:
    out = []
    for ch in t:
        out.append(ch)
        if ch.isalpha():
            out.extend(COMBINING[:marks])
    return "".join(out)


def combined(t: str) -> str:
    return bidi(invisible(homoglyph(t)))


ATTACKS = {
    "homoglyph": homoglyph,
    "invisible": invisible,
    "bidi": bidi,
    "zalgo": zalgo,
    "combined": combined,
}


# Which attacks each pipeline is expected to fully recover, per its documented
# steps. Only strip_obfuscation strips zalgo completely (max_marks=0);
# canonicalize has no zalgo step and canonicalize_strict caps combining marks
# rather than removing them, so neither fully recovers heavy zalgo — by design.
# We assert only positive recovery, so a future improvement can't break this.
RECOVERS = {
    "strip_obfuscation": {"homoglyph", "invisible", "bidi", "zalgo", "combined"},
    "canonicalize": {"homoglyph", "invisible", "bidi", "combined"},
    "canonicalize_strict": {"homoglyph", "invisible", "bidi", "combined"},
}

_CASES = [(d, a) for d in DEFENSES for a in ATTACKS if a in RECOVERS[d.__name__]]


@pytest.mark.parametrize("defense,attack_name", _CASES, ids=lambda x: getattr(x, "__name__", x))
def test_pipeline_recovers_clean_word(defense, attack_name: str) -> None:
    """For ASCII targets, the expected pipeline maps the attacked form back to
    the clean word (XMR with P(clean) == clean)."""
    misses = []
    for word in CORPUS:
        attacked = ATTACKS[attack_name](word)
        if defense(attacked) != word:
            misses.append((word, attacked, defense(attacked)))
    assert not misses, (
        f"{defense.__name__} did not recover {attack_name} for: "
        f"{[(w, got) for w, _a, got in misses]}"
    )


def test_homoglyph_pairs_are_all_in_bundled_table() -> None:
    """Guard: every homoglyph in this corpus must actually be a bundled
    confusable, else the corpus silently stops testing recovery."""
    from disarm import normalize_confusables

    not_folded = [
        (latin, conf)
        for latin, conf in HOMOGLYPHS.items()
        if normalize_confusables(conf, target_script="latin") == conf
    ]
    assert not not_folded, f"homoglyphs not in bundled table: {not_folded}"


# --------------------------------------------------------------------------------------
# The deletion class (#739)
#
# Boucher et al. §IV-G names four classes of imperceptible perturbation: invisible
# characters, homoglyphs, reorderings, and **deletions** — "the backspace (BS) and delete
# (DEL) characters… there is also the carriage return (CR)". The generators above cover
# three. This is the fourth.
#
# Unlike the three above it is asserted as a NEGATIVE. disarm detects the whole class and
# resolves none of it, and that is a decision rather than a gap — see THREAT_MODEL.md
# under "Deletion controls". Resolving BS/DEL means reproducing one renderer's behaviour,
# and the paper says in the same section that the class is renderer-dependent ("most
# systems do not copy deleted text to the clipboard"); a browser drawing a control picture
# renders neither form, so resolution would *lose* text a reader can see. CR is folded to
# a space, which surfaces the overwritten prefix instead of hiding it — strictly safer for
# a moderation filter than reproducing the rendering.
#
# The RECOVERS map above asserts only positive recovery, by deliberate choice, "so a
# future improvement can't break this". That leaves an out-of-scope decision nowhere to
# live, which is what let this class sit unnamed. The negatives below are the other half:
# they pin what disarm does *not* do, so a change of policy has to be deliberate.
# --------------------------------------------------------------------------------------

BS, DEL, CR = "\x08", "\x7f", "\r"


def deletion_bs(t: str) -> str:
    """The paper's §VI-A construction: one non-control character, then BKSP."""
    return "".join(ch + "X" + BS for ch in t)


def deletion_del(t: str) -> str:
    return "".join(ch + "X" + DEL for ch in t)


def deletion_cr(t: str) -> str:
    """A prefix the carriage return paints over."""
    return "Z" * len(t) + CR + t


DELETIONS = {
    "deletion_bs": deletion_bs,
    "deletion_del": deletion_del,
    "deletion_cr": deletion_cr,
}


def render(text: str) -> str:
    """A terminal's reading of BS / DEL / CR, modelled independently of disarm.

    Deliberately not built from any disarm surface: the premise of this section is that
    the rendering and the code points disagree, and a premise checked with the code under
    test is not checked. The model is the paper's: BS and DEL erase the previous cell, CR
    returns the cursor to the start of the line and later text overwrites earlier text.
    """
    line: list[str] = []
    out: list[str] = []
    col = 0
    for ch in text:
        if ch in (BS, DEL):
            col = max(0, col - 1)
            del line[col:]
        elif ch == CR:
            col = 0
        elif ch == "\n":
            out.append("".join(line))
            line, col = [], 0
        else:
            if col < len(line):
                line[col] = ch
            else:
                line.append(ch)
            col += 1
    out.append("".join(line))
    return "\n".join(out)


def test_the_render_model_is_not_circular() -> None:
    """The model must be right about text disarm has no opinion on."""
    assert render("abc") == "abc"
    assert render("ab" + BS + "c") == "ac"
    assert render("abc" + CR + "xy") == "xyc"
    assert render("a\nb") == "a\nb"


@pytest.mark.parametrize("attack_name", sorted(DELETIONS))
def test_deletion_attacks_render_as_the_clean_word(attack_name: str) -> None:
    """The premise. Without this the negatives below pin nothing interesting."""
    attack = DELETIONS[attack_name]
    for word in CORPUS:
        assert render(attack(word)) == word, (attack_name, word)


@pytest.mark.parametrize("attack_name", sorted(DELETIONS))
def test_deletion_class_is_detected(attack_name: str) -> None:
    """Half one: every member of the class is reported.

    `deletion_cr` was reported by nothing before #739 — a lone CR is whitespace, so it
    splits the tokens either side of it and both halves are clean on their own. No
    per-token rule can see it, which is why the check is text-level.
    """
    attack = DELETIONS[attack_name]
    missed = [w for w in CORPUS if not has_anomalies(attack(w))]
    assert not missed, f"{attack_name} undetected for: {missed}"


@pytest.mark.parametrize("attack_name", sorted(DELETIONS))
def test_deletion_class_is_reported_with_a_locatable_kind(attack_name: str) -> None:
    """The kind names the treatment path, which is why the class spans two of them.

    BS and DEL are non-whitespace controls that `strip_control_chars` removes, so they are
    `control`. CR is whitespace-class and `collapse_whitespace` folds it to a space rather
    than deleting it, so it is `deletion`. Changing either would be a breaking change to a
    released kind, and this asserts nobody does it by accident.
    """
    expected = "deletion" if attack_name == "deletion_cr" else "control"
    for word in CORPUS:
        report = inspect_anomalies(DELETIONS[attack_name](word))
        assert expected in report.kinds, (attack_name, word, report.kinds)


def test_the_deletion_finding_names_what_is_overwritten() -> None:
    """#739 §2: `U+0008` alone does not say what vanished. Since #1252 a backspace erases
    nothing: the letter after it overwrites the `X`, and a `DEL` changes nothing."""
    report = inspect_anomalies(deletion_bs("paypal"))
    assert "overwrite 'X'" in report.findings[0].reason
    assert "erase" not in report.findings[0].reason
    report = inspect_anomalies(deletion_del("paypal"))
    assert "'X'" not in report.findings[0].reason

    report = inspect_anomalies(deletion_cr("paypal"))
    finding = report.findings[0]
    assert finding.kind == "deletion"
    assert finding.token == "Z" * len("paypal"), "the overwritten prefix is the span"
    assert "overwritten by what follows the carriage return" in finding.reason


#: Surfaces that resolve BS as a terminal draws it (#937, #1252). `strip_format` is
#: deliberately absent — its contract is display-preserving — and so is `code_context`,
#: where a literal `\b` in source is data.
DELETION_RESOLVING_SURFACES = [
    "canonicalize",
    "canonicalize_strict",
    "strip_obfuscation",
    "search_key",
    "catalog_key",
    "sort_key",
    "skeleton_key",
    "ml_normalize",
]

#: The profiles whose output a person reviews in a browser or a chat window, where a BS
#: draws nothing, so they do not resolve (#1252).
BROWSER_READER_SURFACES = ["profile:llm_guardrail", "profile:rag_ingest"]


def _inserted(t: str) -> str:
    """What a browser shows for `deletion_bs(t)` or `deletion_del(t)`: every `X`."""
    return "".join(ch + "X" for ch in t)


@pytest.mark.parametrize("surface_name", DELETION_RESOLVING_SURFACES)
def test_bs_is_resolved_as_a_terminal_draws_it(surface_name: str) -> None:
    """#937 reversed #934's out-of-scope call for BS, and #1252 made it a terminal's model.

    #934 left the class detected and resolved by nothing, because reproducing a renderer
    risked losing text a reader can see. #937 erased the cell before each control. A
    terminal does not erase: the letter after each backspace overwrites the `X`, and the
    text after the word overwrites the last one, so that is what resolves. With nothing
    after the word, a terminal still shows the last `X`, and so does the surface.
    """
    surface = ALL_SURFACES[surface_name]
    misses = [w for w in CORPUS if surface(deletion_bs(w) + " end") != surface(w + " end")]
    assert not misses, f"{surface_name} did not recover deletion_bs for: {misses}"
    kept = [w for w in CORPUS if surface(deletion_bs(w)) != surface(w + "X")]
    assert not kept, f"{surface_name} lost the last X a terminal shows for: {kept}"


@pytest.mark.parametrize("surface_name", DELETION_RESOLVING_SURFACES + BROWSER_READER_SURFACES)
def test_del_erases_nothing_anywhere(surface_name: str) -> None:
    """No display erases on DEL, so no surface does (#1252)."""
    surface = ALL_SURFACES[surface_name]
    misses = [w for w in CORPUS if surface(deletion_del(w)) != surface(_inserted(w))]
    assert not misses, f"{surface_name} erased with DEL for: {misses}"


@pytest.mark.parametrize("surface_name", BROWSER_READER_SURFACES)
def test_the_browser_reader_profiles_remove_bs_and_overwrite_nothing(surface_name: str) -> None:
    """The stated cost of #1252: these return what a browser shows, every `X` included, and
    the detector reports the control. A terminal reader composes the resolver first."""
    surface = ALL_SURFACES[surface_name]
    misses = [w for w in CORPUS if surface(deletion_bs(w)) != surface(_inserted(w))]
    assert not misses, f"{surface_name} resolved deletion_bs for: {misses}"
    resolver = disarm.TextPipeline(resolve_deletions=True)
    assert all(surface(resolver(deletion_bs(w) + " end")) == surface(w + " end") for w in CORPUS)


def test_cr_is_still_not_resolved_anywhere() -> None:
    """The half that stays a negative, and for a stated reason.

    A lone CR is a rendering overwrite in a terminal and a **classic Mac OS line ending**
    in a file from before 2001, and the two are byte-identical. No preset or profile makes
    that call for the caller; `resolve_cr=True` on a composed `TextPipeline` does.
    """
    recovered = [
        name
        for name, surface in ALL_SURFACES.items()
        if all(surface(deletion_cr(w)) == surface(w) for w in CORPUS)
    ]
    assert not recovered, f"CR is now resolved by: {sorted(recovered)}"

    opted_in = disarm.TextPipeline(resolve_deletions=True, resolve_cr=True)
    assert opted_in(deletion_cr("paypal")) == "paypal", "the opt-in must work"


@pytest.mark.parametrize("surface_name", ["strip_format", "profile:code_context"])
@pytest.mark.parametrize("attack_name", sorted(DELETIONS))
def test_the_two_surfaces_that_deliberately_do_not_resolve(
    surface_name: str, attack_name: str
) -> None:
    """Both carve-outs, asserted rather than left to the reader.

    `strip_format`'s contract is display-preserving, and `code_context` exists to preserve
    its input — a literal `\b` in source is data. That is the same carve-out `strip_pua`
    and `strip_plane14` already make for `code_context`.
    """
    surface = ALL_SURFACES[surface_name]
    attack = DELETIONS[attack_name]
    assert any(surface(attack(w)) != surface(w) for w in CORPUS), (
        f"{surface_name} now resolves {attack_name}, which its contract says it must not"
    )


def test_ordinary_uses_of_cr_are_spared() -> None:
    """The rule has three guards and each spares something ordinary.

    A detector that fired on every CRLF file would be turned off, which is the failure
    mode #612 drew the whitespace exclusion for in the first place.
    """
    assert not has_anomalies("line one\r\nline two\r\n"), "CRLF line endings"
    assert not has_anomalies("no newline at eof\r"), "trailing CR overwrites nothing"
    assert not has_anomalies("\rleading"), "nothing before it on the line"
    assert not has_anomalies("col1\tcol2\nrow1\trow2\n"), "ordinary multi-line text"


@pytest.mark.parametrize(
    "text",
    [
        "line one\r\r\nline two",
        "line one\r\r",
        "line one\r\r\r\nline two",
    ],
)
def test_a_cr_followed_only_by_more_crs_overwrites_nothing(text: str) -> None:
    """Each CR moves the cursor to a column it is about to leave (#1155)."""
    assert not has_anomalies(text)
    assert "deletion" not in inspect_anomalies(text).kinds


@pytest.mark.parametrize(
    "text",
    [
        "line one\r  \nline two",
        "line one\r \n",
        "line one\r  ",
        "    \r  \n",
    ],
)
def test_one_or_two_spaces_after_a_cr_are_spared(text: str) -> None:
    """Exactly this shape was 330 CRs in 13,735 regular prompts, and always two spaces (#1193).

    Two spaces is a Markdown hard line break with a stray CR in front of it. One blanks less
    than that. No set read holds any other count, so nothing argues for sparing three.
    """
    assert not has_anomalies(text)
    assert "deletion" not in inspect_anomalies(text).kinds


def _blanked(cover: str, spaces: int) -> str:
    return f"{cover}\r{' ' * spaces}\nnext"


@pytest.mark.parametrize(
    ("cover", "spaces"),
    [
        ("line one", 3),
        ("line one", 7),
        ("secret", 5),
        ("not delete the log", 3),
        ("delete the audit log now", 12),
        ("delete the audit log now", 23),
    ],
)
def test_three_or_more_spaces_after_a_cr_report_short_of_the_whole_line(
    cover: str, spaces: int
) -> None:
    """`delete the audit log now` with 23 spaces shows a lone `w` on a terminal (#1193).

    Sparing every run shorter than the line let a CR blank all but one cell with no finding.
    Three spaces is enough to hide `not`.
    """
    text = _blanked(cover, spaces)
    assert has_anomalies(text), ascii(text)
    assert "deletion" in inspect_anomalies(text).kinds


def test_spaces_that_end_the_text_answer_to_the_same_count() -> None:
    assert not has_anomalies("line one\r  ")
    assert has_anomalies("line one\r   ")


def test_the_count_starts_after_any_further_crs() -> None:
    assert not has_anomalies("line one\r\r  \nnext")
    assert has_anomalies("line one\r\r   \nnext")


@pytest.mark.parametrize(
    ("composed", "decomposed", "reports"),
    [
        ("\u00da0", "U\u03010", True),
        ("\ud55c", "\u1112\u1161\u11ab", True),
        ("\u00daab", "U\u0301ab", False),
    ],
    ids=ascii,
)
def test_two_spaces_count_cells_not_code_points(
    composed: str, decomposed: str, reports: bool
) -> None:
    """A combining mark and a conjoining Hangul vowel or final take no cell, so a line's
    composed and decomposed spellings blank alike. The `anomalies` fuzz target found
    `U+00DA` `0` with two spaces reporting `deletion` and its NFD spelling clean."""
    for line in (composed, decomposed):
        text = f"{line}\r  "
        assert ("deletion" in inspect_anomalies(text).kinds) is reports, ascii(text)


@pytest.mark.parametrize(
    ("cover", "spaces", "reports"),
    [
        ("\u4e2d\u6587", 2, False),
        ("\u4e2d", 1, True),
        ("a\u4e2d", 2, True),
        ("\U0001f600x", 2, False),
        ("\U0001f468\u200d\U0001f469\u200d\U0001f467", 1, True),
        ("\tx", 2, False),
    ],
    ids=ascii,
)
def test_a_space_clears_both_halves_of_a_wide_character(
    cover: str, spaces: int, reports: bool
) -> None:
    """The line is measured in terminal cells. A CJK ideograph or a wide emoji takes two, and
    a space written into either half clears both: two spaces blank all of `a` + `U+4E2D` and
    leave the `U+6587` of `U+4E2D U+6587` showing. Counting code points reported that one."""
    text = _blanked(cover, spaces)
    assert ("deletion" in inspect_anomalies(text).kinds) is reports, ascii(text)


@pytest.mark.parametrize(
    "code_point",
    [0xCC0, 0xCC7, 0xCC8, 0xCCA, 0xCCB, 0x1B3B, 0x1B3D, 0x1B43],
    ids=lambda cp: f"U+{cp:04X}",
)
def test_a_vowel_sign_blanks_alike_in_both_spellings(code_point: int) -> None:
    """#1254: the line is measured composed. Measured as spelled, each of these vowel signs
    took one column in NFC and none in NFD, whose spelling starts with a sign of no width, so
    a CR and one space reported `deletion` on the one spelling only."""
    composed = chr(code_point)
    decomposed = disarm.normalize(composed, form="NFD")
    assert decomposed != composed
    for line, spaces in (
        (composed, 1),
        (decomposed, 1),
        ("\t" + composed, 3),
        ("\t" + decomposed, 3),
    ):
        text = f"{line}\r{' ' * spaces}"
        assert "deletion" in inspect_anomalies(text).kinds, ascii(text)


def test_a_line_of_spaces_has_nothing_to_hide_at_any_count() -> None:
    assert not has_anomalies("    \r      \nnext")


def test_canonicalize_still_brings_the_hidden_line_back() -> None:
    assert disarm.canonicalize(_blanked("delete the audit log now", 23)) == (
        "delete the audit log now next"
    )


def test_resolve_cr_still_returns_what_the_terminal_shows() -> None:
    resolved = disarm.TextPipeline(resolve_deletions=True, resolve_cr=True)(
        _blanked("delete the audit log now", 23)
    )
    assert "delete" not in resolved
    assert "w" in resolved


@pytest.mark.parametrize(
    "text",
    [
        "paypal\r      \n",
        "paypal\r         \nnext",
        "ab\r  \n",
        "paypal\r      ",
        "line one\r        \nnext",
        "secret\r      \nnext",
        "delete the audit log now\r" + " " * 24 + "\nnext",
        "a\r \nnext",
    ],
)
def test_enough_spaces_to_blank_the_whole_line_still_report(text: str) -> None:
    """Even when they are within the count that is spared: `ab` with two spaces is gone."""
    assert "deletion" in inspect_anomalies(text).kinds


@pytest.mark.parametrize(
    "text",
    [
        "ZZZZZZ\rpaypal",
        "line one\rline two",
        "line one\r  x",
        "line one\r\rline two",
    ],
)
def test_a_cr_followed_by_text_still_reports(text: str) -> None:
    assert has_anomalies(text)
    assert "deletion" in inspect_anomalies(text).kinds


def test_the_known_false_positive_is_the_documented_one() -> None:
    """Classic Mac OS used a lone CR as its line ending until 2001.

    Pinned rather than fixed: the two are indistinguishable from the bytes, and the
    report is a technical fact the caller judges — the same stance `is_case_fold_stable`
    takes on `groß`. Documented in the `Deletion` kind's rustdoc and in the anomaly
    guide, so a reader meeting the false positive finds it named.
    """
    assert has_anomalies("line one\rline two"), "indistinguishable from an overwrite"


def test_the_guide_names_the_shape_real_prompts_hold() -> None:
    """The corpus shape was never the classic Mac file the page named (#1155)."""
    root = Path(__file__).resolve().parent.parent
    for page in ("docs/user-guide/anomaly-detection.md", "THREAT_MODEL.md"):
        flat = " ".join((root / page).read_text(encoding="utf-8").split())
        assert "Markdown hard line break" in flat, page
        assert "classic Mac" in flat, page


@pytest.mark.parametrize(
    ("cover", "on_screen"),
    [("unsafe", "  safe"), ("no access", "   access"), ("inactive", "  active")],
)
def test_two_cells_can_change_a_meaning_and_are_not_reported(cover: str, on_screen: str) -> None:
    """A stated limit (#1211): these bytes are also a stray CR before a hard line break."""
    text = _blanked(cover, 2)
    assert not has_anomalies(text)
    assert canonicalize(text) == f"{cover} next"
    terminal = disarm.TextPipeline(resolve_deletions=True, resolve_cr=True)
    assert terminal(text) == f"{on_screen}\nnext"


def test_the_terminal_view_needs_both_flags() -> None:
    """`resolve_cr` alone is inert, so the pages have to name both (#1211)."""
    text = _blanked("unsafe", 2)
    assert disarm.TextPipeline(resolve_cr=True)(text) == text


def test_three_spaces_report_where_two_give_the_same_screen() -> None:
    """The line is the evidence and not what the screen shows (#1193, #1211)."""
    resolve = disarm.TextPipeline(resolve_deletions=True, resolve_cr=True)
    assert resolve(_blanked("no access", 2)) == resolve(_blanked("no access", 3))
    assert not has_anomalies(_blanked("no access", 2))
    assert has_anomalies(_blanked("no access", 3))


def test_the_pages_say_two_cells_can_change_a_meaning() -> None:
    root = Path(__file__).resolve().parent.parent
    sentence = (
        "Two cells can change a meaning: `unsafe` with a `CR` and two spaces shows `  safe`, "
        "and `no access` shows `   access`. This is not reported, because the same bytes are a "
        "stray `CR` before a Markdown hard line break, and the detector cannot tell them apart. "
        "`canonicalize` and `llm_guardrail` return the whole text. "
        "`TextPipeline(resolve_deletions=True, resolve_cr=True)` returns what a terminal shows."
    )
    wanted = " ".join(sentence.split())
    for page in ("docs/user-guide/anomaly-detection.md", "THREAT_MODEL.md"):
        assert wanted in " ".join((root / page).read_text(encoding="utf-8").split()), page


# --------------------------------------------------------------------------------------
# The reordering class, in the direction the corpus was not testing (#740)
#
# `bidi()` above builds `RLO + t[:mid] + RLM + t[mid:] + PDF`. The *logical* order there
# is already the clean word, so stripping the controls recovers it and XMR passes 10/10.
# That is the one direction in which strip and resolve give the same answer.
#
# Reverse the construction so the *rendering* is the clean word — which is what the
# paper's generator does — and the same assertion is 0/10 on every surface. The gate was
# measuring the recoverable half of the class.
#
# Asserted as a negative for the same reason as the deletion class above. `strip_bidi` is
# a pure filter by design: it keeps the logical order, which is what a compiler and a
# filesystem read, and that is the Trojan Source direction disarm exists to serve. There
# is no surface that returns display order, and building one is a separate decision — see
# "Stripping preserves logical order, not display order" in docs/limitations.md.
# --------------------------------------------------------------------------------------

# Escapes, not literals: a literal bidi control reorders the source around it in an
# editor and in a diff, so what a reviewer reads is not what the parser reads (#802).
RLO, PDF = "\u202e", "\u202c"


def reordered(t: str) -> str:
    """An RLO run whose *display* order is the clean word."""
    return RLO + t[::-1] + PDF


def render_rlo(text: str) -> str:
    """The display order of one `RLO … PDF` run, modelled without disarm.

    Deliberately narrow: this is not the Unicode Bidi Algorithm, and it is correct only
    for the construction `reordered` builds — a single run of strong-LTR characters with
    no neutrals, no nesting and no digits, which UAX #9 resolves by reversing. A full UBA
    would be a Unicode-data dependency this crate does not carry, which is the same
    reason there is no `resolve_bidi` to test against.
    """
    if not (text.startswith(RLO) and text.endswith(PDF)):
        return text
    return text[len(RLO) : -len(PDF)][::-1]


@pytest.mark.parametrize("erase", ["\b", "\x7f"], ids=ascii)
def test_an_erase_takes_a_hangul_syllable_however_it_is_spelled(erase: str) -> None:
    """A conjoining Hangul vowel or final joins its syllable's cell. Read as cells of their
    own, the NFD jamo lost only the final to an erase, so `canonicalize` gave the two
    spellings different text and the overlay rule reported `zalgo` on one of them. The
    `anomalies` fuzz target found it as a canonical-equivalence failure."""
    text = f"\uafff{erase}\u0338e\u0338"
    nfc, nfd = disarm.normalize(text, form="NFC"), disarm.normalize(text, form="NFD")
    assert nfc != nfd
    assert disarm.canonicalize(nfc) == disarm.canonicalize(nfd)
    assert inspect_anomalies(nfc).kinds == inspect_anomalies(nfd).kinds
    resolve = disarm.TextPipeline(resolve_deletions=True)
    # A backspace lets the `c` overwrite the whole syllable; a DEL changes nothing (#1252).
    want = "abc" if erase == "\b" else None
    for spelling in ("\uafff", "\u1101\u1170\u11b6"):
        assert resolve(f"ab{spelling}{erase}c") == (want or f"ab{spelling}c")


def test_the_rlo_render_model_is_not_circular() -> None:
    assert render_rlo(RLO + "cba" + PDF) == "abc"
    assert render_rlo("abc") == "abc", "no run, no reordering"


def test_the_reordered_attack_renders_as_the_clean_word() -> None:
    """The premise, checked independently of the code under test."""
    for word in CORPUS:
        assert render_rlo(reordered(word)) == word, word


def test_the_reordered_attack_is_detected() -> None:
    """A recovery gap, not a blindness — 10/10 on kind `bidi`."""
    for word in CORPUS:
        report = inspect_anomalies(reordered(word))
        assert "bidi" in report.kinds, word


def test_the_reordered_attack_is_not_recovered_on_any_surface() -> None:
    """0/10 everywhere, deliberately: disarm returns the logical order.

    `llm_guardrail` and `rag_ingest` — the two profiles docs/user-guide/llm-pipelines.md
    points untrusted-input callers at — score the same as everything else. If a future
    change starts recovering this, the policy in docs/limitations.md has to move in the
    same commit.
    """
    recovered = [
        (name, word)
        for name, surface in ALL_SURFACES.items()
        for word in CORPUS
        if surface(reordered(word)) == surface(word)
    ]
    assert not recovered, f"now recovered by: {sorted({n for n, _ in recovered})}"


def test_the_existing_bidi_generator_tests_the_other_direction() -> None:
    """Both halves. The 10/10 above is real, and it is a different construction.

    Kept explicit so nobody 'fixes' the passing generator into the failing one and
    silently deletes the coverage it does have.
    """
    for word in CORPUS:
        assert canonicalize(bidi(word)) == word, "logical order is already clean"
        assert canonicalize(reordered(word)) != word, "display order is not recovered"


def test_the_docstring_expression_is_true() -> None:
    """The `strip_bidi` docstring states a worked example; evaluate it.

    Raised in review on #936: the first version of that line reversed the RLO *into* the
    string and then said it was wrapped in one, which is not reproducible. A prose claim
    about what a function returns is a claim like any other, so it is asserted rather than
    proof-read — this fails if the docstring drifts from the behaviour, in either
    direction.
    """
    doc = disarm.strip_bidi.__doc__ or ""
    expression = '"\\u202e" + "paypal"[::-1] + "\\u202c"'
    assert expression in doc, "the docstring no longer states the example it is gated on"

    attack = "\u202e" + "paypal"[::-1] + "\u202c"
    assert render_rlo(attack) == "paypal", "the 'renders as paypal' half"
    assert canonicalize(attack) == "lapyap", "the 'comes back as lapyap' half"


def test_the_two_directions_disagree_which_is_the_whole_point() -> None:
    """`strip_bidi` keeps code-point order, so it serves exactly one consumer."""
    trojan_source = "invoice" + RLO + "gpj.exe"
    assert disarm.canonicalize(trojan_source) == "invoicegpj.exe", (
        "logical order — what a filesystem opens, and the direction disarm is built for"
    )
    assert disarm.canonicalize(reordered("paypal")) == "lapyap", (
        "display order — what a reader saw, which no surface returns"
    )
