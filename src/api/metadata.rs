//! Layer 2 (part of [`crate::api`]) — metadata introspection over the curated
//! language/script tables (#404, phase 3).
//!
//! Read-only accessors that expose disarm's bundled per-language and per-script
//! metadata: which scripts it knows, which languages have context-aware
//! transliteration, and the descriptive details of a single language or script.

use crate::Error;

/// Metadata for one language — returned by [`lang_info`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LangMeta {
    /// Human-readable language name (e.g. `"German"`).
    pub name: &'static str,
    /// The dominant script for this language (e.g. `"Latin"`).
    pub script: &'static str,
    /// Broad geographic region (e.g. `"European"`).
    pub region: &'static str,
    /// Context-aware transliteration support: `"none"`, `"partial"`, or `"full"`.
    pub context: &'static str,
}

/// Per-script confusable coverage — returned by [`confusable_coverage`] (#963).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ConfusableCoverage {
    /// The script the figures are about, in disarm's own spelling.
    pub script: &'static str,
    /// TR39 single-code-point sources whose prototype is in this script.
    pub sources: u32,
    /// How many of those `sources` some bundled fold table reaches.
    pub folded: u32,
}

/// Metadata for one script — returned by [`script_info`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScriptMeta {
    /// Human-readable script name (e.g. `"Coptic"`).
    pub name: &'static str,
    /// The default language code for this script, if one is defined.
    pub default_lang: Option<&'static str>,
    /// A short example string in the script.
    pub example: &'static str,
    /// Whether disarm offers context-aware transliteration for this script.
    pub context_aware: bool,
}

/// The Unicode `confusables.txt` release the bundled confusable tables were folded
/// from (#560), e.g. `"17.0.0"`.
///
/// Distinct from the crate version: this is the *data* vintage, and it moves
/// independently of disarm's own semver. A confusables fold is only as current as its
/// table, so a caller comparing disarm against another tool — or auditing its own
/// exposure — needs this number rather than the release number.
///
/// The value is parsed out of the TSV header by `build.rs`, so it cannot drift from the
/// data it describes; the build fails if that header stops naming a version. Both
/// bundled tables (`latin` and `cyrillic` targets) are generated from the same upstream
/// release, so one constant covers both, and `build.rs` asserts they agree.
///
/// Note the tables also carry disarm's own cross-script additions (#336), so they are a
/// superset of the named release rather than a verbatim snapshot — see
/// `docs/provenance.md`.
///
/// ```
/// let v = disarm::api::CONFUSABLES_VERSION;
/// assert!(v.split('.').all(|part: &str| part.parse::<u32>().is_ok()));
/// ```
pub const CONFUSABLES_VERSION: &str = crate::tables::CONFUSABLES_VERSION;

/// The bundled `confusables.txt` release, as a function (#560).
///
/// Identical to [`CONFUSABLES_VERSION`]; the const is there for `const` contexts, this
/// is the op every other binding mirrors (`confusablesVersion()` in Node/Java/Kotlin,
/// `Disarm.confusables_version` in Ruby, `disarm_confusables_version()` in the C ABI),
/// so the cross-binding parity matrix has one name to match on.
#[must_use]
pub fn confusables_version() -> &'static str {
    CONFUSABLES_VERSION
}

/// The UCD release disarm's normalizer implements (#642, #645).
///
/// The question this answers is not "what Unicode does disarm target" — the bundled
/// tables track several releases and `docs/provenance.md` is the census. It is the
/// narrower and more useful one: **will my keys agree with `unicodedata`?** Every NFC and
/// NFKC step in the library, including the ones inside the presets, runs through
/// `unicode-normalization`, and that crate carries its own UCD independent of both the
/// bundled tables and disarm's semver.
///
/// It matters because the answer is usually *no*. disarm tracks a newer UCD than most
/// shipped CPythons, so `disarm.normalize` and `unicodedata.normalize` disagree on code
/// points assigned in between. A pipeline that canonicalizes with one and validates with
/// the other is where that becomes a vulnerability rather than a curiosity; see
/// `docs/security/cve-validation.md` → *Normalization cost*.
///
/// Read from the crate rather than restated, so it cannot drift from the data it names.
/// `tests/normalization_ucd_drift.rs` additionally holds the documentation to it.
///
/// ```
/// let v = disarm::api::UNICODE_VERSION;
/// assert!(v.split('.').all(|part: &str| part.parse::<u32>().is_ok()));
/// ```
pub const UNICODE_VERSION: &str = crate::normalize::UNICODE_VERSION;

/// The UCD release disarm's normalizer implements, as a function (#645).
///
/// Identical to [`UNICODE_VERSION`]; the const is there for `const` contexts, this is the
/// op every binding mirrors, so the parity matrix has one name to match on.
#[must_use]
pub fn unicode_version() -> &'static str {
    UNICODE_VERSION
}

/// Whether a key stored under an earlier release still compares equal (#644, #645).
///
/// **Not a Unicode version.** It is a monotonic counter, bumped whenever the output of a
/// key-producing function moves. Two artifacts reporting the same value produce the same
/// key for the same input; two reporting different values may not, and a consumer holding
/// stored keys should reindex across the boundary.
///
/// The value is meaningless in isolation and that is deliberate — the question a key
/// consumer has is a comparison, not a lookup. Pre-0.15 releases expose no constant at
/// all, so "unknown" and "different" are the same answer there.
///
/// It covers every function `tests/fixtures/key_stability/golden_keys.tsv.gz` tracks, not
/// only the three named "key builders": `search_key`, `catalog_key`, `sort_key`,
/// `fold_case`, `canonicalize`, `canonicalize_strict`, `strip_obfuscation` and
/// `normalize_confusables`. A stored `canonicalize` value is as much a key as a stored
/// `search_key` one, and 0.15 moved four of those eight while leaving the other four
/// byte-identical (#801).
///
/// The counter is only worth anything if something notices the output moved, which is
/// what that fixture is for (#644). The version is written into the fixture header when
/// it is regenerated, and `tests/test_key_stability.py` fails when the constant and the
/// header disagree — that catches a constant that moved without the fixture.
///
/// It does **not** catch the other direction, and this comment claimed it did until #887.
/// The generator writes the current constant into the header, so a regenerated fixture
/// agrees with whatever the constant happens to be, stale or not. #873 regenerated the
/// fixture, left the counter at 2, and stayed green. [`KEY_FIXTURE_SHA256`] below is the
/// anchor the generator does not author, and is what makes the claim true.
///
/// ```
/// assert!(disarm::api::KEY_SCHEMA_VERSION >= 1);
/// ```
/// Bumped to 2 by #788: raising `strip_zalgo`'s cap to match `is_zalgo`'s threshold
/// moved `canonicalize` and `canonicalize_strict` on 351 and 340 of the 22,878
/// key-stability rows. Nothing lost a mark — every moved row is text the old cap had
/// been truncating.
///
/// Bumped to 3 by #835: a nonspacing mark repeated on one base is now dropped, so
/// `a` + two acutes keys the same as `a` + one. That moved `sort_key` and `canonicalize`
/// on 11 of the 22,977 rows and `canonicalize_strict` on 13; `search_key`, `catalog_key`,
/// `strip_obfuscation`, `normalize_confusables` and `fold_case` are byte-identical, and
/// no row grew.
///
/// Still 3 after the correction to that change: the repeat pass runs a second time, after
/// the confusable fold, because the fold can *create* a repeat rather than merely reveal
/// one. That moved `canonicalize` on 16 (base, mark) pairs — none of them in the fixture,
/// which is why it is unchanged. No further bump: those 16 had no stable value to move
/// away from, since the whole defect was that `canonicalize` answered them differently on
/// a second call, and neither #835 nor this has shipped.
///
/// Bumped to 4 by #815: the seven single-letter Latin small capitals (`ᴀ ᴅ ᴊ ᴘ ᴛ ꜰ ꞯ`)
/// now fold as confusable *sources*, not only as targets. That moves `catalog_key`, which
/// carries a confusable step; `search_key` and `sort_key` do not, having none. The fixture
/// could not have caught it — its corpus held no small capital at all across 22,977 rows,
/// so 75 were added in the same change and the digest moves for that reason as well.
///
/// Bumped to 5 by #833: every confusable-bearing preset normalizes before it folds, so six
/// rows whose NFKC image had no row of its own were unreachable from every preset. The
/// image now carries the source's target — `\u03c2` ς to `c`/`с`, `\u0190` Ɛ to `E`,
/// `\u0237` ȷ to `j`, `\u03a3` Σ to `С`, `\u2502` │ to `ӏ`. That moves `canonicalize`,
/// `canonicalize_strict`, `strip_obfuscation` and `normalize_confusables`; the three key
/// builders do not fold confusables through this path and are byte-identical.
///
/// Bumped to 6 by #815, for the negative enclosed letters. U+1F150 and U+1F170 fold
/// on no surface while their positive counterparts fold via NFKC, so a generator offering
/// "circled" and "circled (negative)" side by side got one neutralised and one through
/// untouched. 54 rows, and `catalog_key` moves for all of them. The corpus held none of
/// these either — third time in this cycle that the fixture stayed green through a key
/// change because its corpus did not sample the class being fixed, so 58 rows were added
/// with it.
///
/// Bumped to 7 by #910: `strip_obfuscation` no longer names emoji. It wrote 1,177 of them
/// into English words, so a comparison surface was inserting attacker-chosen text into
/// the value being compared — the same defect as the `llm_guardrail` profile, which moved
/// in the same change. The emoji is left in place rather than removed: measured over 144
/// emoji, removal fuses `stop<emoji>now` into `stopnow` every time, while leaving keeps
/// the words apart every time.
///
/// This one the fixture DID catch: its corpus carries 54 emoji, unlike the three classes
/// earlier in this cycle that it could not see.
/// Bumped to 8 by #937: the deletion class is resolved rather than only reported. `BS`
/// and `DEL` now erase the preceding *cell*, before any other step runs, so every builder
/// carrying the step moves for input containing one — `search_key`, `catalog_key`,
/// `sort_key`, `skeleton_key` and `ml_normalize`, along with `canonicalize`,
/// `canonicalize_strict` and `strip_obfuscation`.
///
/// #934 recorded resolving this class as out of scope, on the grounds that it is
/// renderer-dependent and resolution could lose text a reader can see. #937 measured what
/// an erase actually removes — the cell *before* the control, which in every row of the
/// paper's released corpus is the attacker's inserted character — and the decision
/// changed. `strip_format` and the `code_context` profile deliberately keep the old
/// behaviour, and a lone `CR` stays unresolved everywhere: it is byte-identical to a
/// classic Mac OS line ending, so only an explicit `resolve_cr=True` takes it.
///
/// The fixture was green through the change, for the **fourth** time in this cycle and
/// for the same reason as the three before it: its corpus held not one `BS`, `DEL` or
/// lone `CR` across 23,135 rows. 34 were added with this, covering every shape the model
/// has a rule for — the paper's construction, overstrike bold, a format character and a
/// combining mark before the control, a rendering `Cf` that does occupy a cell, erasing
/// past the start of a line, `CRLF`, and the classic Mac row that is why `CR` is opt-in.
/// Bumped to 10 by #990: `demojize` no longer rewrites characters that are not emoji.
/// It decided "is this an emoji I have no name for" from block ranges, and `U+2600..27BF`
/// is Miscellaneous Symbols and Dingbats — so `\u{2606}` WHITE STAR, `\u{2613}` SALTIRE and
/// 775 other code points carrying no emoji property at all were dropped as unknown emoji.
/// `ml_normalize` is the one key surface that still demojizes, and it stops emptying
/// **1,312 assigned code points** (4,047 to 2,735 at UCD 15.0.0; 3,996 to 2,693 at 14.0.0,
/// the two deltas agreeing to the 15.0 additions). Every one of them now round-trips
/// instead of becoming `""`, so a stored key built from a single such character moves from
/// empty to the character itself.
///
/// The branch itself is unchanged — what reaches it narrowed. An emoji CLDR cannot name is
/// still dropped, and so is a lone Plane 14 tag, which is the only coverage of that block
/// `ml_normalize` has (#914). As first merged it also *widened* for one class: a
/// text-default symbol CLDR cannot name, followed by `U+FE0F` — `\u{00A9}\u{FE0F}` and
/// `\u{00AE}\u{FE0F}` among 2,141 — which 0.16.0 kept with the
/// selector dropped and which the branch then deleted, so `ml_normalize("Acme®\u{FE0F}")`
/// became `"acme"`. A follow-up restored 0.16.0's output before any release carried the
/// change, so version 10 does not move those keys.
///
/// The fixture was green through the change, for the **fifth** time in this cycle and for
/// the same reason as the four before it: of the moved class its corpus held exactly one
/// code point, `U+2764`, which CLDR names and which therefore never reached the branch.
/// Rows covering the class were added with this.
///
/// Also under 10, which 0.17.0 released: the deletion resolver ends a line at every break
/// the detector knows, not only `LF`. A backspace after VT, FF or NEL erased the break
/// and joined the lines, so `canonicalize("pay\u{85}\u{8}pal")` was `"paypal"` and is
/// now `"pay pal"`, as the `LF` form always was; rows for all three were added to the
/// fixture, which had none. A zero-width character at the start of a line no longer
/// takes a cell (found by the Lean model in `formal/lean/Deletions`); no key moves for
/// that, since every key builder then strips it.
///
/// And `ml_normalize`, the key surface that demojizes, moves for two emoji fixes from
/// the Lean model in `formal/lean/Emoji`: a fully qualified ZWJ sequence is named whole
/// (`❤\u{FE0F}\u{200D}🔥` is `heart on fire`, not `red heart fire`; 306 of 1,021 such
/// sequences), and an emoji dropped for want of a name no longer glues the next word to
/// the name before it (`I 😀🇦x ok` is `i grinning face x ok`, not `…facex ok`).
///
/// And `search_key` and `catalog_key` move for LINE SEPARATOR and PARAGRAPH SEPARATOR.
/// `transliterate` mapped both to nothing, so they joined the words either side:
/// `search_key("pay\u{2028}pal")` was `"paypal"` where the `LF` form gives `"pay pal"`,
/// and it is now `"pay pal"` too. `sort_key` does not move: its transliteration step
/// runs only on non-Latin text, so these characters reach its `collapse_whitespace`
/// step intact and become a space there. The fixture had no row with either; two were
/// added.
///
/// Eight more changes moved a stored output under 10 before 0.17.0 shipped it. The
/// release's *Upgrade notes* in `CHANGELOG.md` list all twelve with what each moves.
///
/// And three fixes from the Lean model of the confusable fold, `formal/lean/Confusables`.
/// `skeleton_key` moves where its key was not a fixed point. Full case folding left
/// U+0390 as `i` + U+0308 + U+0301, now U+1E2F; a fold that exposed a composition left
/// U+00A5 + U+0300 as `y` + U+0300, now U+00FD, and U+04AA + U+0327 as `c` + U+0327,
/// now `c` like U+00E7. A control or zero-width character between a base and its mark
/// was removed after the last fold, so `a` + U+0001 + U+0300 keyed as `a` + U+0300 and
/// now keys as U+00E0; and any character the strip steps remove, sitting there, kept
/// NFKC from composing the pair, so `I` + U+200B + U+0301 keyed as `l` + U+0301 and now
/// keys as U+00ED, like `I` + U+0301. The fixture does not track `skeleton_key`, so none
/// of that shows in it.
///
/// `canonicalize`, `canonicalize_strict`, `strip_obfuscation`, `normalize_confusables`
/// and `skeleton_key` also move for the Kirat Rai compositions, whose second element is
/// a starter rather than a mark: U+16D67 U+16D67 came back as it went in and is now
/// U+16D68, as its NFC always keyed (and U+16D69, U+16D6A likewise). The fixture had no
/// Kirat Rai; six rows were added, both forms of each.
///
/// And four fixes from the Lean model of the presets, `formal/lean/Presets`, each moving a
/// key only where it was not a fixed point, so no stable value moves:
///
/// * `strip_obfuscation` and `ml_normalize` end with an NFC pass. A control (both) or a
///   zero-width character (`ml_normalize`) between two characters that compose was
///   stripped after the last step that composes: conjoining jamo U+1100 + NUL + U+1161
///   keyed as the two jamo, and the key of that was U+AC00. It is U+AC00 now. The fixture
///   had no such row and was green through the change; three were added, and
///   `strip_obfuscation` is the column that moves on them.
/// * `search_key` and `sort_key` under `digit_policy="tr39"` or `"preserve"` run to a fixed
///   point: U+A760 keyed as U+A761 and is now `w`; U+01C1 (`search_key`) as `||` and is now
///   `ll`; U+0100 (`sort_key`, `tr39`) as U+0101 and is now U+00E3. The default policy does
///   not move, and the fixture, which is built under the default, cannot see it.
/// * The named profiles run to a fixed point, which moves `llm_guardrail`,
///   `ml_corpus_normalize` and `normalize_web_input` on strings such as U+00A2 + U+0338
///   (was `c` + U+0338, now `c`). Profiles are not in the fixture.
/// * The output ceiling bounds growth rather than size, after every step. No stored key
///   moves: an input over 10 MiB that no step grows is accepted where one with an
///   actionable byte was refused, and an input that `ml_normalize`'s emoji naming grows by
///   more than 10 MiB is refused where it used to return up to ten times its size.
///
/// And `canonicalize`, `canonicalize_strict` and `sort_key` move for a combining mark of
/// class 0 between the marks on one base (Z1, found by the Lean model in
/// `formal/lean/Text`). The zalgo cap and the #835 repeat-dropper both reset their count
/// at a class-0 mark, because canonical ordering treats one as a starter; so `U+034F`,
/// `U+180B` or a Thai vowel sign between two runs of acutes let a base carry any number of
/// them, and `a` + acute + `U+180B` + acute kept both acutes. Neither resets there now:
/// `canonicalize("a" + ("\u{0301}" * 3 + "\u{180B}") * 6)` keeps one acute where it kept
/// six, as `a` + eight acutes always did. The fixture moved on 6 rows for `canonicalize`
/// and `sort_key` and 1 for `canonicalize_strict`, all of them the #862 rows that put
/// `U+0489` between two copies of one mark (`a\u{308}\u{308}\u{489}\u{308}c` keys as
/// `\u{e4}\u{489}c`, not `\u{e4}\u{489}\u{308}c`); `canonicalize_strict` moves on one of
/// them only, because it strips `U+0489` from a Latin base before either count runs.
/// `search_key`, `catalog_key` and `strip_obfuscation` remove every mark and do not move.
///
/// And `search_key` and `catalog_key` end with an NFC pass, as `sort_key` and
/// `ml_normalize` already did (fuzz finding 7 of #1040). A control between two characters
/// that compose was stripped after the last step that composes, and Kirat Rai composes
/// with no mark involved and romanizes to nothing, so U+16D67 + U+0016 + U+16D67 keyed as
/// the two vowel signs and the key of that was U+16D68. It is U+16D68 now, under every
/// digit policy. A key moves only where it was not a fixed point, so no stable value
/// moves: no row of the fixture did. It had no such row; three were added, written with
/// the `\U` escape `scripts/gen_key_fixture.py` now reads, and `search_key` and
/// `catalog_key` are the columns that would have moved on them.
///
/// Bumped to 11 by #1121, for two changes 0.18.0 carries. Neither moves a key built only
/// from characters assigned before Unicode 18. Measured against 0.17.2 over every
/// scalar value (alone, after `a`, before U+0301, after `a` + U+0301) and every pair of
/// code points in `U+0900..=U+0DFF` (alone, after `ba`).
///
/// `unicode-normalization` 0.1.26 moved normalization from UCD 17.0.0 to 18.0.0, with no
/// change here: the requirement floats. 105 code points new in Unicode 18 move. The 68
/// with a compatibility decomposition move every surface that runs NFKC, so
/// `canonicalize("\u{209D}")` is `w`, where it kept the character; `normalize_confusables`
/// and `fold_case` do not move. The 37 new marks move the surfaces that remove marks, so
/// `search_key("\u{B53}")` is empty: `search_key`, `catalog_key`, `strip_obfuscation` and
/// `ml_normalize`. `Cargo.toml` now requires 0.1.26, so a consumer's lockfile cannot keep
/// the old tables under this counter.
///
/// And #1094, which merged without a bump: a Brahmic consonant slot with no inherent `a` to
/// strip no longer opens the consonant context, so a sign slot after it reaches the error mode
/// instead of being erased. `search_key("\u{9A9}\u{9C5}")` was `\u{9A9}` and is the input.
/// `search_key` and `catalog_key` move, and nothing else, on 2,380 of the 1,638,400 pairs:
/// 85 first code points, 12 of them assigned, before 28 second ones, none of them assigned.
///
/// The fixture was green through both, for the reason recorded above: its corpus held no
/// character new in Unicode 18 and no such pair. 119 rows were added.
///
/// Bumped to 12 by #1103: the 3,738 code points Unicode reserves as
/// `Default_Ignorable_Code_Point` and has not assigned go, as the assigned ones of #813 did.
/// `canonicalize("pay\u{E0080}pal")` kept the code point and is `paypal`. Measured against
/// `0.18.0` over every scalar value (alone, after `a`, before U+0301, after `a` + U+0301),
/// through the fixture's eight functions, `skeleton_key` and `ml_normalize`: only these
/// 3,738 move. A key moves only where its text holds one of them. The corpus held none, so
/// 12 rows were added.
///
/// Bumped to 13 by #1158: a keycap's selector and mark now go together, because removing the
/// selector alone left a bare enclosing mark that the detector reports, so a sanitizer's output
/// reported what its input did not. `canonicalize("1\u{FE0F}\u{20E3}")` was `1\u{20E3}` and is
/// `1`. Measured over the 12 keycap bases in 60 strings against the tree before it, through the
/// fixture's eight functions, `skeleton_key`, `ml_normalize`, `strip_format` and every profile:
/// `canonicalize`, `canonicalize_strict`, `sort_key` and `skeleton_key` move on all 60, and
/// nothing else moves. The corpus held no keycap, so 6 rows were added.
///
/// Bumped to 14 by #1236: `"`, the backtick and `|` fold in `skeleton_key` only. TR39 lists
/// them as printable ASCII sources, and the latin table applied them on every text surface,
/// so `canonicalize('{"q": "a | b"}')` was `{''q'': ''a l b''}` and is the input. Every move
/// turns a fold target into its source: `l` into `|`, `''` into `"`, `'` into the backtick.
/// Measured against the tree before it over every scalar value (alone, after `a`, before
/// U+0301, after `a` + U+0301), through the fixture's eight functions, `skeleton_key`,
/// `ml_normalize`, and `search_key` and `sort_key` under the other policies: 36 code points
/// move. `catalog_key` moves on all 36, since it transliterates `U+01C0`, the tone bars and
/// the curly quotes to the three before it folds; `canonicalize`, `canonicalize_strict` and
/// `strip_obfuscation` on 7, the three and their fullwidth and canonical forms;
/// `normalize_confusables` on 4; `search_key` under `tr39` on 26 and `sort_key` under
/// `preserve` on 11. `search_key`, `sort_key`, `fold_case`, `ml_normalize` and
/// `skeleton_key` do not move. U+1FEF, canonically the backtick, now folds to it. The corpus
/// held none of the three, so 13 rows were added, and 17 of 23,358 rows move.
///
/// Bumped to 15 by #1252: `BS` and `DEL` resolve as a terminal draws them. `DEL` changes
/// nothing, and `BS` moves the cursor back one cell and erases nothing, so only the next
/// character that takes a cell overwrites it. A character that takes no cell joins the cell
/// before the cursor, and a control no display draws joins the line's last cell, so a
/// separator never splits a word. `canonicalize("abc\u{8}")` was `ab` and is
/// `abc`, and `canonicalize("do not\u{7F}\u{7F}\u{7F} x")` was `do x` and is `do not x`.
/// `llm_guardrail` and `rag_ingest` stop resolving, so a `BS` there is removed and overwrites
/// nothing. Measured against the tree before it over every scalar value in three contexts —
/// after `x` and before a trailing `BS`, after `abc` + `BS`, and between `a` and `DEL` + `b` —
/// through the fixture's eight functions, `skeleton_key`, `ml_normalize`, `strip_format` and
/// every profile. A trailing `BS` moves 974,434 code points on `canonicalize`, 974,237 on
/// `search_key` and `catalog_key`, and 1,111,900 on `ml_normalize`; a `DEL` moves about as
/// many; after `abc` + `BS`, 6,863 move on every key surface, the characters that take no cell.
/// `llm_guardrail` and `rag_ingest` move on every scalar after a `BS`. `fold_case`,
/// `normalize_confusables`, `strip_format`, `code_context` and the other five profiles move on
/// none. The corpus held 34 rows with a `BS` or `DEL`, and 18 were added for the new cases;
/// 37 of the 23,376 rows move, on the six functions that resolve.
///
/// Bumped to 16 by #1255: the resolver counts terminal columns, with the CR rule's measure. A
/// glyph is a grapheme cluster as wide as `crate::width` measures its composed form, a `BS`
/// moves back one column, a `TAB` moves to the next stop of eight, and a glyph written into
/// part of a wide one clears all of it. `canonicalize("x\u{4E2D}\u{8}\u{8}Y")` was `Y\u{4E2D}`
/// and is `xY`, and `canonicalize("a\u{605}1\u{8}X")` was `a\u{605}X` and is `aX`: a prepended
/// number sign alone has no width, where #937 gave it a cell. Measured against the tree before
/// it over every scalar value in three contexts — `x`, the character, `BS`, `Y`; the same with
/// two `BS`; and `ab`, `BS`, the character — through the fixture's eight functions,
/// `skeleton_key`, `ml_normalize`, `strip_format` and every profile. After one `BS`, 186 code
/// points move on the six functions that resolve, `skeleton_key` and `ml_normalize`. After two,
/// 182,718 resolve differently, every wide character among them, and all of them move on
/// `canonicalize` and `skeleton_key`. After `ab` + `BS`, 665 move: the code points that start a
/// cluster and on which `occupies_cell` and `crate::width` disagreed. `normalize_confusables`,
/// `fold_case`, `strip_format` and every profile move on none. A noncharacter still takes no
/// column, and the Hangul fillers still overwrite, now as wide as a terminal draws them. None
/// of the 23,376 rows moved, so 12 rows were added, for a wide character after a `BS`, a `TAB`
/// stop and a cluster that starts after a `BS`.
///
/// Bumped to 17 by #1273: a character a preset removes no longer hides a keycap's base or mark
/// from the selector rules of `StripInvisible`. A control or zero-width character between a
/// keycap base and its `U+FE0F`, or anything the preset removes between that `U+FE0F` and its
/// `U+20E3`, left the base and a bare `U+20E3`, which reports `enclosing_mark`:
/// `canonicalize("1\u{0}\u{FE0F}\u{20E3}")` was `1\u{20E3}` and is `1`. Measured against the
/// tree before it over every scalar value in three contexts (`1`, the character, `U+FE0F`,
/// `U+20E3`; `1`, `U+FE0F`, the character, `U+20E3`; `#`, the character, `U+FE0F`) through the
/// fixture's eight functions, `skeleton_key`, `ml_normalize`, `strip_format` and every profile.
/// `canonicalize`, `sort_key` and `skeleton_key` move on 141,731 code points: 63 before the
/// selector (53 controls, 10 zero-width) and the rest after it, 137,468 of them private use.
/// `canonicalize_strict`, which strips controls and zero-width first, moves on 137,918, all after
/// the selector. `strip_format` moves on 65: a registered base keeps its selector across a
/// control or zero-width character. `search_key`, `catalog_key`, `strip_obfuscation`,
/// `normalize_confusables`, `fold_case`, `ml_normalize` and every profile move on none. None of
/// the 23,388 rows moved, so 9 were added: a control or a zero-width character before the
/// selector, and a control, a tag, a selector, a noncharacter, a private-use character or a
/// format character after it. 22 of their cells differ from the tree before.
///
/// Bumped to 18 by #1280, #1281 and #1282: the keycap rule reads the keycap the preset will
/// output, and takes either presentation selector. A later step of four presets can fold a
/// character into a keycap base (`skeleton_key`'s `Nfkc` turns `U+FF11` into `1`, and
/// `canonicalize` folds `U+01A7` to `2`), or remove one beside a keycap (`sort_key`'s
/// transliteration takes 445 code points, the Cyrillic hard sign among them). The rule ran
/// before those steps, so the selector went alone and the output kept a bare `U+20E3`:
/// `canonicalize("\u{1A7}\u{FE0F}\u{20E3}")` was `2\u{20E3}` and is `2`. The answers come
/// from `src/tables/data/keycap_later_steps.tsv`, which `scripts/gen_keycap_later_steps.py`
/// measures from the presets for each `digit_policy`; `sort_key`'s `lang` is not measured. And
/// `U+FE0E` now starts the pair as `U+FE0F` does, because the detector exempts the text-style
/// keycap too. Measured against the tree before it, under the default digit policy, over every
/// scalar value in five contexts (the character, then `U+FE0F` or `U+FE0E`, then `U+20E3`;
/// `1` before it; `1`, `U+FE0F`, the character, `U+20E3`) through the fixture's eight
/// functions, `skeleton_key`, `ml_normalize`, `strip_format` and every profile:
/// `canonicalize` and `canonicalize_strict` move on 142,050 code points, `skeleton_key` on
/// 142,054 and `sort_key` on 142,817, almost all of them a removed character before a
/// text-style selector (137,468 private use and the 4 noncharacters of planes 15 and 16). `search_key`, `catalog_key`, `strip_obfuscation`,
/// `normalize_confusables`, `fold_case`, `ml_normalize`, `strip_format` and every profile move
/// on none. 9 rows were added, for a folded base, a `sort_key` removal in either position and
/// the text-style keycap; 13 of their cells differ from the tree before.
///
/// Bumped to 19 by #1285: `sort_key` with a `lang` reads that language's answer for the
/// character beside a keycap, where the table has the default's. The table is measured with no
/// language. Under `ja`, `U+30FC` maps to nothing where the default gives `-`, so it hid the
/// base, and `sort_key("1\u{30FC}\u{FE0F}\u{20E3}", lang="ja")` was `1\u{20E3}` and is `1`.
/// Under `bg`, `ru` and `uk` a hard or soft sign the default removes is romanized, so the rule
/// paired the selector with a keycap the key did not have: `sort_key("1\u{44A}\u{FE0F}\u{20E3}",
/// lang="bg")` was `1a` and is `1a\u{20E3}`, as it is with no selector. Measured against the
/// tree before it under every language in `list_langs()`, over every scalar value whose
/// romanization the language changes, in six contexts (the character, then `U+FE0F` or
/// `U+FE0E`, then `U+20E3`; `1` before it; `1`, the selector, the character, `U+20E3`): 18 code
/// points move, in `bg` (5), `ja` (2), `ru` (8) and `uk` (3). With no `lang` nothing moves, so
/// none of the fixture's rows did and none were added: the fixture calls `sort_key` without one.
pub const KEY_SCHEMA_VERSION: u32 = 19;

/// SHA-256 of the key-stability fixture's *decompressed* bytes (#887).
///
/// [`KEY_SCHEMA_VERSION`]'s doc comment claims that regenerating the fixture without
/// bumping the constant "is a test failure rather than a silent lie". It was not.
/// `tests/test_key_stability.py` compared the fixture header against the constant, and
/// `scripts/gen_key_fixture.py` *writes the current constant into that header* — so a
/// regenerated fixture always agreed with whatever the constant happened to be, stale or
/// not. The gate was anchored to the thing that drifts.
///
/// #873 tripped it: that change moved `strip_obfuscation` on 90 rows, the fixture was
/// regenerated, `src/api/metadata.rs` was not touched, and the counter stayed at 2 with
/// every test green. Nothing shipped wrong only because #874 bumped it in the same
/// unreleased cycle.
///
/// This is the anchor the generator does not author. Regenerating the fixture changes the
/// digest and fails the gate; fixing it means editing *this file* — with the version on
/// the line above. Forgetting the bump becomes a deliberate act instead of an invisible
/// one.
///
/// Hashed over the fixture's **rows only**, decompressed, with the comment header
/// excluded.
///
/// Decompressed because the generator already writes with `mtime=0` — the timestamp is
/// not the problem — but DEFLATE output still varies across zlib builds and compression
/// levels, and a digest that moves when somebody's toolchain moves is a gate that cries
/// wolf.
///
/// Rows only because the header stamps `disarm.__version__`, so hashing the whole file
/// made the digest move on **every version bump** even when no key moved — noise in
/// exactly the signal this exists to carry. Caught preparing 0.15.0, where the sole
/// difference was `# generated against disarm 0.14.1` becoming `0.15.0`. The rows are
/// the semantic anchor: they change when, and only when, a key moved.
pub const KEY_FIXTURE_SHA256: &str =
    "3bad2ae398bab240539b48e1633d4cabf74d4b364e21bbeb4e1eb54df577eafc";

/// The key-schema counter, as a function (#645).
///
/// Identical to [`KEY_SCHEMA_VERSION`]; see that constant for what the number means and
/// what it does not.
#[must_use]
pub fn key_schema_version() -> u32 {
    KEY_SCHEMA_VERSION
}

/// Every script disarm knows, as stable UCD script identifiers, sorted by name
/// (includes `"Common"` / `"Inherited"`).
#[must_use]
pub fn list_scripts() -> Vec<&'static str> {
    crate::metadata::SCRIPTS.to_vec()
}

/// The language codes with context-aware transliteration support (`context` is
/// `"partial"` or `"full"`), sorted by code.
#[must_use]
pub fn list_context_langs() -> Vec<&'static str> {
    crate::metadata::LANGS
        .iter()
        .filter(|(_, row)| row.context != "none")
        .map(|(code, _)| *code)
        .collect()
}

/// Look up the metadata for a single language by its code.
///
/// # Errors
/// Returns an [`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument) error naming the
/// offending value if `code` is not a known language code.
pub fn lang_info(code: &str) -> Result<LangMeta, Error> {
    match crate::metadata::lang(code) {
        Some(row) => Ok(LangMeta {
            name: row.name,
            script: row.script,
            region: row.region,
            context: row.context,
        }),
        None => Err(Error::from(crate::ErrorRepr::UnknownLangInfo {
            got: code.to_owned(),
        })),
    }
}

/// Look up the metadata for a single script by its name.
///
/// # Errors
/// Returns an [`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument) error naming the
/// offending value if `name` is not a known script.
pub fn script_info(name: &str) -> Result<ScriptMeta, Error> {
    match crate::metadata::script(name) {
        Some(row) => Ok(ScriptMeta {
            name: row.name,
            default_lang: row.default_lang,
            example: row.example,
            context_aware: row.context_aware,
        }),
        None => Err(Error::from(crate::ErrorRepr::UnknownScript {
            got: name.to_owned(),
        })),
    }
}

/// TR39 confusable sources whose prototype is in `script`, and how many of those the
/// bundled tables fold (#963, #884).
///
/// The denominator [`unmapped_confusables`](crate::api::unmapped_confusables) does not
/// have. That function measures one bundled table against the whole 6,565-source
/// population, which is the right question for a target disarm ships and a misleading
/// one for a script it does not: Greek would report almost the entire population
/// unmapped, and the number would mean only "there is no Greek table". A count
/// determined by a table's absence is a blind spot with a number in front of it.
///
/// This reports the fair figure instead — of the sources whose prototype is in this
/// script, how many does disarm reach:
///
/// ```
/// use disarm::api::confusable_coverage;
///
/// let greek = confusable_coverage("Greek").unwrap();
/// assert_eq!(greek.sources, 159);
/// assert!(greek.folded > 0 && greek.folded < greek.sources);
/// ```
///
/// `folded` counts sources any bundled table reaches, not sources folded *toward* this
/// script. Greek is not zero because 71 of its 159 sources are Greek letters that the
/// Latin table folds — the question a caller has is whether disarm neutralizes the
/// source at all, not which prototype TR39 picked for it.
///
/// The script property behind the grouping is the UCD's, from `Scripts.txt`, but the
/// census is keyed in disarm's namespace: the UCD's name with underscores removed, which
/// is the spelling [`list_scripts`] returns for every script the two tables share. So 18
/// scripts appear here that disarm's own enum does not name — `Yi`, `Siddham`,
/// `PauCinHau` and 15 others, 69 sources between them — spelled the same way as the rest.
/// A script disarm knows but TR39 never uses as a prototype returns `0` of `0`, which is
/// the truth about it.
///
/// # Errors
/// Returns an [`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument) error
/// naming the offending value if `script` is neither a script disarm knows nor one the
/// census has a row for.
pub fn confusable_coverage(script: &str) -> Result<ConfusableCoverage, Error> {
    if let Some((name, sources, folded)) = crate::tables::prototype_census(script) {
        return Ok(ConfusableCoverage {
            script: name,
            sources,
            folded,
        });
    }
    // A script disarm knows that TR39 never uses as a prototype: `0 of 0` is the
    // answer, and it is a different statement from "no such script".
    //
    // The name echoed back is the identifier, not `ScriptRow::name`, which is a display
    // string — `CanadianAboriginal` has the display name "Canadian Aboriginal
    // Syllabics", and returning that would hand the caller a value no surface accepts.
    // `SCRIPTS` is strictly sorted (asserted in `metadata::tests`), so this is a
    // binary search rather than a scan of all 61.
    match crate::metadata::SCRIPTS
        .binary_search(&script)
        .ok()
        .map(|idx| crate::metadata::SCRIPTS[idx])
    {
        Some(name) => Ok(ConfusableCoverage {
            script: name,
            sources: 0,
            folded: 0,
        }),
        None => Err(Error::from(crate::ErrorRepr::UnknownScript {
            got: script.to_owned(),
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The const is only useful if it is a real dotted version, not an empty string
    /// left behind by a generator change. build.rs enforces the shape; this pins the
    /// same contract from the consumer side so a regression shows up in `cargo test`
    /// and not only in a build log.
    #[test]
    fn confusables_version_is_a_dotted_numeric_version() {
        let parts: Vec<&str> = CONFUSABLES_VERSION.split('.').collect();
        assert!(
            parts.len() >= 2,
            "expected at least major.minor, got {CONFUSABLES_VERSION:?}"
        );
        for part in parts {
            assert!(
                !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()),
                "non-numeric component {part:?} in {CONFUSABLES_VERSION:?}"
            );
        }
    }

    /// Guards the "derived, not typed twice" acceptance criterion: the const must equal
    /// the version written in the TSV header that build.rs read it from. If someone
    /// hand-edits either side, this fails.
    #[test]
    fn confusables_version_matches_the_table_header() {
        let header = include_str!("../tables/data/confusables_to_latin.tsv")
            .lines()
            .next()
            .expect("table has a header line");
        assert!(
            header.contains(&format!("confusables.txt {CONFUSABLES_VERSION}")),
            "header {header:?} does not name version {CONFUSABLES_VERSION:?}"
        );
    }

    /// All four bundled tables are folded from one upstream release, which is what lets a
    /// single const cover them. build.rs asserts it at build time; assert it here too so
    /// the reason for the single const is visible in the test suite.
    #[test]
    fn both_confusable_tables_name_the_same_version() {
        let cyrillic = include_str!("../tables/data/confusables_to_cyrillic.tsv")
            .lines()
            .next()
            .expect("table has a header line");
        assert!(
            cyrillic.contains(&format!("confusables.txt {CONFUSABLES_VERSION}")),
            "cyrillic header {cyrillic:?} does not name version {CONFUSABLES_VERSION:?}"
        );
    }

    #[test]
    fn lang_info_returns_curated_row() {
        let de = lang_info("de").unwrap();
        assert_eq!(de.name, "German");
        assert_eq!(de.script, "Latin");
    }

    /// Greek is the row the fair denominator exists for: no to-Greek table ships, so
    /// `unmapped_confusables` reports almost the whole 6,565-source population for it.
    #[test]
    fn confusable_coverage_reports_the_script_denominator() {
        let greek = confusable_coverage("Greek").unwrap();
        assert_eq!(greek.script, "Greek");
        assert_eq!(greek.sources, 159);
        // Not zero: 71 of the 159 are Greek letters the Latin table folds. A test that
        // only asserted `> 0` would pass on a census that had lost the grouping.
        assert_eq!(greek.folded, 71);
    }

    /// `0 of 0` and "no such script" are different answers, and both are answers.
    #[test]
    fn confusable_coverage_separates_zero_from_unknown() {
        let thaana = confusable_coverage("Thaana").unwrap();
        assert_eq!((thaana.sources, thaana.folded), (0, 0));
        let err = confusable_coverage("Nonexistent").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::InvalidArgument);
    }

    /// The census groups by the UCD's script property, which names scripts disarm's own
    /// enum does not. Dropping them would lose 69 sources without any total moving.
    #[test]
    fn confusable_coverage_reaches_scripts_the_metadata_table_lacks() {
        assert_eq!(confusable_coverage("Yi").unwrap().sources, 12);
        assert!(script_info("Yi").is_err());
        // And the two buckets `script_info` refuses outright, 1,036 sources between them.
        assert_eq!(confusable_coverage("Common").unwrap().sources, 893);
        assert_eq!(confusable_coverage("Inherited").unwrap().sources, 143);
    }

    /// Every row is internally consistent, over the whole shipped table rather than the
    /// three rows the tests above name.
    #[test]
    fn confusable_coverage_folds_no_more_than_it_counts() {
        for name in list_scripts() {
            let row = confusable_coverage(name).unwrap();
            assert!(
                row.folded <= row.sources,
                "{name}: folded {} of {}",
                row.folded,
                row.sources
            );
        }
    }

    /// Every name the library hands out reaches its own row, and comes back unchanged.
    ///
    /// The UCD spells a multi-word script `Canadian_Aboriginal` and disarm spells it
    /// `CanadianAboriginal`. With the census keyed the UCD's way, the name `list_scripts`
    /// returns missed it and fell through to the `0 of 0` branch — 143 sources reported
    /// as none, which is the failure this function exists to remove.
    #[test]
    fn confusable_coverage_accepts_every_name_the_library_hands_out() {
        for name in list_scripts() {
            let row = confusable_coverage(name).unwrap();
            assert_eq!(row.script, name, "{name} echoed back as {}", row.script);
        }
        assert_eq!(
            confusable_coverage("CanadianAboriginal").unwrap().sources,
            143
        );
        // One spelling per script: the UCD's form is not a second way in.
        assert!(confusable_coverage("Canadian_Aboriginal").is_err());
    }

    #[test]
    fn script_info_returns_curated_row() {
        let coptic = script_info("Coptic").unwrap();
        assert_eq!(coptic.default_lang, Some("cop"));
    }

    #[test]
    fn list_scripts_contains_known_scripts() {
        let scripts = list_scripts();
        assert!(scripts.contains(&"Latin"));
        assert!(scripts.contains(&"Common"));
    }

    #[test]
    fn list_context_langs_filters_on_context() {
        let langs = list_context_langs();
        assert!(langs.contains(&"ar"));
        assert!(!langs.contains(&"de"));
        // LANGS is sorted by code, so the filtered result is sorted too.
        let mut sorted = langs.clone();
        sorted.sort_unstable();
        assert_eq!(langs, sorted);
    }

    #[test]
    fn unknown_lang_and_script_are_invalid_argument() {
        let lang_err = lang_info("zzz").unwrap_err();
        assert_eq!(lang_err.kind(), crate::ErrorKind::InvalidArgument);
        assert!(lang_err.to_string().contains("zzz"));
        assert!(std::error::Error::source(&lang_err).is_none());

        let script_err = script_info("Nonexistent").unwrap_err();
        assert_eq!(script_err.kind(), crate::ErrorKind::InvalidArgument);
        assert!(script_err.to_string().contains("Nonexistent"));
    }
}
