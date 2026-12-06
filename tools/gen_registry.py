#!/usr/bin/env python3
"""Regenerate registry.csv from the Appendix B enumeration (archive-level generator).

Within this archive, the source of truth for per-ID metadata is the enumeration
longtable in appendix/appB.tex; this script derives tools/registry.csv from it so
the typeset appendix and the CSV cannot drift (CI diffs the committed CSV against
a fresh run). The repository-level generator (specs/*.md -> registry.csv +
appendix) replaces this at Phase-0 wk-1 (DEV-REQ-2; review item F7a).

Usage: python tools/gen_registry.py --check    compare tools/registry.csv with a fresh run
       python tools/gen_registry.py --write    replace tools/registry.csv
       python tools/gen_registry.py [appB.tex path]    the CSV on standard output
(cwd-independent: the default input is anchored to this script's location)

The CSV is UTF-8 with LF line endings on every platform; tools/freshness.py
says why the comparison is not left to a shell redirect and `cmp`.
"""
import argparse, csv, io, re, sys
from pathlib import Path

import freshness

DEFAULT_INPUT = Path(__file__).resolve().parent.parent / 'appendix' / 'appB.tex'
STORED = 'tools/registry.csv'

def detex(s: str) -> str:
    s = s.replace(r'\\_', '_').replace(r'\_', '_')
    s = re.sub(r'\\texttt\{([^{}]*)\}', r'\1', s)
    s = re.sub(r'\\textbf\{([^{}]*)\}', r'\1', s)
    s = re.sub(r'\\S\s*', 'sec ', s)
    s = s.replace(r'\,', ' ').replace('~', ' ').replace(r'\%', '%')
    s = re.sub(r'\$([^$]*)\$', r'\1', s)
    s = re.sub(r'\\(geq|leq)', lambda m: {'geq': '>=', 'leq': '<='}[m.group(1)], s)
    s = re.sub(r'\\[a-zA-Z]+', '', s)
    return re.sub(r'\s+', ' ', s).strip()

def generate(path: str):
    """(the CSV text, the number of rows); (None, 0) when the enumeration
    table is not found in `path`."""
    with open(path, encoding='utf-8') as f:
        text = f.read()
    m = re.search(r'\\section\{Full enumeration[^}]*\}(.*?)\\end\{longtable\}', text, re.S)
    if not m:
        return None, 0
    body = m.group(1)
    out = io.StringIO(newline='')
    w = csv.writer(out, lineterminator='\n')
    w.writerow(["id", "title", "source", "test_family", "phase", "gate"])
    n = 0
    for line in body.splitlines():
        line = line.strip()
        if not line.endswith(r'\\') or line.startswith(('%', r'\toprule', r'\midrule',
                                                        r'\bottomrule', r'\endhead', r'\textbf')):
            continue
        cells = [detex(c) for c in line[:-2].split('&')]
        if len(cells) != 6 or not re.match(r'^[A-Z]+-(REQ|INV)-\d+[a-z]?$', cells[0]):
            continue
        w.writerow(cells); n += 1
    return out.getvalue(), n

def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument('input', nargs='?', default=str(DEFAULT_INPUT))
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--check', action='store_true')
    mode.add_argument('--write', action='store_true')
    args = parser.parse_args(argv)
    text, n = generate(args.input)
    if text is None:
        print("enumeration table not found", file=sys.stderr); return 2
    print(f"rows: {n}", file=sys.stderr)
    if n <= 200:
        print("fewer than 201 rows: the enumeration was not read whole", file=sys.stderr)
        return 1
    if args.check:
        return freshness.check(STORED, text, 'tools/gen_registry.py')
    if args.write:
        return freshness.write(STORED, text)
    freshness.emit(text)
    return 0

if __name__ == '__main__':
    sys.exit(main())
