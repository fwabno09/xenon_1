#!/usr/bin/env python3
"""PR-level requirement-ID discipline enforcement --- SPEC-21 DEV-REQ-2.

DEV-REQ-2: "Any PR that changes normative behavior must: cite the affected
XX-REQ/XX-INV ids in its description; update the spec text in the same PR;
update Appendix B registry entries. A CI check greps the diff for
engine-behavior paths and requires the spec-touch label or an explicit
no-normative-change attestation by the reviewer." This script IS that
check, operationalized against the three real inputs CI actually has: the
PR's own diff (a git rev-range), the PR's own body text, and the PR's own
label set (GitHub hands the latter two to a workflow verbatim via the
pull_request event payload). Three independent routes satisfy the gate,
any one is sufficient: citing a real requirement id in the body (which is
DEV-REQ-2's own stated *reason* a label would exist --- so the spec text
update and registry update happened alongside it), the literal
no-normative-change attestation from the PR template's own Requirement IDs
section (see .github/PULL_REQUEST_TEMPLATE.md), or the repo's `spec-touch`
label being present on the PR.

Round-2 note (kept for history): this script originally implemented only
the two text-based routes and left the label route as a documented gap
("no labels-API wiring exists anywhere in this tree"). This round adds the
label route's *consumption* side: `check()`/the CLI now accept an optional
label list and treat the `spec-touch` label (case-insensitive --- GitHub
itself enforces label-name uniqueness case-insensitively within a repo, so
this can never conflate two distinct labels) as a third satisfying
condition, and .github/workflows/ci.yml's `pr-requirement-id` job now
sources the PR's real labels from `github.event.pull_request.labels`
(see tools/extract_pr_labels.py, which turns that JSON array into the
plain-text label list this script's CLI reads) the same way it already
sources the PR body. What remains a genuinely live/manual step, not
something a script in this tree can do: the `spec-touch` label must exist
as an actual label in the repository's real GitHub settings before any PR
can carry it --- creating it is a one-time repo-admin action (`gh label
create` or the GitHub UI), same class of "needs a real GitHub remote,
outside this sandbox" gap already recorded in docs/PROGRESS.md for CI
itself never having run on a real runner. This script's own tests below
prove the *recognition* logic against synthetic label lists; they cannot
and do not prove the label exists on any real repository.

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

Usage: python tools/check_pr_requirement_id.py <rev-range> <body-file> [labels-file]
  e.g. python tools/check_pr_requirement_id.py origin/master..HEAD body.txt
  e.g. python tools/check_pr_requirement_id.py origin/master..HEAD body.txt labels.txt
`labels-file` is optional (omitting it is identical to a PR with zero
labels) and, when given, is a plain-text file with one label name per
line (blank lines ignored) --- see tools/extract_pr_labels.py for how CI
produces this file from the real GitHub event payload.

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

# DEV-REQ-2's own literal wording: "requires the spec-touch label ... ".
# Matched case-insensitively against the PR's label *names* (never a
# substring match against label text) --- see the module docstring for why
# case-insensitivity can never conflate two distinct labels on a real repo.
SPEC_TOUCH_LABEL = "spec-touch"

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


def has_spec_touch_label(labels) -> bool:
    """True if `labels` (any iterable of label-name strings, or None/empty)
    contains the repo's `spec-touch` label. Scans the whole iterable (not
    just the first entry --- see TestWholeDiffScannedNotJustFirstFile's own
    precedent for why "only checked slot zero" is a real bug class this
    project tests against) and compares case-insensitively (module
    docstring explains why that is always safe for a real GitHub label
    name). A label that merely *contains* "spec-touch" as a substring
    (e.g. a hypothetical "non-spec-touch" or "spec-touched") does NOT
    count --- this is a full label-name equality check, not a substring
    search, matching REQ_ID_RE's own token-boundary discipline above."""
    if not labels:
        return False
    return any(label.strip().lower() == SPEC_TOUCH_LABEL for label in labels)


def check(rev_range: str, pr_body: str, cwd: str | None = None, labels=None):
    """Return (ok: bool, reason: str) for DEV-REQ-2's gate.

    ok=True either because the gate does not apply (no engine-behavior
    path touched) or because the PR satisfies it via any one of three
    independent routes: a real requirement/invariant id citation in the
    body, the no-normative-change attestation in the body, or the
    `spec-touch` label being present in `labels` (an iterable of label-name
    strings; omit or pass None/empty for "no labels", e.g. callers that
    predate the label route, or a PR that genuinely carries none).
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
    if has_spec_touch_label(labels):
        return True, "PR carries the `%s` label" % SPEC_TOUCH_LABEL
    shown = ", ".join(touched[:5])
    more = ", ..." if len(touched) > 5 else ""
    return False, (
        "diff touches %d engine-behavior file(s) (%s%s) but the PR body "
        "cites no XX-REQ-n/XX-INV-n id, contains no `no-normative-change` "
        "attestation, and does not carry the `%s` label (DEV-REQ-2)"
        % (len(touched), shown, more, SPEC_TOUCH_LABEL)
    )


def main(argv):
    if len(argv) not in (3, 4):
        print(
            "usage: check_pr_requirement_id.py <rev-range> <body-file> [labels-file]",
            file=sys.stderr,
        )
        return 2
    rev_range, body_path = argv[1], argv[2]
    labels_path = argv[3] if len(argv) == 4 else None
    try:
        pr_body = Path(body_path).read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        print(
            "check_pr_requirement_id: cannot read body file %r: %s"
            % (body_path, exc),
            file=sys.stderr,
        )
        return 2
    labels = None
    if labels_path is not None:
        try:
            labels_text = Path(labels_path).read_text(
                encoding="utf-8", errors="replace"
            )
        except OSError as exc:
            print(
                "check_pr_requirement_id: cannot read labels file %r: %s"
                % (labels_path, exc),
                file=sys.stderr,
            )
            return 2
        # One label name per line; blank lines (including a wholly-empty
        # file, the "PR has zero labels" case) are dropped rather than
        # counted as an empty-string "label".
        labels = [line for line in labels_text.splitlines() if line.strip()]
    try:
        ok, reason = check(rev_range, pr_body, labels=labels)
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
        "id(s) this change implements or amends, write "
        "`no-normative-change` if this diff genuinely changes no documented "
        "behavior (e.g. a refactor with identical observable results), or "
        "ask a reviewer to apply the `%s` label once the spec text and "
        "Appendix B registry updates are confirmed in this same PR." % SPEC_TOUCH_LABEL,
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    # Anchor nothing on cwd; git resolves the range against wherever it's
    # invoked from, matching this tool directory's own check_dco.py note.
    sys.exit(main(sys.argv))
