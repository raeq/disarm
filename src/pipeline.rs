//! Layer 1: the pure, pyo3-free text-cleaning pipeline engine (#38).
//!
//! Holds the step bitflags, the single [`STEP_ORDER`] source of truth, the
//! [`Pipeline`] config + executor, and the named [`ProfileSpec`] registry. No
//! `pyo3` here: the `#[pyclass] _TextPipeline` and the `#[pyfunction]`
//! `_get_pipeline` / `_list_profiles` shims live in `src/py/pipeline.rs` and wrap
//! these pure cores.

use std::borrow::Cow;

use bitflags::bitflags;

use crate::{case_fold, confusables, emoji, normalize, transliterate, whitespace, zalgo};
use crate::{ErrorMode, ErrorRepr};

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) struct PipelineSteps: u32 {
        const NORMALIZE        = 0b0000_0001;
        const TRANSLITERATE    = 0b0000_0010;
        const CONFUSABLES      = 0b0000_0100;
        const STRIP_ACCENTS    = 0b0000_1000;
        const FOLD_CASE        = 0b0001_0000;
        const COLLAPSE_WS      = 0b0010_0000;
        const DEMOJIZE         = 0b0100_0000;
        const STRIP_CONTROL    = 0b1000_0000;
        const STRIP_ZERO_WIDTH = 0b1_0000_0000;
        const STRIP_BIDI       = 0b10_0000_0000;
        const STRIP_ZALGO      = 0b100_0000_0000;
        /// The confusable fold that runs AFTER the case fold (#852).
        ///
        /// A cased letter whose *folded* form is in the confusable table and whose
        /// original is not folds only on a second call: `\u{00DE}` has no entry, case
        /// folds to `\u{00FE}`, and only then folds to `p`. Measured over the BMP, 126
        /// code points behaved that way in `llm_guardrail`.
        ///
        /// Running the fold again *after* the case fold closes it. Folding case *first*
        /// would also close it and is the wrong trade: 73 cased code points fold to a
        /// different target than their case pair — `\u{00D0}` is `D` and `\u{00F0}` is
        /// unmapped, `\u{0397}` is `H` and `\u{03B7}` is `n` — so pre-folding would lose
        /// the uppercase mapping outright rather than reaching it one pass later.
        ///
        /// Its own flag rather than a second `CONFUSABLES` entry, so every flag still
        /// appears in `STEP_ORDER` exactly once and the pass exists only where a case
        /// fold precedes it. Set by `Pipeline::new`, never by a caller, and displayed as
        /// `confusables` because that is what it does.
        const CONFUSABLES_POST = 0b1000_0000_0000;
        /// Strip the Private Use Area (#814).
        ///
        /// The presets have carried this split since #413: the comparison/storage
        /// presets strip the PUA, `strip_format` keeps it because icon fonts live there.
        /// `ProfileSpec` had no field for it at all, so `llm_guardrail` — the profile the
        /// LLM-pipeline docs send a guardrail author to — could not strip PUA even in
        /// principle, and passed through exactly what `canonicalize` removes.
        ///
        /// Set from the `strip_pua` parameter of `Pipeline::new`, which a profile and a
        /// hand-built `TextPipeline` both pass.
        const STRIP_PUA = 0b1_0000_0000_0000;
        /// The case fold that runs AFTER the second confusable pass (#751).
        ///
        /// `CONFUSABLES_POST` exists because a cased letter can reach the table only via
        /// its folded form. It closes that, and opens the mirror: the fold's *target* can
        /// be uppercase, and nothing case-folded after it. Ten Cherokee small letters do
        /// exactly that — `U+13F8` folds to `B`, so `llm_guardrail` returned `B` on the
        /// first pass and `b` on the second, and the profile was not a fixed point.
        ///
        /// Its own flag rather than a second `FOLD_CASE` entry, for the reason #852 gave:
        /// every flag appears in `STEP_ORDER` exactly once, and this pass exists only
        /// where a post-fold precedes it. Displayed as `fold_case`, because that is what
        /// it does.
        const FOLD_CASE_POST = 0b10_0000_0000_0000;

        /// Strip the Plane 14 TAG block, U+E0000–U+E007F (#914).
        ///
        /// Removing it was reachable only by enabling `demojize` or `transliterate`, and
        /// neither belongs in a screening pipeline — so a composed `TextPipeline` could
        /// not remove the concealment carrier behind #700, #701, #812 and #748 without
        /// also glossing emoji into words or romanizing the text.
        ///
        /// A valid emoji subdivision flag (a flag base, tag letters, CANCEL TAG) is kept:
        /// `invisibles::strip_tags` already draws that line for `canonicalize` (#413) and
        /// this reuses it rather than inventing a second rule that could disagree.
        const STRIP_PLANE14 = 0b100_0000_0000_0000;

        /// Resolve `BS`/`DEL` — the deletion class, applied rather than only reported
        /// (#937), as a terminal draws it (#1252).
        ///
        /// #934 taught the detector to see this class and recorded resolving it as out of
        /// scope, on the grounds that the class is renderer-dependent. A terminal moves the
        /// cursor on `BS` and ignores `DEL`, and the next character overwrites the cell under
        /// the cursor, which in the paper's released corpus is the attacker's inserted
        /// character; the detector is untouched, so a reader who saw a control picture is
        /// still told. Only the profiles that assume a terminal reader run it.
        ///
        /// Runs FIRST in [`STEP_ORDER`], before `normalize`, not merely before
        /// `strip_control`. The renderer saw the code points as written, and every earlier
        /// step changes what "the preceding cell" is: `ﬁ` + `BS` erases to nothing, but
        /// after NFKC it is `f` + `i` + `BS` and erases to `f`; `щ` + `BS` erases to
        /// nothing, but after transliteration it is `shc` + `BS` and erases to `sh`.
        const RESOLVE_DELETIONS = 0b1000_0000_0000_0000;

        /// Remove variation selectors and `U+034F`, and leave every other mark (#1137).
        ///
        /// `STRIP_ZALGO` at zero and `STRIP_ACCENTS` both do this and both take every diacritic,
        /// so a pipeline that must keep accents had no step for it. See
        /// [`crate::invisibles::strip_invisible_marks_into`] for what stays.
        const STRIP_INVISIBLE_MARKS = 0b1_0000_0000_0000_0000;

        /// The normalization that runs AFTER [`Self::STRIP_INVISIBLE_MARKS`] (#1137).
        ///
        /// `a` `U+034F` `U+0301` is in normal form because the joiner holds the mark away from
        /// its base, and removing the joiner leaves `a` `U+0301`, which is not. Set by
        /// `Pipeline::new` only where both steps run, and displayed as `normalize`.
        const NORMALIZE_POST = 0b10_0000_0000_0000_0000;
    }
}

/// One pipeline step: what [`STEP_ORDER`] lists, and what `apply_step_into` and
/// `step_param` match on.
///
/// Matched exhaustively, so a step added here without an arm in either does not compile.
/// [`PipelineSteps`] stays the set type: which steps a pipeline runs, and the subsets
/// [`LATER_STRIPS`] and [`STRIPS_AFTER_DEMOJIZE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    ResolveDeletions,
    Normalize,
    StripInvisibleMarks,
    NormalizePost,
    StripZalgo,
    StripBidi,
    StripPlane14,
    Demojize,
    StripAccents,
    Transliterate,
    Confusables,
    FoldCase,
    ConfusablesPost,
    FoldCasePost,
    StripControl,
    StripZeroWidth,
    StripPua,
    CollapseWs,
}

impl Step {
    /// The flag that turns this step on.
    const fn flag(self) -> PipelineSteps {
        match self {
            Step::ResolveDeletions => PipelineSteps::RESOLVE_DELETIONS,
            Step::Normalize => PipelineSteps::NORMALIZE,
            Step::StripInvisibleMarks => PipelineSteps::STRIP_INVISIBLE_MARKS,
            Step::NormalizePost => PipelineSteps::NORMALIZE_POST,
            Step::StripZalgo => PipelineSteps::STRIP_ZALGO,
            Step::StripBidi => PipelineSteps::STRIP_BIDI,
            Step::StripPlane14 => PipelineSteps::STRIP_PLANE14,
            Step::Demojize => PipelineSteps::DEMOJIZE,
            Step::StripAccents => PipelineSteps::STRIP_ACCENTS,
            Step::Transliterate => PipelineSteps::TRANSLITERATE,
            Step::Confusables => PipelineSteps::CONFUSABLES,
            Step::FoldCase => PipelineSteps::FOLD_CASE,
            Step::ConfusablesPost => PipelineSteps::CONFUSABLES_POST,
            Step::FoldCasePost => PipelineSteps::FOLD_CASE_POST,
            Step::StripControl => PipelineSteps::STRIP_CONTROL,
            Step::StripZeroWidth => PipelineSteps::STRIP_ZERO_WIDTH,
            Step::StripPua => PipelineSteps::STRIP_PUA,
            Step::CollapseWs => PipelineSteps::COLLAPSE_WS,
        }
    }

    /// The name `steps()` reports. A second pass reports the name of the step it repeats.
    const fn name(self) -> &'static str {
        match self {
            Step::ResolveDeletions => "resolve_deletions",
            Step::Normalize | Step::NormalizePost => "normalize",
            Step::StripInvisibleMarks => "strip_invisible_marks",
            Step::StripZalgo => "strip_zalgo",
            Step::StripBidi => "strip_bidi",
            Step::StripPlane14 => "strip_plane14",
            Step::Demojize => "demojize",
            Step::StripAccents => "strip_accents",
            Step::Transliterate => "transliterate",
            Step::Confusables | Step::ConfusablesPost => "confusables",
            Step::FoldCase | Step::FoldCasePost => "fold_case",
            Step::StripControl => "strip_control",
            Step::StripZeroWidth => "strip_zero_width",
            Step::StripPua => "strip_pua",
            Step::CollapseWs => "collapse_whitespace",
        }
    }
}

/// The single source of truth for pipeline step ordering (#174).
///
/// BOTH `process()` (execution) and `steps()` (introspection/`__repr__`) iterate
/// this one list, so the order a pipeline *reports* can never diverge from the
/// order it *runs* — structurally preventing the #141-class bug where reported
/// and executed positions drifted apart. To add a step: add its flag here in the
/// correct position and add a [`Step`] for it; the compiler then asks for its arms. Do not
/// encode order anywhere else.
///
/// Transliterate runs BEFORE confusables so non-Latin scripts are fully
/// romanized before confusable normalization; running confusables first on
/// Cyrillic/Greek text creates mixed-script gibberish because only some
/// characters have Latin confusables.
const STEP_ORDER: &[Step] = &[
    // FIRST, and before `normalize` rather than merely before `strip_control` (#937).
    // The renderer saw the code points as written, so every earlier step changes what the
    // preceding cell is: `ﬁ` + BS erases to nothing, and to `f` once NFKC has split it.
    // It must also precede `strip_control`, which deletes BS and DEL outright, and
    // `collapse_whitespace`, which folds the CR this step may need to read.
    Step::ResolveDeletions,
    Step::Normalize,
    // After `normalize`, because NFKC can replace a registered base and leave its selector
    // after a letter (`U+2122` becomes `TM`). Before `strip_zalgo`, so that a mark count does
    // not include what this removes.
    Step::StripInvisibleMarks,
    Step::NormalizePost,
    Step::StripZalgo,
    Step::StripBidi,
    // Before `demojize`, deliberately: the TAG block is a concealment carrier, and a
    // carrier should be removed before any step is given the chance to gloss it into
    // words. It is also the order that keeps the six profiles which strip it today via
    // `demojize`/`transliterate` byte-identical (#914).
    Step::StripPlane14,
    Step::Demojize,
    Step::StripAccents,
    Step::Transliterate,
    // #834: `NORMALIZE` runs first, so the fold here sees an NFKC image rather than the
    // input as written, and 67 code points get a different answer than
    // `normalize_confusables` gives standalone (5 for the Cyrillic target). That is the
    // order this pipeline wants — 43 of the 67 are number forms and mathematical
    // alphanumerics, where `\u{2474}` -> `(1)` beats `(l)` and a mathematical `m` -> `m`
    // beats `rn`, and 2 are fullwidth forms of `"` and the backtick that #1236 keeps as
    // ASCII — but
    // it is a choice, not a consequence, and it was undocumented while
    // both orders shipped as public API. `docs/limitations.md` lists the shadowed rows
    // rather than subtracting them, for the same reason it refuses to filter the coverage
    // report.
    Step::Confusables,
    Step::FoldCase,
    // The fold again, after the case fold: see the `CONFUSABLES_POST` flag for why.
    Step::ConfusablesPost,
    // #751: the pass above can EMIT an uppercase letter — ten Cherokee small letters fold
    // to one — and there was no case fold after it, so the profile returned `B` on the
    // first pass and `b` on the second. This is the closing half of #852's opening one.
    Step::FoldCasePost,
    Step::StripControl,
    Step::StripZeroWidth,
    // Beside the zero-width strip and after it: both remove what is not text, and the
    // PUA strip must not run before the confusable fold, which has PUA source rows.
    Step::StripPua,
    Step::CollapseWs,
];

// `STEP_ORDER` lists every flag exactly once, checked when the crate compiles. A flag it
// left out would be neither run nor reported, and one it listed twice would run twice.
const _: () = {
    let mut seen = 0;
    let mut rest = STEP_ORDER;
    while let [step, tail @ ..] = rest {
        let bit = step.flag().bits();
        assert!(seen & bit == 0, "STEP_ORDER lists a step twice");
        seen |= bit;
        rest = tail;
    }
    assert!(
        seen == PipelineSteps::all().bits(),
        "STEP_ORDER leaves out a step"
    );
};

/// The strips that run after [`PipelineSteps::STRIP_INVISIBLE_MARKS`] and remove a character
/// wherever it stands (#1279).
///
/// That step keeps a selector only after a base, and reads the base past what these remove: a
/// NUL between `#` and `U+FE0F` is gone by the end of a pipeline with `strip_control`, so the
/// selector follows `#` in the output and stays. Read as the raw last character, the NUL hid
/// the base, the selector went, and a keycap left bare reported `enclosing_mark`. The step stays
/// where #1137 put it in [`STEP_ORDER`], and `later_strips_run_after_the_marks_step` holds the
/// order this set depends on.
const LATER_STRIPS: PipelineSteps = PipelineSteps::STRIP_BIDI
    .union(PipelineSteps::STRIP_PLANE14)
    .union(PipelineSteps::STRIP_CONTROL)
    .union(PipelineSteps::STRIP_ZERO_WIDTH)
    .union(PipelineSteps::STRIP_PUA);

/// The strips of [`LATER_STRIPS`] that run after [`PipelineSteps::DEMOJIZE`] (#1286).
///
/// `demojize` names a keycap from its base, selector and `U+20E3`, and reads them past what
/// these remove: a NUL between `1` and `U+FE0F` is gone by the end of a pipeline with
/// `strip_control`, so the keycap is in the output and the step names it. Read as written, the
/// NUL hid the keycap and left `1` and a bare `U+20E3`. `strip_bidi` and `strip_plane14` run
/// before the step and have already removed theirs. `strips_after_demojize_run_after_it` derives
/// this set from [`STEP_ORDER`] and checks it is this one.
const STRIPS_AFTER_DEMOJIZE: PipelineSteps = PipelineSteps::STRIP_CONTROL
    .union(PipelineSteps::STRIP_ZERO_WIDTH)
    .union(PipelineSteps::STRIP_PUA);

/// Whether a step in `later`, a subset of [`LATER_STRIPS`], removes `ch`. Four of the five are
/// the per-character predicate that step filters with in `apply_step_into`, never a restatement
/// of it.
///
/// `strip_plane14` is the exception, and this is a superset of it: the step runs `strip_tags`,
/// which keeps the tags of a valid subdivision flag by context, while this counts every tag as
/// removed. Reading past a flag's tags finds the flag base `U+1F3F4` where the output ends in
/// `U+E007F`; neither has a registered selector and neither is a Mongolian letter, so the step
/// decides the same, which `later_strips_run_after_the_marks_step` checks.
#[inline]
fn removed_later(later: PipelineSteps, ch: char) -> bool {
    (later.contains(PipelineSteps::STRIP_BIDI) && crate::presets::is_bidi_or_format(ch))
        || (later.contains(PipelineSteps::STRIP_PLANE14) && crate::invisibles::is_tag(ch))
        || (later.contains(PipelineSteps::STRIP_CONTROL) && whitespace::is_stripped_control(ch))
        || (later.contains(PipelineSteps::STRIP_ZERO_WIDTH) && whitespace::is_zero_width(ch))
        || (later.contains(PipelineSteps::STRIP_PUA) && crate::invisibles::is_pua(ch))
}

/// The script both confusable passes fold toward. No constructor takes a target: every
/// profile and every `TextPipeline` folds toward Latin.
const TARGET: confusables::Target = confusables::Target::Latin;

/// The form a caller's `normalize` token names, or
/// [`ErrorRepr::InvalidPipelineNormForm`]: the error that names the pipeline's parameter
/// rather than `normalize()`'s. Only the Python constructor takes a form as a token.
#[cfg(any(feature = "extension-module", test))]
pub(crate) fn parse_normalize_form(token: &str) -> Result<normalize::Form, ErrorRepr> {
    normalize::Form::from_token(token).ok_or_else(|| ErrorRepr::InvalidPipelineNormForm {
        got: token.to_owned(),
    })
}

/// What [`Pipeline::new`] builds from: which steps run, and their parameters.
///
/// No `Default`, so every construction site writes the whole struct and a field it leaves
/// out does not compile. Adding a step therefore makes every site decide whether it runs,
/// which is why `strip_pua` became a parameter rather than a post-hoc flag (#911).
#[allow(
    clippy::struct_excessive_bools,
    reason = "one switch per optional step, and each is independent of the others"
)]
#[derive(Clone, Copy)]
pub(crate) struct PipelineConfig<'a> {
    /// The form for the `normalize` step, or `None` to skip it.
    pub(crate) normalize: Option<normalize::Form>,
    pub(crate) transliterate: bool,
    pub(crate) lang: Option<&'a str>,
    pub(crate) strict_iso9: bool,
    pub(crate) gost7034: bool,
    pub(crate) confusables: bool,
    pub(crate) strip_accents: bool,
    pub(crate) fold_case: bool,
    pub(crate) collapse_whitespace: bool,
    /// `None` follows `collapse_whitespace`; `Some` sets the step on its own.
    pub(crate) strip_control: Option<bool>,
    /// `None` follows `collapse_whitespace`; `Some` sets the step on its own.
    pub(crate) strip_zero_width: Option<bool>,
    pub(crate) demojize: bool,
    /// What the `demojize` step writes in place of each emoji, or `None` to name it (#972).
    ///
    /// Separate from the `demojize` flag rather than folded into an enum: the two answer
    /// different questions, whether the step runs and what it does when it does. A
    /// replacement turns the step on by itself.
    pub(crate) demojize_replacement: Option<&'a str>,
    pub(crate) strip_bidi: bool,
    /// `Some(n)` strips zalgo with cap `n`, `None` skips the step. The binding layer
    /// rejects a negative signed value before it gets here.
    pub(crate) strip_zalgo: Option<usize>,
    /// Strip the Private Use Area (#814). A parameter rather than a flag set on the built
    /// pipeline (#911), so every construction site decides.
    pub(crate) strip_pua: bool,
    /// Strip the Plane 14 TAG block (#914). Before that, reachable only as a side effect of
    /// `demojize` or `transliterate`.
    pub(crate) strip_plane14: bool,
    /// Remove variation selectors and `U+034F` (#1137). No profile sets it: those that want
    /// these marks gone take them with `strip_zalgo(0)` or `strip_accents`.
    pub(crate) strip_invisible_marks: bool,
    /// Resolve the deletion class rather than only report it (#937).
    pub(crate) resolve_deletions: bool,
    /// Widen `resolve_deletions` to a lone overwriting `CR`. Does nothing on its own.
    pub(crate) resolve_cr: bool,
}

/// Composable, pre-compiled text cleaning pipeline (pure core).
///
/// Built via [`Pipeline::new`]; the PyO3 `_TextPipeline` shim (`src/py/pipeline.rs`)
/// owns one of these and forwards `process` / `steps` / `__repr__`. The Layer-2
/// `api::Pipeline` handle (#404) wraps one and forwards `process`.
#[allow(
    clippy::struct_excessive_bools,
    reason = "step parameters (`resolve_cr`, the two Cyrillic schemes) and the profile \
              switch, not a state machine"
)]
#[derive(Debug, Clone)]
pub(crate) struct Pipeline {
    steps: PipelineSteps,
    normalize_form: Option<normalize::Form>,
    zalgo_max_marks: Option<usize>,
    /// Whether `RESOLVE_DELETIONS` also resolves a lone overwriting `CR` (#937).
    ///
    /// A parameter of that step rather than a step of its own, the way `zalgo_max_marks`
    /// parameterises `STRIP_ZALGO` — `STEP_ORDER` holds steps, and this is not one. It is
    /// reported through `steps()` as the step's parameter, so it stays visible.
    resolve_cr: bool,
    /// The digit policy the two confusable passes fold under (#646).
    ///
    /// A parameter of `CONFUSABLES` / `CONFUSABLES_POST` rather than a step, the way
    /// `resolve_cr` parameterises `RESOLVE_DELETIONS`. Fixed at construction, because a
    /// profile is a resolved pipeline and `process` takes text and nothing else: the
    /// policy is chosen before any text arrives, on the call that resolves the steps —
    /// the position `digit_policy` holds on the key builders. Reported through `steps()`
    /// only when it is not the default, so every profile's default reads unchanged.
    digit_policy: confusables::DigitPolicy,
    /// What the named profile this was built from is for, or empty for a hand-built
    /// pipeline (#860). A `TextPipeline` assembled from flags has no purpose to state:
    /// the caller composed it and knows why.
    purpose: &'static str,
    lang: Option<String>,
    strict_iso9: bool,
    gost7034: bool,
    /// Which CLDR name rows the `demojize` step is allowed to name (#853).
    ///
    /// One policy for every `Pipeline`: skip the non-emoji CLDR rows and leave them for
    /// the confusable fold. Named profiles and hand-built `TextPipeline`s both take it.
    ///
    /// The presets are a separate code path — each carries its own policy on its own
    /// `Step::Demojize` and never reads this field — so what they share with a pipeline
    /// since #918 is the intent, not the mechanism.
    ///
    /// It used to be `NAME_EVERYTHING` for a hand-built pipeline, on the reasoning that
    /// the caller asked for the step by name and should get exactly what it says. That
    /// reading lost the same boundary three times: #614 for `strip_obfuscation`, #757 and
    /// #803 for `PRESETS` against `list_profiles()`, and #918 for a named profile against
    /// the `TextPipeline` transcribed from its own `ProfileSpec` — 413 code points named
    /// where the profile folds them.
    ///
    /// The reasoning does not survive its own evidence. #757 measured `ml_normalize`
    /// turning `film\u{2019}s` into `film right apostrophe s`, one token to four with the
    /// possessive gone, and a hand-built pipeline aimed at a tokenizer meets that
    /// identically. A caller asking for `demojize` is asking to name **emoji**; the step's
    /// name says so, and typographic punctuation is not what they meant.
    ///
    /// Standalone `demojize()` still names every row. That is where "the caller asked by
    /// name" genuinely holds: one function, no other steps, nothing downstream to fold.
    emoji_name_policy: emoji::NamePolicy,
    /// What the `demojize` step writes in place of each emoji, or `None` to name it (#972).
    ///
    /// Fixed at construction like `digit_policy`, for the same reason: a pipeline is a
    /// resolved policy and `process` takes text and nothing else.
    ///
    /// The two modes are exclusive because they answer different questions of different
    /// tables — naming reads CLDR, replacing reads the UCD's emoji properties — and no
    /// caller wants both. No shipped profile sets this; #910 measured what a default
    /// would cost either way, and this is the parameter that lets a caller decide for
    /// their own text.
    demojize_replacement: Option<String>,
    /// Run the steps again until the output stops changing (bounded). Set for a named
    /// profile, and for nothing else.
    ///
    /// A profile is used as a key and a screen, and one that is not a fixed point answers
    /// differently on a second call. Two orderings in [`STEP_ORDER`] make that happen,
    /// and each is the right order for the rest of the text (Findings 3 and 4 of the Lean
    /// model in `formal/lean/Presets`):
    ///
    /// * The mark strips run before the confusable fold and before `strip_pua`. #749 keeps
    ///   a negation overlay (U+0338, U+20D2) on a base that is not alphanumeric; the fold
    ///   then turns that base into a letter, or `strip_pua` deletes it, and the next pass
    ///   strips the overlay. `llm_guardrail("\u{A2}\u{338}")` was `c\u{338}`, then `c`.
    /// * The strips that run after `normalize` can separate two characters that compose:
    ///   `normalize_web_input("c\0\u{327}")` was `c\u{327}`, which the next pass composes
    ///   to `\u{E7}` and folds to `c`.
    ///
    /// Reordering does not close both. The model checks the targeted alternative (one more
    /// mark strip after `strip_pua`, the control and zero-width strips ahead of
    /// `normalize`) and it still fails `normalize_web_input` on 28 words, so the profile
    /// iterates instead, the way `catalog_key`'s romanization core does (#467).
    ///
    /// Not for a hand-built `TextPipeline`. A caller who composes steps gets those steps
    /// once, and cannot be assumed to want more: a `demojize` replacement that is itself
    /// an emoji would be replaced again on every pass, so the text would double eight
    /// times. The two agree wherever one pass is already a fixed point — every single code
    /// point, among others.
    fixed_point: bool,
}

impl Pipeline {
    /// Build a pipeline from its configuration.
    ///
    /// Fails ([`ErrorRepr::MutuallyExclusivePipeline`]) when both `strict_iso9` and
    /// `gost7034` are set.
    pub(crate) fn new(config: PipelineConfig<'_>) -> Result<Self, ErrorRepr> {
        let PipelineConfig {
            normalize,
            transliterate,
            lang,
            strict_iso9,
            gost7034,
            confusables,
            strip_accents,
            fold_case,
            collapse_whitespace,
            strip_control,
            strip_zero_width,
            demojize,
            demojize_replacement,
            strip_bidi,
            strip_zalgo,
            strip_pua,
            strip_plane14,
            strip_invisible_marks,
            resolve_deletions,
            resolve_cr,
        } = config;
        let mut steps = PipelineSteps::empty();

        if resolve_deletions {
            steps |= PipelineSteps::RESOLVE_DELETIONS;
        }

        if normalize.is_some() {
            steps |= PipelineSteps::NORMALIZE;
        }
        if transliterate {
            steps |= PipelineSteps::TRANSLITERATE;
        }
        if confusables {
            steps |= PipelineSteps::CONFUSABLES;
        }
        if strip_accents {
            steps |= PipelineSteps::STRIP_ACCENTS;
        }
        if fold_case {
            steps |= PipelineSteps::FOLD_CASE;
            // The second fold only where a case fold precedes it (#852). Without
            // `confusables` there is nothing to re-run, and reporting a step that does
            // nothing would make `explain()` describe a mechanism the pipeline lacks.
            if confusables {
                steps |= PipelineSteps::CONFUSABLES_POST;
                // And the case fold that closes it (#751): that second fold can emit an
                // uppercase target, which nothing folded afterwards. Gated identically —
                // without `confusables` there is no second fold to close.
                steps |= PipelineSteps::FOLD_CASE_POST;
            }
        }
        if collapse_whitespace {
            steps |= PipelineSteps::COLLAPSE_WS;
        }
        if demojize {
            steps |= PipelineSteps::DEMOJIZE;
        } else if demojize_replacement.is_some() {
            // A replacement is a request for the step, so it turns the step on by
            // itself: `TextPipeline(demojize="")` says what to do with emoji, and
            // requiring a second flag beside it would only be a way to get it wrong.
            steps |= PipelineSteps::DEMOJIZE;
        }
        if strip_pua {
            steps |= PipelineSteps::STRIP_PUA;
        }
        if strip_plane14 {
            steps |= PipelineSteps::STRIP_PLANE14;
        }
        if strip_invisible_marks {
            steps |= PipelineSteps::STRIP_INVISIBLE_MARKS;
            if normalize.is_some() {
                steps |= PipelineSteps::NORMALIZE_POST;
            }
        }
        if strip_bidi {
            steps |= PipelineSteps::STRIP_BIDI;
        }

        if strip_zalgo.is_some() {
            steps |= PipelineSteps::STRIP_ZALGO;
        }

        // strip_control: defaults to True when collapse_whitespace is True,
        // False otherwise. Can be independently set to True for standalone use.
        let sc = strip_control.unwrap_or(collapse_whitespace);
        if sc {
            steps |= PipelineSteps::STRIP_CONTROL;
        }

        // strip_zero_width: same logic as strip_control.
        let szw = strip_zero_width.unwrap_or(collapse_whitespace);
        if szw {
            steps |= PipelineSteps::STRIP_ZERO_WIDTH;
        }

        if strict_iso9 && gost7034 {
            return Err(ErrorRepr::MutuallyExclusivePipeline);
        }

        let pipeline = Self {
            // #918: the emoji naming policy a named profile gets. A `TextPipeline`
            // transcribed from a `ProfileSpec` field for field takes the profile's steps
            // and this policy, so one pass of each returns the same text; with another
            // policy, composition returned text the profile does not (#614's failure
            // mode). It does not take the profile's iteration: `fixed_point` stays off
            // here and only `ProfileSpec::build` sets it, so the two differ where one
            // pass is not a fixed point, and `repr` shows which one iterates.
            emoji_name_policy: emoji::NamePolicy::PIPELINE_BASELINE,
            demojize_replacement: demojize_replacement.map(str::to_owned),
            fixed_point: false,
            steps,
            // Only meaningful alongside the step it parameterises; recording it without
            // `resolve_deletions` would be a setting that never runs.
            resolve_cr: resolve_deletions && resolve_cr,
            digit_policy: confusables::DigitPolicy::Numeric,
            purpose: "",
            normalize_form: normalize,
            zalgo_max_marks: strip_zalgo,
            lang: lang.map(std::borrow::ToOwned::to_owned),
            strict_iso9,
            gost7034,
        };

        // Invariant: NORMALIZE step requires a normalize_form, and vice versa.
        debug_assert_eq!(
            pipeline.steps.contains(PipelineSteps::NORMALIZE),
            pipeline.normalize_form.is_some(),
            "NORMALIZE step and normalize_form must be set together"
        );

        Ok(pipeline)
    }

    /// Fix the digit policy the confusable passes fold under (#646).
    ///
    /// Rejected, not ignored, when the pipeline has no confusables step and the policy is
    /// not the default: a security-relevant setting that silently never runs is the
    /// failure #646 was filed for — "no signal that a choice was made on their behalf".
    /// The default is always accepted, so spelling out what would happen anyway is not
    /// an error.
    pub(crate) fn with_digit_policy(
        mut self,
        digit_policy: confusables::DigitPolicy,
    ) -> Result<Self, ErrorRepr> {
        if digit_policy != confusables::DigitPolicy::Numeric
            && !self.steps.contains(PipelineSteps::CONFUSABLES)
        {
            return Err(ErrorRepr::DigitPolicyWithoutConfusables {
                policy: digit_policy.as_token().to_owned(),
                pipeline: self.repr(),
            });
        }
        self.digit_policy = digit_policy;
        Ok(self)
    }

    /// What the named profile this was built from is for, or `None` (#860).
    pub(crate) fn purpose(&self) -> Option<&'static str> {
        Some(self.purpose).filter(|p| !p.is_empty())
    }

    /// Return the ordered list of active pipeline steps and their parameters.
    ///
    /// Iterates the shared [`STEP_ORDER`] source, so the reported order is by
    /// construction the same order `process()` executes (#174).
    pub(crate) fn steps(&self) -> Vec<(String, Option<String>)> {
        STEP_ORDER
            .iter()
            .filter(|step| self.steps.contains(step.flag()))
            .map(|&step| (step.name().to_owned(), self.step_param(step)))
            .collect()
    }

    /// The steps in order, as `TextPipeline(a -> b="x")`. A named profile wraps them in
    /// `fixed_point(...)`: its `steps` are the same as those of a pipeline built from the
    /// same flags, and the iteration is the difference (see the `fixed_point` field).
    pub(crate) fn repr(&self) -> String {
        let parts: Vec<String> = self
            .steps()
            .iter()
            .map(|(name, param)| match param {
                Some(p) => format!("{name}={p:?}"),
                None => name.clone(),
            })
            .collect();
        let steps = parts.join(" -> ");
        if self.fixed_point {
            format!("TextPipeline(fixed_point({steps}))")
        } else {
            format!("TextPipeline({steps})")
        }
    }

    /// Process text through the pipeline.
    ///
    /// Iterates the single [`STEP_ORDER`] source so the execution order is, by
    /// construction, the order `steps()` reports — there is no second list to
    /// drift out of sync (#174). Each active step is applied as its own pass via
    /// `apply_step_into`.
    ///
    /// Uses `Cow<str>` to avoid cloning the input when no steps modify it
    /// (e.g. empty pipeline, or input that passes through unchanged).
    ///
    /// Note: the strip_control + strip_zero_width + collapse_whitespace tail
    /// now runs as up to three separate passes rather than the previous fused
    /// single pass. The result is identical — control and zero-width characters
    /// are transparent to whitespace-run collapsing whether skipped inline or
    /// removed first — at the cost of two extra linear scans over the (by then
    /// usually short, ASCII) tail. Correctness of the single source of truth is
    /// worth more than that micro-optimization; the fused `_collapse_whitespace`
    /// remains available to direct callers.
    ///
    /// A named profile runs the list again until the output stops changing, bounded by
    /// [`crate::presets::CONFUSABLE_FIXED_POINT_ITERS`] (see the `fixed_point` field). Text a
    /// first pass leaves unchanged is already a fixed point and costs one pass, as before.
    /// Text still changing at the bound is refused with [`ErrorRepr::FoldDidNotConverge`]
    /// rather than returned as it stood after the last pass.
    pub(crate) fn process(&self, text: &str) -> Result<String, ErrorRepr> {
        let once = self.process_once(text)?;
        if !self.fixed_point || once == text {
            return Ok(once);
        }
        let mut cur = once;
        let budget = confusables::pass_budget(crate::presets::CONFUSABLE_FIXED_POINT_ITERS);
        for _ in 0..budget {
            let next = self.process_once(&cur)?;
            if next == cur {
                return Ok(cur);
            }
            cur = next;
        }
        Err(confusables::did_not_converge(budget))
    }

    /// One pass of the active steps, in [`STEP_ORDER`].
    fn process_once(&self, text: &str) -> Result<String, ErrorRepr> {
        // #236 item 7: ping-pong two reusable buffers across the active steps
        // instead of allocating a fresh String per step. `cur` holds the current
        // text; each step writes its output into `scratch` (reusing its
        // capacity), then we swap — recycling `cur`'s old allocation into
        // `scratch` for the next step. The number of live/reused buffers is O(1)
        // (two) regardless of step count; a buffer may still *grow* (realloc)
        // when a step's output exceeds its current capacity (e.g. demojize or
        // case-fold expansions), but once both buffers reach the largest
        // intermediate size, later steps reuse them with no further allocation.
        let mut cur = text.to_owned();
        let mut scratch = String::new();
        for &step in STEP_ORDER {
            if self.steps.contains(step.flag()) && self.apply_step_into(step, &cur, &mut scratch)? {
                std::mem::swap(&mut cur, &mut scratch);
            }
        }
        Ok(cur)
    }

    /// Apply one pipeline step, writing the transformed text into `out` (the
    /// reused scratch buffer). Returns `true` when `out` holds the result (the
    /// caller swaps it in) or `false` for a no-op (input unchanged, `out` left
    /// untouched as a spare buffer).
    ///
    /// `process()` owns the *ordering* (by iterating [`STEP_ORDER`]), this owns the
    /// *per-step transform*. The `match` is exhaustive, so a step without an arm does not
    /// compile.
    fn apply_step_into(
        &self,
        step: Step,
        input: &str,
        out: &mut String,
    ) -> Result<bool, ErrorRepr> {
        match step {
            Step::Normalize | Step::NormalizePost => match self.normalize_form {
                Some(form) => {
                    normalize::normalize_into(input, form, out);
                    Ok(true)
                }
                None => Ok(false),
            },
            Step::StripInvisibleMarks => {
                // A selector's base is read past what a later strip of this pipeline removes
                // (#1279). With none of them on, nothing is skipped.
                let later = self.steps & LATER_STRIPS;
                crate::invisibles::strip_invisible_marks_into(
                    input,
                    |ch| removed_later(later, ch),
                    out,
                );
                Ok(true)
            }
            Step::StripZalgo => {
                zalgo::strip_zalgo_into(input, self.zalgo_max_marks.unwrap_or(0), out);
                Ok(true)
            }
            Step::StripBidi => {
                crate::presets::strip_bidi_into(input, out);
                Ok(true)
            }
            Step::Demojize => {
                // Every pipeline, hand-composed or a named profile, skips the 326 CLDR rows
                // carrying neither `Emoji` nor `Extended_Pictographic`; naming those is what
                // turned `film\u{2019}s` into `film right apostrophe s` (#757). Since #918
                // there is one policy, `PIPELINE_BASELINE`, set in `Pipeline::new`; the field
                // doc on `emoji_name_policy` has the history. Standalone `demojize()` still
                // names every row.
                // #972: replacing and naming are separate functions rather than a flag
                // inside one, because they read different tables and the replacement path
                // must be reachable without the CLDR name trie.
                //
                // This branch does not deliver that on its own: `Pipeline` resolves its
                // steps at runtime, so a build that links this step links both arms — the
                // same property #695 needed `static_steps!` to escape for the presets. What
                // the separation buys is that `demojize_rust_replace` is callable without
                // the names at all, which `wasm_size_probe`'s `demojize_replace` surface
                // asserts.
                //
                // A keycap is read past what a later strip of this pipeline removes (#1286): the
                // characters inside it go here instead, which changes nothing else, since those
                // strips remove them wherever they stand.
                let later = self.steps & STRIPS_AFTER_DEMOJIZE;
                let mut closed = String::new();
                let input = if !later.is_empty()
                    && emoji::close_keycaps_into(input, |ch| removed_later(later, ch), &mut closed)
                {
                    closed.as_str()
                } else {
                    input
                };
                match self.demojize_replacement.as_deref() {
                    Some(replacement) => emoji::demojize_rust_replace_into(input, replacement, out),
                    None => emoji::demojize_rust_into(input, false, self.emoji_name_policy, out),
                }
                Ok(true)
            }
            Step::StripAccents => {
                transliterate::strip_accents_into(input, out);
                Ok(true)
            }
            Step::Transliterate => {
                // #236 item 5: only reallocate when transliterate actually changed
                // the text. On a borrowed (ASCII / no-op) result, signal no-op so the
                // pipeline keeps `cur` unchanged. On an owned result, move its buffer
                // into `out` (no copy) for the caller to swap in.
                match transliterate::transliterate_impl(
                    input,
                    self.lang.as_deref(),
                    ErrorMode::Ignore,
                    "",
                    self.strict_iso9,
                    self.gost7034,
                    false,
                ) {
                    Cow::Borrowed(_) => Ok(false),
                    Cow::Owned(s) => {
                        *out = s;
                        Ok(true)
                    }
                }
            }
            Step::Confusables | Step::ConfusablesPost => {
                // Under `self.digit_policy`, which a caller sets on a `TextPipeline` and through
                // `get_pipeline`; `Numeric` unless one does.
                //
                // Iterated to a fixed point against the pipeline's OWN form when it normalizes
                // (#886) — `NFKC` for every profile that configures one, not the `NFC` the
                // preset loop uses, which is why this is a sibling of
                // `Step::ConfusablesNfcFixedPoint` rather than a call to it. `canonicalize`
                // has done the equivalent since #416/#434; the profiles never did. TR39 skeletoning is not normalization-stable: it drops
                // the diacritic on a *composed* accented letter (`\u{e7}` -> `c`) but never on
                // the decomposed form, and it can *emit* a decomposed skeleton. A single pass
                // therefore leaves output whose next pass differs — `normalize_web_input`
                // was not a fixed point on 6,410 (base, mark) pairs.
                //
                // Only when a form is configured: with nothing to normalize toward there is
                // no composed form to converge on, and a bare `confusables` pipeline stays
                // the single pass a caller asked for.
                let Some(form) = self.normalize_form else {
                    return Ok(confusables::normalize_confusables_into(
                        input,
                        TARGET,
                        self.digit_policy,
                        out,
                    ));
                };
                // Same shape as `presets::Step::ConfusablesNfcFixedPoint`, including the
                // reused buffers: a fresh `String` per iteration showed up in the preset
                // allocation gate and this runs on the same hot paths.
                let mut cur = input.to_owned();
                let mut conf = String::new();
                let mut nxt = String::new();
                let mut cur_is_normal = false;
                let mut settled = false;
                for _ in 0..confusables::pass_budget(crate::presets::CONFUSABLE_FIXED_POINT_ITERS) {
                    let folded = confusables::normalize_confusables_into(
                        &cur,
                        TARGET,
                        self.digit_policy,
                        &mut conf,
                    );
                    if !folded && cur_is_normal {
                        settled = true;
                        break;
                    }
                    normalize::normalize_into(if folded { &conf } else { &cur }, form, &mut nxt);
                    if nxt == cur {
                        settled = true;
                        break;
                    }
                    std::mem::swap(&mut cur, &mut nxt);
                    cur_is_normal = true;
                }
                if !settled {
                    // A fold cycle takes one mark a pass (`C` + U+0327, `Ç`, `C`, ...).
                    cur = confusables::converge_fold_then_normalize(
                        cur,
                        TARGET,
                        self.digit_policy,
                        form,
                    )?;
                }
                if cur == input {
                    Ok(false)
                } else {
                    *out = cur;
                    Ok(true)
                }
            }
            Step::FoldCase | Step::FoldCasePost => {
                case_fold::fold_case_into(input, out);
                Ok(true)
            }
            Step::ResolveDeletions => Ok(crate::deletions::resolve_deletions_into(
                input,
                self.resolve_cr,
                out,
            )),
            Step::StripControl => {
                whitespace::strip_control_chars_into(input, out);
                Ok(true)
            }
            Step::StripZeroWidth => {
                whitespace::strip_zero_width_chars_into(input, out);
                Ok(true)
            }
            Step::StripPlane14 => {
                // Nothing to do unless a TAG character is actually present, which is the
                // common case for the six profiles that enable this step. Returning `false`
                // keeps the caller on the same buffer instead of swapping for an identical
                // copy (#924 review).
                if !input.chars().any(crate::invisibles::is_tag) {
                    return Ok(false);
                }
                // Move the result in rather than `push_str` it: `strip_tags` already built
                // the String, and copying it into `out` would allocate a second time.
                *out = crate::invisibles::strip_tags(input);
                Ok(true)
            }
            Step::StripPua => {
                out.clear();
                // `filter`'s `size_hint` lower bound is 0, so `extend` cannot pre-size the
                // buffer — the same reason `strip_zero_width_chars_into` reserves (review M-P5).
                out.reserve(input.len());
                out.extend(input.chars().filter(|&c| !crate::invisibles::is_pua(c)));
                Ok(true)
            }
            Step::CollapseWs => {
                // Fold whitespace only (#433) — STRIP_CONTROL / STRIP_ZERO_WIDTH are
                // their own steps, so any control or zero-width character a caller did
                // not enable those steps for is preserved here; this folds solely the
                // whitespace runs.
                whitespace::collapse_whitespace_into(input, out);
                Ok(true)
            }
        }
    }

    /// The parameter shown for `step` in `steps()` / `__repr__`, or `None`.
    fn step_param(&self, step: Step) -> Option<String> {
        match step {
            Step::Normalize | Step::NormalizePost => {
                self.normalize_form.map(|form| form.as_token().to_owned())
            }
            Step::StripZalgo => self.zalgo_max_marks.map(|m| m.to_string()),
            // Reported only when on, so the default reads as a bare step name and the
            // non-default is visible without the caller knowing to look for it (#937).
            Step::ResolveDeletions => self.resolve_cr.then(|| "cr".to_owned()),
            // The target script always; the digit policy only when it is not the default,
            // for the reason `resolve_cr` is reported that way (#646).
            Step::Confusables | Step::ConfusablesPost => Some(match self.digit_policy {
                confusables::DigitPolicy::Numeric => TARGET.as_token().to_owned(),
                other => format!("{},{}", TARGET.as_token(), other.as_token()),
            }),
            Step::Transliterate => self.lang.clone(),
            Step::StripInvisibleMarks
            | Step::StripBidi
            | Step::StripPlane14
            | Step::Demojize
            | Step::StripAccents
            | Step::FoldCase
            | Step::FoldCasePost
            | Step::StripControl
            | Step::StripZeroWidth
            | Step::StripPua
            | Step::CollapseWs => None,
        }
    }
}

// ── Named policy profiles (#229) ──────────────────────────────────────────
//
// The single source of truth for the named profiles that `get_pipeline` builds.
// Previously this registry lived in Python (`_presets.py::_POLICY_PROFILES`),
// duplicating pipeline knowledge that only the Rust core executes; defining it
// here means every binding shares one definition (#179).

/// A named profile: what it is for, and the [`Pipeline`] it builds.
struct ProfileSpec {
    /// What the profile is *for*, in one sentence (#860).
    ///
    /// `list_profiles()` returns names and `explain()` returns a step list; neither says
    /// what a profile is for, which made the profiles the one part of the public surface a
    /// reader could not evaluate without leaving the REPL. That matters most where two
    /// profiles look alike and are not: `rag_ingest` has no confusables step — its recovery
    /// is transliteration — so a Cyrillic look-alike of `paypal` romanizes to `raural`
    /// rather than folding to `paypal`, which `llm_guardrail` does. Choosing wrong there
    /// fails silently and in the unsafe direction.
    ///
    /// Held to `docs/policy-templates.md` by `tests/test_profile_purpose.py`: every
    /// sentence here appears on that page verbatim, so the two cannot drift.
    purpose: &'static str,
    /// The pipeline, written out in full for every profile. Of its switches:
    ///
    /// `resolve_deletions` resolves `BS`/`DEL` before anything else runs (#937), as a
    /// terminal draws them.
    ///
    /// `true` for a profile whose reader is a terminal, where a run rendering as `paypal`
    /// and reducing to `pXaXyXpXaXlX` defeats every comparison built on the output.
    /// `false` for `llm_guardrail` and `rag_ingest`, whose output a person reviews where a
    /// `BS` draws nothing (#1252), and for `code_context`, where a literal `\b` in source is
    /// data — the same carve-out `strip_pua` and `strip_plane14` make for it.
    ///
    /// `resolve_cr` also resolves a lone overwriting `CR` (#937), and is `false`
    /// everywhere. A `CR` that is not part of a `CRLF` is a rendering overwrite in a
    /// terminal and a classic Mac OS line ending in a file from before 2001, and the two
    /// are byte-identical. No profile makes that call for the caller.
    ///
    /// `demojize_replacement` is `None` on every profile, and deliberately: #910 measured
    /// both defaults and neither survives contact with the other's text. Naming writes
    /// attacker-chosen English into screened input — 1,272 distinct words over
    /// `Emoji_Presentation`. Removing fuses the words an emoji separates: `stop<emoji>now`
    /// became `stopnow` 144 of 144 times. Changing a shipped default is a separate decision
    /// that has to answer that measurement.
    ///
    /// `strip_pua` (#814) is `true` for every profile whose job is comparison, storage or
    /// screening, which is #413's rule for the presets applied to the profiles. `false` only
    /// for `code_context`, the one profile that exists to preserve its input: PUA rendering
    /// as an icon-font glyph is exactly the case #413 carved `strip_format` out for.
    ///
    /// `strip_plane14` (#914) is `true` for the six profiles that already stripped the TAG
    /// block as a side effect of `demojize` or `transliterate`, so none of them changed
    /// behaviour. `false` for `code_context`, which exists to preserve its input, and for
    /// `normalize_web_input`, which never stripped it. #1123 kept that: the profile also
    /// keeps bidi controls and zalgo marks, its page sends adversarial input to
    /// `canonicalize_strict`, and removing a carrier here would move a shipped profile
    /// without making it a screen.
    config: PipelineConfig<'static>,
}

impl ProfileSpec {
    fn build(&self) -> Result<Pipeline, ErrorRepr> {
        let mut pipeline = Pipeline::new(self.config)?;
        pipeline.purpose = self.purpose;
        // Every profile, not a field of the spec: a profile that is not a fixed point is
        // a defect, not a configuration. See the field's doc comment.
        pipeline.fixed_point = true;
        Ok(pipeline)
    }
}

/// Profile names, sorted (matches the previous `list_profiles()` ordering).
const PROFILE_NAMES: &[&str] = &[
    "code_context",
    "library_catalog_key_eu",
    "llm_guardrail",
    "ml_corpus_normalize",
    "normalize_web_input",
    "rag_ingest",
    "scholarly_cyrillic_iso9",
    "search_index",
];

fn profile_spec(name: &str) -> Option<ProfileSpec> {
    Some(match name {
        "scholarly_cyrillic_iso9" => ProfileSpec {
            purpose: "Academic publishing, linguistic research, library cataloging of Cyrillic texts.",
            config: PipelineConfig {
                normalize: Some(normalize::Form::Nfkc),
                transliterate: true,
                lang: None,
                strict_iso9: true,
                gost7034: false,
                confusables: false,
                strip_accents: false,
                fold_case: true,
                collapse_whitespace: true,
                strip_control: None,
                strip_zero_width: None,
                demojize: false,
                demojize_replacement: None,
                strip_bidi: false,
                strip_zalgo: None,
                strip_pua: true,
                strip_plane14: true,
                strip_invisible_marks: false,
                resolve_deletions: false,
                resolve_cr: false,
            },
        },
        "library_catalog_key_eu" => ProfileSpec {
            purpose: "European public library catalog deduplication, bibliographic key generation.",
            config: PipelineConfig {
                normalize: Some(normalize::Form::Nfkc),
                transliterate: true,
                lang: None,
                strict_iso9: false,
                gost7034: false,
                confusables: true,
                strip_accents: true,
                fold_case: true,
                collapse_whitespace: true,
                strip_control: None,
                strip_zero_width: None,
                demojize: false,
                demojize_replacement: None,
                strip_bidi: false,
                strip_zalgo: None,
                strip_pua: true,
                strip_plane14: true,
                strip_invisible_marks: false,
                resolve_deletions: false,
                resolve_cr: false,
            },
        },
        "normalize_web_input" => ProfileSpec {
            purpose: "Lightweight Unicode normalization of web form input (NFKC + confusable-folding).",
            config: PipelineConfig {
                normalize: Some(normalize::Form::Nfkc),
                transliterate: false,
                lang: None,
                strict_iso9: false,
                gost7034: false,
                confusables: true,
                strip_accents: false,
                fold_case: false,
                collapse_whitespace: true,
                strip_control: None,
                strip_zero_width: None,
                demojize: false,
                demojize_replacement: None,
                strip_bidi: false,
                strip_zalgo: None,
                strip_pua: true,
                strip_plane14: false,
                strip_invisible_marks: false,
                resolve_deletions: false,
                resolve_cr: false,
            },
        },
        "ml_corpus_normalize" => ProfileSpec {
            purpose: "NLP/ML text preprocessing, corpus normalization, embedding preparation.",
            config: PipelineConfig {
                normalize: Some(normalize::Form::Nfkc),
                transliterate: false,
                lang: None,
                strict_iso9: false,
                gost7034: false,
                confusables: false,
                strip_accents: true,
                fold_case: true,
                collapse_whitespace: true,
                strip_control: None,
                strip_zero_width: None,
                demojize: true,
                demojize_replacement: None,
                strip_bidi: false,
                strip_zalgo: None,
                strip_pua: true,
                strip_plane14: true,
                strip_invisible_marks: false,
                resolve_deletions: false,
                resolve_cr: false,
            },
        },
        "search_index" => ProfileSpec {
            purpose: "Full-text search index generation, cross-language search keys.",
            config: PipelineConfig {
                normalize: Some(normalize::Form::Nfkc),
                transliterate: true,
                lang: None,
                strict_iso9: false,
                gost7034: false,
                confusables: false,
                strip_accents: true,
                fold_case: true,
                collapse_whitespace: true,
                strip_control: None,
                strip_zero_width: None,
                demojize: false,
                demojize_replacement: None,
                strip_bidi: false,
                strip_zalgo: None,
                strip_pua: true,
                strip_plane14: true,
                strip_invisible_marks: false,
                resolve_deletions: false,
                resolve_cr: false,
            },
        },
        // #746: the only STRUCTURE-PRESERVING entry point. Every other profile and every
        // preset ends in `collapse_whitespace`, which folds LF to a space by design
        // (#433) — measured over 465 files of this repository, all thirteen collapse
        // every file to a single line, and 147 of 287 Python files stop parsing.
        //
        // Line count, indentation and case are the CONTRACT here, not a side effect.
        //
        // No confusable fold, and that is the design point rather than an omission. A fold
        // rewrites a homoglyph inside a string literal or an identifier, which changes what
        // the code means; until #1236 the latin table also folded `"` -> `''`,
        // `` ` `` -> `'` and `|` -> `l`, and `normalize_confusables` broke 287 of 287
        // Python files here. A code profile therefore has to be STRIP-AND-REPORT: neutralise the
        // invisible / bidi / control classes in the text, and expose the homoglyph class
        // through `inspect_anomalies`, `is_confusable` and `is_mixed_script` rather than
        // by rewriting. arXiv:2503.14281v4 §E rules rewriting out on quality grounds for
        // the same reason.
        //
        // No NFKC either: it rewrites fullwidth forms and ligatures, which changes source
        // text, and the compatibility class is reported by the `compat_fold` kind.
        //
        // Variation selectors and `U+034F` stay too (#1122), as the Private Use Area
        // (#413) and the TAG block (#914) do: `U+FE0F` on an emoji in a string literal is
        // source text. `inspect_anomalies` reports a run of tags or selectors as `smuggled`.
        "code_context" => ProfileSpec {
            purpose: "Screening source code without rewriting it: the homoglyph class is reported rather than folded, because line structure, indentation and case are the contract.",
            config: PipelineConfig {
                normalize: None,
                transliterate: false,
                lang: None,
                strict_iso9: false,
                gost7034: false,
                confusables: false,
                strip_accents: false,
                fold_case: false,
                collapse_whitespace: false,
                strip_control: Some(true),
                strip_zero_width: Some(true),
                demojize: false,
                demojize_replacement: None,
                strip_bidi: true,
                strip_zalgo: None,
                strip_pua: false,
                strip_plane14: false,
                strip_invisible_marks: false,
                resolve_deletions: false,
                resolve_cr: false,
            },
        },
        // #910: `demojize` is OFF here, and that is the whole point of the profile.
        //
        // Glossing converts an attacker-chosen emoji into attacker-chosen English inside
        // the text that goes on to the model: `ignore\u{1F600} previous` became
        // `ignore grinning face previous`. Over `Emoji_Presentation` that reached 1,272
        // distinct words from 1,180 of 1,219 code points, up to eight words from one, and
        // the reachable vocabulary includes `stop`, `end`, `new`, `key` and `no`. The
        // emoji is fully visible, so this was never concealment — the sanitiser was the
        // thing writing new words into the prompt.
        //
        // The emoji is LEFT IN PLACE rather than removed. #910 suggested removal as "the
        // better answer on the segmentation axis"; measured over 144 emoji with the probe
        // `stop<emoji>now`, removal fuses the two words into `stopnow` 144 times out of
        // 144 while leaving keeps them apart 144 out of 144. Removal does not close a
        // split word, it creates a joined one.
        //
        // This default could not move until #914: `demojize` was the only step in the
        // composed surface removing the Plane 14 TAG block, so flipping it alone traded a
        // text-injection primitive for a concealment channel. `strip_plane14` carries it.
        //
        // Naming stays reachable through `demojize()` and `TextPipeline(demojize=True)`.
        //
        // #1252: no `resolve_deletions`. A `BS` draws nothing in the browser or chat window
        // where a person reviews what reaches the model, so resolving it rewrote text that
        // reader approved: `do not` + 3×`BS` + ` delete the log` reached the model as
        // `do delete the log`. `strip_control` removes `BS` and `DEL`, and the detector
        // reports them. A caller whose reviewers read in a terminal runs
        // `TextPipeline(resolve_deletions=True)` first.
        "llm_guardrail" => ProfileSpec {
            purpose: "Screening untrusted text before it reaches a model prompt, folding homoglyphs onto the term they imitate.",
            config: PipelineConfig {
                normalize: Some(normalize::Form::Nfkc),
                transliterate: false,
                lang: None,
                strict_iso9: false,
                gost7034: false,
                confusables: true,
                strip_accents: true,
                fold_case: true,
                collapse_whitespace: true,
                strip_control: Some(true),
                strip_zero_width: Some(true),
                demojize: false,
                demojize_replacement: None,
                strip_bidi: true,
                strip_zalgo: Some(0),
                strip_pua: true,
                strip_plane14: true,
                strip_invisible_marks: false,
                resolve_deletions: false,
                resolve_cr: false,
            },
        },
        // rag_ingest canonicalizes by phonetic *romanization* (transliterate),
        // NOT visual homoglyph folding (#258). Because STEP_ORDER runs
        // transliterate before confusables (#174), adding `confusables` here
        // would be a no-op — transliterate has already consumed the non-Latin
        // characters (a Cyrillic look-alike of "paypal" romanizes to "raural", a
        // distinct key, rather than folding to "paypal"). That is intentional: it
        // romanizes legitimate non-Latin for retrieval (Москва → Moskva) without
        // mangling it into mixed-script gibberish. For homoglyph-spoof folding
        // (fold the spoof onto the term it imitates) use `llm_guardrail`.
        //
        // No `resolve_deletions` either, for `llm_guardrail`'s reason (#1252): the text
        // goes to a model and is reviewed where a `BS` draws nothing.
        "rag_ingest" => ProfileSpec {
            purpose: "Normalizing retrieved documents for a RAG index, romanizing legitimate non-Latin text rather than folding homoglyphs onto Latin.",
            config: PipelineConfig {
                normalize: Some(normalize::Form::Nfkc),
                transliterate: true,
                lang: None,
                strict_iso9: false,
                gost7034: false,
                confusables: false,
                strip_accents: true,
                fold_case: false,
                collapse_whitespace: true,
                strip_control: Some(true),
                strip_zero_width: Some(true),
                demojize: false,
                demojize_replacement: None,
                strip_bidi: true,
                strip_zalgo: None,
                strip_pua: true,
                strip_plane14: true,
                strip_invisible_marks: false,
                resolve_deletions: false,
                resolve_cr: false,
            },
        },
        _ => return None,
    })
}

/// Build the [`Pipeline`] for a named policy profile (`get_pipeline`).
///
/// Returns `None` for an unknown profile name; the binding layer formats the
/// "available profiles" error message from [`profile_names`].
pub(crate) fn get_pipeline(profile: &str) -> Result<Option<Pipeline>, ErrorRepr> {
    match profile_spec(profile) {
        Some(spec) => spec.build().map(Some),
        None => Ok(None),
    }
}

/// Sorted names of the available named policy profiles (`list_profiles`).
pub(crate) fn profile_names() -> Vec<String> {
    PROFILE_NAMES.iter().map(|s| (*s).to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize::Form;

    // ── Helper to build a pipeline from bitflags ────────────────────
    fn pipeline(steps: PipelineSteps, normalize_form: Option<Form>) -> Pipeline {
        Pipeline {
            steps,
            normalize_form,
            zalgo_max_marks: None,
            resolve_cr: false,
            digit_policy: confusables::DigitPolicy::Numeric,
            purpose: "",
            lang: None,
            strict_iso9: false,
            gost7034: false,
            emoji_name_policy: emoji::NamePolicy::PIPELINE_BASELINE,
            demojize_replacement: None,
            fixed_point: false,
        }
    }

    // ── digit_policy is a parameter of the confusables step (#646) ──

    #[test]
    fn the_policy_reaches_the_fold() {
        // U+0A66 GURMUKHI ZERO for "o": `numeric` reads it as the digit it means, `tr39`
        // as the letter it resembles.
        let p = pipeline(PipelineSteps::CONFUSABLES, None);
        assert_eq!(p.process("g੦ogle").unwrap(), "g0ogle");
        let p = p.with_digit_policy(confusables::DigitPolicy::Tr39).unwrap();
        assert_eq!(p.process("g੦ogle").unwrap(), "google");
    }

    #[test]
    fn both_passes_report_the_policy_and_only_when_it_is_not_the_default() {
        let p = pipeline(
            PipelineSteps::CONFUSABLES | PipelineSteps::FOLD_CASE | PipelineSteps::CONFUSABLES_POST,
            None,
        );
        let folds = |p: &Pipeline| {
            p.steps()
                .into_iter()
                .filter(|(name, _)| name == "confusables")
                .map(|(_, param)| param)
                .collect::<Vec<_>>()
        };
        assert_eq!(folds(&p), vec![Some("latin".to_owned()); 2]);
        let p = p.with_digit_policy(confusables::DigitPolicy::Tr39).unwrap();
        assert_eq!(folds(&p), vec![Some("latin,tr39".to_owned()); 2]);
        assert!(
            p.repr().contains("confusables=\"latin,tr39\""),
            "{}",
            p.repr()
        );
    }

    #[test]
    fn a_policy_without_a_confusables_step_is_rejected_not_kept() {
        let p = pipeline(PipelineSteps::FOLD_CASE, None);
        let err = p
            .clone()
            .with_digit_policy(confusables::DigitPolicy::Tr39)
            .unwrap_err();
        assert!(matches!(
            err,
            ErrorRepr::DigitPolicyWithoutConfusables { .. }
        ));
        let msg = err.to_string();
        assert!(msg.contains("tr39") && msg.contains("fold_case"), "{msg}");
        // The default is always accepted: spelling out what would happen anyway is fine.
        assert!(p
            .with_digit_policy(confusables::DigitPolicy::Numeric)
            .is_ok());
    }

    #[test]
    fn a_profile_takes_the_policy_at_construction_or_refuses_it() {
        let guard = get_pipeline("llm_guardrail").unwrap().unwrap();
        assert_eq!(guard.process("g੦ogle").unwrap(), "g0ogle");
        let guard = guard
            .with_digit_policy(confusables::DigitPolicy::Tr39)
            .unwrap();
        assert_eq!(guard.process("g੦ogle").unwrap(), "google");
        // rag_ingest has no confusables step — its recovery is transliteration (#258) —
        // so a policy on it would never run, and it is refused rather than kept.
        let rag = get_pipeline("rag_ingest").unwrap().unwrap();
        assert!(rag
            .with_digit_policy(confusables::DigitPolicy::Tr39)
            .is_err());
    }

    // ── Ordering invariant: the single source of truth (#174) ───────
    //
    // These lock the structural guarantee that `steps()` (reporting) and
    // `process()` (execution) cannot drift apart, the #141-class bug class.

    /// Each of the five later strips, with one character it removes.
    const LATER_WITNESSES: [(PipelineSteps, char); 5] = [
        (PipelineSteps::STRIP_BIDI, '\u{202E}'),
        (PipelineSteps::STRIP_PLANE14, '\u{E0041}'),
        (PipelineSteps::STRIP_CONTROL, '\u{0}'),
        (PipelineSteps::STRIP_ZERO_WIDTH, '\u{200B}'),
        (PipelineSteps::STRIP_PUA, '\u{E000}'),
    ];

    #[test]
    fn the_marks_step_reads_its_base_past_what_a_later_strip_removes() {
        // #1279: `#` X `U+FE0F` keeps its selector when a later strip of the same pipeline
        // takes X, and loses it when none does, which is the step on its own.
        for (flag, x) in LATER_WITNESSES {
            let both = pipeline(PipelineSteps::STRIP_INVISIBLE_MARKS | flag, None);
            let alone = pipeline(PipelineSteps::STRIP_INVISIBLE_MARKS, None);
            let text = format!("#{x}\u{FE0F}");
            assert_eq!(both.process(&text).unwrap(), "#\u{FE0F}", "{flag:?}");
            assert_eq!(alone.process(&text).unwrap(), format!("#{x}"), "{flag:?}");
            let keycap = format!("1{x}\u{FE0F}\u{20E3}");
            assert_eq!(
                both.process(&keycap).unwrap(),
                "1\u{FE0F}\u{20E3}",
                "{flag:?}"
            );
            // A strip that does not take X leaves the base hidden.
            let other = if flag == PipelineSteps::STRIP_CONTROL {
                PipelineSteps::STRIP_PUA
            } else {
                PipelineSteps::STRIP_CONTROL
            };
            let unrelated = pipeline(PipelineSteps::STRIP_INVISIBLE_MARKS | other, None);
            assert!(
                !unrelated.process(&text).unwrap().contains('\u{FE0F}'),
                "{flag:?}"
            );
        }
    }

    #[test]
    fn strips_after_demojize_run_after_it() {
        // The set is what `STEP_ORDER` puts after `demojize` among the later strips, so moving
        // a strip across the step fails here rather than reading a removed character twice or
        // not at all. `later_strips_run_after_the_marks_step` holds `removed_later` to each
        // strip's real output.
        let position = |flag| STEP_ORDER.iter().position(|s| s.flag() == flag).unwrap();
        let demojize = position(PipelineSteps::DEMOJIZE);
        let after = LATER_STRIPS
            .iter()
            .filter(|&flag| position(flag) > demojize)
            .fold(PipelineSteps::empty(), |acc, flag| acc | flag);
        assert_eq!(after, STRIPS_AFTER_DEMOJIZE);
    }

    #[test]
    fn demojize_reads_a_keycap_past_what_a_later_strip_removes() {
        // #1286. Each strip, and the character it removes, at every position in the keycap.
        let keycap = "keycap: 1";
        for (flag, x) in [
            (PipelineSteps::STRIP_CONTROL, '\0'),
            (PipelineSteps::STRIP_CONTROL, '\u{7F}'),
            (PipelineSteps::STRIP_ZERO_WIDTH, '\u{200B}'),
            (PipelineSteps::STRIP_ZERO_WIDTH, '\u{2060}'),
            (PipelineSteps::STRIP_PUA, '\u{E000}'),
            (PipelineSteps::STRIP_PUA, '\u{10FFFD}'),
        ] {
            let p = pipeline(PipelineSteps::DEMOJIZE | flag, None);
            for text in [
                format!("1{x}\u{FE0F}\u{20E3}"),
                format!("1\u{FE0F}{x}\u{20E3}"),
                format!("1{x}\u{FE0E}\u{20E3}"),
                format!("1{x}\u{20E3}"),
                format!("1{x}{x}\u{FE0F}{x}\u{20E3}"),
            ] {
                assert_eq!(p.process(&text).unwrap(), keycap, "{flag:?} {text:?}");
            }
            assert_eq!(
                p.process(&format!("a\u{1F600}1{x}\u{FE0F}\u{20E3}b"))
                    .unwrap(),
                "a grinning face keycap: 1 b",
                "{flag:?}"
            );
            // A letter takes no keycap. Two selectors, or a joiner, decide as they do with
            // nothing between: the scanner drops the keycap, and no bare mark is left.
            assert_eq!(
                p.process(&format!("a{x}\u{FE0F}\u{20E3}")).unwrap(),
                "a\u{20E3}"
            );
            for run in ["\u{FE0F}\u{FE0F}", "\u{200D}\u{FE0F}", "\u{FE0E}\u{FE0F}"] {
                assert_eq!(
                    p.process(&format!("1{x}{run}{x}\u{20E3}")).unwrap(),
                    p.process(&format!("1{run}\u{20E3}")).unwrap(),
                    "{flag:?} {run:?}"
                );
            }
        }
        // Without a later strip the character stays, and so does what it hid.
        let alone = pipeline(PipelineSteps::DEMOJIZE, None);
        assert_eq!(alone.process("1\0\u{FE0F}\u{20E3}").unwrap(), "1\0\u{20E3}");
        // Replace mode removes the keycap it now sees, rather than leaving `1` `U+FE0F`
        // `U+20E3`, the whole emoji, once the NUL is gone.
        let replace = Pipeline {
            demojize_replacement: Some(String::new()),
            ..pipeline(PipelineSteps::DEMOJIZE | PipelineSteps::STRIP_CONTROL, None)
        };
        assert_eq!(replace.process("x1\0\u{FE0F}\u{20E3}y").unwrap(), "xy");
    }

    #[test]
    fn later_strips_run_after_the_marks_step() {
        let position = |flag| STEP_ORDER.iter().position(|s| s.flag() == flag).unwrap();
        let marks = position(PipelineSteps::STRIP_INVISIBLE_MARKS);
        for step in STEP_ORDER {
            if LATER_STRIPS.contains(step.flag()) {
                assert!(
                    position(step.flag()) > marks,
                    "{} runs before strip_invisible_marks",
                    step.name()
                );
            }
        }
        assert_eq!(LATER_STRIPS.iter().count(), LATER_WITNESSES.len());
        // `removed_later` is each step's own predicate: a step deletes a lone character
        // exactly when the predicate says so. The ranges hold every class the five remove
        // and the code points either side of each.
        let ranges = [
            0..=0x2100,
            0xE000..=0xE010,
            0xF8F0..=0xF900,
            0xFE00..=0xFFFF,
            0x1BC9F..=0x1BCA4,
            0x1D172..=0x1D17B,
            0xE0000..=0xE0100,
            0xEFFFE..=0xF0002,
            0xFFFFC..=0x10_0002,
            0x10_FFFC..=0x10_FFFF,
        ];
        for (flag, _) in LATER_WITNESSES {
            let p = pipeline(flag, None);
            for ch in ranges
                .clone()
                .into_iter()
                .flatten()
                .filter_map(char::from_u32)
            {
                assert_eq!(
                    p.process(ch.encode_utf8(&mut [0; 4])).unwrap().is_empty(),
                    removed_later(flag, ch),
                    "{flag:?} U+{:04X}",
                    ch as u32
                );
            }
        }
        // No later strip removes a registered base, so a kept selector ends up directly after
        // its base. `strip_plane14` keeps a subdivision flag's tags, and reading past them
        // lands on the flag base, which decides like the `U+E007F` it ends in: no registered
        // selector, no Mongolian letter.
        let table = include_str!("tables/data/variation_sequences.tsv");
        let mut bases = 0;
        for line in table.lines().filter(|l| !l.starts_with('#')) {
            let mut cols = line.split('\t');
            let base = u32::from_str_radix(cols.next().unwrap(), 16).unwrap();
            let base = char::from_u32(base).unwrap();
            assert!(!removed_later(LATER_STRIPS, base), "U+{:04X}", base as u32);
            bases += 1;
        }
        assert!(bases > 1000, "{bases}");
        for base in ['\u{1F3F4}', '\u{E007F}'] {
            for selector in ['\u{FE0E}', '\u{FE0F}'] {
                assert!(!crate::tables::is_registered_variation(base, selector));
            }
            assert!(!base.is_alphabetic());
        }
    }

    /// The strips that remove a character wherever it stands, which the marks step and
    /// `demojize` read past when one of them runs later in the same pipeline (#1279, #1286).
    /// Written out here rather than read from `LATER_STRIPS`, so the oracle does not share
    /// the pipeline's constant; which of them run later it derives from [`STEP_ORDER`].
    const ORACLE_REMOVAL_STRIPS: [Step; 5] = [
        Step::StripBidi,
        Step::StripPlane14,
        Step::StripControl,
        Step::StripZeroWidth,
        Step::StripPua,
    ];

    /// One step of `p`, through the returning functions and a fresh `String` each time.
    ///
    /// The `match` is exhaustive, so a step without a branch does not compile. Each branch
    /// follows the pipeline's own parameters: `demojize` names under
    /// `p.emoji_name_policy` and reads a keycap past a later strip, the marks step reads its
    /// base past one, and the confusable fold iterates with `p`'s form to a fixed point.
    fn oracle_step(p: &Pipeline, step: Step, s: &str) -> Result<String, ErrorRepr> {
        let position = |f| STEP_ORDER.iter().position(|&g| g == f).unwrap();
        let later: Vec<Step> = ORACLE_REMOVAL_STRIPS
            .into_iter()
            .filter(|&f| p.steps.contains(f.flag()) && position(f) > position(step))
            .collect();
        // Whether a later strip removes `ch`: ask each one for its output on `ch` alone.
        let removed = |ch: char| {
            later.iter().any(|&f| {
                oracle_step(p, f, ch.encode_utf8(&mut [0; 4]))
                    .unwrap()
                    .is_empty()
            })
        };
        let fold = |t: &str| -> Result<String, ErrorRepr> {
            let mut out = String::new();
            if confusables::normalize_confusables_into(t, TARGET, p.digit_policy, &mut out) {
                Ok(out)
            } else {
                Ok(t.to_owned())
            }
        };
        Ok(match step {
            Step::Normalize | Step::NormalizePost => match p.normalize_form {
                Some(form) => normalize::normalize(s, form),
                None => s.to_owned(),
            },
            Step::ResolveDeletions => {
                let mut out = String::new();
                if crate::deletions::resolve_deletions_into(s, p.resolve_cr, &mut out) {
                    out
                } else {
                    s.to_owned()
                }
            }
            Step::StripInvisibleMarks => {
                let mut out = String::new();
                crate::invisibles::strip_invisible_marks_into(s, removed, &mut out);
                out
            }
            Step::StripZalgo => zalgo::strip_zalgo(s, p.zalgo_max_marks.unwrap_or(0)),
            Step::StripBidi => crate::presets::strip_bidi(s),
            Step::StripPlane14 => crate::invisibles::strip_tags(s),
            Step::Demojize => {
                let mut closed = String::new();
                let s = if emoji::close_keycaps_into(s, removed, &mut closed) {
                    closed.as_str()
                } else {
                    s
                };
                if let Some(replacement) = p.demojize_replacement.as_deref() {
                    emoji::demojize_rust_replace(s, replacement)
                } else {
                    let mut out = String::new();
                    emoji::demojize_rust_into(s, false, p.emoji_name_policy, &mut out);
                    out
                }
            }
            Step::StripAccents => transliterate::strip_accents(s),
            Step::Transliterate => transliterate::transliterate_impl(
                s,
                p.lang.as_deref(),
                ErrorMode::Ignore,
                "",
                p.strict_iso9,
                p.gost7034,
                false,
            )
            .into_owned(),
            Step::Confusables | Step::ConfusablesPost => {
                match p.normalize_form {
                    None => fold(s)?,
                    // The fixed point of the fold and then the pipeline's form.
                    Some(form) => {
                        let mut cur = s.to_owned();
                        let mut passes = 0;
                        loop {
                            let next = normalize::normalize(&fold(&cur)?, form);
                            if next == cur {
                                break cur;
                            }
                            passes += 1;
                            assert!(passes < 64, "the oracle's fold did not settle on {s:?}");
                            cur = next;
                        }
                    }
                }
            }
            Step::FoldCase | Step::FoldCasePost => case_fold::fold_case_impl(s),
            Step::StripControl => whitespace::strip_control_chars(s),
            Step::StripZeroWidth => whitespace::strip_zero_width_chars(s),
            Step::StripPua => crate::invisibles::strip_pua(s),
            Step::CollapseWs => whitespace::collapse_whitespace(s),
        })
    }

    /// Independent oracle: apply each active step through [`oracle_step`] (the pre-#236-item-7
    /// strategy, a fresh `String` per step), used to prove the double-buffered `process()`
    /// produces byte-identical output. Adds to `changed` each step that changed its input.
    fn process_via_returning_fns(
        p: &Pipeline,
        text: &str,
        changed: &mut PipelineSteps,
    ) -> Result<String, ErrorRepr> {
        let mut s = text.to_owned();
        for &step in STEP_ORDER {
            if !p.steps.contains(step.flag()) {
                continue;
            }
            let next = oracle_step(p, step, &s)?;
            if next != s {
                *changed |= step.flag();
            }
            s = next;
        }
        Ok(s)
    }

    #[test]
    fn double_buffer_process_matches_returning_fns() {
        // #236 item 7: the ping-pong double-buffer `process()` must be
        // byte-identical to applying each step's returning function in order.
        let inputs = [
            "",
            "hello world",
            "Héllo  WÖRLD",
            "café ☕ résumé 👨‍👩‍👧‍👦",
            "Ｆｕｌｌｗｉｄｔｈ ＡＢＣ",
            "a\u{0301}\u{0301}\u{0301}\u{0301}b zalgo",
            "x\u{202e}rtl\u{202c}y",
            "Привет, мир! Москва",
            "北京 Beijing 2008",
            "  leading and   trailing  ",
            "a\u{0000}\u{200b}\u{feff}b",
            "\u{0410}pple \u{0405}cam", // Cyrillic homoglyphs
            // The steps and readings the twelve above do not reach.
            "aX\u{8}b c\u{7F}d",           // resolve_deletions: BS and DEL
            "abc\rX",                      // resolve_deletions with `cr`
            "a\u{FE01}b \u{2122}\u{FE0F}", // strip_invisible_marks
            "a\u{034F}\u{0301}",           // normalize again, once the joiner is gone
            "#\u{0}\u{FE0F}",              // the marks step reads its base past a later strip
            "1\u{0}\u{FE0F}\u{20E3}",      // and `demojize` reads a keycap past one
            "x\u{E0041}\u{E0042}y",        // strip_plane14
            "p\u{E000}q\u{F0000}",         // strip_pua
            "\u{DE}orn",                   // the confusable fold after the case fold
            "\u{13F8}",                    // and the case fold after that
            "film\u{2019}s \u{1F600}",     // demojize leaves the apostrophe to the fold
            "\u{A5}\u{300} \u{A2}\u{338}", // the fold iterates with the form
            "g\u{A66}ogle",                // a digit row, for the policy
        ];

        let mut all = pipeline(PipelineSteps::all(), Some(Form::Nfkc));
        all.lang = Some("ru".to_owned());
        all.zalgo_max_marks = Some(0);

        // Transliteration romanizes everything after it, which leaves the confusable folds
        // and the PUA strip nothing to do; this list runs them on what it would consume.
        let mut untransliterated = pipeline(
            PipelineSteps::all() & !PipelineSteps::TRANSLITERATE,
            Some(Form::Nfkc),
        );
        untransliterated.zalgo_max_marks = Some(0);

        // And without the two steps that take every mark, so what the marks step and the
        // second normalization do to a mark reaches the output.
        let marked = pipeline(
            PipelineSteps::all()
                - PipelineSteps::TRANSLITERATE
                - PipelineSteps::STRIP_ZALGO
                - PipelineSteps::STRIP_ACCENTS,
            Some(Form::Nfc),
        );

        let mut disarm = pipeline(
            PipelineSteps::NORMALIZE
                | PipelineSteps::TRANSLITERATE
                | PipelineSteps::STRIP_ACCENTS
                | PipelineSteps::FOLD_CASE
                | PipelineSteps::COLLAPSE_WS,
            Some(Form::Nfkc),
        );
        disarm.lang = Some("ru".to_owned());

        let security = pipeline(
            PipelineSteps::NORMALIZE
                | PipelineSteps::CONFUSABLES
                | PipelineSteps::STRIP_BIDI
                | PipelineSteps::COLLAPSE_WS,
            Some(Form::Nfkc),
        );

        // The single-pass fold, with no form to iterate against, under the other policy.
        let unnormalized = pipeline(
            PipelineSteps::CONFUSABLES
                | PipelineSteps::FOLD_CASE
                | PipelineSteps::CONFUSABLES_POST
                | PipelineSteps::FOLD_CASE_POST,
            None,
        )
        .with_digit_policy(confusables::DigitPolicy::Tr39)
        .unwrap();

        let mut terminal = pipeline(
            PipelineSteps::RESOLVE_DELETIONS | PipelineSteps::STRIP_CONTROL,
            None,
        );
        terminal.resolve_cr = true;

        let replace = Pipeline {
            demojize_replacement: Some("<emoji>".to_owned()),
            ..pipeline(PipelineSteps::DEMOJIZE | PipelineSteps::STRIP_CONTROL, None)
        };

        let empty = pipeline(PipelineSteps::empty(), None);

        // Each step on its own, so a step a later one masks is still compared.
        let single = STEP_ORDER.iter().map(|step| {
            let mut p = pipeline(step.flag(), Some(Form::Nfc));
            p.zalgo_max_marks = Some(0);
            p
        });

        let mut changed = PipelineSteps::empty();
        for p in [
            all,
            untransliterated,
            marked,
            disarm,
            security,
            unnormalized,
            terminal,
            replace,
            empty,
        ]
        .into_iter()
        .chain(single)
        {
            for input in inputs {
                assert_eq!(
                    p.process(input).unwrap(),
                    process_via_returning_fns(&p, input, &mut changed).unwrap(),
                    "double-buffer output diverged for steps={:?} input={input:?}",
                    p.steps
                );
            }
        }
        // Every step changed at least one input, so no branch is compared only on text it
        // passes through.
        assert_eq!(
            changed,
            PipelineSteps::all(),
            "no input changes {:?}",
            PipelineSteps::all() - changed
        );
    }

    #[test]
    fn report_order_equals_execution_order() {
        // steps() must report in the same order process() runs. With every step
        // enabled, the reported names must equal STEP_ORDER's names in order —
        // both derive from the one list, so this pins that they keep doing so.
        let mut p = pipeline(PipelineSteps::all(), Some(Form::Nfkc));
        // strict_iso9/gost7034 are mutually exclusive and unrelated to ordering.
        p.lang = Some("ru".to_owned());
        let reported: Vec<String> = p.steps().into_iter().map(|(name, _)| name).collect();
        let expected: Vec<String> = STEP_ORDER
            .iter()
            .map(|step| step.name().to_owned())
            .collect();
        assert_eq!(reported, expected);
    }

    #[test]
    fn whitespace_tail_strip_control_zero_width_collapse() {
        // The three-pass strip_control → strip_zero_width → collapse tail:
        // non-whitespace controls + zero-width are deleted, then whitespace folds.
        // #433: CR is now *folded* (a\rb → a b), not deleted (was a\rb → ab).
        let tail = PipelineSteps::STRIP_CONTROL
            | PipelineSteps::STRIP_ZERO_WIDTH
            | PipelineSteps::COLLAPSE_WS;
        let p = pipeline(tail, None);
        for (input, expected) in [
            ("a\nb", "a b"),
            ("a\t\tb", "a b"),
            ("a\u{0000}\nb", "a b"), // NUL deleted, LF folded
            ("a \u{200b} b", "a b"), // ZWSP deleted
            ("a\n\n  b\tc", "a b c"),
            ("  lead\u{0000}ing \u{200d} trail  ", "leading trail"),
            ("\u{feff}bom\rcr", "bom cr"), // BOM deleted; CR folds (#433), not deleted
        ] {
            assert_eq!(p.process(input).unwrap(), expected, "tail for {input:?}");
        }
    }

    // ── Unit tests: individual steps ─────────────────────────────────

    #[test]
    fn test_pipeline_empty_passthrough() {
        let p = pipeline(PipelineSteps::empty(), None);
        assert_eq!(p.process("hello world").unwrap(), "hello world");
        assert_eq!(p.process("").unwrap(), "");
        assert_eq!(p.process("café ☕").unwrap(), "café ☕");
        // Empty pipeline preserves control chars and zero-width
        assert_eq!(p.process("a\x00b").unwrap(), "a\x00b");
        assert_eq!(p.process("a\u{200B}b").unwrap(), "a\u{200B}b");
    }

    #[test]
    fn test_pipeline_normalize_only() {
        let p = pipeline(PipelineSteps::NORMALIZE, Some(Form::Nfc));
        // NFD e + combining accent → NFC é
        let result = p.process("caf\u{0065}\u{0301}").unwrap();
        assert_eq!(result, "caf\u{00e9}");
    }

    #[test]
    fn test_pipeline_transliterate_only() {
        let p = pipeline(PipelineSteps::TRANSLITERATE, None);
        let result = p.process("café").unwrap();
        assert!(result.is_ascii(), "expected ASCII, got: {result:?}");
    }

    #[test]
    fn test_pipeline_fold_case_only() {
        let p = pipeline(PipelineSteps::FOLD_CASE, None);
        assert_eq!(p.process("HELLO").unwrap(), "hello");
        assert_eq!(p.process("Straße").unwrap(), "strasse");
    }

    #[test]
    fn test_pipeline_strip_accents_only() {
        let p = pipeline(PipelineSteps::STRIP_ACCENTS, None);
        assert_eq!(p.process("café").unwrap(), "cafe");
        assert_eq!(p.process("naïve").unwrap(), "naive");
    }

    #[test]
    fn test_pipeline_collapse_ws_only() {
        // collapse_whitespace without strip_control/strip_zero_width
        let p = pipeline(PipelineSteps::COLLAPSE_WS, None);
        assert_eq!(p.process("  hello   world  ").unwrap(), "hello world");
    }

    #[test]
    fn test_pipeline_collapse_ws_with_strip_control() {
        let p = pipeline(
            PipelineSteps::COLLAPSE_WS | PipelineSteps::STRIP_CONTROL,
            None,
        );
        assert_eq!(p.process("hello\x00world").unwrap(), "helloworld");
    }

    #[test]
    fn test_pipeline_collapse_ws_with_strip_zero_width() {
        let p = pipeline(
            PipelineSteps::COLLAPSE_WS | PipelineSteps::STRIP_ZERO_WIDTH,
            None,
        );
        assert_eq!(p.process("hello\u{200B}world").unwrap(), "helloworld");
    }

    #[test]
    fn test_pipeline_strip_control_standalone() {
        // strip_control without collapse_whitespace — independent operation
        let p = pipeline(PipelineSteps::STRIP_CONTROL, None);
        assert_eq!(p.process("hello\x00world").unwrap(), "helloworld");
        // Whitespace is NOT collapsed
        assert_eq!(p.process("hello   world").unwrap(), "hello   world");
        // Newline and tab are preserved
        assert_eq!(p.process("hello\nworld").unwrap(), "hello\nworld");
        assert_eq!(p.process("hello\tworld").unwrap(), "hello\tworld");
    }

    #[test]
    fn test_pipeline_strip_zero_width_standalone() {
        // strip_zero_width without collapse_whitespace — independent operation
        let p = pipeline(PipelineSteps::STRIP_ZERO_WIDTH, None);
        assert_eq!(p.process("hello\u{200B}world").unwrap(), "helloworld");
        // Whitespace is NOT collapsed
        assert_eq!(p.process("hello   world").unwrap(), "hello   world");
    }

    #[test]
    fn test_pipeline_confusables_only() {
        let p = pipeline(PipelineSteps::CONFUSABLES, None);
        // Cyrillic а (U+0430) → Latin a
        let result = p.process("\u{0430}bc").unwrap();
        assert_eq!(result, "abc");
    }

    #[test]
    fn test_pipeline_demojize_only() {
        let p = pipeline(PipelineSteps::DEMOJIZE, None);
        let result = p.process("Hello 😀").unwrap();
        assert!(
            result.contains("grinning face"),
            "expected emoji name, got: {result:?}"
        );
    }

    #[test]
    fn test_pipeline_strip_bidi_only() {
        let p = pipeline(PipelineSteps::STRIP_BIDI, None);
        // U+202E (Right-to-Left Override) is removed
        let result = p.process("ad\u{202E}min").unwrap();
        assert!(
            !result.contains('\u{202E}'),
            "bidi not stripped: {result:?}"
        );
        assert_eq!(result, "admin");
    }

    #[test]
    fn test_pipeline_strip_zalgo_only() {
        // max_marks 0 strips all stacked combining marks
        let mut p = pipeline(PipelineSteps::STRIP_ZALGO, None);
        p.zalgo_max_marks = Some(0);
        // "a" + 4 stacked combining acute accents
        let input = "a\u{0301}\u{0301}\u{0301}\u{0301}b";
        let result = p.process(input).unwrap();
        assert!(
            result
                .chars()
                .all(|c| !unicode_normalization::char::is_combining_mark(c)),
            "combining marks not stripped: {result:?}"
        );
        assert_eq!(result, "ab");
    }

    #[test]
    fn test_pipeline_strip_zalgo_and_bidi_steps_report() {
        let mut p = pipeline(PipelineSteps::STRIP_ZALGO | PipelineSteps::STRIP_BIDI, None);
        p.zalgo_max_marks = Some(0);
        let steps = p.steps();
        assert_eq!(
            steps,
            vec![
                ("strip_zalgo".to_owned(), Some("0".to_owned())),
                ("strip_bidi".to_owned(), None),
            ]
        );
    }

    // ── Step ordering verification ───────────────────────────────────

    #[test]
    fn test_pipeline_all_steps_ordering() {
        let p = pipeline(PipelineSteps::all(), Some(Form::Nfkc));
        // ﬁ (Latin ligature fi) → NFKC → fi → ... → fi
        let result = p.process("\u{FB01}").unwrap();
        assert_eq!(result, "fi");
    }

    #[test]
    fn test_pipeline_steps_list_matches_execution_order() {
        let p = pipeline(PipelineSteps::all(), Some(Form::Nfc));
        let step_names: Vec<String> = p.steps().iter().map(|(name, _)| name.clone()).collect();
        assert_eq!(
            step_names,
            vec![
                // First, and before `normalize`: the renderer saw the code points as
                // written, so NFKC would change what the preceding cell is (#937).
                "resolve_deletions",
                "normalize",
                "strip_invisible_marks",
                "normalize",
                "strip_zalgo",
                "strip_bidi",
                "strip_plane14",
                "demojize",
                "strip_accents",
                "transliterate",
                "confusables",
                "fold_case",
                // `CONFUSABLES_POST`: the fold again, after the case fold.
                "confusables",
                "fold_case",
                "strip_control",
                "strip_zero_width",
                "strip_pua",
                "collapse_whitespace",
            ]
        );
    }

    #[test]
    fn test_pipeline_steps_without_strip() {
        // When collapse_whitespace is set but strip_control/strip_zero_width are not
        let p = pipeline(PipelineSteps::FOLD_CASE | PipelineSteps::COLLAPSE_WS, None);
        let step_names: Vec<String> = p.steps().iter().map(|(name, _)| name.clone()).collect();
        assert_eq!(step_names, vec!["fold_case", "collapse_whitespace"]);
    }

    #[test]
    fn test_pipeline_repr_format() {
        let p = pipeline(
            PipelineSteps::NORMALIZE | PipelineSteps::FOLD_CASE,
            Some(Form::Nfc),
        );
        let repr = p.repr();
        assert!(repr.starts_with("TextPipeline("), "repr: {repr:?}");
        assert!(repr.contains("normalize"), "repr: {repr:?}");
        assert!(repr.contains("fold_case"), "repr: {repr:?}");
    }

    // ── Constructor tests ────────────────────────────────────────────

    /// Every step off. A test names the fields it turns on; the construction sites in
    /// the crate write the whole struct.
    const OFF: PipelineConfig<'static> = PipelineConfig {
        normalize: None,
        transliterate: false,
        lang: None,
        strict_iso9: false,
        gost7034: false,
        confusables: false,
        strip_accents: false,
        fold_case: false,
        collapse_whitespace: false,
        strip_control: None,
        strip_zero_width: None,
        demojize: false,
        demojize_replacement: None,
        strip_bidi: false,
        strip_zalgo: None,
        strip_pua: false,
        strip_plane14: false,
        strip_invisible_marks: false,
        resolve_deletions: false,
        resolve_cr: false,
    };

    #[test]
    fn test_constructor_collapse_ws_implies_strip() {
        // collapse_whitespace=True with default strip_control/strip_zero_width (None)
        // should auto-enable both strip flags
        let p = Pipeline::new(PipelineConfig {
            collapse_whitespace: true,
            ..OFF
        })
        .unwrap();
        assert!(p.steps.contains(PipelineSteps::COLLAPSE_WS));
        assert!(p.steps.contains(PipelineSteps::STRIP_CONTROL));
        assert!(p.steps.contains(PipelineSteps::STRIP_ZERO_WIDTH));
    }

    #[test]
    fn test_constructor_collapse_ws_with_explicit_false() {
        // collapse_whitespace=True but strip_control=False explicitly
        let p = Pipeline::new(PipelineConfig {
            collapse_whitespace: true,
            strip_control: Some(false),
            strip_zero_width: Some(false),
            ..OFF
        })
        .unwrap();
        assert!(p.steps.contains(PipelineSteps::COLLAPSE_WS));
        assert!(!p.steps.contains(PipelineSteps::STRIP_CONTROL));
        assert!(!p.steps.contains(PipelineSteps::STRIP_ZERO_WIDTH));
    }

    #[test]
    fn test_constructor_standalone_strip_control() {
        // strip_control=True without collapse_whitespace
        let p = Pipeline::new(PipelineConfig {
            strip_control: Some(true),
            ..OFF
        })
        .unwrap();
        assert!(!p.steps.contains(PipelineSteps::COLLAPSE_WS));
        assert!(p.steps.contains(PipelineSteps::STRIP_CONTROL));
        assert!(!p.steps.contains(PipelineSteps::STRIP_ZERO_WIDTH));
    }

    #[test]
    fn test_constructor_empty() {
        let p = Pipeline::new(OFF).unwrap();
        assert!(p.steps.is_empty());
    }

    #[test]
    fn test_constructor_invalid_norm_form() {
        // The form is parsed at the boundary, with the error that names `normalize`.
        assert!(matches!(
            parse_normalize_form("BOGUS"),
            Err(ErrorRepr::InvalidPipelineNormForm { .. })
        ));
        for form in Form::ALL {
            assert_eq!(parse_normalize_form(form.as_token()).ok(), Some(form));
        }
    }

    #[test]
    fn test_constructor_mutually_exclusive_schemes() {
        let res = Pipeline::new(PipelineConfig {
            normalize: Some(Form::Nfkc),
            transliterate: true,
            strict_iso9: true,
            gost7034: true,
            ..OFF
        });
        assert!(matches!(res, Err(ErrorRepr::MutuallyExclusivePipeline)));
    }

    // ── Profiles ─────────────────────────────────────────────────────

    #[test]
    fn profile_names_are_sorted_and_match_specs() {
        let names = profile_names();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted, "profile_names must be sorted");
        // Every listed name resolves to a buildable pipeline.
        for name in &names {
            assert!(
                get_pipeline(name).unwrap().is_some(),
                "profile {name:?} did not build"
            );
        }
    }

    #[test]
    fn unknown_profile_is_none() {
        assert!(get_pipeline("does_not_exist").unwrap().is_none());
    }

    fn profile(name: &str) -> Pipeline {
        get_pipeline(name).unwrap().unwrap()
    }

    /// Findings 3 and 4 of the Lean model in `formal/lean/Presets`, one witness per cause.
    ///
    /// 3: the mark strips run before the fold and before `strip_pua`, so a negation overlay
    /// kept on a symbol base survived onto the letter the fold made of it, or onto nothing.
    /// 4: a character stripped after `normalize` separated two characters that compose.
    #[test]
    fn profiles_are_fixed_points_on_the_lean_witnesses() {
        let expected = [
            ("llm_guardrail", "\u{A2}\u{338}", "c"),
            ("llm_guardrail", "\u{222A}\u{338}", "u"),
            ("llm_guardrail", "\u{2200}\u{20D2}", "a"),
            ("llm_guardrail", "\u{E000}\u{338}", ""),
            ("ml_corpus_normalize", "\u{E000}\u{338}", ""),
            ("ml_corpus_normalize", "\u{F0000}\u{20D2}", ""),
            ("llm_guardrail", "\u{1100}\u{200B}\u{1161}", "\u{AC00}"),
            ("ml_corpus_normalize", "\u{1100}\u{0}\u{1161}", "\u{AC00}"),
            (
                "normalize_web_input",
                "\u{1100}\u{200B}\u{1161}",
                "\u{AC00}",
            ),
            ("normalize_web_input", "e\u{8}\u{301}", "\u{E9}"),
            ("normalize_web_input", "c\u{0}\u{327}", "c"),
            ("normalize_web_input", "I\u{E000}\u{301}", "\u{CD}"),
            ("normalize_web_input", "a\u{200B}\u{300}", "\u{E0}"),
        ];
        for (name, input, key) in expected {
            let p = profile(name);
            let once = p.process(input).unwrap();
            assert_eq!(once, key, "{name}({input:?})");
            assert_eq!(p.process(&once).unwrap(), once, "{name}({input:?})");
        }
        // And every witness through every profile, as a fixed point.
        for name in PROFILE_NAMES {
            let p = profile(name);
            for (_, input, _) in expected {
                let once = p.process(input).unwrap();
                assert_eq!(p.process(&once).unwrap(), once, "{name}({input:?})");
            }
        }
    }

    /// Only the named profiles iterate. A hand-built pipeline runs its steps once: the
    /// caller composed it, and a `demojize` replacement that is itself two emoji would
    /// otherwise double on every pass.
    #[test]
    fn a_hand_built_pipeline_runs_once() {
        let spec = profile_spec("llm_guardrail").unwrap();
        let mut once = spec.build().unwrap();
        once.fixed_point = false;
        assert_eq!(once.process("\u{A2}\u{338}").unwrap(), "c\u{338}");
        assert_eq!(
            profile("llm_guardrail").process("\u{A2}\u{338}").unwrap(),
            "c"
        );

        let replace = Pipeline::new(PipelineConfig {
            demojize_replacement: Some("\u{1F600}\u{1F600}"),
            ..OFF
        })
        .unwrap();
        assert_eq!(replace.process("\u{1F600}").unwrap(), "\u{1F600}\u{1F600}");
    }

    /// A profile and the same steps run once report the same `steps`, so `repr` is where
    /// the iteration shows: the profile's wraps the step list in `fixed_point(...)`, and
    /// the hand-built one's does not.
    #[test]
    fn a_profile_repr_shows_that_it_iterates() {
        for name in PROFILE_NAMES {
            let named = profile(name);
            let mut once = named.clone();
            once.fixed_point = false;
            assert_eq!(named.steps(), once.steps(), "{name}");
            let once_repr = once.repr();
            assert!(!once_repr.contains("fixed_point"), "{name}: {once_repr}");
            let inner = once_repr
                .strip_prefix("TextPipeline(")
                .and_then(|s| s.strip_suffix(')'))
                .unwrap();
            assert_eq!(
                named.repr(),
                format!("TextPipeline(fixed_point({inner}))"),
                "{name}"
            );
        }
    }

    /// Text a profile leaves unchanged costs one pass and comes back as it went in.
    #[test]
    fn an_unchanged_input_is_not_iterated() {
        for name in PROFILE_NAMES {
            assert_eq!(profile(name).process("abc").unwrap(), "abc", "{name}");
        }
    }

    // ── Edge cases ───────────────────────────────────────────────────

    #[test]
    fn test_pipeline_all_steps_empty_input() {
        let p = pipeline(PipelineSteps::all(), Some(Form::Nfc));
        assert_eq!(p.process("").unwrap(), "");
    }

    #[test]
    fn test_pipeline_all_steps_ascii_input() {
        let p = pipeline(PipelineSteps::all(), Some(Form::Nfc));
        assert_eq!(p.process("hello").unwrap(), "hello");
    }

    // ── Property-based tests ─────────────────────────────────────────

    mod proptest_properties {
        use super::*;
        use proptest::prelude::*;

        fn all_steps_pipeline() -> Pipeline {
            let mut p = pipeline(PipelineSteps::all(), Some(Form::Nfkc));
            p.zalgo_max_marks = Some(0);
            p
        }

        /// Every step but `CONFUSABLES` — used for idempotency testing. The fold still
        /// runs, as `CONFUSABLES_POST` after the case fold. This list is held to one pass
        /// (`pipeline_all_steps_idempotent`) and the full list to two
        /// (`pipeline_all_steps_stabilises`).
        fn idempotent_steps_pipeline() -> Pipeline {
            let mut p = pipeline(
                PipelineSteps::all() & !PipelineSteps::CONFUSABLES,
                Some(Form::Nfkc),
            );
            p.zalgo_max_marks = Some(0);
            p
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(1000))]

            /// The full pipeline must never panic on any valid Unicode string.
            #[test]
            fn pipeline_all_steps_never_panics(s in "\\PC*") {
                let p = all_steps_pipeline();
                let result = p.process(&s);
                prop_assert!(result.is_ok(), "pipeline panicked on: {:?}", s);
            }

            /// Output of all-steps pipeline is always valid ASCII (since
            /// transliterate with Ignore mode is included, which drops non-ASCII).
            #[test]
            fn pipeline_all_steps_produces_ascii(s in "\\PC*") {
                let p = all_steps_pipeline();
                let result = p.process(&s).unwrap();
                prop_assert!(
                    result.is_ascii(),
                    "non-ASCII in all-steps pipeline output: {:?} → {:?}",
                    s, result
                );
            }

            /// Pipeline (without confusables) is idempotent: processing
            /// already-processed text gives the same result.
            #[test]
            fn pipeline_all_steps_idempotent(s in "\\PC*") {
                let p = idempotent_steps_pipeline();
                let once = p.process(&s).unwrap();
                let twice = p.process(&once).unwrap();
                prop_assert_eq!(&once, &twice,
                    "pipeline is not idempotent on: {:?}", s);
            }

            /// Full pipeline (including confusables) stabilises in two
            /// passes. A hand-built pipeline runs its steps once, and this
            /// holds the full list to two rather than one.
            #[test]
            fn pipeline_all_steps_stabilises(s in "\\PC*") {
                let p = all_steps_pipeline();
                let once = p.process(&s).unwrap();
                let twice = p.process(&once).unwrap();
                let thrice = p.process(&twice).unwrap();
                prop_assert_eq!(&twice, &thrice,
                    "pipeline does not stabilise on: {:?}", s);
            }

            /// Empty pipeline is a no-op — output equals input.
            #[test]
            fn pipeline_empty_is_identity(s in "\\PC*") {
                let p = pipeline(PipelineSteps::empty(), None);
                let result = p.process(&s).unwrap();
                prop_assert_eq!(&result, &s);
            }

            /// strip_control standalone is idempotent.
            #[test]
            fn strip_control_standalone_idempotent(s in "\\PC*") {
                let p = pipeline(PipelineSteps::STRIP_CONTROL, None);
                let once = p.process(&s).unwrap();
                let twice = p.process(&once).unwrap();
                prop_assert_eq!(&once, &twice);
            }

            /// strip_zero_width standalone is idempotent.
            #[test]
            fn strip_zero_width_standalone_idempotent(s in "\\PC*") {
                let p = pipeline(PipelineSteps::STRIP_ZERO_WIDTH, None);
                let once = p.process(&s).unwrap();
                let twice = p.process(&once).unwrap();
                prop_assert_eq!(&once, &twice);
            }
        }
    }
}
