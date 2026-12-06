# Test architecture

Tests are organized into three tiers. Every pull request runs Tier 1, and a small
derandomized pass of Tier 2. The full Tier 2 runs nightly, and Tier 3 runs weekly and
before every release. Please run at least Tier 1 locally before opening a PR.

## Tier 1 — CI (fast, deterministic)

What every PR must pass. Mirrors `.github/workflows/ci.yml`.

```bash
# Rust unit + integration (~1,025 tests across 23 binaries plus 12 doctests), with
# every feature group. CI also runs `--no-default-features` and the defaults.
# `--all-features` does not build: it takes in the Python-linking extension-module.
PYO3_PYTHON=$(which python3) cargo test --features keys,emoji,fuzzy,encoding

# Python deterministic tests (~4,490). Since #658 this is what bare `pytest` runs.
pytest

# The serial tier: wall-clock tests that cannot share the box (#997 review).
pytest -m serial -n 0
```

CI's own command is `pytest tests/ --ignore=tests/test_typing.py -m "not formal and
not hypothesis and not serial"`, followed by the serial tier in a step of its own, so
the two marker expressions are **not** identical — the local default also carries
`not slow`. Nothing in that tier executes under CI conditions
regardless: measured with `CI=1` and no `bench` extra, all five slow tests skip. The
executed set matches; the expression does not, and a green local run means what a
green CI run means for that reason rather than by definition.

Counts were stale in both directions before #658 and are worth stating measured
rather than approximated, because they are how a reader notices a tier stopped
running. The three opt-in tiers below are excluded from the default by `addopts`
and each is one command away.

The Python half also runs on every CPython the package supports, 3.11 to 3.15, on Linux,
macOS and Windows: one abi3 wheel per OS, built once and tested under each version. A
few tests read the host's `unicodedata`, whose UCD differs by CPython version (14.0.0 in
3.11, 17.0.0 in 3.15). Where a test's figure holds only for some of those tables, it says
which and skips on the others; the `test` job's 3.12 still checks it.

Other guards skip where a tool is missing (git, bash, jq, node, cargo), or on Windows,
where a Linux runner's bash script cannot run. Every pytest run in CI prints its skip
reasons (`-rs`), so a guard that fires on a runner that has the tool shows in the log. One
check, `cargo package --list --offline` in `test_crate_package.py`, can run only in the
`test` job, whose wheel build fills cargo's cache. That job sets
`DISARM_REQUIRE_CARGO_LIST=1`, which turns the check's skip into a failure.

`build.rs` compile-time assertions are always on at zero runtime cost: they assert that
every transliteration table value is ASCII, that the `tr39` digit-policy override values
are ASCII (#587), and that entry counts match expectations. If one fails, `cargo build`
fails.

### Drift gates

Four checks in Tier 1 guard something a normal test cannot: they compare a *generated or
published artifact* against the source of truth, so they fail when the two drift apart
rather than when behaviour is wrong. Each exists because the drift they catch happened.

| Gate | Guards | Fails when |
|---|---|---|
| `bindings/cabi/disarm.h` diff (`C ABI (safer-ffi)` job) | The committed C header | An exported signature changes without the header being regenerated (#580) |
| `tests/test_doc_table_counts.py` | 32 documented row counts across 16 files | A table is regenerated and prose still quotes the old figure (#591) |
| `build.rs` ASCII assertions | Generated table values | A generated value is non-ASCII, against #341's contract (#587) |
| `JvmSignatureTest` (`Java binding (JDK …)` job) | Published JVM signatures | A Kotlin default argument deletes an arity that shipped (#588) |

Two of them read a build product rather than source text, which is the point:
`JvmSignatureTest` reflects over the compiled facade, and the header gate diffs the
regenerated header. Source-level assertions would not have caught either defect.

**When you regenerate a table, read the data diff, not just the test output.** A change to
`gen_confusables.py` can silently *remove* rows, and a passing suite does not prove it
did not — that is how an over-broad filter deleted `Ç → C` during #593.

### The growth census

`src/limits.rs` tells callers that every operation is linear in its input (#80). Four detector
rules broke that for years while the suite was green, because only `normalize` had a growth test
(#1246). Three files now hold the claim, and together they take under two seconds of one worker:

- `tests/test_growth_census.py` probes every callable in `disarm.__all__`, every profile from
  `list_profiles()` and `disarm check`'s line and column lookup, on twenty input shapes, plus a run of
  every character in `fuzz/seeds/` and every seed with its spaces removed. One call on the large
  input is compared with sixteen calls on an input a sixteenth its size, timed with
  `time.thread_time` so other xdist workers do not move it. Linear work reads about 1x, quadratic
  work about 16x, and the bound is 4x.
- `tests/detector_growth.rs` repeats the probe in Rust over `api::has_anomalies` and
  `api::inspect_anomalies`.
- `tests/test_no_front_insert.py` fails on a new `.insert(0, ..)` in `src/`.

The census is read from the public API, not written out. A new function that takes one text is
probed with no edit. One that takes more fails `test_every_public_function_is_probed_or_exempt`
until it has a `CALLS` entry, saying how to call it, or an `EXEMPT` entry, saying why it is not
probed. The iai gate has detector rows too, at 16 KB, so every push to `main` measures them in
instructions.

### The iai estimated-cycles gate

`benchmarks/bench_iai.rs` runs each benchmark once under Valgrind's Callgrind and counts
instructions and estimated cycles. The harness is gungraun, which was iai-callgrind
until 0.17.0; the bench and the gate keep the `iai` name, because the required check
has it. The counts are deterministic, so the required
`iai estimated-cycles gate` fails a pull request that costs more than 5% estimated cycles
against its merge base. Run it the way CI does:

```bash
# needs valgrind and: cargo install gungraun-runner --version 0.20.1 --locked
git checkout --detach origin/main
CARGO_PROFILE_BENCH_STRIP=false cargo bench --no-default-features --features keys --bench bench_iai -- --save-baseline=base
git checkout -
cargo bench --no-default-features --features keys --bench bench_iai -- \
  --baseline=base --callgrind-limits="EstimatedCycles=5%" --save-summary=json
python3 scripts/check_iai_nonzero.py target/gungraun
```

On a machine with no Valgrind, `cargo test --features keys --bench bench_iai` runs
each benchmark once and measures nothing: gungraun's test mode, which still needs
`gungraun-runner` on the `PATH`. It shows that a benchmark runs, not what it costs.

**A zero is not a measurement.** Callgrind counts only inside the benchmark function, which
it finds by symbol, so a stripped binary measures 0. `[profile.release]` strips, and the
benches inherited it, so from #893 the gate compared 0 against 0 and passed everything.
`[profile.bench]` now keeps symbols, `CARGO_PROFILE_BENCH_STRIP=false` covers a merge base
from before that, and `scripts/check_iai_nonzero.py` fails the gate on any zero, on
either side of the comparison.

## Tier 2 — Hypothesis / property-based (opt-in)

Property-based / fuzz tests across the Unicode input space. **587 tests, ~67s on a
release build** — the figures here read "~440 / ~40s" until #658 measured them.

```bash
pytest -m hypothesis
```

Bare `pytest` used to include these, which meant a contributor paid the tier on
every local run while no CI job ran it. `nightly-hypothesis.yml` runs it at 03:17
UTC with a freshly generated seed and a 10× oracle budget, which explores more
input space than one more fixed-seed pass ever did. Run it locally when you touch
the input-handling boundary; the nightly is the safety net.

Every pull request also runs the whole tier, small, in the `test` job:

```bash
pytest -m "hypothesis and not serial" --hypothesis-profile=pr -n auto --dist loadfile
```

The `pr` profile in `tests/conftest.py` is derandomized, so each push replays the same
examples and a failure reproduces from that command alone. Most tests pin `max_examples`
in their own `@settings`, which a profile cannot lower, so under this profile the
conftest caps every test at `PR_MAX_EXAMPLES` (50): 549 tests in about 4s on four local
workers. It catches a property a change breaks outright; the nightly searches for the
rare input.

Until the #997 review the nightly was a fixed-seed pass, twice over.
`--hypothesis-seed=random` is not a request for a random seed: Hypothesis tries
`int()` on it and, failing, seeds with the string `"random"` — the same every night.
And on GitHub Actions no seed would have helped: Hypothesis loads its own `ci` profile
whenever `CI` is set, and that profile's `derandomize=True` makes every test ignore
`--hypothesis-seed`. The workflow now generates a seed, logs it (and quotes it in the
failure issue), and runs under a `nightly` profile registered in `tests/conftest.py` —
the `ci` settings minus `derandomize`. To reproduce a nightly failure:

```bash
pytest -m hypothesis --hypothesis-profile=nightly --hypothesis-seed=<seed from the log>
```

The workflow files one of two rolling issues. *Nightly Hypothesis run failed* means the
test step failed, so a falsifying example is in the log. *Nightly Hypothesis run did not
reach a verdict* means another step failed, such as the toolchain download behind #1120,
and there is no example to reproduce.

## Tier 2b — Expensive, opt-in (`slow`)

```bash
pytest -m slow
```

The `slow` marker existed, described itself as deselectable, and nothing deselected
it (#658) — so it had no effect and everyone paid it. Both things it covers are
gated elsewhere:

- `test_cabi_header_drift` mirrors the `cabi` CI job and skips under `CI`. It costs
  a cold `cargo` build — about 25s — on the first run after a Rust change, and it
  appends a `[patch.crates-io]` block to `bindings/cabi/Cargo.toml` that an
  interrupted run leaves behind.
- `test_performance_claims`' ratio floors need the pinned comparators from the
  `bench` extra and skip without them. They also fail against a debug
  `maturin develop` build, which is a false alarm rather than a regression. They read
  a wall clock, so they are `serial` as well: run them with `pytest -m serial -n 0`.

## The suite runs in parallel by default

`-n auto --dist loadfile` is in `addopts`, so bare `pytest` already uses every core.
Pass `-n 0` to turn it off when you want a debugger, or a stable test order — or when
you are running one small file. Worker startup is about 0.6s, which a whole suite
repays many times over and a single file does not. On ten cores,
`tests/test_transliterate.py` (439 tests) takes 0.89s under `-n auto` and 0.25s under
`-n 0`. (An earlier version of this section said a single file was, if anything,
faster in parallel; it was measured on a file heavy enough to hide the startup.)

**`--dist loadfile` is not optional.** `register_lang` mutates process-global state
that cannot be undone, so tests must stay grouped by file; per-file distribution
preserves that.

Measured on four cores, without coverage:

| | serial | `-n 2` | `-n auto` |
|---|---:|---:|---:|
| whole suite | 93.4s | 65.2s | **35.1s** |

An earlier version of this section reported serial 6.1s and concluded `auto`
over-provisions and CI should stay serial. That was true of a six-second suite and
stopped being true as it grew — the advice outlived its measurement by enough to cost
about a minute a run. If you change the suite's shape, re-measure this table rather
than trusting it.

`--dist loadgroup`, pinning only the modules that touch process-global state so the rest
distribute per test, looks like it should beat `loadfile` and does not: 45.0s, and it
fails `test_docs_index_drift`, whose tests depend on sharing a worker.

**Coverage, not the test count, is most of CI's wall clock.** `COVERAGE_CORE=sysmon`
puts coverage.py on CPython 3.12's `sys.monitoring` rather than its `settrace` hook —
120.4s against 34.6s here, with the measurement identical to the statement. CI sets it
on the test job; it needs 3.12, so it is not set in `pyproject.toml`, where a
contributor on 3.11 would meet a fallback warning.

**Anything that spawns pytest per file must pass `-n 0`.** `scripts/run_doc_tests.py`
runs one pytest process per doc page, several at once; each inherited `-n auto` and
started a full set of workers to run a handful of examples — 34.8s for the whole run,
against 5.8s with `-n 0`. Use `-n 0`, not `-p no:xdist`: unloading the plugin leaves
the `-n auto` in `addopts` as an unrecognised option.

### The `serial` tier

A test that measures wall-clock parallelism cannot run beside xdist workers. #70's
GIL-release guard asserts that two threads finish two batches faster than one thread
can, which needs an idle core, and under `-n auto` every core has a worker on it. It
used to skip itself in that case — correct, and it meant CI, which runs `-n auto`, never
ran it at all.

Those tests are marked `@pytest.mark.serial`. `addopts` deselects them, CI's parallel
step deselects them in its own `-m`, and a separate CI step runs `pytest -m serial -n 0`
with the runner to itself. `tests/test_serial_tier.py` fails if any of the three goes
missing. Locally, run `pytest -m serial -n 0`. The guard counts the cores in the
process's affinity mask (`taskset`, a container's cpuset), not the host's, and still
skips below two.

The same holds for any test that times itself with a wall clock and asserts on the
result. On a loaded runner it measures the other workers along with the code, and the
linearity bound on `normalize` in `test_cve_vectors.py` once failed that way on a matrix
leg with no change to the code. So every test that reaches `time.perf_counter`,
`time.monotonic`, `time.time` or `timeit` is `serial` too, and
`test_every_test_that_reads_a_wall_clock_is_serial` reads the source of `tests/` with
`ast` to fail one that is not. It follows a test into the helpers of its own module,
its class's methods and the fixtures it names. The CPU clocks, `time.thread_time` and
`time.process_time`, count only this thread's or process's time, so other workers do
not move them: `test_growth_census.py` uses `thread_time` and runs in parallel. The
Hypothesis runs say `not serial` as well, since a Hypothesis module can hold a timed
test.

## Don't let a stray virtualenv into the corpus

Two modules walk the whole tree — `test_code_context_profile` and
`test_tree_invisible_characters` — and both filter it through `conftest.in_skipped_dir`,
which finds virtual environments by `pyvenv.cfg` rather than by the name `.venv`. An environment called `venv/`,
`env/`, `.tox/` or `.venv312/` would otherwise put site-packages in the corpus: slower,
and a false positive waiting for the first dependency that ships a literal bidi control
in a fixture.

Three details, each of which was once wrong:

- An environment is a **path**, not a name. A file is skipped when one of the detected
  directories contains it, so tox's `.tox/docs` does not take this repository's `docs/`
  with it.
- Skip names are matched against the path **inside the repository**, never the absolute
  one. Matching the absolute path emptied the corpus of any checkout under a directory
  called `build`, `tmp` or `pkg`.
- `.venv` is still skipped **by name** at any depth, alongside the marker: a conda
  environment has no `pyvenv.cfg`, and the marker search only goes two levels down.

`tests/test_corpus_excludes_virtualenvs.py` runs each module's own collector over
synthetic trees for all of this, so it checks the property on every run — including CI,
where there is no virtual environment in the checkout to catch.

## Tier 3 — Formal / pre-release (gated, opt-in)

Exhaustive enumeration — every Hangul syllable (11,172), the full BMP (63,488 code
points) both bare and crossed with composing marks, all CJK ideographs, 15 Indic blocks
— plus the seven formalized invariants (I1–I7). `.github/workflows/tier3.yml` runs the
same set before every release, every Sunday at 04:41 UTC, and on demand
(`workflow_dispatch`). A scheduled failure opens an issue, *Weekly Tier 3 run failed*,
that names the failed steps; *Weekly Tier 3 run did not reach a verdict* means a step
other than the tests failed.

Three of these now run in **PR CI** rather than only here (#658): the
transliterate, grapheme and width targets cost 0.62s against a profile the `test`
job has already built, so a regression in them surfaces on the pull request that
caused it. `width_conformance` was in no workflow and no documented gate before
that, so nothing had ever run it.

The three of them in one invocation, which is how CI runs them — each
`cargo test` repeats metadata resolution, so three invocations cost more than
three times the test time suggests:

```bash
# exhaustive_transliterate (16 tests), exhaustive_grapheme (#174, 4),
# width_conformance (#224, 1). All #[ignore]d; all also run in PR CI.
cargo test --no-default-features \
  --test exhaustive_transliterate \
  --test exhaustive_grapheme \
  --test width_conformance \
  -- --ignored

# Confusables on the Layer-2 API: the BMP crossed with composing marks, checked for
# idempotence and for output that is still confusable (#586). Deliberately separate
# from the lib-level sweep below, which tests Layer 1 — testing the layer beneath the
# one the bindings call is how #586 survived a year. The same file sweeps
# `skeleton_key` for idempotence over every scalar, and over the BMP crossed with
# every composing mark with and without a control between (F1 of the Lean model in
# formal/lean/Confusables). Under --release that is about a minute; the fold sweeps
# alone take about a second.
cargo test --no-default-features --release \
  --test exhaustive_confusables -- --ignored

# The anomaly detector gives NFC and NFD spellings one verdict, over every Unicode scalar
# alone and in seven contexts (Finding 3 of the Lean model in formal/lean/Detection).
# PR CI runs the normalization-active subset from the same file. --release keeps it
# near 20s.
cargo test --no-default-features --release \
  --test exhaustive_anomalies -- --ignored

# Lib-level ignored tests: the Layer-1 fold∘compose gate (#522) and the presets
# non-ASCII fast-path sweep, both unreachable from an integration test.
cargo test --no-default-features --release --lib -- --ignored

# Python formal tier (27 tests, 16 of them the invariants I1-I7)
pytest -m formal

# Docs site — --strict fails on broken internal links and missing-nav pages.
# CI's docs.yml runs this too, but is path-filtered (docs/**, mkdocs.yml,
# python/disarm/**), so a version-bump-only release PR never triggers it.
pip install --require-hashes -r requirements/docs.txt
mkdocs build --strict
```

> **Please don't remove** `#[ignore]`, `@pytest.mark.formal`, or
> `@pytest.mark.hypothesis` from these tests. The markers keep them out of the default
> run and the fast PR jobs; CI runs each tier in a job of its own. If you add new
> property-based tests, mark them with `pytestmark = pytest.mark.hypothesis`.

## Fuzzing, coverage and mutation testing (report only)

Three tools that measure the suites above rather than add to them. None is in *All checks
passed*: each is a search or a measurement, and a red result is a report for a human.
The baselines are in `docs/architecture/testing-guarantees.md`.

### Fuzzing

`fuzz/` is a cargo-fuzz crate outside the root package (its own `[workspace]`; the root
`include` list keeps it out of `cargo package`). Nine targets, one per surface:
`decode_bytes` takes raw bytes; the others take `TEXT [0xFF OPTIONS]`, lossy-decoded,
with `0xFE` as a three-byte escape into ranges the library treats specially
(`fuzz/src/lib.rs`). Every target asserts documented properties, not just the absence of
a panic: idempotence where it holds, `has_anomalies` against `inspect_anomalies`, the
`sanitize_filename` postconditions, the carrier round trips of `decode_smuggled`, I1-I3
and I7, strict decoding against lenient. Where a model in `formal/` found a property
false and the finding is open, the target says so and does not assert it.

```bash
rustup toolchain install nightly-2026-09-01 --profile minimal
cargo install cargo-fuzz --version 0.13.2 --locked
RUSTUP_TOOLCHAIN=nightly-2026-09-01 bash fuzz/run.sh             # every target, 60 s each
RUSTUP_TOOLCHAIN=nightly-2026-09-01 FUZZ_SECONDS=600 bash fuzz/run.sh presets
```

`fuzz/run.sh` reads the committed seeds (`fuzz/seeds/unicode`, `fuzz/seeds/bytes`,
regenerated by `python3 fuzz/gen_seeds.py` from the key-stability corpus and the formal
findings' witnesses) and writes the corpus it grows and any failing input under
`fuzz/corpus/` and `fuzz/artifacts/`, both gitignored. Replay a failure with
`RUSTUP_TOOLCHAIN=nightly-2026-09-01 cargo fuzz run <target> fuzz/artifacts/<target>/<file>`,
then reproduce it through the public API before calling it a bug. An oracle that turns
out to overclaim is weakened in its target with a comment naming the finding, never
deleted silently. `fuzz.yml` runs every target for 60 s on a pull
request that touches `src/`, `build.rs`, `codegen/`, `Cargo.toml` or `fuzz/`, and for 15 minutes each
nightly, uploading `fuzz/artifacts/` when one fails.

### Coverage

```bash
rustup component add llvm-tools-preview --toolchain nightly-2026-09-01
cargo install cargo-llvm-cov --version 0.9.1 --locked
cargo +nightly-2026-09-01 llvm-cov --features keys,emoji,fuzzy,encoding --branch --lcov --output-path lcov.info
python3 scripts/coverage_summary.py lcov.info    # Markdown, lowest-covered module first
```

Branch coverage needs nightly; on stable, drop `--branch`. `coverage.yml` runs this on
pull requests that touch the core and on `main`, writing the table to the job summary
and uploading `lcov.info`. The Python package is measured where it already was, by
`pytest-cov` in the `test` job of `ci.yml`, which writes its table to that job's
summary. No threshold: set one, if ever, from a few weeks of reports.

### Mutation testing

```bash
cargo install cargo-mutants --version 27.1.0 --locked
cargo mutants -f src/hostname.rs --jobs 2       # one module; the whole crate takes hours
```

`.cargo/mutants.toml` excludes the generated tables and the PyO3 shims and sets the
timeouts. `mutants.yml` runs weekly and on demand over `anomalies`, `invisibles`,
`confusables`, `filename`, `smuggled` and `hostname`, one job each, and reports caught,
missed and timed-out mutants in the job summary. A missed mutant is a line no Rust test
asserts; read `mutants.out/missed.txt` before writing the test, since some are
equivalent mutants that no test could kill. cargo-mutants runs `cargo test` only, so
behaviour asserted by nothing but the Python suite shows up as missed: that is a
finding too, since the Node, Ruby, Java and C bindings reach the same code without it.
