# Command-Line Interface

disarm provides a command-line tool for transliteration, slugification, normalization, and text processing. It reads from arguments or stdin and writes to stdout, making it composable with other Unix tools.

## Installation

```bash
pip install disarm
```

After installation, the `disarm` command is available:

```bash
disarm t "café"
# cafe
```

You can also run it as a Python module:

```bash
python -m disarm t "café"
```

## Commands

Every command has a short alias for faster typing in pipelines.

| Command | Alias | Description |
|---|---|---|
| `transliterate` | `t` | Convert Unicode text to ASCII |
| `slugify` | `s` | Generate URL-safe slugs |
| `normalize` | `n` | Apply Unicode normalization |
| `pipeline` | `p` | Run multi-step text processing |
| `demojize` | `d` | Expand emoji to text descriptions |
| `check` | | Report the anomalies in one text from stdin |

---

### transliterate (t)

Convert Unicode text to ASCII using language-aware transliteration tables.

```bash
disarm t "café résumé"
# cafe resume

disarm t "Москва"
# Moskva

disarm t "北京市"
# bei jing shi
```

**Options:**

`--lang CODE`
:   Apply language-specific transliteration rules. Use `auto` for script-based detection.

```bash
disarm t --lang de "Ärger über Ölförderung"
# Aerger ueber Oelfoerderung

disarm t --lang auto "Москва"
# Moskva
```

`--target CODE`
:   Reverse transliteration — convert romanized Latin text back to a native script. Mutually exclusive with `--lang`.

```bash
disarm t --target ru "Moskva"
# Москва

disarm t --target el "Athina"
# Αθηνα
```

`--tones`
:   Include tone marks in Chinese pinyin output.

```bash
disarm t --tones "北京"
# běi jīng
```

`--strict-iso9`
:   Use the scholarly ASCII (ISO 9-style) transliteration for Cyrillic. NOTE: ASCII digraphs (zh/ch/sh), not the diacritic ISO 9:1995 standard.

```bash
disarm t --strict-iso9 "Юрий"
# Ûrij
```

`--gost7034`
:   Use GOST R 7.0.34 transliteration for Cyrillic.

---

### slugify (s)

Generate URL-safe slugs from Unicode text.

```bash
disarm s "Hello, World!"
# hello-world

disarm s "Ärger im Büro"
# arger-im-buro

disarm s --lang de "Ärger im Büro"
# aerger-im-buero
```

**Options:**

`--lang CODE`
:   Language-specific transliteration before slugification.

`--separator CHAR`
:   Separator character (default: `-`).

```bash
disarm s --separator "_" "Hello World"
# hello_world
```

`--max-length N`
:   Maximum slug length.

```bash
disarm s --max-length 10 "A very long blog post title"
# a-very-lon
```

---

### normalize (n)

Apply Unicode normalization.

```bash
disarm n "café"
# café  (NFC — composed form, the default)

disarm n --form NFKC "ﬁ"
# fi

disarm n --form NFD "é"
# é  (two codepoints: e + combining acute accent)
```

**Options:**

`--form {NFC,NFD,NFKC,NFKD}`
:   Normalization form (default: `NFC`).

---

### pipeline (p)

Run multiple processing steps in a single pass.

```bash
disarm p --steps "normalize,fold_case,transliterate" "Héllo WÖRLD"
# hello world

disarm p --steps "normalize,strip_accents,fold_case" "Café Résumé"
# cafe resume
```

**Options:**

`--steps STEPS`
:   Comma-separated list of processing steps (required).

Available steps: `normalize`, `transliterate`, `fold_case`, `collapse_whitespace`, `strip_accents`, `confusables`, `strip_control`, `strip_zero_width`, `demojize`, `strip_bidi`, `strip_zalgo`, `strip_pua`, `strip_plane14`, `strip_invisible_marks`, `resolve_deletions`, `resolve_cr`, `digit_policy`, `strict_iso9`, `gost7034`.

`--form FORM`
:   Normalization form when using the `normalize` step.

`--digit-policy {numeric,tr39,preserve}`
:   The policy the `confusables` step folds digits under, applied by the `digit_policy` step entry (default: `numeric`). Refused, with exit 1, when the steps carry no `confusables` (#646).

```bash
disarm p --steps "confusables" "g੦ogle"                                   # GURMUKHI ZERO read as a digit
# g0ogle
disarm p --steps "confusables,digit_policy" --digit-policy tr39 "g੦ogle"  # ...as the letter it resembles
# google
```

---

### demojize (d)

Expand emoji to their text descriptions.

```bash
disarm d "Hello 😀 World 🌍"
# Hello grinning face World globe showing Europe-Africa
```

---

### check

Report every anomaly `inspect_anomalies` finds in one text from stdin, located by line and
column.

```bash
disarm check --name src/auth.py < src/auth.py
# src/auth.py:41:17: bidi: "user\u{202e}gpj.exe" contains a bidirectional control character (U+202E)
# 1 finding(s)

disarm check --fail < notes.md            # exit 1 if anything is found, for CI
disarm check --json --name a.py < a.py    # machine-readable, with line and column
```

`check` reads one stream and nothing else. It walks no directory, runs no subprocess and
guesses at no encoding: choosing the files is the caller's job, and `git ls-files` does it
better. It replaced `disarm scan` in 0.20.0 (#1253). That command's tree walker was where most of its defects were:
- a binary over 2 MiB failed every run;
- padding took a source file out of `--fail`;
- a relative root hid tracked files;
- the scanned tree's own git configuration ran a command.

`disarm scan` now prints the replacement and exits 2.

**What it reads:**

- **Strict UTF-8.** One leading UTF-8 byte order mark is removed. Any other byte that is not
  UTF-8 exits 3 with its offset, and no findings are printed: convert first, for example
  `iconv -f UTF-16 -t UTF-8 < deploy.ps1 | disarm check --name deploy.ps1`.
- **All of it.** A NUL is a character like any other and reports as `control`. Nothing is
  skipped as binary, and there is no size cap: the detector is linear in its input
  (`tests/test_growth_census.py`), and a caller that wants a cap applies it before the pipe.
- **Not a terminal.** With a terminal on stdin, `check` exits 2 and says to pipe a file.

**Options:**

`--name NAME`
:   The name the text is reported under; the default is `<stdin>`. In text output, control,
    format, line and paragraph separator, private-use and surrogate characters in it are written as `\u{XXXX}`,
    as a finding's token is, so a hostile file name cannot recolour or rewrite a report line.

`--json`
:   Emit `{"name": ..., "findings": [...], "baselined": N}`, all ASCII. Each finding carries
    `path` (the name), `line`, `column`, `kind`, `reason`, `token`, `detail` and
    `fingerprint`. `line` and `column` are 1-based, and `column` counts characters, which is
    what an editor's gutter shows, not the byte offsets the library reports.

`--sarif`
:   Emit SARIF 2.1.0, so findings land in GitHub's Security tab and as annotations on the
    pull request that introduced them. Mutually exclusive with `--json`. One rule per kind,
    one result per finding, the name percent-encoded in `artifactLocation.uri`, and
    `columnKind: "unicodeCodePoints"`, since SARIF otherwise counts UTF-16 code units. The
    disarm fingerprint is in `partialFingerprints["disarm/v1"]`.

`--fail`
:   Exit `1` when anything is found. Without it a text with findings still exits `0`, so the
    command can be used to *look* without gating.

`--baseline FILE`
:   Suppress the findings whose fingerprint `FILE` records. They are counted (`N baselined`
    in the summary) and not shown. A file that cannot be read, or is not a version 1
    baseline, exits 3.

### Checking a repository

```bash
git ls-files -z -- '*.py' '*.js' '*.ts' '*.c' '*.h' '*.rs' '*.go' '*.java' '*.md' |
  xargs -0 -P 8 -n 1 sh -c 'test -L "$1" || exec disarm check --fail --name "$1" < "$1"' _
```

- **`git ls-files` chooses the files.** It lists what the project tracks, by name. List the
  extensions your toolchain reads: a file is checked because of what it is called, not because
  of a guess at its bytes, so padding a file cannot take it out of the check.
- **`test -L` skips symlinks**, as `disarm scan` did. `< "$1"` would follow one, and a tracked
  link to `/dev/zero` would never end. A tracked target is checked under its own path.
- **`xargs` fails when any file does.** It exits 123 with GNU `xargs`, or 1 with BSD `xargs`,
  when a file has a finding or is not UTF-8.
- **Cost:** a cold `disarm` process takes about 0.03 s, so this repository's 1,574 tracked files take
  about 6 s with `-P 8`.
- **Run it in your own checkout.** `git ls-files` reads the repository's configuration, so do
  not point it at a tree you do not trust. `check` itself runs nothing.

A baseline lets the check go on before a repository is clean:

```bash
# Once, today: record every current finding.
git ls-files -z -- '*.py' |
  xargs -0 -n 1 sh -c 'test -L "$1" || exec disarm check --json --name "$1" < "$1"' _ |
  jq -s '{version: 1, fingerprints: ([.[].findings[].fingerprint] | unique)}' > .disarm-baseline.json

# In CI, from now on.
git ls-files -z -- '*.py' |
  xargs -0 -P 8 -n 1 sh -c 'test -L "$1" || exec disarm check --fail --baseline .disarm-baseline.json --name "$1" < "$1"' _
```

A baseline written by `disarm scan --write-baseline` still applies, because the fingerprint is
unchanged, as long as `--name` is the path `git ls-files` prints.

### Fingerprints survive an edit

A fingerprint is **the name, what was found, and which occurrence of it this is**, never the
line. The naive identity (file + line + column) breaks on the first commit that inserts a
paragraph, because every finding below the insertion looks new. Keyed on the occurrence index,
inserting text *above* a finding does not raise a second alert for it.

The honest limit belongs beside the rule. Two occurrences of the same finding in one text are
told apart only by their order, so inserting a *second* occurrence above a recorded first
accepts the new one and reports the old. The count stays right and nothing is silently dropped,
but which occurrence is named can swap. The fingerprint uses the name given with `--name`, so a
baseline must be applied with the same names it was written with.

### SARIF levels

A result's level is `anomaly_severity(kind)`, the library's own severity for the kind (#946),
so the writer keeps no map of its own: `smuggled`, a run that decodes to readable text, is
`error`, and every other kind is `warning` (see `anomaly_severity` in the anomaly guide).

### In GitHub Actions

```yaml
- name: Check for hidden characters
  id: check                          # the last step reads this step's outcome
  run: |
    pip install disarm
    mkdir -p sarif
    git ls-files -z -- '*.py' '*.js' '*.ts' |
      xargs -0 -P 8 -n 1 sh -c 'test -L "$1" || exec disarm check --sarif --fail --baseline .disarm-baseline.json --name "$1" < "$1" > "sarif/$(printf %s "$1" | tr / _).sarif"' _
  continue-on-error: true            # the upload below must run even when the check fails

- name: Merge the SARIF files into one run
  if: always()
  run: >-
    jq -s '. as $all | $all[0]
    | .runs[0].results = [$all[].runs[0].results[]]
    | .runs[0].tool.driver.rules = ([$all[].runs[0].tool.driver.rules[]] | unique_by(.id))'
    sarif/*.sarif > disarm.sarif

- name: Upload to the Security tab
  uses: github/codeql-action/upload-sarif@1c5b675653bb5c22dbe9b12b556ec555138e09fd  # v4.38.1
  if: always()                       # ...and this is what makes sure it does
  with:
    sarif_file: disarm.sarif

- name: Fail on new findings
  if: steps.check.outcome == 'failure'
  run: exit 1
```

The detail that matters: **the upload step has to run before any failing exit, or it never
runs at all.** A check that exits 1 and takes the job with it uploads nothing, so the findings
that caused the failure are the ones nobody sees. `continue-on-error` on the check and
`if: always()` on the upload keep the order right; the last step restores the failure. One run
per file is merged into one, because code scanning wants one run per tool and category.

**Exit codes.** Something found is not something unreadable, and the codes keep them apart:

| Code | Meaning |
|---|---|
| 0 | Nothing found, or found without `--fail` |
| 1 | Findings, with `--fail` |
| 2 | Invalid arguments (argparse), a terminal on stdin, or the removed `disarm scan` |
| 3 | The text is not UTF-8, or the `--baseline` file cannot be read or used |

---

## Piping and stdin

All commands accept input from stdin when no positional argument is given. This makes disarm composable with other tools. `check` reads only stdin, and reads it as bytes, so the offsets and lines it reports are the file's own:

```bash
# Process a file
cat names.txt | disarm t

# Chain with other commands
echo "Ünïcödé Tëxt" | disarm t
# Unicode Text

# Slugify each line of a file
while IFS= read -r line; do
    echo "$line" | disarm s
done < titles.txt

# Use with xargs
cat words.txt | xargs -I{} disarm t "{}"

# Combine with sort/uniq for deduplication
cat entries.txt | disarm t | sort -u
```

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | No input provided (no argument and no stdin); for `check`, findings with `--fail` |
| 2 | Invalid arguments (unknown command, bad option) |
| 3 | `check` only: the text is not UTF-8, or the `--baseline` file cannot be read or used (see [check](#check)) |
