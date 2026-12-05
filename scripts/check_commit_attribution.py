#!/usr/bin/env python3
"""Check that a commit credits its authors the way the project's policy says.

`docs/contributing/ai-assistance.md` puts an AI assistant in an `Assisted-by:` trailer,
and only there. A commit fails this check when:

* a `Co-authored-by:`, `Co-developed-by:` or `Signed-off-by:` trailer names an AI tool:
  those claim authorship or certify the DCO, which only a person can do; or
* its author address is at a domain nobody on the project controls: a no-reply domain
  other than GitHub's own, a reserved example domain, or a local host name. GitHub
  credits such a commit to no one, and mail to it reaches a stranger or nobody.

Commits authored by a GitHub App bot (`name[bot]`) are exempt, as in the DCO check.

    python3 scripts/check_commit_attribution.py --range BASE..HEAD   # CI, dco.yml
    python3 scripts/check_commit_attribution.py --message-file FILE  # .githooks/commit-msg

Standard library only: the DCO job runs it on the runner's own Python.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys

#: The trailers that claim a share of the authorship or certify the DCO.
AUTHORSHIP_TRAILERS = ("co-authored-by", "co-developed-by", "signed-off-by")

#: The names AI coding tools go by: a product, or a model identifier such as
#: `claude-opus-5-5` or `gemini-2.5-pro`. Each word after the first must be a product or
#: model word, so a person called Claude Shannon is not one.
_AI_TOOL = (
    r"claude(?:[\s-]+(?:code|opus|sonnet|haiku|fable|instant|latest|[\d.]+))*"
    r"|(?:github[\s-]+)?copilot(?:[\s-]+(?:chat|agent|coding[\s-]+agent|swe[\s-]+agent))?"
    r"|chatgpt|(?:openai[\s-]+)?codex"
    r"|gpt-?[\d.]+[a-z]*(?:[\s-]+(?:mini|nano|turbo|codex|preview|pro))*"
    r"|gemini(?:[\s-]+(?:code[\s-]+assist|cli|pro|flash|ultra|[\d.]+))*"
    r"|aider|cursor(?:[\s-]+agent)?|tabnine|codeium|windsurf"
    r"|amazon[\s-]+q(?:[\s-]+developer)?|codewhisperer"
)

#: What may follow a tool's name: a model or note in brackets, the `[bot]` of an app
#: account, then anything after `:`, `/` or `@` (the `Assisted-by` form
#: `Claude Code:claude-opus-5-5`, a provider path, a model version).
_AI_SUFFIX = r"(?:\s*(?:\([^()]*\)|\[[^\[\]]*\]))*(?:\s*[:/@].*)?"

#: How AI coding tools sign trailers, by name. Anchored to the whole name: a tool's
#: name, then only the suffixes above.
AI_NAMES = re.compile(rf"(?:{_AI_TOOL}){_AI_SUFFIX}", re.IGNORECASE)

#: The addresses those tools commit under, whatever name is given with them.
AI_ADDRESSES = re.compile(
    r"(?:noreply@anthropic\.com|claude@anthropic\.com|noreply@openai\.com"
    r"|copilot@github\.com|\d+\+copilot@users\.noreply\.github\.com|cursoragent@cursor\.com)",
    re.IGNORECASE,
)

_TRAILER = re.compile(r"^\s*([A-Za-z][A-Za-z-]*)\s*:\s*(.+?)\s*$")
_IDENT = re.compile(r"(.*?)\s*<([^<>]*)>\s*")


def names_an_ai_tool(value: str) -> bool:
    """Whether a trailer's `Name <email>` (or bare name) is an AI tool's."""
    match = _IDENT.fullmatch(value)
    name, address = (match.group(1), match.group(2)) if match else (value, "")
    return bool(AI_ADDRESSES.fullmatch(address.strip()) or AI_NAMES.fullmatch(name.strip()))


#: GitHub's own no-reply domain, which does credit a commit to its account.
GITHUB_NOREPLY = "users.noreply.github.com"

#: Labels that make a domain a no-reply address when they come first.
_NOREPLY_LABELS = {"noreply", "no-reply", "donotreply", "do-not-reply"}

#: Reserved or local-only: RFC 2606 and RFC 6761 names, mDNS, and common LAN suffixes.
_RESERVED_DOMAINS = {"example.com", "example.net", "example.org"}
_RESERVED_SUFFIXES = {"example", "invalid", "localhost", "test", "local", "localdomain", "lan"}


def is_bot(author: str) -> bool:
    """`name[bot] <...>`: a GitHub App's commit, exempt as in `dco.yml`."""
    return "[bot] <" in author


def message_problems(message: str) -> list[str]:
    """What is wrong with a commit message's attribution, one line per problem."""
    problems = []
    for line in message.splitlines():
        match = _TRAILER.match(line)
        if not match or match.group(1).lower() not in AUTHORSHIP_TRAILERS:
            continue
        if names_an_ai_tool(match.group(2)):
            problems.append(
                f"`{line.strip()}` names an AI tool. Credit an assistant in an "
                "`Assisted-by:` trailer instead (docs/contributing/ai-assistance.md); "
                "authorship and the DCO sign-off belong to people."
            )
    return problems


def _domain_problem(domain: str) -> str | None:
    domain = domain.lower().rstrip(".")
    if domain == GITHUB_NOREPLY or domain.endswith("." + GITHUB_NOREPLY):
        return None
    labels = domain.split(".")
    if len(labels) < 2:
        return "is a bare host name, not a mail domain"
    if labels[0] in _NOREPLY_LABELS:
        return (
            f"is a no-reply domain, and not GitHub's ({GITHUB_NOREPLY}), so GitHub "
            "credits the commit to no account"
        )
    if domain in _RESERVED_DOMAINS or labels[-1] in _RESERVED_SUFFIXES:
        return "is a reserved or local-only domain"
    return None


def author_problems(author: str) -> list[str]:
    """What is wrong with an author identity `Name <email>`, one line per problem."""
    if is_bot(author):
        return []
    match = re.fullmatch(r"(.*?)\s*<([^<>]*)>", author.strip())
    if not match or "@" not in match.group(2):
        return [f"author `{author}` has no mail address"]
    domain = match.group(2).rsplit("@", 1)[1]
    reason = _domain_problem(domain)
    if reason is None:
        return []
    return [
        f"author `{author}`: `{domain}` {reason}. Commit as an address you control, "
        f"such as your GitHub no-reply address (ID+login@{GITHUB_NOREPLY})."
    ]


def _git(*args: str) -> str:
    return subprocess.run(  # noqa: S603 — fixed argv, no shell
        ["git", *args], capture_output=True, text=True, check=True
    ).stdout


def check_range(revisions: str) -> int:
    """Check every commit in `revisions` (`BASE..HEAD`); return the number that fail."""
    failed = 0
    for sha in _git("rev-list", revisions).split():
        author = _git("show", "-s", "--format=%an <%ae>", sha).strip()
        if is_bot(author):
            print(f"skip {sha[:12]}  {author} (bot)")
            continue
        message = _git("show", "-s", "--format=%B", sha)
        problems = author_problems(author) + message_problems(message)
        if not problems:
            print(f"ok   {sha[:12]}  {author}")
            continue
        failed += 1
        subject = message.splitlines()[0] if message else ""
        print(f"fail {sha[:12]}  {subject}")
        for problem in problems:
            prefix = "::error::" if os.environ.get("GITHUB_ACTIONS") else "  "
            print(f"{prefix}Commit {sha[:12]}: {problem}")
    return failed


def check_message_file(path: str) -> int:
    """The `commit-msg` hook: the message being written, and the author git will record."""
    with open(path, encoding="utf-8") as fh:
        message = fh.read()
    ident = _git("var", "GIT_AUTHOR_IDENT").strip()
    # `Name <email> 1733400000 +0000`: drop the timestamp.
    author = re.sub(r"\s+\d+\s+[+-]\d{4}$", "", ident)
    problems = author_problems(author) + message_problems(message)
    for problem in problems:
        print(f"commit-msg: {problem}", file=sys.stderr)
    return len(problems)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--range", help="a revision range, BASE..HEAD")
    group.add_argument("--message-file", help="the commit message file a commit-msg hook gets")
    args = parser.parse_args()
    if args.range:
        failed = check_range(args.range)
        if failed:
            print(
                f"{failed} commit(s) do not follow docs/contributing/ai-assistance.md. Amend "
                "them (`git commit --amend --author=...`, or `git rebase -i` and edit the "
                "trailers) and push again."
            )
        return 1 if failed else 0
    return 1 if check_message_file(args.message_file) else 0


if __name__ == "__main__":
    sys.exit(main())
