//! Layer 2 (part of [`crate::api`]) — cross-script confusable folding, script /
//! reverse / hostname analysis, and filename / encoding / log-injection safety.

#![cfg_attr(
    not(test),
    deny(
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented
    )
)]

use crate::Error;
use std::borrow::Cow;

// ── Confusables (TR39) ──────────────────────────────────────────────────────

/// Target script for confusable folding (see [`normalize_confusables`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TargetScript {
    /// Fold confusables onto their Latin prototypes (the common case).
    Latin,
    /// Fold confusables onto their Cyrillic prototypes.
    Cyrillic,
    /// Fold confusables onto their Arabic prototypes.
    ///
    /// 948 of TR39's 1,007 strong-RTL sources fold to nothing under the Latin and
    /// Cyrillic targets, because generation drops an equivalence class entirely when no
    /// member belongs to the target script. This gives those classes somewhere to land.
    ///
    /// It does **not** reach an intra-Arabic pair such as `\u{6a9}` against `\u{643}`:
    /// both members are already in the target script, which the cross-script model
    /// cannot express.
    Arabic,
    /// Fold confusables onto their Hebrew prototypes. See [`Arabic`](Self::Arabic).
    Hebrew,
}

impl TargetScript {
    /// Every variant, in declaration order.
    ///
    /// `validate_target_script` matches on string literals rather than on this type, so
    /// the two lists can drift. Tests iterate this to hold them together.
    pub const ALL: &'static [TargetScript] = &[
        TargetScript::Latin,
        TargetScript::Cyrillic,
        TargetScript::Arabic,
        TargetScript::Hebrew,
    ];

    /// The accepted tokens, quoted and comma-joined, for the `InvalidTargetScript`
    /// message (#888).
    ///
    /// The message used to be the literal `"must be 'latin' or 'cyrillic'"`, and it
    /// stayed that way when #792 added Arabic and Hebrew — so it named two of the four
    /// values it accepts, and a caller who trusted it could not discover the two targets
    /// that cycle existed to add. The doc comment on [`TargetScript::ALL`] already warns
    /// that these lists drift; the error string was a third copy nobody had wired in.
    ///
    /// Derived here rather than written out, so a fifth target updates the message by
    /// construction.
    /// `pub(crate)`, not `pub`: its only caller is the `InvalidTargetScript` message in
    /// `src/error.rs`, and a formatting helper for an internal error does not need to be
    /// carried under semver forever (#891 review).
    #[must_use]
    pub(crate) fn accepted_tokens() -> String {
        Self::ALL
            .iter()
            .map(|s| format!("'{}'", s.as_str()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The canonical string token for this value: the lowercase token the underlying
    /// tables are keyed by, the inverse of its `FromStr`, and what `Display` prints.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            TargetScript::Latin => "latin",
            TargetScript::Cyrillic => "cyrillic",
            TargetScript::Arabic => "arabic",
            TargetScript::Hebrew => "hebrew",
        }
    }
}

impl std::fmt::Display for TargetScript {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for TargetScript {
    type Err = Error;

    /// Parse `"latin"` / `"cyrillic"` / `"arabic"` / `"hebrew"`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "latin" => Ok(Self::Latin),
            "cyrillic" => Ok(Self::Cyrillic),
            "arabic" => Ok(Self::Arabic),
            "hebrew" => Ok(Self::Hebrew),
            _ => Err(Error::from(crate::ErrorRepr::InvalidTargetScript {
                got: s.to_owned(),
            })),
        }
    }
}

/// Replace Unicode confusable homoglyphs with their `target`-script prototypes
/// (TR39). A character with no mapping is not replaced.
///
/// Each base + combining-mark cluster is canonically composed at lookup, so the fold is
/// invariant to the input's normal form — a decomposed homoglyph (`і` + combining
/// diaeresis) folds the same as its composed `ї`, instead of leaving the mark and letting
/// an attacker evade the fold by decomposing.
/// It is not a whole-string NFC: a singleton with no mark after it, such as U+2126 OHM
/// SIGN, is looked up as written. A cluster also takes in the one starter that composes
/// with the character before it, U+16D67 (Kirat Rai, Unicode 16); until the Lean model
/// in `formal/lean/Confusables` found it, U+16D68 and its NFD folded differently.
///
/// **So the output is composed cluster by cluster, and it is not NFC.** A cluster comes
/// back composed whether or not anything in it folds, which means text the fold leaves
/// alone can still change: a decomposed `e` + U+0301 comes back as U+00E9, and U+05E9
/// U+05C2 (shin and sin dot) as U+FB2B, a composition-excluded form NFC never produces.
/// Normalize the result if you need NFC.
///
/// ```
/// use disarm::api::{normalize_confusables, TargetScript};
///
/// assert_eq!(normalize_confusables("\u{5E9}\u{5C2}", TargetScript::Latin)?, "\u{FB2B}");
/// assert_eq!(normalize_confusables("e\u{301}", TargetScript::Latin)?, "\u{E9}");
/// // A singleton stays as written, where NFC would give U+00C5.
/// assert_eq!(normalize_confusables("\u{212B}", TargetScript::Latin)?, "\u{212B}");
/// # Ok::<(), disarm::Error>(())
/// ```
///
/// The fold iterates to a fixed point, so the result is idempotent —
/// `f(f(x)) == f(x)` — and complete: [`is_confusable`] is always false for the output.
/// One pass is not enough, because folding and canonical composition expose work for
/// each other in both directions (`¥`+◌̀ → `Y`+◌̀ → `Ỳ`, and `Ҫ`+◌̧ → `Ç` → `C`).
/// Completeness is what makes the result usable as a comparison skeleton.
/// It holds here and under [`DigitPolicy::Tr39`]. Under [`DigitPolicy::Preserve`] it
/// does not, by design: that policy keeps the digit rows, and `is_confusable`,
/// which takes no policy, still flags them.
///
/// Returns `Cow::Borrowed` when nothing in the input could compose (no combining mark,
/// conjoining Hangul leading consonant or U+16D67) and nothing folds, which allocates
/// nothing, and `Cow::Owned` otherwise, even when the owned string equals the input.
/// Being NFC is not the test: `"x\u{0301}"` is NFC and comes back owned, and U+2126
/// is not NFC and comes back borrowed.
///
/// # Errors
///
/// [`ErrorKind::ResourceLimit`](crate::ErrorKind::ResourceLimit), with code
/// `fold_did_not_converge`, if the fold is still changing when its pass budget runs out.
/// No known input does that. The text it had reached is not returned, because
/// [`is_confusable`] could still flag it.
pub fn normalize_confusables(text: &str, target: TargetScript) -> Result<Cow<'_, str>, Error> {
    NormalizeConfusables::new().target(target).try_run(text)
}

/// Builder for the TR39 confusable fold, with the options [`normalize_confusables`]
/// leaves at their defaults: the [`TargetScript`] and the [`DigitPolicy`].
///
/// `new()` folds to [`TargetScript::Latin`] under [`DigitPolicy::Numeric`]. The fold is
/// the one [`normalize_confusables`] documents: cluster by cluster, to a fixed point,
/// borrowing when nothing changes.
///
/// ```
/// use disarm::api::{DigitPolicy, NormalizeConfusables, TargetScript};
///
/// // Devanagari zeros. Numeric keeps the number; tr39 makes the skeleton collide.
/// let spoof = "g\u{0966}\u{0966}gle";
/// assert_eq!(NormalizeConfusables::new().try_run(spoof)?, "g00gle");
/// let tr39 = NormalizeConfusables::new().digit_policy(DigitPolicy::Tr39);
/// assert_eq!(tr39.try_run(spoof)?, "google");
///
/// // Moscow, with a Latin `o`, folded onto Cyrillic.
/// let cyrillic = NormalizeConfusables::new().target(TargetScript::Cyrillic);
/// assert_eq!(
///     cyrillic.try_run("\u{43C}o\u{441}\u{43A}\u{432}\u{430}")?,
///     "\u{43C}\u{43E}\u{441}\u{43A}\u{432}\u{430}"
/// );
/// # Ok::<(), disarm::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NormalizeConfusables {
    target: TargetScript,
    digit_policy: DigitPolicy,
}

// `#[inline]` throughout, for the reason given at `FindConfusables`: a target that is a
// constant at the call site stays one.
impl Default for NormalizeConfusables {
    #[inline]
    fn default() -> Self {
        Self {
            target: TargetScript::Latin,
            digit_policy: DigitPolicy::Numeric,
        }
    }
}

impl NormalizeConfusables {
    /// A new builder: [`TargetScript::Latin`], [`DigitPolicy::Numeric`].
    #[must_use]
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// The script whose prototypes the fold writes.
    #[must_use]
    #[inline]
    pub fn target(mut self, target: TargetScript) -> Self {
        self.target = target;
        self
    }

    /// How the fold treats a non-Latin digit.
    #[must_use]
    #[inline]
    pub fn digit_policy(mut self, digit_policy: DigitPolicy) -> Self {
        self.digit_policy = digit_policy;
        self
    }

    /// Fold the confusables in `text`.
    ///
    /// # Errors
    ///
    /// As [`normalize_confusables`]: if the fold is still changing when its pass budget
    /// runs out, which no known input does.
    #[inline]
    pub fn try_run<'a>(&self, text: &'a str) -> Result<Cow<'a, str>, Error> {
        // The Layer-1 fn fails on an unsupported target or policy *string*, which neither
        // enum can produce, and on a fold that does not settle within its pass budget.
        //
        // The *fixed-point* form, not the single-pass `_cow`: folding and canonical
        // composition expose work for each other, so one pass can return output that
        // `is_confusable` still flags. It borrows on a no-op exactly as `_cow` does.
        crate::confusables::normalize_confusables_fixed_cow(
            text,
            self.target.as_str(),
            self.digit_policy.as_str(),
        )
        .map_err(Error::from)
    }
}

/// How the fold treats non-Latin **digits**.
///
/// disarm and upstream TR39 disagree on 47 rows, and both readings are defensible. The
/// divergence used to be fixed in the table with no way to select the other side, which
/// read as a defect to anyone scoring disarm against a TR39-derived benchmark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum DigitPolicy {
    /// A non-Latin digit folds to the ASCII **digit** — `०` → `0`. The default, and the
    /// right reading for prose: a Devanagari zero in running text is a zero, and turning
    /// it into a letter corrupts the number.
    #[default]
    Numeric,
    /// Upstream TR39's targets, which fold most of these digits to a Latin **letter** — `०` →
    /// `o`, `೦` → `O`, `١` → `l`. Correct for an identifier *skeleton*, whose only job is
    /// to make two confusable identifiers collide; it does not care whether the collision
    /// target reads sensibly. Select this when comparing against a TR39-derived benchmark.
    ///
    /// The override rows are generated from the Latin table and carry TR39's
    /// Latin-script targets, so this policy applies to [`TargetScript::Latin`] only;
    /// with any other target it is a no-op and the fold behaves exactly as
    /// [`DigitPolicy::Numeric`].
    Tr39,
    /// Leave the digit alone — `०` stays `०`, `٥` stays `٥`.
    ///
    /// The other two policies both *rewrite* a non-Latin numeral, and neither leaves the
    /// script intact: `Numeric` produces `२०२४` → `२0२४` and `Tr39` produces `२०२४` →
    /// `२o२४`. Both are mixed-script numerals, which is neither the original nor a clean
    /// fold. This is the third answer — decline to map the digit rows and fold everything
    /// else as usual.
    ///
    /// "The digit rows" are the rows whose target is a single ASCII digit, read from the
    /// bundled table itself rather than from a separate list, so the set cannot drift
    /// from the map it describes. Unlike [`DigitPolicy::Tr39`] this applies under every
    /// target script, because declining to fold is not a Latin-specific act.
    Preserve,
}

impl DigitPolicy {
    /// The canonical token (`"numeric"` / `"tr39"`) the bindings pass across the boundary.
    #[must_use]
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            DigitPolicy::Numeric => "numeric",
            DigitPolicy::Tr39 => "tr39",
            DigitPolicy::Preserve => "preserve",
        }
    }
}

/// The core's policy for an API value: a direct mapping, not a token round-trip.
impl From<DigitPolicy> for crate::confusables::DigitPolicy {
    fn from(policy: DigitPolicy) -> Self {
        match policy {
            DigitPolicy::Numeric => Self::Numeric,
            DigitPolicy::Tr39 => Self::Tr39,
            DigitPolicy::Preserve => Self::Preserve,
        }
    }
}

impl std::str::FromStr for DigitPolicy {
    type Err = Error;

    /// Parse `"numeric"` / `"tr39"` / `"preserve"`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "numeric" => Ok(Self::Numeric),
            "tr39" => Ok(Self::Tr39),
            "preserve" => Ok(Self::Preserve),
            _ => Err(Error::from(crate::ErrorRepr::InvalidDigitPolicy {
                got: s.to_owned(),
            })),
        }
    }
}

impl std::fmt::Display for DigitPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// [`normalize_confusables`] with an explicit [`DigitPolicy`]. Use
/// [`NormalizeConfusables`], which sets the policy with
/// [`digit_policy`](NormalizeConfusables::digit_policy).
///
/// # Errors
///
/// As [`normalize_confusables`]: if the fold is still changing when its pass budget runs
/// out, which no known input does.
#[deprecated(
    since = "0.22.0",
    note = "use `NormalizeConfusables::new().target(..).digit_policy(..).try_run(text)`; \
            this three-argument form is removed in 1.0"
)]
pub fn normalize_confusables_with(
    text: &str,
    target: TargetScript,
    digit_policy: DigitPolicy,
) -> Result<Cow<'_, str>, Error> {
    NormalizeConfusables::new()
        .target(target)
        .digit_policy(digit_policy)
        .try_run(text)
}

/// True if `text` contains any character confusable with a `target`-script
/// character (TR39).
///
/// Detection runs on the canonically recomposed (NFC) form, so it cannot be evaded by
/// decomposing the homoglyph (which would otherwise flip a composed `ç` from detected to
/// not-detected). Infallible: a [`TargetScript`] is always a supported script.
///
/// **ASCII punctuation, symbols and digits are never a detection.** The hebrew and arabic
/// tables fold some of them (`'` and `"` to Hebrew letters, `|` to Arabic alef, `%` to the
/// Arabic percent sign), and counting a TR39 source such as `"` once made this return
/// `true` for 588 of the 1,342 pure-ASCII lines of this repository's own prose.
/// ASCII **letters** are a detection wherever the target's table folds them. The latin
/// table folds none; the cyrillic, hebrew and arabic tables fold 44 between them, so
/// English text checked against one of those targets reports its look-alike letters.
///
/// ```
/// use disarm::api::{is_confusable, TargetScript};
///
/// // Moscow in Cyrillic, with a Latin `o`.
/// let moscow = "\u{43C}o\u{441}\u{43A}\u{432}\u{430}";
/// assert!(is_confusable(moscow, TargetScript::Cyrillic));
/// assert!(is_confusable("hello", TargetScript::Cyrillic));
/// assert!(!is_confusable("hello", TargetScript::Latin));
/// assert!(!is_confusable("say \"hi\" | grep", TargetScript::Hebrew));
/// ```
#[must_use]
pub fn is_confusable(text: &str, target: TargetScript) -> bool {
    crate::confusables::scan_is_confusable(text, target.as_str())
}

// ── Coverage introspection (#563) ────────────────────────────────────────────

/// An upstream confusable source the bundled table does not fold, located in the
/// input — an element of [`find_unmapped_confusables`].
///
/// Mirrors [`Untranslatable`](crate::api::Untranslatable), the transliteration
/// analogue, field for field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct UnmappedConfusable {
    /// The unmapped character.
    ///
    /// The input's own character at [`offset`](Self::offset). A base followed by combining
    /// marks is looked up as the character they compose to, so a decomposed spelling is
    /// judged as the precomposed one is; when that is what is reported, `ch` is the base as
    /// written, and the report covers the cluster that starts there.
    pub ch: char,
    /// Its byte offset in the input string.
    pub offset: usize,
}

/// Every confusable source in the bundled upstream `confusables.txt` that disarm's
/// `target` table does **not** fold, sorted by codepoint.
///
/// Read this as *exposure*, not as a score. The set is where an adaptive attacker
/// goes once the mapped sources stop working, which is why the number matters more
/// than a per-source coverage percentage measured on a static corpus.
///
/// Most of the set is out of scope rather than missing: a source that folds to a
/// non-Latin target has no business in the to-Latin table. Cross-reference
/// [`CONFUSABLES_VERSION`](crate::api::CONFUSABLES_VERSION) and `docs/provenance.md`
/// before reading a given codepoint as a defect.
///
/// The result is derived from the same PHF the fold uses, so it cannot drift from
/// the table's actual behaviour. Allocates on every call — it is an introspection
/// entry point, not a hot path; hoist it if you need it per-request.
///
/// # The set includes eight ASCII characters
/// For [`TargetScript::Latin`] the residue contains `"`, `%`, `0`, `1`, `I`, `` ` ``, `m`
/// and `|`. That is not a bug and not an oversight. TR39 is a *skeleton* transform: it
/// reduces `m` to `rn`, `I`, `1` and `|` to `l`, `0` to `O`, `"` to `''` and `` ` `` to
/// `'`, so those eight are sources in the upstream file. disarm's table does not apply
/// those rows, because folding a legitimate ASCII `m` to `rn` corrupts prose and folding
/// `"` to `''` breaks every JSON document; `skeleton_key` applies all of them but
/// `m` and `%`, the digits under the `tr39` policy.
///
/// The consequence is that a per-input scan over ordinary English **will** report the
/// letter `m` and any quotation. Nothing here filters it out: this API answers "what does the table not
/// fold", and a coverage report that quietly drops rows reads as coverage it does not
/// have. Filter on your own threat model at the call site.
#[must_use]
pub fn unmapped_confusables(target: TargetScript) -> Vec<char> {
    // A `TargetScript` value can never name an unsupported script, so the core's
    // validation has nothing to reject.
    crate::tables::unmapped_confusable_sources(target.as_str())
}

/// Scan `text` for characters upstream marks as confusable that disarm's `target`
/// table does not fold — the confusables analogue of
/// [`Transliterate::find_untranslatable`](crate::api::Transliterate::find_untranslatable).
///
/// Returns one [`UnmappedConfusable`] per occurrence, in order of appearance.
/// Composition runs exactly as it does in the fold, so a
/// *decomposed* homoglyph whose precomposed form is mapped counts as covered rather
/// than as a gap — otherwise the report would disagree with what
/// [`normalize_confusables`] actually does. Offsets anchor to the caller's `text`,
/// never to the composed intermediate.
///
/// This is what turns the global exposure set above into something answerable against
/// your own traffic.
///
/// ```
/// use disarm::api::{find_unmapped_confusables, normalize_confusables, TargetScript};
///
/// // Cyrillic а IS folded, so it is not a gap.
/// assert!(find_unmapped_confusables("p\u{0430}ypal", TargetScript::Latin).is_empty());
/// assert_eq!(normalize_confusables("p\u{0430}ypal", TargetScript::Latin)?, "paypal");
/// # Ok::<(), disarm::Error>(())
/// ```
#[must_use]
pub fn find_unmapped_confusables(text: &str, target: TargetScript) -> Vec<UnmappedConfusable> {
    crate::confusables::scan_unmapped(text, target.as_str())
        .into_iter()
        .map(|(ch, offset)| UnmappedConfusable { ch, offset })
        .collect()
}

/// One mapped confusable located by [`find_confusables`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct MappedConfusable {
    /// The confusable character as it appeared in the input.
    ///
    /// The input's own character at [`offset`](Self::offset). A base followed by combining
    /// marks is looked up as the character they compose to, so a decomposed spelling is
    /// judged as the precomposed one is; when that is what is reported, `ch` is the base as
    /// written, and the report covers the cluster that starts there.
    pub ch: char,
    /// Its byte offset in the input string.
    pub offset: usize,
    /// What the fold replaces it with — usually one character, sometimes more (`ﬁ`).
    /// For a decomposed homoglyph, what it replaces the composed character with: `ch`
    /// is U+0456 for `\u{456}\u{308}`, and `target` is the fold of U+0457.
    pub target: &'static str,
}

/// Every **mapped** confusable in `text`, with its offset and its fold target.
///
/// The mirror of [`find_unmapped_confusables`]: the two read the same table from opposite
/// sides. That one answers *"what would survive the fold?"* — exposure. This one answers
/// *"what did the fold change, and to what?"* — evidence.
///
/// [`is_confusable`] returns a bare `bool` and [`normalize_confusables`] returns the folded
/// string; neither says **where**. Diffing the two strings does not work either, because
/// the fold is not length-preserving.
///
/// ```
/// use disarm::api::{find_confusables, TargetScript};
///
/// let found = find_confusables("p\u{0251}ypal", TargetScript::Latin);
/// assert_eq!(found.len(), 1);
/// assert_eq!(found[0].ch, '\u{0251}');
/// assert_eq!(found[0].offset, 1);
/// assert_eq!(found[0].target, "a");
///
/// // Nothing folded: nothing to report.
/// assert!(find_confusables("paypal", TargetScript::Latin).is_empty());
/// ```
#[must_use]
pub fn find_confusables(text: &str, target: TargetScript) -> Vec<MappedConfusable> {
    crate::confusables::scan_mapped(text, target.as_str(), &[])
        .into_iter()
        .map(|(ch, offset, target)| MappedConfusable { ch, offset, target })
        .collect()
}

/// The Layer-1 scan as [`MappedConfusable`]s, for the plain function, the builder and the
/// deprecated form alike.
#[inline]
fn mapped_confusables(
    text: &str,
    target: TargetScript,
    allowed_scripts: &[&str],
) -> Result<Vec<MappedConfusable>, Error> {
    Ok(
        crate::confusables::find_confusables(text, target.as_str(), allowed_scripts)?
            .into_iter()
            .map(|(ch, offset, target)| MappedConfusable { ch, offset, target })
            .collect(),
    )
}

/// Builder for [`find_confusables`], with the scripts the caller considers legitimate.
///
/// ASCII punctuation, symbols and digits are never reported, and an ASCII letter is
/// reported only under a target whose table folds it, as [`is_confusable`] describes.
///
/// [`find_confusables`] asks *"could this character imitate a `target` letter"*, one
/// character at a time, with no reference to the string around it. That is the right
/// question for a registry of English brands and the wrong one for a service whose users
/// write Russian: `Москва` comes back as six findings out of six letters, and a caller
/// who gates registration on the result has built a registry that rejects its own users'
/// language.
///
/// [`allowed_scripts`](Self::allowed_scripts) is how the caller says what legitimate input
/// looks like. A character belonging to one of those scripts is not reported; everything
/// else still is.
///
/// ```
/// use disarm::api::{find_confusables, FindConfusables, TargetScript};
///
/// // Moscow, in Russian — six findings by default.
/// assert_eq!(find_confusables("Москва", TargetScript::Latin).len(), 6);
/// // ...and none once Cyrillic is declared legitimate.
/// let russian = FindConfusables::new().allowed_scripts(&["Cyrillic"]);
/// assert!(russian.try_run("Москва")?.is_empty());
///
/// // Not a blanket exemption: a Cyrillic `о` inside a Latin word is still a finding,
/// // because the caller declared Latin, not Cyrillic.
/// let english = FindConfusables::new().allowed_scripts(&["Latin"]);
/// assert_eq!(english.try_run("hell\u{043E}")?.len(), 1);
/// # Ok::<(), disarm::Error>(())
/// ```
///
/// **It cannot suppress a scriptless spoof, by construction.** `Common` and `Inherited`
/// are never allowed whatever the caller passes, and the characters that carry a spoof
/// without belonging to any script — `ℐ`, `Ⅰ`, `𝐈`, the mathematical alphanumerics —
/// resolve to `Common`. Declaring a script narrows the false positives without reopening
/// the whole-script substitutions this exists to catch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FindConfusables<'a> {
    target: TargetScript,
    allowed_scripts: &'a [&'a str],
}

// `#[inline]` on every step from `new()` to `try_run`. Under `opt-level = "z"` an
// un-inlined `default()` hands the target back through memory, the scan reads it at run
// time, and every target's table is linked: `scripts/wasm_size_probe.py` measured 289 KB
// for the builder against 234 KB for the function it replaces, and 234 KB with the hints.
impl Default for FindConfusables<'_> {
    #[inline]
    fn default() -> Self {
        Self {
            target: TargetScript::Latin,
            allowed_scripts: &[],
        }
    }
}

impl<'a> FindConfusables<'a> {
    /// A new builder: [`TargetScript::Latin`], no script allowed.
    #[must_use]
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// The script whose letters a reported character could imitate.
    #[must_use]
    #[inline]
    pub fn target(mut self, target: TargetScript) -> Self {
        self.target = target;
        self
    }

    /// The scripts whose characters are not reported, replacing any set before. The builder
    /// borrows the list, so it is `Copy` and allocates nothing. Names are
    /// the ones [`crate::api::detect_scripts`] returns (`"Cyrillic"`), matched
    /// case-insensitively, so the lowercase spelling a [`TargetScript`] prints also works.
    /// Checked when the builder runs.
    #[must_use]
    #[inline]
    pub fn allowed_scripts(mut self, scripts: &'a [&'a str]) -> Self {
        self.allowed_scripts = scripts;
        self
    }

    /// Every mapped confusable in `text` that is not in an allowed script, with its
    /// offset and its fold target, in order of appearance.
    ///
    /// # Errors
    ///
    /// [`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument), with code
    /// `unknown_script`, naming the first allowed script that is not a known script.
    #[inline]
    pub fn try_run(&self, text: &str) -> Result<Vec<MappedConfusable>, Error> {
        mapped_confusables(text, self.target, self.allowed_scripts)
    }
}

/// [`find_confusables`], with the scripts the caller considers legitimate. Use
/// [`FindConfusables`], which sets them with
/// [`allowed_scripts`](FindConfusables::allowed_scripts).
///
/// # Errors
///
/// [`Error`] naming the first entry of `allowed_scripts` that is not a known script.
#[deprecated(
    since = "0.22.0",
    note = "use `FindConfusables::new().target(..).allowed_scripts(..).try_run(text)`; \
            this three-argument form is removed in 1.0"
)]
pub fn find_confusables_with(
    text: &str,
    target: TargetScript,
    allowed_scripts: &[&str],
) -> Result<Vec<MappedConfusable>, Error> {
    FindConfusables::new()
        .target(target)
        .allowed_scripts(allowed_scripts)
        .try_run(text)
}

// ── Reverse transliteration (romanized Latin → native script) ────────────────

/// Language for [`reverse_transliterate`] — the scripts disarm ships reverse
/// tables for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReverseLang {
    /// Greek (`el`).
    Greek,
    /// Russian (`ru`).
    Russian,
    /// Ukrainian (`uk`).
    Ukrainian,
}

impl ReverseLang {
    /// The canonical language-code token (the inverse of its `FromStr`, and what
    /// `Display` prints): `"el"` / `"ru"` / `"uk"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ReverseLang::Greek => "el",
            ReverseLang::Russian => "ru",
            ReverseLang::Ukrainian => "uk",
        }
    }
}

impl std::fmt::Display for ReverseLang {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for ReverseLang {
    type Err = Error;

    /// Parse `"el"` / `"ru"` / `"uk"`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "el" => Ok(Self::Greek),
            "ru" => Ok(Self::Russian),
            "uk" => Ok(Self::Ukrainian),
            _ => Err(Error::from(crate::ErrorRepr::InvalidReverseLang {
                got: s.to_owned(),
            })),
        }
    }
}

/// Convert romanized Latin `text` back to its native script with greedy
/// longest-match scanning (digraphs/trigraphs like `shch` → щ); unmatched
/// characters pass through.
///
/// Infallible: a [`ReverseLang`] always has a reverse table.
#[must_use]
pub fn reverse_transliterate(text: &str, lang: ReverseLang) -> String {
    crate::reverse::reverse_transliterate_impl(text, lang.as_str())
}

/// The languages that support [`reverse_transliterate`], as lowercase codes.
#[must_use]
pub fn reverse_langs() -> Vec<String> {
    crate::reverse::reverse_langs()
}

// ── Script detection ─────────────────────────────────────────────────────────

/// Unicode scripts present in `text`, in order of first appearance (Common /
/// Inherited excluded). Names are stable UCD script identifiers (e.g. `"Latin"`).
///
/// The script is the UCD `Script` property (UAX #24), within the curated set of scripts
/// the crate resolves. A code point the UCD calls Common is Common here even when it sits
/// in a script's block: the byte order mark `U+FEFF`, the Arabic comma `U+060C`, the
/// Devanagari danda `U+0964` and `U+00D7` MULTIPLICATION SIGN are not reported.
///
/// ```
/// use disarm::api::detect_scripts;
///
/// assert_eq!(detect_scripts("\u{FEFF}hello"), vec!["Latin"]);
/// assert_eq!(detect_scripts("\u{3105}"), vec!["Bopomofo"]);
/// ```
#[must_use]
pub fn detect_scripts(text: &str) -> Vec<&'static str> {
    crate::scripts::detect_scripts(text)
}

/// True if `text` mixes characters from more than one script (excluding Common /
/// Inherited) — a homoglyph-spoofing signal.
///
/// Scripts resolve through the UTS #39 section 5.1 augmented sets, so Han beside Kana is
/// Japanese, Han beside Hangul Korean and Han beside Bopomofo Chinese. Each character's
/// script is its UCD `Script` (see [`detect_scripts`]), so a byte order mark or a danda
/// does not make text mixed.
///
/// ```
/// use disarm::api::is_mixed_script;
///
/// assert!(!is_mixed_script("\u{FEFF}hello"));
/// assert!(!is_mixed_script("\u{09AC}\u{09BE}\u{0982}\u{09B2}\u{09BE}\u{0964}")); // Bengali + danda
/// assert!(is_mixed_script("a\u{3105}")); // Latin + Bopomofo
/// ```
///
/// # `Script`, not `Script_Extensions`
///
/// UTS #39 section 5.1 reads `Script_Extensions`, which the crate does not bundle. So a
/// Common character is compatible with every script, including those its extensions
/// exclude (`a` + the Arabic comma `U+060C` is not mixed), and a character whose
/// extensions name several scripts resolves to its one `Script` (Arabic-Indic digits
/// beside Thaana are mixed). `docs/limitations.md` lists what that moves.
///
/// # This is a string-level question, and callers compose it into a different one
///
/// Bilingual text triggers it by design: `hello мир` is two words in two scripts, and the
/// answer is `true`. A reject rule written as
/// `is_mixed_script(x) || has_bidi_conflict(x) || !find_confusables(x).is_empty()` turns
/// away every bilingual user: measured over four bilingual strings and two spoofs, it
/// rejects all six.
///
/// [`crate::api::has_anomalies`] is the composition that tells them apart, and the
/// `per_word` variant below is that distinction on its own.
#[must_use]
pub fn is_mixed_script(text: &str) -> bool {
    crate::scripts::is_mixed_script(text)
}

/// [`is_mixed_script`] asked of each **word**, so bilingual text answers `false`.
///
/// `hello мир` is a sentence and `hellо` is a spoof; this separates them, which the
/// string-level form cannot. Use it to build a bilingual-safe reject rule from parts.
///
/// ```
/// use disarm::api::{is_mixed_script, is_mixed_script_per_word};
///
/// // One word carrying a Cyrillic `о` — both agree.
/// assert!(is_mixed_script("hell\u{043E}"));
/// assert!(is_mixed_script_per_word("hell\u{043E}"));
///
/// // Two words in two scripts — only the string-level form fires.
/// assert!(is_mixed_script("hello \u{043C}\u{0438}\u{0440}"));
/// assert!(!is_mixed_script_per_word("hello \u{043C}\u{0438}\u{0440}"));
/// ```
///
/// Splits on words, not whitespace tokens: `IT-специалист`, `email:почта` and
/// `user@почта.рф` are ordinary, and a whitespace split reports all three.
#[must_use]
pub fn is_mixed_script_per_word(text: &str) -> bool {
    crate::scripts::is_mixed_script_per_word(text)
}

/// True if `text` contains both strong left-to-right and strong right-to-left
/// characters — the precondition for Unicode Bidi display-reordering (UAX #9),
/// and the structural signal behind "BiDi Swap"-style spoofs.
///
/// Unlike a bidi-override (`U+202x`) check, this fires on the *real letters*
/// (e.g. an LTR brand label beside an RTL domain, `varonis.com.ו.קום`), where no
/// override is present and override-stripping is a no-op. Latin/Cyrillic/Greek/
/// CJK/… are left-to-right; Hebrew/Arabic/Syriac/Thaana/N'Ko are right-to-left;
/// digits, punctuation and combining marks are neutral and never create a
/// conflict on their own. A `false` result is **not** a safety guarantee.
///
/// # This is not the RLO check
///
/// Because it reads letters, it is structurally blind to the `U+202x` overrides.
/// `"invoice\u{202E}gpj.exe"` — the classic extension spoof — returns `false`
/// here. The two conditions are **disjoint**: a string can satisfy either, both,
/// or neither.
///
/// | input | `has_bidi_conflict` | [`inspect_anomalies`] kind |
/// |---|---|---|
/// | `"invoice\u{202E}gpj.exe"` | `false` | `bidi` |
/// | `"varonis.com.\u{05D5}"` | `true` | `bidi_mixed` |
///
/// To cover an override instead, there are two routes and they answer different
/// questions. [`has_bidi_control`] is the raw predicate: does the text carry any of
/// the twelve UAX #9 controls, with no context taken into account.
/// [`inspect_anomalies`] (kind `bidi`) is the *judged* one — it reports nine of the
/// twelve, holding back LRM, RLM and ALM because a lone directional mark is ordinary
/// in right-to-left text and reporting it would fire on every Hebrew or Arabic page
/// that uses one. Remove any of them with [`strip_bidi`], which does **not** close
/// this function's case: on a real-letter conflict it returns the input unchanged,
/// because there is no format character to remove.
///
/// [`inspect_anomalies`]: crate::api::inspect_anomalies
/// [`strip_bidi`]: crate::api::strip_bidi
/// [`has_bidi_control`]: crate::api::has_bidi_control
///
/// # This is a string-level question, and callers compose it into a different one
///
/// Bilingual text triggers it by design: `hello мир` is two words in two scripts, and the
/// answer is `true`. A reject rule written as
/// `is_mixed_script(x) || has_bidi_conflict(x) || !find_confusables(x).is_empty()` turns
/// away every bilingual user: measured over four bilingual strings and two spoofs, it
/// rejects all six.
///
/// [`crate::api::has_anomalies`] is the composition that tells them apart, and the
/// `per_word` variant below is that distinction on its own. This is the sharpest case:
/// `שלום world` is a Hebrew word followed by an English one, and the answer is `true` for
/// it and for `varonis.com.ו.קום` alike.
#[must_use]
pub fn has_bidi_conflict(text: &str) -> bool {
    crate::scripts::has_bidi_conflict(text)
}

/// [`has_bidi_conflict`] asked of each **word**, so bilingual text answers `false`.
///
/// ```
/// use disarm::api::{has_bidi_conflict, has_bidi_conflict_per_word};
///
/// // A Hebrew word and an English word — a sentence, not a conflict.
/// let sentence = "\u{05E9}\u{05DC}\u{05D5}\u{05DD} world";
/// assert!(has_bidi_conflict(sentence));
/// assert!(!has_bidi_conflict_per_word(sentence));
///
/// // Glued into one token — and "both agree" is a claim, so both are asserted.
/// let glued = "\u{05E9}\u{05DC}\u{05D5}\u{05DD}world";
/// assert!(has_bidi_conflict(glued));
/// assert!(has_bidi_conflict_per_word(glued));
/// ```
#[must_use]
pub fn has_bidi_conflict_per_word(text: &str) -> bool {
    crate::scripts::has_bidi_conflict_per_word(text)
}

/// True when `text` carries any of the twelve UAX #9 explicit formatting characters.
///
/// The uncontexted counterpart to [`has_bidi_conflict`], which reads strong-direction
/// **letters** and is structurally blind to these. The two are disjoint: a string can
/// satisfy either, both or neither.
///
/// | input | `has_bidi_control` | [`has_bidi_conflict`] |
/// |---|---|---|
/// | `"invoice\u{202E}gpj.exe"` | `true` | `false` |
/// | `"varonis.com.\u{05D5}"` | `false` | `true` |
///
/// **All twelve, with no judgement applied.** [`inspect_anomalies`]'s `bidi` kind
/// reports nine — it holds back LRM, RLM and ALM, because a lone directional mark is
/// ordinary in right-to-left text and flagging it would fire on any page that uses
/// one. This predicate makes no such distinction, which is what makes it the right
/// tool for a caller who has already decided their input should contain no bidi
/// control at all: a filename, an identifier, a source file.
///
/// The complete answer already existed and was reachable only through
/// `HostnameAnalysis::bidi_control`, which meant calling
/// [`is_suspicious_hostname`](crate::api::is_suspicious_hostname) on something that is
/// not a hostname.
///
/// ```
/// use disarm::api;
/// assert!(api::has_bidi_control("invoice\u{202E}gpj.exe"));
/// assert!(!api::has_bidi_conflict("invoice\u{202E}gpj.exe"));
/// assert!(api::has_bidi_control("\u{200E}"));  // a mark counts here
/// assert!(!api::has_bidi_control("plain text"));
/// ```
#[must_use]
#[cfg_attr(not(feature = "hostname"), allow(rustdoc::broken_intra_doc_links))]
pub fn has_bidi_control(text: &str) -> bool {
    crate::scripts::has_bidi_control(text)
}

/// How disarm's auto-language detection resolved a string — returned by
/// [`inspect_auto_lang`] for diagnostics / explainability.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AutoLangInspection {
    /// The primary non-Latin script detected, if any (e.g. `"Cyrillic"`).
    pub script: Option<String>,
    /// The language auto-detection chose, if any (e.g. `"ru"`).
    pub chosen_lang: Option<String>,
    /// Why that choice was made (`"discriminator"`, `"script_default"`,
    /// `"unambiguous_script"`, `"latin_discriminator"`, `"no_detection"`).
    pub reason: String,
    /// The discriminator characters that drove the choice, if any.
    pub discriminators_hit: Vec<String>,
}

/// Explain how auto-language detection resolves `text` (which script, which
/// language, and why) — for diagnostics, not the hot path.
#[must_use]
pub fn inspect_auto_lang(text: &str) -> AutoLangInspection {
    let (script, chosen_lang, reason, discriminators_hit) = crate::scripts::inspect_auto_lang(text);
    AutoLangInspection {
        script: script.map(str::to_owned),
        chosen_lang,
        reason: reason.to_owned(),
        discriminators_hit,
    }
}

// ── Hostname homoglyph safety ────────────────────────────────────────────────

/// Findings from a hostname homoglyph analysis — returned by
/// [`is_suspicious_hostname`].
///
/// Reports factual findings; it claims nothing about absolute safety. A
/// `suspicious == false` result is **not** a safety certificate (see
/// [`is_suspicious_hostname`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
#[cfg(feature = "hostname")]
pub struct HostnameAnalysis {
    /// The overall verdict — this is what [`is_suspicious_hostname`] keys on.
    /// **`false` is not a safety guarantee** (see the function docs); weigh the
    /// granular fields below against your own policy.
    pub suspicious: bool,
    /// Scripts detected across all labels, in order of first appearance
    /// (Common / Inherited excluded), as stable UCD script identifiers.
    pub scripts: Vec<String>,
    /// Whether any single label mixes characters from more than one script.
    pub mixed_script: bool,
    /// Whether any label contains a character confusable with a Latin one.
    ///
    /// Read **after** the UTS #46 mapping and the NFKC that open this analysis, so it
    /// cannot see a compatibility form by construction: `ｇoogle.com` is already
    /// `google.com` by the time this field is computed, and `false` here is the correct
    /// answer — after mapping there is no confusable left. A caller who sees
    /// [`canonical`](Self::canonical) differ from the input while this stays `false` is
    /// looking at [`compat_fold`](Self::compat_fold), not at a defect.
    pub has_confusables: bool,
    /// Whether the decoded hostname mixes strong left-to-right and strong
    /// right-to-left characters — the precondition for Bidi display-reordering
    /// ("BiDi Swap"). This is folded into [`suspicious`](Self::suspicious).
    pub bidi_conflict: bool,
    /// Whether the decoded hostname contains a UAX #9 bidi control character —
    /// an override (`U+202D`/`U+202E`), embedding (`U+202A`–`U+202C`), isolate
    /// (`U+2066`–`U+2069`) or directional mark (`U+200E`/`U+200F`/`U+061C`).
    ///
    /// Disjoint from [`bidi_conflict`](Self::bidi_conflict), which reads strong-direction
    /// *letters* only and is therefore blind to `paypal\u{202E}moc.evil.com`. IDNA2008
    /// (RFC 5892) disallows every character in the set, so this is folded into
    /// [`suspicious`](Self::suspicious) and the characters are stripped from
    /// [`canonical`](Self::canonical).
    pub bidi_control: bool,
    /// Whether the decoded hostname contains an invisible character of any class:
    ///
    /// - **zero-width** — `U+200B`–`U+200D`, `U+2060`–`U+2064`, `U+FEFF`, `U+180E`
    /// - **tag** — `U+E0000`–`U+E007F`, the ASCII-smuggling channel
    /// - **variation selector** — `U+FE00`–`U+FE0F`, `U+E0100`–`U+E01EF`
    /// - **noncharacter** — `U+FDD0`–`U+FDEF` and the last two of every plane
    /// - **private use** — `U+E000`–`U+F8FF`, plane 15 and plane 16
    /// - **any other default-ignorable** — the rest of `Default_Ignorable_Code_Point`,
    ///   which UTS #46 deletes as it maps: `U+00AD`, `U+034F`, `U+115F`–`U+1160`,
    ///   `U+17B4`–`U+17B5`, `U+180B`–`U+180F`, `U+206A`–`U+206F`, `U+3164`, `U+FFA0`,
    ///   `U+1BCA0`–`U+1BCA3`, `U+1D173`–`U+1D17A`, and the unassigned `U+FFF0`–`U+FFF8`
    ///   and `U+E0080`–`U+E0FFF`, bidi controls excepted
    ///
    /// Disjoint from [`bidi_control`](Self::bidi_control): these carry no direction at
    /// all, so neither that field nor [`bidi_conflict`](Self::bidi_conflict) can see
    /// them. RFC 5892 puts the tag, variation-selector, noncharacter and private-use
    /// classes in DISALLOWED outright, which is what justifies including private use
    /// and the variation selectors here — both have legitimate uses in ordinary text,
    /// so a general-text detector would need its own argument for them. `U+200C` and
    /// `U+200D` are the exception: CONTEXTJ, so conditionally permitted. This screen
    /// flags them anyway, which is a deliberate fail-closed policy rather than
    /// something the RFC settles. Folded into [`suspicious`](Self::suspicious); the characters are
    /// removed per label *before* any other field is computed, so they never reach
    /// [`scripts`](Self::scripts), [`mixed_script`](Self::mixed_script) or
    /// [`canonical`](Self::canonical).
    pub has_invisible: bool,
    /// Whether any label carried a Unicode **compatibility form** before normalization
    /// — fullwidth (`ｇoogle`), ligature (`ﬁle`), Roman-numeral (`Ⅰ`BM),
    /// mathematical-alphanumeric (`𝗀𝗈𝗈𝗀𝗅𝖾`), circled, superscript, and the rest of the
    /// compatibility repertoire.
    ///
    /// The predicate is RFC 5892 §2.1's, applied **per code point**: a character `c`
    /// where `toNFKC(c) != c` is DISALLOWED in an IDN label. IDNA2008 therefore
    /// disallows the whole set, exactly as it does the
    /// [`bidi_control`](Self::bidi_control) and [`has_invisible`](Self::has_invisible)
    /// classes, so this is folded into [`suspicious`](Self::suspicious) on the same
    /// footing. The threat is a blocklist bypass rather than a lookalike: `ｅvil.com` is
    /// absent from a blocked set, screens clean, and resolves to `evil.com`.
    ///
    /// Per character, not "NFKC changed the label" — the label-level form fires on
    /// decomposed input that is entirely legitimate, such as `한국.kr` written with
    /// conjoining jamo, where every individual code point is NFKC-stable.
    ///
    /// This is the one field read from the **raw** input. Every other field is computed
    /// after normalization, which is what makes them work and also what erases this
    /// evidence: `ｇoogle.com` reaches the per-label checks already spelled `google.com`,
    /// so [`has_confusables`](Self::has_confusables) is correctly `false`, and without this
    /// field nothing would report what the mapping had eaten.
    ///
    /// Read per **label**, not over the whole hostname: three of the four UTS #46 label
    /// separators carry a compatibility decomposition (`U+FF0E` and `U+FF61` do, `U+3002`
    /// does not), and a separator is structure rather than label content.
    pub compat_fold: bool,
    /// Whether the labels resolve to more than one distinct script (Common /
    /// Inherited excluded). Broader and noisier than [`bidi_conflict`](Self::bidi_conflict)
    /// — it fires on benign IDN-ccTLD patterns like `google.рф` — so it is
    /// **not** folded into [`suspicious`](Self::suspicious); exposed for policy.
    pub cross_label_script: bool,
    /// Per-label resolved scripts, left to right (Common / Inherited excluded),
    /// so a caller can apply position-aware policy without re-parsing.
    pub label_scripts: Vec<Vec<String>>,
    /// Whether any label is a *whole-script confusable*: single-script,
    /// non-Latin, with a confusable skeleton that is entirely Latin (e.g. Cyrillic
    /// `аррӏе` → `apple`). A graded **signal, not a verdict** — on its own it fires
    /// on short non-Latin ccTLDs (`ру`→`py`) and on real words (`оса`→`oca`), so it
    /// is **not** folded into [`suspicious`](Self::suspicious). Combine
    /// [`label_whole_script_confusable`](Self::label_whole_script_confusable) for
    /// non-TLD labels with a Latin-TLD check for the precise policy.
    pub whole_script_confusable: bool,
    /// Per-label whole-script-confusable flags, parallel to
    /// [`label_scripts`](Self::label_scripts) — lets a caller exclude the TLD label
    /// when applying the `wsc(non-TLD) ∧ Latin-TLD` policy.
    pub label_whole_script_confusable: Vec<bool>,
    /// The Latin-normalized (canonical) form of the hostname.
    pub canonical: String,
}

/// Analyze a hostname for Unicode homoglyph spoofing, returning a
/// [`HostnameAnalysis`] whose [`suspicious`](HostnameAnalysis::suspicious) field
/// is the overall verdict (alongside the granular `scripts` / `mixed_script` /
/// `has_confusables` / `canonical` findings). [`is_suspicious_hostname`] returns the
/// verdict alone; [`AnalyzeHostname`] adds the digraph contraction pass.
///
/// **Every** label is mapped through UTS #46 before analysis, whichever spelling it
/// arrived in: `xn--` labels are decoded from ACE, and literal Unicode labels go through
/// the same mapping table. A label that fails to map cannot be verified and fails closed
/// (suspicious). Mapping the ACE branch alone would give `ꭰꭰ.com` and `xn--58da.com`,
/// the same registered domain, different verdicts, across 561 code points.
///
/// A hostname is flagged when any single label is mixed-script (conservative), when
/// any label contains a Latin-confusable character, when the decoded hostname mixes
/// strong LTR and strong RTL characters (`bidi_conflict`, the "BiDi Swap" precondition),
/// when a label carries a compatibility form (`compat_fold`), or when a label fails to
/// map.
///
/// Infallible: the analysis runs against the fixed `"latin"` target script,
/// which is always supported.
///
/// **A `false` (not-suspicious) result is NOT a safety guarantee.** It means
/// only that no mixed-script label and no confusable *from the bundled TR39
/// table* was found. Base allow/deny decisions on the granular `scripts` /
/// `mixed_script` / `has_confusables` fields plus your own policy — a detector
/// can attest the *presence* of a problem, never the *absence* of all problems.
///
/// ```
/// use disarm::api::analyze_hostname;
///
/// let analysis = analyze_hostname("p\u{0430}ypal.com");
/// assert!(analysis.suspicious && analysis.mixed_script);
/// assert_eq!(analyze_hostname("example.com").canonical, "example.com");
/// ```
#[must_use]
#[cfg(feature = "hostname")]
pub fn analyze_hostname(hostname: &str) -> HostnameAnalysis {
    AnalyzeHostname::new().run(hostname)
}

/// Whether a hostname looks like a Unicode homoglyph spoof: the
/// [`suspicious`](HostnameAnalysis::suspicious) verdict of [`analyze_hostname`], whose
/// documentation says what is flagged.
///
/// **A `false` result is NOT a safety guarantee.** It means only that no mixed-script
/// label and no confusable *from the bundled TR39 table* was found. Read the granular
/// findings from [`analyze_hostname`] and apply your own policy.
///
/// ```
/// use disarm::api::is_suspicious_hostname;
///
/// assert!(is_suspicious_hostname("p\u{0430}ypal.com")); // Cyrillic 'а'
/// assert!(!is_suspicious_hostname("example.com"));
/// ```
#[must_use]
#[cfg(feature = "hostname")]
pub fn is_suspicious_hostname(hostname: &str) -> bool {
    analyze_hostname(hostname).suspicious
}

/// [`analyze_hostname`] with the ASCII contraction rules selectable.
#[deprecated(
    since = "0.22.0",
    note = "use `AnalyzeHostname::new().contractions(..).run(hostname)`; removed in 1.0"
)]
#[must_use]
#[cfg(feature = "hostname")]
pub fn analyze_hostname_with(hostname: &str, contractions: bool) -> HostnameAnalysis {
    AnalyzeHostname::new()
        .contractions(contractions)
        .run(hostname)
}

/// Builder for [`analyze_hostname`] with its options.
///
/// [`contractions`](Self::contractions) additionally folds ASCII digraphs that can
/// impersonate a single letter — `rn`→`m`, `vv`→`w`, `cl`→`d` — into
/// [`canonical`](HostnameAnalysis::canonical), so `arnazon.com` canonicalizes to
/// `amazon.com`.
///
/// **Off by default, and deliberately confined to hostnames.** Unconditional contraction
/// is worse than none: `rn`→`m` is right for `arnazon` and wrong for `earnings`,
/// `turnip`, `born`. A hostname is the one place where the threat model justifies those
/// false positives and where there is no running prose to corrupt. It is not reachable
/// from [`normalize_confusables`] at all.
///
/// Matching is leftmost-longest over an Aho-Corasick automaton, and applied per label so
/// a digraph can never form across a dot. The rule set is validated at build time to
/// contain no chains, which is what makes one pass a fixed point.
///
/// ```
/// use disarm::api::AnalyzeHostname;
///
/// let contracting = AnalyzeHostname::new().contractions(true);
/// assert_eq!(contracting.run("arnazon.com").canonical, "amazon.com");
/// assert_eq!(AnalyzeHostname::new().run("arnazon.com").canonical, "arnazon.com");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg(feature = "hostname")]
pub struct AnalyzeHostname {
    contractions: bool,
}

#[cfg(feature = "hostname")]
impl AnalyzeHostname {
    /// A new builder: no contraction pass.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Fold the ASCII digraphs that can impersonate a single letter into
    /// [`canonical`](HostnameAnalysis::canonical).
    #[must_use]
    pub fn contractions(mut self, contractions: bool) -> Self {
        self.contractions = contractions;
        self
    }

    /// Analyze `hostname`.
    #[must_use]
    pub fn run(&self, hostname: &str) -> HostnameAnalysis {
        let (_, core) = crate::hostname::is_suspicious_hostname_opts(hostname, self.contractions);
        HostnameAnalysis {
            suspicious: core.suspicious,
            scripts: core.scripts,
            mixed_script: core.mixed_script,
            has_confusables: core.has_confusables,
            bidi_conflict: core.bidi_conflict,
            bidi_control: core.bidi_control,
            has_invisible: core.has_invisible,
            compat_fold: core.compat_fold,
            cross_label_script: core.cross_label_script,
            label_scripts: core.label_scripts,
            whole_script_confusable: core.whole_script_confusable,
            label_whole_script_confusable: core.label_whole_script_confusable,
            canonical: core.canonical,
        }
    }
}

// ── Filename sanitization ────────────────────────────────────────────────────

/// Target platform whose illegal-character set and reserved-name rules drive
/// [`sanitize_filename`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Platform {
    /// The intersection of all platforms' rules (the safe default).
    Universal,
    /// Windows: the universal illegal set plus reserved device names (CON, …).
    Windows,
    /// POSIX (Linux/macOS): only `/` and NUL are illegal.
    Posix,
}

impl Platform {
    /// The canonical token (the inverse of its `FromStr`, and what `Display`
    /// prints): `"universal"` / `"windows"` / `"posix"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Platform::Universal => "universal",
            Platform::Windows => "windows",
            Platform::Posix => "posix",
        }
    }
}

impl std::fmt::Display for Platform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Platform {
    type Err = Error;

    /// Parse `"universal"` / `"windows"` / `"posix"`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "universal" => Ok(Self::Universal),
            "windows" => Ok(Self::Windows),
            "posix" => Ok(Self::Posix),
            _ => Err(Error::from(crate::ErrorRepr::InvalidPlatform {
                got: s.to_owned(),
            })),
        }
    }
}

/// Sanitize `text` into a filename safe for `platform`: transliterate to ASCII,
/// strip illegal characters (replacing runs with `separator`), neutralize `..`
/// traversal and reserved names, and truncate to `max_length` **bytes**
/// (extension-aware when `preserve_extension`).
///
/// `lang` selects the transliteration language (`None` = auto-detect). Two arguments
/// are fallible, both with [`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument):
/// an unknown language code, and a `separator` containing a character a filename must
/// not carry — anything but printable, non-space ASCII, a character illegal on
/// `platform`, or a path separator (`/`, `\`) — since the separator is inserted after
/// the illegal characters are removed. The empty separator is allowed, and so is `" "`
/// on its own (a space inside a longer separator is refused). `Platform` and
/// the `usize` length make every other input infallible by construction.
///
/// The result is a fixed point: sanitizing it again returns it unchanged, and on the
/// universal and Windows platforms it is never a device name (`CON`, `NUL`, …) as
/// Windows reads one — the part before the first dot, trailing spaces ignored.
///
///
/// # A safe filename is not a safe URL path segment
///
/// `%` is legal in a filename on every supported platform, so a `%` the caller typed is
/// kept: `sanitize_filename("..%2Fetc")` returns `"%2Fetc"` — the literal `..` collapsed,
/// the percent-encoded spelling of the same traversal left alone. A consumer that
/// percent-decodes the result (`Content-Disposition`, an object-storage key, a
/// static-file route) must validate *after* decoding.
///
/// What this will not do is *manufacture* one. Compatibility folding maps five code
/// points to `%` — `\u{609}`, `\u{60A}`, `\u{66A}`, `\u{FE6A}`, `\u{FF05}` — which used to
/// assemble `%2E%2E%2F` out of input containing no `%` at all. The rule is exact
/// and per character: **every `%` in the output is one the input contained** (or part of
/// a separator the caller chose). Typing one `%` does not let a folded one through.
///
/// [`ErrorKind::InvalidArgument`]: crate::ErrorKind::InvalidArgument
#[deprecated(
    since = "0.22.0",
    note = "use `SanitizeFilename::new()` with a setter for each option, then \
            `try_run(text)`; this six-argument form is removed in 1.0, when \
            `sanitize_filename` takes the text alone"
)]
pub fn sanitize_filename(
    text: &str,
    separator: &str,
    max_length: usize,
    platform: Platform,
    lang: Option<&str>,
    preserve_extension: bool,
) -> Result<String, Error> {
    crate::filename::sanitize_filename(
        text,
        separator,
        max_length,
        platform.as_str(),
        lang,
        preserve_extension,
    )
    .map_err(Error::from)
}

/// Builder for sanitizing text into a filename safe for a [`Platform`]: transliterate to
/// ASCII, strip illegal characters (replacing runs with the separator), neutralize `..`
/// traversal and reserved names, and truncate to a length in **bytes**.
///
/// [`new`](Self::new) holds the defaults Python's `sanitize_filename` has: separator
/// `"_"`, 255 bytes, [`Platform::Universal`], the default transliteration tables, and the
/// extension kept through truncation.
///
/// The result is a fixed point: sanitizing it again returns it unchanged, and on the
/// universal and Windows platforms it is never a device name (`CON`, `NUL`, …) as
/// Windows reads one — the part before the first dot, trailing spaces ignored.
///
/// # A safe filename is not a safe URL path segment
///
/// `%` is legal in a filename on every supported platform, so a `%` the caller typed is
/// kept: `"..%2Fetc"` becomes `"%2Fetc"` — the literal `..` collapsed, the
/// percent-encoded spelling of the same traversal left alone. A consumer that
/// percent-decodes the result (`Content-Disposition`, an object-storage key, a
/// static-file route) must validate *after* decoding. What this will not do is
/// *manufacture* one: **every `%` in the output is one the input contained** (or part of
/// a separator the caller chose), although compatibility folding maps five code points
/// to `%`.
///
/// ```
/// use disarm::api::{Platform, SanitizeFilename};
///
/// assert_eq!(SanitizeFilename::new().try_run("h\u{e9}llo/w\u{f6}rld.txt").unwrap(), "hello_world.txt");
/// // POSIX keeps ':' (only '/' and NUL are illegal there).
/// let posix = SanitizeFilename::new().platform(Platform::Posix);
/// assert_eq!(posix.try_run("a:b").unwrap(), "a:b");
/// assert_eq!(SanitizeFilename::new().separator("-").try_run("a:b").unwrap(), "a-b");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizeFilename {
    // `None` is the default `"_"`, so building the default allocates nothing.
    separator: Option<String>,
    max_length: usize,
    platform: Platform,
    lang: Option<String>,
    preserve_extension: bool,
}

impl Default for SanitizeFilename {
    fn default() -> Self {
        Self {
            separator: None,
            max_length: 255,
            platform: Platform::Universal,
            lang: None,
            preserve_extension: true,
        }
    }
}

impl SanitizeFilename {
    /// A new builder with Python's defaults: separator `"_"`, 255 bytes,
    /// [`Platform::Universal`], the default tables, the extension kept.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// What replaces each run of illegal characters. Checked when the builder runs:
    /// it must be printable, non-space ASCII with no character illegal on the platform
    /// and no path separator (`/`, `\`), since it is inserted after the illegal characters
    /// are removed. The empty separator is allowed, and so is `" "` on its own.
    #[must_use]
    pub fn separator(mut self, separator: impl Into<String>) -> Self {
        self.separator = Some(separator.into());
        self
    }

    /// The longest result, in bytes.
    #[must_use]
    pub fn max_length(mut self, max_length: usize) -> Self {
        self.max_length = max_length;
        self
    }

    /// The platform whose illegal characters and reserved names apply.
    #[must_use]
    pub fn platform(mut self, platform: Platform) -> Self {
        self.platform = platform;
        self
    }

    /// The transliteration language, checked when the builder runs as
    /// [`validate_lang`](crate::api::validate_lang) checks it.
    #[must_use]
    pub fn lang(mut self, lang: impl Into<String>) -> Self {
        self.lang = Some(lang.into());
        self
    }

    /// Keep the extension when truncating (the default), or truncate the whole name.
    #[must_use]
    pub fn preserve_extension(mut self, preserve_extension: bool) -> Self {
        self.preserve_extension = preserve_extension;
        self
    }

    /// Sanitize `text` into a filename.
    ///
    /// # Errors
    ///
    /// [`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument) for an unknown
    /// language code, or for a separator a filename must not carry.
    pub fn try_run(&self, text: &str) -> Result<String, Error> {
        crate::filename::sanitize_filename(
            text,
            self.separator.as_deref().unwrap_or("_"),
            self.max_length,
            self.platform.as_str(),
            self.lang.as_deref(),
            self.preserve_extension,
        )
        .map_err(Error::from)
    }
}

// ── Encoding detection & decoding ────────────────────────────────────────────

/// The result of [`detect_encoding`]: a detected encoding label and the
/// detector's confidence.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
#[cfg(feature = "encoding")]
pub struct EncodingDetection {
    /// The detected encoding's WHATWG label (e.g. `"UTF-8"`, `"windows-1251"`).
    pub label: String,
    /// Detector confidence in `0.0..=1.0` (probabilistic — prefer explicit
    /// metadata for critical pipelines).
    pub confidence: f64,
}

/// Detect the probable character encoding of `bytes` (chardetng, Firefox's
/// detector). Detection is probabilistic — prefer explicit encoding metadata for
/// critical pipelines.
///
/// # UTF-16
///
/// Two cases are decided *before* chardetng runs, because chardetng never produces a
/// UTF-16 label at all:
///
/// - **A BOM.** `FF FE`, `FE FF` and `EF BB BF` yield `UTF-16LE`, `UTF-16BE` and `UTF-8`
///   directly. A BOM is not a probabilistic signal. This is the same WHATWG sniff
///   [`decode_to_utf8`] performs when it auto-detects, so the two agree by construction;
///   chardetng alone reports `KOI8-U` at confidence 0.95 for bytes that `decode_to_utf8`
///   reads correctly as UTF-16LE.
/// - **BOM-less UTF-16 over ASCII-range text**, where every second byte is `00` and the
///   position of the NUL is the endianness. Deterministic, not a frequency guess.
///
/// **BOM-less UTF-16 outside the ASCII range is not detected.** In UTF-16LE Cyrillic the
/// high byte is `04`, not `00`, so `"Привет"` without a BOM carries no NUL and there is
/// no deterministic signal to read; guessing from script frequency would be exactly the
/// ambiguous-bytes case `THREAT_MODEL.md` scopes out. Such input decodes as a single-byte
/// encoding and yields mojibake, with no flag — supply the encoding explicitly when you
/// know the source emits BOM-less UTF-16.
///
/// This answers a question about bytes and carriers, not textual encodings. It does not
/// read base64, hex or binary; see the threat model.
#[must_use]
#[cfg(feature = "encoding")]
pub fn detect_encoding(bytes: &[u8]) -> EncodingDetection {
    let (label, confidence) = crate::encoding::detect_encoding_impl(bytes);
    EncodingDetection { label, confidence }
}

/// The result of [`decode_to_utf8`]: the decoded text and whether the decode was
/// lossy.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
#[cfg(feature = "encoding")]
pub struct DecodedText {
    /// The decoded UTF-8 text.
    pub text: String,
    /// Whether U+FFFD replacement characters were inserted for undecodable bytes
    /// (always `false` after a successful `strict` decode).
    pub had_errors: bool,
}

/// Decode `bytes` to UTF-8. `encoding = None` auto-detects (rejecting a guess
/// below `min_confidence`, in `0.0..=1.0`). In `strict` mode a lossy decode is an
/// error instead of setting [`DecodedText::had_errors`].
///
/// # Byte-order marks
///
/// Auto-detection reads a BOM first: it is evidence, not a guess (see
/// [`detect_encoding`]). An **explicit** `encoding` is never overridden by one — only
/// that encoding's own BOM is removed, and any other is decoded as data, so
/// `FE FF 00 41` given as `"utf-8"` is malformed UTF-8 (an error under `strict`), not
/// UTF-16BE `"A"`. A UTF-16 label that names no byte order (`"utf-16"`, `"unicode"`,
/// `"ucs-2"`) still takes its byte order from a UTF-16 BOM; `"utf-16le"` and
/// `"utf-16be"` do not.
///
/// Fails ([`ErrorKind`](crate::ErrorKind)) on an unknown, unsupported, or
/// low-confidence encoding, an out-of-range `min_confidence`, or (strict) a
/// lossy decode.
///
/// This answers a question about bytes and carriers, not textual encodings. It does not
/// read base64, hex or binary; see the threat model.
#[deprecated(
    since = "0.22.0",
    note = "use `DecodeToUtf8::new()` with `encoding`, `min_confidence` and `on_malformed`, \
            then `try_run(bytes)`; this four-argument form is removed in 1.0"
)]
#[cfg(feature = "encoding")]
pub fn decode_to_utf8(
    bytes: &[u8],
    encoding: Option<&str>,
    min_confidence: f64,
    strict: bool,
) -> Result<DecodedText, Error> {
    crate::encoding::decode_to_utf8_impl(bytes, encoding, min_confidence, strict)
        .map(|(text, had_errors)| DecodedText { text, had_errors })
        .map_err(Error::from)
}

/// What [`DecodeToUtf8`] does with a byte sequence that is malformed in the encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
#[cfg(feature = "encoding")]
pub enum OnMalformed {
    /// Write U+FFFD for it and set [`DecodedText::had_errors`]. The default.
    #[default]
    Replace,
    /// Fail the decode.
    Fail,
}

#[cfg(feature = "encoding")]
impl OnMalformed {
    /// The canonical token: `"replace"` / `"fail"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            OnMalformed::Replace => "replace",
            OnMalformed::Fail => "fail",
        }
    }
}

#[cfg(feature = "encoding")]
impl std::fmt::Display for OnMalformed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(feature = "encoding")]
impl std::str::FromStr for OnMalformed {
    type Err = Error;

    /// Parse `"replace"` / `"fail"`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "replace" => Ok(Self::Replace),
            "fail" => Ok(Self::Fail),
            _ => Err(Error::from(crate::ErrorRepr::InvalidOnMalformed {
                got: s.to_owned(),
            })),
        }
    }
}

/// Builder for decoding bytes to UTF-8.
///
/// [`new`](Self::new) holds Python's defaults: the encoding is detected, a guess below
/// 0.95 confidence is refused, and a malformed sequence becomes U+FFFD
/// ([`OnMalformed::Replace`]).
///
/// Auto-detection reads a byte-order mark first: it is evidence, not a guess (see
/// [`detect_encoding`]). An **explicit** [`encoding`](Self::encoding) is never overridden
/// by one — only that encoding's own BOM is removed, and any other is decoded as data, so
/// `FE FF 00 41` given as `"utf-8"` is malformed UTF-8, not UTF-16BE `"A"`. A UTF-16
/// label that names no byte order (`"utf-16"`, `"unicode"`, `"ucs-2"`) still takes its
/// byte order from a UTF-16 BOM; `"utf-16le"` and `"utf-16be"` do not.
///
/// This answers a question about bytes and carriers, not textual encodings. It does not
/// read base64, hex or binary; see the threat model.
///
/// ```
/// use disarm::api::{DecodeToUtf8, OnMalformed};
///
/// // "café" in ISO-8859-1.
/// let latin1 = DecodeToUtf8::new().encoding("ISO-8859-1");
/// assert_eq!(latin1.try_run(&[0x63, 0x61, 0x66, 0xE9]).unwrap().text, "caf\u{e9}");
/// // 0xFF is never valid UTF-8.
/// let lossy = DecodeToUtf8::new().encoding("utf-8").try_run(b"a\xFFb").unwrap();
/// assert!(lossy.had_errors);
/// let strict = DecodeToUtf8::new().encoding("utf-8").on_malformed(OnMalformed::Fail);
/// assert!(strict.try_run(b"a\xFFb").is_err());
/// ```
#[derive(Debug, Clone, PartialEq)]
#[cfg(feature = "encoding")]
pub struct DecodeToUtf8 {
    encoding: Option<String>,
    min_confidence: f64,
    on_malformed: OnMalformed,
}

#[cfg(feature = "encoding")]
impl Default for DecodeToUtf8 {
    fn default() -> Self {
        Self {
            encoding: None,
            min_confidence: 0.95,
            on_malformed: OnMalformed::Replace,
        }
    }
}

#[cfg(feature = "encoding")]
impl DecodeToUtf8 {
    /// A new builder with Python's defaults: detect the encoding, refuse a guess below
    /// 0.95, replace a malformed sequence.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Decode as this encoding (a WHATWG label such as `"windows-1251"`) instead of
    /// detecting one.
    #[must_use]
    pub fn encoding(mut self, encoding: impl Into<String>) -> Self {
        self.encoding = Some(encoding.into());
        self
    }

    /// The lowest detector confidence, in `0.0..=1.0`, at which a detected encoding is
    /// used. Ignored when [`encoding`](Self::encoding) is set.
    #[must_use]
    pub fn min_confidence(mut self, min_confidence: f64) -> Self {
        self.min_confidence = min_confidence;
        self
    }

    /// What to do with a malformed byte sequence.
    #[must_use]
    pub fn on_malformed(mut self, on_malformed: OnMalformed) -> Self {
        self.on_malformed = on_malformed;
        self
    }

    /// Decode `bytes`.
    ///
    /// # Errors
    ///
    /// An unknown, unsupported or low-confidence encoding, a `min_confidence` outside
    /// `0.0..=1.0`, or, under [`OnMalformed::Fail`], a malformed sequence.
    pub fn try_run(&self, bytes: &[u8]) -> Result<DecodedText, Error> {
        crate::encoding::decode_to_utf8_impl(
            bytes,
            self.encoding.as_deref(),
            self.min_confidence,
            matches!(self.on_malformed, OnMalformed::Fail),
        )
        .map(|(text, had_errors)| DecodedText { text, had_errors })
        .map_err(Error::from)
    }
}

// ── Log-injection neutralization ─────────────────────────────────────────────

/// Neutralize log-injection / terminal-control characters in `text` so it is
/// safe to *write* as a log line: each CR, LF, NEL, LS, PS, NUL, C0/C1 control,
/// ESC, and DEL (and tab, unless `keep_tab`) is replaced with `replacement`
/// (use `""` to drop them). Returns `Cow::Borrowed` for an already-clean line.
///
/// Not an HTML/SQL sanitizer and not a defense against logging-framework
/// interpolation — encode at the *viewer's* sink for those. Fails
/// ([`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument)) if `replacement` itself
/// contains a character this call neutralizes (which would break the
/// no-raw-CR/LF and idempotency guarantees).
#[deprecated(
    since = "0.22.0",
    note = "use `StripLogInjection::new().replacement(..).keep_tab(..).try_run(text)`; this \
            three-argument form is removed in 1.0"
)]
pub fn strip_log_injection<'a>(
    text: &'a str,
    replacement: &str,
    keep_tab: bool,
) -> Result<Cow<'a, str>, Error> {
    crate::log_injection::validate_log_replacement(replacement, keep_tab).map_err(Error::from)?;
    Ok(crate::log_injection::strip_log_injection_str(
        text,
        replacement,
        keep_tab,
    ))
}

/// Builder for neutralizing log-injection and terminal-control characters, so a text is
/// safe to *write* as a log line: each CR, LF, NEL, LS, PS, NUL, C0/C1 control, ESC, and
/// DEL (and tab, unless [`keep_tab`](Self::keep_tab)) is replaced with the replacement,
/// U+FFFD by default (use `""` to drop them).
///
/// Not an HTML/SQL sanitizer and not a defense against logging-framework
/// interpolation — encode at the *viewer's* sink for those.
///
/// ```
/// use disarm::api::StripLogInjection;
///
/// let line = StripLogInjection::new().try_run("a\r\nb").unwrap();
/// assert_eq!(line, "a\u{FFFD}\u{FFFD}b");
/// let dropped = StripLogInjection::new().replacement("").try_run("a\r\nb").unwrap();
/// assert_eq!(dropped, "ab");
/// assert!(StripLogInjection::new().replacement("\r").try_run("x").is_err());
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StripLogInjection {
    // `None` is the default U+FFFD, so building the default allocates nothing.
    replacement: Option<String>,
    keep_tab: bool,
}

impl StripLogInjection {
    /// A new builder with Python's defaults: U+FFFD for each character, tab neutralized.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// What replaces each neutralized character. Checked when the builder runs: it must
    /// not itself contain a character this neutralizes.
    #[must_use]
    pub fn replacement(mut self, replacement: impl Into<String>) -> Self {
        self.replacement = Some(replacement.into());
        self
    }

    /// Leave tab alone. A tab is a field separator in TSV and logfmt logs, so it is
    /// neutralized by default.
    #[must_use]
    pub fn keep_tab(mut self, keep_tab: bool) -> Self {
        self.keep_tab = keep_tab;
        self
    }

    /// Neutralize `text`. Returns `Cow::Borrowed` for an already-clean line.
    ///
    /// # Errors
    ///
    /// [`ErrorKind::InvalidArgument`](crate::ErrorKind::InvalidArgument) if the
    /// replacement contains a character this neutralizes, which would break the
    /// no-raw-CR/LF and idempotency guarantees.
    pub fn try_run<'a>(&self, text: &'a str) -> Result<Cow<'a, str>, Error> {
        let replacement = self.replacement.as_deref().unwrap_or("\u{FFFD}");
        crate::log_injection::validate_log_replacement(replacement, self.keep_tab)
            .map_err(Error::from)?;
        Ok(crate::log_injection::strip_log_injection_str(
            text,
            replacement,
            self.keep_tab,
        ))
    }
}

// ── Key collisions across a set (#620) ──────────────────────────────────────

/// Which reducer [`find_key_collisions`] builds its keys with.
///
/// **The choice is the policy**, and there is deliberately no default. Each
/// reducer draws a different line, and picking one for the caller would mean
/// picking their threat model for them — measured against the four collision
/// CVEs in `docs/security/cve-validation.md`:
///
/// | key | 2026-23950 | 2019-19844 | 2013-7236 | 2020-12063 |
/// |---|---|---|---|---|
/// | [`FoldCase`](Self::FoldCase) | ✓ | | | |
/// | [`SearchKey`](Self::SearchKey) | ✓ | ✓ | ✓ | ✓ |
/// | [`CatalogKey`](Self::CatalogKey) | ✓ | ✓ | ✓ | ✓ |
/// | [`Canonicalize`](Self::Canonicalize) | | ✓ | ✓ | ✓ |
/// | [`CanonicalizeStrict`](Self::CanonicalizeStrict) | | ✓ | ✓ | ✓ |
/// | [`NormalizeConfusables`](Self::NormalizeConfusables) | | ✓ | ✓ | ✓ |
///
/// A stronger reducer finds more collisions, including ones nobody attacked:
/// `search_key` collides `Muller` with `Müller` and `Ivan` with `Иван`. That is
/// not a false positive — they really are one key — it is the cost of the key you
/// chose. Pinned by `test_the_reducer_is_the_policy`.
///
/// `sort_key` is absent on purpose: a sort key exists *to* collide, since that is
/// how equal-sorting items group, so reporting its collisions would be noise
/// rather than signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[cfg(feature = "keys")]
pub enum KeyForm {
    /// [`crate::api::fold_case`] — full Unicode case folding. The narrowest of
    /// the six and the one CVE-2026-23950 needs: it collides `groß.txt` with
    /// `gross.txt` for a case-insensitive filesystem, and folds no homoglyphs, so
    /// a Cyrillic `а` stays Cyrillic.
    FoldCase,
    /// [`crate::api::search_key`] — the identity key. Transliterates, folds
    /// confusables, strips accents and folds case, so it collides every published
    /// pair in the table above. Reach for it when the question is "is this the
    /// same person / account / sender?".
    SearchKey,
    /// [`crate::api::catalog_key`] — the bibliographic key, at its default
    /// `strict_iso9 = false`. Same coverage as [`SearchKey`](Self::SearchKey) on
    /// the CVE rows, different romanization choices.
    CatalogKey,
    /// [`crate::api::canonicalize`] — folds homoglyphs and strips the invisible
    /// classes, and leaves `ß` alone because it is a real German letter. The
    /// complement of [`FoldCase`](Self::FoldCase) rather than a superset of it.
    Canonicalize,
    /// [`crate::api::canonicalize_strict`] — as above plus the eclipsing-mark
    /// rule. Destructive for scholarly transliteration and IPA; see that
    /// function's caveat before using it as a registry key.
    CanonicalizeStrict,
    /// [`crate::api::normalize_confusables`] against
    /// [`TargetScript::Latin`](TargetScript::Latin) — the TR39 skeleton alone, no
    /// case fold and no accent strip. The narrowest homoglyph reducer.
    NormalizeConfusables,
}

#[cfg(feature = "keys")]
impl KeyForm {
    /// The canonical token the bindings pass across the boundary.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            KeyForm::FoldCase => "fold_case",
            KeyForm::SearchKey => "search_key",
            KeyForm::CatalogKey => "catalog_key",
            KeyForm::Canonicalize => "canonicalize",
            KeyForm::CanonicalizeStrict => "canonicalize_strict",
            KeyForm::NormalizeConfusables => "normalize_confusables",
        }
    }
}

#[cfg(feature = "keys")]
impl std::str::FromStr for KeyForm {
    type Err = Error;

    /// Parse a [`KeyForm`] token — the reducer's own function name.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "fold_case" => Ok(Self::FoldCase),
            "search_key" => Ok(Self::SearchKey),
            "catalog_key" => Ok(Self::CatalogKey),
            "canonicalize" => Ok(Self::Canonicalize),
            "canonicalize_strict" => Ok(Self::CanonicalizeStrict),
            "normalize_confusables" => Ok(Self::NormalizeConfusables),
            _ => Err(Error::from(crate::ErrorRepr::InvalidKeyForm {
                got: s.to_owned(),
            })),
        }
    }
}

#[cfg(feature = "keys")]
impl std::fmt::Display for KeyForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(feature = "keys")]
pub use crate::collisions::KeyCollision;

/// Which of `values` reduce to the same identity key under `key`.
///
/// Every other disarm detector is a single-string predicate, and a collision is
/// not a property of a single string — `groß.txt` is an ordinary German filename,
/// and `аdmin` is only a problem next to `admin`. This is the set-shaped
/// question: **given these names, which of them are the same name?**
///
/// That is what node-tar's `PathReservations` guard failed to ask before
/// extracting two paths in parallel (CVE-2026-23950), and what a registry has to
/// ask before accepting a second `admin` (CVE-2013-7236). Note the two want
/// opposite policies from the same answer — one refuses the batch, the other
/// refuses the registration — so this reports and decides nothing.
///
/// Reducing and grouping happen in one pass over one reducer, so the report
/// cannot disagree with the collapse it describes. A group is returned only when
/// it holds **two or more distinct inputs**; the same string twice is the same
/// name twice. Groups come back in order of the first index that participates.
///
/// `lang` reaches [`SearchKey`](KeyForm::SearchKey) and
/// [`CatalogKey`](KeyForm::CatalogKey), whose romanization is language-dependent,
/// and is ignored by the rest. Under `lang = Some("de")`, `Müller` and `Mueller`
/// are one key; under the default they are two.
///
/// # Errors
///
/// [`crate::ErrorKind::ResourceLimit`] if `values` exceeds the batch cap — the same
/// one every other batch entry point enforces, so the figure lives in one place and
/// is deliberately not repeated here — and [`crate::ErrorKind::InvalidArgument`] if a
/// reducer rejects an input.
///
/// # The return is not a partition, and the two counts do not add
///
/// A name that collides with nothing never appears in the result, so the groups do not
/// cover the input. The quantity a registry actually wants — *after reduction, how many
/// distinct identities does this batch hold?* — has to be derived, and the derivation has
/// one correct spelling:
///
/// ```text
/// reduced = values.iter().map(AsRef::as_ref).collect::<HashSet<&str>>().len()
///         - groups.iter().map(|g| g.values.len()).sum::<usize>()
///         + groups.len()
/// ```
///
/// The `map(AsRef::as_ref)` is load-bearing: this function is generic over
/// `S: AsRef<str>`, which does not imply `Eq + Hash`, so collecting `values` directly
/// fails to compile for a caller passing a wrapper type.
///
/// `values` and `indices` have **different denominators by design** — see
/// [`KeyCollision`] — so they must never be arithmetically combined. Substituting
/// `indices.len()` for `values.len()` above, or the raw input length for the distinct
/// one, gives a formula that is right on every duplicate-free batch and wrong the moment
/// an input repeats. Measured over 400 duplicate-free batches all four spellings agree;
/// over 400 with one repeat injected, only this one does.
///
/// ```
/// use disarm::api::{self, KeyForm};
/// use std::collections::HashSet;
/// // A repeated input — the shape every other example here omits, and the only shape
/// // that separates the correct derivation from its three near-misses.
/// let names = ["admin", "admin", "Admin"];
/// let found = api::find_key_collisions(&names, KeyForm::FoldCase, None).unwrap();
/// assert_eq!(found.len(), 1);
/// assert_eq!(found[0].values, ["admin", "Admin"]); // distinct inputs: two
/// assert_eq!(found[0].indices, [0, 1, 2]);         // occurrences: three
///
/// let distinct: HashSet<&str> = names.iter().map(AsRef::as_ref).collect();
/// let reduced = distinct.len()
///     - found.iter().map(|g| g.values.len()).sum::<usize>()
///     + found.len();
/// assert_eq!(reduced, 1, "three names, one identity");
/// ```
///
/// ```
/// use disarm::api::{self, KeyForm};
/// let found = api::find_key_collisions(
///     &["groß.txt", "gross.txt", "other.txt"],
///     KeyForm::FoldCase,
///     None,
/// ).unwrap();
/// assert_eq!(found.len(), 1);
/// assert_eq!(found[0].key, "gross.txt");
/// assert_eq!(found[0].values, ["groß.txt", "gross.txt"]);
/// assert_eq!(found[0].indices, [0, 1]);
/// ```
#[cfg(feature = "keys")]
pub fn find_key_collisions<S: AsRef<str>>(
    values: &[S],
    key: KeyForm,
    lang: Option<&str>,
) -> Result<Vec<KeyCollision>, Error> {
    let borrowed: Vec<&str> = values.iter().map(AsRef::as_ref).collect();
    crate::collisions::find_key_collisions(&borrowed, key.as_str(), lang).map_err(Error::from)
}

// ── Anomaly detection ───────────────────────────────────────────────────────

pub use crate::anomalies::{
    has_anomalies, inspect_anomalies, lexicon, AnomalyKind, AnomalyReport, AnomalySeverity, Finding,
};

/// The level a finding of `kind` carries.
///
/// The same as [`AnomalyKind::severity`], beside the other free functions so that every
/// binding's row reads the same.
#[must_use]
pub fn anomaly_severity(kind: AnomalyKind) -> AnomalySeverity {
    kind.severity()
}

pub use crate::smuggled::{decode_smuggled, Payload, PayloadScheme};

// ── Edit distance (#883) ─────────────────────────────────────────────────────

/// Levenshtein edit distance between `a` and `b`, in **characters**.
///
/// The one class of registry spoofing disarm's Unicode machinery deliberately does not
/// model. `paypa1`, `g1thub`, `adm1n` and `supp0rt` are ASCII substitutions: no confusable
/// table should fold ASCII `1` onto `l`, because doing so would wreck ordinary text. So
/// every key reducer misses all twelve such rows in `confusable-bench.v1`, and so does
/// `find_confusables` — correctly. Edit distance is the defence for that class, and
/// disarm has had it compiled into the wheel all along without exposing it.
///
/// All twelve are **distance 1** from the name they imitate, so a registry guarding a
/// reserved list needs only `edit_distance(candidate, reserved) <= 1`.
///
/// Counts **Unicode scalar values**, not UTF-8 bytes: `"é"` is one unit, so `"é"` and
/// `"e"` are one edit apart rather than two.
///
/// That is not the same as ignoring composition. A composed `"café"` and a decomposed
/// `"cafe\u{301}"` are *2* edits apart — the decomposed form is one scalar longer and the
/// letter differs. Feed both through [`crate::api::canonicalize`] first when you want them
/// to compare equal.
///
/// ```
/// assert_eq!(disarm::api::edit_distance("paypa1", "paypal"), 1);
/// assert_eq!(disarm::api::edit_distance("stripe", "stripe"), 0);
/// assert_eq!(disarm::api::edit_distance("xx", "paypal"), 6);
/// ```
#[must_use]
#[cfg(feature = "fuzzy")]
pub fn edit_distance(a: &str, b: &str) -> usize {
    crate::utils::edit_distance(a, b)
}

/// A candidate name and how far `nearest_match` found it from the value asked about.
///
/// A named struct rather than a tuple, per `api_surface_contract`: `(String, usize)` at a
/// call site says nothing about which number is which.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg(feature = "fuzzy")]
pub struct NearestMatch {
    /// The candidate, in the spelling the caller supplied.
    pub value: String,
    /// Its edit distance from the value asked about. `0` means the value *is* this
    /// candidate — which `nearest_match` reports, unlike the internal did-you-mean helper.
    pub distance: usize,
}

/// The candidate closest to `value`, with its distance, or `None` beyond `max_distance`.
///
/// Reports; it does not decide. `find_key_collisions` set that precedent and this follows
/// it: the distance comes back so the caller can apply a policy, rather than the library
/// applying one it cannot know.
///
/// **Not the internal `utils::closest_match`.** That one exists for *"did you mean …?"*
/// hints on language codes, and two of its behaviours are wrong here: it **skips exact
/// matches** — because the caller has already rejected the input — so a registry asking
/// about a reserved name it protects verbatim would be told `None`; and its threshold is
/// a fixed two edits plus a minority-of-the-longer-string rule tuned for two- and
/// three-letter codes. A registry needs exact matches reported and its own threshold.
///
/// Ties go to the **first** candidate at the lowest distance, so the iteration order the
/// caller supplies decides. Sort the reserved list if that matters.
///
/// ```
/// let reserved = ["paypal", "stripe", "admin"];
/// let hit = disarm::api::nearest_match("paypa1", reserved, 1).unwrap();
/// assert_eq!((hit.value.as_str(), hit.distance), ("paypal", 1));
///
/// // An exact match is reported, with distance 0 — unlike the internal helper.
/// let exact = disarm::api::nearest_match("admin", reserved, 1).unwrap();
/// assert_eq!((exact.value.as_str(), exact.distance), ("admin", 0));
///
/// // And nothing beyond the threshold the caller set.
/// assert_eq!(disarm::api::nearest_match("something-else", reserved, 1), None);
/// ```
#[must_use]
#[cfg(feature = "fuzzy")]
pub fn nearest_match<'a>(
    value: &str,
    candidates: impl IntoIterator<Item = &'a str>,
    max_distance: usize,
) -> Option<NearestMatch> {
    let mut best: Option<(&str, usize)> = None;
    for candidate in candidates {
        let distance = crate::utils::edit_distance(value, candidate);
        if distance > max_distance {
            continue;
        }
        // Strictly less than, so ties keep the earlier candidate.
        if best.is_none_or(|(_, b)| distance < b) {
            best = Some((candidate, distance));
        }
        if distance == 0 {
            break;
        }
    }
    best.map(|(value, distance)| NearestMatch {
        value: value.to_string(),
        distance,
    })
}
