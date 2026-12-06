#!/usr/bin/env python3
"""Measure what each binding turns a Rust panic into.

Every binding has a test-only entry point that panics: `_panic_probe` in Python and
Ruby, `panicProbe` in Node and Java, `disarm_panic_probe` in C. It is compiled only
under `RUSTFLAGS="--cfg disarm_panic_probe"`, which no release build sets, so no
shipped artifact carries it. This script builds each binding with that cfg, in its
release profile and against the in-repo core, calls the probe in a child process, and
compares the outcome with EXPECTED, the table THREAT_MODEL.md states. Each caller then
makes an ordinary call in the same process, and an outcome counts only if that call
succeeds.

Run from the repository root, after `npm ci` in bindings/node and `bundle install` in
bindings/ruby:

    python scripts/measure_binding_panics.py            # all five
    python scripts/measure_binding_panics.py node java  # some

It needs maturin, node, ruby with bundler, a JDK (JAVA_HOME or `java` on PATH) and a C
compiler. Cargo builds go to a temporary directory. The `[patch.crates-io]` redirect
it appends to a binding manifest, the Cargo.lock it changes and the Ruby extension it
rebuilds are put back afterwards. Exit status 1 when an outcome differs from EXPECTED.
"""

from __future__ import annotations

import os
import shutil
import signal
import subprocess
import sys
import tempfile
import zipfile
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CFG = "--cfg disarm_panic_probe"

# What a caller of each binding sees when the Rust under a call panics: the outcome,
# and a line the process writes to stderr on the way (None: nothing to check).
EXPECTED: dict[str, tuple[str, str | None]] = {
    "python": ("raised pyo3_runtime.PanicException (a BaseException, not an Exception)", None),
    "node": ("raised DisarmError: disarm panicked: disarm panic probe", None),
    "ruby": ("raised Disarm::Error (a StandardError): disarm panicked: disarm panic probe", None),
    "java": ("raised java.lang.RuntimeException", None),
    "c": ("returned value=NULL error=disarm panicked: disarm panic probe", None),
}

# The line each caller prints when its ordinary call after the probe returned the right value.
SECOND_CALL = "then a second call succeeded"


def run(cmd: list[str], cwd: Path, env: dict[str, str] | None = None) -> None:
    print(f"  $ {' '.join(cmd)}  (in {cwd.relative_to(ROOT) if cwd.is_relative_to(ROOT) else cwd})")
    subprocess.run(cmd, cwd=cwd, env=env, check=True, stdout=subprocess.DEVNULL)


def build_env(target: Path) -> dict[str, str]:
    env = dict(os.environ)
    env["RUSTFLAGS"] = f"{env.get('RUSTFLAGS', '')} {CFG}".strip()
    env["CARGO_TARGET_DIR"] = str(target)
    return env


@contextmanager
def restored(*paths: Path) -> Iterator[None]:
    """Put each file back as it was (or remove it if it did not exist)."""
    saved = {p: p.read_bytes() if p.exists() else None for p in paths}
    try:
        yield
    finally:
        for p, data in saved.items():
            if data is None:
                p.unlink(missing_ok=True)
            else:
                p.write_bytes(data)


@contextmanager
def redirected(manifest: Path, core: str) -> Iterator[None]:
    """Build the binding against the in-repo core, as CI does."""
    with restored(manifest, manifest.parent / "Cargo.lock"):
        with manifest.open("a", encoding="utf-8") as f:
            f.write(f'\n[patch.crates-io]\ndisarm = {{ path = "{core}" }}\n')
        yield


Outcome = tuple[str, str, bool]


def outcome(cmd: list[str], env: dict[str, str] | None = None) -> Outcome:
    """Run a probe caller and return what happened, its stderr, and whether the ordinary
    call after the probe succeeded. The caller prints `raised ...` or `returned ...` if the
    host language got control back, then `then ...` for the second call; otherwise the
    process status is what happened."""
    proc = subprocess.run(cmd, capture_output=True, text=True, timeout=300, env=env)
    lines = proc.stdout.splitlines()
    second = SECOND_CALL in lines
    for line in lines:
        if line.startswith(("raised", "returned", "missing")):
            return line, proc.stderr, second
    print("  stderr tail: " + " | ".join(proc.stderr.strip().splitlines()[-3:]))
    if proc.returncode < 0:
        return f"process killed by {signal.Signals(-proc.returncode).name}", proc.stderr, second
    return f"process exited with status {proc.returncode}", proc.stderr, second


def python(tmp: Path) -> Outcome:
    maturin = shutil.which("maturin") or "maturin"
    wheels = tmp / "wheels"
    run([maturin, "build", "--release", "-o", str(wheels)], ROOT, build_env(tmp / "target"))
    site = tmp / "site"
    with zipfile.ZipFile(next(wheels.glob("*.whl"))) as whl:
        whl.extractall(site)
    code = (
        "import sys; sys.path.insert(0, sys.argv[1])\n"
        "from disarm import _core\n"
        "assert _core.__file__.startswith(sys.argv[1]), _core.__file__\n"
        "if not hasattr(_core, '_panic_probe'): print('missing'); raise SystemExit\n"
        "try:\n    _core._panic_probe()\n"
        "except BaseException as e:\n"
        "    kind = 'an Exception' if isinstance(e, Exception) else 'a BaseException, not an Exception'\n"
        "    print(f'raised {type(e).__module__}.{type(e).__qualname__} ({kind})')\n"
        "else:\n    print('returned')\n"
        "ok = _core._transliterate('\\u041f\\u0440\\u0438\\u0432\\u0435\\u0442') == 'Privet'\n"
        f"print({SECOND_CALL!r} if ok else 'then a second call failed')\n"
    )
    return outcome([sys.executable, "-I", "-c", code, str(site)])


def node(tmp: Path) -> Outcome:
    """Build the package (addon, JS loader, compiled `index.ts`) into a scratch directory
    and call the probe through the package's own error translation, which every export
    goes through. `index.ts` exports no probe, so the caller points one public function's
    native binding at it before loading the package."""
    pkg = ROOT / "bindings/node"
    out = tmp / "node"
    with redirected(pkg / "Cargo.toml", "../.."):
        run(
            [
                *("npx", "napi", "build", "--platform", "--release", "-o", str(out)),
                *("--js", "binding.js", "--dts", "binding.d.ts"),
            ],
            pkg,
            build_env(tmp / "target"),
        )
    for name in ("index.ts", "tsconfig.json", "package.json"):
        shutil.copy(pkg / name, out / name)
    run([str(pkg / "node_modules/.bin/tsc"), "-p", str(out / "tsconfig.json")], out)
    code = (
        "const dir = process.argv[1];\n"
        "const binding = require(`${dir}/binding.js`);\n"
        "if (typeof binding.panicProbe !== 'function') { console.log('missing'); process.exit(0); }\n"
        "binding.langInfo = binding.panicProbe;\n"
        "const disarm = require(`${dir}/index.js`);\n"
        "try { disarm.langInfo('en'); console.log('returned'); }\n"
        "catch (e) { console.log(`raised ${e && e.constructor && e.constructor.name}: ${e && e.message}`); }\n"
        "const ok = disarm.transliterate('\\u041f\\u0440\\u0438\\u0432\\u0435\\u0442') === 'Privet';\n"
        f"console.log(ok ? {SECOND_CALL!r} : 'then a second call failed');\n"
    )
    return outcome(["node", "-e", code, str(out)])


def ruby(tmp: Path) -> Outcome:
    gem = ROOT / "bindings/ruby"
    lib = gem / "lib/disarm"
    built = [lib / name for name in ("disarm.bundle", "disarm.so")]
    with restored(*built), redirected(gem / "Cargo.toml", "../.."):
        env = dict(os.environ)
        env["RUSTFLAGS"] = f"{env.get('RUSTFLAGS', '')} {CFG}".strip()
        run(["bundle", "exec", "rake", "compile"], gem, env)
        code = (
            'require "disarm"\n'
            'unless Disarm.respond_to?(:_panic_probe) then puts "missing"; exit end\n'
            "begin\n  Disarm._panic_probe\n  puts 'returned'\n"
            'rescue StandardError => e\n  puts "raised #{e.class} (a StandardError): #{e.message}"\n'
            'rescue Exception => e\n  puts "raised #{e.class} (not a StandardError): #{e.message}"\n'
            "end\n"
            'ok = Disarm.transliterate("\\u041f\\u0440\\u0438\\u0432\\u0435\\u0442") == "Privet"\n'
            f"puts(ok ? {SECOND_CALL!r} : 'then a second call failed')\n"
        )
        return outcome(["ruby", f"-I{gem / 'lib'}", "-e", code])


JAVA_PROBE = """\
package dev.disarm.internal;

public final class PanicProbe {
    static native Object panicProbe();

    public static void main(String[] args) {
        System.load(args[0]);
        try {
            panicProbe();
            System.out.println("returned");
        } catch (UnsatisfiedLinkError e) {
            System.out.println("missing");
        } catch (Throwable t) {
            System.out.println("raised " + t.getClass().getName());
        }
        boolean ok = "Privet".equals(Native.transliterate("\\u041f\\u0440\\u0438\\u0432\\u0435\\u0442"));
        System.out.println(ok ? "then a second call succeeded" : "then a second call failed");
    }
}
"""

# The one ordinary entry point the Java caller makes its second call through: JNI binds
# a native method by its class's binary name, so a class of the same name with only this
# declaration reaches the binding's `transliterate`.
JAVA_NATIVE = """\
package dev.disarm.internal;

final class Native {
    static native String transliterate(String text);
}
"""


def java(tmp: Path) -> Outcome:
    crate = ROOT / "bindings/java/rust"
    target = tmp / "target"
    with redirected(crate / "Cargo.toml", "../../.."):
        run(["cargo", "build", "--release"], crate, build_env(target))
    lib = next(p for p in (target / "release").glob("*disarm_jni.*") if p.suffix != ".d")
    home = os.environ.get("JAVA_HOME")
    javac, java_bin = (f"{home}/bin/javac", f"{home}/bin/java") if home else ("javac", "java")
    src = tmp / "java/dev/disarm/internal/PanicProbe.java"
    src.parent.mkdir(parents=True)
    src.write_text(JAVA_PROBE, encoding="utf-8")
    native = src.with_name("Native.java")
    native.write_text(JAVA_NATIVE, encoding="utf-8")
    run([javac, "-d", str(tmp / "classes"), str(src), str(native)], tmp)
    return outcome(
        [java_bin, "-cp", str(tmp / "classes"), "dev.disarm.internal.PanicProbe", str(lib)]
    )


C_PROBE = """\
#include <stdio.h>
#include <string.h>
typedef struct { char *value; char *error; } DisarmResult_t;
DisarmResult_t disarm_panic_probe(void);
DisarmResult_t disarm_transliterate(char const *text);
void disarm_string_free(char *string);
int main(void) {
    DisarmResult_t r = disarm_panic_probe();
    printf("returned value=%s error=%s\\n", r.value ? r.value : "NULL", r.error ? r.error : "NULL");
    disarm_string_free(r.value);
    disarm_string_free(r.error);
    DisarmResult_t t = disarm_transliterate("\\xd0\\x9f\\xd1\\x80\\xd0\\xb8\\xd0\\xb2\\xd0\\xb5\\xd1\\x82");
    int ok = t.value && strcmp(t.value, "Privet") == 0;
    printf("%s\\n", ok ? "then a second call succeeded" : "then a second call failed");
    disarm_string_free(t.value);
    disarm_string_free(t.error);
    return 0;
}
"""


def c(tmp: Path) -> Outcome:
    crate = ROOT / "bindings/cabi"
    target = tmp / "target"
    with redirected(crate / "Cargo.toml", "../.."):
        run(["cargo", "build", "--release"], crate, build_env(target))
    src = tmp / "probe.c"
    src.write_text(C_PROBE, encoding="utf-8")
    exe = tmp / "probe"
    release = target / "release"
    run(["cc", str(src), f"-L{release}", "-ldisarm_ffi", "-o", str(exe)], tmp)
    env = dict(os.environ, DYLD_LIBRARY_PATH=str(release), LD_LIBRARY_PATH=str(release))
    return outcome([str(exe)], env)


BINDINGS: dict[str, Callable[[Path], Outcome]] = {
    "python": python,
    "node": node,
    "ruby": ruby,
    "java": java,
    "c": c,
}


def main(argv: list[str]) -> int:
    names = argv or list(BINDINGS)
    unknown = sorted(set(names) - set(BINDINGS))
    if unknown:
        print(f"unknown binding(s): {', '.join(unknown)}; choose from {', '.join(BINDINGS)}")
        return 2
    failed = 0
    for name in names:
        print(f"{name}:")
        with tempfile.TemporaryDirectory(prefix=f"disarm-panic-{name}-") as tmp:
            got, stderr, second = BINDINGS[name](Path(tmp))
        want, line = EXPECTED[name]
        same = got == want and (line is None or line in stderr) and second
        failed += not same
        verdict = "ok" if same else f"DIFFERS (expected: {want}; stderr line: {line})"
        print(f"  {got}; {SECOND_CALL if second else 'no second call succeeded'}  [{verdict}]")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
