# Policy Templates

Pre-built configurations for common institutional and application workflows. Each template is a named policy profile available via `get_pipeline()`, or a recommended `TextPipeline` configuration.

---

## Using Policy Profiles

```python
from disarm import get_pipeline, list_profiles

# See all available profiles
print(list_profiles())

# Get a configured pipeline
pipe = get_pipeline("scholarly_cyrillic_iso9")
result = pipe("Москва")
```

Each call to `get_pipeline()` returns a fresh `TextPipeline` instance.

The three profiles that fold confusables — `llm_guardrail`, `normalize_web_input` and
`library_catalog_key_eu` — take the fold's `digit_policy` at construction (#646). The
default reads a confusable digit as the digit it means; `"tr39"` reads it as the letter
it resembles, which is what a spoof screen wants:

```python
from disarm import get_pipeline

# U+0A66 GURMUKHI ZERO standing in for "o"
assert get_pipeline("llm_guardrail")("g੦ogle") == "g0ogle"
assert get_pipeline("llm_guardrail", digit_policy="tr39")("g੦ogle") == "google"
```

A profile with no confusables step refuses a non-default policy rather than keeping a
setting that would never run. `rag_ingest` is the one to know about: it recovers by
transliteration, not by a fold.

---

## Available Profiles

### scholarly_cyrillic_iso9

**Use case:** Academic publishing, linguistic research, library cataloging of Cyrillic texts.

```python
pipe = get_pipeline("scholarly_cyrillic_iso9")
assert pipe("Юность") == "junost"
assert pipe("Москва") == "moskva"
```

| Property | Value |
|----------|-------|
| Steps | NFKC → strip_plane14 → transliterate (ISO 9) → fold_case → strip_control → strip_zero_width → strip_pua → collapse_whitespace |
| Output charset | UTF-8 (ISO 9 diacritics preserved before case folding) |
| Reversibility | Partially (case folding is lossy) |
| Script coverage | All Cyrillic scripts |

### library_catalog_key_eu

**Use case:** European public library catalog deduplication, bibliographic key generation.

```python
pipe = get_pipeline("library_catalog_key_eu")
assert pipe("München — Bayern") == "munchen - bayern"
assert pipe("Città di Firenze") == "citta di firenze"
```

| Property | Value |
|----------|-------|
| Steps | NFKC → strip_plane14 → strip_accents → transliterate → confusables → fold_case → confusables → fold_case → strip_control → strip_zero_width → strip_pua → collapse_whitespace |
| Output charset | ASCII |
| Reversibility | No (lossy) |
| Script coverage | All 83 language profiles |

### normalize_web_input

**Use case:** Lightweight Unicode normalization of web form input (NFKC + confusable-folding). This is *input* normalization, **not** output sanitization — it performs no escaping and is not an XSS/HTML/SQL defense (see [Threat Model](https://github.com/raeq/disarm/blob/main/THREAT_MODEL.md)). It is intentionally lighter than `canonicalize_strict()`: it strips control and zero-width characters and the Private Use Area, and keeps bidi controls, zalgo marks, the TAG block and variation selectors. Use that function for adversarial input.

!!! warning "For Latin-script input only"
    The profile folds confusables toward Latin and does not transliterate, so a non-Latin
    letter with a Latin look-alike is replaced and the rest of the word is not. Moscow in
    Cyrillic comes back as `Mockba`, Greek `Αθήνα` as `Aoήva`, and a Hebrew or Arabic word
    gains a Latin `l`. For a form that takes multilingual input, do not keep this output as
    the text. Build comparison keys with `canonicalize_strict()`, which folds the same way and
    is documented as a key for identifiers, or use a profile that transliterates first, such
    as `search_index`.

```python
pipe = get_pipeline("normalize_web_input")
assert pipe("  Hello   World  ") == "Hello World"
assert pipe("\u041c\u043e\u0441\u043a\u0432\u0430") == "Mockba"
```

| Property | Value |
|----------|-------|
| Steps | NFKC → confusables → strip_control → strip_zero_width → strip_pua → collapse_whitespace |
| Output charset | UTF-8; non-Latin letters with a Latin look-alike become Latin |
| Reversibility | No (NFKC is lossy for some characters) |
| Confusables | Folds TR39 confusable homoglyphs (not an output/injection defense) |

!!! note
    To also handle zalgo text and bidi injection, use the `canonicalize_strict()` precompiled pipeline, or pass `strip_zalgo` and `strip_bidi` to a composed `TextPipeline`. [`strip_zalgo` is a cap, and `0` removes every diacritic](api/classes.md#strip_zalgo-is-a-cap-and-0-is-not-off).

### ml_corpus_normalize

**Use case:** NLP/ML text preprocessing, corpus normalization, embedding preparation.

```python
pipe = get_pipeline("ml_corpus_normalize")
assert pipe("Héllo WÖRLD 🎉") == "hello world party popper"
```

| Property | Value |
|----------|-------|
| Steps | NFKC → strip_plane14 → demojize → strip_accents → fold_case → strip_control → strip_zero_width → strip_pua → collapse_whitespace |
| Output charset | UTF-8: no transliteration, so a script without accents keeps its letters; emoji become their English names |
| Reversibility | No (lossy) |
| Script coverage | All scripts |

### search_index

**Use case:** Full-text search index generation, cross-language search keys.

```python
pipe = get_pipeline("search_index")
assert pipe("München") == "munchen"
assert pipe("Москва") == "moskva"
```

| Property | Value |
|----------|-------|
| Steps | NFKC → strip_plane14 → strip_accents → transliterate → fold_case → strip_control → strip_zero_width → strip_pua → collapse_whitespace |
| Output charset | ASCII |
| Reversibility | No (lossy) |
| Script coverage | All 83 language profiles |

### code_context

**Use case:** Screening source code without rewriting it: the homoglyph class is reported rather than folded, because line structure, indentation and case are the contract.

The only structure-preserving profile. Every other profile ends in `collapse_whitespace`,
which folds a line break to a space by design — measured over 465 files of this repository,
all thirteen other surfaces collapse every file to a single line. It also applies no
confusable fold, and that is the design point: a fold rewrites a homoglyph inside a string
literal or an identifier, which changes what the code means. Until #1236 it also rewrote
`"`, the backtick and `|`, which broke 287 of 287 Python files. So this profile neutralizes bidi controls and most zero-width and
control characters in the text, keeps the Private Use Area, the TAG block and variation
selectors, and leaves the homoglyph class to `inspect_anomalies`, `is_confusable` and
`is_mixed_script` to report.

```python
pipe = get_pipeline("code_context")
assert pipe('x = "a" | b') == 'x = "a" | b'
```

---

### llm_guardrail

**Use case:** Screening untrusted text before it reaches a model prompt, folding homoglyphs onto the term they imitate.

Folds a spoof onto the term it imitates, which is what a screen in front of a model wants:
a Cyrillic look-alike of `paypal` becomes `paypal`. `demojize` is deliberately **off** —
glossing an attacker-chosen emoji writes attacker-chosen English into the prompt, and over
the emoji-presentation set that reaches 1,272 distinct words including `stop`, `end`, `new`,
`key` and `no`.

```python
pipe = get_pipeline("llm_guardrail")
assert pipe("раураl") == "paypal"  # Cyrillic р, а, у — folded onto the term it imitates
```

---

### rag_ingest

**Use case:** Normalizing retrieved documents for a RAG index, romanizing legitimate non-Latin text rather than folding homoglyphs onto Latin.

**Not a homoglyph screen, and the difference is easy to miss.** This profile recovers by
*transliteration*, so `Москва` becomes `Moskva` and stays retrievable, while a Cyrillic
look-alike of `paypal` romanizes to `raural` rather than folding to `paypal`. Transliterate
runs before the fold in the fixed step order, so adding a confusable step here would be a
no-op. For homoglyph-spoof folding, use `llm_guardrail`.

**It deletes a Latin letter that has no transliteration row.** `transliterate` answers `[?]` and the
profile drops it, so it deletes 17 of 25 small capitals and gives a capital for the other 8: `attack`
in small capitals becomes an empty string, where `llm_guardrail` returns `attack`. `has_anomalies`
reports `confusable` on the input, so a caller who screens first is told. Adding the rows moves
`search_key`, a stored key, so the fix waits for a minor release (#1205).

```python
pipe = get_pipeline("rag_ingest")
assert pipe("Москва") == "Moskva"  # retrievable, and the case is kept
assert pipe("раураl") == "raural"  # romanized, not folded — llm_guardrail gives "paypal"
```

---

---

## Precompiled Pipelines vs Policy Profiles

Policy profiles use `TextPipeline` (Python-configurable steps). For maximum performance and security coverage, use the **precompiled pipelines** instead — they run entirely in Rust:

| Need | Use |
|------|-----|
| Unicode input normalization | `canonicalize_strict()` |
| Catalog/bibliography keys | `catalog_key()` |
| Search index keys | `search_key()` |
| Sort-friendly keys | `sort_key()` |
| Security canonicalization | `canonicalize()` |
| ML preprocessing | `ml_normalize()` |

Policy profiles are best for **custom workflows** where you need the flexibility of `TextPipeline` parameters, or when you want symbolic profile names in configuration files.

---

## Custom Institutional Profiles

Organizations can define their own profiles by constructing `TextPipeline` directly:

```python
from disarm import TextPipeline

# Government/legal: strict ASCII, no transliteration (preserve originals)
legal_clean = TextPipeline(
    normalize="NFKC",
    confusables=True,
    fold_case=True,
    collapse_whitespace=True,
)

# Archive/museum: preserve script, minimal normalization
archive_clean = TextPipeline(
    normalize="NFC",
    collapse_whitespace=True,
)
```
