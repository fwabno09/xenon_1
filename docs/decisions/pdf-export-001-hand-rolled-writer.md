# PDF export: hand-rolled writer, raw-RGB pages, PNG-roundtrip pixel reuse

Date: 2026-08-05. Not a dependency intake (this round adds **zero** new
`[workspace.dependencies]` entries) — a design note, per the same
"decision doc either way" posture `docs/dependency-intake.md` and this
repo's own prior non-intake decision notes (`keynote-request.md`,
`pdf-import-request.md`) already establish for a scope/architecture choice
that isn't itself a crate audit.

## 1. What was asked for

PDF export: aggregate a deck's already-rendered slide rasters into **one**
multi-page file (single slide -> one-page PDF; whole deck -> one
multi-page PDF), the natural value PDF adds over the existing per-slide
PNG/JPEG output. `docs/decisions/pdf-import-request.md` already recorded
that PDF *export* (unlike import) has real, if thin, spec cover: SPEC-05
notes rendering a resolved scene "out to a vector/PDF backend" as
something "design must not preclude" — no algorithm, no requirement IDs,
no owner. This work executes that direction's narrowest useful slice
(raster-image-embedding only, not a vector/text-preserving PDF) without
inventing a REQ ID no registry entry names (`appendix/appB.tex`'s registry
process governs new IDs; none is claimed here).

## 2. Hand-rolled vs. vendored PDF-writing crate

**Decision: hand-roll a minimal PDF 1.4 writer.** No new crate.

The concern in scope — one Image XObject per page, a tiny fixed content
stream drawing it full-page, a Pages tree, a classic xref table, a
trailer — is a genuinely small, fixed, well-documented subset of ISO
32000-1 (essentially reference material: header, N objects, an offset
table, three trailer keys). It does not carry the kind of subtlety that
justified this workspace's existing vendored dependencies: `zune-jpeg`
(dep-intake-008) earns its keep on a real DCT/entropy-decode algorithm no
one should hand-roll; `unicode-bidi`/`unicode-linebreak` (dep-intake-006/
007) earn theirs on table-driven Unicode algorithms with hundreds of
conformance vectors. Writing "one image per page, in a fixed byte layout
I fully control" has none of that shape — closer to this crate's own
already-hand-rolled canonical JSON writer (B.43) or `xenon-opc`'s own
hand-rolled ZIP writer (SPEC-03's pinned-settings table) than to a decode
problem.

Weighed against a vendored writer (e.g. `pdf-writer`, `printpdf`,
`lopdf`), consistent with every prior dep-intake's own stated bias in this
file's directory:

- **New transitive surface** for a ~150-line byte-assembly job — the same
  "one format, one small crate" test `png`/`zune-jpeg` passed does not
  favor a PDF *writing* crate here, because the alternative (hand-roll) is
  not "reimplement JPEG's DCT," it is "emit a known-fixed byte template."
- **Determinism is the deciding factor, not just a tiebreaker.** Every
  general-purpose PDF-writing crate surveyed by reputation (`printpdf`,
  `lopdf`, and PDF writers generally) defaults to emitting a `/CreationDate`
  and/or `/Producer` string and/or a `/ID` trailer entry — exactly the
  "embedded timestamps/producer-software-version strings/random object
  IDs" RN-INV-1 forbids. Some can be configured or monkey-patched around
  this; none of that was verified against this workspace's own pinned-
  version discipline (exact-version pins + independent re-verification
  every existing dep-intake note performs), and "verify a third party's
  metadata defaults stay off across its own future versions" is an
  ongoing audit burden a hand-rolled writer simply does not have — this
  module never calls a clock or a producer-string constant *because it
  has no code path that could*, not because a flag is set correctly today.
- Hand-rolling keeps the object-numbering scheme, the xref table, and
  every byte of the trailer under this module's own direct control, which
  is what makes the determinism argument in §4 a proof about ~150 lines
  of code this repo owns, not a trust claim about a dependency's defaults.

This is not a blanket "hand-roll everything" stance — it is the same
per-concern weighing every prior intake in this directory already applies
run over run; this concern's own shape (fixed template, no algorithm)
just lands on the opposite side of the line PNG decode/JPEG decode/BiDi/
line-break landed on.

## 3. Reusing already-rendered pixels: PNG roundtrip, not a new raster entry point

The task is explicit that rendering must not be reimplemented. The
existing pipeline's only public exit points
(`render_slide_png_with_theme`, `render_slide_jpeg_with_theme`, and
everything in `xenon_raster::render`) return **already-encoded** bytes,
not a raw pixel buffer — `render_scene_png_core`'s own last two lines
(`backend.end()` then `encode_png(...)`) are the only place a raw
`RgbaBuf` ever exists, and that whole file is mid-edit by a concurrent
session this run (`crates/xenon-raster/src/render.rs` /
`crates/xenon-raster/src/raster.rs` / `crates/xenon-raster/Cargo.toml`
were all uncommitted-dirty throughout this work, landing the JPEG-encoder
track — `dep-intake-010-jpeg-encoder.md`, renumbered from an
originally-claimed 009 after a same-session collision with a separate
`tracing` dependency intake).

Rather than add a new raw-buffer-returning raster entry point (editing the
exact functions/files that other, concurrent work was actively rewriting
this run), this module calls the **existing, unmodified**
`render_slide_png_with_theme` (byte-identical to what `xenon render
--format png` already produces) and decodes those PNG bytes back to RGB8
via the **existing, unmodified** `xenon_raster::image::decode_png` — the
same PNG decoder already shipped and vetted for embedded `p:pic` picture
fills (`media-intake-001-png-raster-decode.md`). This is a real, if
slightly redundant, encode-then-decode round trip, not a re-render: the
pixels a PDF page embeds are, byte for byte, the same pixels the PNG
codec already produced from one real rasterization pass. The redundancy
(one extra PNG encode/decode per slide) is accepted for two reasons: it
is a whole-deck-export operation, not a hot path, in a correctness-first
engine that already accepts comparable redundancy elsewhere (`xenon-cli`
re-opens and re-parses the whole package once for slide-name resolution
and again inside every per-slide render call, today, unrelated to this
change); and it means this feature adds **zero lines of edited code** to
`xenon-raster` at all, eliminating any merge risk against the concurrent
JPEG-encoder track's own in-flight edits to that crate. `crate::render`
(the one currently-shared file this module *does* touch) only gains a
`RenderFormat::Pdf` match arm and a `parse_render_format` string arm — see
`docs/PROGRESS.md`/this run's own report for the exact diff.

**Alpha is dropped, not carried through**: `decode_png` returns
premultiplied RGBA8, but every pixel a rendered slide ever produces is
fully opaque (the raster backend always paints an opaque background
first, and "src over opaque" compositing can only hold or raise alpha,
never lower it) — so premultiplied RGB equals straight RGB here, and
dropping the alpha byte per pixel is lossless for what a PDF viewer would
ever show. PDF's `DeviceRGB` colorspace has no alpha channel to give one
to regardless.

## 4. Raw RGB samples, not FlateDecode-compressed

**Decision: embed uncompressed `DeviceRGB` samples (no `/Filter` key at
all).** `miniz_oxide` (already workspace-pinned, dep-intake-001, and
already used by `xenon-opc` for ZIP `Deflate` compression) could supply a
zlib-wrapped stream matching PDF's `/FlateDecode` exactly — it was
seriously considered, since it would need no *new* crate at all — but was
set aside this round: it would add `miniz_oxide` as a *direct* dependency
of whichever crate this module ends up depending from with compression
code, needing its own `Cargo.toml` edit in a file this run had every
practical reason to avoid touching while a concurrent session was mid-edit
on adjacent `Cargo.toml`/lockfile state; and it is real, non-trivial
additional code (correct `/Filter`/`Length`-of-compressed-not-raw-bytes
bookkeeping) for a file-size win that matters to a *storage/transfer*
concern this task did not name as a requirement. The task's own framing
explicitly names uncompressed embedding as an acceptable, simpler default
("larger, simpler, always available"). If output size becomes a real
requirement later, `compress_to_vec_zlib` (already in the pinned
`miniz_oxide` API surface, confirmed against the exact pinned `0.9.1`
source) is the documented, zero-new-dependency path to add it — a small,
localized change to `encode_pdf`'s per-page image-object writing, not a
redesign.

## 5. Determinism analysis (RN-INV-1)

Every byte this writer emits is one of: a fixed literal (`%PDF-1.4`, the
binary-marker comment, `stream`/`endstream`/`endobj`/`xref`/`trailer`/
`startxref`/`%%EOF` keywords, dictionary key names), a plain decimal
formatting of an integer already computed elsewhere in this run (object
IDs — fixed, sequential, assigned by this module itself, never randomly
generated; byte offsets — a pure function of what was already written;
page width/height in points — `round_emu` of the deck's own EMU slide
size, the one sanctioned rounding site, no float anywhere; stream
lengths — `Vec::len()` of bytes already in hand), or the caller-supplied
pixel bytes themselves (already-deterministic render output, per
`render_e2e.rs`'s own existing PNG determinism pin, which this module's
own roundtrip does not alter). Nothing this module writes is or derives
from: `SystemTime::now` (not called; `clippy.toml`'s own disallowed-method
lint would catch it if it were), a random/uninitialized value, an
environment variable, or a hostname/username/producer-string constant.

No `/Info` dictionary is ever written (no title/author/producer/creation-
date keys exist to become nondeterministic) and no trailer `/ID` array is
written (optional for a non-encrypted, non-incrementally-updated file per
the spec; omitting it entirely — rather than deriving one from, say, a
content hash — keeps the trailer's own byte layout the simplest possible
fixed template, with nothing to get subtly wrong). §7's determinism test
proves this directly: the same input slice, rendered to PDF twice in the
same process, produces byte-identical output; `crates/xenon-core/tests/
pdf_e2e.rs`'s own test additionally proves this across a real multi-slide
corpus fixture end to end (open package -> render every slide -> encode
PDF), not just against a synthetic pixel buffer.

## 6. Page size: `MediaBox` in true points, not "1 px = 1 pt"

`page_w_pt`/`page_h_pt` come from the deck's own `p:sldSz` (EMU), divided
by `EMU_PER_POINT = 12700` (the exact ECMA-376 EMU-per-point identity this
crate already relies on elsewhere for centipoint math) via `round_emu` —
**not** from the rendered pixel width/height directly. This is
deliberate, not an arbitrary "nicer" choice: `xenon render`'s own
`--scale` flag changes pixel *resolution*, not the deck's own physical
page size, and a naive "1 px = 1 pt" `MediaBox` would make `--scale 2.0`
silently double the PDF's own physical page dimensions — the same
resolution-vs-physical-size distinction a 300-vs-600 DPI scan of one
physical page already has to respect. The page's own raster image is
scaled to exactly fill that fixed physical box regardless of its own
pixel dimensions (the content stream's `cm` matrix), so a higher `--scale`
value yields a sharper embedded image on an unchanged physical page, not
a bigger page. One deck has exactly one `p:sldSz`, never a per-slide
override, so one shared `MediaBox` for every page in a multi-page PDF is
correct, not a simplification.

## 7. Scope and non-goals, stated plainly

- **Raster only.** Every page is one full-bleed image, exactly the same
  "picture of the slide" fidelity model the existing PNG/JPEG output
  already has — no vector paths, no live/selectable text, no PDF-level
  hyperlinks or outlines/bookmarks. A real vector/text-preserving PDF
  backend is the "design must not preclude" direction SPEC-05 gestures at
  and remains entirely unimplemented; this is the raster-embedding slice
  only.
- **`render_all_slides_pdf` is all-or-nothing.** Unlike `render_all_slides`
  (independent per-slide outcomes, since each slide becomes its own PNG/
  JPEG *file*), a multi-page PDF is one file — there is no non-arbitrary
  way to "skip" a failing slide's page without inventing placeholder-page
  or renumbering semantics nobody asked for. The first per-slide render
  failure aborts the whole call; no `--fail-fast` toggle exists for this
  function because there is nothing to toggle between (flagged in this
  run's own report for reviewer sign-off).
- **`render_all_slides(..., format: Some("pdf"), ...)` still exists, and
  means something different.** Adding `RenderFormat::Pdf` to
  `render_slide_bytes`'s existing dispatch (shared by both
  `render_slide_by_index` and `render_all_slides`) means the *existing*
  `render_all_slides` function now also accepts `format: Some("pdf")` —
  correctly, if the caller wants each slide's own **independent one-page
  PDF** (mirroring today's independent-PNG-per-slide shape). This is
  deliberately not removed or special-cased away (it falls out for free
  and is a coherent library-level meaning), but it is a **different**
  operation from this module's own `render_all_slides_pdf` (one combined
  multi-page file for the whole deck) — the CLI wires `--all --format pdf`
  to the latter, not the former; see this run's own report for the exact
  routing and why the two coexist without conflicting.
- No PDF/A, no encryption, no linearization ("fast web view"), no bookmark
  outline tree, no `/StructTree` accessibility tagging.
