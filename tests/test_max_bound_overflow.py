"""Max-bound overflow guards for the free functions that cross into i64 (#255; moved here in #1268)."""

import pytest


class TestMaxBoundOverflowGuard:
    """#255: a max bound larger than the Rust i64 boundary must raise a catchable
    InvalidArgumentError (a ValueError), not a bare PyO3 OverflowError that
    escapes the DisarmError hierarchy. The mirror of the negative guard, one
    bound up — for the free functions that cross into i64."""

    HUGE = 2**63  # one past i64::MAX

    def test_grapheme_truncate(self) -> None:
        from disarm import grapheme_truncate

        with pytest.raises(ValueError, match="too large"):
            grapheme_truncate("hello", self.HUGE)

    def test_sanitize_filename(self) -> None:
        from disarm import sanitize_filename

        with pytest.raises(ValueError, match="too large"):
            sanitize_filename("hello", max_length=self.HUGE)
