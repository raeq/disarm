"""The confusable fold takes time linear in a run of marks it moves from one class to another.

`g` + U+0327 composes to U+0123, which the Latin table folds to U+0121, `g` + U+0307. The
U+0307 sorts after the cedillas, so each pass of the fold turns one cedilla into a U+0307. A
fold that took one pass per cedilla over the whole run was quadratic: 16 KB took about 4 s
in 0.21.0, in `normalize_confusables` and in every preset that folds (#1354).

The timing tests read the wall clock, so they are `serial`; the output test is not.
"""

from __future__ import annotations

import time
from collections.abc import Callable

import pytest

import disarm

G, CEDILLA, DOT_ABOVE = "g", chr(0x327), chr(0x307)

#: The functions the acceptance table measures.
FOLDS: dict[str, Callable[[str], str]] = {
    "normalize_confusables": disarm.normalize_confusables,
    "skeleton_key": disarm.skeleton_key,
    "canonicalize_strict": disarm.canonicalize_strict,
}


def _best(f: Callable[[str], str], text: str, reps: int = 5) -> float:
    """The fastest of `reps` calls, in seconds."""
    best = float("inf")
    for _ in range(reps):
        start = time.perf_counter()
        f(text)
        best = min(best, time.perf_counter() - start)
    return best


@pytest.mark.serial
def test_eight_thousand_cedillas_fold_in_under_fifty_milliseconds() -> None:
    text = G + CEDILLA * 8000
    elapsed = _best(disarm.normalize_confusables, text)
    assert elapsed < 0.050, f"{elapsed * 1000:.1f} ms"


@pytest.mark.serial
@pytest.mark.parametrize("name", list(FOLDS))
def test_four_times_the_cedillas_take_under_six_times_as_long(name: str) -> None:
    f = FOLDS[name]
    small = _best(f, G + CEDILLA * 2000)
    large = _best(f, G + CEDILLA * 8000)
    assert large < small * 6, f"{name}: {large / small:.1f}x"


def test_the_cedillas_all_become_dots_above_and_nothing_is_left_to_fold() -> None:
    folded = disarm.normalize_confusables(G + CEDILLA * 2000)
    assert folded == chr(0x121) + DOT_ABOVE * 1999
    assert not disarm.is_confusable(folded)
