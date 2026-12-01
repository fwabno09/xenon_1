"""modsplit, plus two more kinds of cut:

  * one large `impl T { ... }` shared out among the submodules, each
    getting an `impl T` of its own with the methods assigned to it;
  * an in-file `mod tests { ... }` moved to `<module>/tests/`, its tests
    grouped into files.

Everything else is modsplit's: items and methods move verbatim, and the
compiler decides visibility and imports.
"""
import os
import re

from modsplit import (ROOT, Plan, Split, declared_visibility, parse_items, publish_methods, write)
from check_code_size import mask_rust


def dedent(block, by=4):
    """Remove `by` leading spaces from every line not inside a string."""
    masked = mask_rust(block).split("\n")
    pad = " " * by
    return "\n".join(raw[by:] if m.startswith(pad) else raw for raw, m in zip(block.split("\n"), masked))


def deeper_includes(text, levels):
    """`include_bytes!("../x")` in text that moved `levels` directories down."""
    if not levels:
        return text
    return re.sub(r'(include_(?:bytes|str)!\(\s*")(\.\./)', lambda m: m.group(1) + "../" * levels + m.group(2), text)


def strip_banners(block_lines):
    block = [l for l in block_lines if not re.match(r"\s*// -{10,}", l)]
    while block and not block[0].strip():
        block = block[1:]
    while block and not block[-1].strip():
        block = block[:-1]
    return block


class Member:
    def __init__(self, name, kind, text, at, lead):
        self.name, self.kind, self.text, self.at, self.lead = name, kind, text, at, lead


def explode(item, item_first_line):
    """(header lines, members, footer line) of a braced item (`impl`, `mod`).
    A member's `at` is the 1-based line of its declaration in the original
    file; its text is the original lines, indentation and all."""
    lines = item.text.split("\n")
    masked = mask_rust(item.text).split("\n")
    depth, open_line = 0, None
    for i, l in enumerate(masked):
        for ch in l:
            if ch == "{":
                depth += 1
                if depth == 1 and open_line is None:
                    open_line = i
            elif ch == "}":
                depth -= 1
        if open_line is not None:
            break
    assert open_line is not None and lines[-1].strip() == "}", item.key
    header, body, footer = lines[:open_line + 1], lines[open_line + 1:-1], lines[-1]
    flat = dedent("\n".join(body))
    members, prev_end = [], -1
    for m in parse_items(flat):
        lead = strip_banners(body[prev_end + 1:m.first])
        prev_end = m.last
        text = "\n".join(body[m.first:m.last + 1])
        mlines = flat.split("\n")[m.first:m.last + 1]
        k = next(i for i, l in enumerate(mlines) if l and not l.startswith(("//", "#")))
        at = item_first_line + open_line + 1 + m.first + k + 1
        members.append(Member(m.name if m.kind != "use" else m.text.strip(), m.kind, text, at, "\n".join(lead)))
    tail = strip_banners(body[prev_end + 1:])
    return header, members, footer, "\n".join(tail)


class Plan2(Plan):
    def __init__(self, *args, impl_ranges=None, tests=None, **kwargs):
        super().__init__(*args, **kwargs)
        self.impl_ranges = impl_ranges or {}   # impl key -> {sub: [(a, b)]}
        self.tests = tests                     # {"groups": {stem: [(a, b)]}, "docs": {stem: text}, "mod_doc": text}


class Split2(Split):
    def __init__(self, plan):
        super().__init__(plan)
        by_key = {it.key: it for it in self.items}
        self.exploded = {}
        for key, ranges in plan.impl_ranges.items():
            it = by_key[key]
            header, members, footer, tail = explode(it, it.first)
            homes = {}
            for m in members:
                for sub, spans in ranges.items():
                    if any(a <= m.at <= b for a, b in spans):
                        homes[id(m)] = sub
            self.exploded[key] = (header, members, footer, tail, homes)
        self.tests_item = by_key.get("mod tests") if plan.tests else None
        if self.tests_item is not None:
            it = self.tests_item
            header, members, footer, tail = explode(it, it.first)
            self.tests_parts = (header, members, footer, tail)

    # --- generation -------------------------------------------------------------
    def member_text(self, m):
        text = m.text
        if m.kind == "fn" and m.name in self.methods:
            text = publish_methods(text, {m.name}, "pub(super)")
        return (m.lead + "\n\n" if m.lead else "") + text

    def impl_block(self, header, members, footer, tail=""):
        body = "\n\n".join(self.member_text(m) for m in members)
        return "\n".join(header) + "\n" + body + ("\n\n" + tail if tail else "") + "\n" + footer

    def item_text(self, it):
        if it.key in self.exploded:
            header, members, footer, tail, homes = self.exploded[it.key]
            stay = [m for m in members if id(m) not in homes]
            return self.impl_block(header, stay, footer, tail) if stay or tail else ""
        if self.tests_item is not None and it is self.tests_item:
            # every attribute the module carried stays on its declaration
            header = self.tests_parts[0]
            attrs = [l for l in header if l.startswith("#[")]
            return "\n".join(attrs + ["mod tests;"])
        return super().item_text(it)

    def generate(self):
        super().generate()
        # the impl blocks each submodule gets
        for key, (header, members, footer, _tail, homes) in self.exploded.items():
            per = {}
            for m in members:
                if id(m) in homes:
                    per.setdefault(homes[id(m)], []).append(m)
            bare = [l for l in header if not l.lstrip().startswith(("///", "//!"))]
            for sub, ms in per.items():
                path = os.path.join(self.dir, sub + ".rs")
                text = open(path, encoding="utf-8").read().rstrip("\n")
                block = deeper_includes(self.impl_block(bare, ms, footer), 0 if self.plan.root_module else 1)
                write(path, text + "\n\n" + block + "\n")
        if self.tests_item is not None:
            self.write_tests()
        # an impl whose members all moved leaves an empty slot in the parent
        text = open(self.path, encoding="utf-8").read()
        write(self.path, re.sub(r"\n{3,}", "\n\n", text))

    def write_tests(self):
        plan = self.plan.tests
        header, members, _footer, _tail = self.tests_parts
        it = self.tests_item
        body_lines = it.text.split("\n")[len(header):-1]
        loose_attrs = [dedent(l) for l in body_lines if l.strip().startswith("#![")]
        groups = {stem: [] for stem in plan["groups"]}
        shared = []
        for m in members:
            is_test = m.kind == "fn" and "#[test]" in m.text.split("fn " + m.name)[0]
            home = None
            for stem, spans in plan["groups"].items():
                if any(a <= m.at <= b for a, b in spans):
                    home = stem
            text = dedent((m.lead + "\n\n" if m.lead else "") + m.text)
            if is_test and home:
                groups[home].append(text)
            elif home and not is_test and m.kind != "use" and plan.get("helpers_follow"):
                groups[home].append(text)
            else:
                assert not is_test, f"test in no group: {m.name} at line {m.at}"
                shared.append((m.kind, text))
        tdir = os.path.join(self.dir, "tests")
        deeper = 1 if self.plan.root_module else 2
        for stem, texts in groups.items():
            head = plan["docs"][stem].rstrip("\n") + "\n\nuse super::*;\n\n"
            write(os.path.join(tdir, stem + ".rs"), head + deeper_includes("\n\n".join(texts), deeper) + "\n")
        uses = sorted({t for k, t in shared if k == "use"})
        rest = [t for k, t in shared if k != "use"]
        mods = "\n".join(f"mod {stem};" for stem in sorted(groups))
        parts = [plan["mod_doc"].rstrip("\n") + ("\n" + "\n".join(loose_attrs) if loose_attrs else ""), mods,
                 "\n".join(uses), deeper_includes("\n\n".join(rest), deeper)]
        write(os.path.join(tdir, "mod.rs"), "\n\n".join(p for p in parts if p.strip()) + "\n")

    # --- asking the compiler ------------------------------------------------------
    def module_of(self, file_path):
        rel = file_path.replace("\\", "/")
        d = self.plan.file[:-3] + "/tests/"
        if d in rel:
            return "#tests"
        return super().module_of(file_path)

    def learn(self, out):
        self.need.setdefault("#tests", set())
        self.unused.setdefault("#tests", set())
        self.extra.setdefault("#tests", set())
        changed = super().learn(out)
        moved = self.need.pop("#tests", set())
        if moved - self.test_need:
            self.test_need |= moved
            changed = True
        self.unused.pop("#tests", None)
        self.extra.pop("#tests", None)
        return changed


def run2(plan):
    s = Split2(plan)
    out = s.settle()
    seen = set()
    for l in out.split("\n"):
        if re.search(r": (error|warning)", l):
            key = re.sub(r":\d+:\d+", "", l)
            where = s.module_of(re.split(r":\d+:\d+", l)[0])
            if key not in seen and ("error" in l or where is not None):
                seen.add(key)
                print(l[:230])
    return s
