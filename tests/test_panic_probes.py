"""Each binding's panic probe is in place, stays out of every build, and agrees with the
threat model.

`scripts/measure_binding_panics.py` builds each binding under `--cfg disarm_panic_probe`
and calls an entry point that panics; its EXPECTED table is what THREAT_MODEL.md states.
That script needs every binding's toolchain, so it runs on demand. This file builds
nothing: it checks that each probe exists only under the cfg, that no build turns the cfg
on, and that the document states the outcomes the script checks. It also checks that each
shim denies the same no-panic restriction lints, which the binding's clippy gate enforces,
and that no shim calls `json!`, whose expansion hides an unwrap from those lints.
"""

from __future__ import annotations

import importlib.util
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CFG = "disarm_panic_probe"

# The probe the script calls in each binding, by the shim that defines it.
PROBES = {
    "python": ("src/py/mod.rs", "fn _panic_probe("),
    "node": ("bindings/node/src/lib.rs", "pub fn panic_probe("),
    "ruby": ("bindings/ruby/ext/disarm/src/lib.rs", "fn panic_probe("),
    "java": ("bindings/java/rust/src/lib.rs", "pub fn panicProbe<"),
    "c": ("bindings/cabi/src/lib.rs", "fn disarm_panic_probe("),
}

# The restriction lints every shim denies outside its tests.
NO_PANIC_LINTS = {
    "clippy::unwrap_used",
    "clippy::expect_used",
    "clippy::indexing_slicing",
    "clippy::string_slice",
    "clippy::panic",
    "clippy::todo",
    "clippy::unimplemented",
}
NO_PANIC_BLOCK = re.compile(r"^#!\[cfg_attr\(\s*not\(test\),\s*deny\(([^)]*)\),?\s*\)\]", re.M)

# Where each shim's block lives: the root of its own crate. The Python shim is a module
# of the core crate, so the core's block in `src/lib.rs` is the one that covers it.
LINT_HOMES = {binding: rel for binding, (rel, _signature) in PROBES.items()} | {
    "python": "src/lib.rs"
}


# Each binding's Rust glue. `serde_json::json!` expands every interpolated value to
# `to_value(&value).unwrap()`, and clippy does not lint code expanded from an external
# macro, so a `json!` in a shim is an unwrap the no-panic lints cannot see.
BINDING_SRC = (
    "bindings/cabi/src",
    "bindings/node/src",
    "bindings/ruby/ext/disarm/src",
    "bindings/java/rust/src",
)
JSON_MACRO = re.compile(r"\bjson\s*!")
BLOCK_COMMENT = re.compile(r"/\*.*?\*/", re.S)


def _json_macro_lines(source: str) -> list[int]:
    """The 1-based lines of `source` that call `json!` outside a comment."""
    source = BLOCK_COMMENT.sub(lambda m: "\n" * m.group(0).count("\n"), source)
    return [
        number
        for number, line in enumerate(source.splitlines(), 1)
        if JSON_MACRO.search(line.split("//", 1)[0])
    ]


def _script():
    spec = importlib.util.spec_from_file_location(
        "measure_binding_panics", ROOT / "scripts" / "measure_binding_panics.py"
    )
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_every_binding_has_a_probe_and_only_under_the_cfg() -> None:
    for binding, (rel, signature) in PROBES.items():
        lines = (ROOT / rel).read_text(encoding="utf-8").splitlines()
        at = [i for i, line in enumerate(lines) if line.lstrip().startswith(signature)]
        assert len(at) == 1, f"{binding}: expected one `{signature}` in {rel}, found {len(at)}"
        attributes = []
        for line in reversed(lines[: at[0]]):
            if not line.startswith("#["):
                break
            attributes.append(line)
        assert f"#[cfg({CFG})]" in attributes, f"{binding}: the probe in {rel} is not cfg-gated"
        # Registration (Python, Ruby) is gated too: every other line that names the
        # probe is a comment, a cfg, or sits on the line after the cfg.
        name = re.split(r"[(<]", signature)[0].split()[-1]
        for i, line in enumerate(lines):
            code = line.strip()
            if i == at[0] or name not in code or code.startswith(("//", "#[cfg(")):
                continue
            assert lines[i - 1].strip() == f"#[cfg({CFG})]", (
                f"{binding}: {rel}:{i + 1} reaches the probe ungated"
            )


def test_every_shim_denies_the_no_panic_lints() -> None:
    """One inner `#![cfg_attr(not(test), deny(...))]` block per shim's crate root, naming the
    same lints."""
    assert re.search(r"^mod py;$", (ROOT / "src/lib.rs").read_text(encoding="utf-8"), re.M), (
        "python: src/lib.rs no longer declares the shim, so its block does not cover it"
    )
    for binding, rel in LINT_HOMES.items():
        blocks = NO_PANIC_BLOCK.findall((ROOT / rel).read_text(encoding="utf-8"))
        assert len(blocks) == 1, (
            f"{binding}: expected one no-panic lint block in {rel}, found {len(blocks)}"
        )
        lints = {lint.strip() for lint in blocks[0].split(",") if lint.strip()}
        assert lints == NO_PANIC_LINTS, f"{binding}: {rel} denies {sorted(lints)}"


def test_the_json_macro_check_finds_a_call_and_skips_comments() -> None:
    scratch = (
        "// json!({}) in a line comment\n"
        "/// serde_json::json! in a doc comment\n"
        "/* json!(1)\n   json!(2) */\n"
        'let v = serde_json::json!({ "a": 1 });\n'
        "let w = json! ([1]);\n"
    )
    assert _json_macro_lines(scratch) == [5, 6]


def test_no_binding_shim_calls_the_json_macro() -> None:
    """Build JSON from `serde_json::Value`'s `From` impls and serialize it with
    `serde_json::to_string`, which returns its error instead of panicking."""
    found = [
        f"{path.relative_to(ROOT)}:{number}"
        for rel in BINDING_SRC
        for path in sorted((ROOT / rel).rglob("*.rs"))
        for number in _json_macro_lines(path.read_text(encoding="utf-8"))
    ]
    assert not found, f"json! calls in binding glue: {found}"


def test_no_build_turns_the_probe_on() -> None:
    """The cfg appears in a manifest only to declare it (`check-cfg`), and in no workflow,
    build script, packaging file or cargo config."""
    configs = [
        *ROOT.glob(".github/workflows/*.yml"),
        *ROOT.glob(".github/actions/**/*.yml"),
        *ROOT.glob(".cargo/*"),
        ROOT / "pyproject.toml",
        ROOT / "build.rs",
        *ROOT.glob("bindings/**/build.rs"),
        ROOT / "bindings/node/package.json",
        ROOT / "bindings/ruby/Rakefile",
        *ROOT.glob("bindings/ruby/*.gemspec"),
        *ROOT.glob("bindings/java/**/*.gradle.kts"),
        *ROOT.glob("Cargo.toml"),
        *ROOT.glob("bindings/**/Cargo.toml"),
    ]
    for path in configs:
        if not path.is_file() or "node_modules" in path.parts:
            continue
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if CFG in line and "check-cfg" not in line:
                raise AssertionError(f"{path.relative_to(ROOT)}:{number} sets {CFG}: {line}")


def test_the_threat_model_states_what_the_script_checks() -> None:
    text = (ROOT / "THREAT_MODEL.md").read_text(encoding="utf-8")
    section = re.search(r"^## Panics and shared state\n(.*?)^## ", text, re.S | re.M)
    assert section, "THREAT_MODEL.md has no 'Panics and shared state' section"
    expected = _script().EXPECTED
    assert set(expected) == set(PROBES)
    for binding, (outcome, _stderr) in expected.items():
        label = "C" if binding == "c" else binding.capitalize()
        row = re.search(rf"^\| {label} \|.*\| `([^`]*)` \|$", section.group(1), re.M)
        assert row, f"THREAT_MODEL.md has no row for {label}"
        assert row.group(1) == outcome, f"{label}: the document says {row.group(1)!r}"


# Where each binding's exports are, and how to find their names: Node's `#[napi]` items,
# Ruby's methods (the functions `init` registers) and the C ABI's `#[ffi_export]`
# functions. Each export's body must run inside one of the binding's guards, which turn a
# panic into the binding's error.
GUARDED_EXPORTS = {
    "node": ("bindings/node/src/lib.rs", "napi"),
    "ruby": ("bindings/ruby/ext/disarm/src/lib.rs", "registered"),
    "c": ("bindings/cabi/src/lib.rs", "ffi"),
}
GUARDS = ("guard(", "guard_ok(", "guard_ptr(", "guard_or(", "guard_bool(", "guard_count(")
NAPI_ATTRIBUTE = re.compile(r"\s*#\[napi(\((constructor|getter)\))?\]")
FN = re.compile(r"\s*(?:pub )?fn (\w+)")
# The C exports that run outside the guard: neither has an error value to return, and
# neither can panic. Each maps to its whole body, which the test holds it to, and the reason.
C_CANNOT_PANIC = {
    "disarm_key_schema_version": ("api::KEY_SCHEMA_VERSION", "it returns a constant"),
    "disarm_string_free": ("drop(string);", "it only drops the string it is given"),
}


def _exports(lines: list[str], kind: str) -> list[str]:
    """The names of the functions a binding exports."""
    if kind == "registered":
        return re.findall(r"\b(?:function|method)!\((\w+),", "\n".join(lines))
    names = []
    for i, line in enumerate(lines):
        if kind == "napi":
            exported = bool(NAPI_ATTRIBUTE.fullmatch(line))
        else:
            exported = line.strip() == "#[ffi_export]"
        if not exported:
            continue
        j = i + 1
        while lines[j].lstrip().startswith("#["):
            j += 1
        found = FN.match(lines[j])
        if found:
            names.append(found.group(1))
    return names


def _body(lines: list[str], name: str) -> list[str]:
    """The stripped lines of the body of the function `name`, up to its closing brace."""
    at = [i for i, line in enumerate(lines) if (m := FN.match(line)) and m.group(1) == name]
    assert len(at) == 1, f"expected one fn {name}, found {len(at)}"
    i = at[0]
    while not lines[i].rstrip().endswith("{"):
        i += 1
    indent = lines[at[0]][: len(lines[at[0]]) - len(lines[at[0]].lstrip())]
    end = next(k for k in range(i + 1, len(lines)) if lines[k].rstrip() == indent + "}")
    return [line.strip() for line in lines[i + 1 : end]]


def test_every_export_runs_inside_the_panic_guard() -> None:
    for binding, (rel, kind) in GUARDED_EXPORTS.items():
        lines = (ROOT / rel).read_text(encoding="utf-8").splitlines()
        names = _exports(lines, kind)
        assert len(names) > 40, f"{binding}: found only {len(names)} exports in {rel}"
        exempt = C_CANNOT_PANIC if binding == "c" else {}
        bare = [n for n in names if n not in exempt and not _body(lines, n)[0].startswith(GUARDS)]
        assert not bare, f"{binding}: these exports run outside the panic guard: {bare}"


def test_the_c_exports_outside_the_guard_cannot_panic() -> None:
    """Each exemption is an export whose body is still the one line that cannot panic, and
    the threat model names it."""
    rel, kind = GUARDED_EXPORTS["c"]
    lines = (ROOT / rel).read_text(encoding="utf-8").splitlines()
    names = _exports(lines, kind)
    threat_model = (ROOT / "THREAT_MODEL.md").read_text(encoding="utf-8")
    row = re.search(r"^\| C \|.*$", threat_model, re.M)
    assert row, "THREAT_MODEL.md has no row for C"
    for name, (body, reason) in C_CANNOT_PANIC.items():
        assert name in names, f"{name} is exempt from the guard but is not a C export"
        assert _body(lines, name) == [body], (
            f"{name} runs outside the guard because {reason}; its body is now "
            f"{_body(lines, name)}, so run it inside the guard instead"
        )
        assert f"`{name}`" in row.group(0), f"THREAT_MODEL.md's C row does not name {name}"
