"""Both max-bound guards for the free functions that cross into i64: a negative bound and
one past i64::MAX (#255; moved here in #1268)."""

import pytest

import disarm


class TestMaxBoundGuards:
    """A max bound outside what the Rust side accepts must raise a catchable
    InvalidArgumentError (a ValueError and a DisarmError). The core rejects a negative
    bound. The Python boundary rejects one past i64::MAX (#255), which would otherwise
    escape the DisarmError hierarchy as a bare PyO3 OverflowError."""

    HUGE = 2**63  # one past i64::MAX

    def test_grapheme_truncate(self) -> None:
        with pytest.raises(disarm.InvalidArgumentError, match="too large"):
            disarm.grapheme_truncate("hello", self.HUGE)

    def test_sanitize_filename(self) -> None:
        with pytest.raises(disarm.InvalidArgumentError, match="too large"):
            disarm.sanitize_filename("hello", max_length=self.HUGE)

    def test_grapheme_truncate_negative(self) -> None:
        with pytest.raises(disarm.InvalidArgumentError, match="non-negative"):
            disarm.grapheme_truncate("x", -1)

    def test_sanitize_filename_negative(self) -> None:
        with pytest.raises(disarm.InvalidArgumentError, match="non-negative"):
            disarm.sanitize_filename("x", max_length=-1)
