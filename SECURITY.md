# Security policy

This is the private channel DEV-REQ-6 (`specs/spec21.tex`) points to: a
security report is never filed as a public GitHub issue. If you file one
publicly with sensitive detail anyway, the `security` label's own
handling (spec21.tex, Issue taxonomy) is to scrub and re-file it privately
-- but please use the private path directly and skip that step.

## How to report

Use this repository's **Security Advisories** feature (the repository's
"Security" tab -> "Report a vulnerability"). That opens a private draft
advisory visible only to maintainers until a fix is ready -- it is not a
public issue, and it is not a mailing list.

Please include, if you can:
- affected version(s) or commit SHA;
- a minimal reproducer (ideally a minimal `.pptx`/input, not just a
  description) or a fuzz-target crash/reproducer command;
- what you believe the reachable impact is (parse-time crash,
  memory-safety issue, output-corruption/loss-accounting failure, etc.).

## What happens next

This follows the incident-response runbook in `appendix/appH.tex`
("Incident response runbook (engine security reports)"), summarized here
so it doesn't only live in a LaTeX appendix:

1. **Acknowledgement within 2 business days.**
2. **Reproduction under sanitizers**, then a reachability classification
   (is this reachable from an untrusted document via the normal `open`
   path, or only via a harness that bypasses a real guard?). Reachability
   is the severity input, not a guess.
3. **Reachable-from-document memory-safety issues are s1**: fixed on a
   private branch, through the full release gate list (there is no
   reduced "emergency" gate -- `specs/spec21.tex`, Branch/release
   workflow), under a coordinated-disclosure default of 90 days (your
   timeline preferences are honored within that default, not overridden
   by it).
4. **Advisory published with the fix release** (RUSTSEC + a GitHub
   Security Advisory; a CVE is requested for s1 findings).
5. **The minimized reproducer enters the hostile-input fuzz corpus after
   the embargo lifts**, never before -- an embargoed trigger sitting in a
   public corpus would defeat the embargo, so the ordering is fixed, not
   left to whoever is in a hurry.
6. **Credit is offered on request; bounties are not offered.** Stated
   plainly here rather than implied: a project this size promising
   bounties it can't sustain would be worse than being upfront that it
   doesn't.
7. For s1 findings, a postmortem lands in the repository afterward
   (redacted where the reporter asks) -- the same evidence discipline this
   project applies to fidelity claims, applied to its own failures.

## Scope

In scope: the engine crates under `crates/` (parsing, layout, rendering,
verification, the CLI), and the CI/release tooling under `.github/` and
`tools/` that gates what ships. Vendored assets (fonts, Unicode data,
`presetShapeDefinitions.xml`) are tracked with their own licence/pin
records in `specs/assets.lock`; a vulnerability in a vendored asset itself
is still worth reporting here so the pin can be bumped and the record
updated.

Out of scope for this policy specifically (but still worth reporting
somewhere sane): the tier-2 GUI viewer's own UI-only bugs with no
document-parsing component, and issues in this project's third-party
dependencies that don't involve how *this* engine calls them -- report
those upstream, and feel free to also cross-reference the report here if
it affects how we consume that dependency.
