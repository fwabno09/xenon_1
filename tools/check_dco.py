#!/usr/bin/env python3
"""DCO (Developer Certificate of Origin) sign-off enforcement --- SPEC-21 DEV-REQ-9.

DEV-REQ-9: "Every commit carries Signed-off-by (DCO 1.1); CI enforces;
inbound=outbound Apache-2.0 (D3); no CLA." This script IS the enforcement:
it walks a git commit range and rejects any non-merge commit that does not
carry a `Signed-off-by:` trailer whose e-mail matches that same commit's own
author identity. DCO 1.1 is a first-person certification (the signer is
attesting they have the right to submit *this* change under the project's
licence) --- someone else's sign-off line, or a sign-off attached to the
wrong commit, does not certify authorship of the commit it appears on, so a
present-but-mismatched trailer is treated the same as a missing one, not as
a pass. Matching is case-insensitive per RFC 5321 mailbox-comparison
convention (git itself treats commit e-mails as opaque case-sensitive
strings, but real mail providers and most contributors' own git configs
vary case incidentally --- rejecting on case alone would be a false
positive DCO enforcement has no business producing).

Merge commits (2+ parents) are exempted: SPEC-21's own Edge-cases section
names "drive-by PR without DCO (bot explains + blocks)" as the case this
gate exists for, and a merge commit's own auto-generated message is not
drive-by content --- its parents already carry (or fail) their own
sign-offs independently, each visited on its own line in the walked range.

Usage: python tools/check_dco.py <rev-range>
  e.g. python tools/check_dco.py origin/master..HEAD
  e.g. python tools/check_dco.py 8f3c1a2..HEAD

Exit 0 if every non-merge commit in range carries a matching Signed-off-by
trailer; exit 1 with every violating commit's short SHA + subject + reason
printed to stderr; exit 2 on usage/git errors.
"""
import re
import subprocess
import sys

# Anchored to line start, requires the literal "Signed-off-by:" token
# followed eventually by a bracketed e-mail --- a prose sentence that merely
# *mentions* the phrase (no colon, no <email>) must NOT match here. Using
# `in text.lower()` instead would be the naive, wrong implementation this
# module's own test suite (tools/test_check_dco.py) exists to rule out.
SIGNOFF_RE = re.compile(r"^Signed-off-by:\s*.*<([^<>]+)>\s*$", re.MULTILINE)

# Record separators chosen to never collide with real commit-message bytes:
# 0x01 splits the four header fields, 0x02 splits header from body, 0x03
# terminates one commit's record.
_LOG_FORMAT = "%H\x01%P\x01%ae\x01%s\x02%b\x03"


def commits_in_range(rev_range: str, cwd: str | None = None):
    """Return [(sha, parent_count, author_email, subject, body), ...],
    oldest first, for every commit reachable in `rev_range` (git two-dot
    or three-dot range syntax, or any git-log-accepted revision spec)."""
    out = subprocess.run(
        ["git", "log", "--format=" + _LOG_FORMAT, "--reverse", rev_range],
        capture_output=True,
        text=True,
        check=True,
        cwd=cwd,
    ).stdout
    commits = []
    for rec in out.split("\x03"):
        rec = rec.strip("\n")
        if not rec:
            continue
        head, _, body = rec.partition("\x02")
        sha, parents, email, subject = head.split("\x01")
        parent_count = len(parents.split()) if parents.strip() else 0
        commits.append((sha, parent_count, email.strip(), subject, body))
    return commits


def check(rev_range: str, cwd: str | None = None):
    """Return a list of (sha, subject, reason) violations for `rev_range`.

    Empty list means every non-merge commit in the range is properly
    signed off.
    """
    violations = []
    for sha, parent_count, author_email, subject, body in commits_in_range(
        rev_range, cwd
    ):
        if parent_count >= 2:
            continue  # merge commit: exempt, see module docstring
        matches = SIGNOFF_RE.findall(body)
        if not matches:
            violations.append((sha, subject, "missing Signed-off-by trailer"))
            continue
        if not any(m.strip().lower() == author_email.lower() for m in matches):
            violations.append(
                (
                    sha,
                    subject,
                    "Signed-off-by e-mail(s) %s do not match commit author e-mail %s"
                    % (matches, author_email),
                )
            )
    return violations


def main(argv):
    if len(argv) != 2:
        print("usage: check_dco.py <rev-range>", file=sys.stderr)
        return 2
    try:
        violations = check(argv[1])
    except subprocess.CalledProcessError as exc:
        print("check_dco: git log failed: %s" % (exc.stderr or exc), file=sys.stderr)
        return 2
    if not violations:
        print("DCO check: every commit in range is signed off.", file=sys.stderr)
        return 0
    print(
        "DCO check FAILED (DEV-REQ-9) --- every commit must carry a\n"
        "Signed-off-by trailer matching its own author identity:",
        file=sys.stderr,
    )
    for sha, subject, reason in violations:
        print("  %s  %r: %s" % (sha[:12], subject, reason), file=sys.stderr)
    print("", file=sys.stderr)
    print(
        "Fix: `git commit --amend -s` (last commit), or for a range:\n"
        "`git rebase <base> --exec \"git commit --amend --no-edit -s\"`.",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    # Anchor nothing on cwd; git resolves the range against wherever it's
    # invoked from, matching gen_registry.py's own cwd-independence note.
    sys.exit(main(sys.argv))
