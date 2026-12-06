#!/usr/bin/env python3
"""Stored files that a generator derives from something else: check, write.

Three checked-in files are projections of another source, and CI holds
each one to its generator (SPEC-21 DEV-REQ-2/3; Appendix B and C):

  tools/registry.csv                from appendix/appB.tex   tools/gen_registry.py
  appendix/appB-registry-table.tex  from tools/registry.csv  tools/gen_registry_table.py
  tools/test-matrix.csv             from the test suite      tools/gen_test_matrix.py

"Fresh" means byte-identical to what the generator writes: UTF-8, and LF
line endings on every platform. The comparison and the writing happen in
this module, in binary, and not through a shell redirect, because a
redirect let the platform decide the line endings. Measured: from Git Bash
on Windows the registry generator's lines ended CR CR LF and the test
matrix's CR LF, and on GitHub's Linux runner (the first run of the
workflow, 47585761254) both byte-diffs failed at the first line ending --
the registry's because Python's csv module ends lines with CR LF unless
told otherwise, the test matrix's because the stored file's lines end
CR LF.

Each generator offers the same three modes through this module:

  (no option)  the generator's own default (see its usage text)
  --check      compare the stored file with a fresh run; change nothing
  --write      replace the stored file with a fresh run

Two rules follow from the protected list (tools/protected_files.py):

  * `--write` never changes a protected file. If the stored file is
    already fresh there is nothing to write; if it is not, the write is
    refused, because the file is regenerated when the fidelity line is
    integrated and not before.
  * `--check` of a generator whose input moves on this line while its
    stored file is protected (`excusable=True`: the test matrix, whose
    input is the test suite) reports the staleness and passes. A
    generator whose input is itself protected (the registry) gets no such
    excuse: its stored file can only go stale if a protected file was
    touched, and that has to fail.
"""
import os
import sys

import protected_files


def stored_bytes(rel_path, root):
    """The stored file's bytes, or None when it does not exist."""
    try:
        with open(os.path.join(root, *rel_path.split("/")), "rb") as f:
            return f.read()
    except FileNotFoundError:
        return None


def difference(stored, fresh):
    """Lines describing how `stored` differs from `fresh` (both bytes);
    empty when they are identical."""
    if stored == fresh:
        return []
    if stored is None:
        return ["the stored file does not exist"]
    if stored.replace(b"\r\n", b"\n") == fresh:
        return ["only the line endings differ: the stored file has CRLF, "
                "the generator writes LF"]
    old = stored.decode("utf-8", errors="replace").splitlines()
    new = fresh.decode("utf-8", errors="replace").splitlines()
    first = next((i for i, (a, b) in enumerate(zip(old, new)) if a != b),
                 min(len(old), len(new)))

    def shown(lines):
        return lines[first][:160] if first < len(lines) else "(end of file)"

    gone, added = len(set(old) - set(new)), len(set(new) - set(old))
    return [
        f"{len(old)} lines stored, {len(new)} generated: "
        f"{gone} stored line(s) are no longer generated, {added} generated line(s) are not stored",
        f"first difference at line {first + 1}:",
        f"  stored:    {shown(old)}",
        f"  generated: {shown(new)}",
    ]


def check(rel_path, text, script, root=protected_files.ROOT, excusable=False):
    """Compare the stored file with `text`. Returns the exit code."""
    diff = difference(stored_bytes(rel_path, root), text.encode("utf-8"))
    if not diff:
        print(f"{rel_path}: fresh")
        return 0
    if excusable and rel_path in protected_files.load(root):
        protected_files.notice(
            f"{rel_path} is stale, excused {protected_files.UNTIL}: {diff[0]}")
        return 0
    print(f"{rel_path} is not what {script} generates:", file=sys.stderr)
    for line in diff:
        print(f"  {line}", file=sys.stderr)
    print(f"fix: python {script} --write", file=sys.stderr)
    return 1


def write(rel_path, text, root=protected_files.ROOT):
    """Replace the stored file with `text`. Returns the exit code."""
    fresh = text.encode("utf-8")
    if stored_bytes(rel_path, root) == fresh:
        print(f"{rel_path}: already fresh, nothing written")
        return 0
    if rel_path in protected_files.load(root):
        print(f"refused: {rel_path} is protected {protected_files.UNTIL}; "
              "it is regenerated when that list is emptied", file=sys.stderr)
        return 1
    with open(os.path.join(root, *rel_path.split("/")), "wb") as f:
        f.write(fresh)
    print(f"wrote {rel_path}")
    return 0


def emit(text):
    """Write `text` to standard output as UTF-8 with its own line endings,
    whatever the platform would otherwise do to them."""
    binary = getattr(sys.stdout, "buffer", None)
    if binary is None:  # a text-only stand-in, as in a test
        sys.stdout.write(text)
        return
    sys.stdout.flush()
    binary.write(text.encode("utf-8"))
    binary.flush()
