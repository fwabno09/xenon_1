#!/usr/bin/env python3
"""Regenerate registry.csv from the Appendix B enumeration (archive-level generator).

Within this archive, the source of truth for per-ID metadata is the enumeration
longtable in appendix/appB.tex; this script derives tools/registry.csv from it so
the typeset appendix and the CSV cannot drift (CI diffs the committed CSV against
a fresh run). The repository-level generator (specs/*.md -> registry.csv +
appendix) replaces this at Phase-0 wk-1 (DEV-REQ-2; review item F7a).

Usage: python3 tools/gen_registry.py [appB.tex path] > registry.csv-candidate
(cwd-independent: the default input is anchored to this script's location)
"""
import csv, re, sys
from pathlib import Path

DEFAULT_INPUT = Path(__file__).resolve().parent.parent / 'appendix' / 'appB.tex'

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

def main(path: str) -> int:
    text = open(path, encoding='utf-8').read()
    m = re.search(r'\\section\{Full enumeration[^}]*\}(.*?)\\end\{longtable\}', text, re.S)
    if not m:
        print("enumeration table not found", file=sys.stderr); return 2
    body = m.group(1)
    sys.stdout.reconfigure(newline="\n")
    w = csv.writer(sys.stdout, lineterminator="\n")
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
    print(f"rows: {n}", file=sys.stderr)
    return 0 if n > 200 else 1

if __name__ == '__main__':
    sys.exit(main(sys.argv[1] if len(sys.argv) > 1 else str(DEFAULT_INPUT)))
