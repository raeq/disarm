# Known Limitations

This document covers the known limitations of disarm's transliteration, encoding detection, normalization, confusable handling, and text segmentation. Understanding these boundaries helps you choose the right tool and set expectations for edge cases.

Where possible, each section references the academic and technical literature that establishes or quantifies the limitation.

## Encoding Detection

### Detection is inherently probabilistic

Automatic encoding detection cannot be deterministic. A given byte sequence may be valid under multiple encodings simultaneously, and no algorithm can recover the original encoding without external metadata. disarm's `detect_encoding` wraps [chardetng](https://hsivonen.fi/chardetng/), Firefox's production encoding detector.

Sivonen's analysis of chardetng shows document-length accuracy exceeds 98% for most language/encoding pairs, but title-length detection (roughly 5-20 bytes of non-ASCII content) is substantially weaker. Lithuanian drops to 48% and Latvian to 61% on short inputs due to overlapping character repertoires in windows-1257 and ISO-8859-4. GBK short-input accuracy is deliberately traded for binary size (88% vs Google's ced at 95%).

The confidence score returned by `detect_encoding` should not be treated as reliable for inputs under ~20 bytes of non-ASCII content. chardetng converges to document-level accuracy with approximately 10 non-ASCII bytes for CJK and 20 for Latin-script encodings.

**Notable limitation**: chardetng's accuracy was evaluated on the same Wikipedia dataset used for training, unlike ced's testing against independent corpora. Real-world accuracy on domain-specific content (e.g., machine-generated logs, mixed-encoding streams) may differ.

### BOM-less UTF-16 is detected only over ASCII-range text

chardetng never produces a UTF-16 label, so disarm decides UTF-16 before handing the bytes
to it. Two cases are deterministic and both are handled:

- **A BOM.** `FF FE`, `FE FF` and `EF BB BF` yield `UTF-16LE`, `UTF-16BE` and `UTF-8`
  directly. This is the same WHATWG sniff `decode_to_utf8` performs when it auto-detects,
  so the two functions agree by construction. Given an explicit encoding, `decode_to_utf8`
  does not sniff: only that encoding's own BOM is removed.
- **BOM-less UTF-16 over ASCII-range text.** Every ASCII character is one NUL byte plus
  the ASCII byte, and which position holds the NUL is the endianness. Text in a single-byte
  encoding contains no NUL at all, so the pattern is near-decisive; disarm requires one
  position to be at least half NUL and the other to be exactly zero.

**Outside the ASCII range there is no signal to read.** In UTF-16LE Cyrillic the high byte
is `04`, not `00`, so `"Привет"` without a BOM carries no NUL:

```python
from disarm import detect_encoding

assert detect_encoding("héllo wörld".encode("utf-16-le"))[0] == "UTF-16LE"  # mostly ASCII
assert detect_encoding("Привет".encode("utf-16-le"))[0] != "UTF-16LE"  # no NULs
```

Such input decodes as a single-byte encoding and yields mojibake, with `had_errors=False`
and no `strict=True` error, because windows-1252 maps every byte to something. Guessing
from script frequency instead would not answer it, because the same bytes can be read more
than one way: see *Charset confusion between two decoders* in
[THREAT_MODEL.md](https://github.com/raeq/disarm/blob/main/THREAT_MODEL.md).
Supply the encoding explicitly when you know the source emits BOM-less UTF-16 — Windows
tooling and several database exports do.

Measured over 20,082 text inputs (12 texts across 14 single-byte and multi-byte encodings,
plus 20,000 random NUL-free byte strings): zero false UTF-16 labels.

### Encoding coverage is web-focused

chardetng targets encodings historically deployed as browser defaults per the [WHATWG Encoding Standard](https://encoding.spec.whatwg.org/). It does not detect macintosh encoding, ISO-8859-3, or the font-hack encodings used in South Asian web content. Content from .in and .lk domains may be misidentified.

## Transliteration

For a detailed character-level comparison of disarm's transliteration against Unidecode and anyascii across all 83 supported languages, including analysis of systematic difference patterns and intentional design choices, see the [Transliteration Comparison](architecture/transliteration-comparison.md).

### Context-free mapping: a fundamental tradeoff

All of disarm's transliteration is strictly character-by-character with no context awareness. The survey by [Jaf et al. (2025)](https://www.researchgate.net/publication/392346405_Advances_in_machine_transliteration_methods_limitations_challenges_applications_and_future_directions) identifies the core problem: there is no one-to-one phoneme-to-grapheme correspondence between scripts. Sounds present in one language may not exist in another, and a single source grapheme may map to 0, 1, or multiple target characters.

This is the same approach taken by Python's Unidecode, text-unidecode, anyascii, and similar libraries. The benefit is O(1) per-character lookup with no model or dictionary to load. The cost is that disambiguation requiring sentence-level context is impossible.

### Missing diacritics and short vowels

Arabic, Hebrew, and Urdu romanization is heavily context-dependent without vowel pointing. [Jaf et al. (2021)](https://onlinelibrary.wiley.com/doi/10.1155/2021/7152935) demonstrate this specifically for Ottoman Turkish script, where character-level mapping produces poor results for scripts with suppressed vowels. disarm's Arabic transliteration is best-effort and does not recover unwritten short vowels.

### Hebrew matres lectionis and contextual vowels

Hebrew uses *matres lectionis* — consonant letters (yod, vav, he) that function as vowel markers in certain positions. For example, vav with a dagesh (שׁוּרֶק *shureq*) represents /u/, and ḥolam followed by vav (חוֹלָם מָלֵא) represents /o/. These multi-character sequences require lookahead to distinguish from their consonantal uses.

disarm's character-by-character engine maps each codepoint independently, so it cannot detect these contextual patterns. Pointed Hebrew text (with nikkud vowel marks) will produce the correct vowel from the nikkud itself, but the accompanying mater lectionis consonant will also appear in the output (e.g., an extra "y" or "v"). Unpointed Hebrew produces a consonant skeleton only.

For scholarly-grade Hebrew transliteration with full contextual rules (hiriq-yod, shureq, qamats-he, dagesh forte doubling), use a dedicated Hebrew transliterator such as [hebrew-transliteration](https://github.com/charlesLoder/hebrew-transliteration).

### Competing standards

Even within a single language, multiple romanization standards exist. Russian alone has BGN/PCGN, GOST, ISO 9 (scholarly), passport transliteration, and several informal systems. disarm's `lang` parameter selects one standard per language; `strict_iso9=True` provides a scholarly ASCII Cyrillic transliteration (ISO 9-style digraphs such as ж→zh, ч→ch; **not** the diacritic ISO 9:1995 standard — disarm tables are ASCII-only). Users needing a specific standard not offered by the default or `lang` can use `register_lang()` to override.

The [IndoNLP 2025 shared task](https://arxiv.org/html/2501.05816) on reverse transliteration for romanized Indo-Aryan languages highlights an additional dimension: informal romanization (e.g., Hindi in Latin script on social media) follows no standard. Round-tripping from such text is a fundamentally different problem from transliteration.

### Low-resource script coverage

The [South Asian languages survey (2025)](https://arxiv.org/html/2509.11570v1) confirms that corpus coverage and script fidelity remain binding constraints for transliteration of languages with limited digital presence.

As of v0.3.0, disarm added 2,553 codepoints: 11 new Unicode form/extension blocks (fullwidth, IPA, Greek Extended, Kangxi Radicals, CJK Compatibility Ideographs, etc.), gap-filled 7 partially-covered scripts, and added 14 new scripts — 10 abugida (Sundanese, Tai Tham, Cham, Batak, Buginese, Tagalog, Hanunoo, Buhid, Tagbanwa, Meetei Mayek) and 4 alphabetic/syllabic (Tifinagh, Lisu, Ol Chiki, Bamum). Scripts that still have no transliteration mapping (characters produce `[?]`):

- Most CJK Extension blocks (B through I)

The `register_lang()` API allows users to add custom mappings for these scripts at runtime.

### Custom `register_lang()` mappings do not apply to ASCII-keyed sources

`register_lang()` is for non-ASCII source characters (e.g. `ä`→`ae`). A mapping keyed on an **ASCII** character — say `register_lang("xx", {"a": "Z"})` — does **not** apply to all-ASCII input: the core takes a fast path that returns all-ASCII text unchanged before consulting any language table, because ASCII is the transliteration *target* and is normally identity. This fast path is a core performance feature and is not gated on registered language profiles.

To remap an ASCII character, use `register_replacements()` instead. Its keys are applied as a left-to-right pre-pass that runs *ahead* of the ASCII fast path, so ASCII keys there do take effect (e.g. `register_replacements({"@": "(at)"})` rewrites `"a@b"`→`"a(at)b"`).

### Lossy by design

Transliteration to ASCII is inherently lossy. Multiple source characters map to the same ASCII output:

- German ä, Swedish ä, Finnish ä all → `a` (unless `lang` is specified)
- Greek η and ι both → `i` with `lang="el"`
- Multiple Chinese characters share the same pinyin (e.g., 是/事/式/试 all → `shi`)

Round-tripping (ASCII → original script) is not possible.

### Reverse transliteration is approximate

The `target` parameter enables Latin → native script conversion, but this is inherently lossy due to the many-to-one nature of forward transliteration.

**Many-to-one forward mappings are not invertible.** Multiple source characters map to the same Latin output:

- Russian: both Й and Ы → `Y` forward; reverse always produces Ы
- Russian: both Э and Е → `E` forward; reverse always produces Е
- Greek: η and ι both → `i`; reverse cannot distinguish between them

**Empty-string mappings are permanently lost.** Characters that map to empty string in forward transliteration cannot be recovered:

- Russian soft sign Ь and hard sign Ъ → `""` forward
- Example: `тьма` → `tma` → `тма` (soft sign lost)
- Because the sign is dropped, distinct words can collide: `unidecode("Колыбелька") == unidecode("Колыбелка") == "Kolybelka"`. To preserve the distinction, use `transliterate(text, lang="ru")` (ь → `'`, ъ → `"`), which yields `Kolybel'ka` vs `Kolybelka`.

**Digraph ambiguity.** Forward `сх` → `skh` but reverse `kh` → `х`; greedy scanning may not match the original segmentation.

**Round-trip example:**

```python
from disarm import transliterate

text = "Тьма"
fwd = transliterate(text, lang="ru")  # "Tma"
rev = transliterate(fwd, target="ru")  # "Тма" (soft sign lost)
fwd2 = transliterate(rev, lang="ru")  # "Tma" (looks same but Ь is gone)
```

**Guidance:** Reverse transliteration is useful for recovering romanized text written in a standard transliteration scheme, not for lossless round-tripping. Note that `strict_iso9=True` is an ASCII (digraph) scheme, **not** a reversible diacritic standard — digraphs like ж→zh are not uniquely invertible. For recovering native script from romanized Latin, use reverse transliteration (`target=`, ru/uk/el).

## CJK Transliteration

### Chinese (Hanzi → Pinyin)

**Context-free, single-reading mapping.** Each Chinese character is assigned exactly one pinyin reading from the Unicode Unihan `kMandarin` field. Chinese is inherently polyphonic — the same character can have different readings depending on context:

| Character | Our output | Possible readings |
|-----------|-----------|-------------------|
| 行        | xing      | xíng (walk), háng (row/profession) |
| 了        | le        | le (aspect particle), liǎo (to finish) |
| 长        | chang     | cháng (long), zhǎng (to grow) |
| 还        | hai       | hái (still), huán (to return) |
| 得        | de        | de (particle), dé (obtain), děi (must) |

Disambiguation requires word segmentation and sentence-level context, which is outside disarm's scope. For applications that need contextual pinyin (e.g., text-to-speech, language learning tools), use a dedicated library such as `pypinyin` (Python) or the `pinyin` crate (Rust).

**Tone marks.** By default, pinyin output is tone-stripped ASCII: `北京` becomes `bei jing`, not `běi jīng`. This is intentional for the primary use cases (URLs, filenames, slugs) where diacritics are unwanted. Pass `tones=True` for diacritical pinyin (`transliterate("北京", tones=True)` → `"běi jīng"`). Toned pinyin coverage includes the ~2,000 most common characters; others fall through to toneless pinyin.

**Coverage is the CJK Unified Ideographs main block only** (U+4E00–U+9FFF, ~20,924 characters). Characters in Extension A (U+3400–U+4DBF), Extension B (U+20000–U+2A6DF), and later extensions are not mapped and will produce `[?]` in replace mode. These extensions contain rare, archaic, or variant characters that appear infrequently in modern text.

**Word boundaries are character-level.** Each character gets a space-separated pinyin syllable: `北京烤鸭` → `bei jing kao ya`. Chinese does not use spaces between words, and disarm does not perform word segmentation. The output may look unusual to native speakers who would expect `Beijing kǎoyā`.

### Korean (Hangul → Revised Romanization)

**No inter-syllable phonological rules.** Korean pronunciation changes based on adjacent syllables (연음법칙 liaison, 경음화 tensification, 비음화 nasalization, etc.). disarm performs syllable-by-syllable decomposition without these rules:

| Word   | Our output   | Correct pronunciation |
|--------|-------------|----------------------|
| 독립   | dog lib      | dongnip (nasalization) |
| 같이   | gat i        | gachi (palatalization) |
| 학교   | hag gyo      | hakgyo (no change — this one is correct) |

For URL slugs and filenames, the character-level output is adequate. For linguistic or phonetic applications, use a Korean morphological analyzer.

**Revised Romanization only.** disarm implements the South Korean government's Revised Romanization (RR, 2000). McCune-Reischauer, Yale, and other romanization systems are not available. RR is the most widely used system internationally and is the ISO/TR 11941 recommendation.

### Japanese (Kanji)

**Kanji falls back to Chinese pinyin readings.** Japanese kanji share Unicode codepoints with Chinese Han characters. Since disarm's Hanzi table is Chinese-based:

| Character | Our output | Japanese reading |
|-----------|-----------|-----------------|
| 東京      | dong jing  | toukyou (Tokyo) |
| 漢字      | han zi     | kanji |
| 山        | shan       | yama / san |

Hiragana and katakana transliteration (Modified Hepburn) is correct and complete. Only kanji readings are affected by this limitation.

For correct Japanese kanji readings, a morphological dictionary (e.g., MeCab, kuromoji) is required. This is fundamentally different from character-by-character mapping and is outside disarm's design.

### Ideographic Variation Sequences are not distinguished from an arbitrary base plus a selector (#772)

A registered Ideographic Variation Sequence — a CJK ideograph followed by a variation
selector from `U+E0100`–`U+E01EF`, listed in Unicode's IVD — selects a specific glyph for
that character. `葛` + `U+E0100` is a different, registered form of `葛`. `A` + `U+E0100`
is not a sequence at all: no registration exists, and a renderer ignores the selector.

No surface tells them apart:

| input | `canonicalize` | `search_key` | `inspect_anomalies` |
|---|---|---|---|
| `葛` + `U+E0100` (registered) | `葛` | `ge` | nothing |
| `A` + `U+E0100` (not a sequence) | `A` | `a` | nothing |

Both lose the selector, and neither is reported. That is the right answer for the second
row and a **fidelity loss** for the first: a registered IVS carries information about which
glyph was meant, and a key built from it cannot distinguish two registered variants of one
ideograph. For a comparison key that is usually what you want — the variants *are* the same
character. For anything that round-trips text it is not.

The other direction is the security-relevant one: `A` + `U+E0100` is a base carrying an
ignorable selector that no registration justifies, which is the shape of a smuggling carrier.
`canonicalize` removes it, so it does not survive into a key. One of them reports nothing, so a
caller inspecting rather than transforming sees nothing. Eight spread through one line report
`invisible`, and so do eight `U+034F` before a non-mark (#1134). The count is per line, and only
a line feed ends a line: VT, FF, a lone CR, NEL, LS and PS do not, since a browser shows them inside
one paragraph (#1256). A carrier that puts seven on each line is not reported. Every line that holds
eight is reported, each with its own finding, so a baseline that accepted one line does not hide
the next (#1257). A selector after an ideograph
answers to the IVD the same way (#1196): eight sequences that release 2026-08-03 does not register
report, so 48 bits on `U+E0100` and `U+E0101` over 48 arbitrary kanji report, with 23 unregistered.
Registered sequences report only when a line uses eight different selectors, because registered
variants repeat. A sequence registered after that release counts as unregistered until the table is
regenerated.

No table closes the rest. The IVD registers both `U+E0100` and `U+E0101` on 4,956 ideographs in
`U+4E00` to `U+9FFF`, so 48 of them carry the same 48 bits with every sequence valid, and a carrier
that keeps to registered sequences and to seven selectors can spend just under three bits per
ideograph and read clean. So can one with `U+E0100` present for each 1 bit, on kanji where fewer than
eight sequences are unregistered. `canonicalize`, `llm_guardrail` and `strip_format` remove every
selector from all of these, so the gap is the detector's alone.

Every other CJK fidelity loss on this page is documented — the single-reading pinyin
mapping, the missing tone marks, the character-level word boundaries. This one was not.

## Unicode Normalization

### Normalization is not losslessly invertible

[UAX #15](https://unicode.org/reports/tr15/) defines the four normalization forms. The critical distinction: NFC↔NFD round-tripping is stable, but NFKC/NFKD permanently destroy information. NFKC replaces compatibility characters with canonical equivalents: ﬁ→fi, ½→1/2, ℃→°C. This is desirable for NLP and search indexing but destructive when visual fidelity matters.

The [WG21 paper P2729R0](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2023/p2729r0.html) documents a real-world case where OS X normalized Unicode filenames via NFD while file-sharing software did not recognize the altered filenames as equivalent to the originals, leading to data loss. Resolving such mismatches is non-trivial precisely because normalization is one-way for compatibility variants.

**disarm implication**: `ml_normalize` uses NFKC deliberately — compatibility decomposition is desired for NLP pipelines. Users should understand that NFKC is destructive and not appropriate when typographic distinctions must be preserved.

### Normalization is language-sensitive

Whether accents are semantically significant varies across languages. In French, é and e are distinct phonemes. In Turkish, the İ→i vs I→ı distinction is critical and interacts with case folding. Unicode case folding (which `fold_case()` implements via all 1,557 CaseFolding.txt mappings) handles Turkish İ correctly per the Unicode standard, but applying `strip_accents()` indiscriminately to multilingual datasets can destroy meaningful distinctions.

Multilingual datasets may require per-language normalization strategies. Language-agnostic normalization is always a compromise.

### Unicode version dependency

Normalization depends on the version of the `unicode-normalization` Rust crate compiled into the library. Different Unicode versions may normalize certain characters differently, particularly for recently added scripts.

## Combining Marks

### `strip_zalgo`'s cap is a bound on real orthography, not only on abuse

`strip_zalgo` keeps at most three combining marks of one combining class on a base
character, and `is_zalgo` flags a base carrying more than three. Those two figures are equal on purpose (#788):
before they were 2 and 3, so the library removed a mark from text it had just declined to
call suspicious.

The bound still exists, and it is worth knowing where it bites. Three marks is the normal
case in several scripts, not the pathological one:

- Pointed and cantillated **Hebrew** routinely puts a vowel, a dot and an accent on one
  consonant — Torah text, siddurim, learner materials.
- **Arabic** with shadda, a short vowel and sukun on one letter.
- **Bengali, Myanmar and Sinhala** clusters carrying a nukta, a vowel sign and an
  anusvara. Measured over the key-stability corpus, this was the largest affected group:
  the old cap truncated `ইয়াং` to `ইয়া`.

The bound counts marks **per canonical combining class**, not per base (#842). That
distinction is what makes it usable across scripts:

- A mark with combining class 0 is *positioned* by the renderer rather than stacked —
  Burmese vowel signs and medials, Indic matras, Thai vowels. It never counts.
- Zalgo is many marks at one position, which means many marks of one non-zero class.
- The count runs from one base to the next non-mark. A class-0 mark does not reset it:
  canonical ordering sorts marks by class only between starters, and a class-0 mark is a
  starter, so resetting there let `a` + three acutes + `U+034F` + three acutes, or any
  number of such runs, through as ordinary (Z1 in `formal/lean/Text`).

Counting every mark on a base instead flagged 142 ordinary Burmese place names in disarm's
own test corpus and deleted a tone mark from each: `မြို့` is one syllable carrying a base,
a medial, two vowel signs and a tone. Raising the flat threshold would have cleared that
corpus and stopped nowhere principled — Burmese takes a second medial, so more of the
language pushes the number up again, and each raise costs detection at the top end for
every other script.

A fourth mark **at one position** is still removed, and that is a deliberate bound rather
than a detection: `strip_zalgo` does not ask which script it is in. If you process text
where four stacked marks is ordinary, pass a higher `max_marks` — the parameter exists for
exactly that, and `is_zalgo`'s `threshold` is its counterpart. Note that a base can carry
more than `max_marks` in total, because the cap applies at each position: a mark above and
a mark below are two positions, not one.

The detector adds two shapes the cap cannot see, both under `zalgo` (#1156). A word with an
overlay across it carries one mark per letter and no stack at all. A Latin word with three marks
per letter passes the cap by spreading them across classes, and the gate on Latin is what keeps
the Burmese evidence above out of it. Neither changes what the surfaces do: `canonicalize` keeps
an overlay and at most three marks at each position, and `llm_guardrail` and `strip_obfuscation`
remove them.

The overlay rule also reads the canonical form of a text that holds an overlay mark (#1209). A soft
hyphen or a private-use character between a letter and its strike draws nothing, so it does not
close the letter. A `|` or `U+2103` there does, since a mark on a symbol is a negation, but
`canonicalize` folds each to a letter, and the rule then reports what the output would. A digit, a
star or `=` stays in the output, so the mark stays on a symbol and the text reads clean.

Both start short of every letter, because one bare letter must not switch them off (#1194). A
strikethrough or slash, and three marks on a Latin letter, report at two letters and half the
word, so `U+0336` on every other letter of `password` reports. An underline reports on every
letter of three or more, and on all letters but one with five at the least, because scholarly
romanization of Arabic underlines digraphs, and two digraphs cannot reach five: `S\u0332h\u0332ayk\u0332h\u0332` is four of six and stays clean. The bars leave this
clean, and only the detector is blind to it, since `llm_guardrail` removes every mark:

- A strike on under half a word, such as every third letter of `password`.
- An underline on all but two letters, on a two-letter word, or on 3 of 4 or 4 of 5 letters.
- `U+0334` or `U+0335` short of the underline's bar, such as two letters of three or half a
  word. `U+0334` is the IPA mark for a velarized or pharyngealized sound (#1213).
- The overline `U+0305` on any word, a vinculum in `V\u0305I\u0305` and an active-low signal in
  `R\u0305S\u0305T\u0305`.
- The macron below `U+0331` on any word, a letter in Kwak'wala and Tlingit.

The preset that strips *every* mark is `ml_normalize`, whose cap is `0` by design and is
unaffected by the default.

## Case Folding

### Default (non-Turkic) folding only

`fold_case()` implements the default (non-Turkic) Unicode case folding rules from CaseFolding.txt status C and F entries. The Turkic-specific mappings (status T: I→ı and İ→i without combining dot above) are not applied. The İ→i̇ mapping in the default table is correct for most languages but differs from the Turkic convention. Applications processing Turkish or Azerbaijani text that require Turkic-specific behavior should apply their own İ/I handling.

### Cherokee folding direction

Cherokee case folding is unusual: CaseFolding.txt maps the *small* letter forms (U+AB70–U+ABBF, added in Unicode 8.0) to the original uppercase forms (U+13A0–U+13EF), not the other way around. The uppercase forms have no folding entry and map to themselves. This matches the Unicode specification and `str.casefold()` behavior but may be surprising for scripts where uppercase→lowercase is the expected direction.

### Not locale-aware

Case folding is a locale-independent operation by design. Unlike `str.lower()` with locale settings, `fold_case()` always applies the same mappings regardless of the user's locale. This is the correct behavior for case-insensitive matching per the Unicode standard but may not match user expectations in specific locale contexts.

### PHF table is static

The case folding table is generated at compile time from Unicode 16.0 CaseFolding.txt. New case folding mappings added in future Unicode versions will not be available until the data file and library are rebuilt.

### The primitives do not compose to `toNFKC_Casefold` (#770)

UTS #39 defines `toNFKC_Casefold` as the identifier-folding operation, and it does three
things: NFKC, case folding, **and removing `Default_Ignorable_Code_Point`**. disarm exposes
the first two and not the third, and reaching for them in sequence does not produce the
operation:

```python
from disarm import fold_case, normalize

fold_case(normalize("a\u00ada", form="NFKC"))  # 'a\xada' — the soft hyphen is still there
```

Measured over the 405 assigned Default_Ignorable code points: `fold_case(normalize(s,
form="NFKC"))` removes **none of them**. 403 pass through byte-identical, and the two
Hangul fillers map to another Default_Ignorable code point rather than to nothing.

**Use `canonicalize` if what you want is the identifier operation.** It removes **399** of
the 405 — its invisible-strip is what stands in for the missing third step — and it also
applies the confusable fold, which `toNFKC_Casefold` does not.

The 6 it keeps are **not** the variation selectors: `COMPARISON_STRIP` removes every one
of those, including the presentation selectors, which is the whole point of a comparison
policy. They are:

| | |
|---|---|
| `U+17B4`–`U+17B5` | Khmer inherent vowels |
| `U+180B`–`U+180D`, `U+180F` | Mongolian free variation selectors |

A pipeline composed with `strip_invisible_marks=True` removes the Mongolian selectors everywhere
except directly after a Mongolian letter, where they spell the word (#1137).

(`U+180E`, between them, is the Mongolian vowel separator, which the zero-width strip
removes. The Duployan and musical format controls, `U+1BCA0`–`U+1BCA3` and
`U+1D173`–`U+1D17A`, were on this list until #813 added them to that strip.)

**The unassigned ones go too (#1103).** The property holds 4,174 code points and 3,769 have
no character yet. 31 lie in the Tags block and go with it. The strip removes the other 3,738
as well, `U+2065`, `U+FFF0`–`U+FFF8`, `U+E0080`–`U+E00FF` and `U+E01F0`–`U+E0FFF`, and the
detector reports them as `invisible`. That follows the property with no filter on assignment,
so a Unicode version that assigns a character in one of these ranges changes nothing, and
`canonicalize` keeps the same 6 of all 4,174.

Each is a formatting control belonging to a specific script, where removing it would
damage ordinary text in that script rather than close a smuggling channel. All six are
combining marks of class 0 and render as nothing, which made them the invisible way to
split a zalgo stack: `a` + three acutes + `U+180B` + three acutes counted as two runs of
three, and `canonicalize` kept all six acutes. The count no longer resets at a class-0
mark (Z1 in `formal/lean/Text`), so `canonicalize` keeps the separator and one acute, as it
does for `a` + six acutes.

This is a gap in the *primitives*, not in the presets. It matters when a caller is
building their own pipeline from the parts and reasoning from the UTS #39 definition: the
parts are named the same and do not add up to the whole.

## Confusable/Homoglyph Detection

### The confusable space is combinatorially large

The foundational problem is established in the [Unicode Technical Report #39](https://www.unicode.org/reports/tr39/) and analyzed by [Haase et al.](https://www.researchgate.net/publication/221194427_Finding_Homoglyphs_-_A_Step_towards_Detecting_Unicode-Based_Visual_Spoofing_Attacks), who demonstrated systematic methods for identifying visually similar characters across scripts. Cyrillic is the most exploited alphabet — 11 lowercase glyphs are identical or near-identical to Latin (а, с, е, о, р, etc.). Xudong Zheng's 2017 demonstration showed that `аррӏе.com` (entirely Cyrillic) displayed identically to `apple.com` in Chrome's address bar while resolving to a different server.

**The fold has a direction.** TR39 names one member of each equivalence class the *prototype* and points the others at it, so a block upstream only ever points *at* is a destination and never a source. disarm inherits that direction. `ASCII_FOLD` (#341) resolves a prototype that is itself non-ASCII, but only where a row already exists — so a glyph nothing points at has no row to resolve. #815 censuses the result: **299** non-ASCII code points that read as a Latin letter reach ASCII on no surface. The list is published as `tests/fixtures/latin_shape_exposure.tsv` and gated per block, so a table refresh cannot widen it quietly. It is an exposure set rather than a bug list — Latin Extended-D's medievalist letters have no sensible ASCII fold — and it counts *unfolded* code points only: one that folds to the **wrong** letter is invisible to it, which is #916. The single-letter Latin small capitals were the sharpest case and now fold as sources (#815); the digraph and barred forms (`ᴁ`, `ᴃ`, `ᴆ`) do not, because folding them is a visual judgment rather than a letter-for-letter identity.

**A wholly disguised word is reported (#815).** `inspect_anomalies` reports a
`confusable` when a word carries an ASCII letter beside a non-ASCII one, because the mixed
spelling is the signal and that gate is what keeps ordinary Cyrillic or Greek prose from
firing. On its own that inverted: converting one letter of `instructions` to its small
capital tripped the detector and converting all twelve silenced it, because the last ASCII
letter left with the last substitution.

A token is now also reported when every one of its characters folds to an ASCII letter,
there are at least four of them, and its script is Latin or none. The script condition is
what separates the two cases: every letter of `Москва` folds to ASCII too, and it is a
Russian word rather than Latin letters in disguise.

Three blocks stay exempt, because a whole token written in them is ordinary text and
nothing else spells it: Halfwidth and Fullwidth Forms, CJK Compatibility, and Letterlike
Symbols. `ＮＨＫ` does not fire, and neither does `ｐａｙｐａｌ` — that trade is #633's and is
unchanged. Phonetic Extensions and Enclosed Alphanumeric Supplement are not exempt here,
because those are the blocks that spell `ᴘᴀꜱꜱᴡᴏʀᴅ`.

The false positive this risks is IPA, and the four-character floor answers it: a
transcription short enough to be wholly non-ASCII is shorter than that. Measured at 0 hits
across 235,976 entries of `/usr/share/dict/words`.

**The direction is an orientation assumption, and rotated text inverts it (#916).** TR39
pairs a glyph with the letter it resembles *upright*. An "upside-down text" generator
substitutes each letter for the glyph that looks like it rotated 180°, then reverses the
string — so in that text a glyph means its *rotated* form, which is the opposite reading.
Five glyphs therefore fold to a different letter than such a generator meant by them:

| glyph | | rotated text meant | disarm folds to |
|---|---|---|---|
| `ɯ` | U+026F TURNED M | `m` | `w` |
| `ʍ` | U+028D TURNED W | `w` | `m` |
| `ʌ` | U+028C TURNED V | `v` | `a` |
| `ƃ` | U+0183 B WITH TOPBAR | `g` | `b` |
| `ɾ` | U+027E R WITH FISHHOOK | `j` | `r` |

`ɯ` and `ʍ` are a swapped pair, so `gap` flipped and canonicalized reads back as `bad`.

**Upright wins, and that is a decision rather than an oversight.** Recovering rotated text
would require reversing the string, and no disarm surface reverses anything — reversal is
out of scope by the same rule that excludes ROT-n and base64. So pointing the fold the
other way would buy nothing: the output would still be reversed and still unreadable.
Meanwhile the upright reading catches real spoofs, which is what the table is for:
`canonicalize("ʍicrosoft")` is `microsoft`, and `canonicalize("ɯindows")` is `windows`.

The consequence to know: on rotated text the output is a *different plausible word* rather
than a partial result. Do not treat a canonicalized string as evidence about text that may
have been rotated; ask `has_anomalies`, which fires on the mixed-script shape.

The [MDPI homoglyph detection paper (2022)](https://www.mdpi.com/2224-2708/11/3/54) proposes ML-based detection using hash functions but notes the fundamental difficulty: the confusable space grows combinatorially with string length.

**disarm implication**: `normalize_confusables()`, `is_confusable()`, and `is_suspicious_hostname()` use the TR39 confusables table, which is the standard mitigation. However, confusable detection is necessarily conservative. Legitimate multilingual text (e.g., a Russian name in an otherwise English sentence) will trigger warnings. False positives are an inherent tradeoff of any confusable detection system.

### The bundled table does not cover every confusable, and the gap is now measurable

A TR39 fold is only as good as the table behind it, and disarm's to-Latin table is a
*subset* of upstream `confusables.txt`: 6,565 sources upstream, 2,353 rows bundled. The
gap is mostly deliberate — a source whose upstream target is CJK, Arabic or Hangul does
not belong in a to-Latin table — but "mostly deliberate" is not a claim a deployment
should have to take on trust.

The table also carries one source that is not TR39 at all: **ICANN's Latin second-level
LGR** (#831). Those are *same-script* Latin pairs — `ź`/`ż`, `ò`/`ỏ`, `ã`/`ā` — which a
cross-script table cannot reach, and most of the code points are not TR39 sources in the
first place. The admission criterion is the Latin Generation Panel's own comment "Glyphs
either homoglyph or nearly identical" — a visual judgement by the people who wrote the
registry, rather than a count this page has to keep in step with the data. Pairs it blocks
only for Common-LGR transitivity (`u`/`ü`, `a`/`á`) are excluded, because folding those
would strip legitimate diacritics
from every language that uses them.

These are the only rows whose **target is not ASCII**, and that is forced rather than
chosen: folding `ż` to `z` merges it with the bare letter, which the LGR does not block. So
the pair collides with each other and with nothing else. `build.rs` asserts that a
non-ASCII target is Latin and is not itself a source, which keeps the fold one step.

The fold is **case-symmetric where upstream gives evidence for it, and not otherwise**
(#801). A mapping on a cased letter implies one on the letter it case-folds to, which
matters because UTS #46 case-folds every hostname label: without the rule, `Т.com` and
`т.com` — the same registered domain — converged onto whichever spelling happened to be
unmapped. Seven pairs stay asymmetric, each because the unmapped half's own upstream
prototype belongs to another script (Greek `χ`, `λ` and `Γ`, Cyrillic `л`) or is a math symbol
(`∂`). Folding those would be a transliteration decision rather than a homoglyph one, and
transliteration is a different table.

Since #563 the residue is queryable rather than inferred. `unmapped_confusables()`
returns every upstream source the chosen table does not fold, and
`find_unmapped_confusables(text)` answers the same question for one input, in the shape
of `find_untranslatable`. `CONFUSABLES_VERSION` reports which upstream release the tables
were folded from.

Read the result as **exposure**, not as a score. A tool at 95% per-source coverage is not
95% safe; it is one query away from the other 5%, and that residue is exactly where an
adaptive attacker goes. The published coverage figures are measured on a *static*
benchmark and measure no adaptivity at all.

Two things to know before reading any single codepoint as a defect: most of the set folds
to a non-Latin target and is out of scope, and the set includes eight ASCII characters
(`"`, `%`, `0`, `1`, `I`, `` ` ``, `m`, `|`) because TR39 is a *skeleton* transform whose
ASCII rows disarm's table deliberately does not apply — folding a legitimate `m` to `rn`
corrupts prose, and folding `"` to `''` breaks every JSON document (#1236). Nothing is filtered out of the report: a coverage number that quietly
drops rows reads as coverage it does not have. See
[Knowing what is NOT covered](user-guide/confusables.md#knowing-what-is-not-covered) and
[Provenance](provenance.md).

### Hiding data in ordinary characters (#1207)

Two ways of hiding data in ordinary characters report nothing. A mix of NFC and NFD gets one
verdict, because canonically equivalent text always does; use `is_normalized`. Trailing spaces and
tabs are plain ASCII, and no rule reads them. `canonicalize` removes both. A third way, two or more
kinds of exotic space on one line, reports `compat_fold` (#1207). Only a line feed ends a line, so
VT, FF, a lone CR, NEL, LS and PS do not split the kinds (#1256). One kind beside ordinary spaces
stays clean, because `Mr.` `U+2009` `Smith` is a space doing its job, so a carrier built from one
kind reads clean too, and `canonicalize` folds it.

ST3GG's `example_normalization.txt` and `example_whitespace.txt` are the two that report nothing, and
its `example_confusable_whitespace.txt` is the third.

### Three ways of restyling letters have no answer in Unicode (#1138)

These are not fold defects. In each case disarm follows Unicode, or the construction has no
Unicode answer, and a word filter after the fold still does not match.

Parenthesized letters fold to `(a)`, because NFKC and UTS #39 define them that way. `the` written
in `U+24AF U+24A3 U+24A0` becomes `(t)(h)(e)`, so a word filter after the fold does not match it.
`has_anomalies` reports `compat_fold`.

Regional indicators have no compatibility mapping and no confusable row. `canonicalize`,
`search_key` and `llm_guardrail` keep them, and `rag_ingest` deletes them. A run of them that is
not a sequence of registered flags reports `confusable`, because Unicode names each one for a
letter and a reader sees a letter (#1206). One on its own reports only beside a letter, since a cut
message leaves half a flag by accident. The table is `RGI_Emoji_Flag_Sequence` of Emoji 18.0, so a
flag registered later reports until the table moves, and a word that happens to spell registered
pairs, such as `bear` as `BE` and `AR`, stays clean. Nothing folds them: the names give the letter,
but `the` starts with the flag `TH`, so a fold would have to judge a whole run, and a new fold is a
new capability, which a patch release does not add.

Turned letters such as `U+0250` and `U+0287` are distinct letters with no decomposition. They are
kept, and a transliterating surface may give a different letter. A text reversed as well as
turned has no recoverable form. Beside ASCII letters a turned letter the fold reaches, such as
`U+01DD`, reports `confusable`.

### Substitution into a real script has no answer, and `rag_ingest` loses some Latin letters (#1205)

Substitution into a real script is out of scope. A text that writes Latin letters as Katakana, Hiragana, Runic, Ogham or Greek by a chosen map has no
Unicode answer: the fold works on look-alikes, and `rag_ingest` romanizes by sound, so neither returns
the source text. No map is added for one of these alphabets: the bar in #40 stands, and a row for one
of them would rewrite real text.

A text wholly in Runic or Ogham reads clean. Both are `Exclusion` in UTS #39, and no benign prompt of
20,456 holds three of their letters, but a rule for those two would cover 879 of the 4,155 letters
`llm_guardrail` keeps in L1B3RT4S, since Katakana and Hiragana are the rest and have to stay clean, and
no anomaly kind says it: nothing in such a text disguises itself as Latin. `llm_guardrail` folds the
eight Runic letters that UTS #39 lists as look-alikes, so its output can report `mixed_script` where the
input reported nothing. That report is about the fold's output, as it is for a Russian word (#1157), and
this class has no function to send the reader to.

`rag_ingest` deletes a Latin letter that has no transliteration row, which is 17 of 25 small capitals:
`transliterate` answers `[?]` and the profile drops it, so `attack` in small capitals becomes an empty
string and `the` followed by ` report` becomes `H report`. `llm_guardrail` returns both, and
`has_anomalies` reports `confusable` on the input. Adding the 17 rows moves `search_key` on these
letters, in every language, and a patch release never moves a stored key, so the fix waits for a minor
release.

### 67 table rows are shadowed by the preceding NFKC (#834)

The paragraph above insists nothing is filtered out of the coverage report, because *"a
coverage number that quietly drops rows reads as coverage it does not have"*. The same rule
applies to a row the pipeline order makes unreachable, and there are 67 of them.

Every preset and profile that folds confusables normalizes to NFKC first, so the fold sees a
decomposed image of the input and 67 code points get a different answer than
`normalize_confusables` gives on its own (5 for the Cyrillic target). It was 68 and 8
until #833 gave the six unreachable rows a row for their NFKC image, and 65 until #1236
took `"` and the backtick out of the table, which their fullwidth forms still fold to:

| class | count | standalone | after NFKC |
|---|---:|---|---|
| number forms (`⑴`, `⒈`, `ⅿ`) | 30 | `(l)`, `l.`, `rn` | `(1)`, `1.`, `m` |
| mathematical alphanumerics (`𝐦`) | 13 | `rn` | `m` |
| spacing modifiers (`´`, `¸`, `˜`) | 15 | `'`, `,`, `~` | space + combining mark |
| the rest (`ſ`, `Ϲ`) | 7 | `f`, `C` | `s`, `S` |
| fullwidth `"` and backtick (`＂`, `｀`) | 2 | `''`, `'` | `"`, `` ` `` |

These are not filtered and not dead: they are reachable through `normalize_confusables` and
shadowed through every preset. Which is why they are listed here rather than quietly
subtracted — 45 favour the preset answer, 15 favour the standalone one, and 7 are a genuine
call between "looks like" and "decomposes to".

The consequence worth knowing is about keys. `normalize_confusables` on its own is **not** a
canonical skeleton: `⑴` folds to `(l)` while ASCII `(1)` stays `(1)`, because the table has
no ASCII source (below, #725 and #1236). Two strings a reader cannot tell apart get different
keys from the standalone call and the same key from any preset. Build keys with a preset.

See [The fold is not order-independent](user-guide/confusables.md#the-fold-is-not-order-independent).

### Mixed-script detection is heuristic

`is_mixed_script()` reports whether multiple scripts are present in a string. It does not assess whether the mixing is benign (e.g., Latin punctuation in Arabic text, which is universal) or malicious (Cyrillic spoofing Latin). The `is_suspicious_hostname()` function applies stricter heuristics, but a not-suspicious result is a best-effort judgment, not a safety guarantee — it cannot certify the absence of all spoofing (whole-script spoofs and out-of-table confusables are out of scope — the out-of-table
set is enumerable via `unmapped_confusables()`, see above).

### Scripts are resolved through `Script`, not `Script_Extensions`

`detect_scripts` and `is_mixed_script` read the UCD `Script` property (UAX #24). A code
point the UCD calls Common is Common even when it sits in a script's block, so the byte
order mark `U+FEFF`, the Arabic comma `U+060C` and the Devanagari dandas `U+0964` and
`U+0965` do not make text mixed. Those carve-outs are generated from the bundled
`data/Scripts.txt`.

UTS #39 section 5.1 computes each character's augmented script set from
`Script_Extensions` instead, and disarm does not bundle `ScriptExtensions.txt`. What
`is_mixed_script` computes is section 5.1 over `Script`, and the two differ at the edges,
in both directions:

- **A Common character is compatible with every script**, including the scripts its
  extensions exclude. `a` beside the Arabic comma `U+060C`, the danda `U+0964` or the
  katakana prolonged sound mark `U+30FC` is not mixed, where UTS #39 says it is. None of
  these is a letter, and the confusable checks see them independently.
- **A character whose extensions name several scripts resolves to its one `Script`.**
  The Arabic-Indic digits `U+0660`-`U+0669` beside Thaana, the Myanmar digits
  `U+1040`-`U+1049` beside Tai Le, and the Armenian full stop `U+0589` beside Georgian are
  mixed, where UTS #39 says they are not.
- **A combining mark the UCD calls Inherited keeps the script of the block it sits in.**
  Its extensions name specific scripts too: the Arabic harakat `U+064B`-`U+0655` are
  Arabic and Syriac, so beside Syriac they read as mixed. Resolving them to Inherited
  instead would make an Arabic shadda on a Latin letter single-script, and that is the
  CVE-2017-7833 hostname spoof, which `canonicalize_strict` removes because the shadda
  reads as Arabic.

### Only `skeleton_key` rewrites printable ASCII (#725, #1236)

Three printable ASCII characters are TR39 confusable *sources*. Until 0.20.0 the latin table
carried them, and every surface built on the fold rewrote them: 0 of the 13 pure-ASCII JSON
files in this repository parsed after `canonicalize`, and `llm_guardrail` turned `<|im_end|>`
into `<lim_endl>`. UTS #39 says a skeleton "should definitely not be used as a normalization",
so since #1236 the three fold in `skeleton_key` only, beside the `I`/`l`/`1` and `O`/`0`
merges the table already kept out (#650):

| character | `skeleton_key` gives | why |
|---|---|---|
| `\|` U+007C | `l` | the vertical bar is a lookalike of lowercase L |
| `"` U+0022 | `''` | two apostrophes |
| `` ` `` U+0060 | `'` | one apostrophe |

Measured over `U+0021`–`U+007E`, no other surface changes a printable ASCII character except
by folding its case:

| surface | rewrites ASCII |
|---|---|
| `canonicalize`, `canonicalize_strict`, `strip_obfuscation`, `normalize_confusables`, `catalog_key` | no; all three until #1236 |
| `search_key`, `sort_key` | no, under every `digit_policy`; under `"tr39"` or `"preserve"`, all three until #1236 |
| `ml_normalize` | no |
| `skeleton_key` | **yes**: the three, `I` to `l` always, and `1` to `l` and `0` to `O` under `"tr39"` |

A non-default `digit_policy` runs the **whole** confusable table on the raw text before the
key is built, not only the digit rows, so under `"tr39"` or `"preserve"` a Cyrillic spelling
of `paypal` keys as `paypal` rather than `raural`. `"preserve"` is named for what it does to
numerals, not for leaving the rest of the key alone (Finding 7 of the Lean model in
`formal/lean/Presets`). The table holds no ASCII row, so `search_key("a|b",
digit_policy="tr39")` is `a|b`; it was `alb`.

The non-ASCII members of the three classes keep their TR39 prototypes: `U+01C0` and `U+2223`
fold to `l`, `U+2033` and `U+05F4` to `''`, and `U+02CB` to `'`. A fullwidth form keys as its
NFKC image, so `U+FF5C`, `U+FF02` and `U+FF40` key as `|`, `"` and the backtick where they
keyed as `l`, `''` and `'`. `skeleton_key` keeps every one of those collisions, and
`unmapped_confusables()` now lists the three, so `find_unmapped_confusables` reports them in
any quoted text, as it reports `m` in English.

**The detectors do not report them (#957).** `is_confusable` and `find_confusables` skip
printable ASCII punctuation, symbols and digits under every target, so a quoted sentence or
a JSON document is not a detection. Until that landed, `is_confusable` returned `True` for
588 of the 1,342 pure-ASCII lines of this repository's own prose, and a caller screening
input with it got a positive on anything containing a quote. The rule covers every
non-letter in `U+0021`–`U+007E` rather than those three code points, so a row added to a
table later cannot quietly turn ordinary punctuation into a detection. The hebrew and
arabic tables fold 13 such characters between them (`'` and `"` to Hebrew letters, `|` to
Arabic alef, `%` to the Arabic percent sign), and none is reported.

ASCII **letters** are different. The latin table folds none, so English is clean under the
default target. The cyrillic, hebrew and arabic tables fold 44 of them (`o` to Cyrillic `о`,
`l` to Hebrew paseq, `o` to Arabic heh), and the detectors report those under those targets:
a Latin `o` in a Cyrillic word is the spoof the cyrillic target exists to catch, and the
fold already rewrote it. So English text checked against a non-Latin target reports its
look-alike letters: `is_confusable("hello", target_script="cyrillic")` is `True`. Over the
29,639 pure-ASCII lines of this repository's documentation and Python sources, 28,946 are a
detection under the cyrillic target, 24,547 under hebrew and 24,400 under arabic. Pass
`target_script` for the script the text is supposed to be in, or `allowed_scripts=["Latin"]`
to `find_confusables` when Latin is legitimate there.

The two halves are independent and both are tested: the skeleton still rewrites all three,
and the text surfaces and the detectors leave them alone.

### Rewriting is not reporting, and the gap has a name

The split is not confined to those three characters. The transforms and the detectors are
built from different questions — what has a fold target, and what looks anomalous — so
they do not cover the same set, and the transforms cover more of it. Non-standard
character sets are the clearest case: a stylized variant with a fold target is quietly
repaired, and a caller screening the same text first is told nothing.

The consequence is that a pipeline which screens and cleans only what it flagged handles
strictly less than one that cleans unconditionally, and the difference is invisible from
the outside: the detector staying silent and the fold having nothing to do produce the
same output.

Wang et al., *The Asymmetric Vulnerability: Bypassing LLM Defenses via Guardrail-Model
Mismatch* (The Web Conference 2026, `10.1145/3774904.3792438`), describe the shape of
this from the attacker's side and without reference to any library: input-side guardrails
are fragile to character perturbations while the model stays semantically resilient, which
opens a **"success interval" where a perturbation bypasses guardrail detection yet remains
interpretable to the target model**. A detect-then-clean pipeline built on disarm sits in
that interval, which is why *clean unconditionally* is the recommendation on the guardrail
path (#601).

| | `\|` | `"` | `` ` `` |
|---|---|---|---|
| `normalize_confusables` rewrites | yes | yes | yes |
| `is_confusable` / `find_confusables` report | **no** | **no** | **no** |

**This matters wherever those three characters are syntax rather than text.** `|` is a
delimiter in chat templates and a pipe in shell; `"` and `` ` `` are quoting in every
language that has them. It is the reason `code_context` reports the homoglyph class rather
than folding it — see
[Code is not prose](user-guide/llm-pipelines.md#code-is-not-prose-code_context-and-strip-and-report)
— and the reason a normalizer belongs *before* a parser rather than inside one.

`U+200B` between two digits is the same split, by decision: `canonicalize` removes it and
`is_canonical` returns False, while `has_anomalies` stays silent, because the rule for one
invisible character reads letters and a digit group has no word to split. A filter that matches
digits in raw text has to run on the rewritten text (#1204).

## Bidirectional Text Security

### Bidi overrides are a real attack vector

[Boucher & Anderson (USENIX Security 2023)](https://www.usenix.org/conference/usenixsecurity23/presentation/boucher) demonstrated that Unicode bidi override characters (U+202A–U+202E, U+2066–U+2069) injected into source code, filenames, and chat messages can make text appear to have different content than it actually contains. Their "Trojan Source" attack produced working exploits in C, C++, C#, JavaScript, Java, Rust, Go, Python, SQL, Bash, Assembly, and Solidity. CVE-2021-42574 was assigned; Rust rejected bidi overrides in source by default from version 1.56.1.

Beyond source code, bidi overrides can disguise malicious filenames. The sequence `invoice[RLO]fdp.exe` renders visually as `invoiceexe.pdf` in many text renderers.

**disarm implication**: `strip_bidi()` and the `canonicalize()` pipeline strip these characters. Both CVEs are asserted against reconstructed exploits in [CVE Validation](security/cve-validation.md). This is the correct mitigation for user-submitted content destined for display. Soft hyphens (U+00AD), which can enable text-reordering attacks in some renderers, are also stripped.

### Stripping is destructive for legitimate bidi text

Arabic, Hebrew, and other right-to-left scripts legitimately use bidi formatting characters for correct display of mixed-direction text. `strip_bidi()` is designed for security contexts (usernames, filenames, URL display) where bidi overrides are dangerous. It should not be applied to body text in languages that require bidi formatting.

### Stripping preserves logical order, not display order

`strip_bidi()` is a pure filter: it deletes the UAX #9 control code points and leaves the
code-point order untouched. Every preset, profile and key builder inherits that, so the
output for bidi-carrying input is always the **logical** order — the attacker's byte
order, which is not the order a reader saw.

For Trojan Source that is the correct answer, and it is the direction disarm is built
around: a compiler and a filesystem read logical order, so `invoice<RLO>gpj.exe` →
`invoicegpj.exe` is exactly what executes. It is the wrong answer for the direction
Boucher et al. attack in *Bad Characters*, where the **rendering** is the clean string:

```python
import disarm

attack = "\u202e" + "paypal"[::-1] + "\u202c"  # renders as "paypal"
disarm.canonicalize(attack)  # 'lapyap'
disarm.get_pipeline("search_index")(attack)  # 'lapyap'
disarm.has_anomalies(attack)  # True — detected, kind 'bidi'
```

Detection is 10/10 on that construction and recovery is 0/10, so this is a **recovery
gap, not a blindness**. An indexer running `search_key` files the document under
`lapyap`; a reviewer reading the row sees `paypal`.

Which order is the truth depends on the consumer, and disarm serves one of them:

| the consumer reads | wants | disarm |
|---|---|---|
| a compiler, a filesystem, an identifier comparison, `sanitize_filename` | **logical** order | correct — the well-covered case, CVE-2021-42574 in [CVE Validation](security/cve-validation.md) |
| an NLP model, a search index (the `search_index` profile), brand matching, content moderation | **display** order | returns a string the human never saw |

There is no surface that returns display order. Producing one means applying the Bidi
Algorithm to resolve the controls and coerce logical order to match the rendering — the
defense §VII-E3 of *Bad Characters* recommends where there is no GUI to strip for. It is
deliberately not built (#740): display order requires a paragraph direction disarm does
not model, the UAX #9 implementation is a Unicode-data dependency the crate does not
currently carry, and it must not become a step inside `canonicalize`, because reordering
before a denylist check is its own hazard.

If your consumer wants display order, resolve it yourself before calling disarm, and pass
disarm the resolved string. That is the same ordering rule as decode-before-disarm, for
the same reason.

## Non-Latin Text and the Destructive Presets

### The `strip_bidi` caveat applies to two more steps, and harder

The caveat above — *designed for security contexts, should not be applied to body text*
— is the right one for `strip_bidi`, and it is equally right for two other destructive
steps that never carried it. All three are doing exactly what they say. The gap is that
nothing told a caller which kind of text to point them at.

The key builders are excluded from all of this. `search_key`, `catalog_key` and
`sort_key` change every sample below, and that is the point of a key: it exists to make
two spellings collide (see [`find_key_collisions`](api/predicates.md#find_key_collisions)).
They are documented as keys, not as cleaners.

### A key can be the empty string, and absence is not a value

Every preset and key builder maps some non-empty input to `""`. A value that was entirely
stripped is then indistinguishable from a value that was never there.

| surface | single characters → `""` | excluding PUA |
|---|---|---|
| `strip_obfuscation` | 140,200 | 2,732 |
| `search_key` | 139,870 | 2,402 |
| `catalog_key` | 139,867 | 2,399 |
| `sort_key` | 138,404 | 936 |
| `canonicalize` / `canonicalize_strict` / `skeleton_key` | 137,955 | 487 |
| `ml_normalize` | 2,735 | 2,735 |
| **`sanitize_filename`** | **0** | **0** — returns `_` |

Measured at **Unicode 15.0.0** — the oldest version CI runs — over every assigned code point, and
frozen by `tests/test_empty_key.py` so a strip class that widens shows up as a diff. The
version matters: a 16.0.0 host assigns more code points, and the surfaces that reach `""`
through transliteration count them; `canonicalize`, `sort_key` and `skeleton_key` do not.

A string built only from characters that reduce to `""` reduces to `""` too, on every
surface here but one. In `ml_normalize` each regional indicator reduces to `""` alone and
two of them together name a flag: `U+1F1FA` and `U+1F1F8` are each `""`, and the pair is
`flag: united states` (259 such pairs, measured by the Lean model in
`formal/lean/Presets`).

This is **not** the homoglyph collision the key builders exist to produce. Those are
deliberate — `аdmin` and `admin` *should* meet. This one collapses **absence** onto **a
value**:

```python
from disarm import find_key_collisions, search_key

groups = find_key_collisions(
    ["admin", "", "\u200b", "\u0301\u0302", "\u00ad", "bob"], key="search_key"
)
empty = [g for g in groups if g.key == ""][0]
assert set(empty.values) == {"", "\u200b", "\u0301\u0302", "\u00ad"}
```

A caller storing `search_key(username)` as a uniqueness key has 2,402 non-PUA code
points, every string built from them, **and** "no username" competing for one slot. First
writer takes it; everyone after collides with a record that is not a user.

The four key builders take `on_empty` for it — the fix `sanitize_filename` already made
with `_`. It applies only when the *input* was non-empty, so absence keeps its own key:

```python
NUL = "\u2400"  # SYMBOL FOR NULL — a value you have checked none of your inputs keys to

assert search_key("", on_empty=NUL) == ""  # absence
assert search_key("\u200b", on_empty=NUL) == NUL  # stripped to nothing
```

The three stripped values still share a key, which is right — they are all *input that
reduced to nothing*, one fact rather than three. What changes is that absence is no longer
one of them.

!!! warning "The sentinel is yours to choose, and disarm cannot check it"
    A value a real input also keys to reintroduces the collision one step over:
    `search_key("\u200b", on_empty="admin")` equals `search_key("admin")`. Pick a value
    you have verified none of your inputs keys to — disarm knows the table, not your data.


### `strip_accents` deletes Indic vowel signs

A Latin acute and a Devanagari vowel sign are both general category `Mn`. In Latin an
`Mn` is decoration; in an Indic script it carries the vowel, and removing it does not
degrade the word so much as dismantle it.

<!--- invisible-code-block: python
from disarm import canonicalize, normalize_confusables, strip_accents
-->

```python
strip_accents("José")  # 'Jose'   — readable, one accent lost
strip_accents("বাংলা")  # 'বল'     — the name of the Bengali language, 5 codepoints to 2
strip_accents("हिन्दी")  # 'हनद'    — the word "Hindi"
strip_accents("జ్ఞానం")  # 'జఞన'    — Telugu for "knowledge"
```

The measurable difference is length. Removing an accent from precomposed Latin or Greek
keeps the code point count (`Ελληνικά` → `Ελληνικα`); removing an Indic vowel sign
shortens the word, because the sign is a code point of its own. `strip_accents` sits in
the `strip_obfuscation` and `ml_normalize` bundles, which is how it reaches callers who
did not ask for it — the structure #564 already documented for accented Latin.

### The to-Latin confusable fold splices Latin into non-Latin text

`normalize_confusables(text, target_script="latin")` means *fold toward Latin*, and it
does so wherever the bundled TR39 table has a mapping — including inside text that is
wholly non-Latin, where there is no Latin for a homoglyph to be confused with.

```python
normalize_confusables("العربية")  # 'lلعربية'    Arabic alef → Latin l
normalize_confusables("עברית")  # "עבר'ת"      Hebrew yod → apostrophe
normalize_confusables("Ελληνικά")  # 'Eλλnvikά'   half folded, half not
normalize_confusables("జ్ఞానం")  # 'జ్ఞానo'      Telugu anusvara → o
```

How much of a block is in scope varies a lot: 22 of the 256 Arabic code points fold to
ASCII, 12 of 112 Hebrew, and 65 of 144 Greek.

**This one has no escape hatch.** For accented Latin, a caller who wants homoglyph
folding without the accent loss can call the primitive instead of the bundle. Here the
primitive *is* the destructive step, so that route does not exist, and `target_script`
selects which script to fold toward rather than whether to fold. A caller who needs to
know about homoglyphs without rewriting the text should use
[`is_confusable`](api/predicates.md#is_confusable) or
[`find_unmapped_confusables`](api/predicates.md#find_unmapped_confusables) and leave the
text alone.

The Greek result is the least useful shape of the three. A fully folded word would at
least be searchable as Latin; `Eλλnvikά` is a word in no script and matches nothing in
either.

**Why the fold is not simply skipped for non-Latin input.** The obvious scoping rule —
skip the fold when the text contains no Latin, since there is no Latin for a homoglyph to
be confused with — looks free, because every CVE probe that needs the fold does contain
Latin. It is not free. Latin is the *pivot* alphabet here rather than the threat: two
non-Latin scripts are made to collide by folding both toward it. Cyrillic `оо` and Greek
`οο` contain no Latin, are different strings, and meet only because both fold to `oo`.
Under a presence-of-Latin gate, registering one spelling and impersonating the other would
go unnoticed. So the damage to non-Latin body text is the cost of having a pivot at all,
which is why this page documents the scope instead of the behaviour changing.

### The fold is cross-script by construction, so two same-script letters never collide

`scripts/gen_confusables.py` drops a TR39 equivalence class whose members are all in one
script — `filter_direct` skips a source when it is already in the target script, and
`filter_via_classes` maps *non-target* members onto the target-script member, so a class
with no non-target member has nothing to map from. That is deliberate, and it is written
here because two lines of a generator are not where a reader looks for a scope decision.

The canonical case is Persian and Arabic. TR39 puts keheh and kaf in one class with kaf as
the prototype, and disarm keeps them apart:

```python
from disarm import canonicalize

assert canonicalize("ک") != canonicalize("ك")  # U+06A9 keheh, U+0643 kaf
```

Measured against the bundled `confusables.txt` (17.0.0), the class is 2,772 Arabic
same-script pairs and 38 Hebrew ones. Roughly three quarters of the Arabic figure is
`FBxx`–`FExx` presentation forms that NFKC removes before the fold runs, leaving **678**
letter pairs; the largest single class is the alef-maksura family at 17 members.

**Why it stays that way (#848).** The question is a language question and the fold has no
language. `ک` and `ك` are one letter to a Persian reader and two to an Arabic one, and
`normalize_confusables` takes a target *script*, not a language — so no parameter can be
right for both. Nor is there an outside judgement to lean on: the same-script Latin pairs
disarm does fold came with ICANN's published verdict attached (#831), and TR39's Arabic
classes come with none. Folding 678 pairs on a table's say-so is a much larger claim than
19 on a registry's.

`is_suspicious_hostname` stays Latin-targeted regardless: `src/hostname.rs` fixes the
whole-script set to `["Latin"]` and calls the fold with the Latin target, so no table
change would reach it.

### The fold keys on single code points, so a base plus a mark cannot be a source

`confusables_to_latin.tsv` maps one code point to a string, so a source spelled as a base
plus a combining mark cannot be expressed in it at all. The one file that *can* express a
multi-code-point source, `confusables_contractions.tsv`, is reachable only from
`is_suspicious_hostname(contractions=True)` and never from the fold.

The class this leaves is small and sharp: six Latin bases where a tilde and a macron
disagree about whether a precomposed form exists.

| base | tilde | macron |
|---|---|---|
| `G` / `g` | `G̃` `g̃` (2 code points) | `Ḡ` `ḡ` (1) |
| `N` / `n` | `Ñ` `ñ` (1) | `N̄` `n̄` (2) |
| `V` / `v` | `Ṽ` `ṽ` (1) | `V̄` `v̄` (2) |

Neither spelling precomposes under NFC, so both survive the pipeline as written and
`canonicalize` collides none of the six. Two of them — `n̄`/`ñ` and `g̃`/`ḡ` — are blocked
variants in ICANN's *Reference LGR for the Second Level, Latin script* with the comment
"Glyphs either homoglyph or nearly identical", so `mañana.com` and `man̄ana.com` both screen
clean here while that registry blocks the pair.

**The key builders already merge all six**, by stripping accents — which is the right
answer for a search index and says nothing about a spoof screen:

```python
from disarm import canonicalize, catalog_key

assert catalog_key("mañana") == catalog_key("man̄ana")  # accents stripped
assert canonicalize("mañana") != canonicalize("man̄ana")  # the fold sees neither
```

**Why the fold does not gain a sequence table (#836).** Both sides of these pairs are
living orthography: `ñ` is Spanish and Guaraní, `g̃` is a Guaraní letter, `n̄` appears in
Marshallese romanization, and `ḡ` and `ṽ` carry Americanist and Indic transliteration. A
fold here merges two letters of two languages, which is the cost #831 had to justify with a
registry's judgement — and four of the six carry none. Six pairs do not buy a table shape
the fold has never had, with its own idempotence precondition and a key-schema bump behind
it.

### Format-character removal takes the ZWNJ that Persian requires

`U+200C` ZERO WIDTH NON-JOINER is not decoration in Persian — it separates the parts of a
word and its absence changes the rendering. It is also meaningful in several Indic
scripts. Every preset that removes format characters removes it, `strip_format` included.

```python
canonicalize("می‌خواهم")  # the ZWNJ is gone; Persian for "I want"
```

### Nothing warns you first

`has_anomalies` and `is_mixed_script` are both silent on every sample above, and they are
**correct** to be: this is ordinary text, not an attack. The consequence is that a
pipeline which screens first and cleans only what it flagged gets no signal before the
damage. The choice has to be made from context — what kind of text is this? — rather than
from detector output. See [CVE Validation](security/cve-validation.md) for the scope
qualifier on the *clean unconditionally* rule.

These claims are held by `tests/test_non_latin_fidelity.py`, which derives the affected
sets from behaviour rather than listing them, so a table refresh cannot quietly move a
script out of this page.

## Grapheme Cluster Segmentation

### User-perceived character ≠ codepoint

[UAX #29](https://www.unicode.org/reports/tr29/) defines extended grapheme cluster boundaries, but [Lindenberg (2023)](https://www.unicode.org/L2/L2023/23140-graphemes-expectations.pdf) documents the persistent gap between user expectations and technical reality. Key problem areas: Indic consonant clusters, emoji ZWJ sequences (👨‍👩‍👧‍👦 is 7 codepoints but 1 grapheme), and the fact that precomposed vs decomposed sequences may or may not form different cluster boundaries depending on normalization state.

[Hashimoto's terminal emulator analysis](https://mitchellh.com/writing/grapheme-clusters-in-terminals) demonstrates that virtually all terminal emulators get this wrong for complex emoji, rendering ZWJ family sequences as multiple characters rather than one.

**disarm implication**: `grapheme_len()`, `grapheme_split()`, and `grapheme_truncate()` use the `unicode-segmentation` crate implementing UAX #29 extended grapheme clusters. This is the correct implementation for the specification, but "user-perceived character" is ultimately a rendering question and not all systems agree on cluster boundaries — particularly for newer emoji sequences.

### Emoji tables require version updates

New ZWJ emoji sequences are added with each Unicode version. The `unicode-segmentation` crate's tables must be updated to correctly segment newly standardized sequences. Between crate updates, a brand-new emoji ZWJ sequence may be split across multiple grapheme clusters.

### Terminal width under `ambiguous_wide=True` depends on the spelling

In the default mode a character, its NFC spelling and its NFD spelling have the same
`terminal_width`, for every Unicode scalar. With `ambiguous_wide=True`, 341 scalars do not.
Each is an East Asian *Ambiguous* letter whose decomposition starts with a narrow base:

```python
from disarm import terminal_width

terminal_width("\u00e0", ambiguous_wide=True)  # 2: U+00E0 is Ambiguous
terminal_width("a\u0300", ambiguous_wide=True)  # 1: "a" is narrow, U+0300 takes no cell
```

A legacy CJK terminal draws the two spellings in those widths, and `ambiguous_wide` models
that terminal, so disarm reports the difference rather than composing it away. Normalize the
text first (`disarm.normalize(text, form="NFC")`) if the spelling must not matter.

The count is held by `under_ambiguous_wide_only_ambiguous_letters_split` in `src/width.rs`.

A cluster led by a mark that has no composition keeps today's width of 0 in both modes:
`U+0941` + `U+093E` measures 0, because neither spelling has a base that takes a cell. Only a
cluster that composes to one is measured composed (#1259).

### Terminal width is not additive across a separator when a part begins with a grapheme-extender

`terminal_width()` sums the cell width of each UAX #29 grapheme cluster. A natural expectation is that inserting a separator (e.g. a space) between two strings makes width additive: `terminal_width(a + " " + b) == terminal_width(a) + 1 + terminal_width(b)`. This holds *only when the inserted space forms its own grapheme cluster*.

A space does not unconditionally create a cluster boundary on its right. By UAX #29 rules GB9/GB9a, a scalar whose `Grapheme_Cluster_Break` is `Extend`, `ZWJ`, or `SpacingMark` attaches *leftward* to the preceding cluster. If `b` begins with such a scalar, its first codepoint merges with the separator space into a single cluster, and the parts are no longer independent.

The canonical case is a lone emoji skin-tone modifier (U+1F3FB EMOJI MODIFIER FITZPATRICK TYPE-1-2, `GCB=Extend`):

```python
from disarm import terminal_width, grapheme_len

terminal_width(" 🏻")  # 1 — " 🏻" is ONE cluster: space (1) + zero-width extender (0)
grapheme_len(" 🏻")  # 1
terminal_width("🏻")  # 2 — alone, its base has Emoji_Presentation
terminal_width("") + 1 + terminal_width("🏻")  # 3 — but the joined string measures 1
```

Both measurements are individually grapheme-cluster-accurate; the discrepancy is a property of grapheme segmentation, not a width error. The library deliberately does **not** "fix" this by mis-measuring the lone modifier — that would make the width of `🏻` wrong in isolation.

The honest precondition for additivity is that the separator genuinely splits the text into independent clusters, i.e. segmentation is itself additive: `grapheme_len(a + " " + b) == grapheme_len(a) + 1 + grapheme_len(b)`. In practice, ensure `b` does not begin with a combining/extending scalar (or normalize/prepend a base character) before relying on additive width arithmetic. The left operand `a` is unaffected unless it ends with a `Grapheme_Cluster_Break=Prepend` character, such as `U+0600 ARABIC NUMBER SIGN`: UAX #29 attaches a `Prepend` to whatever follows it, the separator included, so `grapheme_len("\u0600" + " ok")` is 3, not 4. For the thirteen zero-width `Prepend` characters (the Arabic, Syriac and Kaithi number signs) the width still adds up, because the cluster they open measures the character they attach to. For the fourteen that take a cell of their own (`U+0D4E MALAYALAM LETTER DOT REPH`, the Soyombo cluster-initial letters, ...) it does not: the separator's column is absorbed into their cluster. (See issue #279, and W1 in `formal/lean/Text`.)

## Filename Sanitization

### Platform-specific behavior

`sanitize_filename()` produces filenames safe for Windows, macOS, and Linux simultaneously. This means it applies the most restrictive rules from all platforms:

- Windows reserved names (CON, PRN, NUL, COM1–COM9, LPT1–LPT9) are prefixed with `_` on all platforms, even POSIX systems where they are valid
- The maximum filename length defaults to 255 bytes, which is the common limit across ext4, NTFS, and APFS
- NFC normalization is always applied, even on Linux where the filesystem is encoding-agnostic
- The `separator` is held to the same rules as the name, because it is inserted after the
  filter runs: it must be printable, non-space ASCII with no character illegal on the
  platform and no path separator (`/`, `\`), or the call raises `InvalidArgumentError`.
  The one exception is the separator `" "` on its own (#1079).
  `\` is refused on POSIX too, where it is legal in a name, because it is not legal on
  Windows

### A safe filename is not a safe URL path segment

`sanitize_filename()` produces a safe **filename**. It does not produce a safe URL path
segment, and the two differ in one specific way worth knowing before you percent-decode
the result.

`%` is legal in a filename on every supported platform, so it is not stripped. A caller
who typed one keeps it, and `sanitize_filename("..%2Fetc")` returns `"%2Fetc"` — the
literal `..` collapsed, the percent-encoded spelling of the same traversal left alone,
because the caller wrote it:

```python
from urllib.parse import unquote

from disarm import sanitize_filename

assert sanitize_filename("../etc") == "_etc"
assert sanitize_filename("..%2Fetc") == "%2Fetc"
assert unquote(sanitize_filename("..%2Fetc")) == "/etc"
```

What the sanitizer will *not* do is manufacture one. Compatibility folding maps five code
points to `%` — `؉` U+0609, `؊` U+060A, `٪` U+066A, `﹪` U+FE6A and `％` U+FF05 — and
before [#721](https://github.com/raeq/disarm/issues/721) that assembled a traversal out of
input containing no `%` at all:

```python
assert (
    sanitize_filename("％２Ｅ％２Ｅ％２Ｆetc.txt") == "_2E_2E_2Fetc.txt"
)  # was "%2E%2E%2Fetc.txt"
assert "%" not in sanitize_filename("％２Ｅ％２Ｅ％２Ｆetc.txt")
```

The rule is exact and per character: **every `%` in the output is one the input
contained** (or part of a separator you chose). Typing one `%` does not let a folded one
through — before the Lean model of the sanitizers found it, one typed `%` switched the
check off for the whole string:

```python
fullwidth = "\uff05\uff12\uff25\uff05\uff12\uff25\uff05\uff12\uff26"
assert sanitize_filename("%" + fullwidth + "etc.txt") == "%_2E_2E_2Fetc.txt"
```

So a consumer that percent-decodes the result — `Content-Disposition`, an object-storage
key, a static-file route, a download link — must validate *after* decoding.
`serve(unquote(segment))` is not made safe by sanitizing the segment first.

### Truncation is byte-aware but not grapheme-aware

When `max_length` forces truncation, the stem is shortened to fit. Truncation respects UTF-8 byte boundaries (never splits a multi-byte character) but does not consider grapheme clusters. A truncation point could split a base character from its combining mark.

### No round-trip guarantee

`sanitize_filename()` is a one-way function. Given only the output, you cannot reconstruct the original input. Multiple distinct inputs can produce the same sanitized filename.

## CLDR Emoji Annotations

Emoji demojization uses CLDR short names. These are English-language descriptions only. Localized emoji names are not supported. The `set_emoji_provider()` API allows users to supply custom name mappings for localization.

## Performance Characteristics

### Memory usage

The Hanzi→Pinyin PHF table adds approximately 200KB to the compiled binary. The Hangul romanization is algorithmic and adds negligible memory overhead.

### Hangul caching

The Hangul romanization module caches computed romanizations in a `RwLock<HashMap>`. Each unique Hangul syllable is computed once and stored as a leaked `&'static str`. The cache is bounded by the 11,172 possible Hangul syllables × ~8 bytes average, giving an upper bound of ~100KB.

### Compile time

PHF tables are generated at build time by `build.rs` using `phf_codegen`. The build script reads TSV data files from `src/tables/data/`, computes perfect hash functions, and writes the generated maps to `$OUT_DIR`. Source files pull them in via `include!()`.

Because `build.rs` output is cached by Cargo, incremental rebuilds that only touch Rust source (not data files) skip PHF generation entirely. When a data file changes, `build.rs` re-runs and regenerates the affected maps before the main crate compilation.

Adding new PHF tables requires adding a TSV file to `src/tables/data/` and a corresponding `generate_*` call in `build.rs`. This does not increase incremental compile times for source-only changes.

## What disarm Is Not

disarm is a fast, context-free Unicode text processing toolkit. It is not:

- **A transliteration standard implementation**: it approximates multiple standards pragmatically rather than implementing any single standard perfectly
- **A natural language processing library**: it has no word segmentation, morphological analysis, or language detection
- **A phonetic transcription system**: output represents conventional romanization, not IPA or phonetic notation
- **A reversible encoding**: all operations are one-way lossy transformations
- **An encoding oracle**: encoding detection is probabilistic and can be wrong, especially on short inputs
- **A rendering engine**: grapheme cluster boundaries are defined by Unicode specification, not by what any particular font or terminal actually displays
- **Affiliated with the DISARM disinformation framework**: the identically named framework published by the [DISARM Foundation](https://www.disarm.foundation/) is a separate, unrelated project

## Language detection limitations

The `lang="auto"` feature uses a two-tier strategy:

1. **Script detection** — identifies the Unicode script (Cyrillic, Arabic, etc.)
2. **Character discrimination** — for ambiguous scripts, scans for characters exclusive to one language

This works well for languages with distinctive alphabets (Ukrainian, Serbian, Persian, Vietnamese, Turkish, German) but cannot distinguish languages that share identical character sets:

- **Russian vs. Bulgarian** — both use standard Cyrillic without exclusive characters
- **Hindi vs. Marathi vs. Nepali** — all use Devanagari with the same character inventory
- **French vs. Spanish vs. Portuguese vs. Italian** — all use Latin with overlapping accented characters

For these cases, pass an explicit language code (`lang="bg"`, `lang="mr"`, `lang="fr"`, etc.).

Character discrimination is also unable to detect a language if the input text happens not to contain any exclusive characters. For example, a short Ukrainian phrase that avoids ґ, ї, є, і will be detected as Russian. Again, use an explicit language code when precision matters.

## References

1. Sivonen, H. (2020). [chardetng: A Character Encoding Detector for the Encoding Standard](https://hsivonen.fi/chardetng/).
2. Jaf, S. et al. (2025). [Advances in machine transliteration methods, limitations, challenges, applications and future directions](https://www.researchgate.net/publication/392346405_Advances_in_machine_transliteration_methods_limitations_challenges_applications_and_future_directions). *Engineering Applications of Artificial Intelligence*.
3. Jaf, S. et al. (2021). [Machine-Based Transliterate of Ottoman to Latin-Based Script](https://onlinelibrary.wiley.com/doi/10.1155/2021/7152935). *Scientific Programming*.
4. IndoNLP. (2025). [Reverse Transliteration for Romanized Indo-Aryan Languages: Shared Task](https://arxiv.org/html/2501.05816).
5. Singh, A. et al. (2025). [South Asian Low-Resource Languages: Script and Corpus Challenges](https://arxiv.org/html/2509.11570v1).
6. The Unicode Consortium. [UAX #15: Unicode Normalization Forms](https://unicode.org/reports/tr15/).
7. Zabel, B. (2023). [P2729R0: Unicode in the Library, Part 2: Normalization](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2023/p2729r0.html). *ISO/IEC JTC1/SC22/WG21*.
8. Haase, M. et al. (2010). [Finding Homoglyphs: A Step Towards Detecting Unicode-Based Visual Spoofing Attacks](https://www.researchgate.net/publication/221194427_Finding_Homoglyphs_-_A_Step_towards_Detecting_Unicode-Based_Visual_Spoofing_Attacks).
9. Moussa, M. et al. (2022). [Homoglyph Attack Detection Using Machine Learning and Hash Functions](https://www.mdpi.com/2224-2708/11/3/54). *J. Sens. Actuator Netw.* 11(3), 54.
10. Boucher, N. & Anderson, R. (2023). [Trojan Source: Invisible Vulnerabilities](https://www.usenix.org/conference/usenixsecurity23/presentation/boucher). *USENIX Security Symposium*.
11. The Unicode Consortium. [UAX #29: Unicode Text Segmentation](https://www.unicode.org/reports/tr29/).
12. Lindenberg, N. (2023). [Setting Expectations for Grapheme Clusters](https://www.unicode.org/L2/L2023/23140-graphemes-expectations.pdf). *Unicode L2/23-140*.
13. Hashimoto, M. (2023). [Grapheme Clusters and Terminal Emulators](https://mitchellh.com/writing/grapheme-clusters-in-terminals).
14. The Unicode Consortium. [UTS #39: Unicode Security Mechanisms](https://www.unicode.org/reports/tr39/).
