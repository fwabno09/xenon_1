#!/usr/bin/env python3
"""Build the app for the Windows preview, leaving no trace of the computer
that builds it and linking it the way the development machine does.

Two things are arranged before cargo runs.

1. Paths. The compiler writes the paths of source files into a program
   (panic messages name them). Each path that belongs to the building
   computer is rewritten first:

       <home folder>     ->  /home
       <cargo's home>    ->  /cargo
       <rustup's home>   ->  /rustup
       <the checkout>    ->  /xenon

   When several rules match a path the last one wins, so the general rule
   (the home folder) comes first. Without this an ordinary release build
   held the account name of its builder several hundred times.
   tools/preview_check.py looks for what is left.

2. The linker. The Rust toolchain for x86_64-pc-windows-gnu carries its own
   linker and start-up code, and uses them when it finds no MinGW compiler
   on PATH. The development machine has none; a hosted Windows runner has
   one. So that both link with the same pieces, every folder on PATH that
   holds a MinGW compiler or linker is left out for the build, and the
   build prints which ones it left out.

The preview is built for x86_64-pc-windows-gnu, the triple of the
development machine (rust-toolchain.toml), which is where the workspace's
tests and the app itself are run on Windows. A toolchain for another host
is refused.

Usage: python tools/preview_build.py [--target-dir DIR] [--tests | --sbom OUT]
With neither option it runs `cargo build --release --locked -p xenon-viewer`
in the checkout and prints where the program is, its size and its SHA-256.
With --tests it runs the workspace's tests instead, and with --sbom it has
tools/sbom-gen write the project's SBOM to OUT (SPEC-18 REL-REQ-3). Both
use the same linker arrangement and no path rewriting: a test may find its
files by its own source path, and neither one ends up in the zip as a
program. When tests fail, tools/preview_test_report.py says which, where
it can be read without opening the log.
"""
import argparse
import hashlib
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import preview_test_report  # noqa: E402
import protected_files  # noqa: E402

PACKAGE = "xenon-viewer"
SBOM_PACKAGE = "xenon-sbom-gen"
PROGRAM = "xenon-viewer.exe"
HOST = "x86_64-pc-windows-gnu"
# A folder holding any of these is a MinGW installation's `bin`.
LINKER_FILES = ("x86_64-w64-mingw32-gcc.exe", "gcc.exe", "ld.exe")
SEPARATOR = "\x1f"


def remap_rules(home, cargo_home, rustup_home, checkout):
    """`(from, to)` pairs, the general rule first. A place that is not
    known (an empty string) gets no rule."""
    rules = [(home, "/home"), (cargo_home, "/cargo"), (rustup_home, "/rustup"), (checkout, "/xenon")]
    return [(old, new) for old, new in rules if old]


def encoded_flags(rules):
    """The rules as cargo's CARGO_ENCODED_RUSTFLAGS wants them: one flag
    per rule, joined by the unit separator, so that a path with a space in
    it stays one argument."""
    return SEPARATOR.join("--remap-path-prefix=%s=%s" % (old, new) for old, new in rules)


def foreign_linker_dirs(dirs, is_file=os.path.isfile):
    """Those of `dirs` that hold a MinGW compiler or linker."""
    return [d for d in dirs if d and any(is_file(os.path.join(d, name)) for name in LINKER_FILES)]


def build_environment(environ, checkout, is_file=os.path.isfile, rewrite_paths=True):
    """The environment cargo runs in, and the PATH folders left out of it."""
    env = dict(environ)
    if rewrite_paths:
        home = os.path.expanduser("~")
        cargo_home = environ.get("CARGO_HOME") or os.path.join(home, ".cargo")
        rustup_home = environ.get("RUSTUP_HOME") or os.path.join(home, ".rustup")
        env["CARGO_ENCODED_RUSTFLAGS"] = encoded_flags(remap_rules(home, cargo_home, rustup_home, checkout))
        env.pop("RUSTFLAGS", None)
        env["CARGO_INCREMENTAL"] = "0"
    dirs = environ.get("PATH", "").split(os.pathsep)
    left_out = foreign_linker_dirs(dirs, is_file)
    env["PATH"] = os.pathsep.join(d for d in dirs if d not in left_out)
    return env, left_out


def host_of(version_text):
    """The host triple in what `rustc -vV` prints, or an empty string."""
    for line in version_text.splitlines():
        if line.startswith("host:"):
            return line.split(":", 1)[1].strip()
    return ""


def sha256(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def run_and_keep(command, cwd, env, out=None):
    """Run `command`, passing on everything it prints as it prints it, and
    keeping it. Returns `(exit code, lines)`."""
    out = sys.stdout.buffer if out is None else out
    lines = []
    with subprocess.Popen(command, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as proc:
        for raw in proc.stdout:
            out.write(raw)
            out.flush()
            lines.append(raw.decode("utf-8", "replace"))
    return proc.returncode, lines


def main(argv=None, root=protected_files.ROOT):
    parser = argparse.ArgumentParser(description="Build xenon-viewer for the Windows preview.")
    parser.add_argument("--target-dir")
    other = parser.add_mutually_exclusive_group()
    other.add_argument("--tests", action="store_true")
    other.add_argument("--sbom", metavar="OUT")
    args = parser.parse_args(argv)
    checkout = str(root)
    builds_the_program = not (args.tests or args.sbom)
    env, left_out = build_environment(os.environ, checkout, rewrite_paths=builds_the_program)
    for folder in left_out:
        print("left out of PATH for the build (it holds a MinGW compiler or linker): %s" % folder)
    if not left_out:
        print("no MinGW compiler or linker on PATH: the toolchain's own is used")
    version = subprocess.run(["rustc", "-vV"], cwd=checkout, env=env, check=True,
                             capture_output=True, text=True).stdout
    print(version, flush=True)
    if host_of(version) != HOST:
        print("the preview is built with the toolchain for %s, not for %r" % (HOST, host_of(version)))
        return 2
    target = ["--target-dir", args.target_dir] if args.target_dir else []
    if args.tests:
        command = ["cargo", "test", "--workspace", "--locked", "--no-fail-fast", *target]
    elif args.sbom:
        command = ["cargo", "run", "--locked", "-p", SBOM_PACKAGE, *target, "--",
                   "generate", "--out", os.path.abspath(args.sbom)]
    else:
        command = ["cargo", "build", "--release", "--locked", "-p", PACKAGE, *target]
    if args.tests:
        code, printed = run_and_keep(command, checkout, env)
        if code:
            preview_test_report.publish(printed)
        return code
    done = subprocess.run(command, cwd=checkout, env=env)
    if done.returncode or not builds_the_program:
        return done.returncode
    target = args.target_dir or os.path.join(checkout, "target")
    program = os.path.join(target, "release", PROGRAM)
    print("program: %s" % program)
    print("program size: %d bytes" % os.path.getsize(program))
    print("program sha256: %s" % sha256(program))
    return 0


if __name__ == "__main__":
    sys.exit(main())
