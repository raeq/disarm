"""CLI for disarm — fast Unicode transliteration, slugification, and text normalization.

Usage:
    disarm t "café résumé"                        # transliterate
    disarm t --lang de "Ärger"                    # with language
    disarm t --target ru "Moskva"                 # reverse transliteration
    disarm s "Hello World"                        # slugify
    disarm n --form NFKC "ﬁ"                     # normalize
    disarm p --steps "normalize,fold_case" "input" # pipeline
    disarm d "Hello 😀"                           # demojize
    disarm check --name a.py < a.py               # find anomalies in one text
    echo "piped input" | disarm t                 # pipe via stdin
"""

from __future__ import annotations

import argparse
import sys

from disarm import DisarmError, TextPipeline, demojize, normalize, slugify, transliterate


def _read_input(args_text: list[str]) -> str:
    """Read input from positional args or stdin."""
    if args_text:
        return " ".join(args_text)
    if not sys.stdin.isatty():
        return sys.stdin.read().rstrip("\n")
    print("Error: no input provided (pass as argument or pipe via stdin)", file=sys.stderr)
    sys.exit(1)


def cmd_transliterate(args: argparse.Namespace) -> None:
    text = _read_input(args.text)
    result = transliterate(
        text,
        lang=args.lang,
        target=args.target,
        strict_iso9=args.strict_iso9,
        gost7034=args.gost7034,
        tones=args.tones,
    )
    print(result)


def cmd_slugify(args: argparse.Namespace) -> None:
    text = _read_input(args.text)
    kwargs: dict[str, object] = {}
    if args.lang is not None:  # #250 C3: the subparser declared --lang but it was ignored
        kwargs["lang"] = args.lang
    if args.separator is not None:
        kwargs["separator"] = args.separator
    if args.max_length is not None:
        kwargs["max_length"] = args.max_length
    result = slugify(text, **kwargs)  # type: ignore[call-overload]
    print(result)


def cmd_normalize(args: argparse.Namespace) -> None:
    text = _read_input(args.text)
    result = normalize(text, form=args.form)
    print(result)


def cmd_pipeline(args: argparse.Namespace) -> None:
    text = _read_input(args.text)
    steps = [s.strip() for s in args.steps.split(",")]
    kwargs: dict[str, object] = {}
    for step in steps:
        if step == "normalize":
            kwargs["normalize"] = args.form or "NFC"
        elif step == "strip_zalgo":
            # #250 C6: strip_zalgo takes a value (max combining marks per base char).
            kwargs["strip_zalgo"] = args.zalgo_max_marks
        elif step == "digit_policy":
            # #646: a parameter of `confusables`, the way `strip_zalgo` takes a value.
            # The library refuses it without a confusables step, and that error reaches
            # the caller through `main()`'s DisarmError handler.
            kwargs["digit_policy"] = args.digit_policy
        elif step in (
            "transliterate",
            "fold_case",
            "collapse_whitespace",
            "strip_accents",
            "confusables",
            "strip_control",
            "strip_zero_width",
            "demojize",
            "strip_bidi",  # #250 C6: was supported by TextPipeline but unreachable from the CLI
            "strip_pua",  # #911: same, and the reason a composed pipeline kept the PUA
            "strip_plane14",  # #914: the TAG block, reachable only via demojize before
            "strip_invisible_marks",  # #1137: selectors and U+034F, leaving accents
            "resolve_deletions",  # #937, #1252: BS/DEL as a terminal draws them
            # A parameter of `resolve_deletions` rather than a step of its own, and
            # inert without it. Reachable here so the CLI can express the same
            # pipeline the library can (#937).
            "resolve_cr",
            # Also unreachable until #911 went looking. `lang` stays out on purpose: it
            # takes a value, so it needs its own flag rather than a --steps entry.
            "strict_iso9",
            "gost7034",
        ):
            kwargs[step] = True
        else:
            print(f"Error: unknown pipeline step '{step}'", file=sys.stderr)
            sys.exit(1)
    pipe = TextPipeline(**kwargs)  # type: ignore[arg-type]
    print(pipe(text))


def cmd_demojize(args: argparse.Namespace) -> None:
    text = _read_input(args.text)
    result = demojize(text)
    print(result)


#: What `disarm scan` prints since #1253 removed it. The recipe is the docs/cli.md one.
SCAN_REMOVED = (
    "disarm scan was removed in 0.20.0 (#1253): disarm check reads one text from stdin, and "
    "git chooses the files.\n"
    "  git ls-files -z -- '*.py' '*.js' | xargs -0 -n 1 "
    'sh -c \'test -L "$1" || exec disarm check --fail --name "$1" < "$1"\' _'
)


def cmd_check(args: argparse.Namespace) -> None:
    """Check one text from stdin and report what it holds by line and column (#1253).

    Exits through `sys.exit` with the checker's own code, because the contract is the point:
    0 clean, 1 found under `--fail`, 2 a usage error, 3 the text is not UTF-8 or the baseline
    cannot be used. It reads stdin as bytes, not through `_read_input`, which decodes with the
    locale and strips trailing newlines.
    """
    from pathlib import Path

    from disarm._check import EXIT_USAGE, run

    if sys.stdin.isatty():
        print(
            "error: disarm check reads the text from stdin; pipe a file to it, "
            "for example: disarm check --name a.py < a.py",
            file=sys.stderr,
        )
        sys.exit(EXIT_USAGE)
    sys.exit(
        run(
            sys.stdin.buffer.read(),
            name=args.name,
            as_json=args.json,
            as_sarif=args.sarif,
            fail=args.fail,
            baseline=Path(args.baseline) if args.baseline else None,
            out=sys.stdout,
            err=sys.stderr,
        )
    )


def cmd_scan_removed(args: argparse.Namespace) -> None:
    print(SCAN_REMOVED, file=sys.stderr)
    sys.exit(2)


def _add_transliterate_parser(sub: argparse._SubParsersAction) -> None:  # type: ignore[type-arg]
    """Register transliterate subcommand with both long and short names."""
    for name in ("transliterate", "t"):
        p = sub.add_parser(name, help="Transliterate Unicode text to ASCII")
        p.add_argument("text", nargs="*", help="Input text (or pipe via stdin)")
        lang_group = p.add_mutually_exclusive_group()
        lang_group.add_argument(
            "--lang", default=None, help="Language code (e.g. de, ja, zh, auto)"
        )
        lang_group.add_argument(
            "--target",
            default=None,
            help="Reverse transliteration target script (e.g. ru, uk, el)",
        )
        p.add_argument(
            "--strict-iso9",
            action="store_true",
            default=False,
            help="Use strict ISO 9 transliteration",
        )
        p.add_argument(
            "--gost7034", action="store_true", default=False, help="Use GOST 7.034 transliteration"
        )
        p.add_argument(
            "--tones", action="store_true", default=False, help="Include tone marks (Chinese)"
        )
        p.set_defaults(func=cmd_transliterate)


def main() -> None:
    parser = argparse.ArgumentParser(
        prog="disarm",
        description="Fast Unicode transliteration, slugification, and text normalization.",
        epilog=(
            "commands:\n"
            "  transliterate (t)  Transliterate Unicode text to ASCII\n"
            "  slugify (s)        Generate URL-safe slugs\n"
            "  normalize (n)      Unicode normalization (NFC/NFD/NFKC/NFKD)\n"
            "  pipeline (p)       Run a multi-step TextPipeline\n"
            "  demojize (d)       Expand emoji to text descriptions\n"
            "  check              Report the anomalies in one text from stdin\n"
            "\n"
            "examples:\n"
            '  disarm t "café résumé"             transliterate\n'
            '  disarm t --lang de "Ärger"         German rules\n'
            '  disarm t --target ru "Moskva"      reverse to Cyrillic\n'
            '  disarm s "Hello World"              slugify\n'
            '  echo "input" | disarm t             pipe via stdin\n'
            "  disarm check --fail < a.py         gate CI on hidden characters"
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    sub = parser.add_subparsers(dest="command", required=True)

    # transliterate (+ short form "t")
    _add_transliterate_parser(sub)

    # slugify (+ short form "s")
    for name in ("slugify", "s"):
        p = sub.add_parser(name, help="Generate URL-safe slugs")
        p.add_argument("text", nargs="*", help="Input text (or pipe via stdin)")
        p.add_argument("--lang", default=None, help="Language code (e.g. de, ja)")
        p.add_argument("--separator", default=None, help="Separator character (default: -)")
        p.add_argument("--max-length", type=int, default=None, help="Maximum slug length")
        p.set_defaults(func=cmd_slugify)

    # normalize (+ short form "n")
    for name in ("normalize", "n"):
        p = sub.add_parser(name, help="Unicode normalization")
        p.add_argument("text", nargs="*", help="Input text (or pipe via stdin)")
        p.add_argument(
            "--form",
            default="NFC",
            choices=["NFC", "NFD", "NFKC", "NFKD"],
            help="Normalization form (default: NFC)",
        )
        p.set_defaults(func=cmd_normalize)

    # pipeline (+ short form "p")
    for name in ("pipeline", "p"):
        p = sub.add_parser(name, help="Run a TextPipeline with specified steps")
        p.add_argument("text", nargs="*", help="Input text (or pipe via stdin)")
        p.add_argument(
            "--steps",
            required=True,
            help="Comma-separated steps: normalize,transliterate,fold_case,"
            "collapse_whitespace,strip_accents,confusables,strip_control,"
            "strip_zero_width,demojize,strip_bidi,strip_zalgo,strip_pua,strip_plane14,"
            "strip_invisible_marks,resolve_deletions,resolve_cr,digit_policy,"
            "strict_iso9,gost7034",
        )
        p.add_argument("--form", default=None, help="Normalization form for normalize step")
        p.add_argument(
            "--digit-policy",
            default="numeric",
            choices=["numeric", "tr39", "preserve"],
            help="Policy the confusables step folds digits under, for the digit_policy "
            "step entry (default: numeric)",
        )
        p.add_argument(
            "--zalgo-max-marks",
            type=int,
            default=0,
            help="Max combining marks per base char for the strip_zalgo step (default: 0)",
        )
        p.set_defaults(func=cmd_pipeline)

    # demojize (+ short form "d")
    for name in ("demojize", "d"):
        p = sub.add_parser(name, help="Expand emoji to text descriptions")
        p.add_argument("text", nargs="*", help="Input text (or pipe via stdin)")
        p.set_defaults(func=cmd_demojize)

    # check — #1253: one text from stdin; choosing files is the caller's job
    p = sub.add_parser("check", help="Report the anomalies in one text from stdin")
    p.add_argument(
        "--name",
        default="<stdin>",
        help="The name to report the text under, such as its path (default: <stdin>)",
    )
    fmt = p.add_mutually_exclusive_group()
    fmt.add_argument("--json", action="store_true", help="Emit findings as JSON")
    fmt.add_argument(
        "--sarif",
        action="store_true",
        help="Emit SARIF 2.1.0, for GitHub's Security tab and PR annotations (#705)",
    )
    p.add_argument(
        "--baseline",
        metavar="FILE",
        default=None,
        help="Suppress the findings whose fingerprints FILE records",
    )
    p.add_argument(
        "--fail",
        action="store_true",
        help="Exit 1 if anything is found (for CI); 3 if the text is not UTF-8",
    )
    p.set_defaults(func=cmd_check)

    # scan was removed in 0.20.0 (#1253); it says what replaced it and exits 2
    # Every argument is taken as plain text (no "-" prefix), so `scan --fail .` reaches the
    # message rather than an argparse error about `--fail`.
    for name in ("scan", "sc"):
        p = sub.add_parser(name, help=argparse.SUPPRESS, add_help=False, prefix_chars="\0")
        p.add_argument("rest", nargs="*")
        p.set_defaults(func=cmd_scan_removed)

    args = parser.parse_args()

    try:
        args.func(args)
    except (DisarmError, ValueError) as exc:
        # #250 C7: surface API errors (bad --lang/--form, contradictory flags) as
        # a clean message + non-zero exit instead of a traceback, matching the
        # handling already used for unknown steps / missing input.
        print(f"Error: {exc}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
