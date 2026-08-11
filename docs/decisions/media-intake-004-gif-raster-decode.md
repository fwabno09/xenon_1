# Media intake 004 — GIF raster-image decode (v0.1 -> promoted for PNG + JPEG + GIF)

Date: 2026-08-11. Process: the media-asset analogue of
`docs/dependency-intake.md`, same as `media-intake-001-png-raster-decode.md`
and `media-intake-002-jpeg-raster-decode.md` — governing spec
**`specs/spec17.tex`** (SPEC-17), **MEDIA-REQ-1**'s asset-class policy
table, **MEDIA-REQ-4**'s five-point sandboxing-precondition checklist. No
companion `dep-intake-*` document accompanies this round — the load-bearing
difference from both prior rounds, explained below.

**Trigger:** a concrete, diagnosed regression, not a survey pick —
`Test_Examples/pptx/python-pptx_test_slides.pptx` slide1 carries two
`p:pic` shapes; one (`descr="python-icon.jpeg"`) already rendered
correctly, the other (`descr="python-logo.gif"`) rendered as an empty
rectangle (border only, no image content) in this engine while real
Microsoft PowerPoint (16.0, COM-automated) shows the actual logo. Directly
confirmed against the real bytes before any code was written (this
project's own "verify against real bytes, don't assume" discipline):
`ppt/media/image1.gif` inside that `.pptx`'s own ZIP begins `47 49 46 38
39 61` — `GIF89a` — a real GIF, not a mislabeled PNG/JPEG. `crate::image`
had `decode_png`/`decode_jpeg` only; `xenon_raster::render`'s own paint
dispatch (`decode_png(...).or_else(decode_jpeg).or_else(sniff_metafile)`)
has no GIF arm at all, so a GIF-backed picture fails every recognized
path and paints nothing — the exact MEDIA-REQ-3 "poster honesty" gap
`crate::placeholder`'s own module doc comment already named GIF as still
subject to, unchanged, as of that module's own most recent revision.

## Decision

**Accepted:** promote raster images' GIF row from MEDIA-REQ-1's "not
decoded" to "decoded" — the third format promoted, after PNG and JPEG.
BMP/TIFF/WebP remain "not decoded, bounded placeholder", unchanged.

**Accepted, and the one choice this round makes that neither prior round
did: a from-scratch decoder, not a new crate dependency.**
`media-intake-002-jpeg-raster-decode.md`'s own "Not adopted this round"
section stated plainly that GIF "needs its own new crate and its own
dep-intake round" — the assumption both prior rounds carried forward
without examining. On direct examination this round, that assumption does
not hold for GIF specifically the way it holds for, say, WebP (a modern,
genuinely complex container/codec family): GIF's own compressed-data
algorithm is LZW, a single, small, completely open (US Patent 4,558,302
expired 2003, and was never asserted against the *decompression* side to
begin with — only Unisys's own compression-side licensing ever applied),
exhaustively documented (GIF89a itself, plus Appendix F's own worked LZW
description) algorithm with no meaningful implementation ambiguity, and
this workspace's own established norm (`docs/decisions/dep-intake-*.md`'s
entire existence) already treats "write it ourselves" as the *preferred*
option over a new external dependency whenever the format is tractable to
implement directly — `decode_png`/`decode_jpeg` both still route through
crates precisely because PNG's DEFLATE and JPEG's DCT/Huffman entropy
coding are not "write it in an afternoon, correctly" propositions the way
GIF's LZW is. No `dep-intake-*` document is needed because no new
`Cargo.toml` line was added; this document alone carries the full
MEDIA-REQ-4 promotion record.

**MEDIA-REQ-4's five-point checklist, honestly scored (mirroring
`media-intake-001`/`media-intake-002`'s own table shape so all three
rounds are directly comparable):**

| # | Requirement | This round |
|---|---|---|
| (a) | Pure-Rust, `forbid(unsafe)` transitively (else out-of-process) | **Satisfied, trivially and more strongly than either prior round**: `crate::image::decode_gif` and its helpers (`lzw_decode`, `GifCursor`, `GifBitReader`, `sub_blocks`, `read_color_table`, `indices_to_straight_rgba`) contain zero `unsafe` blocks and pull in zero new crates at all — there is no transitive dependency tree to audit in the first place, the strongest possible instance of this checklist row. |
| (b) | SPEC-14 fuzz-target review with sanitizer coverage | **Not run**, the same standing project-wide libFuzzer-sanction blocker both prior rounds recorded, unchanged by this round. **Discharged the same interim way `decode_jpeg` was**: a deterministic seeded-mutation soak (`decode_gif_mutation_soak_never_panics`, 64 single-byte mutations of a real extracted GIF fixture, xorshift64*-seeded, reusing the exact `Rng` helper `decode_jpeg`'s own soak test already established in this same module) is added from the start, not deferred the way `decode_png`'s original intake left it. |
| (c) | Licensing review (D3/D14) | **Satisfied, and simpler than either prior round**: no new crate, so no new license terms enter this workspace's dependency tree at all. The GIF87a/89a *format specification itself* is a public CompuServe specification with no licensing restriction on independent implementations (and, per the Decision section above, the one historical patent concern — LZW compression, not decompression — expired in 2003 and never reached this side of the algorithm regardless). |
| (d) | Determinism review (decode output bit-stable, decoder version pinned) | **Satisfied, and again simpler**: "decoder version" is not a meaningful question for code this workspace owns and pins via its own `git` history rather than a `Cargo.lock` entry; `decode_gif` uses no `HashMap` iteration order, no time/env/RNG, no SIMD/platform-conditional code path — the LZW table is a plain `Vec<Vec<u8>>` walked in a fixed, input-driven order. `decode_gif_is_deterministic_across_repeated_decodes_of_the_same_bytes` (decode a real fixture twice, assert field-for-field-identical `ImagePaint` output) is added from the start, the same posture `decode_jpeg`'s own original intake took and `decode_png`'s did not. |
| (e) | Resource ceilings (pixel-count budget ≤ 100MP default, dimension ceilings, per-deck decoded-bytes budget) | **Satisfied for the single-image case, same numeric ceiling as PNG/JPEG, plus a GIF-specific mitigation neither sibling needs**: the Logical Screen Descriptor's `width * height` is checked against the same shared `MAX_DECODED_PIXELS` = 100,000,000 before any color table or pixel buffer is allocated — same "check the header before allocating" structure both siblings already establish. **GIF-specific extra**: `lzw_decode` stops the instant its decoded output reaches the frame's own already-budgeted pixel count, rather than running to the stream's own End-of-Information code — this directly bounds the classic LZW "decompression bomb" amplification (a short compressed stream that expands, via repeated dictionary back-references, to an enormous decoded buffer) to that same pixel ceiling, a mitigation PNG's DEFLATE window and JPEG's block-DCT have no equivalent need for. **Per-deck decoded-bytes budget (a cross-shape running total) is still not implemented**, unchanged from both prior rounds' identical gap. |

**Sandboxing-posture section's remaining asks** (feature-flag canary,
determinism goldens participating in frame hashes, its own fuzz corpus)
remain the same process/release-management asks both prior rounds already
recorded as open — unchanged by this round.

## Design: `decode_gif`, sharing `decode_png`/`decode_jpeg`'s own module and contract

`xenon_raster::image::decode_gif(gif_bytes: &[u8]) -> Option<ImagePaint>`
— same module (`crates/xenon-raster/src/image.rs`), same
`MAX_DECODED_PIXELS` constant (shared, not duplicated a third time), same
`ImagePaint` output type, same `None`-on-anything-not-cleanly-decodable
REL-REQ-5 contract. Full implementation account (header/LZW/color-table
parsing, the specific `None` conditions, the aggressive v1 scope cuts) is
in `decode_gif`'s own doc comment in `image.rs`; summarized here for the
promotion record:

- **First frame only** — animation (GIF89a's own multi-image timing/
  looping) is out of scope, matching this engine's "a `p:pic` paints one
  static poster, never a moving one" posture everywhere else (SPEC-17's
  own video row takes the identical stance).
- **A Graphic Control Extension immediately preceding that first frame is
  read**, but only for its transparent-color-index field — disposal
  method/delay time/user input flag are animation-only concerns this
  function has no use for.
- **Interlaced frames are rejected outright** (`None`) — GIF's four-pass
  interlaced scan-line order is not implemented; per this engine's own
  established REL-REQ-5 posture (`decode_png` already takes the identical
  stance rejecting non-8-bit depths rather than guessing), an
  unimplemented case fails closed rather than producing a scrambled image.
- **The one frame must exactly cover the logical screen** (`left == top
  == 0`, frame dimensions equal to the screen's own) — GIF's animation
  model allows a smaller frame composited onto a persistent canvas at an
  offset, but every real single-frame still image this function has been
  exercised against has its one frame cover the whole screen; requiring
  that exactly and rejecting otherwise is a disclosed scope limit, not an
  attempt at canvas-compositing logic this round does not budget for.

**No format sniffing/dispatch added by this document itself** — the
dispatch wiring (`xenon_raster::render`'s own paint-time call site) is a
separate, already-completed step this same round (see "Wire it in" below),
unlike `media-intake-002`'s own round, which explicitly left dispatch
wiring for a documented follow-up.

## Wire it in

`crates/xenon-raster/src/render.rs`'s paint dispatch is extended from
`decode_png(...).or_else(decode_jpeg).or_else(sniff_metafile)` to
`decode_png(...).or_else(decode_jpeg).or_else(decode_gif).or_else(
sniff_metafile)` — GIF slotted after JPEG and before the metafile
placeholder fallback, so a GIF-backed `p:pic` now reaches a real decode
before falling through to "recognized-but-undecodable" placeholder
territory. Both this function's own doc comment and the inline dispatch
comment at the call site are updated to describe the three-decoder chain.

## Not adopted this round, explicitly deferred

- BMP, TIFF, WebP decode — all still MEDIA-REQ-1's placeholder posture;
  unlike GIF, none of these three has been examined this round for
  whether a from-scratch decoder is similarly tractable (BMP plausibly
  is; TIFF and WebP are meaningfully more complex container/codec
  families and likely do still need a real dep-intake round if ever
  adopted) — no claim either way is made here, this is out of scope.
- GIF animation (frames after the first, timing, looping) — a `p:pic`
  still paints exactly one static poster; this document does not change
  that policy for GIF specifically.
- Sub-region/composited frames (a first frame smaller than the logical
  screen, or at a non-zero offset) — rejected (`None`), not composited;
  see `decode_gif`'s own doc comment.
- `p:pic`'s own crop (`a:srcRect`)/`prstGeom`-clipped picture shapes —
  same unimplemented, format-agnostic gap both prior media-intake rounds
  already recorded, not reopened or narrowed by adding a third decoder.
- Content-type/extension-vs-bytes mismatch diagnostics — same gap,
  unchanged; `decode_gif` simply attempts GIF decode on whatever bytes
  resolve and returns `None` on failure, no diagnostic emitted.
- `a:blip@r:link` (externally-linked media) — never fetched, unchanged,
  MEDIA-REQ-6's own already-settled posture.

## Consequences retired / still open

- GIF joins PNG and JPEG as a genuinely decodable raster-image format,
  closing the specific regression this round's own trigger named:
  `python-pptx_test_slides.pptx`'s `python-logo.gif` picture now paints
  its real content instead of an empty rectangle, verified against a real
  Microsoft PowerPoint (16.0) COM-automated PNG export of the same slide
  (see this run's own `docs/PROGRESS.md` entry for the exact before/after
  pixel-diff numbers).
- Still open: every deferred item above, the standing project-wide
  fuzz-tooling blocker, and the per-deck decoded-bytes budget gap all
  three raster-decode rounds now share identically.
