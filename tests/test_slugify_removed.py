"""slugify is removed (#1268): no public name, no extension entry point, no CLI command.

A merge from an older branch could bring a name back without any other test noticing.
"""

from __future__ import annotations

import subprocess
import sys

import pytest

import disarm
from disarm import _core

#: Every public name the removal takes out of `disarm`.
REMOVED = (
    "slugify",
    "Slugifier",
    "UniqueSlugifier",
    "Slugify",
    "UniqueSlugify",
    "slugify_url",
    "slugify_filename",
    "slugify_unicode",
    "slugify_ru",
    "slugify_de",
    "slugify_el",
)

#: The PyO3 entry points behind them.
CORE_REMOVED = ("_slugify", "_slugify_batch", "_Slugifier", "_UniqueSlugifier")


@pytest.mark.parametrize("name", REMOVED)
def test_disarm_has_no_slug_name(name: str) -> None:
    assert not hasattr(disarm, name)
    assert name not in disarm.__all__


@pytest.mark.parametrize("name", CORE_REMOVED)
def test_the_extension_has_no_slug_entry_point(name: str) -> None:
    assert not hasattr(_core, name)


def test_text_has_no_slugify_method() -> None:
    assert not hasattr(disarm.Text, "slugify")


@pytest.mark.parametrize("command", ["slugify", "s"])
def test_the_cli_has_no_slug_command(command: str) -> None:
    result = subprocess.run(
        [sys.executable, "-m", "disarm", command, "Hello World"],
        capture_output=True,
        text=True,
        check=False,
        timeout=60,
    )
    assert result.returncode == 2
    assert "invalid choice" in result.stderr


def test_the_rest_of_the_compat_module_stays() -> None:
    # The other half of the claim: the awesome-slugify aliases go, these two stay.
    text = "H" + chr(0xE9) + "llo"
    assert disarm.unidecode(text) == "Hello"
    assert disarm.ascii_fold(text) == "Hello"
