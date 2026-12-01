"""#186: error messages are enriched into actionable feedback.

- Unknown lang / encoding get a "did you mean …?" hint for a near miss (and
  none for a wildly-wrong input).
- An error that wraps an underlying failure, such as a corrupt context dictionary,
  chains it as `__cause__` (#188).
- The reverse unsupported-lang message quotes the lang plainly ('xx', not the
  `{:?}` `"xx"`).
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

import pytest

import disarm
from disarm import InvalidArgumentError, UnsupportedError


class TestDidYouMean:
    def test_unknown_lang_near_miss_suggests(self) -> None:
        with pytest.raises(InvalidArgumentError) as exc:
            disarm.transliterate("x", lang="ge")  # meant "de"
        assert "did you mean 'de'?" in str(exc.value)

    def test_unknown_lang_far_gets_no_suggestion(self) -> None:
        with pytest.raises(InvalidArgumentError) as exc:
            disarm.transliterate("x", lang="zzzz")
        assert "did you mean" not in str(exc.value)
        # ...but the full list of valid codes is still offered.
        assert "one of:" in str(exc.value)

    def test_unknown_encoding_near_miss_suggests(self) -> None:
        with pytest.raises(InvalidArgumentError) as exc:
            disarm.decode_to_utf8(b"x", "shift_jus")  # meant "shift_jis"
        assert "did you mean 'shift_jis'?" in str(exc.value)

    def test_unknown_encoding_far_gets_no_suggestion(self) -> None:
        with pytest.raises(InvalidArgumentError) as exc:
            disarm.decode_to_utf8(b"x", "qwertyuiop")
        assert "did you mean" not in str(exc.value)


class TestEnrichedDetail:
    def test_reverse_unsupported_lang_quotes_plainly(self) -> None:
        with pytest.raises(UnsupportedError) as exc:
            disarm.transliterate("x", target="zz")
        msg = str(exc.value)
        assert "lang 'zz'" in msg  # not lang="zz"
        assert 'lang="zz"' not in msg


class TestCauseChains:
    """#188: an error that wraps an underlying failure surfaces it as __cause__,
    instead of only flattening it into the message."""

    def test_corrupt_context_dictionary_chains_cause(self, tmp_path: Path) -> None:
        (tmp_path / "arabic_dict.bin").write_bytes(b"not a dictionary")
        code = (
            "import disarm\n"
            "text = ''.join(map(chr, (0x643, 0x62A, 0x628)))\n"
            "try:\n"
            "    disarm.transliterate(text, lang='ar', context=True)\n"
            "except disarm.DisarmError as exc:\n"
            "    cause = exc.__cause__\n"
            "    print(type(cause).__name__, '|', cause)\n"
        )
        env = {**os.environ, "DISARM_DICT_DIR": str(tmp_path)}
        out = subprocess.run(
            [sys.executable, "-c", code],
            env=env,
            capture_output=True,
            text=True,
            check=True,
            timeout=60,
        )
        assert out.stdout.startswith("ValueError |"), out.stdout + out.stderr
        assert "is corrupt" in out.stdout
        assert str(tmp_path) in out.stdout, out.stdout

    def test_non_wrapping_error_has_no_cause(self) -> None:
        # A plain validation error wraps nothing — no spurious __cause__.
        with pytest.raises(InvalidArgumentError) as exc:
            disarm.transliterate("x", lang="zz")
        assert exc.value.__cause__ is None
