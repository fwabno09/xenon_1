# Decision needed: Keynote (.key) read support was requested

- **Date flagged:** 2026-07-24
- **Status:** BLOCKED on human decision — not implemented, not scheduled
- **Requested via:** loop iteration instruction (implementation-loop prompt)

## What was requested

Reading Apple Keynote (`.key`) files.

## Why it was not implemented

Keynote input is **out of spec** for the v1.9 suite:

- The engine's scope is `.pptx` (OPC containers) only. SPEC-03's container
  read path (IO-A5, `specs/spec03.tex`) rejects any input without a ZIP
  end-of-central-directory as `E_NOT_OPC` **by design**; Keynote's IWA
  (Protobuf-in-Snappy) format is not an OPC package in the sense SPEC-03
  parses, and nothing downstream (SPEC-01 model, SPEC-04+ layout) is
  specified against Keynote semantics.
- The error catalog is frozen (SPEC-07 / Appendix D, 16 codes); the crate
  map and dependency set are fixed (SPEC-02, ARCH-REQ-9). A Keynote reader
  would require new parsing dependencies and new diagnostics, both of which
  need written spec-level justification, not an implementation-loop choice.
- CLAUDE.md scope rule: ".pptx only. Keynote (.key) is OUT OF SPEC."

## What implementation would require first

1. A human product decision (owner: engine lead / spec owner) that Keynote
   ingest is wanted at all, and in which phase.
2. A spec addendum: format scope, mapping to the SPEC-01 model, preservation
   semantics (SPEC-03's clean/dirty round-trip model does not transfer),
   error taxonomy impact, corpus family, and dependency audit per ARCH-REQ-9.
3. New REQ IDs allocated through the Appendix B registry process (never
   invented ad hoc).

Until then, `.key` inputs correctly fail with `E_NOT_OPC`.
