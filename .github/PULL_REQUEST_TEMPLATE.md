<!--
Xenon PR template --- specs/spec21.tex S "PR template (normative repository
artifact)" (DEV-REQ-2, DEV-REQ-4). This file's prose is that section's own
text, translated from the spec's \lstlisting block into real GitHub
Markdown; the spec is the source of truth, so if this template's wording
needs to change, change specs/spec21.tex in the same PR (DEV-REQ-2's own
rule, applied reflexively to itself).

`tools/check_pr_requirement_id.py` enforces the "Requirement IDs" section
below in CI (job `pr-requirement-id`, DEV-REQ-2): if this diff touches any
`crates/*/src/**/*.rs` file (production source, not tests/benches/docs),
the PR must satisfy one of three routes -- the "Requirement IDs" section
contains, outside any HTML comment such as this one, either an
`XX-REQ-n` / `XX-INV-n` citation (see appendix/appB* for the registry --
for example IO-REQ-23, DEV-REQ-9, ARCH-REQ-6) or the literal token
`no-normative-change`, OR a reviewer has applied the repo's `spec-touch`
label after confirming the spec text and Appendix B registry updates are
present in this same PR (DEV-REQ-2's own "spec-touch label ... explicit
... attestation by the reviewer" text -- see
tools/check_pr_requirement_id.py's module doc for exactly what is read and
how the label route is recognized). Leaving the placeholder text below
untouched does NOT satisfy the check: nothing inside a comment is read,
the ids the other sections name do not count, and the label route requires
an actual reviewer action, not a claim in this file. The check tests the
form of an id, not that the id exists or is the right one: that stays the
reviewer's question.
-->

## What
<!-- one paragraph: the change and why now -->

## Requirement IDs
Implements/amends: <!-- XX-REQ-n, XX-INV-n, ... -->
<!-- CI blocks merge if this is empty (or still just this placeholder),
     the diff touches a crate's src/ tree, AND the PR does not carry the
     `spec-touch` label (DEV-REQ-2). Citing an id here is also a
     commitment that the affected specNN.tex req body and the Appendix B
     registry row are updated in this same PR (DEV-REQ-2, DEV-REQ-5). If
     this diff genuinely changes no documented behavior (pure refactor,
     typo fix, comment-only), write `no-normative-change` here instead of
     an id -- do not leave the line blank. Write the id or that token on
     the "Implements/amends:" line itself, outside the comments: CI does
     not read what is inside a comment. If a reviewer instead applies
     the `spec-touch` label to certify the same thing, this section may
     stay empty -- the label is an alternative to filling this in, not an
     additional requirement on top of it. -->

## Tests
- [ ] New/updated tests named here run red before, green after
- [ ] Sabotage-then-revert proof recorded for each new test claimed
      load-bearing (this project's standing test-writing discipline)
- [ ] Parser-touching change? -> a red-team/fuzz seed is included
      (DEV-REQ-3) and the `security-review-required` tag routes to the
      security reviewer (SPEC-14 S7)
- [ ] Golden changes? -> the review-gated re-baseline flow was used, with
      reason + affected fixtures named (never "update-all" -- D19)

## Determinism
- [ ] No new HashMap/BTreeSet-iteration-order dependence, float-order
      dependence, or ambient input (wall clock, thread scheduling, RNG
      without a fixed seed); lints pass. State why here if a lint
      exception was granted, and link the exception record.

## Docs
- [ ] Spec/appendix updated in the same PR (DEV-REQ-5), or N/A because:

## Review routing (DEV-REQ-4)
Two approvals are required only for: parser code, the ABI/WASM boundary,
determinism-relevant code (layout/scene), or the release pipeline.
Everything else needs one approval.
- [ ] This PR touches a two-approval surface listed above
- [ ] If so: fuzz target updated, sanitizer run linked, and the
      threat-model-touch question was actually considered (not skipped)

## DCO
- [ ] Every commit in this PR carries a matching `Signed-off-by:` trailer
      (`git commit -s`) -- enforced by CI, job `dco-check` (DEV-REQ-9)
