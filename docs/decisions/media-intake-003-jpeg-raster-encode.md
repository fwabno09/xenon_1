# Media intake 003 — JPEG raster-image OUTPUT encode (App K B.10, extended to a second format)

Date: 2026-08-05. Process: the media/asset-format decision analogue of
`docs/dependency-intake.md`, filed under this workspace's own
`media-intake-*` naming convention alongside `media-intake-001-png-
raster-decode.md` and `media-intake-002-jpeg-raster-decode.md`. Companion
document: `docs/decisions/dep-intake-010-jpeg-encoder.md` scores the
crate itself (licence/maintenance/unsafe/determinism/pins) — this doc
scores whether it is sound and byte-deterministic to actually *use* that
crate to encode this engine's own rasterized pixel buffer as JPEG output.

## A naming/scope note, stated plainly up front

**This is not a MEDIA-REQ-4 decision, despite the filename's own
`media-intake-*` numbering suggesting otherwise at a glance.**
`media-intake-001`/`media-intake-002` both scored SPEC-17's MEDIA-REQ-4
five-point "sandboxing precondition for any future decoder" checklist —
that whole `MEDIA-REQ-1..7` family governs *decoding untrusted bytes
embedded in an arbitrary, adversarial `.pptx` file's own media parts*
(SPEC-17's own text: "no asset-class bytes other than fonts are parsed/
decoded by any tier-1 code path"). This decision is the reverse
direction entirely: `xenon_raster::render::encode_jpeg`'s only input is
`width`/`height`/an `RgbaBuf`'s straight RGBA8 pixels — this engine's own
already-rasterized, already-bounded output, produced by `paint_scene`
from already-parsed, already-validated geometry. It never touches an
external file's raw bytes at all. Applying MEDIA-REQ-4's own checklist
items here (resource ceilings on *decoded* pixel counts, fuzz-target
review for a *decoder*, "decoder version pinned" wording) would be a
category error — scoring a decode-sandboxing checklist against a
function that never decodes anything.

**The concern this decision actually governs is App K B.10 (SPEC-05's
raster contract) and RN-INV-1 (the byte-determinism Hard invariant)** —
B.10's own normative text currently names only PNG's pinned encoder
settings ("the pinned `png` crate; color type RGBA8, bit depth 8, filter
`None`, compression level 6, ... metadata-free so hashes are pure
functions of pixels") and has no JPEG-output analogue yet; RN-INV-1
("per-platform byte-identical frames across 100 runs — Hard") applies to
*every* render path, unconditionally, regardless of encode format. This
document records this engine's own JPEG-output pinned-settings choice as
an **engine-policy decision analogous in spirit to B.10's own PNG
settings** — the same "engine policy, not a per-shape/spec-derived value"
posture this codebase already uses elsewhere (`xenon_raster::render::
FAUX_BOLD_WIDTH_RATIO`'s own doc comment) — pending a future registry-
disciplined edit that would formally extend B.10's own LaTeX text to name
a second output format; it is not itself that spec edit, and does not
attempt to be one (this workspace's own "Registry discipline" rule:
"never invent or renumber REQ IDs... regenerate, commit all three
together" is a bigger, separate process this task is not authorized to
execute).

## Decision

**Accepted:** `xenon_raster::render::encode_jpeg` — a new, pinned-
settings JPEG encoder call site, the direct sibling of the existing
`encode_png` — becomes a second output format `xenon render --format
png|jpeg` can select, alongside a new `xenon_core::render::
render_slide_jpeg_with_theme` entry point sharing every resolve/paint
step with `render_slide_png_with_theme` (`resolve_slide_render_inputs`)
and diverging only at the final encode call.

**Design: `encode_jpeg`, `encode_png`'s direct sibling**

`xenon_raster::render::encode_jpeg(width: u32, height: u32, rgba8: &[u8])
-> Result<Vec<u8>, RasterError>` — same module (`crates/xenon-raster/src/
render.rs`), same input contract (`RgbaBuf`'s straight RGBA8, the exact
bytes `encode_png` already consumes), same fail-closed `Result` contract
(`RasterError::JpegEncode`, a new variant kept distinct from the existing
PNG-specific `RasterError::Encode` rather than widening that variant's
own established meaning after the fact). Every step of the paint pipeline
(`xenon_raster::render::paint_scene`, factored out of what used to be
`render_scene_png_core`'s own body) runs identically regardless of which
encoder the caller ultimately wants — geometry resolution, fills,
gradients, strokes, glyph runs, and images all resolve and paint exactly
once per render; only the final encode call differs. This mirrors, one
layer up, `xenon-core::render::resolve_slide_render_inputs`'s own
identical "share everything, diverge only at the final call" split
between `render_slide_png_with_theme` and the new
`render_slide_jpeg_with_theme`.

## Fixed settings (the RN-INV-1 case, made explicit)

Every one of these is an explicit call in `encode_jpeg`'s own body, not
left to a library default that a future crate version could silently
change (the same "explicit over implicit" posture `encode_png`'s own
call sequence already takes):

| Setting | Value | Why |
|---|---|---|
| Quality | `JPEG_QUALITY = 90` (fixed engine-policy constant, no caller knob) | High enough to keep sharp text/shape edges — the overwhelmingly common content on a rendered slide, and JPEG's own worst case, since the format targets photographic content — free of visible blocking/ringing at ordinary render scales. RN-INV-1 requires *one* fixed value, not a caller-variable range, the same reasoning `png`'s own fixed `DeflateCompression::Level(6)` already established for compression, not quality-per-se. |
| Progressive mode | Off (`set_progressive(false)`) | Baseline sequential DCT — the simpler, more universally-decodable JPEG variant; no caller-facing reason yet to need progressive's own smaller-for-large-photos tradeoff on rendered-slide content. |
| Huffman tables | Standard, not optimized (`set_optimized_huffman_tables(false)`) | The crate's own fixed Annex K Huffman tables (`dep-intake-010` §5) — avoids a second, content-dependent entropy-coding pass; deterministic by construction regardless of image content, the same "fixed table, not adaptively derived" posture the quantization tables below already share. |
| Chroma subsampling | None — 4:4:4 (`SamplingFactor::F_1_1`, set explicitly rather than relying on the crate's own "quality >= 90 disables subsampling" implicit rule) | Every pixel's own chroma is preserved, not box-averaged/decimated — sharper color edges around small text/thin strokes than 4:2:0 would give, at a larger-file-size cost this engine's own correctness-over-throughput posture (`dep-intake-010` §3) accepts. |
| Pixel density | The crate's own fixed `PixelDensity::default()` (1:1 pixel-aspect-ratio, not a real DPI), set explicitly via `set_density` | A fixed, deterministic APP0/JFIF header value — not this workspace's own render DPI (96, RN-INV-2) reflected into the file, since JPEG's own density field is advisory metadata for *display* tools, not a value this engine's own pixel-mapping math depends on reading back. |
| APP segments / ICC profile / EXIF / restart intervals | None (no `add_app_segment`/`add_icc_profile`/`add_exif_metadata`/`set_restart_interval` call) | Metadata-free output, the same spirit as `encode_png`'s own "no ancillary chunks" contract — the only marker segment in the output is the one fixed-content APP0/JFIF header `write_header` always emits, verified by direct byte-scan (below) to be the *only* APPn/COM marker present. |

**Empirically verified** (not just reasoned about from the call
sequence, mirroring `media-intake-001`/`002`'s own "verify what the code
actually does" bar): a disposable scratch build using this exact call
sequence produced 1,045 bytes for a 64x48 synthetic test image, whose
first 20 bytes were exactly `FF D8 FF E0 00 10 4A 46 49 46 00 01 02 00 00
01 00 01 00 00` (SOI, then a 16-byte APP0/JFIF segment: version 1.02,
density unit 0 (pixel-aspect-ratio), X/Y density both 1, zero-size
thumbnail) — the fixed header this table predicts, byte for byte. A full
scan of the output for every `0xFF 0xFE` (COM) or `0xFF 0xE0..0xEF`
(APPn) byte pair found exactly one APPn marker (`0xE0`, the one APP0/JFIF
segment above) and zero COM markers. Encoding the identical input twice
produced byte-identical output (see "Determinism" below). This crate's
own committed test suite (`crates/xenon-raster/src/render.rs`'s own
`encode_jpeg_carries_exactly_one_app0_segment_and_no_comment_marker`/
`encode_jpeg_is_deterministic_across_repeated_encodes_of_the_same_input`)
now pins the same two properties permanently, not just at this intake's
own one-time scratch-verification pass.

## RN-INV-1 (byte-determinism), scored directly

- **No `HashMap`/`HashSet`, no `SystemTime`/env/RNG, anywhere in the
  crate's own encode path** (`dep-intake-010-jpeg-encoder.md` §5) — the
  same standing B.2 guardrail check every dependency in this workspace
  gets, satisfied.
- **No floating-point arithmetic anywhere in the actual encode path this
  workspace's pinned settings exercise** (`dep-intake-010` §5) — a
  genuinely stronger position than the *decode*-side `zune-jpeg`'s own
  two float operations on a hardcoded literal (`dep-intake-008` §5,
  judged fine but present); `jpeg-encoder`'s own forward DCT, Huffman
  tables, and quantization-table scaling are pure fixed-point integer
  arithmetic throughout.
- **Fixed tables, not content-derived ones**: with `optimize_huffman_
  table: false`, the crate never runs its own alternate "build a Huffman
  table from this specific image's own coefficient-frequency histogram"
  path — the exact kind of image-content-dependent-but-still-
  deterministic construction that would still be byte-stable per input
  but would make an independent "is this really deterministic" audit
  harder to reason about in the abstract; this workspace's own pinned
  settings avoid needing that reasoning at all by simply never invoking
  it.
- **A dedicated determinism test exists from this round's own start**
  (`encode_jpeg_is_deterministic_across_repeated_encodes_of_the_same_
  input`, deliberately using odd/non-8-aligned dimensions to also
  exercise MCU-boundary padding) — the same "get a dedicated 'encode/
  decode twice, same bytes' test from the start" bar `media-intake-002`
  §(d) recorded JPEG *decode* getting (unlike PNG's own original intake,
  which didn't) — this round's JPEG *encode* gets the identical
  treatment, plus a real end-to-end proof one layer up
  (`xenon-core::tests::render_e2e::
  render_slide_jpeg_with_theme_renders_a_real_fixture_to_a_real_jpeg`'s
  own two-calls-byte-identical assertion against an actual corpus
  fixture, not just a synthetic buffer).
- **Version-pinned**: `jpeg-encoder = "=0.7.1"`, exact checksum recorded
  in `specs/dependencies-v0.1.toml` (`dep-intake-010` §7) — a version
  bump would need its own intake-scored change request before landing,
  same standing rule every dependency in this workspace already follows.

## No alpha channel — the same story `decode_jpeg` already tells, in reverse

`encode_jpeg` hands `rgba8` to `jpeg_encoder::Encoder::encode` under
`ColorType::Rgba`, which (verified by reading `jpeg_encoder::image_
buffer`'s own `RgbaImage` implementation directly, not assumed) reads
only the R/G/B bytes of each 4-byte pixel and completely ignores the
4th (alpha) byte when converting to YCbCr, producing a standard
3-component baseline JPEG — the exact reverse of `decode_jpeg`'s own
"JPEG has no alpha channel, so every decoded pixel is fabricated fully
opaque" contract (`crates/xenon-raster/src/image.rs`'s own doc comment).
Every pixel this engine's paint pipeline ever hands to `encode_jpeg` is
already fully opaque in practice: every canvas starts from an opaque
`background` fill covering the whole canvas, and every subsequent shape/
gradient/glyph/image paint composites source-over on top of it — the
same "compositing a partially-transparent layer over an already-fully-
opaque destination always yields a fully-opaque result" property
`crate::backend::TinySkiaBackend::end`'s own doc comment already relies
on for its own "no unpremultiply divide needed" PNG shortcut. Dropping
the alpha byte is therefore a lossless truncation for real render output,
not a silent approximation discarding meaningful transparency data — and
even in the hypothetical case of a genuinely translucent final pixel
(not producible by this engine's own current paint pipeline, which this
document does not claim to have exhaustively proven impossible for every
future feature), JPEG's own format has no way to represent partial
alpha at all, so no output-encoding choice could preserve it regardless
of which pure-Rust JPEG encoder this workspace picked.

## Design: `render_slide_jpeg_with_theme`, sharing every step with the PNG path

`xenon_core::render::render_slide_jpeg_with_theme(pptx_bytes: &[u8],
part_name: &str, scale_fx: i64) -> Result<Vec<u8>, RenderSlideError>` —
same signature as `render_slide_png_with_theme`, same private
`resolve_slide_render_inputs` helper both functions call (scene
resolution, `GraphicFrame` filtering, `ResolvedColor` -> `Rgba8`
conversion, glyph-run building — every step "up through the point pixels
are finalized," the exact boundary `xenon_raster::render::paint_scene`'s
own doc comment names one layer down). The two functions' own bodies
differ by exactly one line: which `xenon_raster::render::render_scene_
*_with_fills_kinds_strokes_widths_styles_scale_background_gradients_
glyph_runs_and_images` function they call. This is a deliberate
factoring choice, not incidental: a future feature added to the shared
resolve step (a new fill kind, a new stroke style) reaches both output
formats automatically, closing off the exact "two independently-
maintained render functions silently drift apart" risk this workspace's
own `render_slide_png_with_theme` doc comment already warns against for
a *different* kind of fork (a competing "richer" PNG-only entry point,
not a legitimate format sibling).

## CLI wiring: `--format png|jpeg`

`xenon render`'s own `-o OUT`/`--all -o OUTDIR` forms both gain a new
`--format png|jpeg` flag (default `png`, zero behavior change for every
invocation that never passes it) — `xenon_core::render::
render_slide_by_index`/`render_all_slides` both gained a new required
`format: Option<&str>` parameter (parsed via a new `parse_render_format`,
returning `CliRenderError::InvalidFormat` on anything other than `"png"`/
`"jpeg"`/`None`, mapped to exit code 3 — a usage error, same class
`InvalidScale` already occupies). Chosen over inferring format from the
`-o`/`--out` path's own extension: `--all` mode's `-o` names a
*directory*, not a file, so there is no extension to sniff in that mode
at all — an explicit flag is the only design that applies uniformly to
both single-slide and `--all` invocations. `--all` mode's own per-slide
file extension (`slideNNN.png` vs `slideNNN.jpeg`) tracks the selected
format; single-slide mode's `-o` path is always written exactly as
given, unconditionally (the same pre-existing behavior, unchanged — the
path's own extension is cosmetic there, never format-selecting).

## Not adopted this round, explicitly deferred

- **A formal SPEC-05/App K B.10 text amendment** naming JPEG's own pinned
  settings alongside PNG's — this document is the engine-policy record
  until a registry-disciplined spec edit (its own separate process,
  `appendix/appB.tex` + `tools/gen_registry*.py` regeneration) formally
  extends B.10's own LaTeX text; not attempted this round.
- **Golden/frame-hash participation for JPEG output** — App K B.10's own
  "frame hashing inputs (encoded PNG bytes)" line, and this workspace's
  own goldens infrastructure (`UPDATE_GOLDENS=1`, byte-exact comparators)
  are still PNG-only; wiring JPEG output into that same goldens/hashing
  path is a separate, later ticket.
- **Caller-configurable quality/sampling/progressive settings** — every
  setting in the table above is a fixed engine policy constant, not a
  new CLI flag or public parameter; a future ticket could expose one of
  these with its own justification (the same posture `--scale` itself
  needed before it became a real, deliberate caller-facing knob).
- **`xenon-core::examples::render_slide.rs`** — still calls
  `render_slide_png_with_theme` only, unchanged; that example's own
  "richest render entry point" convention (`render_e2e.rs`'s
  `cli_example_calls_the_current_richest_render_entry_point` test) is
  about feature-completeness within one format, not format selection,
  so this addition does not need to touch it.

## Consequences retired / still open

- `xenon render` (and the underlying `xenon-core`/`xenon-raster` library
  surface) can now genuinely produce JPEG output, encoded deterministically
  under fixed, explicit settings, sharing its entire paint pipeline with
  the existing PNG path — RN-INV-1 extended to a second output format for
  the first time since this engine's rendering pipeline existed.
- Still open: every deferred item above, the standing project-wide
  fuzz-tooling blocker (`dep-intake-010` §4, unchanged), and — new to
  this round — a formal spec-text amendment for App K B.10 that this
  document's own engine-policy framing does not itself constitute.
