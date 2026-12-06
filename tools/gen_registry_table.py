#!/usr/bin/env python3
"""Render tools/registry.csv as the Appendix B longtable (LaTeX).
Same no-drift discipline as gen_registry.py: the CSV is the input,
this rendering is a projection; docs CI diffs a fresh run against the
checked-in appendix/appB-registry-table.tex.

Usage: python tools/gen_registry_table.py --check    compare the stored table with a fresh run
       python tools/gen_registry_table.py [--write]  replace the stored table

The table is UTF-8 with LF line endings on every platform, and a table
that is already fresh is not written again (tools/freshness.py).
"""
import argparse, csv, sys
from pathlib import Path

import freshness

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "tools" / "registry.csv"
STORED = "appendix/appB-registry-table.tex"

def esc(s):
    for a, b in [("\\", "\\textbackslash{}"), ("&", "\\&"), ("%", "\\%"),
                 ("#", "\\#"), ("_", "\\_"), ("$", "\\$"),
                 ("{", "\\{"), ("}", "\\}")]:
        s = s.replace(a, b)
    return s

def generate(src=SRC):
    """(the LaTeX text, the number of rows) for the registry at `src`."""
    with open(src, newline="", encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    out = []
    out.append("% AUTO-GENERATED from tools/registry.csv by tools/gen_registry_table.py -- do not edit by hand\n")
    out.append("\\section{Full registry table (v1.9, generated)}\n")
    out.append("Generated from \\texttt{tools/registry.csv} (itself generated from this appendix's enumeration): three artifacts, one source; docs CI diffs this rendering against a fresh generator run. Columns: id; title; source decision/spec; verifying test family; phase; gate class (H hard / T target / S soft). Owner and per-row status live in the repository issue links (post-v0.1 operational data, not spec content); until the repo exists they are uniformly (engine team, pending) and the column is omitted rather than padded.\n")
    out.append("{\\footnotesize\n\\begin{longtable}{@{}L{1.8cm} L{6.4cm} L{1.4cm} L{2.6cm} L{0.7cm} L{0.6cm}@{}}\n")
    out.append("\\toprule\n\\textbf{ID} & \\textbf{Title} & \\textbf{Src} & \\textbf{Test family} & \\textbf{Ph} & \\textbf{G} \\\\\n\\midrule\n\\endhead\n\\bottomrule\n\\endfoot\n")
    prev_prefix = None
    for r in rows:
        prefix = r["id"].split("-")[0]
        if prev_prefix is not None and prefix != prev_prefix:
            out.append("\\midrule\n")
        prev_prefix = prefix
        out.append(f'{esc(r["id"])} & {esc(r["title"])} & {esc(r["source"])} & {esc(r["test_family"])} & {esc(r["phase"])} & {esc(r["gate"])} \\\\\n')
    out.append("\\end{longtable}}\n")
    return "".join(out), len(rows)

def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--write", action="store_true")
    args = parser.parse_args(argv)
    text, n = generate()
    print(f"rows: {n}", file=sys.stderr)
    if args.check:
        return freshness.check(STORED, text, "tools/gen_registry_table.py")
    return freshness.write(STORED, text)

if __name__ == "__main__":
    sys.exit(main())
