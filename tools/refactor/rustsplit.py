"""Move whole top-level items of a Rust file into other files, verbatim.

    items = parse_items(text)          # every top-level item, in order
    item.kind, item.name, item.text    # text includes its doc comments
                                       # and attributes

An item is found on a comment- and string-masked copy of the text (the
gate's own `mask_rust`), so braces in strings and comments never count.
Nothing is retyped: an item's text is a slice of the original file.
"""
import os
import re
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from check_code_size import mask_rust  # noqa: E402

ITEM_START = re.compile(
    r"(?:pub(?:\([a-z:]+\))?\s+)?(?:unsafe\s+|async\s+|const\s+(?=fn)|extern\s+\"[^\"]*\"\s+)*"
    r"(fn|struct|enum|union|const|static|impl|type|trait|mod|use|macro_rules!)\b\s*(?:mut\s+)?"
    r"([A-Za-z_][A-Za-z0-9_]*)?"
)


class Item:
    def __init__(self, kind, name, first, last, lines):
        self.kind, self.name = kind, name
        self.first, self.last = first, last  # 0-based, inclusive, with leading block
        self.text = "\n".join(lines[first:last + 1])

    @property
    def key(self):
        return f"{self.kind} {self.name}"

    def __repr__(self):
        return f"<{self.key} {self.first + 1}-{self.last + 1}>"


def parse_items(text):
    """Every top-level item of `text`, in order, with its leading comments
    and attributes. Lines between items (blank lines, loose comments) are
    not part of any item."""
    lines = text.split("\n")
    masked = mask_rust(text).split("\n")
    items = []
    i, n = 0, len(lines)
    while i < n:
        m = ITEM_START.match(masked[i]) if masked[i] and not masked[i][0].isspace() else None
        if not m:
            i += 1
            continue
        kind, name = m.group(1), m.group(2)
        if kind == "impl":
            name = _impl_name(masked[i])
        elif kind == "use":
            name = lines[i].strip()
        # The item's end: balance every bracket from its first line on.
        depth, j, seen_brace = 0, i, False
        end = None
        while j < n and end is None:
            for c in masked[j]:
                if c in "([{":
                    depth += 1
                    seen_brace = seen_brace or c == "{"
                elif c in ")]}":
                    depth -= 1
                    if depth == 0 and c == "}" and kind not in ("const", "static", "type", "use"):
                        end = j
                        break
                elif c == ";" and depth == 0:
                    end = j
                    break
            j += 1
        if end is None:
            end = n - 1
        # The leading block: doc comments, attributes and comments directly above.
        # Inner docs and inner attributes (`//!`, `#![..]`) belong to the
        # enclosing module, never to the item that happens to follow them.
        first = i
        while first > 0 and lines[first - 1].strip() and lines[first - 1].lstrip().startswith(("//", "#[")) \
                and not lines[first - 1].startswith(("//!", "#![")) \
                and not lines[first - 1][0].isspace():
            first -= 1
        # A multi-line attribute above (rare): its closing line.
        items.append(Item(kind, name, first, end, lines))
        i = end + 1
    return items


def _impl_name(masked_line):
    rest = masked_line.split("impl", 1)[1]
    rest = re.sub(r"^\s*<[^>]*>", "", rest)
    rest = rest.split("{")[0].strip()
    if " for " in rest:
        left, right = rest.split(" for ", 1)
        return f"{left.strip()} for {right.strip()}"
    return rest


def add_visibility(item_text, visibility="pub(crate)"):
    """The item with `visibility` on its declaration line, when it has none."""
    lines = item_text.split("\n")
    for k, line in enumerate(lines):
        if line and not line[0].isspace() and not line.startswith(("//", "#")):
            if not line.startswith("pub"):
                lines[k] = f"{visibility} {line}"
            break
    return "\n".join(lines)


def publish_fields(item_text, fields, visibility="pub(crate)"):
    """A struct with `visibility` on the named fields."""
    out = []
    for line in item_text.split("\n"):
        m = re.match(r"(\s+)([a-z_][a-z0-9_]*): ", line)
        if m and m.group(2) in fields and not line.lstrip().startswith("pub"):
            line = f"{m.group(1)}{visibility} {line.lstrip()}"
        out.append(line)
    return "\n".join(out)


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


if __name__ == "__main__":
    src = open(sys.argv[1], encoding="utf-8").read()
    for it in parse_items(src):
        print(f"{it.first + 1:6d}-{it.last + 1:<6d} {it.last - it.first + 1:5d}  {it.key[:90]}")
