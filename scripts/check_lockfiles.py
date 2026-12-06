#!/usr/bin/env python3
"""Fail when a committed Cargo.lock no longer matches its manifest.

The core and the four binding workspaces commit their lockfiles, and the publish path
builds with `--locked`. A lockfile that falls behind its manifest (a dependency added
or bumped in Cargo.toml, a version bump with the lockfile left out) would fail only at
release time. This runs `cargo metadata --locked` over each one on every pull request.

One case is not a mismatch to fix in the pull request. A minor release bumps each
binding's core requirement (`disarm_core = { package = "disarm", version = "0.MINOR" }`)
before that core is on crates.io, so no lockfile can resolve it yet. That binding is
reported and skipped; the publish path pins it (`scripts/pin_published_core.sh`), and
the same script, run once the core is published, updates the committed lockfile. The
same holds when the glue asks the core for a cargo feature that the in-repo core declares
and the published one predates: no lockfile can resolve that before the release either.

    python3 scripts/check_lockfiles.py

Standard library only.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

#: The cargo workspaces that ship and commit a lockfile. The first is the core.
WORKSPACES = ("", "bindings/node", "bindings/ruby", "bindings/java/rust", "bindings/cabi")

#: Each binding's glue crate, which holds the core requirement. Ruby's workspace root is
#: `bindings/ruby`; its glue crate is a member.
GLUE = {
    "bindings/node": "bindings/node/Cargo.toml",
    "bindings/ruby": "bindings/ruby/ext/disarm/Cargo.toml",
    "bindings/java/rust": "bindings/java/rust/Cargo.toml",
    "bindings/cabi": "bindings/cabi/Cargo.toml",
}

_REQUIREMENT = re.compile(r'disarm_core\s*=\s*\{[^}]*\bversion\s*=\s*"([^"]+)"')
_FEATURES = re.compile(r"disarm_core\s*=\s*\{[^}]*\bfeatures\s*=\s*\[([^\]]*)\]")
#: cargo's resolver error for a feature the locked core does not have.
_MISSING_FEATURE = re.compile(
    r"depends on `disarm` with feature `[^`]+` but `disarm` does not have that feature"
)


def registry_core(lock_text: str) -> str | None:
    """The version of the crates.io `disarm` in a lockfile, or None if it has none.

    The glue crates of the Node and Ruby bindings are also named `disarm` (version 0.0.0),
    but they have no `source`, so they never match.
    """
    for package in tomllib.loads(lock_text).get("package", []):
        if package.get("name") == "disarm" and str(package.get("source", "")).startswith(
            "registry+"
        ):
            return package["version"]
    return None


def core_requirement(manifest_text: str) -> str | None:
    """The `version` of the glue crate's `disarm_core` dependency."""
    match = _REQUIREMENT.search(manifest_text)
    return match.group(1) if match else None


def requested_features(manifest_text: str) -> list[str]:
    """The `features` the glue crate's `disarm_core` dependency asks for."""
    match = _FEATURES.search(manifest_text)
    return re.findall(r'"([^"]+)"', match.group(1)) if match else []


def feature_window(stderr: str, glue_text: str, core_text: str) -> bool:
    """Whether a `--locked` failure is only the glue asking for a feature the next core adds.

    True when cargo reports a feature the locked core lacks and the in-repo core, which the
    release publishes, declares every feature the glue asks for. A feature no core declares
    (a typo) and every other resolver failure stay errors.
    """
    if not _MISSING_FEATURE.search(stderr):
        return False
    declared = tomllib.loads(core_text).get("features", {})
    requested = requested_features(glue_text)
    return bool(requested) and all(feature in declared for feature in requested)


def _parts(version: str) -> tuple[int, ...]:
    return tuple(int(part) for part in version.split("-")[0].split("."))


def satisfies(version: str, requirement: str) -> bool:
    """Whether `version` meets cargo's default (caret) requirement `requirement`."""
    have, want = _parts(version), _parts(requirement)
    # Caret: the leftmost non-zero component of the requirement may not change.
    pivot = next((i for i, part in enumerate(want) if part != 0), len(want) - 1)
    if have[: pivot + 1] != want[: pivot + 1]:
        return False
    return have[: len(want)] >= want


def binding_verdict(lock_text: str, manifest_text: str) -> str:
    """`check`, `release-window` (the required core is not published yet) or `no-registry-core`."""
    locked = registry_core(lock_text)
    if locked is None:
        return "no-registry-core"
    requirement = core_requirement(manifest_text)
    if requirement and not satisfies(locked, requirement):
        return "release-window"
    return "check"


def _annotate(level: str, message: str) -> None:
    prefix = f"::{level}::" if os.environ.get("GITHUB_ACTIONS") else f"{level}: "
    print(prefix + message)


def check(workspace: str) -> bool:
    """Check one workspace's lockfile; return whether it passes."""
    directory = ROOT / workspace
    name = workspace or "the core"
    lock = directory / "Cargo.lock"
    if not lock.exists():
        _annotate("error", f"{lock.relative_to(ROOT)} is missing; it is committed.")
        return False
    if workspace in GLUE:
        verdict = binding_verdict(
            lock.read_text(encoding="utf-8"), (ROOT / GLUE[workspace]).read_text(encoding="utf-8")
        )
        if verdict == "no-registry-core":
            _annotate(
                "error",
                f"{lock.relative_to(ROOT)} has no crates.io `disarm`: it was committed with "
                "the [patch.crates-io] redirect applied. Restore it with `git checkout`.",
            )
            return False
        if verdict == "release-window":
            _annotate(
                "notice",
                f"{name}: the core it requires is not on crates.io yet, so its lockfile "
                "cannot be checked. Once it is published, run "
                f"`bash scripts/pin_published_core.sh {workspace}` and commit the lockfile.",
            )
            return True
    result = subprocess.run(  # noqa: S603 — fixed argv, no shell
        ["cargo", "metadata", "--locked", "--format-version", "1"],
        cwd=directory,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode == 0:
        print(f"ok   {lock.relative_to(ROOT)}")
        return True
    if workspace in GLUE and feature_window(
        result.stderr,
        (ROOT / GLUE[workspace]).read_text(encoding="utf-8"),
        (ROOT / "Cargo.toml").read_text(encoding="utf-8"),
    ):
        _annotate(
            "notice",
            f"{name}: it asks the core for a feature the published core does not have yet, "
            "so its lockfile cannot be checked. Once the core is published, run "
            f"`bash scripts/pin_published_core.sh {workspace}` and commit the lockfile.",
        )
        return True
    _annotate(
        "error",
        f"{lock.relative_to(ROOT)} does not match its manifest. Run `cargo update --workspace` "
        f"in {workspace or 'the repository root'} and commit the lockfile.",
    )
    print(result.stderr.strip()[-2000:])
    return False


def main() -> int:
    failed = [workspace for workspace in WORKSPACES if not check(workspace)]
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
