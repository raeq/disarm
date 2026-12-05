"""Commit attribution is checked on every new commit, not asked for and hoped.

`docs/contributing/ai-assistance.md` puts an AI assistant in an `Assisted-by:` trailer and
the accountable human in `Signed-off-by:`. Nothing enforced it. On `main` at `265c85f1`,
78 commits carried a `Co-Authored-By:` naming Claude, and 170 were authored at
`noreply.com`, a domain that is not GitHub's no-reply domain and that nobody on the
project controls, so GitHub credits those commits to no one. The DCO check accepts any
author and any other trailer.

`scripts/check_commit_attribution.py` is the rule. The DCO job in `dco.yml` runs it over a
pull request's commits, `.githooks/commit-msg` runs it before a commit exists, and
`.mailmap` folds the old identities into one for `git shortlog` and `git blame`. History
is not rewritten.
"""

from __future__ import annotations

import importlib.util
import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "check_commit_attribution.py"
HOOK = ROOT / ".githooks" / "commit-msg"
DCO = ROOT / ".github" / "workflows" / "dco.yml"

_spec = importlib.util.spec_from_file_location("check_commit_attribution", SCRIPT)
assert _spec and _spec.loader
attribution = importlib.util.module_from_spec(_spec)
sys.modules["check_commit_attribution"] = attribution
_spec.loader.exec_module(attribution)

MAINTAINER = "Richard Quinn <quinn.richard@gmail.com>"


# ---------------------------------------------------------------------------
# The rule
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "trailer",
    [
        "Co-Authored-By: Claude <noreply@anthropic.com>",
        "Co-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
        "co-authored-by: GitHub Copilot <copilot@github.com>",
        "Co-authored-by: ChatGPT <chatgpt@openai.com>",
        "Co-developed-by: Claude <noreply@anthropic.com>",
        "Signed-off-by: Claude <noreply@anthropic.com>",
    ],
)
def test_an_assistant_in_an_authorship_trailer_fails(trailer: str) -> None:
    message = f"fix: a thing\n\nBody.\n\nSigned-off-by: {MAINTAINER}\n{trailer}\n"
    problems = attribution.message_problems(message)
    assert len(problems) == 1, problems
    assert "Assisted-by" in problems[0], "the failure must say where the credit goes"


@pytest.mark.parametrize(
    "name",
    [
        # The `Assisted-by` value, moved into an authorship trailer.
        "Claude Code:claude-opus-5-5",
        "Claude Code: claude-opus-5-5",
        "Claude:claude-3-opus",
        "GitHub Copilot:gpt-4o",
        "Cursor Agent:gpt-5",
        "Claude Code/claude-opus-5-5",
        "claude-sonnet-4-5@20250929",
        # A model in brackets after the tool's name.
        "Claude (Opus 4.5)",
        "Claude Code (claude-opus-5-5)",
        "Aider (gpt-4o)",
        # A model identifier on its own.
        "claude-opus-5-5",
        "claude-3-5-sonnet-20241022",
        "claude-3.5-sonnet",
        "gemini-2.5-pro",
        "gpt-4o-mini",
        "gpt-5-codex",
        # The app account the Copilot coding agent commits as.
        "copilot-swe-agent[bot]",
    ],
)
def test_a_tool_name_with_a_model_suffix_is_a_tool(name: str) -> None:
    assert attribution.names_an_ai_tool(name)
    assert attribution.names_an_ai_tool(f"{name} <x@example.com>")
    message = (
        f"fix: a thing\n\nSigned-off-by: {MAINTAINER}\nCo-authored-by: {name} <x@example.com>\n"
    )
    problems = attribution.message_problems(message)
    assert len(problems) == 1, problems
    assert "Assisted-by" in problems[0]


@pytest.mark.parametrize(
    "name",
    [
        "Claude Shannon",
        "Claude Shannon (Bell Labs)",
        "Claude Shannon: information theory",
        "Claude-Michel Schonberg",
        "Jane Doe (Copilot team)",
        "Jane Doe: claude-opus-5-5",
    ],
)
def test_a_person_with_a_suffix_is_still_a_person(name: str) -> None:
    assert not attribution.names_an_ai_tool(f"{name} <someone@example.org>")


@pytest.mark.parametrize(
    "message",
    [
        f"fix: a thing\n\nSigned-off-by: {MAINTAINER}\nAssisted-by: Claude Code:claude-opus-5-5\n",
        f"fix: a thing\n\nSigned-off-by: {MAINTAINER}\nCo-authored-by: Jane Doe <jane@gmail.com>\n",
        # A person who shares a tool's first name is a person.
        f"fix: a thing\n\nSigned-off-by: {MAINTAINER}\nCo-authored-by: Claude Shannon <cs@bell-labs.com>\n",
        # Prose about an assistant is not a trailer claiming authorship.
        "docs: say that Claude co-authored-by trailers belong in Assisted-by\n",
    ],
)
def test_the_policy_shape_passes(message: str) -> None:
    assert attribution.message_problems(message) == []


@pytest.mark.parametrize(
    "author",
    [
        "x <y@noreply.com>",
        "mayor <subzero@noreply.com>",
        "subzero <subzero@noreply.com>",
        "someone <me@no-reply.example.org>",
        "someone <me@example.com>",
        "someone <me@MacBook-Pro.local>",
        "someone <me@localhost>",
        "someone <me@build>",
        "someone <me@host.invalid>",
    ],
)
def test_an_address_nobody_on_the_project_controls_fails(author: str) -> None:
    assert attribution.author_problems(author), author


@pytest.mark.parametrize(
    "author",
    [
        MAINTAINER,
        "Jane Doe <12345+jane@users.noreply.github.com>",
        "Jane Doe <jane@users.noreply.github.com>",
        "GitHub <noreply@github.com>",
        "Jane Doe <jane@example-corp.com>",
    ],
)
def test_a_real_address_passes(author: str) -> None:
    assert attribution.author_problems(author) == [], author


def test_bots_are_exempt_as_in_the_dco_check() -> None:
    bot = "dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>"
    assert attribution.is_bot(bot)
    assert not attribution.is_bot(MAINTAINER)


# ---------------------------------------------------------------------------
# The rule, run over commits
# ---------------------------------------------------------------------------


def _git(repo: Path, *args: str, env: dict[str, str] | None = None) -> str:
    result = subprocess.run(  # noqa: S603 — fixed argv, no shell
        ["git", "-C", str(repo), *args],
        capture_output=True,
        text=True,
        env={**os.environ, **(env or {})},
        check=False,
    )
    assert result.returncode == 0, result.stdout + result.stderr
    return result.stdout.strip()


def _commit(repo: Path, author: str, message: str) -> str:
    name, email = author[: author.index(" <")], author[author.index("<") + 1 : -1]
    (repo / "f").write_text(message, encoding="utf-8")
    _git(repo, "add", "f")
    who = {
        "GIT_AUTHOR_NAME": name,
        "GIT_AUTHOR_EMAIL": email,
        "GIT_COMMITTER_NAME": name,
        "GIT_COMMITTER_EMAIL": email,
    }
    _git(repo, "-c", "core.hooksPath=/dev/null", "commit", "-q", "-m", message, env=who)
    return _git(repo, "rev-parse", "HEAD")


@pytest.fixture
def repo(tmp_path: Path) -> Path:
    if shutil.which("git") is None:
        pytest.skip("git is not installed")
    _git(tmp_path, "init", "-q")
    _commit(tmp_path, MAINTAINER, "base")
    return tmp_path


def _check_range(repo: Path, base: str) -> subprocess.CompletedProcess:
    return subprocess.run(  # noqa: S603 — fixed argv, no shell
        [sys.executable, str(SCRIPT), "--range", f"{base}..HEAD"],
        cwd=repo,
        capture_output=True,
        text=True,
        check=False,
    )


def test_a_range_of_good_commits_passes(repo: Path) -> None:
    base = _git(repo, "rev-parse", "HEAD")
    _commit(
        repo, MAINTAINER, f"fix: x\n\nSigned-off-by: {MAINTAINER}\nAssisted-by: Claude Code:m\n"
    )
    bot = "dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>"
    _commit(repo, bot, "chore(deps): bump\n")
    result = _check_range(repo, base)
    assert result.returncode == 0, result.stdout + result.stderr


def test_a_claude_co_author_in_a_pull_request_fails(repo: Path) -> None:
    """The issue's first acceptance row."""
    base = _git(repo, "rev-parse", "HEAD")
    bad = _commit(
        repo,
        MAINTAINER,
        f"fix: x\n\nSigned-off-by: {MAINTAINER}\nCo-Authored-By: Claude <noreply@anthropic.com>\n",
    )
    result = _check_range(repo, base)
    assert result.returncode == 1
    assert bad[:12] in result.stdout


def test_a_noreply_com_author_with_a_matching_sign_off_fails(repo: Path) -> None:
    """The issue's second acceptance row: the DCO check alone passes this commit."""
    base = _git(repo, "rev-parse", "HEAD")
    bad = _commit(repo, "x <y@noreply.com>", "fix: x\n\nSigned-off-by: x <y@noreply.com>\n")
    result = _check_range(repo, base)
    assert result.returncode == 1
    assert bad[:12] in result.stdout


def test_the_dco_job_runs_it_over_the_pull_request() -> None:
    """In the job branch protection already requires, so no settings change is needed."""
    workflow = yaml.safe_load(DCO.read_text(encoding="utf-8"))
    (job,) = workflow["jobs"].values()
    assert job["name"] == "DCO sign-off"
    runs = [step for step in job["steps"] if "check_commit_attribution.py" in step.get("run", "")]
    assert len(runs) == 1, "the DCO job does not run the attribution check"
    assert '--range "$BASE_SHA..$HEAD_SHA"' in runs[0]["run"]
    assert runs[0]["env"] == {
        "BASE_SHA": "${{ github.event.pull_request.base.sha }}",
        "HEAD_SHA": "${{ github.event.pull_request.head.sha }}",
    }


# ---------------------------------------------------------------------------
# The hook
# ---------------------------------------------------------------------------


def _hooked_commit(repo: Path, author: str, message: str) -> subprocess.CompletedProcess:
    name, email = author[: author.index(" <")], author[author.index("<") + 1 : -1]
    (repo / "f").write_text(message, encoding="utf-8")
    _git(repo, "add", "f")
    return subprocess.run(  # noqa: S603 — fixed argv, no shell
        [
            "git",
            "-C",
            str(repo),
            "-c",
            f"core.hooksPath={HOOK.parent}",
            "commit",
            "-q",
            "-m",
            message,
        ],
        capture_output=True,
        text=True,
        env={
            **os.environ,
            "GIT_AUTHOR_NAME": name,
            "GIT_AUTHOR_EMAIL": email,
            "GIT_COMMITTER_NAME": name,
            "GIT_COMMITTER_EMAIL": email,
        },
        check=False,
    )


def test_pre_commit_install_sets_up_the_hook() -> None:
    """CONTRIBUTING's `pre-commit install` is how contributors get hooks; it must include this one.

    `core.hooksPath` is the route without pre-commit, but pre-commit refuses to install while
    it is set, so the hook has to be reachable from `.pre-commit-config.yaml` as well.
    """
    config = yaml.safe_load((ROOT / ".pre-commit-config.yaml").read_text(encoding="utf-8"))
    assert "commit-msg" in config.get("default_install_hook_types", [])
    hooks = [hook for repo in config["repos"] for hook in repo["hooks"]]
    (hook,) = [h for h in hooks if "check_commit_attribution.py" in h.get("entry", "")]
    assert hook["stages"] == ["commit-msg"]
    assert "--message-file" in hook["entry"]


@pytest.mark.skipif(sys.platform == "win32", reason="Windows has no executable bit")
def test_the_hook_is_executable() -> None:
    assert HOOK.exists()
    assert HOOK.stat().st_mode & 0o111


@pytest.mark.skipif(sys.platform == "win32", reason="git runs hooks through sh")
def test_the_hook_refuses_an_assistant_co_author(repo: Path) -> None:
    message = (
        f"fix: x\n\nSigned-off-by: {MAINTAINER}\nCo-Authored-By: Claude <noreply@anthropic.com>\n"
    )
    result = _hooked_commit(repo, MAINTAINER, message)
    assert result.returncode != 0
    assert "Assisted-by" in result.stdout + result.stderr


@pytest.mark.skipif(sys.platform == "win32", reason="git runs hooks through sh")
def test_the_hook_refuses_a_noreply_com_author(repo: Path) -> None:
    result = _hooked_commit(
        repo, "x <y@noreply.com>", "fix: x\n\nSigned-off-by: x <y@noreply.com>\n"
    )
    assert result.returncode != 0


@pytest.mark.skipif(sys.platform == "win32", reason="git runs hooks through sh")
def test_the_hook_passes_a_good_commit(repo: Path) -> None:
    message = f"fix: x\n\nSigned-off-by: {MAINTAINER}\nAssisted-by: Claude Code:m\n"
    result = _hooked_commit(repo, MAINTAINER, message)
    assert result.returncode == 0, result.stdout + result.stderr


# ---------------------------------------------------------------------------
# History, folded rather than rewritten
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("old", ["mayor <subzero@noreply.com>", "subzero <subzero@noreply.com>"])
def test_the_mailmap_folds_the_old_identities_into_the_maintainer(old: str) -> None:
    if shutil.which("git") is None:
        pytest.skip("git is not installed")
    mapped = _git(ROOT, "-c", f"mailmap.file={ROOT / '.mailmap'}", "check-mailmap", old)
    assert mapped == MAINTAINER


def test_the_policy_page_says_the_check_enforces_it() -> None:
    text = (ROOT / "docs" / "contributing" / "ai-assistance.md").read_text(encoding="utf-8")
    assert "scripts/check_commit_attribution.py" in text
    assert ".githooks/commit-msg" in text
