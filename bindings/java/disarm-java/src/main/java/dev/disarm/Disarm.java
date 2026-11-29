package dev.disarm;

import dev.disarm.internal.Native;
import java.util.List;
import java.util.Objects;

/**
 * Idiomatic Java entry point for disarm — Unicode confusable / text-security
 * building blocks backed by a native Rust core.
 *
 * <p>The Rust mechanism is transparent: add the dependency and call the static
 * methods; the native library loads itself on first use (see
 * {@code dev.disarm.internal.NativeLoader}). Enums stand in for the core's string
 * tokens, and nullable {@code lang} arguments are modelled as overloads.
 *
 * <pre>{@code
 * String ascii = Disarm.transliterate("Ｈéllo");            // "Hello"
 * String ru    = Disarm.transliterate("Москва",
 *                    TransliterateOptions.builder().lang("ru").build());
 * boolean spoof = Disarm.isSuspiciousHostname("аpple.com");  // Cyrillic 'а'
 * }</pre>
 */
public final class Disarm {

    private Disarm() {}

    private static String req(String text) {
        return Objects.requireNonNull(text, "text");
    }

    // ── Transliteration ────────────────────────────────────────────────────────

    /** Unicode → ASCII with the default scheme. */
    public static String transliterate(String text) {
        return Native.transliterate(req(text));
    }

    /**
     * Unicode → ASCII with an explicit scheme and/or language profile. An unknown
     * language code throws {@link DisarmInvalidArgumentException}, as in every binding.
     */
    public static String transliterate(String text, TransliterateOptions options) {
        req(text);
        Objects.requireNonNull(options, "options");
        return Native.transliterateOpts(text, options.scheme(), options.lang());
    }

    /** Reverse-transliterate Latin → native script. {@code lang} is {@code "el"|"ru"|"uk"}. */
    public static String reverseTransliterate(String text, String lang) {
        req(text);
        Objects.requireNonNull(lang, "lang");
        return Native.reverseTransliterate(text, lang);
    }

    // ── Confusables ────────────────────────────────────────────────────────────

    /** Fold cross-script confusables toward {@code target}, with the numeric digit policy. */
    public static String normalizeConfusables(String text, TargetScript target) {
        return normalizeConfusables(text, target, DigitPolicy.NUMERIC);
    }

    /**
     * Fold cross-script confusables toward {@code target}, choosing how non-Latin digits
     * fold.
     *
     * <p>{@link DigitPolicy#NUMERIC} is right for prose; {@link DigitPolicy#TR39} is what
     * an identifier skeleton wants. The two differ on 47 rows and agree everywhere
     * else. {@link DigitPolicy#TR39} applies to {@link TargetScript#LATIN} only; with any
     * other target it is a no-op.
     */
    public static String normalizeConfusables(
            String text, TargetScript target, DigitPolicy digitPolicy) {
        req(text);
        Objects.requireNonNull(target, "target");
        Objects.requireNonNull(digitPolicy, "digitPolicy");
        return Native.normalizeConfusables(text, target.token(), digitPolicy.token());
    }

    /** Whether {@code text} contains a character confusable with {@code target}. */
    public static boolean isConfusable(String text, TargetScript target) {
        req(text);
        Objects.requireNonNull(target, "target");
        return Native.isConfusable(text, target.token());
    }

    // ── Canonicalization primitives ────────────────────────────────────────────

    public static String stripAccents(String text) {
        return Native.stripAccents(req(text));
    }

    public static String foldCase(String text) {
        return Native.foldCase(req(text));
    }

    /**
     * Whether {@code text} is a stable identity key under case folding — whether
     * {@link #foldCase} and {@code String.toLowerCase()} agree on it.
     *
     * <p>{@code false} means some other string folds to the same value, so a table keyed on
     * this one can collide: {@code "groß.txt"} and {@code "gross.txt"} are the pair node-tar
     * collided on (CVE-2026-23950). It states a fact about the string, not suspicion.
     */
    public static boolean isCaseFoldStable(String text) {
        return Native.isCaseFoldStable(req(text));
    }

    /**
     * Which of {@code values} are the same name under {@code key}.
     *
     * <p>Every other disarm detector is a single-string predicate, and a collision is not a
     * property of a single string — {@code "groß.txt"} is an ordinary German filename, and
     * {@code "аdmin"} is only a problem next to {@code "admin"}. This is the set-shaped
     * question node-tar's {@code PathReservations} guard failed to ask (CVE-2026-23950).
     *
     * <p>{@code key} is one of {@code "fold_case"}, {@code "search_key"},
     * {@code "catalog_key"}, {@code "canonicalize"}, {@code "canonicalize_strict"},
     * {@code "normalize_confusables"}. There is no default: a stronger key finds more
     * collisions, including ones nobody attacked, so the choice is the policy.
     *
     * @param values the set to check; order is preserved in the report
     * @param key    which reducer builds the keys
     * @param lang   language hint for {@code search_key} / {@code catalog_key}, or null
     */
    public static List<KeyCollision> findKeyCollisions(List<String> values, String key, String lang) {
        Objects.requireNonNull(values, "values");
        Objects.requireNonNull(key, "key");
        return Native.findKeyCollisions(values.toArray(new String[0]), key, lang);
    }

    /** {@link #findKeyCollisions(List, String, String)} with no language hint. */
    public static List<KeyCollision> findKeyCollisions(List<String> values, String key) {
        return findKeyCollisions(values, key, null);
    }

    /** Replace emoji with their plain names (skin-tone modifiers preserved). */
    public static String demojize(String text) {
        return demojize(text, false);
    }

    /**
     * Replace emoji with their plain names; {@code stripModifiers} drops skin-tone marks.
     * An emoji CLDR cannot name (a regional indicator or a Plane 14 tag character
     * standing alone) becomes {@code "[?]"}, as in every binding.
     */
    public static String demojize(String text, boolean stripModifiers) {
        return Native.demojize(req(text), stripModifiers);
    }

    /** {@link #replaceEmoji(String, String)} with an empty replacement, which removes them. */
    public static String replaceEmoji(String text) {
        return replaceEmoji(text, "");
    }

    /**
     * Replace every emoji with {@code replacement}, verbatim (#972).
     *
     * <p>The counterpart to {@link #demojize(String)}, and a different question of a
     * different table. {@code demojize} asks what CLDR calls a character, so its domain
     * is the name table, which is wider than the emoji. This asks whether the UCD calls
     * it an emoji — {@code Emoji_Presentation=Yes}, an {@code Emoji=Yes} base carrying
     * {@code U+FE0F} (not an {@code Extended_Pictographic} one, so a black star with a
     * selector stays), and the ZWJ, modifier, keycap and flag sequences on those. Nothing else moves.
     *
     * <p>{@code replacement} is inserted exactly as given, with no padding: {@code ""}
     * closes an intra-word split and {@code " "} keeps two words apart, and no rule
     * serves both.
     */
    public static String replaceEmoji(String text, String replacement) {
        Objects.requireNonNull(replacement, "replacement");
        return Native.replaceEmoji(req(text), replacement);
    }

    // ── Normalization ──────────────────────────────────────────────────────────

    public static String normalize(String text, NormalizationForm form) {
        req(text);
        Objects.requireNonNull(form, "form");
        return Native.normalize(text, form.token());
    }

    public static boolean isNormalized(String text, NormalizationForm form) {
        req(text);
        Objects.requireNonNull(form, "form");
        return Native.isNormalized(text, form.token());
    }

    // ── Text cleaning ──────────────────────────────────────────────────────────

    public static String collapseWhitespace(String text) {
        return Native.collapseWhitespace(req(text));
    }

    public static String stripControlChars(String text) {
        return Native.stripControlChars(req(text));
    }

    public static String stripZeroWidthChars(String text) {
        return Native.stripZeroWidthChars(req(text));
    }

    public static String stripBidi(String text) {
        return Native.stripBidi(req(text));
    }

    /** Strip the Unicode Tags block (U+E0000–U+E007F), preserving valid emoji flags. */
    public static String stripTags(String text) {
        return Native.stripTags(req(text));
    }

    /** Strip every variation selector (VS1–VS256). */
    public static String stripVariationSelectors(String text) {
        return Native.stripVariationSelectors(req(text));
    }

    /** Strip every Unicode noncharacter. */
    public static String stripNoncharacters(String text) {
        return Native.stripNoncharacters(req(text));
    }

    /** Strip every Private Use Area code point. */
    public static String stripPua(String text) {
        return Native.stripPua(req(text));
    }

    /** Cap the marks of each combining class on one base at {@code maxMarks} ("de-zalgo"). */
    public static String stripZalgo(String text, int maxMarks) {
        return Native.stripZalgo(req(text), maxMarks);
    }

    /** Whether any base in {@code text} carries more than {@code threshold} marks of one combining class. */
    public static boolean isZalgo(String text, int threshold) {
        return Native.isZalgo(req(text), threshold);
    }

    // ── Slugs & filenames ──────────────────────────────────────────────────────

    /** Generate a URL-safe slug with default options. */
    public static String slugify(String text) {
        return slugify(text, SlugOptions.builder().build());
    }

    /**
     * Generate a URL-safe slug with explicit options. An unknown language code throws
     * {@link DisarmInvalidArgumentException}.
     */
    public static String slugify(String text, SlugOptions options) {
        req(text);
        Objects.requireNonNull(options, "options");
        return Native.slugify(
                text,
                options.separator(),
                options.lowercase(),
                options.maxLength(),
                options.wordBoundary(),
                options.saveOrder(),
                options.stopwords(),
                options.allowUnicode(),
                options.lang(),
                options.entities(),
                options.decimal(),
                options.hexadecimal(),
                options.safeChars());
    }

    /**
     * Turn arbitrary text into a filesystem-safe filename with default options.
     *
     * <p>A safe <em>filename</em>, not a safe URL path segment. {@code %} is legal in a
     * filename, so one the caller typed is kept — {@code sanitizeFilename("..%2Fetc")}
     * returns {@code "%2Fetc"} — and a consumer that percent-decodes the result must
     * validate <em>after</em> decoding. What this will not do is manufacture one:
     * every {@code %} in the output is one the input contained, or part of the
     * separator (#721).
     */
    public static String sanitizeFilename(String text) {
        return sanitizeFilename(text, SanitizeFilenameOptions.builder().build());
    }

    /**
     * Turn arbitrary text into a filesystem-safe filename with explicit options.
     *
     * <p>The separator must be printable, non-space ASCII with no character illegal on the
     * platform and no path separator ({@code /}, {@code \}); anything else throws
     * {@link DisarmInvalidArgumentException}. An empty separator is allowed, and so is a
     * single space on its own.
     */
    public static String sanitizeFilename(String text, SanitizeFilenameOptions options) {
        req(text);
        Objects.requireNonNull(options, "options");
        return Native.sanitizeFilename(
                text,
                options.separator(),
                options.maxLength(),
                options.platform().token(),
                options.lang(),
                options.preserveExtension());
    }

    // ── Deobfuscation & security presets ───────────────────────────────────────

    public static String stripObfuscation(String text) {
        return stripObfuscation(text, DigitPolicy.NUMERIC);
    }

    /**
     * {@link #stripObfuscation(String)} under a digit policy (#896). {@link DigitPolicy#NUMERIC} is
     * byte-identical to the one-argument form; {@link DigitPolicy#TR39} reads a confusable
     * digit as the letter it resembles; {@link DigitPolicy#PRESERVE} keeps a non-Latin
     * numeral in its script.
     */
    public static String stripObfuscation(String text, DigitPolicy digitPolicy) {
        req(text);
        Objects.requireNonNull(digitPolicy, "digitPolicy");
        return Native.stripObfuscation(text, digitPolicy.token());
    }

    /** Whether {@code text} is already its own canonical form under {@code canonicalize}. */
    public static boolean isCanonical(String text) {
        return isCanonical(text, "canonicalize");
    }

    /**
     * Whether {@code text} is already its own canonical form under {@code preset} (#730).
     *
     * <p>The verification-path counterpart to the presets: text in, normalized text out is
     * the generation path, and this is the question a caller asks about bytes that arrive
     * already bound. {@link #hasAnomalies} is not this predicate — 142,760 assigned code
     * points are reported clean by the detector and are not their own canonical form.
     *
     * @throws DisarmInvalidArgumentException if {@code preset} names neither a preset nor a
     *     profile
     */
    public static boolean isCanonical(String text, String preset) {
        req(text);
        Objects.requireNonNull(preset, "preset");
        return Native.isCanonical(text, preset);
    }

    /**
     * Canonicalize text for security-sensitive comparison. Not an output sanitizer —
     * encode at the sink.
     *
     * <p>Two steps introduce ASCII, not one (#719): the leading NFKC, and the confusable
     * fold, which reaches characters NFKC leaves alone. {@code U+2236 RATIO} becomes
     * {@code :}, {@code U+2044 FRACTION SLASH} becomes {@code /}, {@code U+2216 SET
     * MINUS} becomes {@code \}. A string that carried no delimiter can leave here
     * carrying one. {@code inspectAnomalies} reports it as {@code confusable} <em>when the
     * word also carries an ASCII letter</em>, which is the gate that keeps ordinary
     * non-Latin text from firing; a delimiter-only string is not reported.
     */
    public static String canonicalize(String text) {
        return canonicalize(text, DigitPolicy.NUMERIC);
    }

    /**
     * {@link #canonicalize(String)} under a digit policy (#896). {@link DigitPolicy#NUMERIC} is
     * byte-identical to the one-argument form; {@link DigitPolicy#TR39} reads a confusable
     * digit as the letter it resembles; {@link DigitPolicy#PRESERVE} keeps a non-Latin
     * numeral in its script.
     */
    public static String canonicalize(String text, DigitPolicy digitPolicy) {
        req(text);
        Objects.requireNonNull(digitPolicy, "digitPolicy");
        return Native.canonicalize(text, digitPolicy.token());
    }

    /**
     * Canonicalize, but throw rather than silently normalize a structural difference away.
     *
     * <p>The half of the pair that lets a caller <em>reject</em> input instead of
     * comparing a value the sender never wrote — the useful behaviour when the comparison
     * decides access rather than ranks a search result.
     *
     * @throws DisarmException if the text cannot be canonicalized unambiguously
     */
    public static String canonicalizeStrict(String text) {
        return canonicalizeStrict(text, DigitPolicy.NUMERIC);
    }

    /**
     * {@link #canonicalizeStrict(String)} under a digit policy (#896). {@link DigitPolicy#NUMERIC} is
     * byte-identical to the one-argument form; {@link DigitPolicy#TR39} reads a confusable
     * digit as the letter it resembles; {@link DigitPolicy#PRESERVE} keeps a non-Latin
     * numeral in its script.
     */
    public static String canonicalizeStrict(String text, DigitPolicy digitPolicy) {
        req(text);
        Objects.requireNonNull(digitPolicy, "digitPolicy");
        return Native.canonicalizeStrict(text, digitPolicy.token());
    }

    /**
     * Strip the non-interchange and invisible classes while keeping the script.
     *
     * <p>Unlike {@link #canonicalize} it folds no confusables, so non-Latin text keeps its
     * script. It cannot be rebuilt from the universal {@code strip*} methods, and the
     * difference runs both ways: this preserves the private-use area (icon fonts) and
     * keeps the VS15/VS16 presentation selectors after a base, which the naive chain
     * deletes, and it collapses TAB/LF to a space, which the primitives leave alone.
     */
    public static String stripFormat(String text) {
        return Native.stripFormat(req(text));
    }

    /** Case/accent/script-insensitive search lookup key. */
    public static String searchKey(String text) {
        return searchKey(text, null);
    }

    /** Search key with a transliteration language profile ({@code null} for none). */
    public static String searchKey(String text, String lang) {
        return searchKey(text, lang, DigitPolicy.NUMERIC);
    }

    /**
     * {@link #searchKey(String, String)} under a digit policy (#896), applied on the raw text
     * before transliteration consumes the non-Latin digit the policy reads. {@link
     * DigitPolicy#PRESERVE} keeps a numeral through the fold, and transliteration then
     * romanizes it anyway — a key that maps every script to Latin cannot keep one.
     */
    public static String searchKey(String text, String lang, DigitPolicy digitPolicy) {
        req(text);
        Objects.requireNonNull(digitPolicy, "digitPolicy");
        return Native.searchKey(text, lang, digitPolicy.token());
    }

    /** Collation sort key (preserves base accented characters for correct ordering). */
    public static String sortKey(String text) {
        return sortKey(text, null);
    }

    public static String sortKey(String text, String lang) {
        return sortKey(text, lang, DigitPolicy.NUMERIC);
    }

    /**
     * {@link #sortKey(String, String)} under a digit policy (#896), applied on the raw text
     * before transliteration consumes the non-Latin digit the policy reads. {@link
     * DigitPolicy#PRESERVE} keeps a numeral through the fold, and transliteration then
     * romanizes it anyway — a key that maps every script to Latin cannot keep one.
     */
    public static String sortKey(String text, String lang, DigitPolicy digitPolicy) {
        req(text);
        Objects.requireNonNull(digitPolicy, "digitPolicy");
        return Native.sortKey(text, lang, digitPolicy.token());
    }

    /** Library-catalog deduplication key (search key plus confusable folding). */
    public static String catalogKey(String text) {
        return catalogKey(text, null, false);
    }

    public static String catalogKey(String text, String lang) {
        return catalogKey(text, lang, false);
    }

    public static String catalogKey(String text, String lang, boolean strictIso9) {
        return catalogKey(text, lang, strictIso9, DigitPolicy.NUMERIC);
    }

    /** {@link #catalogKey(String, String, boolean)} under a digit policy (#896). */
    public static String catalogKey(
            String text, String lang, boolean strictIso9, DigitPolicy digitPolicy) {
        req(text);
        Objects.requireNonNull(digitPolicy, "digitPolicy");
        return Native.catalogKey(text, lang, strictIso9, digitPolicy.token());
    }

    /**
     * The TR39 identifier skeleton plus the two prototype classes disarm's table keeps
     * apart (#650). A <em>spoof key</em>: its only job is to make confusable identifiers
     * collide, and its output is never for display. The letter half only; see {@link
     * #skeletonKey(String, DigitPolicy)} for the digit half.
     */
    public static String skeletonKey(String text) {
        return skeletonKey(text, DigitPolicy.NUMERIC);
    }

    /**
     * {@link #skeletonKey(String)} under a digit policy: {@link DigitPolicy#TR39} adds
     * {@code 1 ≡ l} and {@code 0 ≡ O}, which is what an identifier skeleton wants and what a
     * deduplication key must not have.
     */
    public static String skeletonKey(String text, DigitPolicy digitPolicy) {
        req(text);
        Objects.requireNonNull(digitPolicy, "digitPolicy");
        return Native.skeletonKey(text, digitPolicy.token());
    }

    /**
     * Levenshtein edit distance between {@code a} and {@code b}, in characters (#894) — the
     * one class of registry spoofing the confusable tables deliberately do not model
     * ({@code paypa1}, {@code adm1n}). Canonicalize both sides first when composed and
     * decomposed spellings should compare equal.
     */
    public static long editDistance(String a, String b) {
        return Native.editDistance(req(a), req(b));
    }

    /** {@link #nearestMatch(String, List, long)} with a threshold of one edit. */
    public static NearestMatch nearestMatch(String value, List<String> candidates) {
        return nearestMatch(value, candidates, 1);
    }

    /**
     * The candidate closest to {@code value}, with its distance, or {@code null} beyond
     * {@code maxDistance} (#894). Reports; it does not decide. An exact match is reported
     * with distance 0, and ties go to the first candidate at the lowest distance.
     */
    public static NearestMatch nearestMatch(String value, List<String> candidates, long maxDistance) {
        req(value);
        Objects.requireNonNull(candidates, "candidates");
        List<NearestMatch> hits =
                Native.nearestMatch(value, candidates.toArray(new String[0]), maxDistance);
        return hits.isEmpty() ? null : hits.get(0);
    }

    // ── Grapheme clusters ──────────────────────────────────────────────────────

    /** Number of grapheme clusters (user-perceived characters) in {@code text}. */
    public static long graphemeLen(String text) {
        return Native.graphemeLen(req(text));
    }

    /** Truncate to at most {@code maxGraphemes} grapheme clusters. */
    public static String graphemeTruncate(String text, int maxGraphemes) {
        return Native.graphemeTruncate(req(text), maxGraphemes);
    }

    /** Split {@code text} into its grapheme clusters, in order. */
    public static List<String> graphemeSplit(String text) {
        return List.of(Native.graphemeSplit(req(text)));
    }

    /** Display width of a single grapheme cluster (narrow ambiguous). */
    public static long graphemeWidth(String cluster) {
        return graphemeWidth(cluster, false);
    }

    public static long graphemeWidth(String cluster, boolean ambiguousWide) {
        return Native.graphemeWidth(Objects.requireNonNull(cluster, "cluster"), ambiguousWide);
    }

    /** Total terminal display width of {@code text} (narrow ambiguous). */
    public static long terminalWidth(String text) {
        return terminalWidth(text, false);
    }

    public static long terminalWidth(String text, boolean ambiguousWide) {
        return Native.terminalWidth(req(text), ambiguousWide);
    }

    // ── Hostname / script analysis ─────────────────────────────────────────────

    /**
     * Whether the hostname looks like a mixed-script / confusable / bidi-reorder IDN
     * spoof. A {@code false} asserts nothing was <em>found</em>, not that the host is safe.
     */
    public static boolean isSuspiciousHostname(String host) {
        return Native.isSuspiciousHostname(Objects.requireNonNull(host, "host"));
    }

    /**
     * Analyze a hostname for Unicode homoglyph spoofing, returning the full
     * {@link HostnameAnalysis} (verdict + granular signals). {@link #isSuspiciousHostname}
     * is the boolean shorthand for {@link HostnameAnalysis#suspicious()}.
     */
    public static HostnameAnalysis analyzeHostname(String host) {
        return analyzeHostname(host, false);
    }

    /**
     * Full hostname homoglyph analysis, optionally folding ASCII digraphs that can
     * impersonate a single letter — {@code rn} to {@code m}, {@code vv} to {@code w},
     * {@code cl} to {@code d} — into {@code canonical}, so {@code arnazon.com}
     * canonicalizes to {@code amazon.com} (#562).
     *
     * <p><b>Off by default and confined to hostnames.</b> Unconditional contraction is
     * worse than none: {@code rn} to {@code m} is right for {@code arnazon} and wrong for
     * {@code earnings}, {@code turnip}, {@code born}.
     */
    public static HostnameAnalysis analyzeHostname(String host, boolean contractions) {
        return Native.analyzeHostname(Objects.requireNonNull(host, "host"), contractions);
    }

    /** Whether {@code text} mixes characters from more than one script. */
    public static boolean isMixedScript(String text) {
        return Native.isMixedScript(req(text));
    }

    /**
     * All twelve UAX #9 explicit formatting characters, uncontexted.
     *
     * <p>The counterpart to {@link #hasBidiConflict}, which reads strong-direction
     * letters and is blind to these; the two are disjoint. The anomaly detector's
     * {@code bidi} kind reports nine of the twelve, holding back LRM, RLM and ALM
     * because a lone directional mark is ordinary in right-to-left text.
     */
    public static boolean hasBidiControl(String text) {
        return Native.hasBidiControl(req(text));
    }

    /** Whether {@code text} mixes strong LTR and strong RTL characters ("BiDi Swap" precondition). */
    public static boolean hasBidiConflict(String text) {
        return Native.hasBidiConflict(req(text));
    }

    /** The Unicode scripts present in {@code text}, in first-appearance order (UCD identifiers). */
    public static List<String> detectScripts(String text) {
        return List.of(Native.detectScripts(req(text)));
    }

    // ── Metadata listings ──────────────────────────────────────────────────────

    /**
     * The UCD release disarm's normalizer implements.
     *
     * <p>Not a library-wide Unicode version — the bundled tables track different releases
     * and {@code docs/provenance.md} is the census. This is the one integrators ask about,
     * because it decides whether disarm's normalization agrees with the platform's.
     */
    public static String unicodeVersion() {
        return Native.unicodeVersion();
    }

    /**
     * Whether a key stored under an earlier release still compares equal.
     *
     * <p>A monotonic counter, not a version: two artifacts reporting the same value
     * produce the same key for the same input, and different values mean reindex. The
     * value is meaningless in isolation, which is deliberate — the question a key consumer
     * has is a comparison, not a lookup.
     */
    public static int keySchemaVersion() {
        return Native.keySchemaVersion();
    }

    /**
     * The Unicode {@code confusables.txt} release the bundled confusable tables were
     * folded from, e.g. {@code "17.0.0"}.
     *
     * <p>Not a Unicode version for the library as a whole: the case-folding and width
     * tables track different releases (see {@code docs/provenance.md}). Use this to
     * answer "is my confusables fold stale?" without inferring it from behaviour.
     */
    public static String confusablesVersion() {
        return Native.confusablesVersion();
    }

    /** Every Unicode script name known to the transliteration tables. */
    public static List<String> listScripts() {
        return List.of(Native.listScripts());
    }

    /** Every language code that has a context-aware transliteration profile. */
    public static List<String> listContextLangs() {
        return List.of(Native.listContextLangs());
    }

    /** Every language code {@code transliterate} accepts as {@code lang}, sorted (#981). */
    public static List<String> listLangs() {
        return List.of(Native.listLangs());
    }

    /**
     * Every policy profile name {@link #getPipeline(String)} accepts, sorted (#981). Each
     * one's {@link Pipeline#purpose()} says what it is for.
     */
    public static List<String> listProfiles() {
        return List.of(Native.listProfiles());
    }

    /**
     * Every language code with a reverse table, from Latin back to the native script
     * (#981).
     */
    public static List<String> reverseLangs() {
        return List.of(Native.reverseLangs());
    }

    // ── Reusable handles & anomalies ────────────────────────────────────────────

    /**
     * Build a reusable {@link Pipeline} for a named policy profile, one of
     * {@link #listProfiles()}. Throws {@link DisarmInvalidArgumentException} on an unknown
     * profile. The returned
     * pipeline holds a native resource — close it (try-with-resources).
     */
    public static Pipeline getPipeline(String profile) {
        Objects.requireNonNull(profile, "profile");
        return new Pipeline(Native.pipelineNew(profile));
    }

    /** Whether {@code text} trips any anomaly against a word list (per-call set build). */
    public static boolean hasAnomalies(String text, List<String> words) {
        req(text);
        Objects.requireNonNull(words, "words");
        return Native.hasAnomaliesWords(text, words.toArray(new String[0]));
    }

    /** Whether {@code text} trips any anomaly against a prebuilt {@link Lexicon}. */
    public static boolean hasAnomalies(String text, Lexicon lexicon) {
        req(text);
        Objects.requireNonNull(lexicon, "lexicon");
        return Native.hasAnomalies(text, lexicon.handle());
    }

    /**
     * The level a finding of this kind carries, by the name a report holds: {@code "error"} or
     * {@code "warning"}, which are SARIF's names. {@code smuggled} is the one {@code "error"},
     * because it fires only on a run that decodes to readable text.
     *
     * @throws DisarmInvalidArgumentException if {@code kind} names no anomaly kind
     */
    public static String anomalySeverity(String kind) {
        req(kind);
        return Native.anomalySeverity(kind);
    }

    /** Full anomaly report against a word list (per-call set build). */
    public static AnomalyReport inspectAnomalies(String text, List<String> words) {
        req(text);
        Objects.requireNonNull(words, "words");
        return Native.inspectAnomaliesWords(text, words.toArray(new String[0]));
    }

    /** Full anomaly report against a prebuilt {@link Lexicon}. */
    public static AnomalyReport inspectAnomalies(String text, Lexicon lexicon) {
        req(text);
        Objects.requireNonNull(lexicon, "lexicon");
        return Native.inspectAnomalies(text, lexicon.handle());
    }

    // ── Introspection & metadata ────────────────────────────────────────────────

    /** Static facts about a language {@code code}; throws on an unknown code. */
    public static LangMeta langInfo(String code) {
        Objects.requireNonNull(code, "code");
        return Native.langInfo(code);
    }

    /** Static facts about a script by {@code name}; throws on an unknown name. */
    public static ScriptMeta scriptInfo(String name) {
        Objects.requireNonNull(name, "name");
        return Native.scriptInfo(name);
    }

    /**
     * TR39 sources whose prototype is in {@code script}, and how many disarm folds (#963).
     *
     * <p>The denominator {@link #unmappedConfusables} does not have: that measures one
     * bundled table against the whole 6,565-source population, so a script disarm ships
     * no table for reports a number determined by that absence rather than by its
     * coverage. A script disarm knows that TR39 never uses as a prototype returns 0 of 0.
     *
     * @throws DisarmInvalidArgumentException if {@code script} is not a known script
     */
    public static ConfusableCoverage confusableCoverage(String script) {
        Objects.requireNonNull(script, "script");
        return Native.confusableCoverage(script);
    }

    /** Explain how {@code lang: "auto"} detection resolves {@code text}. */
    public static AutoLangInspection inspectAutoLang(String text) {
        return Native.inspectAutoLang(req(text));
    }

    /**
     * ML/NLP normalization with every default: CLDR emoji expansion, no transliteration
     * language, case folding on.
     */
    public static String mlNormalize(String text) {
        return mlNormalize(text, MlNormalizeOptions.defaults());
    }

    /**
     * ML/NLP normalization: resolve deletions → NFKC → emoji→text → transliterate →
     * strip accents → emoji→text → [case fold] → strip control → strip zero-width →
     * collapse whitespace → NFC.
     *
     * <p>Folds no confusables, so it is <b>not</b> a homoglyph defence at any setting;
     * compose it after {@link #normalizeConfusables(String, TargetScript)} when a model
     * needs both.
     */
    public static String mlNormalize(String text, MlNormalizeOptions options) {
        req(text);
        Objects.requireNonNull(options, "options");
        return Native.mlNormalize(text, options.lang(), options.emojiStyle(), options.foldCase());
    }

    /**
     * Every upstream confusable source the bundled {@code target} table does not fold.
     *
     * <p>Read as exposure, not as a score — this is where an adaptive attacker goes once
     * the mapped sources stop working. It includes eight ASCII characters
     * ({@code "}, {@code %}, {@code 0}, {@code 1}, {@code I}, {@code `}, {@code m},
     * {@code |}): TR39 is a skeleton transform, and disarm's table deliberately does not
     * apply those rows because folding a legitimate {@code m} to {@code rn} corrupts prose
     * and folding {@code "} to {@code ''} breaks every JSON document (#1236).
     */
    public static List<String> unmappedConfusables(TargetScript target) {
        Objects.requireNonNull(target, "target");
        return List.of(Native.unmappedConfusables(target.token()));
    }

    /**
     * Confusable sources in {@code text} the bundled {@code target} table does not fold,
     * in order — the confusables analogue of {@link #findUntranslatable(String)}, with
     * the same byte-offset convention.
     */
    public static List<UnmappedConfusable> findUnmappedConfusables(String text, TargetScript target) {
        req(text);
        Objects.requireNonNull(target, "target");
        return Native.findUnmappedConfusables(text, target.token());
    }

    /** {@link #findUnmappedConfusables(String, TargetScript)} against the Latin table. */
    public static List<UnmappedConfusable> findUnmappedConfusables(String text) {
        return findUnmappedConfusables(text, TargetScript.LATIN);
    }

    /** Characters with no transliteration under the default scheme, in order. */
    public static List<Untranslatable> findUntranslatable(String text) {
        return findUntranslatable(text, TransliterateOptions.builder().build());
    }

    /** Characters with no transliteration under the given options, in order. */
    public static List<Untranslatable> findUntranslatable(String text, TransliterateOptions options) {
        req(text);
        Objects.requireNonNull(options, "options");
        return Native.findUntranslatable(text, options.scheme(), options.lang());
    }
}
