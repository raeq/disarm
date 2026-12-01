"""Backward-compatible aliases for drop-in replacement.

Provides:
- ``unidecode()`` — drop-in for Unidecode / text-unidecode
- ``ascii_fold`` — Elasticsearch/Solr terminology alias for strip_accents
"""

from __future__ import annotations

from disarm import find_untranslatable, strip_accents, transliterate
from disarm._boundary import InvalidArgumentError


def unidecode(text: str, errors: str = "ignore", replace_str: str = "?") -> str:
    """Drop-in replacement for ``from unidecode import unidecode``.

    Mirrors the Unidecode 1.3 signature
    ``unidecode(string, errors="ignore", replace_str="?")`` (#72), mapping
    Unidecode's *errors* values onto disarm's native error modes:

    - ``"ignore"`` (default) — drop unmapped characters.
    - ``"replace"`` — substitute each unmapped character with *replace_str*
      (Unidecode's default is ``"?"``).
    - ``"preserve"`` — keep unmapped characters verbatim.
    - ``"strict"`` — raise ``ValueError`` on the first unmapped character
      (Unidecode raises ``UnidecodeError``; this shim raises a ``ValueError``
      carrying the offending character and its index, to match Unidecode's
      ValueError-on-strict contract).

    Examples:
        >>> unidecode("café")
        'cafe'
        >>> unidecode("北亰")
        'bei jing'
        >>> unidecode("a→b", errors="replace", replace_str="?")
        'a?b'
    """
    if errors == "ignore":
        return transliterate(text, errors="ignore")
    if errors == "replace":
        return transliterate(text, errors="replace", replace_with=replace_str)
    if errors == "preserve":
        return transliterate(text, errors="preserve")
    if errors == "strict":
        # Retired the old O(n)-per-character re-transliteration hack onto the
        # native scan (#184). `find_untranslatable` returns each unmapped
        # character with its byte offset; raise on the first, reporting the
        # *character* index (Unidecode's contract). The bare `ValueError` is
        # deliberate — Unidecode's strict mode raises ValueError, and this shim
        # mimics it exactly (disarm's own native strict mode raises a
        # DisarmError; see transliterate(errors="strict")).
        untranslatable = find_untranslatable(text)
        if untranslatable:
            ch, byte_offset = untranslatable[0]
            char_index = len(text.encode("utf-8")[:byte_offset].decode("utf-8"))
            raise ValueError(f"no replacement found for character {ch!r} at index {char_index}")
        return transliterate(text)
    # Invalid `errors` argument to this shim — a disarm-owned error (#183).
    raise InvalidArgumentError(
        f"invalid value for errors: {errors!r} "
        "(expected 'ignore', 'strict', 'replace', or 'preserve')"
    )


# Elasticsearch/Solr terminology
ascii_fold = strip_accents
