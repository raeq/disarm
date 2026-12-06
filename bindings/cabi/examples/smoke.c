/*
 * Smoke test for the disarm C ABI: links the library, exercises a plain string
 * return, a fallible DisarmResult (success + error paths), and frees every
 * returned string. Proves the header + ABI + ownership contract end-to-end.
 *
 * Build & run (from bindings/cabi, after `cargo build --release` and header gen):
 *   cc examples/smoke.c target/release/libdisarm_ffi.a -I. -o /tmp/smoke -lSystem
 *   /tmp/smoke
 */
#include "disarm.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures = 0;

static void check(const char *label, const char *got, const char *want) {
    int ok = got && strcmp(got, want) == 0;
    printf("%-28s %-6s got=\"%s\" want=\"%s\"\n", label, ok ? "OK" : "FAIL",
           got ? got : "(null)", want);
    if (!ok) failures++;
}

static void check_int(const char *label, int64_t got, int64_t want) {
    int ok = got == want;
    printf("%-28s %-6s got=%lld want=%lld\n", label, ok ? "OK" : "FAIL", (long long)got,
           (long long)want);
    if (!ok) failures++;
}

int main(void) {
    /* transliterate is fallible: fullwidth H + accented e -> "Hello", no error. */
    DisarmResult_t ascii = disarm_transliterate("Ｈéllo");
    check("transliterate", ascii.value, "Hello");
    if (ascii.error) { printf("unexpected error: %s\n", ascii.error); failures++; }
    disarm_string_free(ascii.value);
    disarm_string_free(ascii.error);

    /* Fallible success: NFC normalization returns a value, no error. */
    DisarmResult_t nfc = disarm_normalize("é", "NFC");
    printf("%-28s %-6s\n", "normalize NFC value!=null", nfc.value ? "OK" : "FAIL");
    if (!nfc.value) failures++;
    if (nfc.error) { printf("unexpected error: %s\n", nfc.error); failures++; }
    disarm_string_free(nfc.value);
    disarm_string_free(nfc.error);

    /* Fallible error: a bogus normalization form yields error, no value. */
    DisarmResult_t bad = disarm_normalize("x", "NOPE");
    printf("%-28s %-6s (err=%s)\n", "normalize bad-form -> error",
           (bad.error && !bad.value) ? "OK" : "FAIL", bad.error ? bad.error : "(null)");
    if (!(bad.error && !bad.value)) failures++;
    disarm_string_free(bad.value);
    disarm_string_free(bad.error);

    /* Predicates return int8_t: 1 yes, 0 no, -1 if the call panicked. A bare `if` reads
       -1 as true, so each check compares with 1 or 0. */
    check_int("suspicious hostname", disarm_is_suspicious_hostname("аpple.com"), 1);
    check_int("suspicious hostname (ASCII)", disarm_is_suspicious_hostname("apple.com"), 0);
    check_int("is_case_fold_stable", disarm_is_case_fold_stable("gross.txt"), 1);
    check_int("is_case_fold_stable (sharp s)", disarm_is_case_fold_stable("gro\xc3\x9f.txt"), 0);
    check_int("is_mixed_script", disarm_is_mixed_script("hello \xd0\xbc\xd0\xb8\xd1\x80"), 1);
    check_int("is_mixed_script (Latin)", disarm_is_mixed_script("Hello"), 0);
    check_int("has_bidi_conflict", disarm_has_bidi_conflict("abc \xd7\x90\xd7\x91\xd7\x92"), 1);
    check_int("has_bidi_conflict (LTR)", disarm_has_bidi_conflict("abc"), 0);
    check_int("has_bidi_control", disarm_has_bidi_control("a\xe2\x80\xae" "b"), 1);
    check_int("has_bidi_control (none)", disarm_has_bidi_control("ab"), 0);

    /* Counts return int64_t, -1 if the call panicked. */
    check_int("grapheme_len", disarm_grapheme_len("e\xcc\x81\xf0\x9f\x87\xba\xf0\x9f\x87\xb8"), 2);
    check_int("terminal_width CJK", disarm_terminal_width("\xe6\x97\xa5\xe6\x9c\xac", false), 4);
    check_int("terminal_width ambiguous", disarm_terminal_width("\xc2\xb1", false), 1);
    check_int("terminal_width ambiguous wide", disarm_terminal_width("\xc2\xb1", true), 2);

    /* Structured report (JSON transport, #553): whole-script spoof аррӏе -> apple. */
    char *analysis = disarm_analyze_hostname("аррӏе.com");
    int json_ok = analysis
        && strstr(analysis, "\"canonical\":\"apple.com\"")
        && strstr(analysis, "\"whole_script_confusable\":true");
    printf("%-28s %-6s\n", "analyze_hostname JSON", json_ok ? "OK" : "FAIL");
    if (!json_ok) failures++;
    disarm_string_free(analysis);

    /* Anomaly report with a lexicon (#553): leet "fr33" -> "free" needs the wordlist. */
    char *anom = disarm_inspect_anomalies("get fr33", "[\"free\"]");
    int anom_ok = anom
        && strstr(anom, "\"kind\":\"leet\"")
        && strstr(anom, "\"detail\":\"free\"");
    printf("%-28s %-6s\n", "inspect_anomalies leet", anom_ok ? "OK" : "FAIL");
    if (!anom_ok) failures++;
    disarm_string_free(anom);

    /* Empty lexicon: same leet input is NOT reported (structural-only mode). */
    char *anom0 = disarm_inspect_anomalies("get fr33", "");
    int anom0_ok = anom0 && !strstr(anom0, "\"leet\"");
    printf("%-28s %-6s\n", "inspect_anomalies no-lex", anom0_ok ? "OK" : "FAIL");
    if (!anom0_ok) failures++;
    disarm_string_free(anom0);

    /* A level per kind (#946): a decoded payload is the one error. */
    DisarmResult_t sev = disarm_anomaly_severity("smuggled");
    int sev_ok = sev.value && strcmp(sev.value, "error") == 0;
    disarm_string_free(sev.value);
    disarm_string_free(sev.error);
    DisarmResult_t sev_warn = disarm_anomaly_severity("deletion");
    sev_ok = sev_ok && sev_warn.value && strcmp(sev_warn.value, "warning") == 0;
    disarm_string_free(sev_warn.value);
    disarm_string_free(sev_warn.error);
    DisarmResult_t sev_bad = disarm_anomaly_severity("nope");
    sev_ok = sev_ok && !sev_bad.value && sev_bad.error;
    disarm_string_free(sev_bad.value);
    disarm_string_free(sev_bad.error);
    printf("%-28s %-6s\n", "anomaly_severity", sev_ok ? "OK" : "FAIL");
    if (!sev_ok) failures++;

    /* Bundled data version (#560): a dotted numeric string, not the crate version. */
    char *cv = disarm_confusables_version();
    int cv_ok = cv && cv[0] >= '0' && cv[0] <= '9' && strchr(cv, '.') != NULL;
    printf("%-28s %-6s got=\"%s\"\n", "confusables_version", cv_ok ? "OK" : "FAIL",
           cv ? cv : "(null)");
    if (!cv_ok) failures++;
    disarm_string_free(cv);

    /* Coverage introspection (#563): a JSON array, and a scan that finds nothing on
       a homoglyph the table DOES fold. */
    DisarmResult_t unmapped = disarm_unmapped_confusables("latin");
    int unmapped_ok = unmapped.value && unmapped.value[0] == '[' && strlen(unmapped.value) > 100;
    printf("%-28s %-6s\n", "unmapped_confusables JSON", unmapped_ok ? "OK" : "FAIL");
    if (!unmapped_ok) failures++;
    disarm_string_free(unmapped.value);
    disarm_string_free(unmapped.error);

    /* Cyrillic а (U+0430, "\xd0\xb0") folds, so the scan reports an empty array. */
    DisarmResult_t scan = disarm_find_unmapped_confusables("p\xd0\xb0ypal", "latin");
    int scan_ok = scan.value && strcmp(scan.value, "[]") == 0;
    printf("%-28s %-6s got=\"%s\"\n", "find_unmapped covered", scan_ok ? "OK" : "FAIL",
           scan.value ? scan.value : "(null)");
    if (!scan_ok) failures++;
    disarm_string_free(scan.value);
    disarm_string_free(scan.error);

    /* #561 digit policy: Devanagari zeros stay numeric by default, collide under tr39. */
    DisarmResult_t dn = disarm_normalize_confusables_opts("g\xe0\xa5\xa6\xe0\xa5\xa6gle", "latin", "numeric");
    check("digit policy numeric", dn.value, "g00gle");
    disarm_string_free(dn.value);
    disarm_string_free(dn.error);

    DisarmResult_t dt = disarm_normalize_confusables_opts("g\xe0\xa5\xa6\xe0\xa5\xa6gle", "latin", "tr39");
    check("digit policy tr39", dt.value, "google");
    disarm_string_free(dt.value);
    disarm_string_free(dt.error);

    /* #896: digit_policy reaches the key builders through the `_opts` symbols. U+0A66
       GURMUKHI DIGIT ZERO (E0 A9 A6) standing in for "o" is a digit by default and the
       letter under tr39. */
    DisarmResult_t ck = disarm_canonicalize_opts("g\xe0\xa9\xa6ogle", "tr39");
    check("canonicalize_opts tr39", ck.value, "google");
    disarm_string_free(ck.value);
    disarm_string_free(ck.error);

    DisarmResult_t ckn = disarm_canonicalize_opts("g\xe0\xa9\xa6ogle", "numeric");
    check("canonicalize_opts numeric is the plain call", ckn.value, "g0ogle");
    disarm_string_free(ckn.value);
    disarm_string_free(ckn.error);

    /* #949: preserve keeps ARABIC-INDIC DIGIT ONE where the builder owns a fold. */
    DisarmResult_t cp = disarm_canonicalize_opts("amount-\xd9\xa1", "preserve");
    check("canonicalize_opts preserve", cp.value, "amount-\xd9\xa1");
    disarm_string_free(cp.value);
    disarm_string_free(cp.error);

    DisarmResult_t sk = disarm_search_key_opts("g\xe0\xa9\xa6ogle", NULL, "tr39");
    check("search_key_opts tr39", sk.value, "google");
    disarm_string_free(sk.value);
    disarm_string_free(sk.error);

    /* #650: the skeleton key merges the capital-I family, and the digit half on request. */
    DisarmResult_t sk1 = disarm_skeleton_key("SKU-1O0", "tr39");
    DisarmResult_t sk2 = disarm_skeleton_key("SKU-100", "tr39");
    check("skeleton_key tr39 merges SKU-1O0 and SKU-100", sk1.value, sk2.value);
    disarm_string_free(sk1.value);
    disarm_string_free(sk1.error);
    disarm_string_free(sk2.value);
    disarm_string_free(sk2.error);

    /* #894: the ASCII-substitution class, measured in characters. */
    if (disarm_edit_distance("paypa1", "paypal") != 1) {
        fprintf(stderr, "edit_distance: expected 1\n");
        return 1;
    }
    DisarmResult_t nm = disarm_nearest_match("paypa1", "[\"paypal\", \"stripe\", \"admin\"]", 1);
    check("nearest_match hit", nm.value, "{\"distance\":1,\"value\":\"paypal\"}");
    disarm_string_free(nm.value);
    disarm_string_free(nm.error);
    DisarmResult_t nn = disarm_nearest_match("something-else", "[\"paypal\"]", 1);
    check("nearest_match none is the JSON null", nn.value, "null");
    disarm_string_free(nn.value);
    disarm_string_free(nn.error);

    /* #730: the verification path. 1 canonical, 0 not, -1 unknown preset. */
    if (disarm_is_canonical("paypal", "canonicalize") != 1) {
        fprintf(stderr, "is_canonical: expected 1 for clean ASCII\n");
        return 1;
    }
    /* Split literal: a C hex escape is greedy, so "\x90a" would parse as one escape. */
    if (disarm_is_canonical("\xef\xbd\x90" "aypal", "canonicalize") != 0) {
        fprintf(stderr, "is_canonical: expected 0 for a fullwidth p\n");
        return 1;
    }
    if (disarm_is_canonical("paypal", "no_such_preset") != -1) {
        fprintf(stderr, "is_canonical: expected -1 for an unknown preset\n");
        return 1;
    }
    printf("is_canonical tri-state            OK\n");

    /* #963: the per-script confusable denominator, as JSON. Greek is the row the
       fair figure exists for: a script disarm ships no fold table for still reports
       coverage of its own prototypes rather than a number set by that absence. */
    DisarmResult_t cov = disarm_confusable_coverage("Greek");
    printf("%-28s %-6s\n", "confusable_coverage Greek",
           cov.value && strstr(cov.value, "\"sources\":159") ? "OK" : "FAIL");
    if (!cov.value || !strstr(cov.value, "\"sources\":159")) failures++;
    if (cov.error) { printf("unexpected error: %s\n", cov.error); failures++; }
    disarm_string_free(cov.value);
    disarm_string_free(cov.error);

    DisarmResult_t cov_bad = disarm_confusable_coverage("Nonexistent");
    printf("%-28s %-6s\n", "confusable_coverage unknown",
           (!cov_bad.value && cov_bad.error) ? "OK" : "FAIL");
    if (cov_bad.value || !cov_bad.error) failures++;
    disarm_string_free(cov_bad.value);
    disarm_string_free(cov_bad.error);

    /* #972: removing an emoji closes the split an attacker put inside a word, and a
       character CLDR merely annotates is not an emoji and stays. */
    char *re = disarm_replace_emoji("aa\xf0\x9f\x94\xa5" "bb", "");
    printf("%-28s %-6s\n", "replace_emoji intra-word",
           re && strcmp(re, "aabb") == 0 ? "OK" : "FAIL");
    if (!re || strcmp(re, "aabb") != 0) failures++;
    disarm_string_free(re);

    char *rk = disarm_replace_emoji("x\xc2\xa9y", "");
    printf("%-28s %-6s\n", "replace_emoji keeps (c)",
           rk && strcmp(rk, "x\xc2\xa9y") == 0 ? "OK" : "FAIL");
    if (!rk || strcmp(rk, "x\xc2\xa9y") != 0) failures++;
    disarm_string_free(rk);

    /* #586: the fold iterates to a fixed point rather than stopping after one pass.
       A fold exposes a composition: U+00A5 + U+0300 folds to Y + U+0300, which
       composes to U+1EF2. A single pass returned the decomposed "Y\u0300". */
    DisarmResult_t fp1 = disarm_normalize_confusables("\xc2\xa5\xcc\x80", "latin");
    check("fixed point: fold exposes composition", fp1.value, "\xe1\xbb\xb2");
    disarm_string_free(fp1.value);
    disarm_string_free(fp1.error);

    /* And the other direction: U+04AA + U+0327 composes to C-cedilla, itself a
       confusable, which folds to "C". A single pass returned "C\u0327", which
       disarm_is_confusable still reported as confusable. */
    DisarmResult_t fp2 = disarm_normalize_confusables("\xd2\xaa\xcc\xa7", "latin");
    check("fixed point: composition exposes fold", fp2.value, "C");
    disarm_string_free(fp2.value);
    disarm_string_free(fp2.error);

    /* ml_normalize: default folds case; fold_case=false keeps capitals, not accents. */
    DisarmResult_t mlf = disarm_ml_normalize("Jos\xc3\xa9 Mart\xc3\xadnez", NULL, "cldr", true);
    check("ml_normalize fold", mlf.value, "jose martinez");
    disarm_string_free(mlf.value);
    disarm_string_free(mlf.error);

    DisarmResult_t mlk = disarm_ml_normalize("Jos\xc3\xa9 Mart\xc3\xadnez", NULL, "cldr", false);
    check("ml_normalize keep case", mlk.value, "Jose Martinez");
    disarm_string_free(mlk.value);
    disarm_string_free(mlk.error);

    /* #620 key collisions: the set-shaped question, JSON transport.
       "gro\xc3\x9f.txt" and "gross.txt" are one name under a case fold. */
    DisarmResult_t coll = disarm_find_key_collisions(
        "[\"gro\xc3\x9f.txt\",\"gross.txt\",\"other.txt\"]", "fold_case", NULL);
    int coll_ok = coll.value && !coll.error
        && strstr(coll.value, "\"key\":\"gross.txt\"")
        && strstr(coll.value, "\"indices\":[0,1]");
    printf("%-28s %-6s\n", "key collisions JSON", coll_ok ? "OK" : "FAIL");
    if (!coll_ok) failures++;
    disarm_string_free(coll.value);
    disarm_string_free(coll.error);

    /* No default reducer: an unknown key is an error, never a silent fallback. */
    DisarmResult_t coll_bad = disarm_find_key_collisions("[\"a\"]", "lower", NULL);
    int coll_bad_ok = !coll_bad.value && coll_bad.error;
    printf("%-28s %-6s\n", "key collisions bad key", coll_bad_ok ? "OK" : "FAIL");
    if (!coll_bad_ok) failures++;
    disarm_string_free(coll_bad.value);
    disarm_string_free(coll_bad.error);

    /* Malformed input is an error, NOT an empty set — "no collisions" must never
       be what a caller reads out of a parse failure. */
    DisarmResult_t coll_junk = disarm_find_key_collisions("not json", "fold_case", NULL);
    int coll_junk_ok = !coll_junk.value && coll_junk.error;
    printf("%-28s %-6s\n", "key collisions bad json", coll_junk_ok ? "OK" : "FAIL");
    if (!coll_junk_ok) failures++;
    disarm_string_free(coll_junk.value);
    disarm_string_free(coll_junk.error);

    /* #562 contraction: off by default, recovers the digraph spoof when enabled. */
    char *c_off = disarm_analyze_hostname_opts("arnazon.com", false);
    int c_off_ok = c_off && strstr(c_off, "\"canonical\":\"arnazon.com\"") != NULL;
    printf("%-28s %-6s\n", "contraction off", c_off_ok ? "OK" : "FAIL");
    if (!c_off_ok) failures++;
    disarm_string_free(c_off);

    char *c_on = disarm_analyze_hostname_opts("arnazon.com", true);
    int c_on_ok = c_on && strstr(c_on, "\"canonical\":\"amazon.com\"") != NULL;
    printf("%-28s %-6s\n", "contraction on", c_on_ok ? "OK" : "FAIL");
    if (!c_on_ok) failures++;
    disarm_string_free(c_on);

    /* #707: sanitize_filename — the one entry point whose whole purpose is a
     * filesystem sink, and the C ABI had no way to reach it. Transliteration is
     * load-bearing (#601), so the accented source must come back romanized. */
    DisarmResult_t fname = disarm_sanitize_filename(
        "h\xc3\xa9llo/w\xc3\xb6rld.txt", "_", 255, "universal", NULL, true);
    check("sanitize_filename", fname.value, "hello_world.txt");
    if (fname.error) { printf("unexpected error: %s\n", fname.error); failures++; }
    disarm_string_free(fname.value);
    disarm_string_free(fname.error);

    /* Its error path: an unknown platform is rejected, not silently defaulted. */
    DisarmResult_t fbad = disarm_sanitize_filename("x", "_", 255, "vms", NULL, true);
    printf("%-28s %-6s\n", "sanitize bad platform",
           (fbad.error && !fbad.value) ? "OK" : "FAIL");
    if (!(fbad.error && !fbad.value)) failures++;
    disarm_string_free(fbad.value);
    disarm_string_free(fbad.error);

    /* A separator that would put a path separator back into the name is refused
     * (Lean model finding 2): "/" turned "../etc/passwd" into "/etc/passwd". */
    DisarmResult_t fsep = disarm_sanitize_filename("../etc/passwd", "/", 255, "universal", NULL, true);
    printf("%-28s %-6s\n", "sanitize bad separator",
           (fsep.error && !fsep.value) ? "OK" : "FAIL");
    if (!(fsep.error && !fsep.value)) failures++;
    disarm_string_free(fsep.value);
    disarm_string_free(fsep.error);

    /* #698: strip_format keeps the SCRIPT — the property that separates it from
     * canonicalize. Cyrillic in, Cyrillic out, with the zero-width joiner gone. */
    char *kept = disarm_strip_format("\xd0\xb0\xd1\x80\xe2\x80\x8d\xd1\x80");
    check("strip_format keeps script", kept, "\xd0\xb0\xd1\x80\xd1\x80");
    disarm_string_free(kept);

    /* The contrast, on the same input: canonicalize folds it to Latin. */
    DisarmResult_t folded = disarm_canonicalize("\xd0\xb0\xd1\x80\xe2\x80\x8d\xd1\x80");
    check("canonicalize folds script", folded.value, "app");
    disarm_string_free(folded.value);
    disarm_string_free(folded.error);

    /* canonicalize_strict: same value on clean input, and it is reachable at all. */
    DisarmResult_t strict = disarm_canonicalize_strict("Hello");
    printf("%-28s %-6s\n", "canonicalize_strict",
           (strict.value && !strict.error) ? "OK" : "FAIL");
    if (!(strict.value && !strict.error)) failures++;
    disarm_string_free(strict.value);
    disarm_string_free(strict.error);

    /* #645: the two new version channels. `unicode_version` is a dotted release;
     * `key_schema_version` is a counter, and the point of it is that two artifacts
     * reporting the same value produce the same key. */
    char *uv = disarm_unicode_version();
    int uv_ok = uv && strchr(uv, '.') != NULL;
    printf("%-28s %-6s (%s)\n", "unicode_version", uv_ok ? "OK" : "FAIL", uv ? uv : "(null)");
    if (!uv_ok) failures++;
    disarm_string_free(uv);

    uint32_t schema = disarm_key_schema_version();
    printf("%-28s %-6s (%u)\n", "key_schema_version", schema >= 1 ? "OK" : "FAIL", schema);
    if (schema < 1) failures++;

    /* Bytes that are not UTF-8 are decoded at the boundary, each malformed sequence
     * as U+FFFD, as every other binding does (#469). They used to reach the core as
     * text that was not UTF-8, which is undefined behaviour: strip_bidi crashed on
     * Latin-1 input and fold_case aborted (formal/bindings, C1). */
    char *sb = disarm_strip_bidi("caf\xE9");
    check("strip_bidi(Latin-1)", sb, "caf\xEF\xBF\xBD");
    disarm_string_free(sb);
    char *fc = disarm_fold_case("\xC0\xAF" "etc");
    check("fold_case(overlong)", fc, "\xEF\xBF\xBD\xEF\xBF\xBD" "etc");
    disarm_string_free(fc);
    DisarmResult_t tl = disarm_transliterate("caf\xE9");
    check("transliterate(Latin-1)", tl.value, "caf[?]");
    disarm_string_free(tl.value);
    disarm_string_free(tl.error);

    /* The bindings harness findings (formal/bindings/README.md). */

    /* B2: an unknown lang is an error, as disarm_search_key's always was. */
    DisarmResult_t badlang = disarm_transliterate_opts("\xd0\x9a\xd0\xb8\xd1\x97\xd0\xb2", "default", "UK");
    printf("%-28s %-6s (err=%s)\n", "transliterate_opts bad lang",
           (badlang.error && !badlang.value) ? "OK" : "FAIL",
           badlang.error ? badlang.error : "(null)");
    if (!(badlang.error && !badlang.value)) failures++;
    disarm_string_free(badlang.value);
    disarm_string_free(badlang.error);
    DisarmResult_t uk = disarm_transliterate_opts("\xd0\x9a\xd0\xb8\xd1\x97\xd0\xb2", "default", "uk");
    check("transliterate_opts lang uk", uk.value, "Kyiv");
    disarm_string_free(uk.value);
    disarm_string_free(uk.error);

    /* S1: a singleton decomposition folds alone, not only beside a mark. */
    char *gq = disarm_strip_accents("\xcd\xbe"); /* U+037E GREEK QUESTION MARK */
    check("strip_accents(U+037E)", gq, ";");
    disarm_string_free(gq);

    /* D1: an emoji CLDR cannot name is the [?] sentinel, as in Python. */
    char *ri = disarm_demojize("\xf0\x9f\x87\xa6", false); /* lone U+1F1E6 */
    check("demojize(lone RI)", ri, "[?]");
    disarm_string_free(ri);

    /* E3: -1 is "could not answer", which a resource limit on a valid preset is too. */
    {
        size_t reps = 600000; /* U+FDFA x 600,000: NFKC past the output cap (#768) */
        char *huge = (char *)malloc(reps * 3 + 1);
        if (!huge) { failures++; } else {
            for (size_t i = 0; i < reps; i++) memcpy(huge + i * 3, "\xef\xb7\xba", 3);
            huge[reps * 3] = '\0';
            int8_t r = disarm_is_canonical(huge, "canonicalize");
            printf("%-28s %-6s (%d)\n", "is_canonical resource limit", r == -1 ? "OK" : "FAIL", r);
            if (r != -1) failures++;
            free(huge);
        }
    }

    if (failures == 0) {
        printf("\nC SMOKE PASSED\n");
        return 0;
    }
    printf("\nC SMOKE FAILED: %d\n", failures);
    return 1;
}
