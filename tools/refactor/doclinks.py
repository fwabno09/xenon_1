"""After a module split: repoint the doc links the move left dangling.

rustdoc names every unresolved link with its file, line and column. For
each one whose target is an item of the split module (or a name the old
file imported), the link is given its full path; where the target is
private to another file, and so cannot be linked at all, the brackets go
and the name stays as plain code.
"""
import os
import re
import subprocess

from modsplit import ROOT, declared_visibility, use_name

with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "protected-files.txt"), encoding="utf-8") as _f:
    PROTECTED = {line.strip() for line in _f if line.strip()}


def fix_doc_links(s, rounds=5, extra_roots=()):
    module = s.name                      # e.g. "edit"
    crate_dir = os.path.dirname(s.path)  # .../src
    vis = {}
    for it in s.items:
        if it.kind in ("use", "mod", "impl") or not it.name:
            continue
        declared = declared_visibility(it.text)
        vis.setdefault(it.name, declared or ("pub(super)" if it.name in s.shared else ""))
    ext = {use_name(p): p.split(" as ")[0] for p in s.ext + s.reexport_paths}

    def target(link, where):
        core = link
        for prefix in (f"crate::{module}::", f"{module}::", "self::", "super::"):
            if core.startswith(prefix):
                core = core[len(prefix):]
        head = core.split("::")[0]
        rest = core[len(head):]
        if head in s.by_name:
            home, v = s.by_name[head], vis.get(head, "")
            exported = v in ("pub", "pub(crate)") and head not in s.no_export
            if where is None:
                return f"crate::{module}::{head}{rest}" if exported else None
            if where == "":
                if home == "":
                    return "SKIP"
                return f"self::{home}::{head}{rest}" if (v or exported) else None
            if home == where:
                return "SKIP"
            if home == "":
                return f"super::{head}{rest}"
            return f"super::{home}::{head}{rest}" if v else None
        if head in ext and where is not None:
            return ext[head] + rest
        return "SKIP"

    total = 0
    for r in range(rounds):
        run = subprocess.run(["cargo", "doc", "-p", s.plan.package, "--no-deps", "--document-private-items",
                              "--message-format=short"], cwd=ROOT, capture_output=True, text=True)
        out = run.stderr + run.stdout
        todo = {}
        for line in out.split("\n"):
            m = re.match(r"(.*?\.rs):(\d+):(\d+): warning: unresolved link to `([^`]+)`", line)
            if not m:
                continue
            file, lineno, link = m.group(1).replace("\\", "/"), int(m.group(2)), m.group(4)
            path = os.path.join(ROOT, file)
            if not os.path.abspath(path).replace("\\", "/").startswith(os.path.abspath(crate_dir).replace("\\", "/")):
                continue
            # A file the unmerged fidelity line also changed is left alone:
            # not one byte of it may differ because of this refactor.
            if file in PROTECTED:
                continue
            where = s.module_of(file)
            todo.setdefault(path, []).append((lineno, link, where))
        fixed = 0
        for path, links in todo.items():
            lines = open(path, encoding="utf-8").read().split("\n")
            for lineno, link, where in links:
                to = target(link, where)
                if to == "SKIP":
                    continue
                k = lineno - 1
                old = f"[`{link}`]"
                # the link may sit on this line or (rustdoc counts from the
                # doc block) a neighbouring one
                for j in (k, k + 1, k - 1):
                    if 0 <= j < len(lines) and old in lines[j] and not re.search(re.escape(old) + r"[\(\[]", lines[j]):
                        new = f"[`{link}`]({to})" if to else f"`{link}`"
                        lines[j] = lines[j].replace(old, new, 1)
                        fixed += 1
                        break
            with open(path, "w", encoding="utf-8", newline="\n") as f:
                f.write("\n".join(lines))
        unresolved = len(re.findall(r"warning: unresolved link", out))
        print(f"doc links round {r}: {unresolved} unresolved, {fixed} repointed")
        total += fixed
        if not fixed:
            break
    return total
