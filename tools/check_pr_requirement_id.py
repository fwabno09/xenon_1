#!/usr/bin/env python3
"""PR-level requirement-ID discipline enforcement --- SPEC-21 DEV-REQ-2.

DEV-REQ-2: "Any PR that changes normative behavior must: cite the affected
XX-REQ/XX-INV ids in its description; update the spec text in the same PR;
update Appendix B registry entries. A CI check greps the diff for
engine-behavior paths and requires the spec-touch label or an explicit
no-normative-change attestation by the reviewer." This script IS that
check, operationalized against the two real inputs CI actually has: the
PR's own diff (a git rev-range) and the PR's own body text (GitHub hands
this to a workflow verbatim via the pull_request event payload). The
"spec-touch label" half of DEV-REQ-2 is a GitHub label this repo has not
adopted machinery for yet (no labels-API wiring exists anywhere in this
tree); the text-based half --- citing a real requirement id, which is
DEV-REQ-2's own stated *reason* a label would exist (so the spec text
update and registry update happened alongside it) --- or the literal
no-normative-change attestation from the PR template's own Requirement IDs
section (see .github/PULL_REQUEST_TEMPLATE.md) is what this gate enforces
today; the label route is left as a documented gap, not silently assumed
equivalent.

"Engine-behavior path" = a production source file under some crate's src/
tree (`crates/<name>/src/**/*.rs`). Deliberately excludes: test files
(crates/*/tests/**), benches, examples, and anything outside crates/
(fixtures, docs, corpus manifests) --- DEV-REQ-2 is about *behavior*
changing, and D19's own philosophy (contract/behavior coverage, not line
percentage) is exactly the reason a test-only or doc-only diff must not
trip this gate: adding a regression test for an existing bug, or fixing a
typo in a doc comment, cites nothing and shouldn't have to.

The requirement/invariant id pattern below was checked against the real
corpus (every `\req{XX-REQ-n}`/`XX-INV-n` id across specs/*.tex) rather
than invented: 2-10 uppercase letters, REQ or INV, digits, an optional
single trailing lowercase disambiguator (e.g. `ARCH-REQ-17d`,
`AC-REQ-5a`).

Usage: python tools/check_pr_requirement_id.py <rev-range> <body-file>
  e.g. python tools/check_pr_requirement_id.py origin/master..HEAD body.txt

Exit 0 if the gate is satisfied (including "not applicable" --- no
engine-behavior path touched); exit 1 with a descriptive reason on stderr;
exit 2 on usage/git/file errors.
"""
import re
import subprocess
import sys
from pathlib import Path

# See module docstring: anchored on the literal "-REQ-"/"-INV-" infix (not
# a loose substring test) so words that merely *contain* those three
# letters somewhere (e.g. "REQUEST", "SEQUENCE") never false-positive, and
# `\b` on both ends so a real id embedded in a larger identifier-like token
# (e.g. someone pasting "LR-REQ-31Z" as a typo) does not count as a match
# either -- both edges of a real id are token boundaries in every actual
# spec citation this project has ever written.
REQ_ID_RE = re.compile(r"\b[A-Z]{2,10}-(?:REQ|INV)-\d+[a-z]?\b")

# The literal attestation token from the PR template (specs/spec21.tex's
# own PR-template section; DEV-REQ-2's "explicit no-normative-change
# attestation").
ATTESTATION_RE = re.compile(r"no-normative-change", re.IGNORECASE)

# crates/<name>/src/**.rs only -- see module docstring for why tests/,
# benches/, examples/, and non-crates paths are excluded on purpose.
ENGINE_PATH_RE = re.compile(r"^crates/[^/]+/src/.*\.rs$")


def diff_files(rev_range: str, cwd: str | None = None):
    """Return every file path touched in `rev_range`, in whatever order
    `git diff --name-only` reports them. Callers must not assume this is
    sorted, deduplicated beyond what git already does, or that the first
    entry represents the whole diff -- a diff review that only inspected
    entry [0] would miss engine-behavior files listed later, exactly the
    "don't stop at the first/only-populated slot" bug class this
    project's test-writing rules call out."""
    out = subprocess.run(
        ["git", "diff", "--name-only", rev_range],
        capture_output=True,
        text=True,
        check=True,
        cwd=cwd,
    ).stdout
    return [line for line in out.splitlines() if line.strip()]


def engine_behavior_paths(rev_range: str, cwd: str | None = None):
    """All touched paths in `rev_range` that are engine-behavior source
    (see module docstring), preserving `diff_files`'s order."""
    return [p for p in diff_files(rev_range, cwd) if ENGINE_PATH_RE.match(p)]


def check(rev_range: str, pr_body: str, cwd: str | None = None):
    """Return (ok: bool, reason: str) for DEV-REQ-2's gate.

    ok=True either because the gate does not apply (no engine-behavior
    path touched) or because the PR body satisfies it (a real requirement/
    invariant id citation, or the no-normative-change attestation).
    """
    touched = engine_behavior_paths(rev_range, cwd)
    if not touched:
        return (
            True,
            "no engine-behavior (crates/*/src/**.rs) paths touched; "
            "DEV-REQ-2 gate not applicable",
        )
    if REQ_ID_RE.search(pr_body):
        return True, "PR body cites a requirement/invariant id"
    if ATTESTATION_RE.search(pr_body):
        return True, "PR body carries the no-normative-change attestation"
    shown = ", ".join(touched[:5])
    more = ", ..." if len(touched) > 5 else ""
    return False, (
        "diff touches %d engine-behavior file(s) (%s%s) but the PR body "
        "cites no XX-REQ-n/XX-INV-n id and contains no `no-normative-change` "
        "attestation (DEV-REQ-2)" % (len(touched), shown, more)
    )


def main(argv):
    if len(argv) != 3:
        print(
            "usage: check_pr_requirement_id.py <rev-range> <body-file>",
            file=sys.stderr,
        )
        return 2
    rev_range, body_path = argv[1], argv[2]
    try:
        pr_body = Path(body_path).read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        print(
            "check_pr_requirement_id: cannot read body file %r: %s"
            % (body_path, exc),
            file=sys.stderr,
        )
        return 2
    try:
        ok, reason = check(rev_range, pr_body)
    except subprocess.CalledProcessError as exc:
        print(
            "check_pr_requirement_id: git diff failed: %s" % (exc.stderr or exc),
            file=sys.stderr,
        )
        return 2
    if ok:
        print("Requirement-ID check: %s" % reason, file=sys.stderr)
        return 0
    print("Requirement-ID check FAILED (DEV-REQ-2): %s" % reason, file=sys.stderr)
    print("", file=sys.stderr)
    print(
        "Fix: edit the PR description's `## Requirement IDs` section "
        "(.github/PULL_REQUEST_TEMPLATE.md) to cite the XX-REQ-n/XX-INV-n "
        "id(s) this change implements or amends, or write "
        "`no-normative-change` if this diff genuinely changes no documented "
        "behavior (e.g. a refactor with identical observable results).",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    # Anchor nothing on cwd; git resolves the range against wherever it's
    # invoked from, matching this tool directory's own check_dco.py note.
    sys.exit(main(sys.argv))
