"""Split one Rust module file into itself plus submodule files.

    run(Plan(...))

Items move verbatim (text is sliced, never retyped). The script then asks
the compiler what each new file is missing and settles, by itself:

  * visibility  -- an item another file now needs becomes `pub(super)`;
  * imports     -- every file starts with the original file's `use` lines
                   and loses the ones the compiler reports unused, and
                   gains `use super::<home>::<name>` for each item of the
                   old module it refers to;
  * re-exports  -- an item that was `pub` / `pub(crate)` is re-exported
                   from the parent with the same visibility, so its path
                   from outside is unchanged.

A plan maps each top-level item (by "kind name", e.g. "fn add_shape") to a
submodule; what is not mapped stays in the parent file.
"""
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rustsplit import parse_items, write

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from check_code_size import mask_rust  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))


class Plan:
    def __init__(self, file, package, modules, docs, check_args=None, orig=None, test_only=()):
        self.file = file                # repo-relative path of the module file
        self.package = package          # cargo package, for `cargo check -p`
        self.modules = modules          # {submodule: [item keys]}
        self.docs = docs                # {submodule: "//! ..." text}
        self.check_args = check_args or ["--all-targets"]
        # A crate root (main.rs, lib.rs) has its submodules beside it, not in
        # a directory named after it.
        self.root_module = os.path.basename(file) in ("main.rs", "lib.rs")
        self.orig = orig                # saved copy of the original file
        self.test_only = set(test_only)


def expand_use(stmt):
    """`use a::{b, c::d as e};` -> ["a::b", "a::c::d as e"] (pub kept apart)."""
    m = re.match(r"\s*((?:pub(?:\([a-z:]+\))?\s+)?)use\s+(.*);\s*$", stmt, re.S)
    assert m, stmt
    vis, body = m.group(1).strip(), re.sub(r"\s+", " ", m.group(2).strip())

    def walk(prefix, text):
        text = text.strip()
        if "{" not in text:
            return [prefix + text]
        head, rest = text.split("{", 1)
        assert rest.endswith("}"), text
        inner, out, depth, cur = rest[:-1], [], 0, ""
        for ch in inner:
            if ch == "," and depth == 0:
                if cur.strip():
                    out += walk(prefix + head, cur)
                cur = ""
                continue
            depth += ch == "{"
            depth -= ch == "}"
            cur += ch
        if cur.strip():
            out += walk(prefix + head, cur)
        return out

    return vis, walk("", body)


def use_name(path):
    """The name an import brings into scope."""
    if " as " in path:
        return path.split(" as ")[1].strip()
    last = path.split("::")[-1]
    return path.split("::")[-2] if last == "self" else last


def render_uses(paths):
    """Single-path imports regrouped by parent path, one `use` per parent."""
    groups = {}
    for p in sorted(set(paths)):
        if "::" in p.split(" as ")[0]:
            parent, leaf = p.rsplit("::", 1) if " as " not in p else (p.split(" as ")[0].rsplit("::", 1)[0], p.split(" as ")[0].rsplit("::", 1)[1] + " as " + p.split(" as ")[1])
        else:
            parent, leaf = "", p
        groups.setdefault(parent, []).append(leaf)
    lines = []
    for parent in sorted(groups):
        leaves = sorted(groups[parent])
        if not parent:
            lines += [f"use {l};" for l in leaves]
        elif len(leaves) == 1:
            lines.append(f"use {parent}::{leaves[0]};")
        else:
            lines.append(f"use {parent}::{{{', '.join(leaves)}}};")
    return lines


def declared_visibility(item_text):
    for line in item_text.split("\n"):
        if line and not line[0].isspace() and not line.startswith(("//", "#")):
            m = re.match(r"(pub(?:\([a-z:]+\))?)\s", line)
            return m.group(1) if m else ""
    return ""


def with_visibility(item_text, vis):
    lines = item_text.split("\n")
    for k, line in enumerate(lines):
        if line and not line[0].isspace() and not line.startswith(("//", "#")):
            if not line.startswith("pub"):
                lines[k] = f"{vis} {line}"
            break
    return "\n".join(lines)


def publish_fields(item_text, fields, vis):
    out = []
    for line in item_text.split("\n"):
        m = re.match(r"(\s+)([a-z_][a-z0-9_]*): ", line)
        if m and m.group(2) in fields and not line.lstrip().startswith("pub"):
            line = f"{m.group(1)}{vis} {line.lstrip()}"
        out.append(line)
    return "\n".join(out)


def publish_methods(item_text, methods, vis):
    out = []
    for line in item_text.split("\n"):
        m = re.match(r"(\s+)((?:const |async |unsafe )*fn )([A-Za-z_][A-Za-z0-9_]*)", line)
        if m and m.group(3) in methods:
            line = f"{m.group(1)}{vis} {line.lstrip()}"
        out.append(line)
    return "\n".join(out)


class Split:
    def __init__(self, plan):
        self.plan = plan
        path = os.path.join(ROOT, plan.file)
        self.path = path
        self.dir = os.path.dirname(path) if plan.root_module else path[:-3]
        self.name = os.path.basename(path)[:-3]
        orig = plan.orig or path + ".orig"
        if not os.path.exists(orig):
            import shutil
            shutil.copyfile(path, orig)
        self.text = open(orig, encoding="utf-8").read()
        self.lines = self.text.split("\n")
        self.items = parse_items(self.text)
        self.home = {}
        keys = {}
        for it in self.items:
            keys.setdefault(it.key, []).append(it)
        for sub, wanted in plan.modules.items():
            for key in wanted:
                assert key in keys, f"no such item: {key}"
                assert len(keys[key]) == 1, f"ambiguous item: {key}"
                assert key not in self.home, f"listed twice: {key}"
                self.home[key] = sub
        # state the compiler settles
        self.shared = set()                      # item names needing pub(super)
        self.fields = set()
        self.methods = set()
        self.need = {sub: set() for sub in list(plan.modules) + [""]}   # names each file needs from the old module
        self.unused = {sub: set() for sub in list(plan.modules) + [""]}  # original imports each file does not use
        self.extra = {sub: set() for sub in list(plan.modules) + [""]}   # extra single-path imports
        self.test_need = set()
        self.use_items = [it for it in self.items if it.kind == "use"]
        self.ext = []
        self.reexports = []
        self.reexport_paths = []
        for u in self.use_items:
            ulines = u.text.split("\n")
            k = next(i for i, l in enumerate(ulines) if re.match(r"(pub(\([a-z:]+\))? )?use ", l))
            vis, paths = expand_use("\n".join(ulines[k:]))
            if vis:
                self.reexports.append(u.text)
                self.reexport_paths += paths
            else:
                self.ext += paths
        # What the parent re-exports is in the parent's scope, but not in a
        # child's: a child names it from where it really lives.
        self.sub_ext = self.ext + self.reexport_paths
        self.ext_names = {use_name(p): p for p in self.ext}
        self.test_ext = set()
        self.no_export = set()
        self.test_export = set()
        self.by_name = {}
        for it in self.items:
            if it.kind in ("use", "mod") or not it.name:
                continue
            if it.kind == "impl":
                continue
            self.by_name.setdefault(it.name, self.home.get(it.key, ""))

    # --- generation -------------------------------------------------------------
    def leading(self, it, prev_end):
        """Loose comment lines between the previous item and this one."""
        block = self.lines[prev_end + 1:it.first]
        # A one-line banner ("// ------ z-order edit path") named a section
        # of the old file; the new file's own name says it now.
        block = [l for l in block if not re.match(r"// -{10,}", l)]
        while block and not block[0].strip():
            block = block[1:]
        while block and not block[-1].strip():
            block = block[:-1]
        return "\n".join(block)

    def item_text(self, it):
        text = it.text
        if it.kind != "impl" and it.name in self.shared and not declared_visibility(text):
            text = with_visibility(text, "pub(super)")
        if it.kind == "struct" and self.fields:
            text = publish_fields(text, self.fields, "pub(super)")
        if it.kind == "impl" and self.methods:
            text = publish_methods(text, self.methods, "pub(super)")
        return text

    def imports_for(self, sub):
        base = self.sub_ext if sub else self.ext
        lines = render_uses([p for p in base + sorted(self.extra[sub]) if use_name(p) not in self.unused[sub]])
        internal = {}
        for name in sorted(self.need[sub]):
            home = self.by_name.get(name)
            if home is None or home == sub:
                continue
            if sub == "":
                internal.setdefault(f"self::{home}", []).append(name)
            elif home == "":
                internal.setdefault("super", []).append(name)
            else:
                internal.setdefault(f"super::{home}", []).append(name)
        for parent in sorted(internal):
            names = sorted(set(internal[parent]))
            lines.append(f"use {parent}::{names[0]};" if len(names) == 1 else f"use {parent}::{{{', '.join(names)}}};")
        return lines

    def generate(self):
        out = {sub: [] for sub in self.plan.modules}
        kept = []
        self.mod_decls = []   # `mod x;` lines the original already had
        prev_end = -1
        first_item = True
        header_end = None
        for it in self.items:
            declaration_only = it.kind == "use" or (it.kind == "mod" and it.text.rstrip().endswith(";"))
            if declaration_only and it.key not in self.home:
                if header_end is None:
                    header_end = it.first
                if it.kind == "mod":
                    self.mod_decls.append(it.text)
                prev_end = it.last
                continue
            lead = self.leading(it, prev_end)
            prev_end = it.last
            sub = self.home.get(it.key, "")
            body = (lead + "\n\n" if lead else "") + self.item_text(it)
            first_item = False
            (out[sub] if sub else kept).append(body)
        if header_end is None:
            header_end = self.items[0].first
        head = "\n".join(self.lines[:header_end]).rstrip("\n")

        for sub, bodies in out.items():
            uses = self.imports_for(sub)
            text = self.plan.docs[sub].rstrip("\n") + "\n\n" + "\n".join(uses) + "\n\n" + "\n\n".join(bodies) + "\n"
            write(os.path.join(self.dir, sub + ".rs"), text)

        # the parent: docs, mods, imports, re-exports, what stayed
        mods = "\n".join(self.mod_decls + [f"mod {sub};" for sub in sorted(self.plan.modules)])
        exports = {}
        for it in self.items:
            sub = self.home.get(it.key)
            if not sub or it.kind in ("impl", "use", "mod"):
                continue
            vis = declared_visibility(it.text)
            if vis and it.name not in self.no_export:
                exports.setdefault((vis, sub), []).append(it.name)
        export_lines = []
        exported = set()
        for (vis, sub) in sorted(exports):
            names = sorted(set(exports[(vis, sub)]))
            exported.update(names)
            export_lines.append(f"{vis} use self::{sub}::{{{', '.join(names)}}};" if len(names) > 1 else f"{vis} use self::{sub}::{names[0]};")
        self.need[""] -= exported
        uses = self.imports_for("")
        if self.test_need - exported:
            by_home = {}
            for name in sorted(self.test_need - exported - self.need[""]):
                by_home.setdefault(self.by_name[name], []).append(name)
            for home, names in sorted(by_home.items()):
                uses.append("#[cfg(test)]\n" + (f"use self::{home}::{{{', '.join(names)}}};" if len(names) > 1 else f"use self::{home}::{names[0]};"))
        for name in sorted(self.test_ext):
            if name in self.unused[""]:
                uses.append(f"#[cfg(test)]\nuse {self.ext_names[name]};")
        for name in sorted(self.test_export):
            export_lines.append(f"#[cfg(test)]\npub(crate) use self::{self.by_name[name]}::{name};")
        parts = [head, mods, "\n".join(uses), "\n".join(self.reexports + export_lines)]
        text = "\n\n".join(p for p in parts if p.strip()) + "\n\n" + "\n\n".join(kept) + "\n"
        write(self.path, text.rstrip("\n") + "\n")

    # --- asking the compiler ------------------------------------------------------
    def module_of(self, file_path):
        rel = file_path.replace("\\", "/")
        if rel.endswith(self.plan.file):
            return ""
        d = (os.path.dirname(self.plan.file) if self.plan.root_module else self.plan.file[:-3]) + "/"
        if self.plan.root_module:
            leaf = rel.split(d, 1)[1] if d in rel else ""
            return leaf[:-3] if leaf.endswith(".rs") and "/" not in leaf and leaf[:-3] in self.plan.modules else None
        if d in rel:
            sub = rel.split(d, 1)[1]
            if sub.endswith(".rs") and "/" not in sub:
                return sub[:-3]
        return None

    def check(self):
        run = subprocess.run(["cargo", "check", "-p", self.plan.package, "--message-format=short"] + self.plan.check_args,
                             cwd=ROOT, capture_output=True, text=True)
        return run.stderr + run.stdout

    def learn(self, out):
        changed = False
        tests_from = None
        for it in self.items:
            if it.kind == "mod" and it.name == "tests" and it.key not in self.home:
                tests_from = it.first
        for line in out.split("\n"):
            m = re.match(r"(.*?\.rs):(\d+):(\d+): (error(?:\[E\d+\])?|warning): (.*)", line)
            if not m:
                continue
            file, lineno, _col, level, msg = m.group(1), int(m.group(2)), m.group(3), m.group(4), m.group(5)
            sub = self.module_of(file)
            if level == "warning":
                if sub is None:
                    continue
                # "type `X` is more private than the item `Y`": X has to be
                # as visible as what now mentions it.
                lm = re.match(r"type `(?:\w+::)*(\w+)` is more private than the item", msg)
                if lm and lm.group(1) in self.by_name and lm.group(1) not in self.shared:
                    self.shared.add(lm.group(1))
                    changed = True
                    continue
                um = re.match(r"unused imports?: (.*)", msg)
                if um:
                    named = re.findall(r"`([^`]+)`", um.group(1))
                    if "self" in named:
                        # `use a::b::{self, ..}` with `b` itself unused: the
                        # warning says only `self`. Every such import goes;
                        # one that was needed after all comes back when the
                        # compiler misses it.
                        named = [n for n in named if n != "self"]
                        for p in self.ext + self.reexport_paths:
                            if p.endswith("::self") and use_name(p) not in self.unused[sub]:
                                self.unused[sub].add(use_name(p))
                                changed = True
                    for name in named:
                        leaf = use_name(name)
                        if sub == "" and self.by_name.get(leaf) and leaf not in self.need[""] \
                                and leaf not in self.no_export:
                            # a `pub(crate) use` nothing outside the module needs
                            self.no_export.add(leaf)
                            changed = True
                        elif leaf in self.need[sub]:
                            self.need[sub].discard(leaf)
                            changed = True
                        elif leaf not in self.unused[sub]:
                            self.unused[sub].add(leaf)
                            changed = True
                continue
            # A `pub(crate)` item whose re-export only another module's tests
            # use: unused in the plain build, missing in the test build.
            xm = re.search(r"cannot find \w[\w ,]*`(\w+)` in module `crate::(?:\w+::)*" + re.escape(self.name) + "`", msg)
            if xm and xm.group(1) in self.no_export and xm.group(1) not in self.test_export:
                self.test_export.add(xm.group(1))
                changed = True
                continue
            fm = re.search(r"field `(\w+)` of (?:struct|tuple struct|union) `\w+` is private", msg)
            if fm:
                if fm.group(1) not in self.fields:
                    self.fields.add(fm.group(1))
                    changed = True
                continue
            pm = re.search(r"(?:function|static|constant|struct|enum|type alias|tuple struct|unit struct|trait|union|unit variant|tuple variant) `(\w+)` is private", msg) \
                or re.search(r"^type `(?:\w+::)*(\w+)` is private", msg)
            if pm and pm.group(1) in self.by_name:
                if pm.group(1) not in self.shared:
                    self.shared.add(pm.group(1))
                    changed = True
                continue
            mm = re.search(r"(?:method|associated function|associated constant) `(\w+)` is private", msg)
            if mm:
                if mm.group(1) not in self.methods:
                    self.methods.add(mm.group(1))
                    changed = True
                continue
            cm = re.search(r"cannot find (?:function|value|type|trait|struct, variant or union type|tuple struct or tuple variant|function, tuple struct or tuple variant|macro|derive macro|attribute|unit struct, unit variant or constant|struct, variant or union|crate or module|type or module|module or crate)?\s*`(\w+)`", msg) \
                or re.search(r"failed to resolve: use of (?:undeclared|unresolved) (?:type|crate or module|module or unlinked crate|type or module) `(\w+)`", msg) \
                or re.search(r"use of undeclared (?:type|crate or module) `(\w+)`", msg)
            if cm and sub is not None:
                name = cm.group(1)
                if name in self.by_name:
                    in_tests = sub == "" and tests_from is not None and lineno > self.parent_line_of_tests()
                    target = self.test_need if in_tests else self.need[sub]
                    if name not in target:
                        target.add(name)
                        changed = True
                elif name in self.unused[sub]:
                    self.unused[sub].discard(name)
                    changed = True
                elif sub == "#tests" and name in self.ext_names and name not in self.test_ext:
                    # the tests had this through the parent's imports, which
                    # the parent itself no longer needs
                    self.test_ext.add(name)
                    changed = True
        return changed

    def parent_line_of_tests(self):
        text = open(self.path, encoding="utf-8").read().split("\n")
        for k, line in enumerate(text):
            if line.startswith("mod tests"):
                return k
        return 10 ** 9

    def settle(self, rounds=14):
        out = ""
        for r in range(rounds):
            self.generate()
            out = self.check()
            errors = [l for l in out.split("\n") if re.search(r": error", l)]
            warns = [l for l in out.split("\n") if re.search(r": warning: unused import", l)]
            changed = self.learn(out)
            print(f"round {r}: {len(errors)} errors, {len(warns)} unused-import warnings{'' if changed else ' (settled)'}")
            if not changed:
                break
        return out


def run(plan):
    s = Split(plan)
    out = s.settle()
    rest = [l for l in out.split("\n") if re.search(r": (error|warning)", l)]
    seen = set()
    for l in rest:
        key = re.sub(r":\d+:\d+", "", l)
        if key not in seen and ("error" in l or s.module_of(re.split(r":\d+:\d+", l)[0]) is not None):
            seen.add(key)
            print(l[:230])
    # every moved item is in exactly one place
    produced = open(s.path, encoding="utf-8").read()
    for sub in plan.modules:
        produced += open(os.path.join(s.dir, sub + ".rs"), encoding="utf-8").read()
    missing = 0
    # Visibility is the one thing the split may add to an item.
    produced = produced.replace("pub(super) ", "")
    for it in s.items:
        if it.kind in ("use", "mod"):
            continue
        probe = it.text.replace("pub(super) ", "")
        if produced.count(probe) < 1:
            missing += 1
            print("MISSING BODY:", it.key)
    print("items:", len([i for i in s.items if i.kind not in ('use', 'mod')]), "missing:", missing)
    return s


def plan_from_ranges(file, package, ranges, docs, orig, overrides=None, check_args=None):
    """A Plan whose modules are given as line ranges of the saved original:
    an item belongs to the range its declaration line falls in. `overrides`
    maps single item keys to a submodule (or to "" to keep them in the
    parent) regardless of where they sit."""
    here = os.path.dirname(os.path.abspath(__file__))
    orig_path = os.path.join(here, ".orig", orig)
    os.makedirs(os.path.dirname(orig_path), exist_ok=True)
    if not os.path.exists(orig_path):
        import shutil
        shutil.copyfile(os.path.join(ROOT, file), orig_path)
    text = open(orig_path, encoding="utf-8").read()
    modules = {sub: [] for sub in ranges}
    kept = []
    overrides = overrides or {}
    for it in parse_items(text):
        if it.kind in ("use", "mod"):
            continue
        lines = it.text.split("\n")
        k = next(i for i, l in enumerate(lines) if l and not l.startswith(("//", "#")))
        at = it.first + k + 1
        home = overrides.get(it.key)
        if home is None:
            for sub, spans in ranges.items():
                if any(a <= at <= b for a, b in spans):
                    home = sub
        if home:
            modules.setdefault(home, []).append(it.key)
        else:
            kept.append((at, it.key))
    for sub in modules:
        assert sub in docs, f"no doc line for submodule {sub}"
    if kept:
        print("stay in the parent:", kept)
    return Plan(file, package, modules, docs, orig=orig_path, check_args=check_args)
