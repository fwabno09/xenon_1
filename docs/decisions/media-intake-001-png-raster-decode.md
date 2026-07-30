# Media intake 001 — PNG raster-image decode (v0.1 -> promoted for PNG only)

Date: 2026-07-30. Process: this is the media-asset analogue of
`docs/dependency-intake.md` — but the governing spec here is
**`specs/spec17.tex` (SPEC-17, Metafile/Media/Embedded-Object Policy)**,
not the dependency-intake checklist alone. SPEC-17's own asset-class
policy table is explicit and exhaustive for v0.x: **MEDIA-REQ-1** states
raster images (PNG/JPEG/GIF/BMP/TIFF) are "**not decoded**" in v0.x —
"'Rendering the picture' in v0.1 means rendering its bounds correctly
(geometry fidelity) — never its pixels. (Raster-image decode is the first
candidate promotion; see §4.)" **MEDIA-REQ-4** names a five-point
sandboxing-precondition checklist "before any class moves to 'decoded'."
This note is the record of promoting exactly one row of that table (PNG
only) at the user's own direct, live-chat instruction, and an honest
accounting of which of MEDIA-REQ-4's five points this round actually
discharges versus explicitly defers.

**Trigger:** the user asked directly what to build next given text
rendering had just landed; told honestly that `Picture` shapes only
resolve position/stroke today (`tree.rs`'s own doc comment: "bytes never
decoded, D14"), the user replied "ok then work on rendering images" —
authorization for the feature itself, given directly in this session's own
live chat, the same posture this repo's own instruction-source-boundary
discipline treats as authoritative (not a self-reported file/commit-message
claim — see `docs/PROGRESS.md`'s recent Carlito-authorization episode for
why that distinction matters in this repo specifically).

## Decision

**Accepted:** promote raster images from MEDIA-REQ-1's "not decoded" row
to "decoded" for **PNG only** — the one raster format `xenon-raster`
already has a fully-vetted, zero-`unsafe`, already-approved decoder for
(the `png` crate, pinned since dep-intake-003 for *encoding*; this round
extends its *use* to decoding too, no new crate). JPEG/GIF/BMP/TIFF/WebP
all remain MEDIA-REQ-1's "not decoded, bounded placeholder" posture,
explicitly unchanged.

**MEDIA-REQ-4's five-point checklist, honestly scored:**

| # | Requirement | This round |
|---|---|---|
| (a) | Pure-Rust, `forbid(unsafe)` transitively (else out-of-process) | **Satisfied for `png` itself** — verified directly from the vendored crate source (`png-0.18.1/src/lib.rs:62`, `#![forbid(unsafe_code)]`, zero other `unsafe` occurrences anywhere in the crate, grep-confirmed, not assumed). Not independently re-audited transitively through `png`'s own `miniz_oxide`/`fdeflate` decompression dependencies — those were already in this workspace's trust chain via dep-intake-001 (`miniz_oxide`) for ZIP inflate, so this round treats that sub-chain as already covered, not newly introduced. |
| (b) | SPEC-14 fuzz-target review with sanitizer coverage | **Not done.** This repo's own standing blocker (`docs/PROGRESS.md`'s "libFuzzer targets pending sanction" note) already applies here — cargo-fuzz + nightly are outside the intake-001 network/toolchain window, unrelated to this round specifically. Deterministic seeded-mutation soak testing (this crate's own established interim discharge for that same standing gap) is *not yet written for `decode_png` either* — recorded as this round's own real, undischarged gap, not silently assumed covered by the pre-existing project-wide blocker. |
| (c) | Licensing review (D3/D14) | **Satisfied** — `png` is Apache-2.0/MIT dual-licensed, already reviewed and accepted for this workspace at dep-intake-003; no new license terms introduced by using its decode half instead of only its encode half. |
| (d) | Determinism review (decode output bit-stable, decoder version pinned) | **Satisfied by construction** — `png = { workspace = true }` is already an exact-pinned dependency (`Cargo.lock`); `png::Decoder` has no non-deterministic inputs (no system fonts, no locale, no time) — same posture this crate's own `encode_png` already relies on for RN-INV-1. Not yet exercised by a dedicated "decode twice, same bytes" determinism test this round adds one for (see PROGRESS.md's own test-coverage account for this run). |
| (e) | Resource ceilings (pixel-count budget ≤ 100MP default, dimension ceilings, per-deck decoded-bytes budget) | **Partially satisfied.** `crate::image::decode_png` rejects (returns `None`, never allocates a decode buffer) any image whose `width as u64 * height as u64` exceeds **100,000,000** — the exact number MEDIA-REQ-4(e) itself states as the default, checked from the PNG's own `IHDR`-derived `Info` *before* calling `next_frame` (the expensive, allocating step) — and additionally calls `png::Decoder::set_limits(png::Limits { bytes: 400_000_000 })` (`MAX_DECODE_BYTES` — the pixel ceiling's own 100,000,000 pixels at 4 bytes/pixel RGBA8, not the same number as the pixel ceiling itself) as defense-in-depth against the decoder's own internal intermediate allocations (row buffers, the deflate window), not just the final RGBA8 output size. **Per-deck decoded-bytes budget (a cross-shape running total) is not implemented** — each image is checked independently; a deck with many distinct large-but-individually-legal images has no aggregate ceiling this round. Recorded as an explicit, real gap, not silently covered. |

**Sandboxing-posture section's remaining asks (feature-flag canary,
determinism goldens participating in frame hashes, its own fuzz
corpus)** are process/release-management asks this single-agent-turn
session cannot meaningfully discharge (no release/versioning pipeline,
no canary mechanism exists in this project at all yet) — recorded as
open, not attempted, not silently assumed unnecessary.

**Not adopted this round, explicitly deferred:**
- JPEG, GIF, BMP, TIFF, WebP decode — all still MEDIA-REQ-1's placeholder
  posture; JPEG specifically would need a *new* dependency (this workspace
  has no JPEG decoder today), its own separate dep-intake round.
- `p:pic`'s own crop (`a:srcRect`)/`prstGeom`-clipped picture shapes — the
  image paints as its full source rect mapped onto the shape's own
  rectangular quad regardless of `kind` (`PathKind::Ellipse` included);
  cropping and non-rect clipping are unimplemented, not silently
  approximated as "close enough."
- Content-type/extension-vs-bytes mismatch diagnostics (SPEC-17's own
  "Edge cases" section: "pixel-content sniffing is not performed... mismatch
  preserved + diagnosed") — this round does not diagnose, it simply
  attempts PNG decode on whatever bytes the `r:embed` target resolves to
  and skips silently (no painted pixels, shape stays otherwise as resolved)
  on decode failure, same REL-REQ-5 "skip, don't fabricate, don't panic"
  posture every other parser boundary in this engine already takes — but
  without SPEC-17's own diagnostic-emission machinery, which does not
  exist anywhere in this engine yet (no diagnostic-plumbing path reaches
  the render entry point at all today).
- `a:blip@r:link` (externally-linked media) — never fetched, unchanged,
  MEDIA-REQ-6's own already-settled posture, not reopened by this round.
- The formal SPEC-15 grid update and SPEC-17 spec-text edit that
  MEDIA-REQ-1's own table and MEDIA-REQ-7's phase list should receive now
  that PNG has moved rows — left for a registry-disciplined spec edit,
  same "code decided, spec needs a follow-up edit" posture this repo's own
  Blockers section already uses repeatedly for other contradictions/gaps.

## Consequences retired / still open

- The single biggest remaining "picture shapes don't actually render"
  gap is retired for the PNG case specifically — real embedded PNG pixel
  content now reaches the canvas through the real render pipeline.
- Still open: every deferred item above, plus the standing project-wide
  fuzz-target-tooling blocker this round's own (b) score depends on.
