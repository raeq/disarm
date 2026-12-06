"""Every public function takes time linear in its input, on every shape below (#1246).

`src/limits.rs` tells callers that every operation is linear (#80), and THREAT_MODEL.md
counts super-linear blowup on some input as a vulnerability. Four detector rules broke that
for years while the suite was green, because the only growth tests measured `normalize`.

**The census is derived, not written.** Every callable in `disarm.__all__` is probed:
- one that takes a text first and nothing else it needs is called with the text;
- one that takes nothing has no input to grow;
- anything else must be in `CALLS` (how to call it) or `EXEMPT` (why not), and
  `test_every_public_function_is_probed_or_exempt` fails until it is.

So a new public function is probed on the commit that adds it, with no list to update.

**The probe is cheap and does not read the clock of the whole machine.** One call on the
large input is compared with sixteen calls on an input a sixteenth its size. Linear work
gives a ratio of about one, quadratic work about sixteen, and the bound is four. Both sides
are measured with `time.thread_time`, the CPU time of this thread, so other xdist workers
do not move it. A probe that looks like a failure is measured twice more, and fails only if
the best of the three still does. A large call under 50 microseconds passes outright: no
quadratic loop over 8,192 characters runs that fast.

The inputs are spelled with `chr` so this file holds no invisible character of its own,
which `tests/test_tree_invisible_characters.py` forbids.
"""

from __future__ import annotations

import inspect
import sys
import time
import warnings
from collections.abc import Callable
from pathlib import Path

import pytest

import disarm
from disarm._check import _positions

ZWSP, ZWNJ, ZWJ = chr(0x200B), chr(0x200C), chr(0x200D)
RLO = chr(0x202E)

#: (name, prefix, repeating unit). Each is a shape that broke a rule once, or the class of
#: character a rule scans for. The prefix is a base for a run of marks.
SHAPES: list[tuple[str, str, str]] = [
    ("ascii words", "", "hello world "),
    ("one ascii token", "", "a"),
    ("zero-width run", "", ZWSP),
    ("digit and zero-width", "", "1" + ZWSP),
    ("joiner run", "", ZWJ),
    ("emoji ZWJ sequence", "", chr(0x1F468) + ZWJ + chr(0x1F469) + ZWJ + chr(0x1F467)),
    ("Persian ZWNJ word", "", "".join(map(chr, (0x645, 0x6CC))) + ZWNJ),
    (
        "Chinese prose",
        "",
        "".join(map(chr, (0x6211, 0x4EEC, 0x53BB, 0x516C, 0x56ED, 0xFF0C, 0x5929, 0x6C14, 0xFF01))),
    ),
    ("ellipsis in a word", "", "a" + chr(0x2026)),
    ("enclosing marks", "a", chr(0x20DD)),
    ("combining marks", "a", chr(0x301)),
    # `g` + U+0327 folds to `g` + U+0307, and the fold moved one cedilla a pass (#1354).
    ("cedillas the fold moves", "g", chr(0x327)),
    ("strike marks", "", "a" + chr(0x336)),
    # One payload per two characters: fewer, and an insert per payload stays under the bound
    # at this size, which is how `findings.insert(0, ..)` hid (#1246).
    ("tag payloads", "", chr(0xE0041) + " "),
    ("bidi overrides", "", "a" + RLO),
    ("carriage returns", "", "ab\r"),
    ("exotic spaces", "", "a" + chr(0x2002) + "b" + chr(0x2003)),
    ("Hangul jamo", "", "".join(map(chr, (0x1112, 0x1161, 0x11AB)))),
    ("Cyrillic confusables", "", chr(0x430) + "b" + chr(0x435)),
    ("fullwidth", "", chr(0xFF21) + chr(0xFF11)),
    ("regional indicators", "", chr(0x1F1E6) + chr(0x1F1FF)),
    # Each selector looks back past the controls for its base and ahead past them for a
    # keycap's mark (#1273); both searches must stay linear over the whole run. In
    # `strip_invisible_marks` only the first selector stays, and each later one reads back past
    # every control written since it (#1279).
    ("keycap selectors split by controls", "1", chr(0) + chr(0xFE0F)),
    # `demojize` reads each keycap past the controls a later strip removes (#1286).
    ("keycaps split by controls", "", "1" + chr(0) + chr(0xFE0F) + chr(0) + chr(0x20E3)),
]

#: How to call each public function that does not take a text alone.
CALLS: dict[str, Callable[[str], object]] = {
    "grapheme_truncate": lambda t: disarm.grapheme_truncate(t, 10),
    "percent_encode": lambda t: disarm.percent_encode(t, component=disarm.Component.SEGMENT),
    "edit_distance": lambda t: disarm.edit_distance(t, "kitten"),
    "nearest_match": lambda t: disarm.nearest_match(t, ["admin", "root", "support"]),
    "find_key_collisions": lambda t: disarm.find_key_collisions(t.split() or [t], key="search_key"),
    "make_cached_transliterator": lambda t: disarm.make_cached_transliterator()(t),
    "dedup_batch": lambda t: disarm.dedup_batch(t.split() or [t]),
    "detect_encoding": lambda t: disarm.detect_encoding(t.encode()),
    "decode_to_utf8": lambda t: disarm.decode_to_utf8(t.encode()),
}

#: Public functions not probed, and why. Every entry needs a reason a reviewer can check.
EXEMPT: dict[str, str] = {
    "register_lang": "mutates the global tables, which register_lang cannot undo",
    "register_replacements": "mutates the global tables",
    "remove_replacement": "mutates the global tables",
    "set_emoji_provider": "mutates the global emoji provider",
    "anomaly_severity": "a lookup by kind name, not a scan of text",
    "confusable_coverage": "a lookup by script name, not a scan of text",
    "get_pipeline": "a lookup by profile name; every profile is probed in PROFILES below",
    "lang_info": "a lookup by language code, not a scan of text",
    "script_info": "a lookup by script name, not a scan of text",
}


def _public_callables() -> list[str]:
    names = []
    for name in disarm.__all__:
        f = getattr(disarm, name, None)
        if callable(f) and not inspect.isclass(f):
            names.append(name)
    return names


def _takes_text_alone(f: Callable[..., object]) -> bool | None:
    """True if `f` needs one positional text and nothing else, None if it takes nothing."""
    params = list(inspect.signature(f).parameters.values())
    positional = [p for p in params if p.kind in (p.POSITIONAL_ONLY, p.POSITIONAL_OR_KEYWORD)]
    if not positional:
        return None
    required = [
        p
        for p in params
        if p.default is p.empty and p.kind not in (p.VAR_POSITIONAL, p.VAR_KEYWORD)
    ]
    annotation = str(positional[0].annotation)
    return required == [positional[0]] and "bytes" not in annotation and "dict" not in annotation


def _probe_for(name: str) -> Callable[[str], object] | None:
    if name in CALLS:
        return CALLS[name]
    if name in EXEMPT:
        return None
    f = getattr(disarm, name)
    return f if _takes_text_alone(f) else None


def _cpu(f: Callable[[str], object], text: str, calls: int) -> float:
    if sys.platform == "win32":
        # GetThreadTimes ticks at about 15.6 ms, so a short run reads as zero and a ratio
        # against it is meaningless. Growth is the same on every OS; Linux and macOS time it.
        pytest.skip("thread_time is too coarse on Windows to time these runs")
    start = time.thread_time()
    for _ in range(calls):
        try:
            f(text)
        except Exception:  # noqa: BLE001 - an error is an answer; only its cost is measured
            pass
    return time.thread_time() - start


#: Characters in the large input. Quadratic work over this many is milliseconds, and linear
#: work is microseconds, so the probe separates them without a large input.
SIZE = 8192


def _ratio(f: Callable[[str], object], prefix: str, unit: str, size: int = SIZE) -> float:
    """One call on `size` characters' worth against sixteen on a sixteenth of it."""
    reps = max(1, size // len(unit))
    large = prefix + unit * reps
    small = prefix + unit * max(1, reps // 16)
    best = float("inf")
    for _ in range(3):
        t_large = _cpu(f, large, 1)
        if t_large < 50e-6:
            return 0.0
        best = min(best, t_large / max(_cpu(f, small, 16), 1e-9))
        if best <= 4:
            break
    return best


def _assert_linear(name: str, f: Callable[[str], object]) -> None:
    failing = []
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        for shape, prefix, unit in SHAPES:
            ratio = _ratio(f, prefix, unit)
            if ratio > 4:
                failing.append(f"{shape}: {ratio:.1f}x")
    assert not failing, f"{name} is super-linear on: {', '.join(failing)}"


def test_every_public_function_is_probed_or_exempt() -> None:
    """The census. A public function that takes more than a text needs a `CALLS` entry or
    an `EXEMPT` reason, and an entry for a name that is gone is stale."""
    unplaced = []
    for name in _public_callables():
        if name in CALLS or name in EXEMPT:
            continue
        if _takes_text_alone(getattr(disarm, name)) is False:
            unplaced.append(name)
    assert not unplaced, f"add these to CALLS or EXEMPT: {unplaced}"
    public = set(_public_callables())
    assert not (set(CALLS) | set(EXEMPT)) - public, "stale CALLS or EXEMPT entries"
    assert not set(CALLS) & set(EXEMPT)


PROBED = [name for name in _public_callables() if _probe_for(name) is not None]


@pytest.mark.parametrize("name", PROBED)
def test_public_function_is_linear(name: str) -> None:
    probe = _probe_for(name)
    assert probe is not None
    _assert_linear(name, probe)


@pytest.mark.parametrize("profile", disarm.list_profiles())
def test_profile_is_linear(profile: str) -> None:
    """Every named profile, from `list_profiles`, so a new one is probed too."""
    _assert_linear(profile, disarm.get_pipeline(profile))


#: Hand-built pipelines, for a step no profile runs, or a rule that reads past what a later
#: strip removes. `strip_invisible_marks` reads a selector's base past what the strips after it
#: remove, so it is probed with all five of them (#1279), and `demojize` with the three after it.
PIPELINES: dict[str, Callable[[str], object]] = {
    "strip_invisible_marks and the strips after it": disarm.TextPipeline(
        strip_invisible_marks=True,
        strip_bidi=True,
        strip_plane14=True,
        strip_control=True,
        strip_zero_width=True,
        strip_pua=True,
    ),
    # `demojize` reads a keycap past what the strips after it remove (#1286).
    "demojize and the strips after it": disarm.TextPipeline(
        demojize=True,
        strip_control=True,
        strip_zero_width=True,
        strip_pua=True,
    ),
}


@pytest.mark.parametrize("name", list(PIPELINES))
def test_composed_pipeline_is_linear(name: str) -> None:
    _assert_linear(name, PIPELINES[name])


def test_a_key_under_a_language_is_linear() -> None:
    """`sort_key` asks the caller's language about the character a selector reads (#1285), so
    it is probed under one, on every shape and on runs of what that language removes."""

    def key(t: str) -> object:
        return disarm.sort_key(t, lang="ja")

    _assert_linear("sort_key(lang='ja')", key)
    prolonged, keycap = chr(0x30FC) + chr(0xFE0F), "1" + chr(0x30FC) + chr(0xFE0F) + chr(0x20E3)
    for prefix, unit in (("1", prolonged), ("", keycap), ("1", chr(0x30FC))):
        ratio = _ratio(key, prefix, unit)
        assert ratio <= 4, f"sort_key(lang='ja') on {unit!a}: {ratio:.1f}x"


def test_check_positions_are_linear_in_the_findings() -> None:
    """`disarm check` turns each finding's byte offset into a line and column. Done once per
    finding over the whole file, that was quadratic (P4.4 of the 2026-11-29 review)."""

    unit = "a" + RLO + "\n"
    step = len(unit.encode())

    def positions(text: str) -> object:
        return _positions(text, range(0, len(text.encode()), step))

    ratio = _ratio(positions, "", unit)
    assert ratio <= 4, f"{ratio:.1f}x"


#: The fuzz seeds, committed for the fuzz targets. Every input class a target was seeded with
#: is a shape here too, so a seed added for a fuzzer is probed for growth with no edit.
SEEDS = Path(__file__).resolve().parent.parent / "fuzz" / "seeds"
#: Half the census size, and `has_anomalies` alone: `inspect_anomalies` runs the same rules,
#: and its one rule of its own, the order of the decodes, is a census shape. Four of the
#: quadratic rules still read 9x to 15x at this size, and the two tests cost under a second.
SEED_SIZE = 4096


def _seed_texts() -> list[str]:
    files = sorted(p for p in SEEDS.rglob("*") if p.is_file())
    return [p.read_bytes().decode("utf-8", errors="replace") for p in files]


def test_the_seed_corpus_is_there() -> None:
    """The two seed tests below pass on nothing, so they need something to read."""
    texts = _seed_texts()
    assert len(texts) >= 300
    assert len({c for t in texts for c in t}) >= 400


def test_the_detector_is_linear_on_a_run_of_every_seed_character() -> None:
    """Three of the four rules #1246 fixed were quadratic on a run of one character. Printable
    ASCII is left out: the census shapes cover it, and it is a fifth of the seed alphabet."""
    chars = sorted({c for t in _seed_texts() for c in t if not (" " < c < chr(0x7F))})
    failing = [
        f"U+{ord(c):04X}: {r:.1f}x"
        for c in chars
        if (r := _ratio(disarm.has_anomalies, "", c, SEED_SIZE)) > 4
    ]
    assert not failing, failing


def test_the_detector_is_linear_on_every_seed_without_its_spaces() -> None:
    """The fourth was a sentence repeated with no space in it, which is one word."""
    failing = []
    for i, text in enumerate(_seed_texts()):
        unit = "".join(text.split())
        if unit and (r := _ratio(disarm.has_anomalies, "", unit, SEED_SIZE)) > 4:
            failing.append(f"seed {i}: {r:.1f}x")
    assert not failing, failing
