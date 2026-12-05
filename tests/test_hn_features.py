"""Tests for features inspired by HN Unicode discussion: grapheme clusters,
hostname safety, NFC in filenames, and encoding detection."""

import re
import unicodedata
from pathlib import Path

import pytest

from disarm import (
    DisarmError,
    analyze_hostname,
    decode_to_utf8,
    detect_encoding,
    grapheme_len,
    grapheme_split,
    grapheme_truncate,
    sanitize_filename,
)

# ===== Grapheme Cluster Functions =====


class TestGraphemeLen:
    def test_ascii(self) -> None:
        assert grapheme_len("hello") == 5

    def test_empty(self) -> None:
        assert grapheme_len("") == 0

    def test_nfc_accented(self) -> None:
        assert grapheme_len("caf\u00e9") == 4  # precomposed é

    def test_nfd_accented(self) -> None:
        assert grapheme_len("cafe\u0301") == 4  # base e + combining accent = 1 grapheme

    def test_family_emoji(self) -> None:
        # 👩‍👩‍👧‍👦 = 4 person codepoints + 3 ZWJ
        family = "\U0001f469\u200d\U0001f469\u200d\U0001f467\u200d\U0001f466"
        assert grapheme_len(family) == 1

    def test_flag_emoji(self) -> None:
        # 🇬🇧 = 2 regional indicators, 1 grapheme
        assert grapheme_len("\U0001f1ec\U0001f1e7") == 1

    def test_skin_tone_emoji(self) -> None:
        # 👋🏽 = wave + skin tone modifier = 1 grapheme
        assert grapheme_len("\U0001f44b\U0001f3fd") == 1

    def test_hangul_precomposed(self) -> None:
        assert grapheme_len("\uac01") == 1  # precomposed syllable

    def test_hangul_decomposed(self) -> None:
        # ㄱ + ㅏ + ㄱ (jamo) should form 1 grapheme cluster
        assert grapheme_len("\u1100\u1161\u11a8") == 1

    def test_zalgo_text(self) -> None:
        # h + 10 combining marks = still 1 grapheme
        zalgo = "h" + "\u0335" * 10
        assert grapheme_len(zalgo) == 1

    def test_cuneiform(self) -> None:
        # 𒈙 is a single SMP character = 1 grapheme, 4 UTF-8 bytes
        assert grapheme_len("\U00012219") == 1

    def test_mixed_emoji_and_text(self) -> None:
        assert grapheme_len("hi 👋") == 4  # h, i, space, wave


class TestGraphemeSplit:
    def test_ascii(self) -> None:
        assert grapheme_split("abc") == ["a", "b", "c"]

    def test_nfd_keeps_cluster(self) -> None:
        parts = grapheme_split("cafe\u0301")
        assert len(parts) == 4
        assert parts[3] == "e\u0301"  # combining accent stays with base

    def test_emoji_family_is_one(self) -> None:
        family = "\U0001f469\u200d\U0001f469\u200d\U0001f467\u200d\U0001f466"
        parts = grapheme_split(family)
        assert len(parts) == 1

    def test_flag_is_one(self) -> None:
        parts = grapheme_split("\U0001f1ec\U0001f1e7")
        assert len(parts) == 1

    def test_empty(self) -> None:
        assert grapheme_split("") == []


class TestGraphemeTruncate:
    def test_basic_truncation(self) -> None:
        assert grapheme_truncate("hello world", 5) == "hello"

    def test_within_limit_unchanged(self) -> None:
        assert grapheme_truncate("hi", 10) == "hi"

    def test_zero_limit(self) -> None:
        assert grapheme_truncate("hello", 0) == ""

    def test_nfd_preserves_cluster(self) -> None:
        # "cafés" in NFD = 5 graphemes; truncate to 4 should keep accent with e
        nfd = "cafe\u0301s"
        result = grapheme_truncate(nfd, 4)
        assert result == "cafe\u0301"

    def test_emoji_not_split(self) -> None:
        family = "\U0001f469\u200d\U0001f469\u200d\U0001f467\u200d\U0001f466"
        text = family + " family"
        result = grapheme_truncate(text, 1)
        assert result == family

    def test_flag_not_split(self) -> None:
        text = "\U0001f1ec\U0001f1e7 UK"
        result = grapheme_truncate(text, 1)
        assert result == "\U0001f1ec\U0001f1e7"

    def test_hangul_not_split(self) -> None:
        # Decomposed Hangul should not be split mid-syllable
        jamo = "\u1100\u1161\u11a8"  # 1 grapheme
        text = jamo + "x"
        result = grapheme_truncate(text, 1)
        assert result == jamo


# ===== Hostname Safety =====


class TestIsSuspiciousHostname:
    def test_clean_ascii_domain_not_suspicious(self) -> None:
        details = analyze_hostname("paypal.com")
        suspicious = details.suspicious
        assert not suspicious
        assert not details.has_confusables
        assert not details.mixed_script

    def test_cyrillic_homoglyph_attack(self) -> None:
        details = analyze_hostname("\u0440\u0430ypal.com")
        suspicious = details.suspicious
        assert suspicious
        assert details.has_confusables
        assert details.mixed_script
        assert details.canonical == "paypal.com"

    def test_full_cyrillic_google(self) -> None:
        # gооgle with Cyrillic о
        details = analyze_hostname("g\u043e\u043egle.com")
        suspicious = details.suspicious
        assert suspicious
        assert details.has_confusables

    def test_punycode_not_suspicious(self) -> None:
        suspicious = analyze_hostname("xn--n3h.com").suspicious
        assert not suspicious

    def test_subdomain_checked(self) -> None:
        details = analyze_hostname("www.\u0440\u0430ypal.com")
        suspicious = details.suspicious
        assert suspicious

    def test_all_latin_not_suspicious(self) -> None:
        details = analyze_hostname("example.org")
        suspicious = details.suspicious
        assert not suspicious
        assert details.scripts == ["Latin"]

    def test_mixed_non_latin_scripts_suspicious(self) -> None:
        # #254: a label mixing two non-Latin scripts (Cyrillic я + Greek ψ) with
        # no Latin confusable used to report not-suspicious. The conservative
        # policy now flags any mixed-script label as suspicious.
        details = analyze_hostname("яψ.com")
        suspicious = details.suspicious
        assert suspicious
        assert details.mixed_script
        # The mixed-script rule, not the confusable check, is what catches this.
        assert not details.has_confusables

    def test_analysis_attributes(self) -> None:
        details = analyze_hostname("test.com")
        assert hasattr(details, "suspicious")
        assert hasattr(details, "scripts")
        assert hasattr(details, "mixed_script")
        assert hasattr(details, "has_confusables")
        assert hasattr(details, "canonical")

    # --- Regression: fix #3 — IPv6 literals must not trigger script analysis ---

    def test_ipv6_loopback_not_suspicious(self) -> None:
        """[::1] is an IPv6 literal — not an IDN hostname, must not be flagged."""
        details = analyze_hostname("[::1]")
        suspicious = details.suspicious
        assert not suspicious
        assert not details.mixed_script
        assert not details.has_confusables

    def test_ipv6_full_address_not_suspicious(self) -> None:
        """[2001:db8::1] must be treated as not-suspicious without script analysis."""
        details = analyze_hostname("[2001:db8::1]")
        suspicious = details.suspicious
        assert not suspicious
        assert details.scripts == []

    def test_ipv6_with_port_like_syntax_not_suspicious(self) -> None:
        """Bracket + colon is the distinguishing pattern for IPv6 literals."""
        suspicious = analyze_hostname("[fe80::1%eth0]").suspicious
        assert not suspicious


# ===== Encoding Detection =====


class TestDetectEncoding:
    def test_utf8_detection(self) -> None:
        enc, conf = detect_encoding("café résumé".encode())
        assert enc == "UTF-8"
        assert conf > 0.0

    def test_utf8_bom(self) -> None:
        enc, _ = detect_encoding(b"\xef\xbb\xbfhello")
        assert enc == "UTF-8"

    def test_ascii_detection(self) -> None:
        enc, _ = detect_encoding(b"hello world")
        # Pure ASCII may be detected as windows-1252 or UTF-8
        assert enc in ("UTF-8", "windows-1252")

    def test_returns_tuple(self) -> None:
        result = detect_encoding(b"test")
        assert isinstance(result, tuple)
        assert len(result) == 2
        assert isinstance(result[0], str)
        assert isinstance(result[1], float)


class TestDecodeToUtf8:
    def test_utf8_explicit(self) -> None:
        text, had_errors = decode_to_utf8("café".encode(), encoding="UTF-8")
        assert text == "café"
        assert not had_errors

    def test_latin1_explicit(self) -> None:
        latin1 = bytes([0x63, 0x61, 0x66, 0xE9])  # café in ISO-8859-1
        text, had_errors = decode_to_utf8(latin1, encoding="ISO-8859-1")
        assert text == "café"
        assert not had_errors

    def test_windows1252_explicit(self) -> None:
        # "smart quotes" in windows-1252: \x93 = ", \x94 = "
        data = bytes([0x93, 0x68, 0x65, 0x6C, 0x6C, 0x6F, 0x94])
        text, had_errors = decode_to_utf8(data, encoding="windows-1252")
        assert "\u201c" in text  # left double quote
        assert "hello" in text

    def test_shift_jis_explicit(self) -> None:
        # "テスト" in Shift-JIS
        sjis = "テスト".encode("shift_jis")
        text, had_errors = decode_to_utf8(sjis, encoding="Shift_JIS")
        assert text == "テスト"
        assert not had_errors

    def test_auto_detect(self) -> None:
        text, _ = decode_to_utf8(b"hello world")
        assert text == "hello world"

    def test_unknown_encoding_raises(self) -> None:
        with pytest.raises(DisarmError):
            decode_to_utf8(b"test", encoding="FAKE-999")

    def test_lossy_decode(self) -> None:
        # Invalid UTF-8 byte sequence decoded as UTF-8 should flag errors
        bad_utf8 = bytes([0x63, 0x61, 0x66, 0xC3])  # truncated UTF-8
        text, had_errors = decode_to_utf8(bad_utf8, encoding="UTF-8")
        assert had_errors  # replacement character used


# ===== sanitize_filename NFC normalization =====


class TestFilenameNFC:
    def test_nfd_input_produces_consistent_output(self) -> None:
        """NFD and NFC input should produce the same filename."""
        nfc = "r\u00e9sum\u00e9.pdf"  # NFC: precomposed é
        nfd = "re\u0301sume\u0301.pdf"  # NFD: e + combining accent
        assert sanitize_filename(nfc) == sanitize_filename(nfd)

    def test_macos_nfd_filename(self) -> None:
        """macOS APFS stores filenames in NFD; NFC normalization prevents mismatches."""
        # Simulated macOS NFD filename
        nfd_name = "cafe\u0301.txt"
        result = sanitize_filename(nfd_name)
        # Should produce the same result as NFC input
        nfc_name = "caf\u00e9.txt"
        assert sanitize_filename(nfc_name) == result


class TestBidiDirectionConflict:
    """#412: bidi-direction conflict fields on HostnameAnalysis."""

    def test_bidi_swap_hostname(self):
        # "varonis.com.ו.קום" — Latin subdomain on a Hebrew (RTL) domain.
        d = analyze_hostname("varonis.com.ו.קום")
        suspicious = d.suspicious
        assert suspicious
        assert d.bidi_conflict
        assert d.cross_label_script
        assert not d.mixed_script  # each label is single-script
        assert d.label_scripts[0] == ["Latin"]
        assert d.label_scripts[3] == ["Hebrew"]

    def test_benign_idn_cctld_not_direction_conflict(self):
        # google.рф — Latin under a Cyrillic ccTLD; both LTR, no reorder risk.
        d = analyze_hostname("google.рф")
        assert not d.bidi_conflict
        assert d.cross_label_script  # broader fact, not folded into suspicious

    def test_all_rtl_no_conflict(self):
        d = analyze_hostname("אתר.קום")
        assert not d.bidi_conflict
        assert not d.cross_label_script

    def test_ascii_clean(self):
        d = analyze_hostname("example.com")
        suspicious = d.suspicious
        assert not suspicious
        assert not d.bidi_conflict and not d.cross_label_script


class TestInvisibleCharacters:
    """#605: has_invisible — zero-width and format characters that carry no
    direction, so #603's bidi_control cannot see them either."""

    def test_zero_width_space_is_flagged(self):
        d = analyze_hostname("paypal\u200b.evil.com")
        suspicious = d.suspicious
        assert suspicious
        assert d.has_invisible

    def test_zero_width_space_never_survives_into_canonical(self):
        d = analyze_hostname("paypal\u200b.evil.com")
        assert d.canonical == "paypal.evil.com"

    # ZWNJ/ZWJ are flagged unconditionally: IDNA2008 CONTEXTJ permits them only in
    # narrow joining contexts a spoof screen has no reason to honour.
    INVISIBLES = [
        "\u200b",  # ZWSP
        "\u200c",  # ZWNJ
        "\u200d",  # ZWJ
        "\u2060",  # WJ
        "\u2061",  # FUNCTION APPLICATION
        "\u2062",  # INVISIBLE TIMES
        "\u2063",  # INVISIBLE SEPARATOR
        "\u2064",  # INVISIBLE PLUS
        "\ufeff",  # BOM
    ]

    @pytest.mark.parametrize("invisible", INVISIBLES)
    def test_every_invisible_is_flagged(self, invisible):
        d = analyze_hostname(f"paypal{invisible}.evil.com")
        suspicious = d.suspicious
        assert suspicious
        assert d.has_invisible

    @pytest.mark.parametrize("invisible", INVISIBLES)
    def test_no_invisible_survives_into_canonical(self, invisible):
        d = analyze_hostname(f"paypal{invisible}.evil.com")
        assert invisible not in d.canonical

    def test_mongolian_vowel_separator_is_invisible_not_a_script(self):
        # U+180E was reclassified Zs -> Cf in Unicode 6.3. It is invisible, and it
        # is not evidence that a hostname contains Mongolian.
        d = analyze_hostname("paypal\u180e.evil.com")
        suspicious = d.suspicious
        assert suspicious
        assert d.has_invisible
        assert "\u180e" not in d.canonical

    @pytest.mark.parametrize(
        ("host", "misread_as"),
        [("paypal\ufeff.evil.com", "Arabic"), ("paypal\u180e.evil.com", "Mongolian")],
    )
    def test_invisible_is_not_reported_as_a_script(self, host, misread_as):
        # #605: U+FEFF sits in the Arabic Presentation Forms block and U+180E in the
        # Mongolian block, so the script detector read each as a letter and
        # mixed_script fired. A caller keying policy on `scripts` was told this
        # ASCII-looking host contained Arabic.
        d = analyze_hostname(host)
        assert misread_as not in d.scripts
        assert d.scripts == ["Latin"]
        assert not d.mixed_script


class TestInvisibleSetDoesNotDriftFromItsDocs:
    """Drift gate: the set is spelled out in prose in three places (#605 review).

    ``src/api/safety.rs``, ``python/disarm/_api_security.py`` and ``docs/api/predicates.md``
    each enumerate the code points ``has_invisible`` covers, and none of them was
    checked against the implementation. Review caught the Rust doc comment
    omitting ``U+180E`` after ``is_zero_width`` had already gained it — the
    documentation and the behaviour disagreed and the suite stayed green.

    So the set is *derived* from behaviour here, then compared to what each file
    claims. Probing every ``Cf``/``Zs`` code point costs ~0.3s, which buys an
    exhaustive gate rather than a sampled one.
    """

    #: The zero-width singletons (#605). Literal so a change has to be deliberate.
    ZERO_WIDTH = frozenset(
        {0x200B, 0x200C, 0x200D, 0x2060, 0x2061, 0x2062, 0x2063, 0x2064, 0xFEFF, 0x180E}
    )
    #: Unicode Tags block (#610). A range, because it is one.
    TAG_BLOCK = range(0xE0000, 0xE0080)
    #: The rest of `Default_Ignorable_Code_Point` (Lean model, formal/lean/Detection,
    #: finding 8): UTS #46 deletes them all, so the screen reports them all, bidi
    #: controls aside. `tests/test_hostname_default_ignorable.py` holds the full list.
    DEFAULT_IGNORABLE = (
        *range(0x00AD, 0x00AE),
        *range(0x034F, 0x0350),
        *range(0x115F, 0x1161),
        *range(0x17B4, 0x17B6),
        *range(0x180B, 0x1810),
        *range(0x2060, 0x2070),
        *range(0x3164, 0x3165),
        *range(0xFFA0, 0xFFA1),
        *range(0xFFF0, 0xFFF9),
        *range(0x1BCA0, 0x1BCA4),
        *range(0x1D173, 0x1D17B),
        *range(0xE0000, 0xE1000),
    )
    BIDI = frozenset({0x061C, 0x200E, 0x200F, *range(0x202A, 0x202F), *range(0x2066, 0x206A)})

    @classmethod
    def documented(cls) -> frozenset:
        """The expected set, restricted to what :meth:`_derive` can afford to probe.

        #610 widened the screen to four more classes, and three of them sit outside
        ``Cf``/``Zs``: variation selectors are ``Mn``, noncharacters ``Cn``, PUA
        ``Co``. Probing those exhaustively means ~138k round trips into Rust (PUA
        alone is 137,468 code points), which is minutes, not the 0.3s this gate is
        worth. So this stays exhaustive over the format space it can afford and
        ``TestRemainingInvisibleClasses`` covers the other three by representative
        member — stated here rather than left as an unexplained gap.
        """
        return frozenset(cls.ZERO_WIDTH) | {
            cp
            for cp in (*cls.TAG_BLOCK, *cls.DEFAULT_IGNORABLE)
            if unicodedata.category(chr(cp)) in ("Cf", "Zs") and cp not in cls.BIDI
        }

    ROOT = Path(__file__).resolve().parent.parent
    #: Every file whose prose enumerates the set.
    PROSE = (
        ROOT / "src" / "api" / "safety.rs",
        ROOT / "python" / "disarm" / "_api_security.py",
        ROOT / "docs" / "api" / "predicates.md",
    )

    @staticmethod
    def _derive() -> frozenset:
        """Every code point the hostname screen actually reports as invisible."""
        found = set()
        for cp in range(0x110000):
            ch = chr(cp)
            if unicodedata.category(ch) not in ("Cf", "Zs"):
                continue
            try:
                analysis = analyze_hostname(f"paypal{ch}.evil.com")
            except DisarmError:
                continue
            if analysis.has_invisible:
                found.add(cp)
        return frozenset(found)

    def test_behaviour_matches_the_documented_set(self):
        derived = self._derive()
        documented = self.documented()
        assert derived == documented, {
            "flagged but undocumented": sorted(f"U+{c:04X}" for c in derived - documented),
            "documented but not flagged": sorted(f"U+{c:04X}" for c in documented - derived),
        }

    @pytest.mark.parametrize("path", PROSE, ids=lambda p: p.name)
    def test_prose_enumerates_the_whole_set(self, path):
        """Each file must name every code point, ranges expanded.

        ``U+200B``–``U+200D`` and ``U+2060``–``U+2064`` are written as ranges, so
        the endpoints are what appear literally; the interior points are covered
        by the range and are not required to appear on their own.
        """
        text = path.read_text(encoding="utf-8")
        named = {int(m, 16) for m in re.findall(r"U\+([0-9A-Fa-f]{4,6})", text)}
        # Endpoints of every documented range, plus the singletons. #610 added the
        # tag / variation-selector / noncharacter / PUA classes, so each file has to
        # name those too — that is the drift this gate exists to catch.
        required = {
            0x200B,
            0x200D,
            0x2060,
            0x2064,
            0xFEFF,
            0x180E,  # zero-width
            0xE0000,
            0xE007F,  # tag block
            0xFE00,
            0xFE0F,
            0xE0100,
            0xE01EF,  # variation selectors
            0xFDD0,
            0xFDEF,  # noncharacters
            0xE000,
            0xF8FF,  # private use (BMP; the plane ranges are named in prose)
            # The rest of Default_Ignorable_Code_Point: every singleton and range endpoint
            # the prose names (#1019 review).
            0x00AD,
            0x034F,
            0x115F,
            0x1160,
            0x17B4,
            0x17B5,
            0x180B,
            0x180F,
            0x206A,
            0x206F,
            0x3164,
            0xFFA0,
            0xFFF0,
            0xFFF8,
            0x1BCA0,
            0x1BCA3,
            0x1D173,
            0x1D17A,
            0xE0080,
            0xE0FFF,
        }
        missing = sorted(f"U+{c:04X}" for c in required - named)
        assert not missing, f"{path.name} omits {missing}"

    def test_invisibles_and_bidi_controls_do_not_overlap(self):
        """The two fields are documented as disjoint. Checked, not asserted in prose."""
        for cp in sorted(self.ZERO_WIDTH):
            analysis = analyze_hostname(f"paypal{chr(cp)}.evil.com")
            assert analysis.has_invisible, f"U+{cp:04X}"
            assert not analysis.bidi_control, f"U+{cp:04X} claimed by both fields"


class TestBidiControlCharacters:
    """#603: bidi_control — the UAX #9 format characters bidi_conflict cannot see."""

    # Overrides, embeddings, isolates and directional marks. IDNA2008 (RFC 5892)
    # disallows every one, so the screen fails closed on the whole set.
    CONTROLS = [
        "\u200e",
        "\u200f",
        "\u061c",  # LRM, RLM, ALM
        "\u202a",
        "\u202b",
        "\u202c",  # LRE, RLE, PDF
        "\u202d",
        "\u202e",  # LRO, RLO
        "\u2066",
        "\u2067",
        "\u2068",
        "\u2069",  # LRI, RLI, FSI, PDI
    ]

    @pytest.mark.parametrize("control", CONTROLS)
    def test_control_is_flagged(self, control):
        d = analyze_hostname(f"paypal{control}moc.evil.com")
        suspicious = d.suspicious
        assert suspicious
        assert d.bidi_control

    @pytest.mark.parametrize("control", CONTROLS)
    def test_control_never_survives_into_canonical(self, control):
        # The sharper half of #603: a caller told the name was clean must not be
        # handed a canonical form that still renders the spoof.
        d = analyze_hostname(f"paypal{control}moc.evil.com")
        assert control not in d.canonical

    def test_rlo_extension_spoof(self):
        # The exact report from #603.
        d = analyze_hostname("paypal\u202emoc.evil.com")
        suspicious = d.suspicious
        assert suspicious
        assert d.bidi_control
        assert d.canonical == "paypalmoc.evil.com"

    def test_disjoint_from_bidi_conflict(self):
        # The RLO spoof has a control and no direction conflict; the "BiDi Swap"
        # has a direction conflict and no control. Neither field subsumes the other.
        rlo = analyze_hostname("paypal\u202emoc.evil.com")
        assert rlo.bidi_control and not rlo.bidi_conflict

        swap = analyze_hostname("varonis.com.ו.קום")
        assert swap.bidi_conflict and not swap.bidi_control

    # Canonical forms pinned to their measured values: the confusable fold still
    # runs on a clean host (`рф` -> `pф`, `קום` -> `קlם`), so this also guards
    # against the #603 strip being applied where nothing should change.
    CLEAN = [
        ("paypal.com", "paypal.com"),
        ("example.co.uk", "example.co.uk"),
        ("google.рф", "google.pф"),
        ("אתר.קום", "אתר.קlם"),
    ]

    @pytest.mark.parametrize(("host", "expected_canonical"), CLEAN)
    def test_clean_hostnames_unaffected(self, host, expected_canonical):
        d = analyze_hostname(host)
        assert not d.bidi_control
        assert d.canonical == expected_canonical

    def test_ace_path_still_fails_closed(self):
        # The wire form was never the gap — the decode already rejected it. Guard
        # against a fix that accidentally relaxes it.
        suspicious = analyze_hostname("xn--paypalmoc-lh0e.evil.com").suspicious
        assert suspicious


class TestRemainingInvisibleClasses:
    """#610: tags, variation selectors, noncharacters and PUA — the classes
    #605's zero-width set did not reach."""

    CLASSES = [
        ("tag", "\U000e0001"),
        ("tag", "\U000e0061"),
        ("tag", "\U000e007f"),
        ("variation-selector", "\ufe00"),
        ("variation-selector", "\ufe0f"),
        ("variation-selector", "\U000e0100"),
        ("noncharacter", "\ufdd0"),
        ("noncharacter", "\ufffe"),
        ("noncharacter", "\U0001ffff"),
        ("pua", "\ue000"),
        ("pua", "\uf8ff"),
        ("pua", "\U000f0000"),
    ]

    @pytest.mark.parametrize(("klass", "ch"), CLASSES)
    def test_class_is_flagged(self, klass, ch):
        d = analyze_hostname(f"paypal{ch}.evil.com")
        suspicious = d.suspicious
        assert suspicious, klass
        assert d.has_invisible, klass

    @pytest.mark.parametrize(("klass", "ch"), CLASSES)
    def test_class_never_survives_into_canonical(self, klass, ch):
        d = analyze_hostname(f"paypal{ch}.evil.com")
        assert ch not in d.canonical, klass

    def test_noncharacter_is_not_reported_as_arabic(self):
        # The #605 phantom-script bug, in a class #605 did not cover. U+FDD0 sits
        # in the Arabic Presentation Forms range, so the script detector read it
        # as a letter and mixed_script fired on an ASCII-looking hostname.
        d = analyze_hostname("paypal\ufdd0.evil.com")
        assert d.scripts == ["Latin"]
        assert not d.mixed_script

    def test_tag_payload_does_not_reach_canonical(self):
        # U+E0061-U+E007A spell arbitrary Latin text invisibly. A screen that
        # returns them in `canonical` launders the payload.
        secret = "".join(chr(0xE0000 + ord(c)) for c in "evil")
        d = analyze_hostname(f"paypal{secret}.com")
        assert d.has_invisible
        assert all(c not in d.canonical for c in secret)


class TestWholeScriptConfusable:
    """#545: whole_script_confusable / label_whole_script_confusable — a graded
    signal (NOT folded into suspicious) naming the whole-script-spoof mechanism."""

    def test_attack_flagged(self):
        # аррӏе.com: every letter of the non-Latin label is a confusable → skeleton
        # "apple"; the non-TLD label is whole-script-confusable under a Latin TLD.
        d = analyze_hostname("аррӏе.com")
        assert d.whole_script_confusable
        assert d.label_whole_script_confusable == [True, False]
        assert d.canonical == "apple.com"

    def test_moskva_is_whole_script_confusable_since_801(self):
        # москва.рф moved into this class when #801 closed the case asymmetry: `м` had
        # no Latin mapping — the lowercase half of the `М` → `M` pair — so one letter
        # always survived the skeleton. With `м` → `m` the whole label skeletons to
        # `mockba`, which is what UTS #39 calls a whole-script confusable. The previous
        # answer came from a table gap, not from the label.
        #
        # The policy that decides anything is unmoved, which is the point: the flag is
        # a *detail*, and the documented caller policy below reads it together with the
        # TLD. москва.рф keeps a Cyrillic TLD, so it is not a Latin-brand spoof.
        d = analyze_hostname("москва.рф")
        assert d.whole_script_confusable
        assert d.canonical == "mockba.pф"
        assert d.label_scripts[-1] == ["Cyrillic"]

    def test_legit_non_latin_not_flagged(self):
        # Genuine non-Latin domains: at least one letter survives the Latin skeleton
        # in every label, so no label qualifies. (москва.рф moved out of this list in
        # #801 — see above.)
        for host in ("почта.рф", "госуслуги.рф", "αθήνα.gr", "אתר.קום", "例え.jp"):
            d = analyze_hostname(host)
            assert not d.whole_script_confusable, (host, d.label_whole_script_confusable)

    def test_known_fp_cctld(self):
        # яндекс.ру — the short Cyrillic ccTLD `ру` skeletons to Latin `py`, so the
        # top-level (any-label) bool over-fires. Documented graded-signal FP: the wsc
        # label is the TLD, which a `wsc(non-TLD) ∧ latin-TLD` caller policy excludes.
        d = analyze_hostname("яндекс.ру")
        assert d.label_whole_script_confusable == [False, True]
        assert d.whole_script_confusable

    def test_known_fp_real_word(self):
        # оса.рф ("wasp") → skeleton `oca`: an irreducible label-level FP (signal-
        # identical to a spoof). Pinned. The Cyrillic `.рф` TLD clears it under the
        # caller policy.
        d = analyze_hostname("оса.рф")
        assert d.label_whole_script_confusable == [True, False]
        assert d.whole_script_confusable

    def test_caller_policy_discriminates(self):
        # The documented precise policy: a non-TLD label is whole-script-confusable
        # AND the TLD (rightmost label) is Latin/ASCII. True only for the real attack.
        def spoofs_latin_brand(host: str) -> bool:
            d = analyze_hostname(host)
            tld_scripts = d.label_scripts[-1]
            latin_tld = tld_scripts in ([], ["Latin"])
            return latin_tld and any(d.label_whole_script_confusable[:-1])

        assert spoofs_latin_brand("аррӏе.com")
        # #801: the discriminator is what keeps the widened fold from costing anything
        # on legitimate domains. Both spellings of the Cyrillic-TE spoof now qualify —
        # they did not before, because `т` was unmapped and a case fold converged the
        # capital onto it — while the Cyrillic-TLD domains stay clean.
        assert spoofs_latin_brand("т.com")
        assert spoofs_latin_brand("Т.com")
        assert not spoofs_latin_brand("москва.рф")
        assert not spoofs_latin_brand("сбербанк.рф")
        for legit in ("москва.рф", "яндекс.ру", "оса.рф", "αθήνα.gr", "аррӏе.рф", "example.com"):
            assert not spoofs_latin_brand(legit), legit
