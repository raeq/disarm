# Releasing disarm

This document is the authoritative policy for **how disarm is versioned** and **what
we do when a release turns out to be bad**. It is written for the maintainer, but it is
public on purpose: downstream users should be able to predict exactly what a version
number means and what happens if a release has to be pulled.

It complements two neighbouring documents and does not repeat them:

- [SECURITY.md](SECURITY.md) — how to report a vulnerability privately, and the
  supported-version window.
- [CHANGELOG.md](CHANGELOG.md) — the per-release record of what actually changed.
- [DEPENDENCY_UPGRADES.md](DEPENDENCY_UPGRADES.md) — the repeatable methodology for
  keeping dependencies current (soak windows, auto/manual lanes, verification depth).

## Versioning

disarm version numbers use the familiar `MAJOR.MINOR.PATCH` shape, but the **major**
component does **not** carry the plain Semantic Versioning "incompatible API change"
meaning. We borrow the shape, not the major-version semantics. Within the `0.x` series
that we expect to occupy for a long time, the rules are:

### Patch / point release — `0.6.1`, `0.6.2`, `0.6.3` (a future `0.22.48`)

Three-component. The bucket for **bug fixes, cleanups, documentation improvements, and
other minor things**. A point release never introduces a new capability.

A point release also never changes the output of `search_key`, `catalog_key` or
`sort_key` (#644). Those three exist to produce a value a consumer **stores** and
compares later, so a change to them is a reindex event on somebody's production data,
and a bucket labelled "bug fixes and cleanups" is the wrong place for one. A fix that
moves a key waits for the next minor and is written up in that release's *Upgrade
notes* — which is what `0.14.0` did for #602. The full contract, with the measurements
behind it, is in [RUST_API.md](https://docs.disarm.dev/RUST_API.html#key-stability-what-a-stored-key-is-worth) — an absolute link because this file is
read both from the repository root and, through a symlink, as a page on the docs site.

This is a constraint on *this* project, not a general one: every other data-driven
output listed in that document may move in a patch.

### Minor / feature release — `0.6`, `0.7`, `0.8` (a future `0.22`, `0.37`)

Two-component. The bucket for **new capabilities or major internal refactorings** — for
example, the extraction of the pure-Rust core — published canonically as the `disarm`
crate on crates.io (not `disarm-core`) — and its other-language bindings is the `0.10`
release. (The `0.9` release is the `translit` → `disarm` rename; #264.)

Documentation that a feature **requires** ships **with** that feature, in the same minor
release — it is never split out into a separate point release. (Standalone documentation
improvements unattached to any feature still belong in a point release, per above.)

### Major — `1.0`, and `2.0`+

`1.0` is reached **only when a supported (paid) path exists**. The repository being public
does **not** imply `1.0`; this is a commercial-support milestone, not a launch milestone.
We will very likely stay below `1.0` for a long time, and that is by design.

`2.0` and later majors are cut **when support for the previous major expires**.

### No calendars

Milestones are buckets ordered by **scope and readiness, never by date**. We do not set
due dates on milestones, and we do not commit to release dates or ETAs. A milestone *is*
a release — "milestone" is just the planning-side name for the same thing.

### Across languages — lockstep minors, independent patches

disarm ships **one core to many ecosystems**: the `disarm` crate on crates.io, the
`disarm` wheel on PyPI, the `disarm` package on npm, the `disarm` gem on RubyGems, and
`dev.disarm:disarm` and `dev.disarm:disarm-kotlin` on Maven Central. The C ABI is built
from source in `bindings/cabi` and is not published to a registry. Unlike projects that
hide the core as a private engine, disarm's Rust core is itself a first-class,
user-facing library, so the version number must mean something in every ecosystem at
once. Two rules keep that honest without forcing wasteful releases:

1. **Minor / feature releases are lockstep.** A new capability — a new transform, or a
   whole new language binding — bumps the **same minor across every registry**. The
   JavaScript binding is `0.11` *everywhere*, exactly as the Ruby binding was `0.10`
   everywhere. The headline `0.MINOR` is a promise: the same capability set exists in
   every ecosystem at that minor. Re-publishing an otherwise-unchanged binding to carry
   the new minor is fine and expected — the alignment **is** the point.

2. **Patch / point releases may be per-registry.** A fix that only touches one binding (a
   packaging bug in the gem, a wrong type in the npm package) ships as a point release
   **in that ecosystem only** — e.g. an npm-only `0.11.3` — without re-cutting
   crates.io / PyPI / RubyGems. Because a point release **never adds a capability** (see
   *Patch* above), per-registry patch numbers can drift without the feature set ever
   drifting. Do **not** cut no-op point releases in the other ecosystems just to keep the
   third component identical.

   **The lane needs the glue and the published core to agree, which is not always
   true (#830).** A core API and the binding glue that uses it land in one commit, so
   from that commit until the next release the glue needs a core that is not published
   yet — and a `workflow_dispatch` resolves the *old* published core. Dispatching in
   that window used to fail deep in a per-platform matrix with a bare `E0425`/`E0609`.
   `wait-for-core` now compiles the glue against the published core and refuses first,
   with the reason. Two ways forward when it does: dispatch on a **release tag** whose
   glue and core shipped together, or release the core first. The lane is available at a
   release boundary and inside a window where the glue has not moved ahead — not
   unconditionally.

   **A binding is built against the exact core its ref releases.** `wait-for-core`
   waits for the root `Cargo.toml` version on crates.io, not any `0.MINOR.*`, and
   every build on the publish path runs `scripts/pin_published_core.sh` first, which
   pins the binding's lockfile to that version or fails. The glue's `0.MINOR` pin
   alone let 0.17.1's npm and Maven artifacts build against core 0.17.0: the previous
   patch satisfied the wait, and the new core reached crates.io three to four minutes
   after the bindings had published. A per-registry patch keeps the root version where
   it is, so it builds against the core already published — which is the core that ref
   carries.

   The binding lockfiles are committed, and a minor release leaves them behind: the glue
   asks for the new `0.MINOR` before it is on crates.io, so no lockfile can hold it yet.
   Once the core is published, run `bash scripts/pin_published_core.sh <workspace>` for
   `bindings/node`, `bindings/ruby`, `bindings/java/rust` and `bindings/cabi`, and commit
   the four lockfiles. Until then `scripts/check_lockfiles.py` reports them and skips them.

The consequence: at any minor, the shared `0.MINOR` *is* the compatibility statement — a
binding's `0.11.x` wraps core `0.11`. Once per-registry patch numbers have diverged
enough to be confusing, add a one-line compatibility note to the docs (e.g. "disarm npm
`0.11.x` ↔ core `0.11`") — the cheap insurance that lets the patch lanes move
independently without anyone having to guess which core a binding wraps.

> A note on the term "Semantic Versioning": [CHANGELOG.md](CHANGELOG.md) currently states
> versions follow SemVer. We follow SemVer's *format* and its patch/minor change
> discipline within `0.x`, but our **major**-version semantics are defined above
> (support status), not by API compatibility.

### Assemble the changelog first

`CHANGELOG.md` is not edited by hand. Each change contributes one file to `changelog.d/`
(#993; `changelog.d/README.md` in the repository says why — no link, because this page is
also served from the docs site); the release pull request turns that directory into the
release's section:

```sh
towncrier build --draft --version 0.17.0   # read it first
towncrier build --version 0.17.0 --yes     # write it
```

The write is an **insertion directly below `<!-- towncrier release notes start -->`**,
above the previous release: nothing already in the file changes. It also deletes the
fragments it consumed, which is the change that closes the cycle — leave them in and the
next release repeats them.

**`CHANGELOG.md` keeps one minor series: the newest.** Every older series moves to its
own page, `docs/changelog/<minor>.md`, as 0.1 to 0.20 already have. Move it in a pull
request of its own once the release has merged: CI accepts a `CHANGELOG.md` edit that
only removes whole released sections and rewrites the `Releases before …` line, provided
every removed line arrives verbatim on its series' page. To run that check locally:
`python scripts/check_changelog_archive.py`. Copy each section verbatim under the
two-line header the existing archive pages carry, and add the page to the `mkdocs.yml`
nav and to the table in `docs/changelog/index.md`. `git diff --stat CHANGELOG.md` then
shows the moved sections' deletions and the rewritten line, and nothing else.

Assemble **before** the version bump below, in the same pull request. Two reasons: the
assembled section is what the version number is chosen against (a fragment under *Added*
or *Changed (breaking)* means this cannot be a patch, per *Patch / point release* above),
and it is what CI's changelog gate recognises as a release. `towncrier check` counts the
`CHANGELOG.md` edit as the pull request's news, so the release pull request needs no
fragment of its own; and the gate's hand-edit check accepts that edit only because the
same pull request deletes consumed fragments. Commit the deletions with the section — a
`CHANGELOG.md` edit on its own fails CI as a hand edit.

Read the assembled *Upgrade notes* before tagging. A `KEY_SCHEMA_VERSION` bump is written
as an `upgrade` fragment alongside the change's own, and the release section is where the
several of them first appear together — `0.16.0`'s table of six is what that looks like.

### Where the version lives — bump all ten

A version bump touches **ten** files and eleven `version` fields, across the nine items
below — item 3 names two files, and one of those carries two fields. Missing any of
them ships inconsistent metadata (the `0.11.1` PR initially left items 5–6 stale —
caught in review before publish):

1. `Cargo.toml` — `version = "..."`
2. `pyproject.toml` — `version = "..."`
3. `bindings/node/package.json` — `"version": "..."`
   (also `bindings/node/package-lock.json` — **two** `"version"` fields, top-level and
   `packages[""]`; bump both or run `npm install --package-lock-only`)
4. `bindings/ruby/lib/disarm/version.rb` — `VERSION = "..."`
5. `CITATION.cff` — `version: "..."` (citation metadata; not near the manifests)
6. `uv.lock` — the `disarm` editable entry; regenerate with `uv lock`, which bumps
   only that entry with no dependency churn.
7. `bindings/java/disarm-java/build.gradle.kts` — `version = "..."` (line ~9)
8. `bindings/java/disarm-kotlin/build.gradle.kts` — `version = "..."` (line ~9)
9. `Cargo.lock` — the root `disarm` entry, the one with no `source`. Any `cargo build`
   updates it; the publish path builds `--locked`, so a stale entry fails the release.

Items 7–8 are the **JVM binding** coordinates (`dev.disarm:disarm` / `disarm-kotlin`).
The Gradle version is decoupled from the git tag — the publish workflow names the upload
bundle from `github.ref_name`, but the artifact *version* is this hardcode — so a tag with
a stale Gradle version silently publishes the wrong Maven version. Keep them lockstep.

Two things that look like versions but must **not** change: the
`#[deprecated(since = "X")]` (Rust) marker and the `Since X.Y.` opening a Python
docstring's `Deprecated:` section record the version in which something was *deprecated*,
not the current release. (Python docstrings used a reST `.. deprecated:: X` directive until
#664; mkdocstrings is configured for Google style and rendered it as literal text.) The
binding **glue** crates (`bindings/node/Cargo.toml`, `bindings/ruby/ext/disarm/Cargo.toml`,
`bindings/java/rust/Cargo.toml`, `bindings/cabi/Cargo.toml`) stay pinned at
`version = "0.0.0"`; each one's `disarm_core = { package = "disarm", version = "0.<minor>" }`
dependency uses a **minor-only** requirement, so a patch never touches them — but a **minor
bumps all four pins in the release PR itself**, in lockstep with the core.

An earlier version of this paragraph said to leave them at the *old* minor until the new
core was published. That is wrong, and `test_glue_pin_tracks_the_minor` fails a release PR
that follows it. The #374 drift gate injects `[patch.crates-io] disarm = { path = "../.." }`
on non-release CI — including the release PR — so a stale `^0.<old>` pin cannot resolve
against a local core that is already `0.<new>`, and every binding job breaks. At publish
time the binding publishers are gated on the core (`needs:`, #500), so `0.<new>` is on
crates.io before they build and there is no window where the new pin is unresolvable.
Confirmed on #541 (node `0.11`→`0.12`) and #557 (all four `0.12`→`0.13`), both merged green.

Two more that the eight do not cover, because they are documentation rather than
metadata: the Gradle and Maven install snippets in `docs/java/getting-started.md` and
`bindings/java/README.md`. Unlike `pip`, `gem`, `npm` and `cargo add`, a JVM dependency
declaration has to name a version, so those pages carry one. The other four
getting-started pages do not and need nothing.

Before tagging, sweep for stray references and eyeball what is left. The surviving hits
should be the `deprecated` markers above, plus prose that is deliberately historical —
measurements against a named release, the key-stability fixture's provenance, the
`0.13.0 → 0.14.0` tables in `RUST_API.md`. Those are correct as written and must not be
bumped:

```sh
grep -rn "<old-version>" --exclude=CHANGELOG.md . | grep -v deprecated
```

### Refresh the meta-benchmark baseline

The harness reports and does not gate, so nothing else asks for this. Commit the bump first,
because a dirty tree marks every row `.dirty`. Then, with `requirements/bench.txt`,
`confusable-homoglyphs` and `pyunormalize` installed, under the interpreter whose UCD the file
records as `host_ucd`, unless you mean to move it:

```sh
python -m benchmarks.meta --run --subject all --update-baseline
git diff --stat benchmarks/meta/baselines/default.json
```

Read what moved before committing it. A run takes about five minutes on a populated cache and
longer on a new one.

## Bad releases

A *bad release* is one that should not be used: a security vulnerability, data
corruption, a release that leaks secrets, a wrong or broken artifact, or a build that
will not install. This section defines exactly what we do.

### The core principle: you cannot un-ship

Every registry disarm targets is **immutable or near-immutable** — once a version is
published, you can essentially never take it back cleanly. Deleting it is the *wrong*
tool: it breaks everyone who pinned that version, and on PyPI, crates.io, RubyGems, and
Maven Central you **still cannot reuse the version number** afterward, so you gain
nothing.

So a bad release is never deleted. It is **yanked**, **superseded** by a fresh point
release, and **announced**. Three rules follow:

1. **Never delete; yank or retract.** These are non-destructive "do not use this"
   signals, reversible where the registry supports it, and they preserve pinned users.
2. **Never reuse a version number.** A bad `0.6.3` is fixed by shipping `0.6.4` — never
   by re-cutting `0.6.3`.
3. **Yank immediately on confirmation — do not wait for the fix.** Yanking the bad
   version makes every resolver (pip, cargo, npm, …) fall back to the **previous
   non-yanked release**, which stays fully discoverable and installable. The only people
   affected are those who explicitly pinned `==<bad version>` — and they are exactly the
   ones who should see the signal. Waiting for the fix only prolongs exposure.
   - **Sole exception:** if the bad release is the *first-ever* release, there is no good
     version to fall back to — only then must the fix ship together with (or before) the
     yank.

### Severity → response

| Tier | Examples | Response |
|------|----------|----------|
| **Critical** | Security vulnerability, data corruption, leaked secrets, wrong artifact uploaded | Yank immediately + superseding release ASAP. Issue a GHSA only if it meets the bar below. |
| **High** | Won't install or build, import crashes, a core API is broken | Yank + superseding release + a CHANGELOG entry and release-note callout. |
| **Low** | Cosmetic, docs-only, a minor non-blocking bug | **Do not yank.** Fix forward in the next normal release. |

### When we publish a security advisory (GHSA)

We open a [GitHub Security Advisory](https://github.com/raeq/disarm/security/advisories)
**only** when the issue is **trivially exploitable by an unauthenticated attacker
remotely** — that is, through untrusted text input, which is disarm's exact use case
(cleaning untrusted text). A bug that requires local access or credentials is still
yanked and fixed forward, but it does not warrant a GHSA. A CVE flows from the GHSA when
one is opened; link it from the yank reason. For private reporting of suspected issues,
see [SECURITY.md](SECURITY.md).

### Per-registry mechanism

disarm ships to several ecosystems; the "yank" verb differs in each. The current
artifact is PyPI; the rest arrive with the `0.10` pure-Rust core (`disarm` on crates.io)
and its bindings.

| Artifact | Mechanism | Destructive? | Notes |
|----------|-----------|--------------|-------|
| **PyPI** (`disarm`) | Yank (PEP 592), with a reason | No — reversible | pip skips it unless someone pins `==`. Never use "Delete release". |
| **crates.io** | `cargo yank --version X` (`--undo` to reverse) | No | Existing `Cargo.lock` still resolves; new dependents blocked. |
| **npm** | `npm deprecate pkg@X "msg"` | No | `unpublish` is only allowed <72h or with no dependents — do not rely on it. |
| **Go** (`pkg.go.dev`) | `retract` directive in `go.mod`, shipped in the next tag | No | The module proxy is immutable; you retract by releasing forward. |
| **RubyGems** | `gem yank -v X` | Pulls from index | More aggressive than PyPI; still cannot re-push the number. |
| **Maven Central** | None — cannot yank or delete | Immutable | Only remedy: publish a fixed version and document it (optional POM relocation). |
| **CRAN** | Submit a corrected version | Old version archived | CRAN archives the superseded release. |

### Communication (every tier ≥ High)

- Prepend `⚠️ YANKED — do not use, see vX.Y.Z+1` to the bad GitHub Release's notes.
- Add a [CHANGELOG.md](CHANGELOG.md) entry under the superseding version explaining the
  fault.
- If the issue meets the GHSA bar, open the advisory and link it from the yank reasons.
- Keep the yank-reason text consistent across every registry the bad version reached.
