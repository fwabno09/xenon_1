#!/usr/bin/env python3
"""Code-size gate: no source file over 1,000 lines, no function over 100.

Two limits, the same for every source file in the repository:

  * a FILE holds at most MAX_FILE_LINES lines;
  * a FUNCTION holds at most MAX_FUNCTION_LINES lines of code. Code lines
    are counted the way `clippy::too_many_lines` counts them: the lines
    strictly between the function's opening and closing brace, leaving out
    blank lines and lines that are only a comment.

Files and functions that were already over a limit when the gate was
introduced are listed in tools/code-size-baseline.txt, each with the size
it had. That list is a RATCHET, not an allowance:

  * a listed item may shrink but never grow past its recorded size;
  * an item that has come back within the limit must be taken off the list
    (the gate fails until it is), so it cannot quietly grow again;
  * nothing may be added: a new file or function over a limit fails.

`--update-baseline` rewrites the list from what is measured now. It refuses
to add an entry or raise a recorded size unless `--allow-growth` is also
given, so that widening the list is always a deliberate, reviewed act.

What is measured: every file `git ls-files` reports whose extension is in
SOURCE_EXTENSIONS, outside EXCLUDED_PREFIXES. A file whose first lines
carry the marker `@generated` is data that a tool wrote, not code a person
maintains, and is exempt from the file limit (its functions still count).

How functions are found:

  * Rust (`.rs`): every `fn name ... { ... }`, nested ones included, found
    on a copy of the text in which comments are blanked and string contents
    are masked, so a brace inside a string or a comment is never counted.
  * JavaScript (`.js`): every top-level block -- a line at column 0 that
    ends with `{`, up to the first later line that starts with `}`. The
    page's script is written as top-level functions and listeners, so this
    is every unit a person reads as one piece.
  * Python (`.py`): every `def`, by indentation.

Usage: python tools/check_code_size.py [--root DIR] [--report]
                                       [--update-baseline [--allow-growth]]

Exit 0 when nothing is over a limit beyond the baseline; exit 1 with every
problem printed; exit 2 on a usage or environment error.
"""
import argparse
import os
import re
import subprocess
import sys

MAX_FILE_LINES = 1000
MAX_FUNCTION_LINES = 100

SOURCE_EXTENSIONS = (".rs", ".js", ".css", ".html", ".py", ".ps1")

# Not code this repository maintains: the frozen v1.8 record, fixture
# inputs (zipped byte for byte into decks), and bundled data.
EXCLUDED_PREFIXES = (
    "archive/",
    "corpus/",
    "tools/fixture-src/",
    "crates/xenon-viewer/assets/",
)

BASELINE_PATH = "tools/code-size-baseline.txt"
GENERATED_MARKER = "@generated"

BASELINE_HEADER = """\
# Code-size baseline -- read tools/check_code_size.py before editing.
#
# Every line names a file or a function that was already over a limit when
# the gate was introduced, with the size it had then. This list only ever
# gets shorter: an item may shrink, may not grow, and must be removed once
# it is back within the limit. Nothing new may be added.
#
#   file <lines> <path>
#   fn <code lines> <path>::<function name>
"""


# --------------------------------------------------------------------------
# Measuring
# --------------------------------------------------------------------------

def mask_rust(text):
    """Return `text` with comments blanked and string contents masked.

    Same length and the same line breaks as the input, so offsets and line
    numbers still line up. Comment characters become spaces; the characters
    inside string and character literals become `x` (the delimiters stay),
    so a line that holds only part of a string still counts as code.
    """
    out = []
    i, n = 0, len(text)

    def keep_newlines(chunk, fill):
        return "".join("\n" if c == "\n" else fill for c in chunk)

    while i < n:
        c = text[i]
        nxt = text[i + 1] if i + 1 < n else ""
        if c == "/" and nxt == "/":
            j = text.find("\n", i)
            j = n if j < 0 else j
            out.append(" " * (j - i))
            i = j
        elif c == "/" and nxt == "*":
            depth, j = 1, i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif text.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            out.append(keep_newlines(text[i:j], " "))
            i = j
        elif c == '"' or (c in "rbc" and _raw_or_prefixed_string_at(text, i)):
            j, open_len, close = _string_extent(text, i)
            body = text[i + open_len:j - len(close)] if j - len(close) >= i + open_len else ""
            out.append(text[i:i + open_len] + keep_newlines(body, "x") + close)
            i = j
        elif c == "'":
            j = _char_literal_end(text, i)
            if j:
                out.append("'" + "x" * (j - i - 2) + "'")
                i = j
            else:
                out.append(c)  # a lifetime or a loop label
                i += 1
        else:
            out.append(c)
            i += 1
    return "".join(out)


def _raw_or_prefixed_string_at(text, i):
    """Whether a string literal with a prefix (r, b, br, c, cr) starts at i."""
    if i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_"):
        return False
    return re.match(r'(?:br|cr|r)#*"|[bc]"', text[i:i + 40]) is not None


def _string_extent(text, i):
    """(end offset, length of the opening delimiter, closing delimiter)."""
    raw = re.match(r'(?:br|cr|r)(#*)"', text[i:i + 40])
    if raw:
        close = '"' + raw.group(1)
        j = text.find(close, i + raw.end())
        j = len(text) if j < 0 else j + len(close)
        return j, raw.end(), close
    open_len = 1 if text[i] == '"' else 2
    j = i + open_len
    while j < len(text) and text[j] != '"':
        j += 2 if text[j] == "\\" else 1
    return min(j + 1, len(text)), open_len, '"'


def _char_literal_end(text, i):
    """End offset of the character literal that starts at i, or None when
    the quote starts a lifetime or a label instead."""
    if text.startswith("\\", i + 1):
        j = text.find("'", i + 3)
        return j + 1 if 0 < j <= i + 12 else None
    if i + 2 < len(text) and text[i + 2] == "'" and text[i + 1] != "'":
        return i + 3
    return None


_RUST_FN = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)")


def rust_functions(text):
    """[(name, first line, code lines)] for every function with a body."""
    masked = mask_rust(text)
    line_starts = [0]
    for m in re.finditer("\n", masked):
        line_starts.append(m.end())
    lines = masked.split("\n")

    def line_of(offset):
        lo, hi = 0, len(line_starts) - 1
        while lo < hi:
            mid = (lo + hi + 1) // 2
            if line_starts[mid] <= offset:
                lo = mid
            else:
                hi = mid - 1
        return lo

    found = []
    for m in _RUST_FN.finditer(masked):
        open_at = _body_open(masked, m.end())
        if open_at is None:
            continue
        close_at = _matching_brace(masked, open_at)
        first, last = line_of(open_at), line_of(close_at)
        code = sum(1 for k in range(first + 1, last) if lines[k].strip())
        found.append((m.group(1), line_of(m.start()) + 1, code))
    return found


def _body_open(masked, i):
    """Offset of the `{` that opens the body of the function whose name
    ends at i, or None for a declaration that ends in `;`."""
    depth = 0
    for j in range(i, len(masked)):
        c = masked[j]
        if c in "([":
            depth += 1
        elif c in ")]":
            depth -= 1
        elif depth == 0 and c == "{":
            return j
        elif depth == 0 and c == ";":
            return None
    return None


def _matching_brace(masked, open_at):
    depth = 0
    for j in range(open_at, len(masked)):
        if masked[j] == "{":
            depth += 1
        elif masked[j] == "}":
            depth -= 1
            if depth == 0:
                return j
    return len(masked) - 1


def js_functions(text):
    """[(name, first line, code lines)] for every top-level block."""
    lines = text.split("\n")
    found = []
    i = 0
    while i < len(lines):
        line = lines[i]
        opens = line and not line[0].isspace() and not line.startswith("//") and line.rstrip().endswith("{")
        if not opens:
            i += 1
            continue
        j = i + 1
        while j < len(lines) and not lines[j].startswith("}"):
            j += 1
        body = lines[i + 1:j]
        code = sum(1 for b in body if b.strip() and not b.strip().startswith("//"))
        named = re.match(r"(?:async )?function\*? (\w+)", line)
        found.append((named.group(1) if named else line.strip()[:60], i + 1, code))
        i = j + 1
    return found


def python_functions(text):
    """[(name, first line, code lines)] for every `def`."""
    lines = text.split("\n")
    found = []
    for i, line in enumerate(lines):
        m = re.match(r"(\s*)(?:async\s+)?def\s+(\w+)", line)
        if not m:
            continue
        indent = len(m.group(1))
        code = 0
        for later in lines[i + 1:]:
            if later.strip() and len(later) - len(later.lstrip()) <= indent:
                break
            if later.strip() and not later.strip().startswith("#"):
                code += 1
        found.append((m.group(2), i + 1, code))
    return found


FUNCTION_FINDERS = {".rs": rust_functions, ".js": js_functions, ".py": python_functions}


def measure(root, paths):
    """({path: lines} for files over the limit,
        {"path::name": code lines} for functions over the limit)."""
    big_files, long_fns = {}, {}
    for rel in paths:
        try:
            with open(os.path.join(root, rel), encoding="utf-8", errors="replace", newline="") as f:
                text = f.read()
        except OSError:
            continue
        count = text.count("\n") + (0 if text.endswith("\n") or not text else 1)
        generated = GENERATED_MARKER in "\n".join(text.split("\n", 5)[:5])
        if count > MAX_FILE_LINES and not generated:
            big_files[rel] = count
        finder = FUNCTION_FINDERS.get(os.path.splitext(rel)[1])
        if not finder:
            continue
        for name, _line, code in finder(text):
            if code > MAX_FUNCTION_LINES:
                key = f"{rel}::{name}"
                long_fns[key] = max(code, long_fns.get(key, 0))
    return big_files, long_fns


def source_paths(root):
    """Every tracked source file the gate measures, sorted."""
    try:
        out = subprocess.run(
            ["git", "ls-files", "-z"], cwd=root, capture_output=True, check=True
        ).stdout.decode("utf-8", errors="replace")
    except (OSError, subprocess.CalledProcessError) as e:
        raise RuntimeError(f"cannot list the repository's files: {e}") from e
    paths = [p for p in out.split("\0") if p]
    return sorted(
        p for p in paths
        if p.endswith(SOURCE_EXTENSIONS) and not p.startswith(EXCLUDED_PREFIXES)
    )


# --------------------------------------------------------------------------
# The baseline
# --------------------------------------------------------------------------

def read_baseline(path):
    """({path: lines}, {"path::name": lines}) from the baseline file."""
    files, fns = {}, {}
    if not os.path.exists(path):
        return files, fns
    with open(path, encoding="utf-8") as f:
        for number, raw in enumerate(f, 1):
            line = raw.strip()
            if not line or line.startswith("#"):
                continue
            parts = line.split(" ", 2)
            if len(parts) != 3 or parts[0] not in ("file", "fn") or not parts[1].isdigit():
                raise ValueError(f"{path}:{number}: not `file|fn <lines> <name>`: {line}")
            (files if parts[0] == "file" else fns)[parts[2]] = int(parts[1])
    return files, fns


def write_baseline(path, files, fns):
    rows = [f"file {n} {p}" for p, n in sorted(files.items())]
    rows += [f"fn {n} {k}" for k, n in sorted(fns.items())]
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(BASELINE_HEADER + "\n".join(rows) + ("\n" if rows else ""))


def compare(kind, limit, measured, allowed):
    """Problems for one kind ("file" or "function") against its baseline."""
    problems = []
    for name, size in sorted(measured.items()):
        if name not in allowed:
            problems.append(f"{kind} over the limit of {limit}: {name} ({size})")
        elif size > allowed[name]:
            problems.append(
                f"{kind} grew past its baseline: {name} ({size}, baseline {allowed[name]})"
            )
    for name in sorted(set(allowed) - set(measured)):
        problems.append(
            f"{kind} is back within the limit: remove `{name}` from {BASELINE_PATH}"
        )
    return problems


def check(root):
    """Every problem the gate finds under `root`, as printable lines."""
    big_files, long_fns = measure(root, source_paths(root))
    base_files, base_fns = read_baseline(os.path.join(root, BASELINE_PATH))
    return (compare("file", MAX_FILE_LINES, big_files, base_files)
            + compare("function", MAX_FUNCTION_LINES, long_fns, base_fns))


def update_baseline(root, allow_growth):
    """Rewrite the baseline from what is measured now. Returns the entries
    that would be added or raised, which are refused unless allowed."""
    big_files, long_fns = measure(root, source_paths(root))
    path = os.path.join(root, BASELINE_PATH)
    base_files, base_fns = read_baseline(path)
    grown = [
        name for measured, allowed in ((big_files, base_files), (long_fns, base_fns))
        for name, size in sorted(measured.items())
        if size > allowed.get(name, 0)
    ]
    if grown and not allow_growth:
        return grown
    write_baseline(path, big_files, long_fns)
    return []


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--root", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
    parser.add_argument("--report", action="store_true", help="print what is over a limit, and pass or fail as usual")
    parser.add_argument("--update-baseline", action="store_true")
    parser.add_argument("--allow-growth", action="store_true")
    args = parser.parse_args(argv)
    root = os.path.abspath(args.root)
    try:
        if args.update_baseline:
            refused = update_baseline(root, args.allow_growth)
            for name in refused:
                print(f"refused (new or grown, needs --allow-growth): {name}", file=sys.stderr)
            return 1 if refused else 0
        if args.report:
            big_files, long_fns = measure(root, source_paths(root))
            for name, size in sorted(big_files.items(), key=lambda kv: -kv[1]):
                print(f"file {size} {name}")
            for name, size in sorted(long_fns.items(), key=lambda kv: -kv[1]):
                print(f"fn {size} {name}")
            print(f"{len(big_files)} files over {MAX_FILE_LINES} lines; "
                  f"{len(long_fns)} functions over {MAX_FUNCTION_LINES} code lines")
        problems = check(root)
    except (RuntimeError, ValueError) as e:
        print(f"check_code_size: {e}", file=sys.stderr)
        return 2
    for problem in problems:
        print(problem, file=sys.stderr)
    if problems:
        print(f"check_code_size: {len(problems)} problem(s)", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
