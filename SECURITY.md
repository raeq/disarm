# Security Policy

disarm provides **building blocks for adversarial-text defense** — it is a
defense-in-depth layer, **not a complete control**. Before relying on it in a security
context, and before reporting a "bypass," please read the
**[Threat Model](THREAT_MODEL.md)**: it defines precisely what these mechanisms do, what
is **out of scope by design**, and how we distinguish a **vulnerability** from a **known
limitation**.

## Supported versions

Security fixes are released against the **latest published minor series** — on PyPI and the
other registries disarm ships to (crates.io, npm, RubyGems, Maven Central). Older minor
series are not maintained; upgrade to the current minor to receive fixes.

| Version | Supported |
|---------|-----------|
| Latest published minor series | Yes |
| Any older minor series        | No  |

The window is stated as a **rule, not a pinned version**, so it cannot silently go stale on a
release. For what a version number means and how releases are cut, see
[RELEASING.md](https://github.com/raeq/disarm/blob/main/docs/RELEASING.md).

## Reporting a vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Report privately via GitHub
[Security Advisories](https://github.com/raeq/disarm/security/advisories/new). disarm has
one maintainer, who aims to acknowledge a report within **5 business days** and to publish
a fix for a confirmed issue within **30 days**. One person's absence can delay either, so
when a deadline is at risk the advisory thread says so rather than going quiet.

Please include:
- A description of the issue
- A minimal reproduction (input → actual output → expected output)
- Which documented behavior or invariant you believe is violated

### What makes a report actionable

disarm has one maintainer, so a report that can be **reproduced in minutes** is the
difference between a same-week fix and a thread that goes nowhere. A strong report
has a runnable reproduction (the exact input, the actual output, and the expected
output) and points at the **specific** documented invariant or mechanism in the
[Threat Model](THREAT_MODEL.md) that it violates.

AI tools are fine for finding and writing this up — but please **run the reproduction
yourself before submitting** and confirm it holds against the latest release. A
speculative "there may be a buffer overflow / use-after-free here" with no reproduction,
no triggering input, and an author who can't answer follow-up questions is not a report
we can act on, and we will close it without an extended back-and-forth. This library
forbids `unsafe` crate-wide, and no-panic and linear-time behaviour are covered by
property-based tests: 166 `proptest` properties on every pull request, 23 Hypothesis
fuzz tests over arbitrary text and bytes nightly, and 19 falsifying examples pinned
across 6 committed regression corpora. So memory-safety claims in particular need a
concrete trigger.

If you're not sure whether your finding is a vulnerability or an out-of-scope
limitation, that's fine — say so, and lean toward reporting. We would rather triage a
known limitation than miss a real invariant failure.

## What we treat as a vulnerability

A case where disarm fails to do what the [Threat Model](THREAT_MODEL.md) says it does —
for example a documented invariant failing (`normalize_confusables` emitting a code point
the bundled table maps to the target; a documented bidi/zero-width code point not stripped;
an idempotence violation), a panic / memory-safety issue / super-linear blowup, or
`is_suspicious_hostname` failing to flag a label despite a mixed-script or bundled-table confusable condition it claims to detect.

A "bypass" that depends on an **out-of-scope** item (most commonly a confusable that is
simply not in the bundled TR39 data, a whole-script spoof, or a multi-character confusable)
is a **known limitation, not a vulnerability** — but such reports are still **welcome as
coverage/enhancement requests**. Expanding the bundled data is how this layer improves.

## Mechanisms (what is security-relevant)

disarm is a pure, in-process text-transformation library: no network access, no
filesystem writes, no code execution. Security-relevant mechanisms — described as
mechanisms, not guarantees:

- **TR39 confusable mapping** — `normalize_confusables` / `is_confusable` map characters in
  the bundled Unicode TR39 table to a target script (coverage = that table).
- **Bidi / zalgo / zero-width stripping** — remove the enumerated control, combining-mark,
  and invisible code points.
- **Hostname / IDN analysis** — `is_suspicious_hostname` flags mixed-script labels and
  bundled-table confusables (not whole-script spoofs); a not-suspicious result is not a
  safety guarantee.
- **Filename sanitization** — `..` / path-separator handling for safer filenames.
- **Encoding detection** — `chardetng` / `encoding_rs` (Mozilla); no arbitrary code paths.
- **`disarm check`** — the command line reads one text from stdin and reports its anomalies.
  It starts no subprocess and reads no file but a `--baseline` the caller names; choosing
  which files to check is the caller's. `disarm scan`, which it replaced, ran `git`
  inside the tree it was given, and 0.16.0 to 0.19.0 are affected: see `THREAT_MODEL.md`.

## Runtime dependencies

The core links nine crates from crates.io at run time. Six are in every build; `idna` comes
with the `hostname` feature, which is on by default, and `encoding_rs` and `chardetng` with
`encoding`. Each is held to the policy under *Supply-chain assurance* below.

| Crate | Used for |
|---|---|
| `aho-corasick` | multi-pattern matching for registered replacements and the contraction step |
| `bitflags` | the step set of a text pipeline |
| `chardetng` | guessing the charset of a byte buffer (`detect_encoding`) |
| `encoding_rs` | decoding bytes in a named charset (`decode_to_utf8`) |
| `idna` | UTS#46 and Punycode decoding for `is_suspicious_hostname` |
| `phf` | the perfect-hash lookup tables that `build.rs` generates from the bundled data |
| `thiserror` | the error type |
| `unicode-normalization` | NFC, NFD, NFKC and NFKD |
| `unicode-segmentation` | grapheme cluster and word boundaries |

Two more are optional and off by default: `pyo3`, which only the Python extension
(`extension-module`) builds, and `log`, behind the `log` feature.

## Supply-chain assurance

What is attested for consumers of the published artifacts, and how to verify it:

- **Dependency policy gate (CI).** Every PR runs `cargo audit` (RustSec advisories)
  and `cargo deny check licenses bans sources` (license allow-list, banned/wildcard
  crates, and registry/source restrictions — only crates.io is trusted). Both are
  part of the required *All checks passed* merge gate. The policy lives in
  `deny.toml`.
- **SBOM.** Each GitHub Release carries a CycloneDX software bill of materials
  (`*.cdx.json`) of the full Rust dependency graph, so downstream users can
  mechanically audit the dependency tree of a given release. Generated by
  `cargo cyclonedx` in the release workflow.
- **Build provenance (PEP 740).** Wheels and the sdist are published to PyPI via
  OIDC **Trusted Publishing**, and each distribution carries a signed PEP 740
  attestation binding it to this repository, the publishing workflow, and the
  exact commit — no long-lived PyPI API token exists. Verify a downloaded
  distribution with:

  ```bash
  pip install pypi-attestations
  python -m pypi_attestations verify pypi --repository https://github.com/raeq/disarm disarm-<version>-*.whl
  ```

  (PyPI also surfaces the attestation/provenance on each file's page.)

- **The pipeline that produces these artifacts.** Which job can publish to which
  registry, what runs beside each credential, and the registry and repository settings
  the maintainer configures are in `docs/security/supply-chain.md`.
