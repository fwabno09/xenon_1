#!/usr/bin/env python3
"""The third-party crates inside the Windows preview, with their licences.

The preview ships a program, so it ships the licence texts of what the
program is built from (ARCH-REQ-9; SPEC-18 REL-REQ-3 asks for more, an
SBOM, which tools/sbom-gen writes). This tool asks `cargo metadata` which
crates are compiled into `xenon-viewer` for Windows and copies, word for
word, every licence and notice file their published source carries.

Only normal dependencies are followed. A build-dependency or a
dev-dependency does not end up in the program. A crate that only writes
code while the program is built (a procedural macro) is reached this way
too, and is listed: its notices cost nothing to carry.

Usage: python tools/preview_notices.py [--write NOTICES.txt]
Without --write it only prints the list. It needs cargo, and the crates'
sources in cargo's registry (a build of the program puts them there).
Exit 1 if a crate states no licence.
"""
import argparse
import json
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import protected_files  # noqa: E402

ROOT_PACKAGE = "xenon-viewer"
PLATFORM = "x86_64-pc-windows-msvc"  # the triple tools/preview_build.py builds for
LICENCE_FILE = re.compile(r"^(LICEN[SC]E|COPYING|COPYRIGHT|NOTICE|UNLICENSE|PATENTS)([-._].*)?$", re.IGNORECASE)
RULE = "=" * 76


def metadata(root):
    done = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", PLATFORM],
        cwd=root, capture_output=True, text=True, encoding="utf-8", check=True)
    return json.loads(done.stdout)


def closure(meta, root_package=ROOT_PACKAGE):
    """Every package reachable from `root_package` through normal
    dependencies, the root included."""
    nodes = {node["id"]: node for node in meta["resolve"]["nodes"]}
    by_id = {package["id"]: package for package in meta["packages"]}
    roots = [p["id"] for p in meta["packages"] if p["name"] == root_package and p["source"] is None]
    if len(roots) != 1:
        raise ValueError("expected one workspace package named %s, found %d" % (root_package, len(roots)))
    seen, todo = set(), roots
    while todo:
        package_id = todo.pop()
        if package_id in seen:
            continue
        seen.add(package_id)
        for dep in nodes[package_id]["deps"]:
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    return [by_id[package_id] for package_id in seen]


def third_party(packages):
    """The packages that are not this workspace's own, in a fixed order."""
    return sorted((p for p in packages if p["source"] is not None),
                  key=lambda p: (p["name"].lower(), p["version"]))


def licence_names(names):
    """Of a crate folder's file names, those that are licence or notice files."""
    return sorted(name for name in names if LICENCE_FILE.match(name))


def licence_texts(package):
    """`(file name, text)` for every licence file in the crate's source."""
    folder = os.path.dirname(package["manifest_path"])
    found = []
    for name in licence_names(os.listdir(folder)):
        path = os.path.join(folder, name)
        if not os.path.isfile(path):
            continue
        with open(path, "rb") as f:
            text = f.read().decode("utf-8", errors="replace")
        found.append((name, text.replace("\r\n", "\n").replace("\r", "\n").strip("\n")))
    return found


def render(crates):
    """The notices file. `crates` is a list of `(package, licence texts)`."""
    parts = [
        "Third-party Rust crates that xenon-viewer is built from",
        "",
        "The program is built from the %d crates below (a few of them only write" % len(crates),
        "code while it is built). For each one: its name and version, the licence",
        "its authors publish it under, where it comes from, and the licence and",
        "notice files its published source carries, word for word.",
        "",
    ]
    for package, texts in crates:
        parts += [RULE, "%s %s" % (package["name"], package["version"]),
                  "Licence: %s" % (package.get("license") or "(not stated)"),
                  "Source:  %s" % (package.get("repository") or package.get("homepage")
                                   or "https://crates.io/crates/" + package["name"]),
                  "Authors: %s" % (", ".join(package.get("authors") or []) or "(not stated)"),
                  RULE, ""]
        if not texts:
            parts += ["(The published crate carries no licence file of its own; the",
                      "licence named above applies.)", ""]
        for name, text in texts:
            parts += ["----- %s -----" % name, "", text, ""]
    return "\n".join(parts).rstrip("\n") + "\n"


def main(argv=None, root=protected_files.ROOT):
    parser = argparse.ArgumentParser(description="List the crates inside the Windows preview.")
    parser.add_argument("--write")
    args = parser.parse_args(argv)
    packages = closure(metadata(str(root)))
    own = sorted(p["name"] for p in packages if p["source"] is None)
    crates = [(package, licence_texts(package)) for package in third_party(packages)]
    print("own crates in the program: %d (%s)" % (len(own), ", ".join(own)))
    print("third-party crates in the program: %d" % len(crates))
    for package, texts in crates:
        print("  %-28s %-10s %-34s %s" % (package["name"], package["version"], package.get("license") or "?",
                                         ", ".join(name for name, _ in texts) or "no licence file in the crate"))
    unstated = [package["name"] for package, _ in crates if not package.get("license")]
    print("licence expressions: %s" % sorted({package.get("license") or "?" for package, _ in crates}))
    print("crates that state no licence: %s" % (unstated or "none"))
    if args.write:
        with open(args.write, "w", encoding="utf-8", newline="\n") as f:
            f.write(render(crates))
        print("wrote %s: %d crates" % (args.write, len(crates)))
    return 1 if unstated else 0


if __name__ == "__main__":
    sys.exit(main())
