# Decision needed: PDF-to-.pptx conversion was requested

- **Date flagged:** 2026-07-29
- **Status:** BLOCKED on human decision — not implemented, not scheduled
- **Requested via:** direct user request in the implementation session

## What was requested

Converting `.pdf` files into `.pptx` files.

## Why it was not implemented

PDF input/conversion is **out of spec** for the v1.9 suite:

- The engine's scope is `.pptx` (OPC containers) only, in the read
  direction. SPEC-03's container read path rejects any non-OPC input as
  `E_NOT_OPC` by design (same rule that excludes Keynote — see
  `keynote-request.md`).
- PDF is mentioned exactly once in the whole spec archive, and only as a
  vague, unstarted **future export** idea in the opposite direction —
  SPEC-05 notes rendering a resolved scene out to a vector/PDF backend
  as something "design must not preclude," with no algorithm, no
  requirement IDs, and no owner. There is no mention anywhere of importing
  a PDF and reconstructing `.pptx` content from it.
- This is not a small format-conversion feature. A PDF is a flattened
  page-description format — positioned glyphs, vector paths, and images
  with no concept of a "slide," a "shape," or editable structure. Recovering
  genuine editable `.pptx` content (real text boxes, real shapes, not just
  a picture of a page) is an open-ended heuristic reconstruction problem,
  not a deterministic mapping — the same reason existing tools that offer
  "PDF to PowerPoint" export are widely known to be lossy and unreliable.
  It would require a new PDF parser dependency, a new content-reconstruction
  subsystem with no spec algorithm to trace to, and a fidelity story the
  rest of this project does not have a framework for (SPEC-06's oracles are
  built around `.pptx`-to-`.pptx` and geometry/pixel comparison against a
  PowerPoint-authored source, not against an unrelated source format).
- CLAUDE.md scope rule and the frozen error catalog/crate map (SPEC-02,
  SPEC-07, ARCH-REQ-9) apply the same way they did to the Keynote request:
  a new input format needs written spec-level justification, not an
  implementation-loop choice.

A much narrower alternative exists and was discussed but not chosen yet:
wrapping each PDF page as a flat raster image on its own slide (a valid
`.pptx`, but not editable content — closer to "PDF pages viewed inside
PowerPoint" than a real conversion). This is technically far smaller (no
PDF content model needed, only page rasterization) but still has no spec
today and was not started pending this decision.

## What implementation would require first

1. A human product decision (owner: engine lead / spec owner) on which of
   the two shapes above (if either) is wanted, and in which phase — this
   materially changes the scope from "add a rasterizer input path" to "add
   a new heuristic content-reconstruction subsystem."
2. A spec addendum: format scope, a PDF parsing dependency audit
   (ARCH-REQ-9), mapping (if any) to the SPEC-01 document model, a fidelity
   framework distinct from SPEC-06's `.pptx`-native oracles, error taxonomy
   impact, and a corpus family for PDF test inputs.
3. New REQ IDs allocated through the Appendix B registry process (never
   invented ad hoc).

Until then, no PDF input path exists; `.pdf` files are simply not
something this engine's CLI or library surface accepts.
