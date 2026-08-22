# Test_Examples

Manually-curated sample files for ad hoc local testing of the Xenon engine
against real-world and edge-case documents. This is **not** the formal
fixture corpus (see `corpus/00_smoke/` for that — deterministic,
manifest-tracked, license-audited per the D19 testing decision). Most files
here are pulled from existing open-source test suites so provenance and
licensing are already clear; nothing real-world is scraped from arbitrary
content sites. The one exception is `google_slides/`, which is explicitly
labeled **synthetic/fabricated** rather than real-world — see that section
for why.

Xenon's spec (SPEC-03) targets OPC/`.pptx` only. `.key` and legacy `.ppt`
files are included for reference/future use, not because the engine reads
them today — see `docs/decisions/keynote-request.md` for the Keynote scope
decision.

## pptx/ (135 files)

From [python-pptx](https://github.com/scanny/python-pptx) (BSD-3-Clause,
`tests/test_files/`) — small, synthetic, edge-case-focused:
- `python-pptx_minimal.pptx` — smallest valid deck
- `python-pptx_test_slides.pptx` — multi-slide deck
- `python-pptx_missing_rels_item.pptx` — relationship referenced but the
  target part is missing (malformed-input test case)
- `python-pptx_no-core-props.pptx` — missing core document properties
- `python-pptx_no-slides.pptx` — zero-slide deck

From [Apache POI](https://github.com/apache/poi) (Apache-2.0,
`test-data/slideshow/`) — real-world-scale, feature-diverse:
- `poi_SmartArt.pptx` — SmartArt diagram content
- `poi_EmbeddedVideo.pptx` — embedded media
- `poi_bar-chart.pptx` — chart content
- `poi_backgrounds.pptx` — slide/layout/master background variations
- `poi_ArtisticEffectSample.pptx` — image artistic effects (~950 KB)
- `poi_WithMaster.pptx` — explicit slide master relationships

Second batch, added for animation/font/theme/geometry diversity (same
source and license as above). Content claims below were verified by
inspecting the actual XML, not inferred from filenames:
- `poi_keyframes.pptx` — **animations**: 28 slides, all 28 contain real
  `<p:timing>` animation blocks (verified)
- `poi_with_japanese.pptx` — **mixed scripts/fonts**: contains real CJK
  (Japanese) text, references both Latin fonts (Arial, Calibri, Times New
  Roman) and Japanese fonts (MS Gothic, MS Mincho) in the same deck (verified)
- `poi_table-with-different-font-colors.pptx` — table with per-cell font
  color variation
- `poi_table-with-theme.pptx` / `poi_table-with-no-theme.pptx` — contrasting
  pair: same table content, with vs. without theme-linked styling
- `poi_themes.pptx` — multiple themes in one package
- `poi_customGeo.pptx` — `a:custGeom` custom vector geometry (~1 MB; not a
  preset shape — exercises the path-based geometry evaluator, not the
  187-preset table)
- `poi_shapes.pptx` — general shape-type variety
- `poi_smartart-simple.pptx` / `poi_smartart-rotated-text.pptx` — SmartArt
  variants, including rotated text
- `poi_line-chart.pptx`, `poi_pie-chart.pptx`, `poi_radar-chart.pptx`,
  `poi_scatter-chart.pptx`, `poi_chart-picture-bg.pptx` — chart-type
  diversity beyond the existing bar chart
- `poi_picture-transparency.pptx` — image alpha/transparency
- `poi_54542_cropped_bitmap.pptx` — cropped image content
- `poi_layouts.pptx` — slide layout variety
- `poi_highlight-test-case.pptx` — text highlight color runs
- `poi_placeholder-layout-color.pptx` — placeholder/layout color inheritance
- `poi_sample_pptx_grouping_issues.pptx` — nested shape grouping edge cases
- `poi_45545_Comment.pptx` — document comments
- `poi_bug58144-headers-footers-2007.pptx` — slide headers/footers
- `poi_minimal-gradient-fill-issue.pptx` — gradient fill

Apache POI also hosts a `clusterfuzz-testcase-minimized-*.pptx` family (real
fuzzer-discovered inputs, pre-minimized) — not pulled here since hostile/fuzz
corpus curation is tracked separately (see PROGRESS.md's fuzz-sanction
blocker), but they're a good source if that work resumes.

Third batch, added 2026-07-27 (100 files) for scale, structural complexity,
and cross-author diversity — requested explicitly ("very long and complex",
"diverse from one another"). All four sub-sources below have clear
provenance/licensing, same standard as batches one and two. **Unlike the
second POI batch, the feature notes below are inferred from the upstream
file/directory name and issue tracker context, not verified by opening each
file's XML** — flagging this per the project's honesty rules (see
CLAUDE.md); what *was* verified for all 100 is listed under "Verification
performed."

### Apache POI test-data/slideshow/ (Apache-2.0) — 40 more files
The rest of this directory's real-world corpus: decks POI's test suite
harvested from public university/conference/government sites (genuinely
independent authorship and content — good diversity by construction) plus
more POI bug-tracker regression fixtures (each `bug#####`/bare-number name
is a distinct historical parsing bug):
- `poi_KEY02.pptx` (2.3 MB), `poi_ca.ubc.cs.people_~emhill_presentations_
  HowWeRefactor.pptx` (2.0 MB), `poi_at.ecodesign.www_downloads_
  Vertiefungsvortrag_elektronik.pptx` (1.9 MB) — the largest real-world
  decks pulled
- `poi_alterman_security.pptx`, `poi_ae.ac.uaeu.faculty_nafaachbili_
  GeomLec1.pptx`, `poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx`,
  `poi_au.asn.aes.www_conferences_2011_presentations_Fri_20Room4Level4_
  20930_20Maloney.pptx`, `poi_Divino_Revelado.pptx`,
  `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`, `poi_aptia.pptx`,
  `poi_ececapstonespring2012.pptx`, `poi_LIBRE_OFFICE-100610-0.pptx`,
  `poi_2411-Performance_Up.pptx`, `poi_tika-2605.pptx` — further real-world
  authored decks (university lectures, conference talks, nonprofit/gov
  presentations)
- `poi_bug64693.pptx`, `poi_60810.pptx`, `poi_bug62513.pptx`,
  `poi_bug65228.pptx`, `poi_bug60715.pptx`, `poi_bug68703.pptx`,
  `poi_56812.pptx`, `poi_bug62736.pptx`, `poi_bug54570.pptx`,
  `poi_bug65523.pptx`, `poi_51187.pptx`, `poi_bug60499.pptx`,
  `poi_63200.pptx`, `poi_bug65673.pptx` — regression fixtures, each a
  distinct historical parsing bug
- `poi_45541_Header.pptx` / `poi_45541_Footer.pptx` — header/footer pair
- `poi_pptx2svg.pptx` — SVG-rendering test source
- `poi_EmbeddedAudio.pptx` — embedded audio media
- `poi_chart-slide-bg.pptx` / `poi_chart-texture-bg.pptx` — chart background
  variants beyond the existing `chart-picture-bg`
- `poi_sample.pptx`, `poi_SampleShow.pptx`, `poi_present1.pptx`,
  `poi_testPPT.pptx` — generic sample decks
- `poi_missing-blip-fill.pptx` — malformed/missing image reference
  (malformed-input test case)
- `poi_OverlappingRelations.pptx` — relationship-graph edge case

### LibreOffice core sd/qa/unit/data/pptx/ (MPL-2.0) — 33 files
LibreOffice's own PowerPoint-import regression suite — `tdf#####` names
each cite a specific Bugzilla/Tdf issue, so distinct filenames mean distinct
import bugs/features by construction:
- `lo_sd_accent-color.pptx` (1.1 MB) — the single largest file in the whole
  Test_Examples corpus
- `lo_sd_tdf106638.pptx`, `lo_sd_tdf89927.pptx`, `lo_sd_tdf169781.pptx`,
  `lo_sd_tdf120573.pptx`, `lo_sd_tdf160591.pptx`, `lo_sd_tdf134174.pptx`,
  `lo_sd_tdf123684.pptx`, `lo_sd_tdf125551.pptx`, `lo_sd_tdf134210.pptx`,
  `lo_sd_tdf114848.pptx` — large individual regression fixtures (100 KB–450 KB)
- `lo_sd_tdf148478_transitionMusic.pptx` — slide-transition audio
- `lo_sd_activex_picture.pptx` / `lo_sd_activex_fontproperties.pptx` —
  embedded ActiveX form controls
- `lo_sd_n821567.pptx`, `lo_sd_mirrored-graphic.pptx`,
  `lo_sd_greysscale-graphic.pptx` — image transform/effect variants
- `lo_sd_cshapes.pptx` — custom-shape variety
- `lo_sd_altdescription.pptx` — accessibility alt-text
- `lo_sd_slide-sections.pptx` / `lo_sd_slide-section-test.pptx` —
  slide-section grouping
- `lo_sd_multiplelayoutfooter.pptx` — footer/layout inheritance
- `lo_sd_control_background_color.pptx` — form-control styling
- `lo_sd_crop-to-shape.pptx` — image cropped to custom geometry
- `lo_sd_narration.pptx` — recorded narration audio
- `lo_sd_smartart-linear-rule-vert.pptx` / `lo_sd_smartart-org-chart2.pptx`
  — SmartArt layout variants beyond the existing POI SmartArt samples
- `lo_sd_bnc862510_5.pptx` — real-world bug-report attachment
- `lo_sd_table-list.pptx` / `lo_sd_tablescale.pptx` — table content/scaling
- `lo_sd_group.pptx` — shape grouping
- `lo_sd_shape-soft-edges.pptx` — soft-edge shape effect
- `lo_sd_customxml.pptx` — custom XML parts

### LibreOffice core oox/qa/unit/data/ (MPL-2.0) — 20 files
LibreOffice's lower-level OOXML filter unit-test fixtures — smaller,
single-feature-isolating files:
- `lo_oox_Scene3d_cropped_image.pptx`, `lo_oox_Scene3d_material_
  wireframe.pptx`, `lo_oox_Scene3d_pureImage.pptx` — 3D scene/camera/
  material rendering properties
- `lo_oox_ThemeShapesReference.pptx` / `lo_oox_chart-theme-override.pptx` —
  theme inheritance (shapes / chart)
- `lo_oox_camera-rotation-revolution-nonwps.pptx` — 3D camera rotation
- `lo_oox_connectorConnection.pptx` / `lo_oox_curvedConnectors.pptx` —
  connector shape variants
- `lo_oox_gradient-multistep-transparency.pptx` — multi-stop gradient with
  transparency
- `lo_oox_graphic-stroke.pptx` — vector stroke styling
- `lo_oox_import-mce.pptx` — Markup Compatibility and Extensibility (MCE)
  fallback content
- `lo_oox_preset-adjust-value.pptx` — preset-geometry adjustment handles
- `lo_oox_shape-text-adjust-left.pptx` — text-box autofit/alignment
- `lo_oox_smartart-groupshape.pptx` — SmartArt-as-group-shape
- `lo_oox_table-shadow.pptx` — table shadow effect
- `lo_oox_tdf125085_WordArtFontTheme.pptx` /
  `lo_oox_tdf139618_WordArtBitmapFill.pptx` — WordArt theme/bitmap-fill
- `lo_oox_tdf144742_funnel.pptx` — funnel preset shape
- `lo_oox_tdf151008_eaVertAnchor.pptx` — East-Asian vertical text anchoring
- `lo_oox_testTdf157019_objPlaceholderCustomShape.pptx` — placeholder with
  custom geometry

### Open-Xml-PowerTools TestFiles/ (MIT, Microsoft/OfficeDev) — 7 files
Sample decks used to test Microsoft's own OOXML manipulation library —
large, realistic multi-feature decks:
- `oxpt_PB001-Input2.pptx` (2.7 MB), `oxpt_Presentation.pptx` (1.1 MB),
  `oxpt_PB001-Input1.pptx` (928 KB) — "Presentation Builder" inputs, large
  multi-slide real decks
- `oxpt_PB001-Input3.pptx` — smaller companion builder input
- `oxpt_PP006-Videos.pptx` — embedded video content
- `oxpt_CU019-Chart-Embedded-Xlsx-41.pptx` — chart with embedded Excel data
  source
- `oxpt_CU018-Chart-Cached-Data-41.pptx` — chart with cached (no embedded
  workbook) data

## google_slides/ (100 files, synthetic)

There is no bulk real-world source for this the way there was for `pptx/`:
Google Slides has no native downloadable file format at all (see "Not
included" below), and unlike Apache POI / LibreOffice there is no open
engineering test-suite that harvests real Google-Slides-authored decks under
a clear license. Scraping arbitrary public Google Slides links would mean
storing other people's copyrighted work without a redistribution license —
against the sourcing principle this whole directory follows.

So, when asked for 100 more here, these 100 files were **fabricated**
instead: `tools/gen_synthetic_pptx.ps1` generates valid OOXML `.pptx`
packages from scratch (hand-written XML + `System.IO.Compression`, the same
technique as `tools/build_smoke_fixtures.ps1`), across 10 structural
profiles x 10 size/theme variants = 100 genuinely distinct files:
`minimal_outline`, `text_heavy`, `shape_gallery`, `table_heavy`,
`nested_groups`, `long_outline` (the size-diversity family — 50 to 275
slides), `multi_layout` (2 slide layouts, alternating per slide),
`mixed_alignment`, `colorful_theme` (theme-linked `schemeClr` fills), and
`connector_lines` (`p:cxnSp` shapes). Each of the 10 variants within a
profile scales slide count and a deterministic HSL-derived theme palette, so
no two files are structurally identical. **These are not real Google Slides
exports** — nothing here was authored in or exported from Google Slides;
the name reflects the request that prompted them, not the provenance.

**Verification performed:** every file's internal XML parts were checked
well-formed at generation time (DTD-prohibited `XmlReader`, matching
`build_smoke_fixtures.ps1`'s check). More importantly, all 100 were then
opened with Xenon's own `xenon_model::package::Package::open` (see
`crates/xenon-model/examples/validate_pptx.rs`,
`cargo run -p xenon-model --example validate_pptx -- Test_Examples/google_slides`) —
**100/100 opened successfully with 0 diagnostics.** This is a real,
in-repo-executed check per the project's honesty rules, not a claim about
correctness beyond what the engine currently validates (P0 lift subset;
`cxnSp`/`graphicFrame` typing is still on the model's own W4 backlog, so
those elements land in the UnknownBag capture path rather than being
semantically typed yet — see `docs/PROGRESS.md`).

## keynote/ (3 files — see note on scaling this up, below)

From [psobot/keynote-parser](https://github.com/psobot/keynote-parser) (MIT,
`tests/data/`) — modern single-file (zip-container) `.key` format:
- `simple-oneslide.key` — minimal single-slide deck
- `table.key` — table content
- `unicode-asset-filename.key` — non-ASCII asset filename edge case

**On adding 100 more of these:** investigated rather than skipped outright.
`keynote-parser` is a real IWA (protobuf-over-Snappy-framed-chunks) codec,
installable (`pip install keynote-parser`), and it can decode a `.key`'s
internal archives to YAML. Decoding `Index/Document.iwa` from
`simple-oneslide.key` shows why bulk fabrication isn't responsible here: the
document is a graph of cross-referenced numeric object identifiers
(`KN.DocumentArchive` -> `KN.ShowArchive` -> a `slideTree` of
`KN.SlideNodeArchive` entries, each referencing further objects across
*other* `Index/MasterSlide-*.iwa` files) using an undocumented,
reverse-engineered schema — `keynote-parser`'s own scope is text
find/replace within an existing archive, not authoring new slide/shape
graphs. Hand-editing those cross-references to add slides or shapes risks
producing files that decode via this one hobbyist codec but aren't valid
Keynote documents — and unlike the `google_slides/` case, there is no
Xenon-side check possible either (SPEC-03 explicitly rejects non-OPC input;
Keynote is out of spec, kept here only for reference). Given that, these 3
remain the complete set added — genuinely scaling this to 100 diverse, long,
complex files was judged not safely achievable this way.

## legacy_ppt/ (1 file)

From Apache POI `test-data/slideshow/` (Apache-2.0):
- `poi_legacy_binary_sample.ppt` — legacy binary (OLE2/CFB) PowerPoint 97-2003
  format. Out of Xenon's spec scope entirely (not OOXML/OPC); kept only as a
  reference/contrast sample.

## Verification performed

Every file's byte size was checked against the source repository's recorded
size at download time (exact match, all 15 files). Every `.pptx`/`.key` file
was confirmed to start with the zip local-file-header magic (`50 4B 03 04`);
the `.ppt` file was confirmed to start with the OLE2 compound-file magic
(`D0 CF 11 E0`). No content-level (schema/PowerPoint-open) validation was
done — these are downloaded as-is from upstream test suites.

**Third batch (the 100 files above):** each file's byte size was checked
against the source repository's GitHub API-recorded size at download time —
exact match, all 100. Every file was confirmed to start with the zip
local-file-header magic (`50 4B 03 04`). As with the rest of this directory,
no schema-level or PowerPoint-open validation was performed. Licenses were
confirmed directly from each source repo at pull time: Apache POI
(`LICENSE`, Apache-2.0), LibreOffice core (`COPYING.MPL` / `COPYING.LGPL`,
dual MPL-2.0/LGPLv3+ — pulled here under MPL-2.0), Open-Xml-PowerTools
(`LICENSE`, MIT). The POI `clusterfuzz-testcase-minimized-*` and `crash-*`
files were deliberately excluded from this batch too, for the same
fuzz-corpus-is-separate reason as the first two batches.

## Not included

**A real Google Slides export.** Google Slides has no distinct downloadable
native file format — its own export menu only produces `.pptx`, `.odp`, or
`.pdf`. Fetching a live Google-Slides-exported `.pptx` would require signing
into a Google account in-browser, which wasn't done (no credentials entered,
per policy). The `google_slides/` folder above is a fabricated stand-in, not
this. If you want a real one, export a deck yourself via Google Slides'
File > Download > Microsoft PowerPoint (.pptx) and drop it in `pptx/` — it's
a good real-world interop case since Google's exporter has its own OOXML
quirks, which nothing fabricated can substitute for.
