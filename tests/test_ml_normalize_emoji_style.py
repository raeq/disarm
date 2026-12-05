"""`ml_normalize(emoji=...)` parses through the Rust `EmojiStyle` enum.

The keyword stays a string. Its error text, and the order in which a bad `lang` and a bad
`emoji` are reported, are what they were when the string reached the pipeline directly.
"""

from __future__ import annotations

import pytest

import disarm
from disarm import _boundary


def test_a_bad_emoji_style_keeps_its_message() -> None:
    with pytest.raises(disarm.InvalidArgumentError) as excinfo:
        disarm.ml_normalize("x", emoji="bogus")
    assert str(excinfo.value) == "emoji_style must be 'cldr' or 'none', got 'bogus'"


def test_a_bad_lang_is_still_reported_first() -> None:
    with pytest.raises(disarm.InvalidArgumentError, match="unknown language code 'zz-bogus'"):
        disarm.ml_normalize("x", lang="zz-bogus", emoji="bogus")


@pytest.mark.parametrize("emoji", ["cldr", "none"])
def test_both_tokens_parse(emoji: str) -> None:
    out = disarm.ml_normalize("Hi \U0001f600", emoji=emoji, fold_case=False)
    assert out == ("Hi grinning face" if emoji == "cldr" else "Hi \U0001f600")


def test_the_core_defaults_are_the_python_defaults() -> None:
    for text in (
        "Hi \U0001f600",
        "M\u00dcNCHEN Stra\u00dfe",
        "\u0440\u0430\u0443\u0440\u0430l",
        "",
    ):
        assert _boundary._ml_normalize(text) == disarm.ml_normalize(text)
