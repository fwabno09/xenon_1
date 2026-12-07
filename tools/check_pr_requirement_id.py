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
any one is sufficient: citing a requirement id in the body (which is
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
and do not prove the label exists on any real repository. (Since then: the
label exists in fwabno09/xenon_1, and on 2026-12-06 run 47716877724 there
passed this job by the label route alone.)

What of the body is read (changed 2026-12-06). SPEC-21's PR-template
section says of the template's `## Requirement IDs` entry: "CI blocks
merge if empty and the diff touches engine crates". Until that date this
script searched the whole body, and so could not do that: GitHub pre-fills
a new description with .github/PULL_REQUEST_TEMPLATE.md, whose
instructions (HTML comments) name ids as examples and spell out the
attestation token, and whose other sections name ids in their checklists.
Run 47717143965 on GitHub passed this job for a description nobody had
filled in. Two rules now decide what counts:
  - text inside an HTML comment (`<!-- ... -->`) is never read: GitHub
    does not show it, so nobody reviewing the PR sees it as a statement.
    A comment that is never closed hides everything after it;
  - when the body has a heading that begins `Requirement ID` (`## ...`,
    any heading size, upper or lower case), only the text under such a
    heading is read, down to the next heading of the same or a larger
    size. A body without that heading (written without the template) is
    read whole, because DEV-REQ-2 asks for the ids "in its description".
The label route does not depend on the body at all. Seen on GitHub on
2026-12-07: run 47725187889 refused the template as GitHub fills it in,
and run 47725694273 passed the same text once `no-normative-change` stood
on its `Implements/amends:` line.

Which files count as the PR's (changed 2026-12-07). `<rev-range>` names
two commits, BASE..HEAD (BASE...HEAD is taken to mean the same). The files
read are those HEAD's side changed since it left BASE's history (`git diff
BASE...HEAD`), not every file that differs between the two commits. The
two are the same until the branch is behind its base. Runs 47725187889 and
47725694273 handed this script cb14adc..9e222eb: `main`'s tip, and a
branch cut from the commit before it. Six files differ between those two
commits; the pull request changed one of them (GitHub's API counted 1
changed file) and `main` the other five. This script read all six. None of
the five was an engine file, so both verdicts were right, but a docs-only
pull request behind a `main` that had changed an engine file would have
been refused for a file it never touched. Renames are read as a removal
and an addition, so a file moved out of a crate's src/ tree counts as a
change to that tree; git otherwise lists only the new path. A range that
does not name two commits is a usage error: `git diff` takes a single
revision to mean "compared with the working tree", finds nothing in a
fresh checkout, and the gate would call that "not applicable".
Not covered: a BASE older than a `main` that the branch has since merged
in. The files of that `main` then count as the PR's. On GitHub BASE has
been `main`'s tip or, in the first run of a reopened pull request
(47724583034), the tip as it was before the pull request was closed; a
BASE behind a merged-in `main` has not been seen.

What this check cannot tell: whether a cited id exists, or is the id the
diff really affects. It tests the form of an id only (below). It does not
look ids up in tools/registry.csv because that file is not a list of all
of them: measured on 2026-12-06 it had 324 rows, none an `-INV-` id (the
spec and appendix sources name 31 of those) and none for `DEV-REQ-5a`,
which specs/spec21.tex defines. Nor can it tell who wrote the attestation
or applied the label. Those are a reviewer's questions (DEV-REQ-4's
checklist: "requirement citations"); this gate only makes sure they were
answered in writing.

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

# An HTML comment, or an opening `<!--` that is never closed together with
# everything after it. See the module docstring, "What of the body is read".
# The marker is taken wherever it stands, also where a description merely
# quotes it; that too can only make the gate stricter.
HTML_COMMENT_RE = re.compile(r"<!--.*?(?:-->|\Z)", re.DOTALL)

# A Markdown heading line in the `#` form: up to three spaces, one to six
# `#`, a space or tab, the title. Group 1 is the marker (its length is the
# heading's size, 1 the largest), group 2 the title with any closing `#`s.
# A line that begins with `# ` inside a code block is read as a heading
# too; that can only end a section early, which makes the gate stricter.
HEADING_RE = re.compile(r"^ {0,3}(#{1,6})[ \t]+(\S.*?)[ \t]*$", re.MULTILINE)

# How the heading of the section this gate reads begins, lower-cased. The
# template's heading is `## Requirement IDs`; matching its beginning also
# takes `Requirement ID`, a trailing colon, or a note after it.
SECTION_TITLE_START = "requirement id"


def split_range(rev_range: str):
    """Return (base, head) for `BASE..HEAD` or `BASE...HEAD`; raise
    ValueError for anything else. See the module docstring, "Which files
    count as the PR's", for why one revision alone is refused."""
    for dots in ("...", ".."):
        base, found, head = rev_range.partition(dots)
        if found:
            break
    if not (found and base.strip() and head.strip()):
        raise ValueError(
            "not a BASE..HEAD range (two commits are needed): %r" % rev_range
        )
    return base, head


def diff_files(rev_range: str, cwd: str | None = None):
    """Return every file path the head of `rev_range` changed since it left
    the base's history (see the module docstring, "Which files count as
    the PR's"), a rename counting as two paths, in whatever order `git diff
    --name-only` reports them. Callers must not assume this is
    sorted, deduplicated beyond what git already does, or that the first
    entry represents the whole diff -- a diff review that only inspected
    entry [0] would miss engine-behavior files listed later, exactly the
    "don't stop at the first/only-populated slot" bug class this
    project's test-writing rules call out."""
    base, head = split_range(rev_range)
    out = subprocess.run(
        ["git", "diff", "--name-only", "--no-renames", "%s...%s" % (base, head)],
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


def visible_text(pr_body: str) -> str:
    """`pr_body` with every line end made `\\n` and every HTML comment
    replaced by one space, so that the words on either side of a comment
    stay apart. GitHub stores a description typed into its web form with
    CRLF line ends."""
    text = pr_body.replace("\r\n", "\n").replace("\r", "\n")
    return HTML_COMMENT_RE.sub(" ", text)


def _is_section_heading(title: str) -> bool:
    """True if a heading with this title (group 2 of HEADING_RE) opens the
    section this gate reads. Emphasis marks around the title are dropped
    first, since `## **Requirement IDs**` is the same heading to a reader."""
    words = title.strip(" \t*_`").lower().split()
    return " ".join(words).startswith(SECTION_TITLE_START)


def citation_text(pr_body: str):
    """Return (text, sectioned): the part of a PR body in which a citation
    or the attestation counts, and whether that part is the body's
    `Requirement IDs` section(s) (True) or, there being no such heading,
    the whole body (False). HTML comments are set aside in both cases. A
    section runs from the line after its heading to the next heading of
    the same or a larger size; with several such sections, all are read.
    """
    text = visible_text(pr_body)
    headings = list(HEADING_RE.finditer(text))
    sections = []
    for index, heading in enumerate(headings):
        if not _is_section_heading(heading.group(2)):
            continue
        size = len(heading.group(1))
        end = len(text)
        for later in headings[index + 1:]:
            if len(later.group(1)) <= size:
                end = later.start()
                break
        sections.append(text[heading.end():end])
    if sections:
        return "\n".join(sections), True
    return text, False


def check(rev_range: str, pr_body: str, cwd: str | None = None, labels=None):
    """Return (ok: bool, reason: str) for DEV-REQ-2's gate.

    ok=True either because the gate does not apply (no engine-behavior
    path touched) or because the PR satisfies it via any one of three
    independent routes: a requirement/invariant id citation in the body,
    the no-normative-change attestation in the body, or the `spec-touch`
    label being present in `labels` (an iterable of label-name strings;
    omit or pass None/empty for "no labels", e.g. callers that predate the
    label route, or a PR that genuinely carries none). `citation_text`
    says which part of the body the first two routes read.
    """
    touched = engine_behavior_paths(rev_range, cwd)
    if not touched:
        return (
            True,
            "no engine-behavior (crates/*/src/**.rs) paths touched; "
            "DEV-REQ-2 gate not applicable",
        )
    text, sectioned = citation_text(pr_body)
    where = "the PR body's `Requirement IDs` section" if sectioned else "the PR body"
    if REQ_ID_RE.search(text):
        return True, "%s cites a requirement/invariant id" % where
    if ATTESTATION_RE.search(text):
        return True, "%s carries the no-normative-change attestation" % where
    if has_spec_touch_label(labels):
        return True, "PR carries the `%s` label" % SPEC_TOUCH_LABEL
    shown = ", ".join(touched[:5])
    more = ", ..." if len(touched) > 5 else ""
    return False, (
        "diff touches %d engine-behavior file(s) (%s%s) but %s cites no "
        "XX-REQ-n/XX-INV-n id and contains no `no-normative-change` "
        "attestation (text inside an HTML comment is not read), and the PR "
        "does not carry the `%s` label (DEV-REQ-2)"
        % (len(touched), shown, more, where, SPEC_TOUCH_LABEL)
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
    except ValueError as exc:
        print("check_pr_requirement_id: %s" % exc, file=sys.stderr)
        return 2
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
        "Appendix B registry updates are confirmed in this same PR. Write "
        "the id or the attestation outside the `<!-- ... -->` HTML comments "
        "and, when the description has a `Requirement IDs` heading, under "
        "that heading: nothing else is read." % SPEC_TOUCH_LABEL,
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    # Anchor nothing on cwd; git resolves the range against wherever it's
    # invoked from, matching this tool directory's own check_dco.py note.
    sys.exit(main(sys.argv))
