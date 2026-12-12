#!/usr/bin/env python3
"""Build the app for the Windows preview, leaving no trace of the computer
that builds it, with the toolchain that Windows' own antivirus was seen to
accept.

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

2. The C runtime. The preview is built for x86_64-pc-windows-msvc, which
   links with Microsoft's linker and C runtime. The runtime is put inside
   the program (`-Ctarget-feature=+crt-static`), so that the program
   starts on a Windows that has no runtime package installed;
   tools/preview_check.py fails the build if it still asks for one.

Why this triple: on 2026-12-12 a preview built for x86_64-pc-windows-gnu
was taken for a threat by the antivirus that comes with Windows the first
time it was started, on a person's computer and then on a hosted runner,
and a build of the same source for this triple was not
(docs/decisions/release-003-windows-preview-toolchain.md). A toolchain for
another host is refused. The development machine has none of Microsoft's
build tools (rust-toolchain.toml), so this tool does its work on a hosted
Windows runner; the other preview tools take whatever program they are
handed.

Usage: python tools/preview_build.py [--target-dir DIR] [--tests | --sbom OUT]
With neither option it runs `cargo build --release --locked -p xenon-viewer`
in the checkout and prints where the program is, its size and its SHA-256.
With --tests it runs the workspace's tests instead, and with --sbom it has
tools/sbom-gen write the project's SBOM to OUT (SPEC-18 REL-REQ-3). Both
use the same toolchain and neither arrangement: a test may find its files
by its own source path, and neither one ends up in the zip as a program.
When tests fail, tools/preview_test_report.py says which, where it can be
read without opening the log.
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
HOST = "x86_64-pc-windows-msvc"
# Microsoft's C runtime inside the program, not beside it.
PROGRAM_FLAGS = ("-Ctarget-feature=+crt-static",)
SEPARATOR = "\x1f"


def remap_rules(home, cargo_home, rustup_home, checkout):
    """`(from, to)` pairs, the general rule first. A place that is not
    known (an empty string) gets no rule."""
    rules = [(home, "/home"), (cargo_home, "/cargo"), (rustup_home, "/rustup"), (checkout, "/xenon")]
    return [(old, new) for old, new in rules if old]


def encoded_flags(rules, more=()):
    """The rules, and then `more`, as cargo's CARGO_ENCODED_RUSTFLAGS wants
    them: one flag each, joined by the unit separator, so that a path with
    a space in it stays one argument."""
    return SEPARATOR.join(["--remap-path-prefix=%s=%s" % (old, new) for old, new in rules] + list(more))


def build_environment(environ, checkout, for_the_program=True):
    """The environment cargo runs in. For the program: the paths rewritten
    and the C runtime inside it. For the tests and the SBOM: as it is."""
    env = dict(environ)
    if for_the_program:
        home = os.path.expanduser("~")
        cargo_home = environ.get("CARGO_HOME") or os.path.join(home, ".cargo")
        rustup_home = environ.get("RUSTUP_HOME") or os.path.join(home, ".rustup")
        rules = remap_rules(home, cargo_home, rustup_home, checkout)
        env["CARGO_ENCODED_RUSTFLAGS"] = encoded_flags(rules, PROGRAM_FLAGS)
        env.pop("RUSTFLAGS", None)
        env["CARGO_INCREMENTAL"] = "0"
    return env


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
    env = build_environment(os.environ, checkout, for_the_program=builds_the_program)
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
