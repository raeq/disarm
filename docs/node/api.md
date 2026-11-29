# Node API reference

The surface is a set of named exports from the `disarm` package plus the
[`DisarmError`](#errors) class hierarchy. Every function is a thin, idiomatic
TypeScript wrapper over the pure-Rust core (no Python): options are passed as an
object with the core's defaults, scheme/target tokens are typed string unions,
and bad input throws `DisarmInvalidArgument`. The binding is a deliberate
**subset** of the core — the fluent `Text` builder is not surfaced yet (the
`canonicalize` / `stripObfuscation` / `mlNormalize` presets and the `getPipeline`
policy registry are; see [Stability](#stability)).

For install and a five-line tour, start with
[disarm for Node.js](getting-started.md). The shared, language-neutral
explanation of *what* each operation does lives under **Concepts** and **Guide**
in the sidebar — this page is the call surface.

```ts
import * as disarm from 'disarm'
// or: import { transliterate, normalizeConfusables, … } from 'disarm'
```

Every example below is executed against the built addon in CI (the Node doc
gate), so the documented outputs cannot rot.

## Transliteration

### `transliterate(text, options?)`

Romanize Unicode text to ASCII. `options.scheme` is `'default'` (general-purpose),
`'strict_iso9'` (ISO 9:1995-style ASCII), or `'gost7034'` (GOST R 7.0.34).
`options.lang` applies a language profile on top of the scheme (`'uk'`, `'de'`,
…, or `'auto'` to detect); an unknown code throws `DisarmInvalidArgument`, as it
does in every binding, rather than falling back to the default tables. This is
**phonetic romanization for legibility, not a security control** — use
[`normalizeConfusables`](#confusable-folding) for homoglyph defence.

```ts
transliterate('café') // => 'cafe'
transliterate('Москва') // => 'Moskva'
transliterate('Київ', { lang: 'uk' }) // => 'Kyiv'
transliterate('Юрий', { scheme: 'strict_iso9' }) // => 'Jurij'
transliterate('Київ', { lang: 'auto' }) // => 'Kyiv'
```

## Indexing keys

### `searchKey(text, options?)` · `sortKey(text, options?)` · `catalogKey(text, options?)`

Derive stable lookup keys for search, ordering, and deduplication.
`searchKey` is a case/accent/script-insensitive search key; `sortKey` is a
collation key that **preserves base accented characters** (`café` stays `café`,
unlike `searchKey`'s folded `cafe`) while still folding non-Latin scripts to
Latin; `catalogKey` is a library-catalog dedup key (`searchKey` plus confusable
folding). `options.lang` selects the transliteration table (`'ru'`, `'de'`, …);
`catalogKey` also takes `options.strictIso9` to pick the ISO 9:1995 Cyrillic
scheme.

```ts
searchKey('Köln') // => 'koln'
searchKey('Москва', { lang: 'ru' }) // => 'moskva'
searchKey('café') // => 'cafe'
sortKey('café') // => 'café'
catalogKey('Толстой', { lang: 'ru' }) // => 'tolstoy'
```

### `options.digitPolicy` on the key builders

`canonicalize`, `canonicalizeStrict`, `stripObfuscation`, `searchKey`, `sortKey` and
`catalogKey` all take `options.digitPolicy` (#896): `'numeric'` (the default, byte-identical
to leaving it out), `'tr39'` (a confusable digit is read as the letter it resembles, on the
raw text before the key is built) or `'preserve'` (a non-Latin numeral keeps its script —
on the three builders that own a fold; the transliterating three romanize it anyway).

```ts
canonicalize('g\u0A66ogle') // => 'g0ogle'  (GURMUKHI ZERO as a digit)
canonicalize('g\u0A66ogle', { digitPolicy: 'tr39' }) // => 'google'
canonicalize('amount-\u0661', { digitPolicy: 'preserve' }) // => 'amount-١'
```

### `skeletonKey(text, options?)`

The TR39 identifier skeleton plus the two prototype classes disarm's table keeps apart
(#650). A **spoof key**: its only job is to make confusable identifiers collide, and its
output is never for display. `'numeric'` applies the letter half (`I ≡ l`);
`options.digitPolicy: 'tr39'` adds the digit half (`1 ≡ l`, `0 ≡ O`).

```ts
skeletonKey('paypaI') === skeletonKey('paypal') // => true
skeletonKey('SKU-1O0', { digitPolicy: 'tr39' }) === skeletonKey('SKU-100', { digitPolicy: 'tr39' }) // => true
```

### `editDistance(a, b)` · `nearestMatch(value, candidates, options?)`

The ASCII-substitution class the confusable tables deliberately do not model — `paypa1`,
`adm1n` — measured in characters (#894). `nearestMatch` returns the closest candidate as
`{ value, distance }`, or `null` beyond `options.maxDistance` (default 1); an exact match
comes back with distance 0, and ties go to the first candidate at the lowest distance. It
reports; you apply the policy.

```ts
editDistance('paypa1', 'paypal') // => 1
nearestMatch('paypa1', ['paypal', 'stripe', 'admin']) // => { value: 'paypal', distance: 1 }
nearestMatch('something-else', ['paypal']) // => null
```

## Confusable folding

### `normalizeConfusables(text, options?)`

Fold cross-script confusables toward `options.target` (`'latin'` default,
`'cyrillic'`, `'arabic'` or `'hebrew'`) using the TR39 visual mapping — the
homoglyph defence.

```ts
normalizeConfusables('раypal') // => 'paypal'
```

### `isConfusable(text, options?)`

Whether `text` contains any character confusable with `options.target` (default
`'latin'`). A `false` asserts only that none of the bundled confusables were
found, not that the text is safe.

```ts
isConfusable('pаypal') // => true
isConfusable('paypal') // => false
```

## Slugs

### `slugify(text, options?)`

Generate a URL-safe slug. Mirrors the core's `SlugConfig` defaults; every option
is optional (`separator`, `lowercase`, `maxLength`, `wordBoundary`, `saveOrder`,
`stopwords`, `allowUnicode`, `lang`, `entities`, `decimal`, `hexadecimal`,
`safeChars`). An unknown `lang` throws `DisarmInvalidArgument`.

```ts
slugify('Héllo Wörld') // => 'hello-world'
slugify('café au lait') // => 'cafe-au-lait'
```

## Canonicalization primitives

### `stripAccents(text)` · `foldCase(text)` · `demojize(text, options?)`

Strip diacritics; full Unicode case fold (more aggressive than
`String.toLowerCase()`); and replace emoji with their plain names
(`options.stripModifiers` drops skin-tone/variation marks). An emoji CLDR cannot
name — a regional indicator or a Plane 14 tag character standing alone — becomes
`'[?]'`, the sentinel `transliterate` writes, in every binding.

```ts
stripAccents('café') // => 'cafe'
foldCase('Straße') // => 'strasse'
demojize('Café ☕') // => 'Café hot beverage'
demojize('x\u{1F1E6}!') // => 'x[?]!'
```

### `isCaseFoldStable(text)`

Whether `foldCase` and `String.toLowerCase()` agree on `text`, so it is a stable
identity key. `false` means some other string folds to the same value, which is
the collision node-tar's `PathReservations` guard missed in CVE-2026-23950. Ask
it before a name becomes a key; a `false` is a fact about the string rather than
a report of an attack, since `groß` is an ordinary German word.

```ts
isCaseFoldStable('gross.txt') // => true
isCaseFoldStable('groß.txt') // => false, folds to gross.txt
isCaseFoldStable('ΟΔΟΣ') // => false, lowercases to οδος and folds to οδοσ
```

### `findKeyCollisions(values, key, options?)`

Which of `values` are the same name under `key` — the set-shaped question, and the
one node-tar's `PathReservations` guard failed to ask before extracting two paths in
parallel (CVE-2026-23950). Returns a `KeyCollision[]`, each with `key` (the shared
reduced form), `values` (the distinct inputs, first-appearance order) and `indices`
(every position, ascending).

`key` is one of `'fold_case'`, `'search_key'`, `'catalog_key'`, `'canonicalize'`,
`'canonicalize_strict'`, `'normalize_confusables'`. There is no default, because a
stronger key finds more collisions — `search_key` collides `Muller` with `Müller` —
so the choice is the policy. `options.lang` reaches `search_key` and `catalog_key`.

A group is reported only when two or more **distinct** inputs share a key; the same
name twice is the same name twice.

```ts
findKeyCollisions(['groß.txt', 'gross.txt', 'other.txt'], 'fold_case')
// => [{ key: 'gross.txt', values: ['groß.txt', 'gross.txt'], indices: [0, 1] }]

findKeyCollisions(['admin', 'аdmin'], 'canonicalize')
// => [{ key: 'admin', values: ['admin', 'аdmin'], indices: [0, 1] }]

findKeyCollisions(['a.txt', 'b.txt'], 'fold_case') // => []
```

## Normalization

### `normalize(text, options?)` · `isNormalized(text, options?)`

Apply / test a Unicode normalization form. `options.form` is `'NFC'` (default),
`'NFD'`, `'NFKC'`, or `'NFKD'`.

```ts
normalize('ﬁ') // => 'ﬁ'
normalize('ﬁnance', { form: 'NFKC' }) // => 'finance'
normalize('2²', { form: 'NFKC' }) // => '22'
isNormalized('café', { form: 'NFC' }) // => true
isNormalized('ﬁ', { form: 'NFKC' }) // => false
```

## Text cleaning

### `collapseWhitespace(text)`

Collapse every run of Unicode whitespace to a single ASCII space and trim
leading/trailing whitespace. Folds **whitespace only** — the line controls
(TAB/LF/VT/FF/CR), the information separators (`U+001C`–`U+001F`), NEL, the
`Zs`/`Zl`/`Zp` spaces, and the blank-rendering set (Braille blank, the Hangul
fillers) each fold to a single space. It does **not** delete control or
zero-width characters — use `stripControlChars` / `stripZeroWidthChars` for that.
Folding (not deleting) the line controls means `'a\rb'` becomes `'a b'`, never
`'ab'`.

```ts
collapseWhitespace('  a   b ') // => 'a b'
```

### `stripControlChars(text)` · `stripZeroWidthChars(text)` · `stripBidi(text)`

Remove, respectively, C0/C1 control characters (except tab/newline), zero-width
characters (ZWSP/ZWNJ/ZWJ/word-joiner), and Unicode bidirectional controls — the
invisible characters used to obfuscate or spoof text.

```ts
stripControlChars('a\u0007b') // => 'ab'
stripZeroWidthChars('a\u200Bb') // => 'ab'
stripBidi('a\u202Eb') // => 'ab'
```

### `stripTags(text)` · `stripVariationSelectors(text)` · `stripNoncharacters(text)` · `stripPua(text)`

Strip the invisible / non-interchange code-point classes weaponized for "ASCII
smuggling" into LLMs and adjacent hygiene (#413): the Unicode **Tags** block
(preserving valid emoji flag sequences), every **variation selector**, every
**noncharacter**, and the **Private Use Area**. These are the composable
primitives behind the security presets, which strip them automatically.

```ts
stripTags('a\u{E0001}b') // => 'ab'
stripVariationSelectors('g\u{FE01}data') // => 'gdata'
stripNoncharacters('a\u{FFFE}b') // => 'ab'
stripPua('a\u{E000}b') // => 'ab'
```

### `stripZalgo(text, options?)` · `isZalgo(text, options?)`

`isZalgo` flags "zalgo" — more than `options.threshold` marks of one combining
class stacked on a base character; `stripZalgo` caps each class on each base at
`options.maxMarks`. Both defaults are the core's, 3, and equal on purpose (#788):
`stripZalgo` never removes a mark from text `isZalgo` declines to flag. Every size
option in this binding (`maxMarks`, `threshold`, `maxGraphemes`, `maxLength`,
`maxDistance`) is a non-negative integer; anything else, `NaN` and fractions included,
throws `DisarmInvalidArgument`.

```ts
isZalgo('Z\u0301\u0301\u0301\u0301') // => true
isZalgo(stripZalgo('Z\u0301\u0301\u0301\u0301')) // => false
```

## Deobfuscation & security presets

### `stripObfuscation(text)` · `canonicalize(text)`

`stripObfuscation` removes obfuscation (zero-width, bidi, combining-mark abuse,
homoglyphs) while keeping legible content — it does **not** transliterate.
`canonicalize` is the aggressive resolve-deletions → NFKC → strip-bidi →
strip-invisibles → strip-control/zero-width → collapse → drop-repeated-marks →
cap-marks → NFC → confusables-and-NFC-to-a-fixed-point → drop-repeated-marks preset (the
fold is iterated with NFC for idempotency).

```ts
stripObfuscation('рroduсt') // => 'product'
canonicalize('ℝ𝕖𝕒𝕝 𝕥𝕖𝕩𝕥') // => 'Real text'
```

### `sanitizeFilename(text, options?)`

Turn arbitrary text into a filesystem-safe filename. `options.platform` is
`'universal'` (default), `'windows'`, or `'posix'`; `options.preserveExtension`
(`true`) keeps the final extension when truncating to `options.maxLength`.

```ts
sanitizeFilename('My: report*.txt') // => 'My_report.txt'
sanitizeFilename('CON', { platform: 'windows' }) // => '_CON'
sanitizeFilename('Ärger.txt', { lang: 'de' }) // => 'Aerger.txt'
```

!!! warning "A safe filename is not a safe URL path segment"

    `%` is legal in a filename, so one the caller typed is kept —
    `sanitizeFilename('..%2Fetc')` returns `'%2Fetc'`, with the literal `..` collapsed
    and the percent-encoded spelling of the same traversal left alone. A consumer that
    percent-decodes the result must validate *after* decoding.

    What this will not do is manufacture one: compatibility folding maps five code points
    to `%`, which used to assemble `%2E%2E%2F` out of input containing none. `%` never
    appears in the output unless it appeared in the input
    ([#721](https://github.com/raeq/disarm/issues/721)).

## Grapheme clusters

Operate on **user-perceived characters** rather than code points — an emoji, a
flag, or a base-plus-combining-mark counts as one.

### `graphemeLen(text)` · `graphemeSplit(text)` · `graphemeTruncate(text, maxGraphemes)`

```ts
graphemeLen('a👍b') // => 3
graphemeLen('🇬🇧') // => 1
graphemeSplit('a👍') // => ['a', '👍']
graphemeTruncate('héllo', 3) // => 'hél'
```

### `graphemeWidth(cluster, options?)` · `terminalWidth(text, options?)`

Display width in terminal columns by East Asian Width. Pass
`options.ambiguousWide: true` to count ambiguous-width characters as two columns.

```ts
graphemeWidth('👍') // => 2
terminalWidth('a👍') // => 3
terminalWidth('¡', { ambiguousWide: true }) // => 2
```

## Reverse transliteration & untranslatable scan

### `reverseTransliterate(text, options)`

Reverse-transliterate Latin back to a native script. `options.lang` is `'el'`
(Greek), `'ru'` (Russian), or `'uk'` (Ukrainian).

```ts
reverseTransliterate('Moskva', { lang: 'ru' }) // => 'Москва'
reverseTransliterate('Athina', { lang: 'el' }) // => 'Αθηνα'
```

### `findUntranslatable(text, options?)`

Every character with no romanization — the ones `transliterate` would replace —
as `{ char, offset }` objects (byte offset), in order. `options.scheme`/`lang`
mirror `transliterate`.

```ts
findUntranslatable('a\u{1F70A}') // => [{ char: '\u{1F70A}', offset: 1 }]
findUntranslatable('café') // => []
```

## Script analysis

### `detectScripts(text)` · `isMixedScript(text)` · `hasBidiConflict(text)`

The Unicode scripts present (first-appearance order, Common/Inherited excluded),
whether more than one is present, and whether the text mixes strong
left-to-right and strong right-to-left characters — the "BiDi Swap"
display-reorder precondition (fires on real letters, no `U+202x` override).

```ts
detectScripts('aМ') // => ['Latin', 'Cyrillic']
isMixedScript('aМ') // => true
hasBidiConflict('helloא') // => true   (Latin + Hebrew)
hasBidiConflict('helloМ') // => false  (Latin + Cyrillic, both LTR)
```

### `isSuspiciousHostname(host)`

Whether the hostname looks like a mixed-script / confusable / bidi-reorder IDN
spoof. Flags a mixed-script label, a Latin confusable, or a bidi-direction
conflict (the "BiDi Swap" precondition — an LTR brand label stacked on an RTL
domain). A `false` is not a safety guarantee — see the
[Threat Model](../THREAT_MODEL.md).

```ts
isSuspiciousHostname('pаypal.com') // => true
isSuspiciousHostname('varonis.com.ו.קום') // => true   (BiDi Swap)
isSuspiciousHostname('example.com') // => false
```

### `analyzeHostname(host)`

The full analysis behind `isSuspiciousHostname` — a `HostnameAnalysis` object with
the verdict plus the granular signals. `suspicious` is a **maximally conservative
screen** (an any-character confusable test flags essentially every non-Latin host),
not a precise verdict.

```ts
interface HostnameAnalysis {
  suspicious: boolean
  scripts: string[]
  mixedScript: boolean
  hasConfusables: boolean
  bidiConflict: boolean
  crossLabelScript: boolean
  labelScripts: string[][]
  wholeScriptConfusable: boolean          // graded signal, NOT folded into `suspicious`
  labelWholeScriptConfusable: boolean[]   // per-label, parallel to `labelScripts`
  canonical: string
}
```

```ts
analyzeHostname('example.com').labelScripts // => [['Latin'], ['Latin']]
// Whole-script spoof: an all-Cyrillic label skeletoning to a Latin brand.
analyzeHostname('аррӏе.com').wholeScriptConfusable // => true
analyzeHostname('аррӏе.com').labelWholeScriptConfusable // => [true, false]
analyzeHostname('аррӏе.com').canonical // => 'apple.com'
```

`wholeScriptConfusable` is a graded **signal, not a verdict**: on its own it fires
on short non-Latin ccTLDs (`ру`→`py`) and real words (`оса`→`oca`). The precise
policy — `wholeScriptConfusable(non-TLD label) && Latin TLD` — is caller-side (#545).

### `inspectAutoLang(text)`

Explain how `lang: 'auto'` detection resolves `text` — an object with `script` and
`chosenLang` (both `undefined` if undetected), the `reason`, and any
`discriminatorsHit`.

```ts
inspectAutoLang('Москва') // => { script: 'Cyrillic', chosenLang: 'ru', reason: 'script_default', discriminatorsHit: [] }
inspectAutoLang('Київ') // => { script: 'Cyrillic', chosenLang: 'uk', reason: 'discriminator', discriminatorsHit: ['ї'] }
```

### `langInfo(code)` · `scriptInfo(name)`

Look up static facts about a language profile or a Unicode script. `langInfo`
returns a `LangMeta` (`name`, `script`, `region`, `context`); `scriptInfo`
returns a `ScriptMeta` (`name`, `defaultLang`, `example`, `contextAware`). An
unknown `code`/`name` throws `DisarmInvalidArgument`.

```ts
langInfo('de').name // => 'German'
langInfo('ru').script // => 'Cyrillic'
scriptInfo('Cyrillic').defaultLang // => 'ru'
scriptInfo('Greek').example // => 'Ελληνικά'
```

### `confusablesVersion()`

The Unicode `confusables.txt` release the bundled confusable tables were folded
from. This is the **data** vintage, not the library version, and the two move
independently: a confusable fold is only as current as its table, so this is the number
to compare when auditing exposure or benchmarking disarm against another tool.

It is deliberately not called a Unicode version — disarm's tables do not all track one
release (case folding is 16.0, East Asian width 15.1.0; see
[Provenance](../provenance.md)). The tables also carry disarm's own cross-script
additions, so they are a superset of the named release, not a verbatim snapshot.

```ts
confusablesVersion() // => '17.0.0'
```

### `normalizeConfusables(text, options?)` — digit policy

disarm folds a non-Latin digit to the ASCII **digit**; upstream TR39 folds most of them
to a Latin **letter** — `०` to `o`, `೦` to `O`, `١` to `l`. Neither is wrong. disarm's
reading is right for prose, where a Devanagari zero really is a zero and folding it to a
letter corrupts the number. TR39's is right for an identifier *skeleton*, whose only job
is to make two confusable identifiers collide; it does not care whether the collision
target reads sensibly.
Three of the 47 divergent rows do not land on a letter: `٠` (U+0660) and `۰` (U+06F0)
fold to `.`, and `𑣣` (U+118E3) folds to the two characters `rn`. If the skeleton feeds a
label- or path-shaped key, that extra `.` changes its structure. Every value in the
override set is ASCII — `build.rs` asserts it — so nothing else needs guarding.


The two differ on 47 rows and agree on everything else. Reach for `tr39` when
comparing against a TR39-derived benchmark, and leave the default alone for text.

The policy is scoped to the Latin target. The override rows are generated from the
Latin table and carry TR39's Latin-script targets, so they mean nothing for another
script — with the target set to Cyrillic the policy is a no-op and the fold stays
numeric.

```ts
normalizeConfusables('g\u0966\u0966gle') // => 'g00gle'
normalizeConfusables('g\u0966\u0966gle', { digitPolicy: 'tr39' }) // => 'google'
```

### `mlNormalize(text, options?)`

ML/NLP normalization: resolve deletions → NFKC → emoji→text → transliterate → strip
accents → emoji→text → [case fold] → strip control → strip zero-width → collapse
whitespace → NFC. Produces clean, accent-free text
for tokenizers, embeddings, and feature extraction.

`foldCase` defaults to `true`, which suits the uncased tokenizers most pipelines use. Pass
`false` in front of a **cased** model: the fold is destructive, cannot be undone
downstream, and an uncased evaluation harness cannot measure what it cost. It restores
case, not diacritics — `stripAccents` is a separate step and still runs.

This folds **no** confusables, so it is not a homoglyph defence at any setting. Put
`normalizeConfusables` in front of it when a model needs both.

```ts
mlNormalize('José Martínez') // => 'jose martinez'
mlNormalize('José Martínez', { foldCase: false }) // => 'Jose Martinez'
mlNormalize('MÜNCHEN Straße', { lang: 'de' }) // => 'muenchen strasse'
mlNormalize('Hi 😀', { emojiStyle: 'none', foldCase: false }) // => 'Hi 😀'
```

### `unmappedConfusables(options?)` · `findUnmappedConfusables(text, options?)`

Coverage is not a score. A tool that folds 95% of known confusable sources is not 95%
safe — it is one query away from the other 5%. These accessors report **exposure**: the
sources disarm's bundled table does not fold, globally and for one input.

Most of the set is out of scope rather than missing (a source folding to a non-Latin
target does not belong in the to-Latin table), and it includes eight ASCII characters —
`"`, `%`, `0`, `1`, `I`, `` ` ``, `m`, `|` — because TR39 is a skeleton transform
(m→rn, I/1/|→l, 0→O, "→'', `→') whose rows disarm's table deliberately does not apply
(#1236). Nothing is filtered out: a coverage report that
quietly drops rows reads as coverage it does not have.

`findUnmappedConfusables` is the confusables analogue of `findUntranslatable` and shares
its shape: `{ char, offset }` with a byte offset, in order of appearance. Composition
runs as it does in the fold, so a decomposed homoglyph whose precomposed form is mapped
counts as covered.

```ts
// Cyrillic а folds, so it is covered — not exposure.
unmappedConfusables().has('\u0430') // => false
// TR39 skeleton source m→rn, deliberately not applied.
unmappedConfusables().has('m') // => true

findUnmappedConfusables('p\u0430ypal') // => [] — the spoof is recovered
findUnmappedConfusables('am') // => [{ char: 'm', offset: 1 }]
```

### `listScripts()` · `listContextLangs()`

Enumerate, respectively, every Unicode script name known to the transliteration
tables and every language code that has a context-aware transliteration profile.

```ts
listScripts().includes('Latin') // => true
listContextLangs() // => ['ar', 'fa', 'he']
```

## Anomaly detection

### `anomalySeverity(kind)`

The level a finding of this kind carries, by the name a report holds: `'error'` or `'warning'`.
`smuggled` is the one `'error'`. See [the anomaly guide](../user-guide/anomaly-detection.md).

### `hasAnomalies(text, lexicon?)` · `inspectAnomalies(text, lexicon?)`

Flag text carrying out-of-place characters that disguise a real word — a
cross-script homoglyph, leet, segmentation, a zero-width / bidi control, or zalgo.
Reports a technical fact, not intent. `lexicon` is a `Set` or array of common
words (used only by the leet and segmentation branches). `inspectAnomalies`
returns an `AnomalyReport` (`anomalous`, `kinds`, `findings` — each `{ kind,
token, start, end, detail, reason }` — and `reason`). See
[Anomaly Detection](../user-guide/anomaly-detection.md) for the detected classes.

```ts
hasAnomalies('get fr33 now', ['free'])       // => true
inspectAnomalies('paypаl', ['paypal']).kinds // => ['mixed_script']
```

## Errors

Everything disarm throws is a `DisarmError` (a subclass of `Error`), so a single
`instanceof DisarmError` catches the whole surface — every function, the `Lexicon`
constructor and the `Pipeline` methods. Bad input — an unknown
scheme/target/form/platform token or `lang`, a size that is not a non-negative
integer, an argument of the wrong type — throws the more specific
`DisarmInvalidArgument`.

| Class | Thrown for |
| --- | --- |
| `DisarmError` | Base class — `instanceof` this to catch everything. |
| `DisarmInvalidArgument` | An invalid argument (bad token, unknown `lang`, bad size, wrong type). |

```ts
import { transliterate, DisarmError, DisarmInvalidArgument } from 'disarm'

try {
  transliterate('x', { scheme: 'klingon' })
} catch (e) {
  if (e instanceof DisarmInvalidArgument) console.warn(e.message)
}
```

## Policy pipelines

### `getPipeline(profile)` · `Pipeline#process`

`Pipeline.withDigitPolicy(policy)` returns a copy whose confusable passes fold under
`policy` (#646); a profile with no confusables step throws rather than keeping a setting
that would never run.

Build a reusable, precompiled pipeline handle for a named policy profile, then
apply it to any number of inputs — the profile's steps are resolved and compiled
once with `getPipeline`, so each `pipe.process(...)` call only runs the
transforms. An unknown profile name throws `DisarmInvalidArgument`.

```ts
import { getPipeline } from 'disarm'

// Build the handle once, then reuse it across inputs:
//   const pipe = getPipeline('search_index')
//   pipe.process(input)
getPipeline('search_index').process('Café') // => 'cafe'
getPipeline('search_index').process('Москва') // => 'moskva'
```

## Malformed input (lone surrogates / invalid UTF-16)

Every text entry point sanitizes malformed input at the boundary with a uniform,
defined contract (shared with the Python and Ruby bindings) — see the
[Threat Model](../THREAT_MODEL.md#malformed-unicode-input-at-the-binding-boundary-469). A JS string with
broken UTF-16 (lone surrogates) is interpreted as **WTF-8 → UTF-8**: a well-formed
high+low pair recombines into its astral scalar, and each genuinely lone surrogate code
unit becomes exactly one `U+FFFD`. No call throws an encoding error on this input, and the
result equals the same call on the sanitized string.

The substituted `U+FFFD` is **terminal** — it neutralizes the malformed unit, it does
**not** recover the original bytes, so a token a surrogate was splitting stays split.
Valid input, astral characters included, is unaffected.

```ts
// a lone high surrogate becomes one U+FFFD (the call does not throw)
foldCase('a\uD800b') // => 'a�b'
// a well-formed high+low pair is read as its one astral scalar, not two U+FFFD
foldCase('😀') // => '\u{1F600}'
```

## Stability

The npm package version tracks the Rust crate and the Python/Ruby packages. The
binding inherits the core's behavioural guarantees and limits verbatim — read the
[Threat Model](../THREAT_MODEL.md) before relying on it in a security context, and
note that transliteration **output** is data-driven (Unicode tables, romanization
standards) and can change across releases without being treated as a breaking
change.

Not yet surfaced (compose the primitives, or reach for another binding): the
`stripFormat` preset, the fluent `Text` builder, and the output
encoders / encoding family (`escapeHtml`, `percentEncode`, `stripLogInjection`,
`detectEncoding`, `decodeToUtf8`). In particular `stripLogInjection` — a
security-relevant control — is **not** available here; neutralize log-injection
at the sink, or use the Python binding. The `canonicalize` / `stripObfuscation`
presets and the `getPipeline` policy-profile registry **are** exposed — see
[Policy pipelines](#policy-pipelines).
