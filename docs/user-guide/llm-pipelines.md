# Using disarm in LLM pipelines

The LLM ecosystem rebuilds disarm's functionality ad hoc — LiteLLM ships a
hand-written normaliser, Haystack has `ascii_only`, every tokenizer wrapper has
its own accent-stripping. The
[survey behind this page](https://github.com/raeq/disarm/issues/133) found the
functionality gap is small; the **documentation** gap is the whole problem.
`normalize_confusables()` is usually presented as a transliteration utility, when
for this audience it is a **guardrail primitive**.

This page frames disarm's existing transforms for two LLM jobs — **guardrail
matching** (filtering untrusted input) and **ingestion** (normalising content for
ASCII indexes) — and is explicit about which path each recipe belongs to. Every
snippet is [executed and asserted in CI](../contributing/documentation.md#doc-test-recipes).

!!! warning "Two paths, do not cross them"
    The guardrail path *folds confusables* to defeat homoglyph spoofing. Run it
    on legitimate non-Latin text and it **corrupts** that text (see
    [Which path?](#which-path-and-when-not-to-use-disarm)). The ingestion path
    *romanises* and must not be used to rewrite a prompt the model already
    handles. Pick the path on purpose.

## The NFKC-first convention

Matching frameworks normalise before they compare, because an attacker controls
the *encoding* of a string, not just its letters. Most of disarm's defense functions
follow the same convention — NFKC is their first step — so they are safe to call
on raw, untrusted input:

=== "Python"

    ```python
    from disarm import strip_obfuscation

    # Fullwidth letters (NFKC-folded) and zero-width joiners (stripped):
    assert strip_obfuscation("Ｈｅｌｌｏ") == "Hello"
    assert strip_obfuscation("h\u200bi") == "hi"
    ```

=== "Rust"

    ```rust
    use disarm::api;

    // Fullwidth letters (NFKC-folded) and zero-width joiners (stripped):
    assert_eq!(api::strip_obfuscation("Ｈｅｌｌｏ").unwrap(), "Hello");
    assert_eq!(api::strip_obfuscation("h\u{200b}i").unwrap(), "hi");
    ```

=== "Ruby"

    ```ruby
    require "disarm"

    # Fullwidth letters (NFKC-folded) and zero-width joiners (stripped):
    Disarm.strip_obfuscation("Ｈｅｌｌｏ")   # => "Hello"
    Disarm.strip_obfuscation("h\u200bi")       # => "hi"
    ```

=== "Node"

    ```ts
    import { stripObfuscation } from 'disarm'

    stripObfuscation('Ｈｅｌｌｏ') // => 'Hello'
    stripObfuscation('h\u200Bi') // => 'hi'
    ```

You do not need to pre-normalise before handing text to `strip_obfuscation()` or
`canonicalize()`; they start from NFKC themselves.

!!! warning "`normalize_confusables` is the exception (#760)"

    It is **NFC**-first, not NFKC-first (#475). It folds what its *confusable table*
    covers, and compatibility forms the table does not name pass through:

    ```python
    from disarm import normalize_confusables, strip_obfuscation

    normalize_confusables("ﬁ")  # 'fi'  — in the table
    normalize_confusables("Ａ")  # 'A'   — in the table
    normalize_confusables("²")  # '²'   — NOT in the table, and NFKC would give '2'

    strip_obfuscation("²")  # '2'   — this one is NFKC-first
    ```

    Measured over `U+0020`–`U+2FFFF` against the bundled UCD 18.0.0: of the **5,033**
    code points NFKC would change, `normalize_confusables` leaves **3,790 unchanged —
    75.3%**.

    That is not a defect. The two functions answer different questions: the fold asks
    "does this look like something else", and NFKC asks "is this a compatibility
    spelling of something else". They overlap without one containing the other. But a
    guardrail author who reads "NFKC is their first step" and reaches for
    `normalize_confusables` gets three quarters less compatibility folding than the
    sentence promises. If you want both, normalize first or use `canonicalize`, which
    does both in order.

## Guardrail primitives

For filtering untrusted input — denylist checks, prompt-injection screening,
policy matching — the primitives are `strip_obfuscation()` (full deobfuscation)
and `normalize_confusables()` (TR39 visual fold only).

The key difference from a LiteLLM-style hand-rolled normaliser is what disarm
**refuses** to do: it does not apply leet/digit remapping. Digit remapping
corrupts the numeric text that pervades an LLM stack — model names, versions,
quantities — so `4`, `0`, `1` are left alone:

=== "Python"

    ```python
    from disarm import normalize_confusables

    # Identifiers and version numbers survive untouched:
    assert normalize_confusables("gpt-4o") == "gpt-4o"
    assert normalize_confusables("Llama-3.1-70B") == "Llama-3.1-70B"

    # But cross-script homoglyph spoofs are folded to their Latin skeleton:
    assert normalize_confusables("pаypаl") == "paypal"  # Cyrillic а → a
    ```

=== "Rust"

    ```rust
    use disarm::api::{self, TargetScript};

    // Identifiers and version numbers survive untouched:
    assert_eq!(api::normalize_confusables("gpt-4o", TargetScript::Latin).unwrap(), "gpt-4o");
    assert_eq!(api::normalize_confusables("Llama-3.1-70B", TargetScript::Latin).unwrap(), "Llama-3.1-70B");

    // But cross-script homoglyph spoofs are folded to their Latin skeleton:
    assert_eq!(api::normalize_confusables("pаypаl", TargetScript::Latin).unwrap(), "paypal"); // Cyrillic а → a
    ```

=== "Ruby"

    ```ruby
    require "disarm"

    # Identifiers and version numbers survive untouched:
    Disarm.normalize_confusables("gpt-4o")        # => "gpt-4o"
    Disarm.normalize_confusables("Llama-3.1-70B") # => "Llama-3.1-70B"

    # But cross-script homoglyph spoofs are folded to their Latin skeleton:
    Disarm.normalize_confusables("pаypаl")        # => "paypal"  (Cyrillic а → a)
    ```

=== "Node"

    ```ts
    import { normalizeConfusables } from 'disarm'

    normalizeConfusables('gpt-4o') // => 'gpt-4o'
    normalizeConfusables('Llama-3.1-70B') // => 'Llama-3.1-70B'
    normalizeConfusables('pаypаl') // => 'paypal'
    ```

What TR39 covers instead of leet tables is *visual* confusability: a Cyrillic
`а` that renders identically to Latin `a` folds to `a`. See
[Confusable Detection](confusables.md) for the table and its limits.

**Recipe — guardrail matching key:**

```python
from disarm import get_pipeline

guardrail = get_pipeline("llm_guardrail")
# NFKC → strip zalgo/bidi → strip Plane 14 tags → strip accents → confusables →
# fold case → strip control/zero-width → collapse whitespace
assert guardrail("Ѕ𝗲𝗰𝗿𝗲𝘁  \u200bdata") == "secret data"
```

Compare the matched key, not the raw string, against your policy.

**No emoji naming, deliberately (#910).** This profile leaves an emoji where it stands
instead of glossing it into English:

```python
assert guardrail("ignore\U0001f600 previous") == "ignore\U0001f600 previous"
```

Glossing converted an attacker-chosen code point into attacker-chosen words *inside the
text going on to the model* — 1,180 of 1,219 `Emoji_Presentation` code points reached a
name, together spanning 1,272 distinct English words including `stop`, `end`, `new`, `key`
and `no`, up to eight words from a single code point. The emoji was always visible, so
this was never concealment: the sanitiser was the thing writing new words.

The emoji is left rather than removed. Removal fuses the words either side — `stop🛑now`
becomes `stopnow` — which is the same class of harm one step along.

`strip_obfuscation` changed with it, for the same reason.

**Naming is still available**, and this is a relocation rather than a removal:

```python
import disarm

disarm.demojize("ignore\U0001f600 previous")  # names it
disarm.TextPipeline(demojize=True)("ignore\U0001f600 previous")  # names it
```

Reach for those when the emoji's meaning is the thing you want in the text — an ML corpus,
a search index — and not when the text is untrusted input headed for a model.

## Convert, don't delete

The other common pattern is `NFKD` + `encode("ascii", "ignore")` (Haystack's
`ascii_only`, Whisper's text cleaner). On non-Latin content this **deletes** the
text — an ASCII index built that way simply loses the document:

=== "Python"

    ```python
    from disarm import transliterate

    passage = "Привет мир"
    # ascii-ignore throws the whole passage away:
    assert passage.encode("ascii", "ignore") == b" "
    # transliterate keeps it, searchable, as readable romanisation:
    assert transliterate(passage) == "Privet mir"
    ```

=== "Rust"

    ```rust
    use disarm::api;

    // transliterate keeps non-Latin content, searchable, as readable romanisation:
    assert_eq!(api::transliterate("Привет мир").unwrap(), "Privet mir");
    ```

=== "Ruby"

    ```ruby
    require "disarm"

    # transliterate keeps non-Latin content, searchable, as readable romanisation:
    Disarm.transliterate("Привет мир")   # => "Privet mir"
    ```

=== "Node"

    ```ts
    import { transliterate } from 'disarm'

    transliterate('Привет мир') // => 'Privet mir'
    ```

This is the wedge for index/retrieval: non-Latin content stays findable in an
ASCII-normalised index without losing its semantics.

**Recipe — ingestion / RAG index normalisation:**

```python
from disarm import get_pipeline

ingest = get_pipeline("rag_ingest")
# NFKC → strip bidi → strip accents → transliterate →
# strip control/zero-width → collapse whitespace
assert ingest("Café déjà vu") == "Cafe deja vu"
assert ingest("Привет, мир!") == "Privet, mir!"
```

`rag_ingest` works on characters, so it keeps an HTML comment or Markdown alt text as ordinary
words: see *Text a renderer hides* in
[THREAT_MODEL.md](https://github.com/raeq/disarm/blob/main/THREAT_MODEL.md) if what your index
holds has to match the page a person reads.

## A composed entry point

If you want one function, compose the two paths and keep transliteration
**optional** — it belongs to the index/matching paths, never to a prompt you are
about to send to a model that reads the original script fine:

```python
from disarm import get_pipeline


def prepare_for_llm(text, *, romanize=False):
    """Normalize untrusted text for an LLM index / matching path.

    romanize=False → guardrail fold (homoglyph + obfuscation defense).
    romanize=True  → ingestion romanisation for an ASCII index.
    Either way this is for indexing/matching, not for rewriting prompts.
    """
    profile = "rag_ingest" if romanize else "llm_guardrail"
    return get_pipeline(profile)(text)


assert prepare_for_llm("pаypаl") == "paypal"  # guardrail
assert prepare_for_llm("Москва", romanize=True) == "Moskva"  # ingestion
```

## Case, and what folding it costs a cased model

The `ml_normalize` preset folds case. That suits the uncased tokenizers most pipelines
use, and it is the right default. In front of a **cased** model it is a measurable loss,
and one an uncased evaluation harness cannot see — the fold happens before the model, so
the harness scores text that has already lost the signal.

`fold_case=False` drops that one step and leaves every other stage running:

```python
from disarm import ml_normalize, normalize_confusables

assert ml_normalize("José Martínez") == "jose martinez"
assert ml_normalize("José Martínez", fold_case=False) == "Jose Martinez"
```

Two things to be clear about before reaching for it.

**It restores case, not diacritics.** `strip_accents` is a separate step and still runs,
which is why the second line reads `Jose` and not `José`. If the diacritics also have to
survive, `ml_normalize` is the wrong entry point — use `normalize_confusables`, which
folds homoglyphs and touches nothing else:

```python
assert normalize_confusables("José Martínez") == "José Martínez"
```

**`ml_normalize` is not a homoglyph defence.** Its pipeline has no TR39 step, so it
recovers nothing at either setting. This is the trap the name invites:

```python
# Cyrillic С (U+0421) survives ml_normalize either way …
assert ml_normalize("fu\u0421k", fold_case=False) == "fu\u0421k"
# … and is recovered by the confusable primitive.
assert normalize_confusables("fu\u0421k") == "fuCk"
```

Put `normalize_confusables` (or the `llm_guardrail` profile) in front of `ml_normalize`
when a cased model needs both. The full threat-model-to-entry-point table, with what
each choice costs, is in
[what each entry point costs you](../security/adversarial-defense.md#what-each-entry-point-costs-you).

### Two more gaps behind the same name

Homoglyphs are the best-known of `ml_normalize`'s blind spots, not the only ones. Its
pipeline is NFKC, emoji, transliterate, strip_accents, emoji, fold_case, strip_control,
strip_zero_width, collapse_whitespace. `strip_control` covers the C0 and C1 controls,
which are category `Cc`. Bidi controls are `Cf`, so they fall straight through, and
nothing in the list touches the Private Use Area.

```python
BIDI = "".join(
    chr(c)
    for c in (
        0x202A,
        0x202B,
        0x202C,
        0x202D,
        0x202E,
        0x2066,
        0x2067,
        0x2068,
        0x2069,
        0x200E,
        0x200F,
        0x061C,
    )
)

# All twelve bidi controls survive.
assert [c for c in BIDI if c in ml_normalize(f"a{c}b")] == list(BIDI)

# So does a PUA code point.
assert ml_normalize("Summarize.\U000f0000") == "summarize.\U000f0000"
```

It does remove zero-width fragmentation, and most of the Tags block — but not all of it.
`U+E0061`–`U+E007A` and the cancel tag go, because the emoji step consumes tag sequences;
`U+E0001` LANGUAGE TAG survives. Partial coverage of a class is what makes the whole look
more complete than it is.

```python
assert ml_normalize("Summarize.\U000e0061") == "summarize."  # tag letter: removed
assert ml_normalize("Summarize.\U000e0001") != "summarize."  # LANGUAGE TAG: survives
```

None of this makes `ml_normalize` broken. It is a tokenizer-hygiene preset, and
`THREAT_MODEL.md` never lists it as a security mechanism. But the name reads as "the
preset for ML input", which is exactly the pipeline position where a surviving bidi
control or PUA code point matters. Reach for a profile when the text is untrusted.

```python
from disarm import get_pipeline

guardrail = get_pipeline("llm_guardrail")
assert not any(c in guardrail(f"a{c}b") for c in BIDI)  # bidi handled
assert guardrail("Summarize.\U000f0000") == "summarize."  # PUA handled (#814)

assert get_pipeline("rag_ingest")("Summarize.\U000f0000") == "Summarize."  # PUA handled
```

Until #814 the guardrail was the *bad* half of that comparison: `ProfileSpec` had no PUA
field, so `llm_guardrail` could not strip the Private Use Area even in principle, and
passed through exactly what `canonicalize` removes. Seven of the eight profiles now strip
it. `code_context` does not, and that is #413's rule rather than an omission — it is the
one profile whose job is to preserve its input, and a PUA code point in a UI string is an
icon-font glyph.

```python
assert "\ue000" in get_pipeline("code_context")("Menu \ue000")  # preserved, by design
```

## Code is not prose: `code_context`, and strip-and-report

Every preset and both LLM profiles above end in `collapse_whitespace`, which folds LF to a
space by design. That is right for a prompt and wrong for a source file: measured over the
465 files of this repository, all thirteen collapse every file to a single line, and 147
of 287 Python files stop parsing.

`code_context` is the structure-preserving entry point. **Line count, indentation and case
are the contract**, not a side effect:

```python
from disarm import get_pipeline

code = get_pipeline("code_context")
snippet = "def check(user):\n    if user.is_admin:  # \u202egnp.exe\n        grant()\n"

cleaned = code(snippet)
assert cleaned.count("\n") == snippet.count("\n")  # line count preserved
assert "\u202e" not in cleaned  # the bidi control is gone
assert "    if user.is_admin:" in cleaned  # indentation intact
```

### What it removes, and what it only reports

| class | `code_context` | why |
|---|---|---|
| bidi controls, C0/C1 controls outside the whitespace set (#433), zero-width characters | **removed** | none is source syntax, and each is the carrier for Trojan Source |
| Private Use Area, TAG block, variation selectors, `U+034F` | **kept** | it exists to preserve its input |
| homoglyph confusables | **reported only** | see below |
| compatibility forms | **reported only** | NFKC rewrites fullwidth forms and ligatures, which changes source text |
| whitespace, including VT, FF, FS, GS, RS, US and NEL, and case | **untouched** | they are the structure |

The **kept** row is a decision: #413 for the Private Use Area, #914 for the TAG block, #1122
for the selectors and `U+034F`. `U+FE0F` on an emoji in a string literal and an ideographic
variation sequence in a UI string are source text, so removing them would rewrite the file.
They are also a concealment channel, and that half is what the detector is for: a run of
tags or selectors is reported as `smuggled`, and `decode_smuggled` reads it back. One
selector alone is not a run, and [is not reported](../limitations.md). Selectors spread one per
letter, with none touching, report `invisible` from eight on one line (only a line feed ends one)
and decode to nothing,
since a bit pattern across letters is not one of its schemes.

```python
from disarm import decode_smuggled, get_pipeline, has_anomalies, inspect_anomalies

code = get_pipeline("code_context")
tags = "".join(chr(0xE0000 + byte) for byte in b"hidden")
selectors = "".join(chr(0xE0100 + byte - 16) for byte in b"hidden")  # VS17 carries 0x10
for run in (tags, selectors):
    src = "# fine" + run
    assert code(src) == src  # kept
    assert "smuggled" in inspect_anomalies(src).kinds  # and reported
    assert decode_smuggled(src)[0].text == "hidden"

assert not has_anomalies("A\U000e0100")  # a single selector is not reported
```

**Byte-for-byte on 149 of 155 files (#745).** Measured over this repository's own Python
sources: `canonicalize`, `strip_format` and `normalize_confusables` round-trip **0** of
them; `code_context` round-trips 149.

The six exceptions are one class, and it is worth knowing rather than working around: a
**ZWJ inside a string literal or a comment**. A ZWJ-joined emoji (`"👨‍👩‍👧‍👦"`) loses its
joiners and a Sinhala conjunct (`"ශ්‍රී"`) loses the one holding it together. That is
`code_context` doing its job — U+200D is the Trojan Source carrier and the table above
removes it unconditionally — but if your source *embeds* ZWJ-joined text in literals, the
literal changes and the file still parses, so nothing will tell you. Compare before and
after if that describes your corpus.

**The confusable fold leaves ASCII alone, and code still needs its own profile.** Three ASCII
code points are TR39 confusable sources: `"` folds to two apostrophes, the backtick to one,
and `|` to `l`. All three are load-bearing syntax, and until #1236 the latin table applied
them, so `normalize_confusables` — the primitive
[adversarial defense](../security/adversarial-defense.md) describes as costing "nothing
beyond the fold" — broke 287 of 287 Python files in this repository while preserving every
line. They fold in `skeleton_key` only since. The fold still rewrites a non-ASCII homoglyph
inside a string literal or an identifier, which changes what the code means.

So the homoglyph class is **reported, not rewritten**:

```python
from disarm import get_pipeline, inspect_anomalies

code = get_pipeline("code_context")
src = "def p\u0251ypal():\n    pass\n"

assert code(src) == src  # unchanged
assert inspect_anomalies(src).kinds == ["confusable"]  # and reported
```

That split is what an AI-coding-assistant threat model needs.
[arXiv:2503.14281v4](https://arxiv.org/abs/2503.14281) (XOXO) shows assistants flattening
repository snippets into one prompt with no origin differentiation; the useful answer is
*"this region of the gathered context is anomalous"*, not a rewritten prompt — and §E rules
rewriting out on quality grounds anyway.

!!! warning "A clean `code_context` result is not a claim about homoglyphs"

    It removes bidi controls and most zero-width and control characters, and leaves the
    visible classes. It also keeps the Private Use Area, the TAG block and every variation
    selector, because it exists to preserve its input. Pair it with `inspect_anomalies`,
    `is_confusable` or `is_mixed_script`, and treat the finding as a signal to review the
    region rather than as something to fix by rewriting.

## Which path, and when NOT to use disarm

Being explicit about the path is what earns credibility with this audience —
the wrong path actively destroys signal:

```python
from disarm import get_pipeline, has_anomalies

# WRONG: the guardrail fold mangles legitimate Cyrillic — its confusable step
# rewrites real letters to Latin look-alikes, here producing the plausible-but-
# wrong all-Latin "mockba" instead of the romanisation "moskva":
assert get_pipeline("llm_guardrail")("Москва") == "mockba"

# RIGHT: the ingestion path romanises the same input cleanly:
assert get_pipeline("rag_ingest")("Москва") == "Moskva"

# More often the word folds only in part, and that is what a seam check sees: a clean
# word came back as a mix, so the output reports `mixed_script` and the input did not.
assert get_pipeline("llm_guardrail")("привет") == "npиbet"
assert not has_anomalies("привет")
assert has_anomalies("npиbet")
assert not has_anomalies(get_pipeline("rag_ingest")("привет"))
```

Do **not** reach for disarm when:

- **The text goes straight to a multilingual model.** Modern tokenizers already
  NFC/NFKC-normalise, and the model handles native script better than any
  romanisation. Transliterating the prompt throws away signal.
- **You only need encoding repair.** That is `ftfy`'s job, not disarm's.
- **The perturbation has no table to look it up in.** A table-driven fold is
  enumerate-the-known: Braille, many turned letters and the other stylized variants that
  carry no confusable row pass through unchanged. Cooper et al., *The Lies
  Characters Tell* (ACL Findings 2025, `10.18653/v1/2025.findings-acl.969`), normalize
  exactly those with an LLM instead — the honest alternative for that class, at a
  per-call cost disarm does not have. Reach for it when the input is adversarial *and*
  stylized; reach for disarm when you need a deterministic, versionable transform you can
  assert on both sides of a pipeline.
- **The payload is encoded in ordinary text.** Base64, hex, binary, ROT-n, Morse and
  reversal are plain ASCII to every preset, which neither decodes nor reports them.
  `llm_guardrail` folds case, which happens to corrupt base64; that is a side effect and
  not a control. Decode under your own policy first, then pass the result in.
- **You need lossless round-tripping.** Compatibility-tier romanisation (CJK,
  Indic) is lossy; see [Limitations](../limitations.md).

Use disarm on the **guardrail** path (match untrusted input against policy)
and the **ingestion** path (build an ASCII-normalised index) — not on the
generation path.

## See also

- [Research: Transliteration for LLM Pre-Processing](https://github.com/raeq/disarm/issues/133) — the underlying survey.
- [Precompiled Pipelines](../api/pipelines.md) — every named profile and its steps.
- [Confusable Detection](confusables.md), [Adversarial-Text Defense](../security/adversarial-defense.md).
