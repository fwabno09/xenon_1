# Media intake 005 — WMF (Windows Metafile) real vector decode, narrow subset

Date: 2026-08-19. Process: the media-asset analogue of
`docs/dependency-intake.md`, same as `media-intake-001`/`002`/`004` —
governing spec **`specs/spec17.tex`** (SPEC-17), **MEDIA-REQ-1**'s
asset-class policy table (the "EMF/WMF/EMF+ (metafiles)" row: "not
interpreted; placeholder"), **MEDIA-REQ-3**'s poster-honesty hatch (already
shipped — `crates/xenon-raster/src/placeholder.rs`), and **MEDIA-REQ-5**'s
"subset-rasterization of the actual metafile record stream" (this
document's own trigger: MEDIA-REQ-5 is explicitly the follow-up
`placeholder.rs`'s own module doc comment named as "a separate, much
larger, security-reviewed undertaking this module makes zero progress
toward").

## Trigger and corpus survey

A downstream request root-caused `Test_Examples/pptx/
poi_alterman_security.pptx` slide 1's 31.389% pixel diff against a real
PowerPoint 16.0 COM export to a WMF-backed placeholder. **That root cause
does not hold up on direct inspection, and is corrected here rather than
carried forward uncritically:**

- `ppt/media/image5.wmf` (the real "FPKIPA" logo `file` identifies — Aldus
  Placeable header, bbox `(-1421,-1090)-(1426,1094)`, dpi 576) is referenced
  **only from `ppt/slides/slide16.xml.rels`**, not slide 1. `slide1.xml`
  itself contains exactly two text placeholders (`ctrTitle`/`subTitle`), no
  `p:pic`/`p:graphicFrame` at all.
- The FPKIPA logo that **does** visibly appear in slide 1's own real-
  PowerPoint export comes from two `p:graphicFrame`/OLE objects authored on
  `slideLayout1.xml` (inherited into slide 1), each an
  `mc:AlternateContent` with an `mc:Fallback` branch containing a plain
  `p:pic`/`a:blip` pointing at **`image1.png`/`image2.png`** — real PNGs,
  nothing to do with WMF at all.
- A dedicated read-only investigation (this session, `Explore` agent
  transcript) confirmed Xenon's current model/render pipeline does not
  parse `mc:AlternateContent`/`mc:Fallback` anywhere (`grep -rln
  "AlternateContent|mc:Fallback|mc:Choice" crates/**/*.rs` — zero hits),
  and `mine_ole_spid` (`crates/xenon-model/src/lift.rs`) only inspects
  direct children, so a `p:oleObj` nested inside `mc:Choice`/`mc:Fallback`
  is invisible to the model regardless. The layout's own two `p:pic`
  fallback branches are separately unreachable because `resolve_slide_
  images`/`collect_images` never look inside a `GraphicFrame` node at all
  (`ShapeNode::GraphicFrame(_) => {}`), and the layout's own graphicFrames
  are only ever routed through `resolve_inherited_background_shapes`'s
  OLE-placeholder path, which needs `ole_spid` mined first — which the
  `mc:Fallback` nesting already defeats.
  **Conclusion**: the real gap behind this fixture's own slide-1 diff is
  layout-level `mc:AlternateContent`/OLE-preview-image inheritance, a
  materially different and larger feature than a WMF decoder. Confirmed
  directly by rendering slide 1 before/after this round's own WMF decoder
  landed: **byte-identical, 0.000pp change** (see "Corpus result" below) —
  the predicted, honest outcome, not a surprise.

**Corpus-wide survey** (`Test_Examples/pptx/`, 135 files; one,
`poi_Divino_Revelado.pptx`, is not a valid zip and is excluded from every
count below):

| | count |
|---|---|
| Fixtures with `.wmf` media parts | 13 |
| Fixtures with `.emf` media parts | 7 |
| Fixtures with both | 0 |
| Of the 13 WMF fixtures, with real-PowerPoint slide-1 ground truth available | 12 (`poi_bug62513` has no captured export) |
| Of the 7 EMF fixtures, with ground truth | 7 |

**The load-bearing finding, from directly walking each WMF reference's own
XML ancestry (not assumed from record counts)**: every single WMF
reference in this corpus is one of exactly two shapes —

1. **A plain, direct `p:pic` in a slide's own `spTree`** (4 references,
   3 fixtures: `poi_aascu.org_hbcu_leadershipsummit_cooper_` slide 11,
   `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1` slide 10,
   `poi_alterman_security` slide 16, `poi_customGeo` slide 28) — reachable
   today by `xenon_raster::render`'s existing `decode_paintable_image`
   dispatch chain, **but none of these four is on slide 1**, so none has
   captured ground truth to measure a numeric diff against.
2. **Wrapped in `mc:AlternateContent`/`mc:Fallback`** — either a
   `p:controls` ActiveX-control preview (`lo_sd_activex_fontproperties`,
   `lo_sd_activex_picture`, `lo_sd_control_background_color` — not even
   inside `spTree`, a structurally different, wholly unmodeled document
   region) or an OLE-object `p:graphicFrame` fallback picture
   (`poi_bug62513`, `poi_bug64693`, `poi_tika-2605`). **All nine of these
   fixtures' WMF references are currently unreachable** by any code path
   regardless of what this round's decoder does — the same `mc:Fallback`
   gap the `poi_alterman_security` correction above already names, now
   confirmed corpus-wide, not just for one fixture.

**Of the four slide-1-relevant fixtures this ticket's own brief asked
about** (which WMF/EMF-bearing fixtures currently show a hatch placeholder
on slide 1 with ground truth to measure): `lo_sd_activex_fontproperties`,
`lo_sd_activex_picture`, `lo_sd_control_background_color`, and
`poi_bug64693` all reference a `.wmf` from slide 1's own rels — **and all
four are in the `mc:AlternateContent`-gated set above**, unreachable
regardless of this decoder. This is disclosed plainly, not minimized: **no
fixture in this corpus's own slide-1 ground-truth set changes pixel diff
as a result of this round's work.** The "Corpus result" section below
reports the real, measured (null) numbers rather than omitting them.

This is exactly the outcome the ticket's own brief flagged as legitimate
("it is a fully legitimate outcome to ... conclude the narrow slice doesn't
move the needle and say so with real numbers"). What follows is why the
decoder was still built (real, verifiable value on the four reachable
non-slide-1 fixtures, plus latent value the moment the `mc:AlternateContent`
gap is closed by a future round), scoped tightly enough that the
opportunity cost of building it was small.

## Decision

**Accepted: promote WMF (only) from MEDIA-REQ-1's "not decoded" to
"decoded", for a narrow, explicitly disclosed record-opcode subset —
`crates/xenon-raster/src/wmf.rs`, `decode_wmf`.**

**EMF is explicitly not attempted** — `crate::placeholder::MetafileKind::
Emf` stays entirely on the hatch placeholder. EMF is a GDI+-layered format
with its own, much larger record space (region objects, native EMF+
records embedded in comment records, a materially different binary
structure from GDI16-era WMF) — genuinely a separate, larger undertaking,
matching the ticket's own explicit scope line.

### Dependency-vs-hand-rolled audit (ARCH-REQ-9)

Checked crates.io before writing a byte parser by hand, per this ticket's
own instruction. Two existing crates matched:

| crate | license | repo | published | downloads | size |
|---|---|---|---|---|---|
| `wmf-core` 0.1.1 | MIT | `mythrnr/wmf-rs` | 2026-08-03 (16 days before this decision) | 1,552 | 15,829 LOC / 202 files, pulls in SVG-conversion machinery |
| `emfsdk` 0.2.0 | MIT OR Apache-2.0 | `KaiserY/emfsdk` | 2026-07-20 | 3,913 | 45,242 LOC, bundles EMF **and** EMF+ support, optional `image`/`fontdb`/`ttf-parser` render features |

Both are license-compatible (MIT and MIT/Apache-2.0 are both
Apache-2.0-compatible per this project's own D3/D14 posture). **Neither is
adopted.** Reasoning, weighed explicitly rather than defaulting to "no new
deps":

- **Maturity**: both were published within the three weeks before this
  decision, with version numbers (`0.1.1`, `0.2.0`) and download counts
  that reflect a brand-new project, not an established, battle-tested
  parser this workspace could lean on the way `png`/`zune-jpeg` are
  leaned on. "Well-maintained" (this ticket's own bar) cannot yet be
  honestly claimed for either.
- **Footprint mismatch**: `wmf-core` bundles an SVG-conversion pipeline
  this workspace has no use for (it wants raster `ImagePaint` bytes, not
  SVG markup) at 15.8K LOC for what this round's own narrow scope needs a
  few hundred lines to cover; `emfsdk` bundles full EMF **and** EMF+
  support this ticket explicitly puts out of scope, plus optional
  `image`/`fontdb`/`ttf-parser` dependencies this workspace would need to
  audit even to leave unused (`default-features` discipline, the same
  `zune-jpeg`-style feature-pin diligence `dep-intake-008` already
  established, would need its own full pass here).
  Auditing, pinning, and carrying either dependency's much larger surface
  to get a few hundred lines' worth of actually-used functionality is a
  worse trade than writing those few hundred lines directly, especially
  given this workspace's own standing "no invented dependencies without a
  written audit note" posture and its established preference (`media-
  intake-004`'s own precedent) for a from-scratch decoder whenever a
  format is "tractable to implement directly."
- **Format tractability, checked directly (not assumed)**: this decision's
  own corpus opcode histogram (below) confirms WMF's real-world record
  space, restricted to the subset that actually matters for solid-color
  vector content, is small, unambiguous, and — critically — its exact
  on-wire parameter *order* for several records (`META_SETWINDOWORG`,
  `META_MOVETO`/`META_LINETO`, `META_RECTANGLE`/`META_ELLIPSE`) was
  independently verified against the published `[MS-WMF]` specification
  pages (`learn.microsoft.com/en-us/openspecs/windows_protocols/ms-wmf/
  ...`) during this round, not merely recalled — the same "well-documented,
  no meaningful implementation ambiguity" bar `media-intake-004` set for
  GIF's LZW.

**Result: hand-rolled, `crates/xenon-raster/src/wmf.rs`, zero new
`Cargo.toml` lines** — same posture as `media-intake-004`'s own GIF
decoder, no companion `dep-intake-*` document needed.

### MEDIA-REQ-4's five-point checklist, honestly scored

| # | Requirement | This round |
|---|---|---|
| (a) | Pure-Rust, `forbid(unsafe)` transitively | **Satisfied**: `crate::wmf` contains zero `unsafe` blocks (the crate itself is `#![forbid(unsafe_code)]`) and adds zero new dependencies — the parsing/state-machine code is entirely hand-rolled; the actual rasterization calls into `tiny-skia`, already this crate's own pinned, zero-`unsafe`-in-the-compiled-artifact raster backend (`dep-intake-003-raster.md`), not a new surface. |
| (b) | SPEC-14 fuzz-target review with sanitizer coverage | **Not run**, the same standing project-wide libFuzzer-sanction blocker every prior media-intake round records. Discharged the same interim way as before: [`tests::bails_on_a_text_record_rather_than_rendering_a_partial_canvas`], [`tests::bails_on_a_hatched_brush_style_rather_than_guessing`], [`tests::rejects_empty_and_truncated_input`] exercise the fail-closed paths directly; every field read in `decode_wmf` goes through the bounds-checked `WmfCursor` (`.get()`-based, no unchecked indexing, no unwrap on attacker-controlled data) so a truncated/hostile file can only ever produce an early `None`, never an out-of-bounds read or panic. |
| (c) | Licensing review (D3/D14) | **Satisfied, no new crate**: the MS-WMF format specification itself (`[MS-WMF]`, a public Microsoft Open Specification) carries no restriction on independent implementations; this workspace already treats implementing a published spec directly as the norm (`media-intake-004`'s own GIF precedent, LZW). |
| (d) | Determinism review (bit-stable output, no drift) | **Satisfied**: no `HashMap`/`HashSet` iteration order anywhere in the module (the GDI object table is a plain `Vec`), no time/env/RNG, no SIMD/platform-conditional code. The one output-affecting integer rounding decision (canvas pixel dimensions from a possibly-negative `window_ext`) goes through [`round_ratio`], a sign-normalizing wrapper around `xenon_layout::math::round_emu` — ARCH-REQ-18's single rounding site, not a second ad hoc rounding rule. Per-vertex geometry is plain `f64`-then-`f32` affine evaluation at the already-established `tiny-skia` call boundary (pinned `=0.12.0`, `default-features = false, features = ["std"]`, no `simd`) — the same foundation the Hundred-thirty-fifth run's own subpixel-stroke work already proved deterministic for this exact crate, not a new invariant this module introduces. [`tests::decoding_the_same_bytes_three_times_is_byte_identical`] pins it directly; the whole-corpus determinism proof below (three full renders, sha256 per file) pins it at the fixture level. |
| (e) | Resource ceilings | **Satisfied**: [`MAX_CANVAS_SIDE`] bounds the one allocation this module ever makes regardless of a metafile's own declared logical extent (512px when this round landed; raised to 960px — 3.5 MiB, under a quarter of the sibling EMF decoder's own long-standing 2048 — once a real fixture turned out to be a whole-slide `p:oleObj` frame that 512 could resolve only half of, see that constant's own doc comment for the measurement); every record-length field (`rdSize`) is validated against the actual remaining byte count before any read, so a hostile `rdSize` can only shrink the readable window, never grow it past the real buffer; point-list records (`META_POLYGON`/`META_POLYLINE`/`META_POLYPOLYGON`) allocate proportional to their own declared point count, which is itself bounded by the same per-record byte-length check (a metafile cannot declare more points than its own record has bytes for). No cross-shape/per-deck decoded-bytes budget, unchanged gap from every prior media-intake round. |

## Design: `decode_wmf`, `crates/xenon-raster/src/wmf.rs`

Full account (opcode allowlist table, coordinate-mapping formula, the
palette-relative-`COLORREF` bail, the GDI object-table "smallest free
index" semantics) is in the module's own doc comment — summarized here for
the promotion record, plus the corpus calibration evidence that shaped it:

**All-or-nothing contract**: `decode_wmf` either fully understands every
record in a file (header through `META_EOF`) and returns a complete raster,
or returns `None` the instant it meets anything outside its allowlist —
**never a partial canvas**. This is a direct, load-bearing answer to the
ticket's own "never partially render then crash or silently produce
garbage" instruction, taken further than strictly required (a crash-free
partial render was explicitly allowed by the ticket's wording) because a
confidently-wrong partial vector rendering is exactly the "worse than the
honest hatch placeholder" failure mode the ticket separately warns about,
and this module has no way to know, mid-file, whether a record type it
cannot interpret was purely decorative or load-bearing for everything
already drawn.

**Corpus opcode calibration** (a byte-level opcode histogram over all 13
WMF fixtures' `.wmf` parts, run before committing to scope, per the
ticket's own "search the corpus yourself... before committing to scope"
instruction): the modal record types corpus-wide are `META_SELECTOBJECT`
(3,793), `META_SETBKMODE` (1,333, text-only, safely irrelevant to this
module's scope), `META_ESCAPE` (1,043), `META_SETTEXTCOLOR`/`META_
SETTEXTALIGN`/`META_MOVETO` (text-adjacent or shared), `META_
CREATEBRUSHINDIRECT` (581), `META_EXTTEXTOUT` (474, text — bails),
`META_POLYGON` (401), `META_PATBLT` (353, **not implemented** this round —
see "Not adopted"), `META_RECTANGLE` (318). Three fixtures
(`poi_45541_Footer`/`Header`, `poi_45545_Comment`, all sharing one
identical 38,520-byte `image2.wmf`) are ~3,130-record files dominated by
`META_EXTTEXTOUT`/font selection — a scanned-document-style text render
this module correctly bails on at the first text record, same posture as
every other unsupported-record case. `poi_tika-2605`'s 211KB `image7.wmf`
is a single `META_BITBLT` wrapped in five records total — bails
immediately, correctly.

**The clean, real-world validation case**: `poi_customGeo/ppt/media/
image6.wmf` (93 records: `META_SETWINDOWORG`/`EXT` once at the top, then a
sequence of `META_CREATEBRUSHINDIRECT`(solid)/`META_CREATEPENINDIRECT`
(solid or `PS_NULL`)/`META_SELECTOBJECT`/`META_SETPOLYFILLMODE`/`META_
POLYGON`, ending `META_DELETEOBJECT`s and `META_EOF`) decodes **fully**
under this module's own allowlist — the negative-`window_ext.y`
cross-check that grounded the coordinate-mapping formula (module doc
comment) is this exact file's own real bytes, not a synthetic example:
`window_org = (-71, 981)`, `window_ext = (871, -1004)` reproduces the
file's own Aldus Placeable Header bounding box `(-71,-23)-(800,981)`
exactly on both axes once the standard GDI affine formula is applied with
no special-casing for the negative sign. `poi_alterman_security`'s own
`image5.wmf` (the FPKIPA logo) was traced record-by-record too, as the
ticket's own flagship example — it does **not** fully decode under this
scope (it bails at record #10, an opcode `0x00F7` outside this module's
allowlist, before any polygon is ever drawn), disclosed plainly rather
than claimed as a win: even had its slide-16 placement been slide-1-
reachable, this specific real file would still fall through to the hatch
placeholder.

**Scope line, and why each addition earns its place**: the ticket's own
suggested subset (`META_HEADER`, `POLYGON`/`POLYLINE`/`POLYPOLYGON`,
`RECTANGLE`, `ELLIPSE`, solid brush/pen `CREATE*INDIRECT`/`SELECTOBJECT`,
`MOVETO`/`LINETO`) does not, by itself, get past a real file's own
boilerplate — every real fixture calls `META_SETWINDOWORG`/`META_
SETWINDOWEXT` before drawing anything (without which there is no
coordinate system to interpret at all) and most call `META_SAVEDC`/`META_
RESTOREDC` and `META_SETPOLYFILLMODE` around their drawing. `META_ESCAPE`
(1,043 occurrences corpus-wide, some files call it repeatedly before any
drawing) is added as an unconditional no-op, not a guess: MS-WMF's own
documented behavior for an escape function the playback device does not
recognize is to ignore it, so skipping its bytes is literally what a real
Windows GDI player already does. `META_SETMAPMODE`/`META_SETROP2` are
added narrowly (the latter bails on anything but `R2_COPYPEN`, GDI's own
default) because real files call them even when their effect is
irrelevant to solid-fill content. **`META_PATBLT` was deliberately left
out despite being the fourth-most-common opcode corpus-wide (353
occurrences)**: it is heavily used only by the ActiveX-control fixtures
(`lo_sd_activex_*`), which are unreachable regardless (the `p:controls`
gap above) — implementing it would not move any measurable number this
round, and is left as a disclosed, real follow-up rather than added
speculatively.

## Wire it in

`crates/xenon-raster/src/render.rs`'s `decode_paintable_image` dispatch is
extended from `decode_png(...).or_else(decode_jpeg).or_else(decode_gif)
.or_else(sniff_metafile)` to `... .or_else(decode_gif).or_else(crate::wmf
::decode_wmf).or_else(sniff_metafile)` — WMF slotted as a fourth real-
decode attempt, after GIF and before the metafile-hatch fallback, exactly
matching the ticket's own instruction ("your real decoder should be tried
FIRST, falling through to the existing placeholder only when your decoder
itself declines"). `decode_wmf`'s successful output flows through the same
`crop`/`grayscale` post-processing the three raster decoders already get
(a real decode, not the synthetic hatch, which stays uncropped per its own
existing doc comment). `crate::placeholder::sniff_metafile`/
`metafile_placeholder` are otherwise untouched — still the correct
fallback for EMF (always) and for any WMF `decode_wmf` declines.

## Corpus result: before/after, every WMF/EMF-bearing fixture with ground truth

Measured with `target/release/xenon.exe render <file> --slide 1 --scale
1.0`, compared against the real-PowerPoint-16.0 slide-1 PNG exports at
`scratchpad/sweep_r6/ppt_png/<stem>.png` (Python + PIL + numpy, the
established methodology), before = master `b7a5b93`, after = this
decoder's own commit. Metric: % pixels with max-channel diff > 20, and
mean absolute channel diff, whole-canvas.

| fixture | before % (>20) | after % (>20) | before mean | after mean |
|---|---|---|---|---|
| `lo_sd_activex_fontproperties` | 0.792 | 0.792 | 1.263 | 1.263 |
| `lo_sd_activex_picture` | 7.893 | 7.893 | 14.212 | 14.212 |
| `lo_sd_control_background_color` | 24.741 | 24.741 | 36.773 | 36.773 |
| `poi_45541_Footer` | 12.959 | 12.959 | 14.987 | 14.987 |
| `poi_45541_Header` | 12.955 | 12.955 | 14.972 | 14.972 |
| `poi_45545_Comment` | 12.955 | 12.955 | 14.972 | 14.972 |
| `poi_aascu.org_hbcu_leadershipsummit_cooper_` | 4.838 | 4.838 | 5.858 | 5.858 |
| `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1` | 34.674 | 34.674 | 18.309 | 18.309 |
| `poi_alterman_security` | 31.389 | 31.389 | 30.645 | 30.645 |
| `poi_bug64693` | 60.398 | 60.398 | 96.597 | 96.597 |
| `poi_customGeo` | 6.014 | 6.014 | 6.428 | 6.428 |
| `poi_tika-2605` | 0.052 | 0.052 | 0.285 | 0.285 |
| `lo_oox_graphic-stroke` (EMF) | 26.919 | 26.919 | 21.851 | 21.851 |
| `lo_sd_tablescale` (EMF) | 0.135 | 0.135 | 0.122 | 0.122 |
| `poi_KEY02` (EMF) | 5.812 | 5.812 | 5.192 | 5.192 |
| `poi_aascu.org_workarea_downloadasset.aspx_id=5864` (EMF) | 12.630 | 12.630 | 17.386 | 17.386 |
| `poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik` (EMF) | 5.897 | 5.897 | 10.272 | 10.272 |
| `poi_bug54570` (EMF) | 48.673 | 48.673 | 26.299 | 26.299 |
| `poi_bug65228` (EMF) | 1.273 | 1.273 | 2.285 | 2.285 |

**Every row is byte-for-byte 0.000pp / 0.000 change**, confirmed two ways,
not just predicted: (1) the "after" numbers above were measured against
this round's own final `xenon.exe` release build; (2) "before" was
independently reproduced *in this same worktree* by reverting `crates/
xenon-raster/src/render.rs`'s one-line dispatch addition via a saved patch
(`git apply -R`, then `git apply` to restore — the shared-worktree-safe
"use patch files, not `git stash`" discipline this repo's own working
notes require), rebuilding, and re-measuring — identical to the last
decimal place on every fixture. `poi_alterman_security`'s own 31.389%
matches the starting ticket's own independently-obtained number exactly,
a real cross-check that this round's own measurement methodology agrees
with the one that kicked off the investigation. The `poi_customGeo`
before/after story is reproduced the same way, visually, in the next
section.

**Non-slide-1 real-content evidence** (no captured ground truth exists for
these slide numbers, so this is visual/structural confirmation, not a
pixel-diff percentage): `poi_customGeo` slide 28 before/after, using the
same revert/restore/rebuild pair as the corpus table above, with the
*full* theme-aware render path (`render_slide_png_with_theme`, the exact
function `crates/xenon-core/examples/render_slide.rs` — this crate's own
documented "current richest render entry point" the CLI itself calls;
not `render_slide_png`, a *different*, simpler test-only helper this
round's own first test draft used by mistake, which paints every shape as
an unconditional black outline box with no fills or images at all and so
cannot distinguish this question — caught and fixed during this round's
own test development, not shipped): **before** (reverted), the picture's
own painted region contains **exactly 2 distinct non-background colors**,
confirmed to be the hatch placeholder's own fixed amber/gray pair; **after**
(restored), it contains **501 distinct colors**, non-collinear with that
two-color pair (grays spanning black to white, plus genuine blues) —
`crate::wmf::decode_wmf`'s own real polygon fills, not a resampled
placeholder. `crates/xenon-core/tests/render_e2e.rs`'s own
`real_world_poi_customgeo_slide28_wmf_picture_paints_real_vector_content_
not_the_hatch_placeholder` pins this structurally (>=8 distinct colors
whose distance from the hatch's own two-point line segment in RGB space
exceeds 30 — a resampled/antialiased hatch can only ever produce colors
*on* that segment, a convex combination of two points, so this
distinguishes real content from a blended placeholder without needing to
predict any single exact post-resample RGB value).

## Not adopted this round, explicitly deferred

- **`META_PATBLT`** — the single highest-value follow-up by occurrence
  count (353 corpus-wide), left out because its only real corpus users are
  currently unreachable regardless (see "Scope line" above); revisit
  once/if the `p:controls`/`mc:AlternateContent` gap closes.
- **`mc:AlternateContent`/`mc:Fallback` parsing, `p:controls` (ActiveX)
  modeling, layout-level OLE-graphicFrame picture inheritance** — the real
  gap behind 9 of this corpus's own 13 WMF fixtures (and behind the
  ticket's own flagship `poi_alterman_security` claim). Materially larger
  than this ticket; a legitimate, separate follow-up this document
  surfaces but does not attempt.
- Text (`META_TEXTOUT`/`META_EXTTEXTOUT`), embedded raster content
  (`META_DIBBITBLT`/`META_STRETCHDIB`/`META_BITBLT`/siblings), clipping,
  dashed/dotted pens, hatch/pattern brushes, arcs/pies/chords/round-rects,
  the palette family, viewport records — all explicitly out of scope, all
  bail correctly rather than approximate. See the module doc comment for
  the complete list.
- **EMF** — not attempted at all, per the ticket's own explicit scope
  line; `crate::placeholder`'s hatch remains its only posture.
- Content-type/extension-vs-bytes mismatch diagnostics — same
  unchanged gap every prior media-intake round records.
- `a:blip@r:link` (externally-linked media) — never fetched, unchanged,
  MEDIA-REQ-6's own already-settled posture.

## Consequences retired / still open

- WMF joins PNG/JPEG/GIF as a genuinely decodable format for the specific,
  disclosed record-opcode subset above — real, verified progress on the
  four corpus fixtures whose WMF reference is a plain, unwrapped `p:pic`
  (none of which happen to be reachable in this round's own ground-truth
  measurement set, honestly reported as a null result there).
- The `poi_alterman_security` root-cause claim this ticket started from is
  corrected on the record: its slide-1 diff is a layout/OLE-inheritance
  gap, not a WMF-decode gap — confirmed both by direct XML ancestry
  tracing and by measuring its own before/after slide-1 render
  (byte-identical).
- Still open: every deferred item above, the standing project-wide
  fuzz-tooling blocker, and the per-deck decoded-bytes budget gap every
  prior media-intake round already shares.
