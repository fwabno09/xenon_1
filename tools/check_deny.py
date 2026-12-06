#!/usr/bin/env python3
"""deny.toml: it parses, and every finding it accepts is on record.

cargo-deny (CI job `cargo-deny`, ARCH-REQ-9 / ARCH-REQ-17(b)) reports a
security advisory, or a release its author withdrew ("yanked"), as an
error, unless deny.toml's `[advisories] ignore` list names it. An entry in
that list is a decision to accept a known finding. This gate holds every
entry to three rules and prints each one (on GitHub Actions also as a
notice on the run's summary page), so that a green `cargo-deny` job says
what it was told to overlook:

  1. An entry is a table with an `id` (an advisory) or a `crate` (a
     yanked release), and a `reason`. cargo-deny also takes a bare
     string; this project does not, because a bare string says no reason.
  2. A file under docs/decisions/ names the id or the crate: the
     acceptance is on record where dependency decisions are kept
     (ARCH-REQ-18, REL-REQ-10).
  3. An id in UNTIL_INTEGRATION below is accepted only while
     tools/refactor/protected-files.txt still lists files. Emptying that
     list is part of integrating the fidelity line (docs/ENGINEERING.md,
     "What is left"); from that commit on, the entry fails here until it
     is decided again.

The gate also fails when deny.toml is not valid TOML. cargo-deny is not
installed on the development machine
(docs/decisions/tool-intake-001-cargo-deny.md), so without this a slip in
the file would first show on a hosted run.

What this gate does not do: it reads the file's syntax and this project's
own rules for it. What cargo-deny makes of the file (whether a setting
exists, what an advisory database says today) is the `cargo-deny` job's
business, and only a run of that job shows it.

Usage: python tools/check_deny.py
Exit 0: deny.toml is fine. Exit 1: it is not; the reasons are printed.
"""
import os
import sys
import tomllib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import protected_files  # noqa: E402

DENY_PATH = "deny.toml"
DECISIONS_DIR = "docs/decisions"

# Advisories accepted only until the fidelity line is integrated. Each one
# is about a crate whose replacement would change files that line also
# changed, so the decision is put off until the two lines are one, and no
# longer: with the protected list empty, rule 3 fails for it.
#   RUSTSEC-2026-0206  `rustybuzz`, the text shaper, is unmaintained.
#                      docs/decisions/tool-intake-001-cargo-deny.md
UNTIL_INTEGRATION = frozenset({"RUSTSEC-2026-0206"})


def accepted(config):
    """What deny.toml accepts, as `(key, reason)` pairs, and what is wrong
    with the entries themselves.

    `key` is the advisory id or the `name@version` of a yanked release."""
    found, problems = [], []
    advisories = config.get("advisories", {})
    if not isinstance(advisories, dict):
        return found, ["[advisories] is not a table"]
    ignore = advisories.get("ignore", [])
    if not isinstance(ignore, list):
        return found, ["[advisories] ignore is not a list"]
    for item in ignore:
        if not isinstance(item, dict):
            problems.append(
                f"{item!r}: write it as a table with a `reason`; "
                "a bare string says no reason"
            )
            continue
        keys = [k for k in ("id", "crate") if k in item]
        key = item[keys[0]] if len(keys) == 1 else None
        if not isinstance(key, str) or not key.strip():
            problems.append(
                f"{item!r}: needs exactly one of `id` (an advisory) "
                "or `crate` (a yanked release)"
            )
            continue
        reason = item.get("reason")
        if not isinstance(reason, str) or not reason.strip():
            problems.append(f"{key}: no `reason`")
            continue
        found.append((key.strip(), reason.strip()))
    return found, problems


def on_record(key, root):
    """Whether a file under docs/decisions/ names this id or crate."""
    base = os.path.join(root, *DECISIONS_DIR.split("/"))
    try:
        names = sorted(os.listdir(base))
    except FileNotFoundError:
        return False
    for name in names:
        if not name.endswith(".md"):
            continue
        with open(os.path.join(base, name), encoding="utf-8") as f:
            if key in f.read():
                return True
    return False


def check(config, root):
    """`(found, problems)`: what deny.toml accepts, and every broken rule."""
    found, problems = accepted(config)
    protected = protected_files.load(root)
    for key, _reason in found:
        if not on_record(key, root):
            problems.append(
                f"{key}: no file under {DECISIONS_DIR}/ names it; "
                "an accepted finding has to be on record there"
            )
        if key in UNTIL_INTEGRATION and not protected:
            problems.append(
                f"{key}: accepted only {protected_files.UNTIL}, and that list "
                "is now empty. Decide it again: replace the dependency, or "
                "record a new decision and take the id out of "
                "UNTIL_INTEGRATION in tools/check_deny.py"
            )
    return found, problems


def read(root):
    """deny.toml parsed, or `(None, why not)`."""
    path = os.path.join(root, DENY_PATH)
    try:
        with open(path, "rb") as f:
            return tomllib.load(f), None
    except FileNotFoundError:
        return None, f"{DENY_PATH} is missing"
    except tomllib.TOMLDecodeError as error:
        return None, f"{DENY_PATH} is not valid TOML: {error}"


def main(root=protected_files.ROOT):
    config, error = read(root)
    if config is None:
        print(f"error: {error}", file=sys.stderr)
        return 1
    found, problems = check(config, root)
    if not found:
        print(f"{DENY_PATH} accepts no advisory and no yanked release")
    for key, reason in found:
        until = f" {protected_files.UNTIL}" if key in UNTIL_INTEGRATION else ""
        protected_files.notice(f"{DENY_PATH} accepts {key}{until}", [reason])
    for problem in problems:
        print(f"error: {DENY_PATH}: {problem}", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
