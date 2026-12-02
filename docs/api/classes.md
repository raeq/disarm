# Classes

Stateful objects and builders for repeated or specialized text processing.

## Text

::: disarm.Text

### Usage

```python
from disarm import Text

result = (
    Text("Ünïcödé Café ☕")
    .normalize(form="NFKC")
    .demojize()
    .transliterate()
    .strip_accents()
    .fold_case()
    .value
)
assert result == "unicode cafe hot beverage"
```

Each transform method returns a **new** `Text` instance (immutable semantics, matching Python `str`). Predicates return their native type (`bool`, `list`) and do not chain.

### Chainable transforms

All core transforms are available as methods:

| Method | Returns | Description |
|---|---|---|
| `.normalize(form=)` | `Text` | Unicode normalization |
| `.normalize_confusables()` | `Text` | Replace confusable homoglyphs |
| `.strip_accents()` | `Text` | Remove diacritical marks |
| `.transliterate(lang=, ...)` | `Text` | Unicode → ASCII |
| `.fold_case()` | `Text` | Full Unicode case folding |
| `.collapse_whitespace()` | `Text` | Normalize whitespace |
| `.sanitize_filename(...)` | `Text` | Safe filename |
| `.demojize(...)` | `Text` | Emoji → text descriptions |
| `.strip_bidi()` | `Text` | Strip bidi overrides |
| `.canonicalize()` | `Text` | Security pipeline |
| `.ml_normalize(...)` | `Text` | ML/NLP pipeline |
| `.strip_format()` | `Text` | Display cleanup pipeline |
| `.catalog_key(...)` | `Text` | Catalog key pipeline |
| `.grapheme_truncate(n)` | `Text` | Truncate to n graphemes |

### Non-chaining predicates

| Method | Returns | Description |
|---|---|---|
| `.is_ascii()` | `bool` | All characters are ASCII |
| `.is_canonical(preset=)` | `bool` | Already its own canonical form (#730) |
| `.is_normalized(form=)` | `bool` | Already in normalization form |
| `.is_confusable()` | `bool` | Contains confusable homoglyphs |
| `.is_mixed_script()` | `bool` | Multiple Unicode scripts |
| `.detect_scripts()` | `list[Script]` | Scripts present |
| `.grapheme_len()` | `int` | User-perceived character count |
| `.grapheme_split()` | `list[str]` | Split into grapheme clusters |

### Result extraction

Use `.value` or `str()` to extract the underlying string:

```python
from disarm import Text

text = Text("café").strip_accents()
assert text.value == "cafe"
assert str(text) == "cafe"
```

`Text` supports `==`, `hash()`, `len()`, and `bool()` — comparing against the underlying string value.

---

## TextPipeline

::: disarm.TextPipeline

### Usage

```python
from disarm import TextPipeline

pipe = TextPipeline(
    normalize="NFC",
    confusables=True,
    strip_accents=True,
    fold_case=True,
    collapse_whitespace=True,
)

assert pipe("  Héllo Wörld  ") == "hello world"
```

### `strip_zalgo` is a cap, and `0` is not "off"

Every other step here is switched with a boolean. `strip_zalgo` takes the maximum
number of combining marks to allow per base character, so `0` allows none and removes
every diacritic in the text — including from words that were never obfuscated. Off is
`None`, which leaves the step out of the compiled pipeline altogether (#958):

```python
from disarm import TextPipeline

text = "Čeština, naïve café"

# None — the default. The step is not compiled in at all.
off = TextPipeline(strip_zalgo=None)
assert off.steps == []
assert off(text) == text

# 0 — a cap of zero marks. Every diacritic goes.
assert TextPipeline(strip_zalgo=0)(text) == "Cestina, naive cafe"

# A small positive cap runs the step and still leaves ordinary accents alone.
assert TextPipeline(strip_zalgo=3)(text) == text
```

The same literal reads the other way in [`PRESETS`](pipelines.md#presets), where
`("strip_zalgo", None)` names a step that **does** run, at its default cap.

### Execution order

Operations execute in this fixed order regardless of construction order, which is the
order `steps` reports:

1. Resolve deletions → 2. Normalize → 3. Strip zalgo → 4. Strip bidi → 5. Strip Plane 14
→ 6. Demojize → 7. Strip accents → 8. Transliterate → 9. Confusables → 10. Fold case →
11. Confusables again and 12. fold case again (only when both are on) → 13. Strip control
→ 14. Strip zero-width → 15. Strip PUA → 16. Collapse whitespace

A `TextPipeline` runs its steps once. A named profile from `get_pipeline` runs them again
until the output stops changing, so the two agree wherever one pass is already a fixed
point (see [`get_pipeline`](pipelines.md#get_pipeline)).

### Performance

The pipeline is pre-compiled at construction. Enabled steps are stored as a bitflag set — only enabled steps execute at call time.
