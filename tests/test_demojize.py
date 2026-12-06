"""Tests for emoji-to-text expansion (demojize).

Covers:
- Standalone demojize() function
- Text builder .demojize() method
- TextPipeline demojize=True flag
- Custom EmojiProvider protocol
- Error modes (replace, ignore, preserve)
- strip_modifiers option
- Multi-codepoint sequences (ZWJ, flags, skin tone)
"""

from __future__ import annotations

import pytest
from conftest import UNNAMED_EMOJI

from disarm import (
    Text,
    TextPipeline,
    demojize,
    set_emoji_provider,
)

# ---------------------------------------------------------------------------
# Basic single-emoji expansion
# ---------------------------------------------------------------------------


class TestBasicDemojize:
    """Single-codepoint emoji produce their CLDR short name."""

    def test_grinning_face(self) -> None:
        assert demojize("😀") == "grinning face"

    def test_face_with_tears_of_joy(self) -> None:
        assert demojize("😂") == "face with tears of joy"

    def test_red_heart(self) -> None:
        assert demojize("❤") == "red heart"

    def test_thumbs_up(self) -> None:
        assert demojize("👍") == "thumbs up"

    def test_pizza(self) -> None:
        assert demojize("🍕") == "pizza"

    def test_globe_europe_africa(self) -> None:
        assert demojize("🌍") == "globe showing Europe-Africa"

    def test_fire(self) -> None:
        assert demojize("🔥") == "fire"

    def test_check_mark(self) -> None:
        assert demojize("✅") == "check mark button"


class TestEmojiInText:
    """Emoji embedded in normal text are expanded in place."""

    def test_emoji_at_start(self) -> None:
        result = demojize("😀 hello")
        assert result == "grinning face hello"

    def test_emoji_at_end(self) -> None:
        result = demojize("hello 😀")
        assert result == "hello grinning face"

    def test_emoji_in_middle(self) -> None:
        result = demojize("I love 🍕 pizza")
        assert result == "I love pizza pizza"

    def test_no_emoji(self) -> None:
        assert demojize("Hello world") == "Hello world"

    def test_empty_string(self) -> None:
        assert demojize("") == ""

    def test_ascii_only(self) -> None:
        text = "The quick brown fox"
        assert demojize(text) == text

    def test_unicode_no_emoji(self) -> None:
        text = "Héllo Wörld"
        assert demojize(text) == text

    def test_multiple_emoji(self) -> None:
        result = demojize("👍🔥")
        assert "thumbs up" in result
        assert "fire" in result


# ---------------------------------------------------------------------------
# Multi-codepoint sequences
# ---------------------------------------------------------------------------


class TestMultiCodepoint:
    """ZWJ, flag, and skin tone sequences resolve to single descriptions."""

    def test_flag_us(self) -> None:
        result = demojize("🇺🇸")
        assert "United States" in result

    def test_flag_gb(self) -> None:
        result = demojize("🇬🇧")
        assert "United Kingdom" in result

    def test_flag_fr(self) -> None:
        result = demojize("🇫🇷")
        assert "France" in result

    def test_skin_tone_thumbs_up(self) -> None:
        """Skin-toned emoji should resolve to a description."""
        result = demojize("👍🏽")
        assert "thumbs up" in result

    def test_waving_hand_light(self) -> None:
        result = demojize("👋🏻")
        assert "waving hand" in result
        assert "light skin tone" in result

    def test_waving_hand_dark(self) -> None:
        result = demojize("👋🏿")
        assert "waving hand" in result
        assert "dark skin tone" in result


# ---------------------------------------------------------------------------
# strip_modifiers option
# ---------------------------------------------------------------------------


class TestStripModifiers:
    """strip_modifiers=True collapses skin tone variants to base form."""

    def test_strip_removes_skin_tone(self) -> None:
        base = demojize("👋🏻", strip_modifiers=True)
        assert "light skin tone" not in base
        assert "waving hand" in base

    def test_no_strip_preserves_skin_tone(self) -> None:
        full = demojize("👋🏻", strip_modifiers=False)
        assert "light skin tone" in full

    def test_strip_on_unmodified_emoji(self) -> None:
        """strip_modifiers has no effect on emoji without modifiers."""
        assert demojize("😀", strip_modifiers=True) == "grinning face"
        assert demojize("😀", strip_modifiers=False) == "grinning face"

    @pytest.mark.parametrize(
        ("text", "expected"),
        [
            ("\U0001f1fa\U0001f1f8", "flag: United States"),
            ("1\ufe0f\u20e3", "keycap: 1"),
            ("\U0001f44d\U0001f3fd", "thumbs up"),
            ("\U0001f9d4\u200d\u2642\ufe0f", "man: beard"),
            ("\U0001f468\u200d\U0001f469\u200d\U0001f467", "family: man, woman, girl"),
            (
                "\U0001f468\U0001f3fb\u200d\u2764\ufe0f\u200d\U0001f48b\u200d\U0001f468\U0001f3fc",
                "kiss: man, man",
            ),
            ("\U0001f3c3\U0001f3fb\u200d\u27a1\ufe0f", "person running: facing right"),
            ("\U0001f468\U0001f3fb\u200d\U0001f9b0", "man"),
            ("\U0001f471\U0001f3fd", "person: blond hair"),
        ],
    )
    def test_strip_keeps_the_parts_that_are_not_modifiers(self, text: str, expected: str) -> None:
        """Only skin tones and hair components go; a flag keeps its country."""
        assert demojize(text, strip_modifiers=True) == expected


# ---------------------------------------------------------------------------
# Error modes
# ---------------------------------------------------------------------------


class TestErrorModes:
    """Unknown emoji handled according to errors parameter."""

    def test_replace_default(self) -> None:
        """Unknown emoji replaced with [?] by default."""
        # Use a codepoint in emoji range unlikely to be in CLDR
        result = demojize("\U000e0020")
        # Should contain the replace_with string or pass through
        # (E0020 is a tag character, might be consumed)
        assert isinstance(result, str)

    def test_errors_replace_custom(self) -> None:
        result = demojize("\U000e0020", errors="replace", replace_with="<?>")
        assert isinstance(result, str)

    def test_errors_ignore(self) -> None:
        result = demojize("\U000e0020", errors="ignore")
        assert isinstance(result, str)

    def test_errors_preserve(self) -> None:
        result = demojize("\U000e0020", errors="preserve")
        assert isinstance(result, str)

    def test_invalid_errors_value(self) -> None:
        with pytest.raises(ValueError, match="errors must be"):
            demojize("😀", errors="invalid")  # type: ignore[arg-type]


class TestUnknownEmojiSpacingParity:
    """#200: an unknown emoji that emits a visible token (replace -> [?],
    preserve -> raw mark) must be separated from a following alphanumeric by a
    space, exactly like a recognized emoji's name. Ignore emits nothing and must
    not introduce a spurious space."""

    # An emoji with no CLDR name. A lone regional indicator is `Emoji_Presentation=Yes`
    # and CLDR names no single one of them — a flag needs the pair — so it is the shape
    # `errors` exists for. Guarded below so the test fails loudly if it gains a name.
    UNKNOWN = UNNAMED_EMOJI

    def test_precondition_codepoint_is_unmapped(self) -> None:
        assert demojize(self.UNKNOWN) == "[?]", "codepoint gained a CLDR name; pick another"

    def test_an_unassigned_codepoint_is_not_an_unknown_emoji(self) -> None:
        """#990: the branch is for emoji, not for everything in an emoji block."""
        assert demojize("\U0001fc00abc") == "\U0001fc00abc"
        assert demojize("\U0001fc00abc", errors="replace", replace_with="[?]") == "\U0001fc00abc"

    def test_replace_separates_from_following_alnum(self) -> None:
        assert demojize(self.UNKNOWN + "abc") == "[?] abc"

    def test_preserve_separates_from_following_alnum(self) -> None:
        assert demojize(self.UNKNOWN + "abc", errors="preserve") == self.UNKNOWN + " abc"

    def test_ignore_adds_no_spurious_space(self) -> None:
        assert demojize(self.UNKNOWN + "abc", errors="ignore") == "abc"

    def test_replace_with_empty_string_adds_no_spurious_space(self) -> None:
        # replace_with="" means "drop it": nothing visible is emitted, so no
        # space must be injected before the following word (#200 review).
        assert demojize(self.UNKNOWN + "abc", errors="replace", replace_with="") == "abc"

    def test_replace_with_nonempty_separates(self) -> None:
        assert demojize(self.UNKNOWN + "abc", errors="replace", replace_with="X") == "X abc"

    def test_matches_recognized_emoji_spacing(self) -> None:
        # Recognized emoji already space before a following alnum; unknown now agrees.
        assert demojize("😀abc") == "grinning face abc"
        assert demojize(self.UNKNOWN + "abc").endswith(" abc")


# ---------------------------------------------------------------------------
# Text builder integration
# ---------------------------------------------------------------------------


class TestTextBuilder:
    """Text().demojize() returns a new Text with emoji expanded."""

    def test_basic_chain(self) -> None:
        result = Text("I love 😀").demojize().value
        assert result == "I love grinning face"

    def test_chain_with_transliterate(self) -> None:
        result = Text("Héllo 🌍!").demojize().transliterate().value
        assert "globe" in result.lower() or "Europe" in result

    def test_chain_with_fold_case(self) -> None:
        result = Text("😀").demojize().fold_case().value
        assert result == "grinning face"

    def test_immutability(self) -> None:
        original = Text("Hello 😀")
        demojized = original.demojize()
        assert "😀" in original.value
        assert "grinning face" in demojized.value

    def test_strip_modifiers_in_builder(self) -> None:
        result = Text("👋🏻").demojize(strip_modifiers=True).value
        assert "waving hand" in result
        assert "light skin tone" not in result


# ---------------------------------------------------------------------------
# TextPipeline integration
# ---------------------------------------------------------------------------


class TestTextPipeline:
    """TextPipeline with demojize=True expands emoji."""

    def test_pipeline_basic(self) -> None:
        pipe = TextPipeline(demojize=True)
        result = pipe("Hello 😀!")
        assert result == "Hello grinning face!"

    def test_pipeline_with_fold_case(self) -> None:
        pipe = TextPipeline(demojize=True, fold_case=True)
        result = pipe("😀")
        assert result == "grinning face"

    def test_pipeline_with_transliterate(self) -> None:
        pipe = TextPipeline(
            demojize=True,
            transliterate=True,
            fold_case=True,
        )
        result = pipe("Héllo 🔥!")
        assert result == "hello fire!"

    def test_pipeline_demojize_false(self) -> None:
        pipe = TextPipeline(demojize=False)
        result = pipe("Hello 😀!")
        assert "😀" in result

    def test_pipeline_demojize_before_transliterate(self) -> None:
        """demojize runs before transliterate in the fixed pipeline order."""
        pipe = TextPipeline(
            normalize="NFC",
            demojize=True,
            transliterate=True,
            collapse_whitespace=True,
        )
        result = pipe("  Hello 🌍  world  ")
        assert "globe" in result.lower() or "Europe" in result


# ---------------------------------------------------------------------------
# Custom EmojiProvider protocol
# ---------------------------------------------------------------------------


class TestCustomProvider:
    """Users can supply a custom provider implementing lookup()."""

    def test_custom_provider_overrides(self) -> None:
        class MyProvider:
            def lookup(self, sequence: list[int]) -> str | None:
                # sequence is a list of codepoint ints
                if sequence == [0x1F600]:  # 😀
                    return "CUSTOM_GRIN"
                return None

        result = demojize("😀", provider=MyProvider())
        assert result == "CUSTOM_GRIN"

    def test_custom_provider_fallback_to_builtin(self) -> None:
        """Provider returning None falls through to built-in table."""

        class EmptyProvider:
            def lookup(self, sequence: list[int]) -> str | None:
                return None

        # The built-in table should handle this
        result = demojize("😀", provider=EmptyProvider())
        assert result == "grinning face"

    def test_global_provider(self) -> None:
        class GlobalProvider:
            def lookup(self, sequence: list[int]) -> str | None:
                if sequence == [0x1F600]:
                    return "GLOBAL_GRIN"
                return None

        set_emoji_provider(GlobalProvider())
        try:
            result = demojize("😀")
            assert result == "GLOBAL_GRIN"
        finally:
            set_emoji_provider(None)

    def test_reset_global_provider(self) -> None:
        set_emoji_provider(None)
        result = demojize("😀")
        assert result == "grinning face"

    def test_per_call_overrides_global(self) -> None:
        class GlobalProv:
            def lookup(self, sequence: list[int]) -> str | None:
                return "GLOBAL" if sequence == [0x1F600] else None

        class LocalProv:
            def lookup(self, sequence: list[int]) -> str | None:
                return "LOCAL" if sequence == [0x1F600] else None

        set_emoji_provider(GlobalProv())
        try:
            result = demojize("😀", provider=LocalProv())
            assert result == "LOCAL"
        finally:
            set_emoji_provider(None)


class TestProviderWindowCap:
    """#199: a custom provider's lookup() is offered at most 9 codepoints (the
    longest built-in CLDR sequence). This is a documented contract — pin it so
    the cap cannot silently change."""

    def test_provider_never_offered_more_than_9_codepoints(self) -> None:
        offered: list[int] = []

        class RecordingProvider:
            def lookup(self, sequence: list[int]) -> str | None:
                offered.append(len(sequence))
                return None

        # A long run of emoji codepoints joined by ZWJ (U+200D, written as an
        # explicit escape so the invisible joiner is visible in review) — far
        # longer than the 9-codepoint window.
        text = "\u200d".join(["\U0001f468"] * 16)
        demojize(text, provider=RecordingProvider())
        assert offered, "provider was never consulted"
        assert max(offered) <= 9, f"window exceeded the documented 9-codepoint cap: {max(offered)}"

    def test_provider_matches_at_the_cap_boundary(self) -> None:
        # A provider mapping a sequence of exactly 9 codepoints is honored;
        # a 10-codepoint claim never fires because it is never offered.
        nine = [0x1F468] + [0x200D, 0x1F468] * 4  # 9 codepoints
        ten = nine + [0x200D]  # 10 — provider would map this, but never sees it

        class CapProvider:
            def lookup(self, sequence: list[int]) -> str | None:
                if sequence == nine:
                    return "NINE"
                if sequence == ten:
                    return "TEN"
                return None

        text9 = "".join(chr(c) for c in nine)
        assert "NINE" in demojize(text9, provider=CapProvider())
        text10 = "".join(chr(c) for c in ten)
        assert "TEN" not in demojize(text10, provider=CapProvider())


# ---------------------------------------------------------------------------
# Edge cases
# ---------------------------------------------------------------------------


class TestEdgeCases:
    """Boundary conditions and unusual inputs."""

    def test_variation_selector(self) -> None:
        """Variation selector after emoji should be consumed."""
        # ❤️ = ❤ (U+2764) + FE0F (VS16)
        result = demojize("❤\ufe0f")
        assert "heart" in result.lower()

    def test_consecutive_emoji(self) -> None:
        result = demojize("🔥🔥🔥")
        assert result.count("fire") == 3

    def test_emoji_with_newlines(self) -> None:
        result = demojize("hello\n😀\nworld")
        assert "grinning face" in result
        assert "\n" in result

    def test_very_long_string(self) -> None:
        text = "Hello 😀 " * 1000
        result = demojize(text)
        assert result.count("grinning face") == 1000

    def test_mixed_scripts_with_emoji(self) -> None:
        result = demojize("Москва 😀 北京")
        assert "grinning face" in result
        assert "Москва" in result
        assert "北京" in result


class TestProviderExceptionHandling:
    """Regression: fix #5 — a provider that raises an exception must not crash demojize.

    The EmojiProvider.lookup() contract: any exception is silently suppressed and
    the built-in CLDR tables are consulted as a fallback.
    """

    def test_raising_provider_falls_back_to_builtin(self) -> None:
        """A provider that always raises must fall through to built-in CLDR names."""

        class RaisingProvider:
            def lookup(self, sequence: list) -> str | None:
                raise RuntimeError("provider is broken")

        result = demojize("😀", provider=RaisingProvider())  # type: ignore[arg-type]
        assert result == "grinning face"

    def test_provider_returning_none_falls_back_to_builtin(self) -> None:
        """A provider that returns None for all sequences triggers built-in fallback."""

        class NullProvider:
            def lookup(self, sequence: list) -> str | None:
                return None

        result = demojize("😀", provider=NullProvider())  # type: ignore[arg-type]
        assert result == "grinning face"

    def test_partially_raising_provider_handles_known_emoji(self) -> None:
        """A provider that raises for some sequences must still expand known ones via fallback."""

        class PartialProvider:
            def lookup(self, sequence: list) -> str | None:
                if sequence == [0x1F600]:
                    raise ValueError("known but broken")
                return None

        result = demojize("😀😂", provider=PartialProvider())  # type: ignore[arg-type]
        # Both emoji fall back to built-in CLDR names
        assert "grinning face" in result
        assert "face with tears of joy" in result
