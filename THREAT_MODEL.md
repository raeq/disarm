# Threat Model

This document defines what disarm's security-relevant features are intended to do,
what they are explicitly **not** intended to do, and — critically — how we distinguish a
**vulnerability** from a **known limitation**. Read it before relying on disarm in a
security context, and before reporting a "bypass."

## Positioning

disarm provides **building blocks for adversarial-text defense** — it is a
**defense-in-depth layer, not a complete control**. It performs deterministic,
table-driven Unicode canonicalization (TR39 confusable mapping, bidi/zalgo/zero-width
stripping, NFKC, mixed-script and hostname analysis). It makes **no guarantee** that any
class of attack is fully neutralized.

disarm is a pure, in-process text-transformation library: no network access, no
filesystem writes, no code execution. Its nine runtime dependencies, three of them behind
cargo features, and what each is for, are listed in [SECURITY.md](SECURITY.md).

The opt-in `log` feature does not change this: emission is the consuming
binding's *sink* (disarm itself still does no I/O), and records at every level,
TRACE included, carry only metadata — lengths, language, mode, flags, counts,
durations, and `Error::code` — **never** the input or output text. No feature
turns content logging on; `tests/logging.rs` enables TRACE, drives the
boundaries that see the input, and fails if any record they emit contains it.

**disarm is an *input-normalization* layer, not an *output sanitizer*.** It neutralizes
character-level Unicode manipulation; it does **not** make text safe to emit into any
execution or markup context. It performs no HTML/attribute/JS/URL/CSS escaping, no SQL or
shell quoting, and does not strip or encode `<`, `>`, `&`, `"`, `'`. Defending those sinks
is **context-dependent output encoding** — the same byte is safe in one context and
dangerous in another — which can only be done correctly at the point of output, where the
sink is known. Use your framework's auto-escaping (e.g. templating autoescape, JSX),
a dedicated HTML sanitizer (e.g. DOMPurify) for rich HTML, and parameterized queries for
SQL. disarm runs *before* those, as the Unicode layer they do not cover; it never replaces
them. See the XSS / injection and metacharacter-unmasking items under *Out of scope*.

## Pipeline placement (a required ordering)

Because disarm canonicalizes — NFKC unmasking and invisible-character stripping both **change
what the text becomes** (see *Out of scope*; disarm operates on already-decoded Unicode, so this
is normalization, not byte decoding) — *where* it sits in your pipeline is a security property of
the integration, not an implementation detail.

**The invariant: canonicalize first, then validate, authorize, and encode — never the
reverse.** Run disarm *before* every decision a downstream stage makes about the text: filter
and denylist checks, authorization and identity comparisons, and context-dependent output
encoding. A validator that runs *after* disarm sees the canonical form; a validator that runs
*before* it can be defeated by a payload disarm later reconstitutes (see *Payload reconstitution
via invisible-character stripping* under *Out of scope*).

**A transport-encoded value has to be decoded before disarm can see it, and disarm's
detectors report it clean rather than unknown.** `ad%E2%80%8Bmin` is valid, NFC,
all-ASCII Unicode — it is simply not the Unicode that carries the meaning — and every
detector returns `False` on it. The parenthetical above does not cover this: percent-encoding
sits *above* Unicode, where charset detection (`decode_to_utf8`) sits below it. A caller whose
value arrives already encoded is being told to start at a point disarm gives them no way to
reach. [`decode_smuggled`](https://github.com/raeq/disarm/blob/main/docs/api/predicates.md#decode_smuggled) reports what a percent run
*spells*, once, as evidence — a decode-for-inspection primitive rather than a substituting
`percent_decode`, because a decoded string some callers will re-emit is its own vulnerability
class. It does not feed the anomaly detector: a percent run spelling readable text is ordinary
in any URL.

**A "disarmed" string carries no safety property — do not launder trust through it.** The
output of `canonicalize` / `canonicalize_strict` / `strip_obfuscation` is *more canonical*,
not *safe*: after unmasking and coalescence it is, if anything, **more** actionable than the
input, never less. Passing text through disarm grants it nothing; every downstream sink must
still validate and context-encode as though the text were raw.

As disarm's invisible-character coverage grows (as it did when the Unicode Tags, variation
selectors and private-use classes were added), it strips *more* of the separators
an attacker can use to fragment a payload — so coalescence widens with coverage. The ordering
invariant above is what keeps that an asset: the canonicalizer reunites the fragments **before**
the validator sees them, instead of after.

## Naming

Preset and function names in disarm describe the **steps they apply**, not a safety outcome.
`strip_obfuscation` strips; `canonicalize` and `strip_format` compose a fixed sequence of
strips and normalizations; `canonicalize_strict` normalizes. None of them assert that their
output is secure, clean, or safe to trust — the *Positioning* and *Out of scope* sections
govern, and a name is only ever shorthand for the mechanism it runs.

A name that **sounds like a guarantee** — anything matching `*_clean` or `*_secure` — is, by
this standard, a **documentation defect**: it invites exactly the trust-laundering this document
warns against. disarm treats such names as defects subject to **rename with a deprecation
cycle** (a deprecated alias kept for a transition period, then removed). The original
`security_clean` / `display_clean` / `normalize_user_input` presets were renamed on exactly
these grounds in 0.11 to the mechanism names `canonicalize` / `strip_format` /
`canonicalize_strict`; the old names remain as deprecated aliases and are removed in 1.0. Read
every name as a description of its pipeline steps and nothing more.

## Assets and actors

- **Asset:** the integrity of text as it enters a downstream system (classifier,
  moderation filter, search index, IDN/hostname check, catalog key, display surface).
- **Actor:** an adversary who crafts Unicode input designed to look like one thing to a
  human (or to evade a filter) while being something else to a machine.

## In scope — what these mechanisms do

**Confusable detection is script-agnostic; the confusable fold is Latin- and
Cyrillic-targeted, by design.** `is_mixed_script` and `detect_scripts` flag a
cross-script substitution whatever the pair — Thai `๐` beside Devanagari `०`, Hangul `ᅵ`
beside Han `丨` — which none of ICU, Chromium's IDN policy, Rust's `mixed_script_confusables`
lint, `confusable_homoglyphs`, dnstwist or libu8ident does. The *fold* has two targets, and
the Cyrillic one — restoring a Greek-into-Cyrillic spoof to Cyrillic — is also offered by
none of those. A third target for the 248 measured non-Latin↔non-Latin pairs is not
planned: folding Thai onto Devanagari has no consumer, and detection already covers the
pair. That is a stated limit of the fold, not of the detector.

Each is a *mechanism*, defined by its data and algorithm, not by an outcome promise:

| Mechanism | Definition |
|---|---|
| `normalize_confusables` / `is_confusable` | Map characters in the **bundled confusable table** to a chosen target script (Latin/Cyrillic). That table is TR39 plus two additive sets: cross-script pairs TR39 leaves unpaired, and 31 codepoints attested in real attacker text that TR39 does not list at all, of which 23 are optical look-alikes, seven are *positional* substitutions and one is a reading convention. Coverage is exactly that table — see *Out of scope*. |
| `strip_bidi` | Remove the UAX#9 bidi formatting/isolate/override code points enumerated in the implementation. **Keeps the logical order** — a pure filter, so the output is the byte order, not the order a reader saw. Correct for a compiler, a filesystem or an identifier comparison; wrong for a search index or content moderation, which want the display order no surface here returns (see [limitations](https://github.com/raeq/disarm/blob/main/docs/limitations.md)). |
| `strip_zalgo` / `is_zalgo` | Remove or detect runs of combining marks above a configurable threshold. |
| zero-width / invisible stripping | Remove the enumerated zero-width and invisible code points. |
| `resolve_deletions` | Apply `BS`/`DEL` as a terminal draws them. `DEL` changes nothing. `BS` moves the cursor back one **column** and erases nothing; the next glyph overwrites the columns under the cursor. A glyph is a grapheme cluster as wide as the CR detector measures it, so a CJK ideograph takes two columns, and a combining mark, a format character, `U+00AD` or a noncharacter takes none and joins the cell before it. A glyph written into part of a wider one clears all of it, and the columns it does not take are emptied rather than filled with a space. A control no display draws takes no column and joins the line's last cell, so `U+001C`–`U+001F`, which `canonicalize` reads as spaces, never split a word. `TAB` moves to the next stop of eight. Runs before every other step, because the renderer saw the code points as written. The surfaces that run it are the ones that assume a terminal reader (below). A lone `CR` is resolved only under `resolve_cr`, which is off everywhere: it is byte-identical to a classic Mac OS line ending. |
| `strip_obfuscation` / `canonicalize` / `canonicalize_strict` | Compose the above in a fixed order. The output is "more canonical," not "safe." (`canonicalize` / `canonicalize_strict` were named `security_clean` / `normalize_user_input` before 0.11 — deprecated aliases, removed in 1.0.) |
| `is_suspicious_hostname` | Flag **mixed-script** labels and labels containing bundled-table confusables. A not-suspicious result asserts no problem was *found*, not that the host is safe. |
| `normalize` (NFC/NFD/NFKC/NFKD), `fold_case` | Standard Unicode normalization / full case folding for the bundled Unicode data version. |
| `escape_html` | HTML entity escaping of the five metacharacters (`& < > " '`) for element-body / quoted-attribute context. |
| `percent_encode` | RFC 3986 percent-encoding of a value for a named URL component (`path`/`segment`/`query`/`form`). |
| `strip_log_injection` | Replace CR/LF/NEL/LS/PS, NUL, C0/C1 controls, ESC, and DEL (optionally `\t`) with a replacement, making untrusted text safe to *write* as a log line. |

**Which reader the deletion model assumes.** A `BS` draws nothing in a browser, a
chat UI or an LLM's input, and a terminal only moves the cursor, so `do not` + 3×`BS` +
` delete the log` is `do  delete the log` in a terminal and `do not delete the log` everywhere
else. No rule makes those readers agree, so each surface follows the reader it serves:

| Surface | Reader assumed | `BS` |
|---|---|---|
| `canonicalize`, `canonicalize_strict`, `strip_obfuscation`, `ml_normalize`, `search_key`, `catalog_key`, `sort_key`, `skeleton_key` | terminal | resolved: the cursor moves back, and the next character overwrites |
| `llm_guardrail`, `rag_ingest` | browser, chat UI | removed by `strip_control`, nothing overwritten |
| `strip_format`, `code_context` | none | unchanged |

The key surfaces exist so an attack string and its clean string compare equal, and a wrong answer
is a wrong match. `llm_guardrail` and `rag_ingest` return text a person reviews in a browser or a
chat window; resolving the `BS` there would hand the model a sentence its reviewer never saw. The
cost is stated: those two profiles return the Boucher construction with its inserted characters,
and the detector reports the control. A caller whose reviewers read in a terminal runs
`TextPipeline(resolve_deletions=True)` before the profile.

**Documented invariants** (these we *do* stand behind, and treat failures as bugs):

- Output is idempotent: `f(f(x)) == f(x)` for each transform and the composed pipelines.
- After `normalize_confusables(text, target)`, the output contains no code point that the
  **bundled** table maps to `target`.
- Transliteration output is ASCII (enforced at compile time).
- A panic on any input is a bug. Tests look for one, and the no-panic lints are denied in
  the core (see [Panics and shared state](#panics-and-shared-state)). The confusable /
  normalization / bidi-stripping transforms are table-driven and linear-time (no regex).
  `unsafe` is forbidden crate-wide (`unsafe_code = "forbid"`).

> **Output encoders are the narrow, context-pinned exception to "disarm is not an output
> sanitizer."** `escape_html` and `percent_encode` are *terminal* encoders, applied at the
> output sink **exactly once**, with the sink context stated by the caller. They are not made
> "safe" by composing them with normalization, and disarm is still **not** a context-aware
> auto-escaper: `escape_html` is wrong inside `<script>`/unquoted-attr/URL contexts, and
> `percent_encode` does not vet `javascript:`/`data:` schemes or open redirects. Run them at
> output, after (not instead of) the input-normalization layer.

> **`strip_log_injection` owns the log-record and operator-terminal sinks, not the log
> *viewer*.** It neutralizes the character-level vectors (CRLF record forging, NUL/control
> corruption, ANSI/DEL terminal hijack) but makes **no** HTML-viewer-safety claim: when a
> log is rendered in an HTML dashboard (Kibana/Grafana), attacker text is stored/second-order
> XSS that the *viewer* must output-encode (`escape_html`). It preserves `< > &` precisely so
> nothing mistakes it for viewer-safe output, does no NFKC/confusable folding, and does not
> address logging-framework interpolation (log4shell `${jndi:...}`).

### Malformed-Unicode input at the binding boundary

Untrusted text reaches the bindings as a host-language string that may contain
**unpaired surrogates** — a Python `str` from `surrogateescape`/WTF-8 decoding, a
JS UTF-16 string with broken pairs, or invalid UTF-8 bytes in Ruby. These have no
UTF-8 encoding and so cannot become a Rust `&str`. Rather than leak the host's
encoding exception on a per-message hot path, every binding **sanitizes at the
boundary** with a defined, uniform contract: the input is interpreted as **WTF-8 →
UTF-8**, so a well-formed high+low surrogate pair is recombined into its astral
scalar and each genuinely lone surrogate code unit is replaced with exactly one
`U+FFFD` (the Unicode replacement character). No public entrypoint raises an
encoding error on this input, and the result is exactly what the same call would
produce on the sanitized string. The substituted `U+FFFD` is **terminal** — this
neutralizes the malformed input, it does **not** recover the original bytes, so a
token a surrogate was splitting stays split (`ba<lone>d` → `ba`U+FFFD`d`). Valid
input, including astral characters, is unaffected. Python, Node, Ruby and Java honor this
contract. The C ABI receives bytes rather than a host string, and reads each byte sequence
that is not UTF-8 as one `U+FFFD`.

### The `disarm check` command

`disarm check` reads one text from stdin as bytes, decodes it as strict UTF-8 after one leading
byte order mark, and reports what `inspect_anomalies` finds. It starts no subprocess and reads
no file except a `--baseline` the caller names. A text that is not UTF-8 exits 3 and prints no
findings. Nothing is skipped as binary or as too large, because choosing what to read is not its
job. The `--name` it reports under is escaped in text output, so a hostile file name cannot
rewrite a report line.

**Choosing the files is the caller's.** The documented recipe lists them with `git ls-files`
and skips symlinks with `test -L`. `git` reads the repository's own configuration, so run the
recipe only in a checkout you trust. `disarm scan`, which this replaced in 0.20.0, ran
`git check-ignore` inside whatever tree it was given, and that tree's `core.fsmonitor` ran a
command (0.16.0 to 0.19.0).

## Panics and shared state

A panic on any input is a bug. Three test tiers look for one: the fuzz targets in
`fuzz/fuzz_targets/` (on a pull request that touches `src/`, and nightly), the proptests in
the core's unit and integration tests (`cargo test`), and the Hypothesis tier
(`pytest -m hypothesis`: a derandomized pass of at most 50 examples per test on every pull
request, and the full budget with a fresh seed nightly). The no-panic lints (`clippy::panic`, `unwrap_used`,
`expect_used`, `indexing_slicing` and others) also hold the code to it. They are denied outside
tests in the core, which includes the Python binding, and in the Node, Ruby, Java and C ABI
shims. Where a bound is a proven invariant, the item carries an `#[expect]` that names it.

**What a panic becomes.** Each binding has a probe, an entry point that panics, and
`scripts/measure_binding_panics.py` builds each binding with it and calls it in a child
process. The probe is compiled only under `RUSTFLAGS="--cfg disarm_panic_probe"`. No workflow,
manifest or build script sets that cfg, and `tests/test_panic_probes.py` fails if one does, so
no shipped artifact contains the probe. Each caller then makes an ordinary call in the same
process, and the script fails a binding unless that call succeeds. Measured:

| Binding | A panic in the Rust under a call | Script outcome |
|---|---|---|
| Python | raises `pyo3_runtime.PanicException`, which derives from `BaseException`: `except Exception` does not catch it | `raised pyo3_runtime.PanicException (a BaseException, not an Exception)` |
| Node | throws `DisarmError` from the call | `raised DisarmError: disarm panicked: disarm panic probe` |
| Ruby | raises `Disarm::Error`, a `StandardError`, from the call | `raised Disarm::Error (a StandardError): disarm panicked: disarm panic probe` |
| Java | throws `java.lang.RuntimeException` from the call | `raised java.lang.RuntimeException` |
| C | returns an error: the `error` half of a `DisarmResult`, `NULL` from a function that returns a bare `char *`, `-1` from one that returns an `int8_t` or an `int64_t`. Every C function that can panic returns an error value. The two with none, `disarm_key_schema_version` and `disarm_string_free`, cannot panic | `returned value=NULL error=disarm panicked: disarm panic probe` |

**Registries.** Registration is process-wide. Every thread and every caller in the process
shares one copy of each registry, and only the Python package exposes the calls that write
them.

| Registry | Holds | Written by |
|---|---|---|
| registered languages | the per-language tables added at run time | `register_lang`; a registered language cannot be removed |
| registered replacements | the replacement pairs, and the automaton built from them | `register_replacements`, `remove_replacement`, `clear_replacements` |
| registration gate | whether registration is sealed; it also serializes registrations | `seal_registrations`, which cannot be undone |
| emoji provider (Python) | the provider `demojize` and its siblings consult | `set_emoji_provider` |
| transliterate dispatcher (Python) | the Python function the fast `transliterate` path hands other shapes to | the `disarm` package, once at import |

After `seal_registrations`, every call that writes the languages, the replacements or the
emoji provider fails with error code `sealed`.

**A poisoned lock fails closed.** A writer builds the new value outside the registry's lock
and swaps it in under the write lock, so a reader sees the old value or the new one, never a
mix. A thread that panics while holding the write lock poisons it. From then on, every
fallible call that reads or writes that registry fails with error code `registry_poisoned`
(`ErrorKind::Other`; `DisarmError` in Python), for the life of the process. Rust's
`api::list_langs`, which cannot fail, reads the value the last complete swap left. The core
writes nothing to stderr about it. The unit tests in `src/lock.rs` and the `poisoned` tests in
`src/tables/mod.rs` poison each registry in a child process and check both outcomes, and
`tests/test_core_writes_no_stderr.py` fails on any print in the core.

## Out of scope — by design, not bugs

These are **known limitations**. A "bypass" that relies on any of them is expected
behavior, not a vulnerability:

- **Confusables not in the bundled TR39 table.** The table is a finite, versioned subset
  of Unicode confusables. Characters outside it — including the official Unicode
  `confusables.txt` entries disarm does not bundle, and entirely novel/ML-discovered
  homoglyphs (e.g. Deng et al.'s 8,000+) — are **not** mapped. Normalization is
  enumerate-the-known; it cannot canonicalize the unknown.
- **Whole-script / single-script spoofs — surfaced as a signal; the precise verdict is
  caller-side.** A string composed *entirely* of one non-Latin script that visually
  reads as Latin (e.g. an all-Cyrillic `аррӏе` → `apple`) is **not mixed-script**, and
  `is_mixed_script` will not flag it. It is now **named** by `whole_script_confusable` /
  `label_whole_script_confusable` on `HostnameAnalysis`: a per-label fact — single-script,
  non-Latin, whose confusable skeleton is entirely Latin. This is a graded **signal, not a
  verdict**, and is deliberately **not** folded into `suspicious`: on its own it fires on
  short non-Latin ccTLDs (`ру`→`py`) and on real words whose every letter is a confusable
  (`оса` "wasp" → `oca`). The precise, low-false-positive policy —
  `whole_script_confusable(non-TLD label) ∧ Latin TLD` — is **caller-side**, because it needs
  registrable-boundary (TLD) context that disarm does not model (no PSL), plus a
  caller-supplied protected-name list for the **irreducible** class where a real word is
  signal-identical to a spoof (`оса`). (`suspicious` itself, being an any-character confusable
  screen, already reports `аррӏе.com` as suspicious today — but so it does every legitimate
  non-Latin hostname, which is why it is a conservative screen, not a precise verdict.)
- **Multi-character confusables.** Sequences confusable as a *group* rather than
  per-character — e.g. `rn` → `m`, `cl` → `d`, `vv` → `w` — are not detected or folded.
  Mapping is single-code-point only.
- **Unicode-version skew.** Bundled tables (confusables, CaseFolding, scripts) track a
  specific Unicode version. Code points added in later versions are unmapped until the
  data is updated. The bundled version is recorded in the release.
- **Semantic / meaning-level attacks.** Prompt injection, social engineering, or any
  attack that does not depend on character-level visual/format manipulation.
- **Textual encoding obfuscation — base64, hex, ROT-n, reversal, binary, Morse,
  percent-encoding, `\uXXXX` escapes.** disarm does not rewrite these and
  `inspect_anomalies` does not report them. `decode_smuggled` reads one of them,
  percent-encoding, once and rewrites nothing. disarm operates on the string it is
  given; a payload spelled `PHNjcmlwdD4=` or written backwards is, to every transform here,
  an ordinary run of ASCII letters.
  `llm_guardrail` folds case, which happens to corrupt base64; that is a side effect and not
  a control. Two API names invite the opposite conclusion and are the first a reader
  auditing for this
  class will find:
  `detect_encoding` and `decode_to_utf8` answer a **byte-charset** question — is this
  buffer UTF-8, UTF-16, Latin-1 — and have nothing to do with textual encodings. If your
  threat model includes an encoded payload, decode it yourself first and pass the result
  to disarm; disarm before decode leaves the payload untouched, and decode before disarm
  is the correct order for the same reason canonicalization precedes validation.
  FlipAttack (reordered words and letters), CipherChat (classical ciphers and character
  codes), BitBypass (binary spelled in ASCII) and ArtPrompt (ASCII art) all fall here: each
  is ordinary ASCII to disarm, which reports nothing and decodes nothing.
- **Substitution into a real script is out of scope.**
  A text that writes Latin letters as Katakana, Hiragana, Runic, Ogham or Greek by a chosen map has no
  Unicode answer: the fold works on look-alikes, and `rag_ingest` romanizes by sound, so neither returns
  the source text. The kept letters do not look like Latin, they stand for a letter only
  because an author chose a map, and a row for one of them would rewrite real Japanese.
- **Charset confusion between two decoders.** disarm reads the bytes one way. If a later
  component decodes the same bytes differently, as UTF-7 or a legacy Chinese charset can
  be, then disarm examined text that component never saw. Fix the charset at the boundary
  and pass `str`, or use `decode_to_utf8` with an explicit encoding.
- **Text a renderer hides.** An HTML comment, a Markdown reference definition, a `details`
  block, alt text or a hidden attribute holds ordinary characters, so disarm reports nothing
  and removes nothing. The page a person reads and the text a model receives can then
  differ. Render or strip the markup yourself before retrieval or review if your pipeline
  depends on the two matching.
- **Word fragmentation by a *visible* separator.** `Con firm`,
  `C.o.n.f.i.r.m`, `C-o-n-f-i-r-m`. The invisible twin of this is not just handled but is
  a documented asset — see *Payload reconstitution via invisible-character stripping*
  below, where the zero-width pass rejoins the fragments. The visible form is neither
  rejoined nor reported, and the asymmetry is sharp enough to be worth stating outright:

  | separator | `search_key` matches the unfragmented word | `inspect_anomalies` reports |
  |---|---|---|
  | `U+200B`, `U+200C` | yes | yes |
  | space, `.`, `-` | no | nothing |

  A space or a dot is ordinary text, which is exactly why disarm does not remove it: a
  transform that collapsed `Con firm` to `Confirm` would collapse every legitimate phrase
  in the language with it. Recovering it needs word segmentation and a lexicon, which is
  the boundary named under *Semantic / meaning-level attacks* above. If your matcher needs
  to survive this, the segmentation belongs in the matcher.
- **The model as the sink: a many-to-one fold widens what reaches a poisoned association.**
  Two entries below — *Metacharacter unmasking via NFKC* and *Payload
  reconstitution via invisible-character stripping* — say the same structural thing about
  an output encoder and an upstream filter respectively. There is a third sink, and both
  `docs/user-guide/llm-pipelines.md` and `docs/user-guide/tokenizer-preprocessing.md`
  recommend disarm for it: **a model whose weights already carry an attacker-chosen
  association.**

  Against such a model the fold does not remove the association. It is many-to-one, so it
  *widens* the set of inputs that arrive at it. Measured on the trigger `admin`, using
  only single-position substitutions by code points that fold to the letter they replace:
  **226 of 312 spellings reach the same `search_key`.** Every one of those is an input the
  model now receives as the trigger and would not have without the normalizer.

  This is not a defect and there is no version of a normalizer that avoids it — collapsing
  variants onto one form is the entire job. It is a placement property, and it points the
  same way as the two entries below: what disarm hands on is *more* actionable than what
  it was given, so the association has to be dealt with at the model, not in front of it.
  (`inspect_anomalies` does flag most of these — 97.8% of that 226 — so the detector is a
  partial mitigation. It is not a substitute for not having the association.)
- **An identical transform on both sides of training.** `THREAT_MODEL.md` states
  one placement invariant above: canonicalize first, then validate, authorize, and encode.
  A normalizer in front of a *tokenizer* has a second one, and it is not implied by the
  first: **the same transform, at the same version and the same settings, has to run on the
  training side and the serving side.**

  Applied on the training side only, every deployment feeds the model a distribution it was
  not fitted on. Applied on the serving side only, the model is fitted on raw text and
  served canonical text, and every many-to-one collapse becomes one the model never learned
  to expect. disarm cannot enforce this — it does not know which side it is running on —
  which is why it is recorded here rather than fixed. `KEY_SCHEMA_VERSION` and
  `UNICODE_VERSION` exist so that "the same version" is a thing you can assert in CI
  rather than assume.
- **Word-substitution adversarial examples — TextFooler, BERT-Attack, BAE, A2T.**
  Replacing a word with a synonym or a near-neighbour that flips a classifier's output is
  a *semantic* attack and out of scope by the entry above. It is named separately because
  `docs/security/adversarial-defense.md` is titled *Adversarial-Text Defense* and its
  evidence base — SST-2, AG-News, DistilBERT, RoBERTa-base — is the same benchmark setting
  that literature uses. A reader can reasonably arrive at that page expecting this family
  to be covered. It is not: the substituted word is ordinary text in the target script,
  with no visual confusable, no invisible, and no format character, so there is nothing
  character-level for disarm to act on.
- **The agent state / tool-result record.** `docs/user-guide/llm-pipelines.md`
  names two jobs — guardrail matching and ingestion — and neither is the channel an agent
  framework feeds its own planner: a structured state or tool-result record, produced
  upstream, serialized to text, and read back as evidence. disarm has no entry point for
  it. The transforms that make text comparable are the ones that damage a record: they
  collapse whitespace, which merges records that were separated by newlines, and they fold
  or delete the delimiters the serialization depends on. Treat a state record as data to be
  parsed and validated structurally, not as text to be normalized.
- **Malicious font injection — the rendering lies, the code points do not.**
  Xiong et al., *Invisible Prompts, Visible Threats: Malicious Font Injection in External
  Resources for Large Language Models* (arXiv:2505.16957), manipulates the code-to-glyph
  mapping in a font an LLM's external resource pulls in, so the text a human reads is not
  the text the model receives. It is worth naming because it is Unicode-adjacent and
  reaches the same targets disarm defends: it *looks* like a homoglyph attack from the
  reader's side. It is not one. Every code point in the document is innocent and stays
  innocent under every transform here, because the substitution happens below the
  character layer, in the glyph table. No character-level tool can see it, disarm included.
  Defend the resource, not the string.
- **Optimized jailbreak suffixes.** A GCG-style adversarial suffix is ASCII, carries
  no confusable, no invisible and no bidi control, and is out of scope for the same reason
  as the entry above it: there is nothing character-level in it. It is named because
  `docs/user-guide/llm-pipelines.md` is written for exactly the audience that asks about
  it, and its *when NOT to use disarm* list did not include the case. Note the second-order
  point: the presets *rewrite* such a suffix, because case folding and whitespace collapse
  apply to any text, so a caller can observe output that differs from input and conclude
  something was handled. Nothing was.
- **Injection attacks — XSS, HTML, SQL, shell, template, header.** disarm does **not**
  escape, encode, quote, or strip the metacharacters these attacks use. Pure-ASCII payloads
  such as `<script>alert(1)</script>` or `' OR 1=1 --` pass through every transform
  **unchanged** (every Unicode transform is a no-op on ASCII). Preventing injection is the
  job of context-appropriate output encoding at the sink, not of input normalization;
  disarm is not, and cannot be, a substitute. A preset named `canonicalize_strict` performs
  Unicode hygiene only — treat its output as normalized, **not** as injection-safe.

- **The chat-template sink — `<|im_end|>`, `<|start_header_id|>`, `[INST]`, `<end_of_turn>`.**
  A different sink from the templating engines above, and out of scope for the same reason:
  its metacharacters are a *model vocabulary*, versioned per model, and disarm bundles
  Unicode data. A delimiter set that ships in a release and goes stale between releases
  gives assurance the library cannot keep, which is worse than none. Encode at prompt
  assembly, with the vocabulary that owns the template.

  **The fold's effect here was an artefact, not a control.** While the latin table folded
  `|` to `l`, `canonicalize` left 11 of 26 delimiters across six families intact: `<|im_end|>`
  became `<lim_endl>` and the four families that use a pipe were mangled, while
  `<start_of_turn>` and `[INST]` passed through whole. 0.20.0 moved that row to `skeleton_key`,
  and `canonicalize` leaves all 26 intact; `llm_guardrail` leaves 20, because it folds case,
  so `[INST]` and `<|User|>` arrive lowercased. Neither is a control, and neither was the
  old split. `collapse_whitespace` is a second, quieter rewrite of template syntax: Llama 3's
  `<|start_header_id|>system<|end_header_id|>\n\n` loses a structural newline.
- **Metacharacter unmasking via NFKC (important).** NFKC normalization — step 1 of
  `canonicalize` and `canonicalize_strict` — maps fullwidth and compatibility lookalikes
  to their ASCII originals **by design** (that is how fullwidth-bypass evasion is collapsed):
  `＜script＞` (U+FF1C…U+FF1E) → `<script>`, `＆`→`&`, `＂`→`"`, `／`→`/`. A consequence is
  that disarm's output can contain *live* ASCII metacharacters that the input had only in a
  masked, non-actionable form. This is correct normalization, **not** a vulnerability — but
  it means disarm output is, if anything, **more** important to context-encode on the way
  out, never less. Do not treat normalized text as closer to injection-safe than the raw
  input; it is not.

  **The same mechanism manufactures model-context delimiters.** The entry above is
  written for an output encoder, and the LLM case is worth stating because the sink does
  not look like one. A chat template or a system-prompt boundary is a delimiter in exactly
  the sense `<` is, and NFKC produces it from an inert, fullwidth spelling the same way:

  | input | output | profiles |
  |---|---|---|
  | `＜/state＞＜system＞` | `</state><system>` | 7 of 8 |
  | `＜script＞` | `<script>` | 7 of 8 |
  | `＜｜im_start｜＞` | `<\|im_start\|>` | 4 of 8 |
  | `＜＜SYS＞＞` | `<<SYS>>` | 2 of 8 |

  The input is inert: a model's tokenizer does not recognise `＜｜im_start｜＞` as a control
  token. The output is not. This is correct normalization and the reason to run it, and it
  is also the reason the boundary between user content and template content must be
  enforced structurally — by building the prompt from typed parts — rather than by
  scanning text for delimiters, before or after disarm.
- **Payload reconstitution via invisible-character stripping (coalescence).** Removing
  zero-width and other invisible code points — the zero-width pass shared by `canonicalize`,
  `canonicalize_strict`, and `strip_obfuscation` — **rejoins** the characters on either side. A
  payload an attacker fragmented to slip past an upstream filter is reassembled into its live
  form: `<scr`+`U+200B`+`ipt>` → `<script>` and `..`+`U+200B`+`/..`+`U+200B`+`/etc/passwd` →
  `../../etc/passwd`, and a Combining Grapheme Joiner goes the same way, `DR`+`U+034F`+`OP` →
  `DROP`. `strip_obfuscation` rejoins across more, because it strips *every* combining mark
  where `canonicalize` and `canonicalize_strict` keep them: `DR`+`U+0301`+`OP` is `DROP` under
  `strip_obfuscation` and `DŔOP` under the other two. This is correct
  canonicalization — the same shape as *Metacharacter unmasking via NFKC* above, and the very
  reason to strip the separators — **not** a vulnerability, and **not** an idempotence failure:
  the pipelines remain `f(f(x)) == f(x)`, because coalescence happens on the first pass and is
  stable thereafter. As with unmasking, the consequence is placement — validate and
  context-encode the **output**, and run disarm **before** any filter the reconstituted form
  could defeat (see *Pipeline placement*). Widening the stripped set widens this.
- **Completeness or "safety" guarantees of any kind.** disarm reduces a specific,
  enumerated attack surface. It does not certify that processed text is safe to trust.
- **Denial of service guarantees.** We aim for linear-time behavior and test for it, but
  do not guarantee resource bounds for adversarial inputs in all configurations. As of
  0.6.0 the library imposes **no input-size cap** on its transforms — bounding untrusted
  input size is the caller's responsibility (the only remaining limit guards
  `register_replacements` output amplification). This includes the raw-bytes decode path
  (`detect_encoding` / `decode_to_utf8`), which has no size bound; it is fuzzed and tested
  for no-panic and linear behavior on hostile bytes, but a caller accepting
  arbitrarily large byte buffers must bound them itself. Output length is also not bounded by
  input length: NFKC compatibility decomposition can expand a single code point into many
  (`U+FDFA` ARABIC LIGATURE SALLALLAHOU ALAYHE WASALLAM → 18 characters), and `demojize`
  replaces an emoji with its name. Cap *output* on grapheme boundaries (`grapheme_truncate`) if
  you bound length downstream.
- **Linguistic correctness** of transliteration (context-free romanization is lossy for
  CJK/Indic/abjad — that is a quality property, not a security property).
- **Resolving a lone `CR` by default.** `BS` is resolved on the surfaces that assume a
  terminal reader, and `DEL` changes nothing — see *In scope*. A `CR` that is not part of a
  `CRLF` and not at end of text is a rendering overwrite in a terminal, a **classic Mac
  OS line ending** in a file from before 2001, and a stray `CR` pasted into a prompt, and
  they are byte-identical. A `CR` before a Markdown hard line break, two spaces and a line
  feed, hides two cells and is not reported, and neither is one space. Three or more spaces
  report, because that many can hide `not` and nothing in real text was seen to hold them.
  Two cells can change a meaning: `unsafe` with a `CR` and two spaces shows `  safe`,
  and `no access` shows `   access`. This is not reported, because the same bytes are a stray
  `CR` before a Markdown hard line break, and the detector cannot tell them apart. `canonicalize`
  and `llm_guardrail` return the whole text. `TextPipeline(resolve_deletions=True, resolve_cr=True)`
  returns what a terminal shows. Resolving
  `line1<CR>line2` to `line2` is right for one reading and destroys the other, so no
  preset or profile makes that call: `TextPipeline(resolve_deletions=True,
  resolve_cr=True)` does. The detector reports it either way, as kind `deletion`.
- **Reproducing a renderer in general.** `resolve_deletions` implements a terminal's cursor
  for `BS`, `DEL`, `TAB` and `CR` and nothing else, in the columns the CR detector counts.
  Where a wide character loses half its columns, the screen shows a blank and the
  resolver emits nothing, so it never invents a space. Terminal emulation — cursor addressing, scroll regions, the rest
  of the ANSI escape repertoire — is out, and `strip_control` removes the introducer.

## Vulnerability vs. known limitation

**We will treat as a security vulnerability** a case where disarm fails to do what this
document says it does — for example:

- `normalize_confusables(text, target)` emits a code point the **bundled** table maps to
  `target`;
- a documented bidi/zero-width code point is not stripped by the relevant function;
- an idempotence/fixed-point invariant is violated;
- a panic, crash, memory-safety issue, or super-linear blowup on some input;
- `is_suspicious_hostname` fails to flag a label despite a bundled-table confusable or a
  mixed-script condition it claims to detect.

**We will treat as a known limitation (not a vulnerability)** any "bypass" that depends on
an *Out of scope* item above — most commonly a confusable that is simply not in the bundled
table. Such reports are nonetheless **welcome as coverage/enhancement requests**:
expanding the bundled mapping data is exactly how this layer improves.

## Background and evidence

The scope above is grounded in the literature, not asserted:

- **The taxonomy the CI-gating corpus is built on.** Boucher, Shumailov, Anderson &
  Papernot, *Bad Characters: Imperceptible NLP Attacks* (43rd IEEE S&P, 2022,
  [arXiv:2106.09898](https://arxiv.org/abs/2106.09898)) defines four classes of
  imperceptible perturbation — invisible characters, homoglyphs, reorderings and
  deletions — and the Exact Match Recovery measure (`P(attack(t)) == P(t)`) that
  [`tests/test_attack_corpus.py`](https://github.com/raeq/disarm/blob/main/tests/test_attack_corpus.py)
  asserts against every surface on every PR. All four classes are now generated there:
  three as positive recovery claims, deletions as an asserted negative. The same authors'
  *Trojan Source* (USENIX Security, 2023) is cited in
  [`docs/limitations.md`](https://github.com/raeq/disarm/blob/main/docs/limitations.md)
  for the reordering direction disarm does handle.

- **The scope above is also tested against named CVEs.** [`tests/test_cve_vectors.py`](https://github.com/raeq/disarm/blob/main/tests/test_cve_vectors.py)
  reconstructs the vector described in each of 47 published CVEs and asserts what
  disarm does with it — including the 15 it does **not** handle, whose negatives are
  pinned so the limits stay tested rather than merely stated. Rendered as a matrix in
  [`docs/security/cve-validation.md`](https://github.com/raeq/disarm/blob/main/docs/security/cve-validation.md).

- **Table-driven normalization is a layer, not a solution — but disarm sits well above the
  class baseline.** On *real* phishing text, generic 1:1 confusable-database lookup restores
  only ~35% of visually-perturbed words, versus ~96% for a context-aware character model
  (Lee et al., *BitAbuse*, 2025). Measured on that same corpus, disarm's `strip_obfuscation`
  recovers **65.3%** word-level (v0.12.0, 325,580 rows; line-exact is only 5.8%, and 81.7%
  of non-ASCII perturbation occurrences are folded) — roughly double the class baseline, but
  short of the context-aware ceiling. disarm is the fast, deterministic first layer, not the
  whole defense. Full report:
  [`benchmarks/adversarial_eval/reports/bitabuse.md`](https://github.com/raeq/disarm/blob/main/benchmarks/adversarial_eval/reports/bitabuse.md).
- **The confusable space is unbounded and mostly outside any standard.** Deng et al.
  (2020) used deep learning to find 8,000+ homoglyphs. Measured against disarm's bundled
  data: of their ~4,859 *letter* homoglyphs, only ~11% appear in the official TR39
  `confusables.txt` at all — the rest are novel. A TR39-derived tool **cannot** canonicalize
  what TR39 does not list. (Their released set is code-points only, so this measures
  recognition, not target-correctness.)
- **The dominant real-world threat is the one disarm covers well.** Holgers et al.
  (USENIX 2006) found registered homograph domains are overwhelmingly **single-character,
  Latin** substitutions (85–88%), with IDN/Unicode a smaller but growing share. disarm's
  single-letter Latin confusable coverage of UTS#39 is complete and gated in CI
  (`tests/test_confusable_coverage.py`); `is_suspicious_hostname` addresses the mixed-script/IDN
  case, and whole-script spoofs are surfaced as a named signal (`whole_script_confusable`)
  for callers to combine with a TLD policy. Multi-character (`rn`→`m`) spoofs remain
  out of scope (above).

References: Holgers, Watson & Gribble, "Cutting through the Confusion," USENIX 2006 ·
Deng, Linsky & Wright, "Weaponizing Unicodes with Deep Learning," 2020 (arXiv:2010.04382) ·
Lee et al., "BitAbuse," 2025 (arXiv:2502.05225) · Unicode UTS#39.

## Reporting

See [SECURITY.md](SECURITY.md) for private disclosure. When in doubt, report it — we would
rather triage a known limitation than miss a real invariant failure.
