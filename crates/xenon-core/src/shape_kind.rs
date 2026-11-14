//! App K B.9's 187-preset table, this slice's still-tiny opening corner:
//! which `p:spPr/a:prstGeom@prst` a shape declares, mapped to the
//! [`xenon_raster::scene::PathKind`] the raster backend can actually
//! paint distinctly (currently twenty-three distinct geometries, thirty
//! recognized `@prst` strings once aliases are counted — round 7 added
//! the two `snip1Rect`/`snip2SameRect` names, no new aliases; round 6
//! added the four `curvedConnector2`/`curvedConnector3`/
//! `curvedConnector4`/`curvedConnector5` names, no new aliases — see that
//! type's own doc comment for the full scope statement and, in
//! particular, why
//! `flowChartConnector`/`flowChartOr`/`flowChartSummingJunction` map onto
//! the identical `Ellipse` geometry, `flowChartDecision`/`flowChartSort`
//! onto `Diamond`, `flowChartExtract` onto `Triangle`, and
//! `flowChartOfflineStorage` onto `FlowChartMerge`, rather than getting
//! their own `PathKind` variant each: ECMA-376 defines each of those
//! flowchart presets' own *filled* region as literally the same path its
//! target geometry already uses).
//! Everything else (any of the other ~163 presets, or no geometry child
//! at all) resolves to `PathKind::Rect` — the bounding box, an honest
//! under-approximation, never a fabricated outline. `a:custGeom` (not a
//! preset at all) gets one real slice of its own ([`cust_geom_path`]):
//! a single straight-line sub-path (`moveTo` + `lnTo`* + optional
//! `close`) resolves to the shape's actual authored polygon
//! ([`xenon_raster::scene::PathKind::CustomPolygon`]); any custom
//! geometry beyond that scope (curve ops, multiple sub-paths, more than
//! the fixed vertex capacity) stays on the same honest `Rect` fallback.
//!
//! `roundRect` (below) is this module's first preset whose own `avLst`
//! guide is actually read rather than only recognized-and-defaulted: its
//! `adj` guide (ECMA-376 20.1.9.20, `ST_AdjCoordinate` Pct1000 units,
//! default 16667) is extracted from the raw `<a:prstGeom>` span by
//! [`extract_adj_guide_value`], the identical "scan the already-captured
//! `UnknownBag` entry's raw bytes for one fixed sub-string, no general
//! XML parser" technique this module's own [`extract_own_attr`] already
//! uses for `@prst` itself — just reaching one level deeper, into
//! `<a:avLst><a:gd name="adj" fmla="val N"/></a:avLst>`, rather than an
//! attribute on the root tag.
//!
//! Same posture as [`crate::theme`]: `a:prstGeom` is not in
//! `xenon-model`'s P0 typed subset (it stays in `p:spPr`'s
//! `UnknownBag`), so this module scans the already-captured bag entry
//! rather than re-parsing the part's XML.

use xenon_model::object_id::ObjectId;
use xenon_model::tree::{ShapeNode, ShapeTree};
use xenon_layout::guides::Guides;
use xenon_layout::math::round_emu;
use xenon_layout::placeholder::resolve_placeholder_property;
use xenon_raster::scene::{
    arc_to_points_exact, custom_arc_step_60k, round_f64_emu, CustomContour, CustomPath,
    PathFillMode, PathKind, CUSTOM_FLATNESS_EMU, CUSTOM_POLYGON_MAX_CONTOURS,
    CUSTOM_POLYGON_MAX_POINTS,
};
use xenon_xml::emit::UnknownBag;

use crate::chart::chart_rel_id_in_graphic_frame_bag;
use crate::diagram::diagram_data_rel_id_in_graphic_frame_bag;
use crate::table::{table_in_graphic_frame_bag, RawTable};

/// Scan a shape's `p:spPr` [`UnknownBag`] for its `a:prstGeom` child and
/// map its `@prst` to a [`PathKind`]. `None` if there is no `a:prstGeom`
/// at all (a legal, if unusual, state — e.g. a shape relying entirely on
/// a style-matrix effect reference); callers that need a kind regardless
/// should default to [`PathKind::Rect`] on `None`, same as
/// [`shape_path_kind`] does.
#[must_use]
pub fn prst_geom_kind(sp_pr_bag: &UnknownBag) -> Option<PathKind> {
    let prst_geom_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"prstGeom".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(prst_geom_bytes).ok()?;
    let prst = extract_own_attr(text, 0, "prst")?;
    Some(preset_name_kind(&prst, text))
}

/// The `@prst` name -> [`PathKind`] mapping itself, factored out of
/// [`prst_geom_kind`] (which still owns finding the `<a:prstGeom>` bag
/// entry and extracting `@prst` from it) so [`crate::diagram`]'s
/// `dsp:sp` reader — which holds a parsed `RawTree`, not a raw
/// `UnknownBag` span — can reuse the single mapping table instead of
/// duplicating thirty preset-name arms that would inevitably drift.
///
/// `av_lst_text` is the span the `avLst` guide extractors scan
/// ([`extract_adj_guide_value`]/[`extract_named_adj_guide_value`] — for
/// [`prst_geom_kind`] it is the whole captured `<a:prstGeom>...` span,
/// unchanged behavior). A caller with no raw span to offer passes `""`:
/// every `adj` guide then resolves to its ECMA-376 documented default,
/// exactly the state an authored-but-empty `<a:avLst/>` already
/// produces — a disclosed narrowing for such callers (an authored
/// non-default guide override they cannot surface is not read), not a
/// silent one; `crate::diagram`'s own doc comment carries it.
#[must_use]
pub fn preset_name_kind(prst: &str, av_lst_text: &str) -> PathKind {
    let text = av_lst_text;
    match prst {
        // `flowChartConnector`'s own ECMA-376 preset-geometry definition
        // is the identical inscribed-circle path as `ellipse`. Verified
        // this round (against a real `presetShapeDefinitions.xml` copy,
        // see `xenon_raster::scene`'s own module doc comment for the
        // exact provenance note): `flowChartOr`/`flowChartSummingJunction`
        // both fill the *identical* inscribed-ellipse path too — each is
        // three sub-paths (the fill, `stroke="false"`; an internal `+`/
        // `x` decoration, `fill="none"`; and a stroke-only outline
        // repeat) and the fill sub-path is four `arcTo`s summing a full
        // circle, byte-for-byte the same guide-free arc geometry
        // `ellipse` itself uses — so the alias is exact for the filled
        // region; only the internal decoration line is honestly omitted
        // (this crate paints no internal flowchart glyphs, the same
        // scope this module's own doc comment already states for
        // `flowChartPredefinedProcess`'s internal bars).
        "ellipse" | "flowChartConnector" | "flowChartOr" | "flowChartSummingJunction" => {
            PathKind::Ellipse
        }
        // `flowChartDecision`'s own definition is the identical
        // edge-midpoint rhombus path as `diamond`. `flowChartSort`
        // (round 3) is a *third* alias onto the same geometry: its own
        // pathLst has three sub-paths (this rhombus with `stroke="false"`
        // as the fill, an unrelated internal horizontal decoration line
        // with `fill="none"`, and a repeat of this same rhombus with
        // `fill="none"` supplying the actual stroke) — same "fill
        // sub-path aliases a geometry this module already has" pattern
        // as `flowChartMerge`/`flowChartOfflineStorage` below, verified
        // against the same real `presetShapeDefinitions.xml` copy.
        "diamond" | "flowChartDecision" | "flowChartSort" => PathKind::Diamond,
        "rtTriangle" => PathKind::RightTriangle,
        // `flowChartExtract` (round 3) is an alias onto `triangle`'s own
        // default apex-top-center geometry: its own single-sub-path
        // pathLst (`<a:path w="2" h="2">`: `(0,2)`→bottom-left, `(1,0)`→
        // apex, `(2,2)`→bottom-right) is the identical triangle, just
        // starting from a different vertex in the closed loop — the same
        // three points, same resulting fill.
        // Batch 15: `triangle` resolves its `adj` (the apex's horizontal
        // position) instead of discarding it. `flowChartExtract` shares
        // the variant but declares **no `avLst` at all** — its own path
        // is literally this preset at `adj = 50000` — so it is pinned to
        // the default rather than reading a guide it never carries.
        "triangle" => PathKind::Triangle {
            adj: extract_adj_guide_value(text).unwrap_or(TRIANGLE_DEFAULT_ADJ),
        },
        "flowChartExtract" => PathKind::Triangle {
            adj: TRIANGLE_DEFAULT_ADJ,
        },
        // Four more no-`avLst` flowchart presets, each its own distinct
        // fixed polygon (verified this round — see
        // `xenon_raster::scene::PathKind`'s own doc comment for each
        // one's exact source vertices and provenance).
        "flowChartInputOutput" => PathKind::FlowChartInputOutput,
        "flowChartManualOperation" => PathKind::FlowChartManualOperation,
        "flowChartPreparation" => PathKind::FlowChartPreparation,
        "flowChartManualInput" => PathKind::FlowChartManualInput,
        // Round 3: five *more* distinct no-`avLst` polygons, plus the two
        // aliases (`flowChartSort`/`flowChartExtract`, above) onto
        // round-1 geometry — see `xenon_raster::scene::PathKind`'s own
        // doc comment on each variant for exact source vertices and
        // provenance (a freshly-fetched, independently-verified copy of
        // the real `presetShapeDefinitions.xml`, not the same round-2
        // fetch reused from memory).
        "dodecagon" => PathKind::Dodecagon,
        // Round 9's confirmed bug (`Test_Examples/google_slides/
        // gslides_003_shape_gallery_5sl.pptx` slides 2 and 3): both of
        // these previously fell through to the `_ => PathKind::Rect` arm
        // below and painted their full rotated bounding box -- the
        // identical "unrecognized preset, silent bounding-box fallback"
        // failure mode `rightArrow`/`leftArrow` had before round 5 and
        // the `curvedConnector*` family had before round 6. Measured
        // against a real PowerPoint 16.0 export of that file, the Rect
        // fallback painted 28196px where the true pentagon covers
        // 19352px, and 28024px where the true hexagon covers 21004px.
        //
        // `pentagon` is ECMA's *regular* pentagon (apex top-center),
        // distinct from `flowChartOffpageConnector`'s own "home plate"
        // pentagon this module already maps above; its `avLst` carries
        // only the fixed `hf`/`vf` shaping constants, no adjustable
        // guide, so it takes no parameter. `hexagon` does carry a real
        // `adj` (default 25000), extracted the same
        // `extract_adj_guide_value` way `roundRect`/`snip1Rect` already
        // are. See each variant's own doc comment on
        // `xenon_raster::scene::PathKind` for the fetched
        // `<a:gdLst>`/`<a:pathLst>` and the pixel confirmation.
        "pentagon" => PathKind::Pentagon,
        // Round 10 phase 2 (`Test_Examples/pptx/lo_sd_tdf114848.pptx`
        // slides 3 and 6, a LibreOffice "every shape" deck): three more
        // presets that previously painted their bounding box.
        // `heptagon`/`decagon` carry no `adj` at all — only fixed
        // `hf`/`vf` stretch constants — so they take no parameter;
        // `star4` carries `adj` (default 12500), its inner-vertex radius.
        "heptagon" => PathKind::Heptagon,
        "decagon" => PathKind::Decagon,
        "star4" => PathKind::Star4 {
            adj: extract_adj_guide_value(text).unwrap_or(STAR4_DEFAULT_ADJ),
        },
        "hexagon" => PathKind::Hexagon {
            adj: extract_adj_guide_value(text).unwrap_or(HEXAGON_DEFAULT_ADJ),
        },
        // Corpus sweep phase 2 batch 2, same fixture: the arc-bearing and
        // hole-bearing presets. `pie` is this module's first preset whose
        // adjustable guides are *angles* rather than Pct1000 ratios (see
        // `PIE_DEFAULT_ST_ANG`), and `donut`/`frame` the first whose fill
        // has a hole in it — see `xenon_raster::scene::PathKind::
        // ring_contours` for the opposite-winding construction that
        // depends on, and `PathKind::Pie` for the `w`/`h` cross term in
        // the true-angle → parametric-angle conversion.
        "pie" => PathKind::Pie {
            st_ang: extract_named_adj_guide_value(text, "adj1").unwrap_or(PIE_DEFAULT_ST_ANG),
            en_ang: extract_named_adj_guide_value(text, "adj2").unwrap_or(PIE_DEFAULT_EN_ANG),
        },
        "donut" => PathKind::Donut {
            adj: extract_adj_guide_value(text).unwrap_or(DONUT_DEFAULT_ADJ),
        },
        "frame" => PathKind::Frame {
            adj: extract_named_adj_guide_value(text, "adj1").unwrap_or(FRAME_DEFAULT_ADJ),
        },
        // Batch 3: the third winding-hole preset, and the one that needed
        // no new machinery at all -- three contours through the same
        // multi-contour fill `donut`/`frame` already use.
        "noSmoking" => PathKind::NoSmoking {
            adj: extract_adj_guide_value(text).unwrap_or(NO_SMOKING_DEFAULT_ADJ),
        },
        // Batch 4: five straight-edge presets whose vertices are
        // `adj`-driven insets from the box edges. Four carry an
        // `ss = min(w,h)` cross term; see `xenon_raster::scene::PathKind::
        // inset_polygon_points` for the per-preset derivation.
        // Batch 8: the last two on that fixture's slide 6. `can`'s three
        // `<a:path>` elements are independent overlays (its lid covers
        // the body rather than subtracting from it); `teardrop`'s single
        // path mixes arcs with `quadBezTo`, flattened like the arcs.
        "can" => PathKind::Can {
            adj: extract_adj_guide_value(text).unwrap_or(CAN_DEFAULT_ADJ),
        },
        "teardrop" => PathKind::Teardrop {
            adj: extract_adj_guide_value(text).unwrap_or(TEARDROP_DEFAULT_ADJ),
        },
        // Batch 7: `bevel`'s sub-paths differ by ECMA `ST_PathFillMode`
        // shading tier rather than by geometry -- see
        // `xenon_raster::render::path_shade_fill` for those tiers'
        // measured factors.
        "bevel" => PathKind::Bevel {
            adj: extract_adj_guide_value(text).unwrap_or(BEVEL_DEFAULT_ADJ),
        },
        // Batch 6: `funnel` carries no `avLst` at all -- the only preset
        // this module maps with nothing adjustable -- so it takes no
        // parameter, despite being the most involved geometry here (three
        // off-centre ellipses, see `xenon_raster::scene::PathKind::Funnel`).
        "funnel" => PathKind::Funnel,
        // Batch 5: two more arc-bearing presets, both single-contour.
        // `blockArc` shares `pie`'s angle-guide idiom (its `adj1`/`adj2`
        // are 60000ths of a degree, not Pct1000) and adds a `ss`-fraction
        // thickness; `plaque` is a plain `ss` fraction.
        // Batch 12: a rounded speech bubble whose tail anchor is
        // deliberately unpinned -- `adj1`/`adj2` routinely place it
        // outside the shape, so no clamp is applied here or downstream.
        "wedgeRoundRectCallout" => PathKind::WedgeRoundRectCallout {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(WEDGE_CALLOUT_DEFAULT_ADJ1),
            adj2: extract_named_adj_guide_value(text, "adj2").unwrap_or(WEDGE_CALLOUT_DEFAULT_ADJ2),
            adj3: extract_named_adj_guide_value(text, "adj3").unwrap_or(WEDGE_CALLOUT_DEFAULT_ADJ3),
        },
        // Corpus sweep (`lo_sd_tdf114848.pptx` slide5, via its own
        // `slideLayout4.xml`): the square-cornered member of the same
        // family, authoring the identical two unpinned anchor guides
        // (that slide's own `adj1=204620`, `adj2=370030` put the anchor
        // well outside the shape -- exactly the case the family's
        // no-clamp rule exists for). It fell through to the bounding-box
        // `PathKind::Rect` below, which painted the body and dropped the
        // leader tail entirely.
        "wedgeRectCallout" => PathKind::WedgeRectCallout {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(WEDGE_CALLOUT_DEFAULT_ADJ1),
            adj2: extract_named_adj_guide_value(text, "adj2").unwrap_or(WEDGE_CALLOUT_DEFAULT_ADJ2),
        },
        "blockArc" => PathKind::BlockArc {
            st_ang: extract_named_adj_guide_value(text, "adj1")
                .unwrap_or(BLOCK_ARC_DEFAULT_ST_ANG),
            i_st_ang: extract_named_adj_guide_value(text, "adj2")
                .unwrap_or(BLOCK_ARC_DEFAULT_I_ST_ANG),
            adj3: extract_named_adj_guide_value(text, "adj3").unwrap_or(BLOCK_ARC_DEFAULT_ADJ3),
        },
        "plaque" => PathKind::Plaque {
            adj: extract_adj_guide_value(text).unwrap_or(PLAQUE_DEFAULT_ADJ),
        },
        // Batch 10: `mathNotEqual`, the largest single error left on that
        // fixture's slide 3. Its `adj2` is an **angle** (60000ths of a
        // degree, pinned to +-20 degrees of vertical) while `adj1`/`adj3`
        // are Pct1000 -- a mixed guide set like `blockArc`'s.
        "mathNotEqual" => PathKind::MathNotEqual {
            adj1: extract_named_adj_guide_value(text, "adj1")
                .unwrap_or(MATH_NOT_EQUAL_DEFAULT_ADJ1),
            adj2: extract_named_adj_guide_value(text, "adj2")
                .unwrap_or(MATH_NOT_EQUAL_DEFAULT_ADJ2),
            adj3: extract_named_adj_guide_value(text, "adj3")
                .unwrap_or(MATH_NOT_EQUAL_DEFAULT_ADJ3),
        },
        "parallelogram" => PathKind::Parallelogram {
            adj: extract_adj_guide_value(text).unwrap_or(PARALLELOGRAM_DEFAULT_ADJ),
        },
        "corner" => PathKind::Corner {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(CORNER_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(text, "adj2").unwrap_or(CORNER_DEFAULT_ADJ),
        },
        "diagStripe" => PathKind::DiagStripe {
            adj: extract_adj_guide_value(text).unwrap_or(DIAG_STRIPE_DEFAULT_ADJ),
        },
        "halfFrame" => PathKind::HalfFrame {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(HALF_FRAME_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(text, "adj2").unwrap_or(HALF_FRAME_DEFAULT_ADJ),
        },
        "notchedRightArrow" => PathKind::NotchedRightArrow {
            adj1: extract_named_adj_guide_value(text, "adj1")
                .unwrap_or(NOTCHED_RIGHT_ARROW_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(text, "adj2")
                .unwrap_or(NOTCHED_RIGHT_ARROW_DEFAULT_ADJ),
        },
        // Round 9 (second half): `star5`, the last preset anywhere in
        // the `Test_Examples/google_slides` corpus still taking the
        // `_ => PathKind::Rect` fallback -- a five-pointed star painted
        // as a solid rotated rectangle. Measured on slide 4 of
        // `gslides_003_shape_gallery_5sl.pptx`: 27_966 px in a 235x236
        // bbox (the 168px box rotated 45°), where the real star covers
        // only ~32.6% of its box. Its own `adj` (default 19098) is the
        // inner-vertex radius ratio; see
        // `xenon_raster::scene::PathKind::Star5`.
        "star5" => PathKind::Star5 {
            adj: extract_adj_guide_value(text).unwrap_or(STAR5_DEFAULT_ADJ),
        },
        // Batch 13: the `prstGeom` tail. Four presets whose only
        // ground-truth-backed instances live outside the `google_slides`
        // corpus — `star8` and `bentUpArrow` on
        // `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slides
        // 11 and 21, `sun` on `poi_backgrounds.pptx` slide 3, and
        // `stripedRightArrow` on `poi_keyframes.pptx` slide 1.
        "star8" => PathKind::Star8 {
            adj: extract_adj_guide_value(text).unwrap_or(STAR8_DEFAULT_ADJ),
        },
        "sun" => PathKind::Sun {
            adj: extract_adj_guide_value(text).unwrap_or(SUN_DEFAULT_ADJ),
        },
        "bentUpArrow" => PathKind::BentUpArrow {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(BENT_UP_ARROW_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(text, "adj2").unwrap_or(BENT_UP_ARROW_DEFAULT_ADJ),
            adj3: extract_named_adj_guide_value(text, "adj3").unwrap_or(BENT_UP_ARROW_DEFAULT_ADJ),
        },
        // Batch 14: `cloudCallout` shares `wedgeRoundRectCallout`'s
        // unpinned-anchor idiom exactly — same two defaults, same
        // "normally outside the shape" meaning — but drives a bubble
        // trail rather than a tail wedge.
        "cloudCallout" => PathKind::CloudCallout {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(CLOUD_CALLOUT_DEFAULT_ADJ1),
            adj2: extract_named_adj_guide_value(text, "adj2").unwrap_or(CLOUD_CALLOUT_DEFAULT_ADJ2),
        },
        "stripedRightArrow" => PathKind::StripedRightArrow {
            adj1: extract_named_adj_guide_value(text, "adj1")
                .unwrap_or(STRIPED_RIGHT_ARROW_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(text, "adj2")
                .unwrap_or(STRIPED_RIGHT_ARROW_DEFAULT_ADJ),
        },
        "flowChartOffpageConnector" => PathKind::FlowChartOffpageConnector,
        "flowChartPunchedCard" => PathKind::FlowChartPunchedCard,
        // `flowChartOfflineStorage`'s own main fill sub-path is byte-
        // identical to `flowChartMerge`'s single sub-path (see
        // `xenon_raster::scene::PathKind::FlowChartMerge`'s own doc
        // comment) — both alias the same variant.
        "flowChartMerge" | "flowChartOfflineStorage" => PathKind::FlowChartMerge,
        "flowChartCollate" => PathKind::FlowChartCollate,
        // Round 4: `roundRect`'s own `adj` guide (corner radius, ECMA-376
        // 20.1.9.20) is the first `avLst` value this module actually
        // reads rather than only recognizing-and-defaulting (contrast
        // `triangle`'s own apex `adj`, above, still unresolved anywhere
        // in this engine) — `extract_adj_guide_value` returns the raw
        // authored value when `<a:avLst>` supplies one, `None` (the same
        // "absent = legal, use the spec default" state `prst_geom_kind`'s
        // own caller-facing `None` return already models for a wholly
        // absent `<a:prstGeom>`) when it doesn't, defaulted here to
        // ECMA's own documented 16667 (~1/6).
        "roundRect" => PathKind::RoundRect {
            radius_pct1000: extract_adj_guide_value(text).unwrap_or(ROUND_RECT_DEFAULT_ADJ),
        },
        // Round 5: the first *aspect-ratio-dependent* `avLst` presets
        // this module maps to their own dedicated `PathKind` variant,
        // rather than a fixed polygon — see `xenon_raster::scene::
        // PathKind`'s own doc comment (round-5 note) for the fetched
        // `<a:avLst>`/`<a:gdLst>`/`<a:pathLst>` this maps onto and the
        // real per-shape `w`/`h` formula `PathKind::arrow_points`
        // evaluates from it.
        "rightArrow" => PathKind::RightArrow {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(ARROW_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(text, "adj2").unwrap_or(ARROW_DEFAULT_ADJ),
        },
        "leftArrow" => PathKind::LeftArrow {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(ARROW_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(text, "adj2").unwrap_or(ARROW_DEFAULT_ADJ),
        },
        // Round 6: the `curvedConnector*` family (App K B.9's confirmed
        // `Test_Examples/pptx/lo_oox_curvedConnectors.pptx` bug -- both of
        // its `p:cxnSp` shapes, `curvedConnector5`/`curvedConnector3`,
        // previously fell through to this same `_ => PathKind::Rect` arm,
        // the identical "unrecognized preset, silent bounding-box
        // fallback" failure mode `rightArrow`/`leftArrow` had before round
        // 5). Every one of these four presets' own real `<a:avLst>`
        // (verified against the same fetched `presetShapeDefinitions.xml`
        // copy the round-5 note cites) declares `adj1`/`adj2`/`adj3` guides
        // -- as many as the preset number implies one fewer than -- each
        // defaulting to `50000`, extracted the same
        // `extract_named_adj_guide_value` way `roundRect`'s own single
        // `adj` already is, just parameterized by name (`curvedConnector2`
        // alone has no `avLst` at all, like `diamond`). See
        // `xenon_raster::scene::PathKind::CurvedConnector2`'s own doc
        // comment for the full fetched-formula account and exactly why
        // these guides are never clamped to `0..=100000` the way
        // `roundRect`'s own `adj` is.
        // Round 10: the `bentConnector*` family — the straight-segment
        // siblings of `curvedConnector*` above, same `<a:path
        // fill="none">` stroke-only contract, same unclamped-guide
        // treatment. Confirmed bugs: `Test_Examples/pptx/poi_shapes.pptx`
        // slide 1 (`bentConnector3`) and `lo_oox_connectorConnection.pptx`
        // slide 1 (`bentConnector5`), both previously drawing their
        // bounding-box rectangle instead of an elbow.
        "bentConnector3" => PathKind::BentConnector3 {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(BENT_CONNECTOR_DEFAULT_ADJ),
        },
        "bentConnector5" => PathKind::BentConnector5 {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(BENT_CONNECTOR_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(text, "adj2").unwrap_or(BENT_CONNECTOR_DEFAULT_ADJ),
            adj3: extract_named_adj_guide_value(text, "adj3").unwrap_or(BENT_CONNECTOR_DEFAULT_ADJ),
        },
        // `actionButtonBlank`'s own real `<a:pathLst>` is literally
        // `(l,t) (r,t) (r,b) (l,b)` -- a plain rectangle, with no `avLst`
        // and no `gdLst` at all. So `PathKind::Rect` is not a fallback
        // here, it is the *correct* geometry, and this explicit arm says
        // so rather than leaving the preset to reach the same result by
        // accident through `_ =>`. Verified: `Test_Examples/pptx/
        // poi_51187.pptx` slide 1 renders at SSIM 1.0000 / 0.000% pixels
        // differing against its real PowerPoint export. (The 3-D "button"
        // look PowerPoint gives these presets comes from the shape's own
        // `p:style`/effects, not from its geometry.)
        "actionButtonBlank" => PathKind::Rect,
        // Round 11: `line`/`straightConnector1`, the most common
        // unmapped preset left in the corpus (360 `prst="line"` plus 47
        // `prst="straightConnector1"` occurrences across 33 decks of
        // `Test_Examples`, against the 3 `curvedConnector3` occurrences
        // round 6 was cut for). Both previously fell through to the
        // `_ => PathKind::Rect` arm below, and for a *stroked* shape that
        // fallback is not an under-approximation at all -- it strokes all
        // four edges of the bounding box, i.e. a fabricated outline of a
        // shape PowerPoint draws as one diagonal segment. Confirmed bug:
        // `Test_Examples/pptx/
        // poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide1
        // layout's "Straight Connector 11" (a 960x83px box at render
        // scale) painted two full-width black horizontal rules across the
        // slide -- at the box's own top and bottom edges -- where
        // PowerPoint draws a single diagonal along the wedge's top edge.
        //
        // Neither preset carries an `avLst`, and both declare the
        // identical fetched path `<a:path fill="none"><a:moveTo><a:pt
        // x="l" y="t"/></a:moveTo><a:lnTo><a:pt x="r" y="b"/></a:lnTo>
        // </a:path>`: one open, never-filled segment from the box's own
        // top-left corner to its bottom-right. So a single shared,
        // guide-free variant is exact for both, and flips/rotation arrive
        // through the shape's own resolved quad exactly as they do for
        // every other kind in this table.
        "line" | "straightConnector1" => PathKind::Line,
        "curvedConnector2" => PathKind::CurvedConnector2,
        "curvedConnector3" => PathKind::CurvedConnector3 {
            adj1: extract_named_adj_guide_value(text, "adj1")
                .unwrap_or(CURVED_CONNECTOR_DEFAULT_ADJ),
        },
        "curvedConnector4" => PathKind::CurvedConnector4 {
            adj1: extract_named_adj_guide_value(text, "adj1")
                .unwrap_or(CURVED_CONNECTOR_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(text, "adj2")
                .unwrap_or(CURVED_CONNECTOR_DEFAULT_ADJ),
        },
        "curvedConnector5" => PathKind::CurvedConnector5 {
            adj1: extract_named_adj_guide_value(text, "adj1")
                .unwrap_or(CURVED_CONNECTOR_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(text, "adj2")
                .unwrap_or(CURVED_CONNECTOR_DEFAULT_ADJ),
            adj3: extract_named_adj_guide_value(text, "adj3")
                .unwrap_or(CURVED_CONNECTOR_DEFAULT_ADJ),
        },
        // Round 7: `snip1Rect`/`snip2SameRect`, App K B.9's confirmed
        // `Test_Examples/pptx/lo_oox_curvedConnectors.pptx` bug --
        // "Rectangle: Top Corners Snipped 1" authors `snip2SameRect`
        // (`adj1=50000, adj2=0`), previously falling through to this same
        // `_ => PathKind::Rect` arm, the identical "unrecognized preset,
        // silent bounding-box fallback" failure mode round 6's own
        // `curvedConnector*` fix already closed for other presets.
        // Verified against the same fetched `presetShapeDefinitions.xml`
        // copy the round-6 note cites: `snip1Rect`'s own single `adj`
        // defaults to `16667` (the identical literal `roundRect`'s own
        // `adj` defaults to -- a coincidence of the spec's own chosen
        // numbers, not a shared value); `snip2SameRect`'s own `adj1` also
        // defaults to `16667`, but its *second* guide, `adj2`, defaults
        // to `0` -- not the same default as `adj1`, confirmed by
        // inspection, not assumed symmetric. Both extracted the same
        // `extract_named_adj_guide_value` way `curvedConnector3`/`4`/`5`'s
        // own numbered guides already are. See
        // `xenon_raster::scene::PathKind::Snip1Rect`'s own doc comment
        // for the full fetched-formula account, including exactly where
        // (and why) both presets' own `pin 0 adjN 50000` clamp is
        // actually applied (not here -- these two fields are stored raw,
        // same posture `roundRect`'s own `radius_pct1000` already has).
        "snip1Rect" => PathKind::Snip1Rect {
            adj: extract_adj_guide_value(text).unwrap_or(SNIP_DEFAULT_ADJ),
        },
        "snip2SameRect" => PathKind::Snip2SameRect {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(SNIP_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(text, "adj2").unwrap_or(SNIP2SAME_DEFAULT_ADJ2),
        },
        // Round 8 (`Test_Examples/pptx/lo_oox_ThemeShapesReference.pptx`
        // slide 1's own confirmed bug): both of that slide's non-`rect`
        // shapes -- "Flowchart: Magnetic Disk 3"
        // (`prst="flowChartMagneticDisk"`, no `avLst`) and "Smiley Face 4"
        // (`prst="smileyFace"`, authoring `<a:gd name="adj" fmla="val
        // 4653"/>`, its own default restated explicitly) -- were absent
        // from this match and so silently fell through to the
        // bounding-box `PathKind::Rect` below, the identical failure mode
        // rounds 5-7 already closed for `rightArrow`/`leftArrow`,
        // `curvedConnector2`-`5` and `snip1Rect`/`snip2SameRect`.
        // `flowChartMagneticDisk` carries no `<a:avLst>` at all (like
        // `diamond`), so it needs no guide extraction; `smileyFace`'s
        // single `adj` is stored raw here, its own `pin -4653 adj 4653`
        // clamp applied at evaluation -- same split every adjustable
        // preset above already uses. See
        // `xenon_raster::scene::PathKind::FlowChartMagneticDisk`/
        // `::SmileyFace` for the full fetched-formula account of both,
        // including the two disclosed approximations.
        "flowChartMagneticDisk" => PathKind::FlowChartMagneticDisk,
        // Corpus sweep (`lo_sd_tdf114848.pptx` slide5, via its own
        // `slideLayout4.xml`): two more `avLst`-free flow-chart presets
        // that fell through to the bounding-box `PathKind::Rect` below --
        // the magnetic *drum* (the disk a quarter turn over) and the
        // punched tape (a ribbon with a one-period wave on both edges).
        // Both geometries are measured against PowerPoint's own export of
        // that slide; see `xenon_raster::scene::PathKind::
        // FlowChartMagneticDrum`/`::FlowChartPunchedTape`.
        "flowChartMagneticDrum" => PathKind::FlowChartMagneticDrum,
        "flowChartPunchedTape" => PathKind::FlowChartPunchedTape,
        "smileyFace" => PathKind::SmileyFace {
            adj: extract_adj_guide_value(text).unwrap_or(SMILEY_FACE_DEFAULT_ADJ),
        },
        // `Test_Examples/pptx/lo_sd_tdf125551.pptx` slide 1's own
        // SmartArt "Diagram 5" (`ppt/diagrams/drawing2.xml`): six
        // `prst="chevron"` nodes, each with an empty `<a:avLst/>` (so:
        // the default `adj`), which were absent from this match and fell
        // through to the bounding-box `PathKind::Rect` below -- painting
        // plain blue squares where PowerPoint draws interlocking arrows.
        // The single `adj` is stored raw here and its `maxAdj` bound
        // applied at evaluation, the same split every adjustable preset
        // above already uses.
        //
        // This preset's geometry was measured off a real PowerPoint
        // export *before* the real `presetShapeDefinitions.xml` could be
        // obtained, and confirmed against it afterwards -- see
        // `xenon_raster::scene::PathKind::Chevron`'s own doc comment,
        // which keeps both stages on the record deliberately.
        "chevron" => PathKind::Chevron {
            adj: extract_adj_guide_value(text).unwrap_or(CHEVRON_DEFAULT_ADJ),
        },
        // PowerPoint's "Pentagon" -- `chevron` without the left notch,
        // and authored right beside it. `poi_45541_Footer.pptx` slide3
        // builds a four-step arrow sequence whose head is `homePlate`
        // and whose other three steps are `chevron`: the chevrons drew
        // correctly and the head fell through to the bounding-box
        // `PathKind::Rect` below, painting a plain square at the front
        // of a row of arrows. `poi_45541_Header.pptx` and
        // `poi_45545_Comment.pptx` slide3 carry the same shape, and
        // `poi_bug65228.pptx` slide1 one more.
        //
        // Geometry hand-authored from the ECMA-376 preset rather than
        // vendored -- see `xenon_raster::scene::PathKind::HomePlate`,
        // which carries the guide formulas and the fixture.
        "homePlate" => PathKind::HomePlate {
            adj: extract_adj_guide_value(text).unwrap_or(HOME_PLATE_DEFAULT_ADJ),
        },
        // PowerPoint's "Right Brace" (`}`). `grep -c rightBrace` over
        // this file returned 0 before this arm existed, so both braces on
        // `Test_Examples/pptx/
        // poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
        // slide22 — and the one on `poi_at.ecodesign.www_downloads_
        // Vertiefungsvortrag_elektronik.pptx` slide21 — fell through to
        // the `_ => PathKind::Rect` bounding box below and painted as
        // plain stroked rectangles. Two adjustments, both stored raw and
        // clamped at evaluation (`xenon_raster::scene::
        // right_brace_local_points`, which also carries this preset's own
        // guide reconstruction and the export measurements verifying it).
        //
        // This is the whole corpus's brace/bracket census: `rightBrace`
        // is the only member of the family (`leftBrace`, `leftBracket`,
        // `rightBracket`, `bracePair`, `bracketPair`) that any fixture
        // authors at all, so no sibling is mapped here on speculation.
        "rightBrace" => PathKind::RightBrace {
            adj1: extract_named_adj_guide_value(text, "adj1").unwrap_or(RIGHT_BRACE_DEFAULT_ADJ1),
            adj2: extract_named_adj_guide_value(text, "adj2").unwrap_or(RIGHT_BRACE_DEFAULT_ADJ2),
        },
        _ => PathKind::Rect,
    }
}

/// One preset's own **text rectangle** — the `<a:rect>` child of that
/// preset's shape-guide list (ECMA-376 20.1.9.22 `CT_GeomRect`,
/// `a:custGeom`/`a:prstGeom`'s `@l`/`@t`/`@r`/`@b` guide references).
/// It is the box a shape's `p:txBody` lays out in, and for a
/// **non-rectangular** preset it is deliberately *not* the shape's own
/// bounding box: ECMA gives `ellipse` the rectangle inscribed in the
/// ellipse, not the square it is inscribed in.
///
/// **The real, measured gap this closes.** `Test_Examples/pptx/
/// poi_customGeo.pptx` slide41's body is a `prstGeom prst="ellipse"`
/// holding four paragraphs of 28pt text (`off (762000, 1828800)`,
/// `ext (7924800, 4191000)` — at 960x720 / 9525 EMU-per-px, a box
/// spanning x 80..912 and y 192..632). This engine wrapped that text to
/// the full 832px box; the real PowerPoint export wraps it to a 588.3px
/// one, takes six lines where this engine took five, and starts its ink
/// 64px lower. A colour-masked ink-band profile of the export (the body
/// run's own resolved `accent2 lumMod 75%` = `rgb(149, 55, 53)`,
/// isolating it from the title and the ellipse fill) reads the body's
/// six bands at rows 267..550 spanning columns 237..755, against this
/// engine's five bands at rows 203..453 spanning 140..852. Both centre
/// on column 496, so alignment was never the defect — the *frame* was.
/// `832 / sqrt(2) = 588.3` and the band columns sit inside
/// `201.84..790.16`, which is exactly [`Self::InscribedEllipse`] below.
///
/// **Scope.** Only the presets whose own `a:rect` this module has
/// actually derived from ECMA's guide formulas *and* verified against a
/// real export carry a variant here; every other preset — rectangular
/// or not — resolves to [`Self::BoundingBox`], the same honest
/// under-approximation [`preset_name_kind`] already gives an unmodeled
/// `@prst` for. A guessed rect would move text on a slide nobody
/// measured, so "not yet measured" stays on the bounding box rather than
/// becoming a fabricated inset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PresetTextRect {
    /// `<a:rect l="l" t="t" r="r" b="b"/>` — the shape's whole bounding
    /// box, which is what every rectangular preset really declares and
    /// what this engine has always used for every shape. The default,
    /// and byte-identical to every render before this type existed.
    #[default]
    BoundingBox,
    /// `ellipse`'s own `<a:rect l="il" t="it" r="ir" b="ib"/>`, whose
    /// four guides are the ellipse's own 45-degree parametric point
    /// (`idx = cos(wd2, 2700000)`, `idy = sin(hd2, 2700000)` —
    /// `2700000` is ECMA's 60000ths of a degree, i.e. 45 degrees — then
    /// `il = hc - idx`, `ir = hc + idx`, `it = vc - idy`,
    /// `ib = vc + idy`). Since `cos(45 deg) = sin(45 deg) = 1/sqrt(2)`,
    /// that is the rectangle `w/sqrt(2)` by `h/sqrt(2)` centred in the
    /// box — the maximal-area axis-aligned rectangle inscribed in the
    /// ellipse, which is the geometric reason the guides are written
    /// that way.
    ///
    /// Shared, exactly, by the three `@prst` names [`preset_name_kind`]
    /// already aliases onto [`PathKind::Ellipse`]
    /// (`flowChartConnector`/`flowChartOr`/`flowChartSummingJunction`):
    /// each of those presets' own guide list declares the identical
    /// `idx`/`idy`/`il`/`ir`/`it`/`ib` pair of formulas, for the same
    /// reason their fill sub-path is the identical arc geometry.
    InscribedEllipse,
    /// `roundRect`'s own `<a:rect l="il" t="il" r="ir" b="ib"/>`, whose
    /// guides are `x1 = ss * a / 100000` (the corner radius, `a` being
    /// the pinned `adj`) and `il = x1 * 29289 / 100000`, with
    /// `ir = r - il` and `ib = b - il`. The same inset on all four
    /// edges, so the rect stays centred in the box.
    ///
    /// **`29289` is `1 - 1/sqrt(2)` to five places**, and that is the
    /// whole derivation: the corner is a quarter-circle of radius `x1`,
    /// and the furthest a straight edge can be pushed into that corner
    /// while staying inside the arc is `x1 - x1/sqrt(2)`. ECMA writes
    /// the constant rather than the trigonometry, the same way
    /// [`Self::InscribedEllipse`]'s guides write `cos(45 deg)` out as a
    /// parametric point. A reader who recognises the number can check
    /// this arm without the spec in front of them.
    ///
    /// Shared by `wedgeRoundRectCallout`, whose rounded body is the same
    /// construction and whose corner radius is its **third** adjust
    /// (`adj3`, same `16667` default) rather than its only one -- its
    /// first two place the tail. The tail itself is deliberately NOT
    /// subtracted: it points away from the body, PowerPoint sets text in
    /// the body alone, and this engine's own renders agree with that
    /// reading on every one of the corpus's fourteen callouts.
    ///
    /// **Measured on `Test_Examples/pptx/poi_customGeo.pptx` slide6**'s
    /// own "The main focus of the content within each strand." callout
    /// (`ext (2286000, 1066800)` = 240 by 112px, `adj3` authored at the
    /// 16667 default). PowerPoint's own export breaks it over **three**
    /// centred lines and LibreOffice's over three; this engine took
    /// **two**, its second line 210px of ink in a box the full 240 wide
    /// less its 9.6px insets -- 220.8px of room, which fits
    /// "content within each strand." where PowerPoint's does not.
    /// `ss = min(240, 112) = 112`, so `x1 = 18.67px` and `il = 5.47px`,
    /// leaving 209.9px: narrower than the line this engine fitted, which
    /// is exactly the measurement that distinguishes the two readings.
    /// The three lines' own ink spans (166 / 152 / 52 px) are identical
    /// in PowerPoint's export and LibreOffice's, so the target is not in
    /// doubt.
    RoundedCorner {
        /// The corner-radius adjust in Pct1000 of `ss = min(w, h)`:
        /// `roundRect`'s own `adj`, or `wedgeRoundRectCallout`'s `adj3`.
        /// Stored raw and pinned at use, the same posture
        /// [`Self::LowerTriangle`]'s own `adj` has.
        adj: i32,
    },
    /// `diamond`'s own `<a:rect l="wd4" t="hd4" r="ir" b="ib"/>` with
    /// `ir = 3w/4` and `ib = 3h/4` -- the box inset one quarter on every
    /// side, i.e. `w/2` by `h/2` centred, which is the maximal-area
    /// axis-aligned rectangle inscribed in the rhombus for the same
    /// reason [`Self::InscribedEllipse`]'s is for the ellipse.
    ///
    /// Shared, exactly, by the two `@prst` names [`preset_name_kind`]
    /// already aliases onto [`PathKind::Diamond`]
    /// (`flowChartDecision`/`flowChartSort`): both declare the identical
    /// `ir`/`ib` guides and the identical rect.
    ///
    /// Measured on `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide3's
    /// own `prst="diamond"` ("Raute 7", `ext (2071702, 1071570)` =
    /// 217.5 by 112.5px): the real PowerPoint export breaks "With
    /// Action (Sound)" over **three** centred lines, which needs a
    /// content box no wider than `217.5/2 - 2 * 9.6 = 89.6px`; this
    /// engine, measuring against the full box, took two.
    InscribedDiamond,
    /// `flowChartMerge`'s own `<a:rect l="wd4" t="t" r="x2" b="vc"/>`
    /// with `x2 = 3w/4` -- the upper half of the box, middle half
    /// horizontally. The preset is a downward-pointing triangle, so
    /// unlike every variant above this rect is **not centred in the
    /// box**: it sits in the half the shape is actually wide in.
    ///
    /// Shared by `flowChartOfflineStorage`, which [`preset_name_kind`]
    /// already aliases onto the same [`PathKind::FlowChartMerge`]
    /// geometry and whose own rect is the identical
    /// `l="wd4" t="t" r="3w/4" b="vc"`.
    FlowChartMerge,
    /// `triangle`'s own `<a:rect l="x1" t="vc" r="x3" b="b"/>` with
    /// `a = pin 0 adj 100000`, `x1 = w*a/200000` and `x3 = x1 + wd2` --
    /// the lower half of the box, in a `w/2`-wide column whose left edge
    /// tracks the apex: at the default `adj = 50000` that column is
    /// centred (`w/4 .. 3w/4`), and an off-centre apex slides it without
    /// changing its width.
    ///
    /// `flowChartExtract` shares this at exactly `adj = 50000` -- its
    /// own rect is literally `l="wd4" t="vc" r="3w/4" b="b"` and it
    /// declares no `avLst` -- the same pinning [`preset_name_kind`]
    /// already gives its path.
    ///
    /// Measured on `Test_Examples/pptx/poi_aascu.org_workarea_
    /// downloadasset.aspx_id=5864.pptx` slide21's own `prst="triangle"`
    /// ("Isosceles Triangle 9", `off (3733800, 4953000)`,
    /// `ext (2743200, 1447800)` = a box at x 392..680, y 520..672): the
    /// real PowerPoint export breaks "The Tripod" over two lines centred
    /// on column 535, against this rect's own predicted centre of 536,
    /// where this engine paints one 133px-wide line -- the `w/2 = 144px`
    /// column minus its two 9.6px insets is 124.8px, which "The Tripod"
    /// does not fit.
    LowerTriangle {
        /// ECMA's own `adj` in raw Pct1000 units (default
        /// [`TRIANGLE_DEFAULT_ADJ`]), the apex's horizontal position as
        /// a fraction of `w` -- the same guide
        /// [`PathKind::Triangle`]'s own `adj` carries, clamped the same
        /// `pin 0 adj 100000` way at evaluation time.
        adj: i32,
    },
    /// `rightArrow`'s own `<a:rect l="l" t="y1" r="x2" b="y2"/>`, whose
    /// guides are the arrow's own shaft and head: with
    /// `a1 = pin 0 adj1 100000` and `a2 = pin 0 adj2 maxAdj2`
    /// (`maxAdj2 = 100000*w/ss`, `ss = min(w, h)`),
    /// `dy1 = h*a1/200000` puts `y1`/`y2` symmetrically about `vc` --
    /// the shaft's own two edges -- while `dx1 = ss*a2/100000` is the
    /// head's length, `x1 = r - dx1` its base, and
    /// `x2 = x1 + dx1*(y1/hd2)` the point where the head's upper edge
    /// crosses the shaft's own top. So the rect is the shaft, extended
    /// into the head exactly as far as the head is still that tall.
    ///
    /// The only rect here that is asymmetric **horizontally**: its left
    /// edge is the box's own, its right edge is pulled in, so a centred
    /// line moves left as well as wrapping earlier.
    ///
    /// Measured on `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide3's
    /// own `prst="rightArrow"` ("Pfeil nach rechts 4", `off (642910,
    /// 3929066)`, `ext (1928826, 642942)` = a 202.5 by 67.5px box at
    /// x 67.5..270): the real PowerPoint export breaks "Arrow +
    /// Texture" over two lines centred on this rect's own predicted
    /// centre of x 160.3, where this engine paints one line centred on
    /// the box's own 168.75.
    ///
    /// `leftArrow` is the mirror image and ECMA gives it the mirrored
    /// rect, but no fixture in this corpus puts text in one, so it
    /// stays on [`Self::BoundingBox`] rather than being added unmeasured.
    RightArrow {
        /// ECMA's `adj1` in raw Pct1000 units (default
        /// [`ARROW_DEFAULT_ADJ`]) -- the shaft's own thickness as a
        /// fraction of `h`, the same guide
        /// [`PathKind::RightArrow`]'s own `adj1` carries.
        adj1: i32,
        /// ECMA's `adj2` (default [`ARROW_DEFAULT_ADJ`]) -- the head's
        /// own length as a fraction of `ss = min(w, h)`.
        adj2: i32,
    },
    /// `homePlate`'s own `<a:rect l="l" t="t" r="ir" b="b"/>` with `a = pin 0 adj maxAdj`, `dx1 = ss * a / 100000`, `x1 = r - dx1` and
    /// `ir = (x1 + r) / 2`: the box with HALF of the point's depth taken off its pointed side, the whole height kept. Like [`Self::RightArrow`]
    /// it is not centred, so a centred line moves away from the point as well as wrapping earlier.
    ///
    /// Measured on `Test_Examples/pptx/poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide 9's four SmartArt `homePlate`s (`dsp:sp` of
    /// `drawing1.xml`, `<a:avLst/>`, rotated 180 degrees, `dsp:txXfrm` the shape's own box, 24 pt bold centred lines): PowerPoint centres the first
    /// box's second line 12.0 px right of the box's centre -- `dx1 / 4` with `dx1 = ss / 2` = 48.2 px -- and breaks the third box's first line
    /// before "at" (the whole box was 13 pt too wide for that). SmartArt's own text rectangle does not carry this: it is the whole box
    /// here, so [`crate::diagram`] applies it to the drawing shape's text box.
    HomePlate {
        /// ECMA's `adj` in raw Pct1000 units (default [`HOME_PLATE_DEFAULT_ADJ`]) -- the point's depth as a fraction of `ss = min(w, h)`, the guide
        /// [`PathKind::HomePlate`]'s own `adj` carries; pinned at evaluation time the way the outline pins it.
        adj: i32,
    },
}

/// `1/sqrt(2)` as an exact rational, to sixteen significant decimal
/// digits — the factor [`PresetTextRect::InscribedEllipse`]'s own
/// `cos`/`sin` guides evaluate to at ECMA's 45-degree angle.
///
/// Sixteen digits rather than a wider rational because that is already
/// finer than the quantity being computed can observe: one EMU is
/// 1/9525 of a rendered pixel, the widest shape box in this repo's
/// 262-fixture corpus is under `10^8` EMU, and `10^8 * 10^-16` is
/// `10^-8` EMU. The product stays inside `i128` by a wide margin
/// (`10^8 * 3 * 10^15` is about `3 * 10^23`, against `i128::MAX`'s
/// `1.7 * 10^38`), so [`round_emu`] never has to clamp.
const INV_SQRT2_NUM: i128 = 7_071_067_811_865_476;
/// See [`INV_SQRT2_NUM`].
const INV_SQRT2_DEN: i128 = 10_000_000_000_000_000;

/// Scan a shape's `p:spPr` [`UnknownBag`] for its `a:prstGeom` child and
/// map its `@prst` to that preset's own [`PresetTextRect`] — the
/// text-rectangle sibling of [`prst_geom_kind`], scanning the same
/// already-captured bag entry by the same technique (this module's own
/// doc comment has why `a:prstGeom` is read out of the bag rather than
/// re-parsed).
///
/// [`PresetTextRect::BoundingBox`] for a shape with no `a:prstGeom` at
/// all, for an `a:custGeom` (whose `a:rect`, when it authors one, is a
/// per-shape guide expression this function deliberately does not
/// attempt — a custom geometry gets the bounding box, unchanged), and
/// for every preset whose own rect is not yet measured. Infallible by
/// construction, unlike [`prst_geom_kind`]'s `Option`: "no preset" and
/// "a preset whose rect is the whole box" are the same answer here.
#[must_use]
pub fn prst_geom_text_rect(sp_pr_bag: &UnknownBag) -> PresetTextRect {
    let Some(prst_geom_bytes) = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"prstGeom".as_slice()))
        .map(|e| e.bytes.as_slice())
    else {
        return PresetTextRect::BoundingBox;
    };
    let Ok(text) = std::str::from_utf8(prst_geom_bytes) else {
        return PresetTextRect::BoundingBox;
    };
    let Some(prst) = extract_own_attr(text, 0, "prst") else {
        return PresetTextRect::BoundingBox;
    };
    preset_name_text_rect(&prst, text)
}

/// The `@prst` name -> [`PresetTextRect`] mapping itself, factored out of
/// [`prst_geom_text_rect`] for the same reason [`preset_name_kind`] is
/// factored out of [`prst_geom_kind`]: a caller holding a parsed tree
/// rather than a raw bag span can reuse the one table instead of
/// duplicating its arms.
///
/// `av_lst_text` is the span the `adj` extractors scan, exactly as
/// [`preset_name_kind`]'s own argument of that name is. Only
/// [`PresetTextRect::LowerTriangle`], [`PresetTextRect::RightArrow`]
/// and [`PresetTextRect::RoundedCorner`] read it; every other preset
/// mapped here resolves its rect from `w`/`h` alone. A caller with no raw span to offer passes `""`
/// and gets ECMA's own documented default, the same disclosed narrowing
/// [`preset_name_kind`] already records for that case.
#[must_use]
pub fn preset_name_text_rect(prst: &str, av_lst_text: &str) -> PresetTextRect {
    match prst {
        "ellipse" | "flowChartConnector" | "flowChartOr" | "flowChartSummingJunction" => {
            PresetTextRect::InscribedEllipse
        }
        "diamond" | "flowChartDecision" | "flowChartSort" => PresetTextRect::InscribedDiamond,
        // **A nearest-shape rect, and labelled as one.** ECMA-376
        // gives `cloud`/`cloudCallout` their own `<rect>` built from
        // the preset's guide list, which this engine does not have and
        // does not guess at. What it does have is the inscribed-ellipse
        // rect above, and a cloud's fillable area IS an ellipse-shaped
        // blob with lobes added outside it -- so that rect is inside
        // the real one on every edge, which is the safe direction for a
        // wrap: text that PowerPoint keeps on one line can only break
        // early, never overflow the shape.
        //
        // The default [`PresetTextRect::BoundingBox`] was the unsafe
        // direction, and measurably so. `Test_Examples/pptx/
        // lo_sd_tdf114848.pptx` slide3's `cloudCallout` is 210x97.5px
        // and sets "Callout (Adjusted)" at ~170px of ink: against the
        // bounding box (190.8px of content width after the default
        // insets) it fits on one line, and this engine set it on one.
        // PowerPoint's own export breaks it after "Callout", and so
        // does LibreOffice. The inscribed-ellipse rect gives 129.3px
        // and reproduces that break.
        //
        // **Measured over all 3 383 ground-truth points**: 1 changed,
        // `lo_sd_tdf114848_s3` 1.523 -> 1.379, **-0.144**, no
        // regression. One point is the whole reach -- it is the only
        // cloud in this corpus -- so this is a small, honest claim:
        // better than the bounding box on the one fixture that tests
        // it, not a reconstruction of ECMA's own rect.
        "cloud" | "cloudCallout" => PresetTextRect::InscribedEllipse,
        "roundRect" => PresetTextRect::RoundedCorner {
            adj: extract_adj_guide_value(av_lst_text).unwrap_or(ROUND_RECT_DEFAULT_ADJ),
        },
        // The corner radius is this preset's THIRD adjust; `adj1`/`adj2`
        // place the tail and must not be read here.
        "wedgeRoundRectCallout" => PresetTextRect::RoundedCorner {
            adj: extract_named_adj_guide_value(av_lst_text, "adj3")
                .unwrap_or(WEDGE_CALLOUT_DEFAULT_ADJ3),
        },
        "flowChartMerge" | "flowChartOfflineStorage" => PresetTextRect::FlowChartMerge,
        "triangle" => PresetTextRect::LowerTriangle {
            adj: extract_adj_guide_value(av_lst_text).unwrap_or(TRIANGLE_DEFAULT_ADJ),
        },
        "flowChartExtract" => PresetTextRect::LowerTriangle {
            adj: TRIANGLE_DEFAULT_ADJ,
        },
        // **If you are here because a `rightArrow`'s text wraps one word
        // later than PowerPoint's, the rect is not the reason.**
        // `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide3's arrow is
        // 202.5x67.5px and sets "Arrow + Texture": PowerPoint breaks it
        // after the `+` and this engine does not. The rect was checked
        // against that export first and is right -- both renders centre
        // their ink on it to within a pixel, which is what rules it out,
        // and ECMA's `r = x2 = 185.6px` leaves `166.4px` of content width
        // after the default insets.
        //
        // What IS measured, word by word against that export, same face
        // and same authored 18pt, comparing this engine's render of the
        // same strings:
        //
        // | word | PowerPoint | this engine |
        // |------|-----------|-------------|
        // | `Callout` (the cloud on the same slide) | 70px | 70px |
        // | `+` | 10px | 10px |
        // | `Texture` | 76px | 75px |
        // | `Arrow` | 66px | 64px |
        //
        // Those are INK extents, which is what a PNG can be measured
        // for, and a uniform size difference cannot produce that
        // pattern -- two of the four are identical. **Two mechanisms fit
        // it and this engine has not separated them**: PowerPoint
        // rounding each glyph's ADVANCE to a whole pixel (which would
        // also widen the line and explain the earlier break), or
        // PowerPoint's hinted OUTLINES snapping stems to the pixel grid
        // (which widens the ink of some words without widening the line
        // at all). Only the first can explain the wrap. Separating them
        // needs a fixture where PowerPoint sets a long line WITHOUT
        // wrapping, so the two engines' total advance can be compared
        // directly; until that is measured, neither is asserted here.
        //
        // Narrowing this rect would make that one fixture break in the
        // right place whichever mechanism is at work, and would be
        // fitting, not measuring. Left as is.
        "rightArrow" => PresetTextRect::RightArrow {
            adj1: extract_named_adj_guide_value(av_lst_text, "adj1").unwrap_or(ARROW_DEFAULT_ADJ),
            adj2: extract_named_adj_guide_value(av_lst_text, "adj2").unwrap_or(ARROW_DEFAULT_ADJ),
        },
        "homePlate" => PresetTextRect::HomePlate {
            adj: extract_adj_guide_value(av_lst_text).unwrap_or(HOME_PLATE_DEFAULT_ADJ),
        },
        _ => PresetTextRect::BoundingBox,
    }
}

/// A [`PresetTextRect`]'s four **edge insets** in EMU — how far the text
/// rectangle's own left/top/right/bottom edge sits inside the
/// corresponding edge of a `w_emu` by `h_emu` shape box.
///
/// Edge insets rather than absolute edges deliberately: they compose
/// *additively* with `a:bodyPr@lIns`/`@tIns`/`@rIns`/`@bIns`, which ECMA
/// defines against the text rectangle rather than against the shape box
/// (21.1.2.1.1 — the insets are the text body's own internal margins).
/// The `poi_customGeo.pptx` slide41 export measures that composition
/// rather than assuming it: that body's `tIns="45720"` is 4.8px, its
/// text rectangle's own top edge is 64.44px below the box top, and the
/// export's first body ink row is 267 against a box top of 192 — i.e.
/// `192 + 64.44 + 4.8` plus the same 6.2px ascent-to-ink gap this engine
/// already paints at `192 + 4.8` (its own first ink row, 203). Predicted
/// 267.4 against 267 measured. Had the rect *replaced* the inset instead
/// of nesting it, the prediction would be 262.6 — 4.4px high, and the
/// four-tenths-of-a-pixel agreement above is what rules that reading out.
///
/// `(0, 0, 0, 0)` for [`PresetTextRect::BoundingBox`] and for a
/// non-positive box on either axis (a placeholder that inherits its
/// extent authors no `a:ext` of its own, and [`sp_pr_ext_emu`] reports
/// `(0, 0)` for it): no frame, no inset, rather than an inset derived
/// from a box that is not there.
#[must_use]
pub fn preset_text_rect_insets_emu(
    rect: PresetTextRect,
    w_emu: i64,
    h_emu: i64,
) -> (i64, i64, i64, i64) {
    if w_emu <= 0 || h_emu <= 0 {
        return (0, 0, 0, 0);
    }
    match rect {
        PresetTextRect::BoundingBox => (0, 0, 0, 0),
        PresetTextRect::InscribedEllipse => {
            // `(w - w/sqrt(2)) / 2` per side, in one rounded rational so
            // the two sides are identical and the rect stays centred.
            let half_margin = |extent_emu: i64| {
                round_emu(
                    i128::from(extent_emu) * (INV_SQRT2_DEN - INV_SQRT2_NUM),
                    2 * INV_SQRT2_DEN,
                )
            };
            let dx = half_margin(w_emu);
            let dy = half_margin(h_emu);
            (dx, dy, dx, dy)
        }
        // `il = x1 * 29289/100000` with `x1 = ss * pin(0, adj, 50000)
        // / 100000` -- the same inset on all four edges. Evaluated as a
        // single rounded rational in `i128` so the corner radius is
        // never rounded before being scaled, which at this size is the
        // difference between a 5px and a 6px inset.
        PresetTextRect::RoundedCorner { adj } => {
            let ss_emu = i128::from(w_emu.min(h_emu));
            let a = i128::from(adj.clamp(0, 50_000));
            let il = round_emu(ss_emu * a * 29_289, 100_000 * 100_000);
            // Never past the box's own half-extent: a degenerate box
            // must shrink its rect to nothing, not invert it.
            let dx = il.min(round_emu(i128::from(w_emu), 2));
            let dy = il.min(round_emu(i128::from(h_emu), 2));
            (dx, dy, dx, dy)
        }
        // `l = wd4`, `r = 3w/4`, `t = hd4`, `b = 3h/4` -- one quarter in
        // from every edge.
        PresetTextRect::InscribedDiamond => {
            let dx = round_emu(i128::from(w_emu), 4);
            let dy = round_emu(i128::from(h_emu), 4);
            (dx, dy, dx, dy)
        }
        // `l = wd4`, `r = 3w/4`, `t = t`, `b = vc` -- the upper half.
        PresetTextRect::FlowChartMerge => {
            let dx = round_emu(i128::from(w_emu), 4);
            (dx, 0, dx, h_emu - round_emu(i128::from(h_emu), 2))
        }
        // `l = x1 = w*a/200000`, `r = x3 = x1 + wd2` (so the right INSET
        // is `w/2 - x1`), `t = vc`, `b = b` -- the lower half, in a
        // `w/2`-wide column starting at the apex-tracking `x1`.
        PresetTextRect::LowerTriangle { adj } => {
            let pinned = i128::from(adj.clamp(0, 100_000));
            let x1 = round_emu(i128::from(w_emu) * pinned, 200_000);
            let half_w = round_emu(i128::from(w_emu), 2);
            (
                x1,
                round_emu(i128::from(h_emu), 2),
                (half_w - x1).max(0),
                0,
            )
        }
        // `t = y1 = vc - h*a1/200000`, `b = y2 = vc + that` (so the top
        // and bottom insets are equal), `l = l`, and the right inset is
        // `w - x2 = dx1 - dx2` with `dx1 = ss*a2/100000` the head's
        // length and `dx2 = dx1*y1/hd2` how far into it the shaft's own
        // top edge reaches.
        PresetTextRect::RightArrow { adj1, adj2 } => {
            let ss_emu = w_emu.min(h_emu);
            // ECMA's own `maxAdj2 = 100000*w/ss` ceiling on `adj2`,
            // evaluated in the same integer arithmetic rather than
            // approximated: `a2 <= 100000*w/ss` is `a2*ss <= 100000*w`.
            let max_adj2 = round_emu(100_000 * i128::from(w_emu), i128::from(ss_emu).max(1));
            let a1 = i128::from(adj1.clamp(0, 100_000));
            let a2 = i128::from(i64::from(adj2).clamp(0, max_adj2));
            let dy1 = round_emu(i128::from(h_emu) * a1, 200_000);
            let y1 = round_emu(i128::from(h_emu), 2) - dy1;
            let dx1 = round_emu(i128::from(ss_emu) * a2, 100_000);
            let hd2 = round_emu(i128::from(h_emu), 2);
            let dx2 = round_emu(i128::from(y1) * i128::from(dx1), i128::from(hd2).max(1));
            (0, y1, (dx1 - dx2).max(0), y1)
        }
        // `r = ir = (x1 + r) / 2 = r - dx1 / 2` with `dx1 = ss * a / 100000` and `a` pinned to `maxAdj = 50000 * w / ss` as the outline pins it:
        // the right INSET is half the point's depth, `ss * a / 200000`; the other three edges are the box's own.
        PresetTextRect::HomePlate { adj } => {
            let ss_emu = w_emu.min(h_emu);
            let max_adj = round_emu(50_000 * i128::from(w_emu), i128::from(ss_emu).max(1));
            let a = i128::from(i64::from(adj).clamp(0, max_adj));
            (0, 0, round_emu(i128::from(ss_emu) * a, 200_000), 0)
        }
    }
}

/// ECMA-376's own documented default `adj` guide value for `smileyFace`
/// (`<a:avLst><a:gd name="adj" fmla="val 4653"/></a:avLst>` in the
/// preset's own real fetched `presetShapeDefinitions.xml` entry) — the
/// mouth curvature a shape whose `<a:avLst>` omits the guide rests at.
/// Unlike every other default in this module the guide it feeds is
/// *signed*: `smileyFace`'s own `pin -4653 adj 4653` constraint is
/// symmetric about zero, and a negative authored `adj` legitimately
/// draws a frown (see `xenon_raster::scene::PathKind::
/// smiley_mouth_points`).
const SMILEY_FACE_DEFAULT_ADJ: i32 = 4_653;

/// The default `adj` guide value for `chevron` — the notch/point depth a
/// shape whose `<a:avLst>` is empty rests at, as a fraction (in 100000ths)
/// of the shape's own **short** side.
///
/// **Provenance — measured first, spec-confirmed after**: every other
/// default in this module cites ECMA-376 / a `presetShapeDefinitions.xml`
/// copy up front. This one was originally pinned by *measurement* of a
/// real PowerPoint export -- `Test_Examples/pptx/lo_sd_tdf125551.pptx`
/// slide 1's own default-`adj` chevrons render their notch apex 44px deep
/// in an 89px-short-side box, i.e. `ss/2`, which `50000` reproduces and
/// the competing `w`-based reading (63.5px) does not. The real file was
/// obtained afterwards and states `<a:gd name="adj" fmla="val 50000"/>`,
/// confirming it. See `xenon_raster::scene::PathKind::Chevron`'s own doc
/// comment for the full two-stage account.
const CHEVRON_DEFAULT_ADJ: i32 = 50_000;

/// `homePlate`'s own `<a:avLst>` default `adj`: `50000` of the shape's short side, a point whose edges run at 45 degrees on a box at least as wide
/// as it is tall. Applied only when a shape authors no `adj` of its own.
///
/// **Measured, after being `16667`**: this arm was first written from a remembered `16667`, which no fixture could contradict --
/// `poi_45541_Footer.pptx` slide3 authors `25000`. `Test_Examples/pptx/poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide 9 draws four SmartArt
/// `homePlate`s with an empty `<a:avLst/>` (`ppt/diagrams/drawing1.xml`, rotated 180 degrees), and PowerPoint's export has their points at about 45
/// degrees where `16667` drew near-vertical slashes. The text rectangle it sets their lines in ([`PresetTextRect::HomePlate`]) tells the same story
/// to the pixel: the first box's second line is centred 12.0 px off the box's centre, which is `dx1 / 4` at `adj = 50000` (`dx1` = 48.2 px) and
/// would be 4 px at `16667`. The `maxAdj` bound (`50000 * w / ss`, in `xenon_raster::scene::PathKind::home_plate_points` and the rect below) is
/// not measured by anything in the corpus.
const HOME_PLATE_DEFAULT_ADJ: i32 = 50_000;

/// `rightBrace`'s own `<a:avLst>` default `adj1` — the corner radius as a
/// fraction of `ss = min(w, h)`. Both corpus decks author
/// `<a:prstGeom prst="rightBrace"><a:avLst/>` or an explicit
/// `adj2="50000"`, and the resulting corner radii measured off the
/// PowerPoint exports (4.0px in a 48x288px box, 2.0px in a 24x112px one)
/// are `8333/100000` of `ss` to within the exports' own half-pixel
/// rasterisation offset. See `xenon_raster::scene::
/// right_brace_local_points` for the full measurement table.
const RIGHT_BRACE_DEFAULT_ADJ1: i32 = 8_333;

/// `rightBrace`'s own `<a:avLst>` default `adj2` — the point's own height
/// as a fraction of `h`, i.e. a brace that points at its own vertical
/// centre. Confirmed directly: the one corpus brace that writes the guide
/// out explicitly (`poi_at.ecodesign.www_downloads_Vertiefungsvortrag_
/// elektronik.pptx` slide21) writes exactly `50000`, and both braces that
/// leave `<a:avLst/>` empty point at their own centre in the export.
const RIGHT_BRACE_DEFAULT_ADJ2: i32 = 50_000;

/// ECMA-376's own documented default `adj`/`adj1` guide value shared by
/// `snip1Rect`'s own single `adj` and `snip2SameRect`'s own `adj1`
/// (`<a:gd name="adj" fmla="val 16667"/>` / `<a:gd name="adj1" fmla="val
/// 16667"/>` respectively, in each preset's own real fetched
/// `presetShapeDefinitions.xml` entry) — the identical literal
/// [`ROUND_RECT_DEFAULT_ADJ`] already uses, a coincidence of ECMA-376's
/// own chosen numbers (both presets pick the same "~1/6" default corner
/// treatment), not a shared implementation constant reused across
/// unrelated presets.
const SNIP_DEFAULT_ADJ: i32 = 16_667;

/// `hexagon`'s own single `adj` guide default (`<a:gd name="adj"
/// fmla="val 25000"/>` in that preset's own real
/// `presetShapeDefinitions.xml` entry) — the notch inset, i.e. how far
/// in from each vertical edge the flat top/bottom edges begin, in raw
/// Pct1000 units of `ss = min(w,h)`. Its sibling `vf` guide is a fixed
/// shaping constant, not user-adjustable, and is folded into
/// `xenon_raster::scene::PathKind::hexagon_points`'s own exact `h/2`
/// vertical term rather than extracted here.
const HEXAGON_DEFAULT_ADJ: i32 = 25_000;

/// `star5`'s own `adj` guide default (`<a:gd name="adj" fmla="val
/// 19098"/>` in that preset's own real `presetShapeDefinitions.xml`
/// entry) — the inner-vertex radius as a fraction of the outer one, via
/// `iwd2 = */ swd2 a 50000`, so this default is `19098/50000 =
/// 0.381966 = 1/φ²`, the classic pentagram ratio. Its `hf`/`vf`
/// siblings are the same fixed stretch constants `pentagon` carries and
/// are likewise not extracted here.
const STAR5_DEFAULT_ADJ: i32 = 19_098;

/// `star4`'s own `adj` guide default (`<a:gd name="adj" fmla="val
/// 12500"/>`), the inner-vertex radius as a fraction of the outer one
/// via `iwd2 = */ wd2 a 50000`. Unrelated to [`STAR5_DEFAULT_ADJ`]:
/// ECMA picks a different default per star preset, and `star4` also has
/// no `hf`/`vf` stretch at all.
const STAR4_DEFAULT_ADJ: i32 = 12_500;

/// `triangle`'s own `adj` guide default (`val 50000`) — the apex's
/// horizontal position as a fraction of `w`, `pin 0 adj 100000`. Also
/// the value `flowChartExtract` is pinned to, since that preset declares
/// no `avLst` and its path is this one at exactly the default.
const TRIANGLE_DEFAULT_ADJ: i32 = 50_000;

/// `rightArrow`/`leftArrow`'s shared `adj1`/`adj2` default (`val 50000`
/// for both, in both presets). One constant because ECMA genuinely
/// declares the same literal four times; the two guides still mean
/// different things (shaft thickness as a fraction of `h`; head length
/// as a fraction of `ss`).
const ARROW_DEFAULT_ADJ: i32 = 50_000;

/// `star8`'s own `adj` guide default (`<a:gd name="adj" fmla="val
/// 37500"/>`), the inner-vertex radius as a fraction of the outer one
/// via `iwd2 = */ wd2 a 50000`. A third distinct value: each star preset
/// carries its own, so [`STAR5_DEFAULT_ADJ`]/[`STAR4_DEFAULT_ADJ`] must
/// not be reused here.
const STAR8_DEFAULT_ADJ: i32 = 37_500;

/// `sun`'s own `adj` guide default (`<a:gd name="adj" fmla="val
/// 25000"/>`), the disc's radius as a fraction of the box. Its guide is
/// `pin 12500 adj 46875` — a **non-zero floor**, unlike the star
/// family's `pin 0 adj 50000`, so a `sun` always keeps a visible disc.
const SUN_DEFAULT_ADJ: i32 = 25_000;

/// `bentUpArrow`'s own `adj1`/`adj2`/`adj3` default — all three are
/// `val 25000` in that preset's entry, so one constant serves all three
/// (shaft thickness, head half-width, head height, each a fraction of
/// `ss` under `pin 0 adjN 50000`). Named once rather than three times
/// because ECMA genuinely declares the same literal for each.
const BENT_UP_ARROW_DEFAULT_ADJ: i32 = 25_000;

/// `stripedRightArrow`'s own `adj1`/`adj2` default — both `val 50000`.
/// Same units caveat as [`BENT_UP_ARROW_DEFAULT_ADJ`]'s: identical
/// literals, different meanings (`adj1` is the shaft thickness as a
/// fraction of `h`; `adj2` the head length as a fraction of `ss`, capped
/// by the `w`-over-`ss` ceiling `maxAdj2 = */ 84375 w ss`).
const STRIPED_RIGHT_ARROW_DEFAULT_ADJ: i32 = 50_000;

/// `cloudCallout`'s own `adj1` default (`val -20833`) — the anchor's x
/// offset from centre as a fraction of `w`. Numerically identical to
/// [`WEDGE_CALLOUT_DEFAULT_ADJ1`] because ECMA gives the whole callout
/// family the same default anchor, and **deliberately unpinned** for the
/// same reason: a callout tail points at something outside the shape.
const CLOUD_CALLOUT_DEFAULT_ADJ1: i32 = -20_833;

/// `cloudCallout`'s own `adj2` default (`val 62500`) — the anchor's y
/// offset as a fraction of `h`, likewise unpinned. Shares its value with
/// [`WEDGE_CALLOUT_DEFAULT_ADJ2`] for the same reason.
const CLOUD_CALLOUT_DEFAULT_ADJ2: i32 = 62_500;

/// `pie`'s own `adj1` default (`<a:gd name="adj1" fmla="val 0"/>`) — the
/// sector's start angle. **Not a Pct1000 ratio** like every other default
/// above it: `pie` is the first preset this module maps whose adjustable
/// guides are *angles*, in ECMA-376's own 60000ths-of-a-degree unit, and
/// `stAng = pin 0 adj1 21599999` bounds them to just under one full turn
/// rather than to `50000`.
const PIE_DEFAULT_ST_ANG: i32 = 0;

/// `pie`'s own `adj2` default (`<a:gd name="adj2" fmla="val 16200000"/>`)
/// — the sector's end angle, `16200000 / 60000 = 270°`. With
/// [`PIE_DEFAULT_ST_ANG`] that makes an un-adjusted `pie` a
/// three-quarter wedge whose missing quadrant is the upper-right one
/// (screen y-down, so the sweep runs right → bottom → left → top).
const PIE_DEFAULT_EN_ANG: i32 = 16_200_000;

/// `donut`'s own `adj` guide default (`<a:gd name="adj" fmla="val
/// 25000"/>`) — the ring's width as a fraction of `ss = min(w,h)` via
/// `dr = */ ss a 100000`, so the default ring is a quarter of the
/// shorter side. `pin 0 adj 50000`, where the ceiling closes the hole
/// entirely.
const DONUT_DEFAULT_ADJ: i32 = 25_000;

/// `frame`'s own `adj1` guide default (`<a:gd name="adj1" fmla="val
/// 12500"/>`) — the border's width, in the same `ss` fraction
/// [`DONUT_DEFAULT_ADJ`] uses and with the same `pin 0 adj1 50000`
/// bound, but half the value: a picture frame's border is thinner than a
/// donut's ring.
const FRAME_DEFAULT_ADJ: i32 = 12_500;

/// `noSmoking`'s own `adj` guide default (`<a:gd name="adj" fmla="val
/// 18750"/>`) — the ring's width as a fraction of `ss`, in the same unit
/// and with the same `pin 0 adj 50000` bound [`DONUT_DEFAULT_ADJ`] uses.
/// This one value sets the *bar*'s width too: the preset derives the
/// bar's angular half-width from the same `dr`.
const NO_SMOKING_DEFAULT_ADJ: i32 = 18_750;

/// `blockArc`'s own `adj1` default (`val 10800000`) — the outer arc's
/// start angle, `180°` in ECMA's 60000ths-of-a-degree unit. Shares
/// [`PIE_DEFAULT_ST_ANG`]'s angle idiom, not the Pct1000 one.
const BLOCK_ARC_DEFAULT_ST_ANG: i32 = 10_800_000;

/// `blockArc`'s own `adj2` default (`val 0`) — the inner arc's start
/// angle. With `adj1` at `180°` this makes `sw11` negative, so `swAng`
/// wraps forward to `+180°` and the default `blockArc` is the *upper*
/// half-ring.
const BLOCK_ARC_DEFAULT_I_ST_ANG: i32 = 0;

/// `blockArc`'s own `adj3` default (`val 25000`) — the band's thickness
/// as a fraction of `ss`, the same unit and `pin 0 adj 50000` bound
/// [`DONUT_DEFAULT_ADJ`] uses, and the same value.
const BLOCK_ARC_DEFAULT_ADJ3: i32 = 25_000;

/// `wedgeRoundRectCallout`'s own `adj1` default (`val -20833`) — the
/// tail anchor's x offset from centre, as a fraction of `w`.
/// **Negative, and deliberately unpinned**: the anchor is normally
/// outside the shape, which is what a callout tail points *at*.
const WEDGE_CALLOUT_DEFAULT_ADJ1: i32 = -20_833;

/// `wedgeRoundRectCallout`'s own `adj2` default (`val 62500`) — the
/// anchor's y offset as a fraction of `h`, likewise unpinned.
const WEDGE_CALLOUT_DEFAULT_ADJ2: i32 = 62_500;

/// `wedgeRoundRectCallout`'s own `adj3` default (`val 16667`) — the
/// corner radius as a fraction of `ss`, the same `~1/6` literal
/// [`ROUND_RECT_DEFAULT_ADJ`] and [`PLAQUE_DEFAULT_ADJ`] carry.
const WEDGE_CALLOUT_DEFAULT_ADJ3: i32 = 16_667;

/// `mathNotEqual`'s own `adj1` default (`val 23520`) — each bar's
/// thickness as a fraction of `h`; `pin 0 adj1 50000`.
const MATH_NOT_EQUAL_DEFAULT_ADJ1: i32 = 23_520;

/// `mathNotEqual`'s own `adj2` default (`val 6600000`) — the slash's
/// angle in 60000ths of a degree from 3 o'clock, i.e. `110°`, which is
/// `20°` off vertical. `pin 4200000 adj2 6600000` bounds it to `±20°`,
/// so this default sits exactly on the upper limit.
const MATH_NOT_EQUAL_DEFAULT_ADJ2: i32 = 6_600_000;

/// `mathNotEqual`'s own `adj3` default (`val 11760`) — the gap between
/// the two bars, a fraction of `h`, pinned against the *derived*
/// `maxAdj3 = 100000 - 2·adj1` so the gap can never swallow them.
/// Exactly half [`MATH_NOT_EQUAL_DEFAULT_ADJ1`], which is why the
/// default glyph reads as evenly spaced.
const MATH_NOT_EQUAL_DEFAULT_ADJ3: i32 = 11_760;

/// `can`'s own `adj` default (`val 25000`) — the rim ellipse's depth as
/// a fraction of `ss`, via `y1 = */ ss a 200000` (note the `200000`, so
/// the default gives a semi-axis of `ss/8`, not `ss/4`). Its ceiling is
/// the derived `maxAdj = */ 50000 h ss`, not a fixed `50000`.
const CAN_DEFAULT_ADJ: i32 = 25_000;

/// `teardrop`'s own `adj` default (`val 100000`) — how far the point is
/// drawn out. Unusually, `100000` is the *neutral* value here rather
/// than a maximum (`pin 0 adj 200000`): at the default the point lands
/// exactly on the box's top-right corner, and larger values push it
/// outside the box.
const TEARDROP_DEFAULT_ADJ: i32 = 100_000;

/// `bevel`'s own `adj` default (`val 12500`) — the raised rim's width as
/// a fraction of `ss`, `pin 0 adj 50000`. The same value and unit
/// [`FRAME_DEFAULT_ADJ`] carries, for a related shape: `frame` cuts that
/// border out, `bevel` shades it.
const BEVEL_DEFAULT_ADJ: i32 = 12_500;

/// `plaque`'s own `adj` default (`val 16667`) — the concave corner
/// bite's radius as a fraction of `ss`. The same `~1/6` literal
/// [`ROUND_RECT_DEFAULT_ADJ`] carries, for the opposite visual effect:
/// `roundRect` rounds its corners outward, `plaque` cuts them inward.
const PLAQUE_DEFAULT_ADJ: i32 = 16_667;

/// `parallelogram`'s own `adj` default (`val 25000`) — the top edge's
/// rightward shift as a fraction of `ss`, via `x2 = */ ss a 100000`.
const PARALLELOGRAM_DEFAULT_ADJ: i32 = 25_000;

/// `corner`'s own `adj1`/`adj2` defaults (`val 50000` each) — the two
/// arm thicknesses, both fractions of `ss`. The same literal for both,
/// but they clamp against *different* derived ceilings
/// (`maxAdj1 = */ 100000 h ss`, `maxAdj2 = */ 100000 w ss`).
const CORNER_DEFAULT_ADJ: i32 = 50_000;

/// `diagStripe`'s own `adj` default (`val 50000`); `pin 0 adj 100000`.
/// The one preset in this group with no `ss` term at all.
const DIAG_STRIPE_DEFAULT_ADJ: i32 = 50_000;

/// `halfFrame`'s own `adj1`/`adj2` defaults (`val 33333` each). Unlike
/// [`CORNER_DEFAULT_ADJ`] these are genuinely coupled: `adj1`'s ceiling
/// is derived from `adj2`'s already-clamped value.
const HALF_FRAME_DEFAULT_ADJ: i32 = 33_333;

/// `notchedRightArrow`'s own `adj1`/`adj2` defaults (`val 50000` each) —
/// shaft thickness and head length. `adj1` pins against a plain
/// `100000`, `adj2` against `*/ 100000 w ss`.
const NOTCHED_RIGHT_ARROW_DEFAULT_ADJ: i32 = 50_000;

/// `bentConnector3`'s own `adj1` and `bentConnector5`'s own `adj1`/`adj2`/
/// `adj3` guide defaults (`<a:gd name="adj1" fmla="val 50000"/>` and its
/// siblings, in each preset's own real `presetShapeDefinitions.xml`
/// entry) -- the same literal [`CURVED_CONNECTOR_DEFAULT_ADJ`] already
/// uses for the `curvedConnector*` family, kept separate because the two
/// families are unrelated presets that merely share ECMA's own chosen
/// "halfway" default.
const BENT_CONNECTOR_DEFAULT_ADJ: i32 = 50_000;

/// ECMA-376's own documented default value for `snip2SameRect`'s own
/// *second* guide, `adj2` (`<a:gd name="adj2" fmla="val 0"/>` in the
/// preset's own real fetched `presetShapeDefinitions.xml` entry) — `0`,
/// deliberately *not* [`SNIP_DEFAULT_ADJ`]: an un-adjusted
/// `snip2SameRect` shape (the ordinary case, matching this ticket's own
/// confirmed-bug fixture, which authors `adj1=50000` but leaves `adj2`
/// at this default) shows sharp bottom corners and cut top corners only
/// — see `xenon_raster::scene::PathKind::Snip2SameRect`'s own doc
/// comment for why that asymmetry is the preset's own real, intended
/// "house/home-plate" appearance, not a bug.
const SNIP2SAME_DEFAULT_ADJ2: i32 = 0;

/// ECMA-376's own documented default guide value shared by every one of
/// `curvedConnector3`/`curvedConnector4`/`curvedConnector5`'s own `adj1`/
/// `adj2`/`adj3` guides (`<a:gd name="adj1" fmla="val 50000"/>`, etc., in
/// each preset's own `presetShapeDefinitions.xml` entry -- all three
/// numbered guides across all three presets share this identical literal,
/// confirmed by inspection, not assumed from `roundRect`'s own unrelated
/// `16667` default).
const CURVED_CONNECTOR_DEFAULT_ADJ: i32 = 50_000;

/// ECMA-376's own documented default `adj` guide value for `roundRect`
/// (`<a:avLst><a:gd name="adj" fmla="val 16667"/></a:avLst>` in the
/// preset's own `presetShapeDefinitions.xml` entry) — used whenever a
/// shape's own `<a:avLst>` omits the guide entirely, the ordinary case
/// for a corner radius PowerPoint's own UI leaves at its default (real
/// authored files typically omit `avLst`/`gd` altogether rather than
/// re-stating the default explicitly).
const ROUND_RECT_DEFAULT_ADJ: i32 = 16_667;

/// The raw `fmla="val N"` integer of the single `<a:gd name="adj" .../>`
/// guide inside `text`'s own `<a:avLst>` (`text` is the *whole* captured
/// `<a:prstGeom>...</a:prstGeom>` span, avLst children included — see
/// `prst_geom_kind`'s own `prst_geom_bytes` local variable for why the
/// full span, not just the opening tag, is what this module's
/// `UnknownBag` entries actually hold).
/// `None` if there is no `<a:gd name="adj"` substring at all (a shape
/// resting at the preset's own default — legal, not malformed) or the
/// `fmla` value found is not `val N` for some parseable integer `N`.
///
/// Only the `val N` formula operator (`ST_GeomGuideFormula`'s plain-
/// literal case) is recognized — ECMA-376's own preset shape definition
/// for `roundRect` declares its single `adj` guide's *default* this way
/// (`fmla="val 16667"`), and an authored override is expected to follow
/// the identical grammar (a plain literal, not a formula deriving `adj`
/// from some other guide — there is no other guide in this preset's own
/// tiny `avLst` for it to derive *from*). This ticket's own real-file
/// check (`Test_Examples/pptx/python-pptx_test_slides.pptx`'s two
/// `roundRect` shapes) only exercises the empty-`<a:avLst/>`, default-
/// value path — no real file with an explicit non-default `adj` override
/// was found to confirm the override grammar against, so that half rests
/// on ECMA-376's own spec text, not an observed file, an honest weaker
/// evidence tier than this module's `@prst`-string mappings above (each
/// of which *was* checked against a real `presetShapeDefinitions.xml`
/// copy). The other `ST_GeomGuideFormula` operators (`*/ `, `+-`, `pin`,
/// and the rest) exist to let one guide *derive* from another (e.g.
/// `xenon_raster::scene::PathKind::Dodecagon`'s own fixed `gdLst` guides,
/// on the raster-geometry side of this crate boundary) — parsing them
/// here would be speculative generality with no known real input to
/// exercise it, the same "no fabricated generality beyond what a real
/// file needs" discipline [`extract_own_attr`]'s own single-fixed-
/// attribute scope already follows.
fn extract_adj_guide_value(text: &str) -> Option<i32> {
    extract_named_adj_guide_value(text, "adj")
}

/// [`extract_adj_guide_value`], generalized to any named `<a:gd name="…">`
/// guide rather than only the literal `"adj"` -- round 6's own
/// `curvedConnector3`/`curvedConnector4`/`curvedConnector5` each carry
/// `adj1`/`adj2`/`adj3` guides (as many as the preset number implies one
/// fewer than) instead of `roundRect`'s single unnumbered `adj`, so this
/// module needs to look each one up by its own distinct name rather than
/// the one fixed string the original (now this function's own thin
/// `"adj"` wrapper) hardcoded. `name` is inserted into the search needle
/// verbatim (`format!(r#"<a:gd name="{name}""#)`) -- exact-match by
/// construction: `"adj"`'s own needle (`<a:gd name="adj"`) cannot
/// accidentally match `<a:gd name="adj1"` because the literal closing
/// quote right after `name`'s own characters would have to align with
/// `adj1`'s own `1` instead, which it does not.
///
/// Same evidence-tier caveat [`extract_adj_guide_value`]'s own original
/// doc comment already states for `roundRect`'s `adj`: only the plain
/// `val N` formula operator is recognized (an authored override using any
/// other `ST_GeomGuideFormula` operator is not parsed here), and `N` may
/// be negative (`rest[..value_end].trim().parse::<i32>()` accepts a
/// leading `-` the same way it always has) -- `curvedConnector3`/`5`'s own
/// real fixture (`Test_Examples/pptx/lo_oox_curvedConnectors.pptx`) is
/// exactly this: one of its two shapes authors a negative `adj1`.
fn extract_named_adj_guide_value(text: &str, name: &str) -> Option<i32> {
    let needle_start = format!(r#"<a:gd name="{name}""#);
    let gd_start = text.find(&needle_start)?;
    let tag_end = text[gd_start..].find('>')? + gd_start;
    let tag_text = &text[gd_start..tag_end];
    let needle = "fmla=\"val ";
    let fmla_start = tag_text.find(needle)? + needle.len();
    let rest = &tag_text[fmla_start..];
    let value_end = rest.find('"')?;
    rest[..value_end].trim().parse::<i32>().ok()
}

/// [`prst_geom_kind`], defaulted to [`PathKind::Rect`] when absent or
/// unparseable — the convenience callers building a `(id, PathKind)`
/// table actually want (no `prstGeom` is not a failure, just "rect").
#[must_use]
pub fn shape_path_kind(sp_pr_bag: &UnknownBag) -> PathKind {
    prst_geom_kind(sp_pr_bag).unwrap_or(PathKind::Rect)
}

/// PowerPoint's oblique-camera skew fraction: the fraction of
/// `a:sp3d/@extrusionH` by which an `a:camera prst="oblique*"` displaces
/// the extruded back face in screen space, along the unit vector the
/// preset's own compass name names ([`oblique_camera_direction`]).
///
/// **Measured against PowerPoint, not taken from the standard.**
/// ECMA-376 20.1.10.47 (`ST_PresetCameraType`) enumerates the nine
/// `oblique*` cameras by name and gives a projection matrix for none of
/// them, so this constant cannot be read off the spec. It comes from
/// single-shape probe decks -- one `prstGeom prst="rect"` carrying
/// `prstMaterial="legacyWireframe"`, which makes PowerPoint draw the
/// bare wireframe so every edge's position is directly measurable --
/// exported through PowerPoint's own COM `Slide.Export`, with each
/// stroke's centre recovered to sub-pixel accuracy from its
/// antialiasing coverage:
///
/// * Across `extrusionH` = 0.5in / 1in / 2in / 3in, the back face's
///   displacement is linear through the origin (least-squares intercept
///   -0.19px on offsets of 10.07/20.07/41.07/61.07px).
/// * Re-exporting one slide at 1x / 2x / 4x pixel dimensions shrinks the
///   rasterizer's own half-pixel quantization four-fold, and the
///   recovered fraction converges: 0.30105, 0.30020, 0.30000.
///
/// So the value is exactly three tenths, not a fit rounded to look tidy.
///
/// **Deliberately not modelled: the ~1.2px silhouette outset.**
/// PowerPoint's 3-D compositor also paints the whole figure very
/// slightly larger than its authored box (front-left edge at 248.87px
/// where the flat 2-D rectangle's own left edge is 250.10px). That is
/// *not* geometry: re-measured across the same 1x/2x/4x exports the
/// outset goes 1.24px / 1.71px / 2.94px, which is neither constant in
/// device pixels (a fixed pad) nor proportional to them (an EMU outset)
/// -- it is a resolution-dependent artifact of that compositor's own
/// resampling. An ordinary 2-D rectangle on the identical slide has no
/// outset at all (`p09`: PowerPoint and this engine agree exactly), so
/// nothing here is compensating for it. Reproducing it would mean
/// hard-coding a constant fitted to one export resolution, so this
/// engine draws the wireframe on the authored geometry and leaves the
/// sub-pixel difference standing.
const OBLIQUE_SKEW: f64 = 0.30;

/// The screen-space unit direction an `a:camera prst="oblique*"` sends
/// the extruded back face, `+x` right and `+y` down; `None` for every
/// non-oblique preset camera.
///
/// The `oblique*` family is a **pure skew**, which is what makes a
/// wireframe expressible as flat 2-D geometry at all: in every measured
/// export the front face stays an axis-aligned rectangle at exactly its
/// authored size and the back face is a plain translation of it -- no
/// foreshortening, no perspective divide, no rotation. A rotating camera
/// (`isometric*`, `perspective*`, `orthographicFront`) is a different
/// projection entirely and returns `None` here, leaving the shape its
/// flat outline (which is what PowerPoint itself draws for
/// `orthographicFront` -- probe `p08`, byte-identical to the same slide
/// with no extrusion at all, since the extrusion runs straight away from
/// the viewer).
///
/// **Eight of the nine directions are measured, not inferred from the
/// names** — one probe deck per camera, each differing from the next
/// only in the `@prst` string, each predicted back-face corner landing
/// within 0.5px of the exported one. The diagonals displace by the
/// *same* amount on both axes rather than a full skew step per axis, so
/// the vector is genuinely normalized (`obliqueTopLeft` moves 40.86px on
/// each axis, `obliqueTop` 57.92px on one — the 1/sqrt(2) ratio, not
/// 1:1), which is the part a compass name alone would have got wrong.
///
/// `obliqueFront` is the exception and is **not** measured: PowerPoint's
/// own COM `Slide.Export` fails that one deck with
/// `HRESULT 0x80070570` on repeated attempts while all eight siblings
/// export cleanly, so no ground truth for it exists here. Its `(0.0,
/// 0.0)` below is therefore reasoned, not observed — a camera looking
/// straight down the extrusion axis projects the back face onto the
/// front one — and it lands on the same "front outline only" path an
/// absent `@extrusionH` already takes, which is also exactly what
/// PowerPoint does draw for the analogous non-oblique
/// `orthographicFront` (probe `p08`).
fn oblique_camera_direction(prst: &str) -> Option<(f64, f64)> {
    const D: f64 = std::f64::consts::FRAC_1_SQRT_2;
    Some(match prst {
        "obliqueTopLeft" => (-D, -D),
        "obliqueTop" => (0.0, -1.0),
        "obliqueTopRight" => (D, -D),
        "obliqueLeft" => (-1.0, 0.0),
        "obliqueFront" => (0.0, 0.0),
        "obliqueRight" => (1.0, 0.0),
        "obliqueBottomLeft" => (-D, D),
        "obliqueBottom" => (0.0, 1.0),
        "obliqueBottomRight" => (D, D),
        _ => return None,
    })
}

/// The `@prst` of the `a:camera` inside an already-captured `a:scene3d`
/// span. Same raw-`str` scan of a bag entry this module uses everywhere
/// else; `a:scene3d`'s content model (ECMA-376 20.1.4.1.5) makes
/// `a:camera` its required first child.
fn scene3d_camera_prst(scene3d_text: &str) -> Option<String> {
    let tag = scene3d_text.find("<a:camera")?;
    extract_own_attr(scene3d_text, tag, "prst")
}

/// The raw bytes of `p:spPr`'s own `name` child, as `str` — the shared
/// prologue of every bag scan in this module.
fn sp_pr_child_text<'a>(sp_pr_bag: &'a UnknownBag, name: &[u8]) -> Option<&'a str> {
    let bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(name))
        .map(|e| e.bytes.as_slice())?;
    std::str::from_utf8(bytes).ok()
}

/// A shape's `p:spPr/a:sp3d[@prstMaterial="legacyWireframe"]` extruded
/// **wireframe**, as the flat [`PathKind::CustomPolygon`] that paints it:
/// the front outline, the extruded back outline, and one connecting edge
/// per corner — every contour `fill="none"`, so the shape's own resolved
/// fill is suppressed by the geometry itself rather than by a separate
/// gate. `None` for every shape outside the disclosed scope below, which
/// leaves the pre-existing `prstGeom`/`custGeom` kinds untouched.
///
/// **What `legacyWireframe` means, measured.** ECMA-376's
/// `ST_PresetMaterialType` lists the value and describes it only in
/// prose. Probe decks exported through PowerPoint's own COM
/// `Slide.Export` pin down three separate rules:
///
/// * The material suppresses the **fill** — the surfaces are never
///   shaded, only the edges are drawn. True even at `extrusionH` absent
///   (`p01`) and under a non-oblique camera (`p08`); a `matte` material
///   on the otherwise identical slide paints a full shaded solid
///   (`p07`, 170k ink pixels against `p01`'s 3k).
/// * `a:sp3d` is **inert without an `a:scene3d` sibling**. Probes `p09`
///   and `p11` drop the `a:scene3d` element and keep the identical
///   `a:sp3d`; PowerPoint paints an ordinary filled 2-D rectangle, at
///   exactly the authored box. Hence the `a:scene3d` lookup below is a
///   requirement, not documentation.
/// * Every edge is drawn, including the ones a solid model would hide:
///   all four back-face edges and all four corner connectors are
///   present at full length (both left verticals span the full 305px
///   face height). There is no hidden-surface removal to implement.
///
/// **Disclosed scope — `prstGeom prst="rect"` only.** The wireframe of
/// any other geometry needs that geometry's own outline as an explicit
/// vertex run, and for a curve PowerPoint tessellates it and draws a
/// connector at *every* tessellated vertex (probe `p10`, an `ellipse`,
/// comes back as a dense hatched band, not four edges) — which for a
/// 64-vertex silhouette needs 64 + 64 + 128 points against
/// [`CUSTOM_POLYGON_MAX_POINTS`]'s 64. So a non-`rect` wireframe keeps
/// its current appearance rather than getting a plausible wrong one. The
/// corpus authors exactly one `legacyWireframe` shape
/// (`Test_Examples/pptx/lo_oox_Scene3d_material_wireframe.pptx`) and it
/// is a `rect`.
///
/// `axis_aligned` is the shape's own "no rotation, no flip" flag. The
/// extrusion offset is a **screen-space** displacement (the camera is a
/// property of the scene, not of the shape), but this variant's vertices
/// are expressed in the shape's own local frame and are mapped through
/// its device quad — so under rotation the offset would rotate with the
/// shape, which is wrong. A rotated wireframe therefore keeps the front
/// outline only: still unfilled, which is the larger and
/// rotation-independent half of the behaviour.
#[must_use]
pub fn scene3d_wireframe_kind(
    sp_pr_bag: &UnknownBag,
    ext_emu: (i64, i64),
    axis_aligned: bool,
) -> Option<CustomPath> {
    let sp3d = sp_pr_child_text(sp_pr_bag, b"sp3d")?;
    if extract_own_attr(sp3d, 0, "prstMaterial")? != "legacyWireframe" {
        return None;
    }
    // Inert without a scene (probes `p09`/`p11`, above) -- the value is
    // never read, only its presence.
    let scene3d = sp_pr_child_text(sp_pr_bag, b"scene3d")?;
    // `prstGeom` resolving to `PathKind::Rect` is not the same question:
    // that is also every *unrecognized* preset's fallback, so it would
    // hand a `pentagon`'s wireframe a rectangle's outline. Read the
    // literal `@prst`.
    if extract_own_attr(sp_pr_child_text(sp_pr_bag, b"prstGeom")?, 0, "prst")? != "rect" {
        return None;
    }
    let (cx, cy) = ext_emu;
    if cx <= 0 || cy <= 0 {
        return None;
    }

    /// The shape's own box, as the x100_000 fractions
    /// [`PathKind::CustomPolygon`] stores, clockwise from top-left.
    const FRONT: [(i32, i32); 4] = [(0, 0), (100_000, 0), (100_000, 100_000), (0, 100_000)];
    let blank = CustomContour {
        len: 0,
        sub: 0,
        fill: PathFillMode::None,
        stroke: false,
        closed: false,
    };
    let mut pts = [(0i32, 0i32); CUSTOM_POLYGON_MAX_POINTS];
    let mut contours = [blank; CUSTOM_POLYGON_MAX_CONTOURS];
    pts[..FRONT.len()].copy_from_slice(&FRONT);
    contours[0] = CustomContour {
        len: 4,
        sub: 0,
        fill: PathFillMode::None,
        stroke: true,
        closed: true,
    };
    let mut n_pts = FRONT.len();
    let mut n_contours = 1usize;

    if let Some((fx, fy)) = axis_aligned
        .then(|| extrusion_offset_fractions(scene3d, sp3d, cx, cy))
        .flatten()
    {
        // The back face: the same outline translated by the projected
        // extrusion. Its fractions fall outside `0..=100_000` (the box
        // it is offset out of), which `custom_polygon_local_points`
        // carries as-is into coordinates outside the centred `[-1,1]`
        // frame -- exactly the "ECMA permits coordinates outside the
        // box" case that conversion already documents.
        for (slot, &(x, y)) in pts[n_pts..].iter_mut().zip(FRONT.iter()) {
            *slot = (x + fx, y + fy);
        }
        contours[n_contours] = CustomContour {
            len: 4,
            sub: 1,
            fill: PathFillMode::None,
            stroke: true,
            closed: true,
        };
        n_pts += FRONT.len();
        n_contours += 1;
        // One connector per corner, each its own two-point **open**
        // contour so `stroke_open_contour` paints the single segment and
        // no closing edge back along itself.
        for (i, &(x, y)) in FRONT.iter().enumerate() {
            pts[n_pts] = (x, y);
            pts[n_pts + 1] = (x + fx, y + fy);
            contours[n_contours] = CustomContour {
                len: 2,
                #[allow(clippy::cast_possible_truncation)]
                sub: 2 + i as u8,
                fill: PathFillMode::None,
                stroke: true,
                closed: false,
            };
            n_pts += 2;
            n_contours += 1;
        }
    }
    debug_assert!(n_pts <= CUSTOM_POLYGON_MAX_POINTS && n_contours <= CUSTOM_POLYGON_MAX_CONTOURS);
    Some(CustomPath {
        pts: pts[..n_pts].to_vec(),
        contours: contours[..n_contours].to_vec(),
    })
}

/// The extruded back face's displacement, as the x100_000 fractions of
/// the shape's own `cx`/`cy` that [`PathKind::CustomPolygon`] stores.
///
/// `None` when the camera is not one of the nine `oblique*` presets
/// ([`oblique_camera_direction`]), when `@extrusionH` is absent, zero or
/// unparseable, or when the projected displacement rounds to nothing on
/// both axes — every one of which means "draw the front outline only",
/// the caller's own fall-through.
fn extrusion_offset_fractions(
    scene3d_text: &str,
    sp3d_text: &str,
    cx: i64,
    cy: i64,
) -> Option<(i32, i32)> {
    let depth_emu: i64 = extract_own_attr(sp3d_text, 0, "extrusionH")?.parse().ok()?;
    if depth_emu <= 0 {
        return None;
    }
    let (ux, uy) = oblique_camera_direction(&scene3d_camera_prst(scene3d_text)?)?;
    // One f64 step, and only here: the diagonal cameras' own 1/sqrt(2)
    // is irrational, so there is no exact rational form for
    // `round_emu` to take. `extrusionH` is an EMU length, far inside
    // f64's exact-integer range.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let frac = |u: f64, extent: i64| -> i32 {
        (OBLIQUE_SKEW * depth_emu as f64 * u / extent as f64 * 100_000.0).round() as i32
    };
    let (fx, fy) = (frac(ux, cx), frac(uy, cy));
    ((fx, fy) != (0, 0)).then_some((fx, fy))
}

/// Scan a shape's `p:spPr` [`UnknownBag`] for its `a:custGeom` child
/// (`a:prstGeom`'s ECMA-376 choice-group sibling — a shape carries one
/// or the other, never both) and, when the custom geometry is a single
/// straight-line sub-path, map it to
/// [`PathKind::CustomPolygon`] carrying the path's own authored
/// vertices. `None` — the caller's pre-existing honest
/// [`PathKind::Rect`] bounding-box fallback — for everything outside
/// that scope.
///
/// **Disclosed scope.** The `<a:pathLst>` may contain any number of
/// `<a:path>` sub-paths, each carrying its own `fill`
/// ([`PathFillMode`]) and `stroke` attributes. Within a sub-path each
/// `a:moveTo` opens a **contour** that runs until the next `a:moveTo`;
/// `a:lnTo`, `a:cubicBezTo`, `a:quadBezTo` and `a:arcTo` extend it, the
/// two Beziers flattened into at least [`CUSTOM_CURVE_CHORDS`] straight
/// chords apiece and the arc into one chord per
/// [`xenon_raster::scene::CUSTOM_ARC_STEPS_60K`] step, both as many as keep
/// every chord within [`CUSTOM_FLATNESS_EMU`] of its curve ([`curve_chords`],
/// [`custom_arc_step_60k`]). Several
/// contours inside ONE `<a:path>` are a hole, filled together under
/// nonzero winding; several `<a:path>` elements are independent
/// overlays. The result is a
/// [`PathKind::CustomPolygon`] carrying every contour plus the sub-path
/// it belongs to ([`CustomContour`] documents why that grouping is
/// load-bearing and not merely bookkeeping).
///
/// Returns `None` — the caller's pre-existing honest
/// [`PathKind::Rect`] bounding-box fallback — rather than guessing, for:
///
/// * A curve op whose `<a:pt>` child count is not the 3 (`cubicBezTo`)
///   or 2 (`quadBezTo`) ECMA requires; reading past the op's own element
///   would silently borrow the next op's point and draw a plausible
///   wrong curve.
/// * An `a:arcTo` with a degenerate (non-positive) `wR`/`hR`: there is
///   no ellipse to sweep, and fabricating a chord across the gap would
///   be a plausible wrong answer.
/// * An unrecognized `fill`/`stroke` attribute token.
/// * A single contour with fewer than 3 vertices — no area at all.
///
/// A missing `<a:path w= h=>` local box is **not** in that list: ECMA
/// marks both attributes optional and every preset written out as
/// `custGeom` omits them, so an absent box falls back to the shape's own
/// extent.
///
/// Op-sequence details, each driven by real authored data:
/// an *unclosed* contour (the aascu layout's "Freeform 7") is accepted
/// and filled via its implicit close, exactly what real PowerPoint
/// renders, while its `closed` flag stays false so stroking does not add
/// a closing edge; a final `lnTo` back onto the start point (Freeform
/// 6/10) is deduplicated so the vertex list stays simple; an `a:lnTo`
/// *after* an `a:close` opens a new contour at the closed figure's own
/// start point (every `accent*Callout*`'s accent bar), and a contour
/// left with fewer than 2 vertices paints nothing and is dropped.
///
/// Vertices are converted to Pct1000-style x100_000 fractions of the
/// declared path box (the same raw unit `roundRect`'s own
/// `radius_pct1000` already uses), rounded to the nearest unit —
/// coordinates outside `[0, w]`/`[0, h]` (legal in ECMA) convert to
/// fractions outside `0..=100_000` and are carried as-is.
///
/// Same evidence tier as [`extract_adj_guide_value`]: a raw-`str` scan
/// of the already-captured bag entry (this module's own established
/// "scan the bag, no general XML parser" technique), correct for the
/// canonical single-quoted-free serialization every real-world producer
/// in this corpus emits, not a general XML parser.
#[must_use]
pub fn cust_geom_path(sp_pr_bag: &UnknownBag, ext_emu: (i64, i64)) -> Option<CustomPath> {
    // **Flatness, not a vertex budget.** A curve is flattened until every
    // chord lies within [`CUSTOM_FLATNESS_EMU`] of it: each Bezier by its own
    // size ([`curve_chords`]) and each `a:arcTo` by its own radius
    // ([`custom_arc_step_60k`]). The vertices live in a [`CustomPath`] side
    // table with no capacity, so nothing about how many arcs or contours a
    // shape has can make one of them coarser than another -- which the old
    // rule did: it tried one step for the whole shape, finest first, inside
    // a point and contour budget, and a shape that spent it was flattened
    // at the coarsest step (22.5 degrees). `lo_oox_tdf144742_funnel`'s
    // custGeom funnel (three arcs) and the twelve-contour purple arc of
    // `lo_sd_slide-section-test` slide 8 drew as polygons for that reason.
    // A small arc keeps the 5.625 degrees and a small curve the eight
    // chords it always had, so a shape with neither is untouched.
    cust_geom_path_flattened(sp_pr_bag, ext_emu)
}

/// [`cust_geom_path`]'s walk of the `a:custGeom` ops. Every rejection
/// reason in `cust_geom_path`'s own doc comment applies here.
fn cust_geom_path_flattened(sp_pr_bag: &UnknownBag, ext_emu: (i64, i64)) -> Option<CustomPath> {
    let cust_geom_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"custGeom".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(cust_geom_bytes).ok()?;

    // Every `<a:path>` sub-path, in document order. `find_path_element`
    // skips `<a:pathLst`'s own shared prefix by checking the delimiter
    // byte.
    let mut subpaths: Vec<(usize, usize, usize)> = Vec::new(); // (tag, body_start, body_end)
    let mut scan = 0usize;
    while let Some(tag) = find_path_element(text, scan) {
        let body_start = text[tag..].find('>')? + tag + 1;
        if text.as_bytes().get(body_start.wrapping_sub(2)) == Some(&b'/') {
            return None; // self-closing <a:path/>: no ops at all.
        }
        let body_end = text[body_start..].find("</a:path>")? + body_start;
        subpaths.push((tag, body_start, body_end));
        scan = body_end + "</a:path>".len();
    }
    if subpaths.is_empty() {
        return None; // an `a:custGeom` with no `<a:path>` at all.
    }

    // The path's own coordinate box. ECMA marks `w`/`h` **optional**, and
    // a preset written out as `custGeom` (which is how LibreOffice
    // exports every one of `Test_Examples/pptx/lo_sd_cshapes.pptx`'s 186
    // shapes) omits them entirely: its points are guide references
    // already living in the shape's own EMU space. So an absent box
    // falls back to the shape's own extent rather than rejecting the
    // shape, and the two cases then share one code path.
    //
    // When a box *is* declared, the guides below are built from it too,
    // not from the shape extent, so points and guides stay in one
    // consistent space. No file in this corpus mixes a declared path box
    // with guide-valued points; that combination would be the only case
    // where the choice is observable.
    // **`w`/`h` are per-`<a:path>` attributes, not per-shape.** ECMA puts
    // them on the sub-path, and real data genuinely varies them within one
    // shape: `flowChartInternalStorage` in `lo_sd_cshapes.pptx` draws its
    // body in a `w="1" h="1"` box and its two divider lines in a `w="8"
    // h="8"` one, so the dividers land at 1/8 of the shape. Reading the
    // box once from the first sub-path scaled those dividers by 8 and drew
    // a line seven shape-widths long across the slide -- visible in the
    // render before this was per-sub-path.
    //
    // So the box, and the guides built from it, are resolved inside the
    // sub-path loop below. `resolve_box` is that resolution: a declared
    // positive `w`/`h` wins, otherwise the shape's own extent. An absent
    // box is normal, not an error -- every preset written out as
    // `custGeom` omits it, its points being guide references already
    // living in the shape's own EMU space.
    // **The two axes default INDEPENDENTLY.** ECMA declares `w` and `h`
    // as separate optional attributes of `<a:path>`; neither one's
    // absence says anything about the other. This used to require BOTH
    // to be present and positive and otherwise fall back to the shape
    // extent for both, which silently discarded a declared axis whenever
    // its sibling was missing.
    //
    // Real fixture: `Test_Examples/pptx/poi_ArtisticEffectSample.pptx`'s
    // `slideLayout2.xml` shape "bk object 37" -- a vertical rule authored
    // `<a:path h="1146810">` with no `w` at all, drawing `moveTo 0,0` ->
    // `lnTo 0,1146416` inside a shape 567103 EMU tall. Dropping the
    // declared `h` divided that y by 567103 instead of 1146810 and drew
    // the rule 2.02x too long (measured 119px against PowerPoint's 60).
    let resolve_box = |tag: usize| -> Option<(i64, i64)> {
        let axis = |name: &str, fallback: i64| -> i64 {
            extract_own_attr(text, tag, name)
                .and_then(|v| v.parse::<i64>().ok())
                .filter(|&v| v > 0)
                .unwrap_or(fallback)
        };
        let (w, h) = (axis("w", ext_emu.0), axis("h", ext_emu.1));
        (w > 0 && h > 0).then_some((w, h))
    };

    // App K B.9's guide evaluator, shared with every preset: build the
    // built-ins from the coordinate box, apply `a:avLst` (the adjust
    // defaults) and then `a:gdLst` in document order, so a point may name
    // any guide either list defines. A shape with neither list still gets
    // the built-ins, which is exactly what a literal-coordinate freeform
    // needs (its points parse as integers and never consult the table).
    //
    // Built per sub-path because the built-ins (`w`, `h`, `hc`, `vc`,
    // `r`, `b`, `wd8`, …) are all derived from the box, so a sub-path
    // with its own box needs its own table for points and guides to stay
    // in one consistent space.
    let build_guides = |w: i64, h: i64| -> Option<Guides> {
        let mut guides = Guides::with_builtins(w, h);
        for section in ["avLst", "gdLst"] {
            // `None` here means the section is present but unparseable --
            // fail the whole shape. Treating that as "absent" would leave
            // later points naming guides that never got defined, which is
            // how a malformed guide list could silently become a wrong
            // outline instead of an honest bounding box.
            let gds = read_gd_list(text, section)?;
            guides.eval_gd_list(&gds)?;
        }
        Some(guides)
    };

    // x100_000 box fractions, nearest-unit rounding. f64 is exact here for
    // every plausible ST_Coordinate magnitude (|x| * 100_000 well below
    // 2^53). Applied per sub-path, against that sub-path's own box.
    #[allow(clippy::cast_possible_truncation)]
    let frac = |v: i64, denom: i64| -> Option<i32> {
        let f = (v as f64) * 100_000.0 / (denom as f64);
        let r = f.round();
        if r.abs() > f64::from(i32::MAX) {
            return None;
        }
        Some(r as i32)
    };

    // The same fraction from an UNROUNDED value, for an arc vertex.
    #[allow(clippy::cast_precision_loss)]
    let frac_f = |v: f64, denom: i64| -> Option<i32> {
        let r = (v * 100_000.0 / (denom as f64)).round();
        if r.abs() > f64::from(i32::MAX) {
            return None;
        }
        #[allow(clippy::cast_possible_truncation)]
        Some(r as i32)
    };

    // Walk every sub-path's ops in authored order. Only `moveTo`/`lnTo`/
    // `close` are in scope; any other op tag bails. Each `moveTo` starts
    // a **new contour** -- inside one `<a:path>` that means an additional
    // winding contour (a hole), across `<a:path>` elements it means an
    // independent overlay. `CustomContour::sub` records which, so the
    // two stay distinguishable downstream (that type's own doc comment
    // has the measured evidence for why the distinction is real).
    // Each entry is the point in BOTH spaces: its raw `ST_Coordinate`
    // value, and its x100_000 fraction of the contour's OWN sub-path box.
    // The fraction is what ships; the raw value is what Bezier flattening
    // needs, since a curve's control points must be interpolated in the
    // authored space rather than in per-sub-path fractions. Carrying them
    // in one vector is what keeps them from drifting out of step.
    let mut pts: Vec<PathVertex> = Vec::new();
    let mut contours: Vec<CustomContour> = Vec::new();
    // `flush!` resets the per-contour state after recording a contour,
    // which the *last* flush of each sub-path never reads again. That is
    // the point -- the reset is what makes the macro safe to call from
    // three sites -- so the dead final store is expected, not a bug.
    #[allow(unused_assignments)]
    for (sub_ix, &(tag, body_start, body_end)) in subpaths.iter().enumerate() {
        let (w, h) = resolve_box(tag)?;
        let guides = build_guides(w, h)?;
        // This sub-path's own raw -> fraction conversion, closed over its
        // own box (see `resolve_box`: the box is per-`<a:path>`).
        let to_frac = move |p: (i64, i64)| -> Option<(i32, i32)> {
            Some((frac(p.0, w)?, frac(p.1, h)?))
        };
        // The exact end of the last arc, while the path's current point is
        // still that arc's end: the next arc starts from it, not from its
        // rounded copy (see `arc_to_points_exact`).
        let mut arc_end: Option<(f64, f64)> = None;
        let fill = match extract_own_attr(text, tag, "fill").as_deref() {
            None | Some("norm") => PathFillMode::Norm,
            Some("none") => PathFillMode::None,
            Some("lighten") => PathFillMode::Lighten,
            Some("lightenLess") => PathFillMode::LightenLess,
            Some("darken") => PathFillMode::Darken,
            Some("darkenLess") => PathFillMode::DarkenLess,
            // An unknown `ST_PathFillMode` token: fail the shape rather
            // than silently painting it `norm`. Guessing here is exactly
            // the "plausible wrong answer" failure mode.
            Some(_) => return None,
        };
        // `ST_Boolean` admits all four spellings, and both appear in real
        // data: the catalogue writes `stroke="false"`, LibreOffice's own
        // export of it writes `stroke="0"`. Matching only one silently
        // strokes 23 contours that must not be stroked.
        let stroke = match extract_own_attr(text, tag, "stroke").as_deref() {
            None | Some("1" | "true") => true,
            Some("0" | "false") => false,
            Some(_) => return None,
        };

        let body = &text[body_start..body_end];
        // Vertex count of the contour currently being built, and whether
        // it authored an explicit `a:close`.
        let mut cur_len = 0usize;
        let mut cur_closed = false;
        let mut open = false;

        // Finish the contour under construction: drop a final `lnTo` that
        // lands exactly back on its own start point (an explicit closing
        // edge -- Freeform 6/10's authored form), then record it.
        macro_rules! flush {
            () => {
                if open {
                    let start = pts.len() - cur_len;
                    while cur_len > 1 && pts.last() == pts.get(start) {
                        pts.pop();
                        cur_len -= 1;
                    }
                    // A 1-vertex contour paints nothing at all; a lone
                    // `moveTo` is legal XML and simply contributes
                    // nothing, so drop it rather than failing the shape.
                    if cur_len < 2 {
                        pts.truncate(start);
                    } else {
                        #[allow(clippy::cast_possible_truncation)]
                        contours.push(CustomContour {
                            len: cur_len as u32,
                            sub: sub_ix as u8,
                            fill,
                            stroke,
                            closed: cur_closed,
                        });
                    }
                    open = false;
                    cur_len = 0;
                    cur_closed = false;
                }
            };
        }

        let mut idx = 0usize;
        while let Some(rel) = body[idx..].find("<a:") {
            let tag_start = idx + rel;
            let name_rest = &body[tag_start + 3..];
            if name_rest.starts_with("moveTo") {
                flush!();
                let (pt, after) = read_pt(body, tag_start, &guides)?;
                pts.push((pt, to_frac(pt)?));
                open = true;
                cur_len = 1;
                idx = after;
            } else if name_rest.starts_with("lnTo")
                || name_rest.starts_with("cubicBezTo")
                || name_rest.starts_with("quadBezTo")
                || name_rest.starts_with("arcTo")
            {
                if !open {
                    return None; // a draw op with no current point.
                }
                if cur_closed {
                    // ECMA-376: `a:close` resets the current point to the
                    // START of the figure it closed, so a draw op after a
                    // `close` is not malformed -- it begins a new contour
                    // from that start point. All six occurrences in this
                    // corpus are the `accentCallout*`/`accentBorderCallout*`
                    // accent bar, authored `moveTo P, close, lnTo Q`,
                    // which means the line P->Q (the degenerate one-point
                    // figure `close` closed paints nothing and is dropped).
                    // Rejecting the shape here instead cost six callouts.
                    let start_pt = pts[pts.len() - cur_len];
                    flush!();
                    pts.push(start_pt);
                    open = true;
                    cur_len = 1;
                }
                // The curve ops start from the path's existing current
                // point, which is the last vertex recorded.
                let p0 = pts.last()?.0;
                if name_rest.starts_with("lnTo") {
                    let (pt, after) = read_pt(body, tag_start, &guides)?;
                    pts.push((pt, to_frac(pt)?));
                    cur_len += 1;
                    idx = after;
                } else if name_rest.starts_with("cubicBezTo") {
                    let ([c1, c2, p3], after) =
                        read_op_pts::<3>(body, tag_start, "cubicBezTo", &guides)?;
                    let n = curve_chords(
                        emu_vec(p0, c1, c2, (w, h), ext_emu, 1),
                        emu_vec(c1, c2, p3, (w, h), ext_emu, 1),
                    );
                    flatten_cubic(p0, c1, c2, p3, (w, h), n, &mut pts)?;
                    cur_len += usize::try_from(n).ok()?;
                    idx = after;
                } else if name_rest.starts_with("arcTo") {
                    // `<a:arcTo wR= hR= stAng= swAng=/>` is attribute-only
                    // -- no `a:pt` children at all -- and every one of its
                    // four values is an `ST_AdjAngle`/`ST_AdjCoordinate`,
                    // so each resolves through `Guides::operand` exactly
                    // like a point coordinate. 275 of this corpus's 393
                    // `stAng` values are guide names rather than literals,
                    // so that shared reader is not an optimisation here,
                    // it is the only thing that makes most arcs resolvable.
                    let attr = |name: &str| -> Option<i64> {
                        guides.operand(&extract_own_attr(body, tag_start, name)?)
                    };
                    let (wr, hr) = (attr("wR")?, attr("hR")?);
                    let (st, sw) = (attr("stAng")?, attr("swAng")?);
                    let (st, sw) = (i32::try_from(st).ok()?, i32::try_from(sw).ok()?);
                    // The step this arc's own radius needs, in EMU.
                    let radius_emu = {
                        let along = |units: i64, axis: i64, ext: i64| -> i64 {
                            i64::try_from(i128::from(units) * i128::from(ext) / i128::from(axis))
                                .unwrap_or(i64::MAX)
                        };
                        along(wr, w, ext_emu.0).max(along(hr, h, ext_emu.1))
                    };
                    #[allow(clippy::cast_precision_loss)]
                    let start = arc_end
                        .filter(|&(x, y)| (round_f64_emu(x), round_f64_emu(y)) == p0)
                        .unwrap_or((p0.0 as f64, p0.1 as f64));
                    let arc =
                        arc_to_points_exact(wr, hr, st, sw, start, custom_arc_step_60k(radius_emu));
                    if arc.is_empty() {
                        return None; // degenerate radii: fail the shape, do not fake a chord
                    }
                    for &(x, y) in &arc {
                        let raw = (round_f64_emu(x), round_f64_emu(y));
                        pts.push((raw, (frac_f(x, w)?, frac_f(y, h)?)));
                        cur_len += 1;
                    }
                    arc_end = arc.last().copied();
                    idx = tag_start + 3;
                } else {
                    let ([c, p2], after) =
                        read_op_pts::<2>(body, tag_start, "quadBezTo", &guides)?;
                    // The quadratic's elevated cubic has both second
                    // differences equal to a third of its own (p0 - 2c + p2).
                    let third = emu_vec(p0, c, p2, (w, h), ext_emu, 3);
                    let n = curve_chords(third, third);
                    flatten_quad(p0, c, p2, (w, h), n, &mut pts)?;
                    cur_len += usize::try_from(n).ok()?;
                    idx = after;
                }
            } else if name_rest.starts_with("close") {
                if !open || cur_closed {
                    return None;
                }
                cur_closed = true;
                idx = tag_start + 3;
            } else if name_rest.starts_with("pt") {
                // A stray `<a:pt>` outside a moveTo/lnTo wrapper —
                // malformed for this scope (read_pt consumes the
                // well-formed ones).
                return None;
            } else {
                // arcTo / cubicBezTo / quadBezTo / anything unrecognized:
                // honest Rect fallback, never an approximated curve.
                return None;
            }
        }
        flush!();
    }

    if contours.is_empty() {
        return None;
    }
    // A shape whose *only* contour is a 2-vertex line has no AREA -- but
    // it does have LENGTH, and a stroked line segment is exactly what
    // real PowerPoint paints for one. `flush!` above already drops every
    // contour shorter than 2 vertices, so `len < 3` here means precisely
    // `len == 2`: reject it only when nothing could be painted from it at
    // all, i.e. when its own sub-path suppressed its stroke
    // (`<a:path stroke="0">`), leaving an arealess, strokeless figure.
    //
    // This rejection used to be unconditional, on the reasoning that a
    // degenerate freeform should keep the honest `Rect` fallback "rather
    // than painting a hairline where a box used to be". For a *filled*
    // degenerate path that holds. For a stroked one it inverts the
    // error: `Test_Examples/pptx/lo_sd_cshapes.pptx` slide1's `line`,
    // `lineInv` and `straightConnector1` are each one `<a:path>` of
    // `moveTo l,t` + `lnTo r,b` with no `stroke` attribute (so stroked by
    // ECMA default), and PowerPoint paints each as a thin diagonal --
    // measured 7% of the shape box inked. The `Rect` fallback painted a
    // solid 42x42 filled square over all three.
    if contours.len() == 1 && contours[0].len < 3 && !contours[0].stroke {
        return None;
    }

    // **The seam with `ring_contours`, now closed.** A sub-path that
    // both fills *and* carries more than one contour is a genuine hole:
    // its contours must reach the rasterizer as sub-paths of ONE path so
    // nonzero winding can cancel them. That primitive is
    // `xenon_raster::backend::RasterBackend::fill_quad_polygon_multi`,
    // and while it was absent this producer rejected such shapes rather
    // than let the painter fill the hole solid -- a plausible wrong
    // answer being worse than an honest bounding box.
    //
    // It is present now, and `crate::render`'s `CustomPolygon` arm
    // routes a multi-filled sub-path through it, so the rejection is
    // gone. What it was costing: eight `actionButton*` presets, and the
    // `custGeom` half of
    // `Test_Examples/pptx/lo_oox_tdf144742_funnel.pptx`, whose whole
    // point as a fixture is that PowerPoint draws it identically to the
    // `funnel` **preset** beside it.

    // `pts` is already in x100_000 fractions -- converted per point
    // against its own sub-path's box, which is the whole point of
    // `resolve_box` being inside the loop.
    Some(CustomPath {
        pts: pts.iter().map(|&(_, f)| f).collect(),
        contours,
    })
}

/// Find the next real `<a:path>` element start at or after `from` —
/// specifically NOT `<a:pathLst`, whose tag shares the same prefix: the
/// byte right after the name must end the name (space, `>`, or `/`).
fn find_path_element(text: &str, from: usize) -> Option<usize> {
    let mut idx = from;
    while let Some(rel) = text[idx..].find("<a:path") {
        let start = idx + rel;
        match text.as_bytes().get(start + 7) {
            Some(b' ' | b'>' | b'/') => return Some(start),
            _ => idx = start + 7,
        }
    }
    None
}

/// One `a:custGeom` path vertex in both spaces at once: its raw authored
/// `ST_Coordinate` value, and its x100_000 fraction of the owning
/// sub-path's own `<a:path w= h=>` box.
///
/// Both are carried because they serve different consumers -- the
/// fraction is what ships in [`PathKind::CustomPolygon`], while Bezier
/// flattening has to interpolate control points in the authored space
/// (a per-sub-path fraction is the wrong space to curve through, and
/// sub-paths in one shape genuinely use different boxes). Keeping them
/// in one tuple is what stops the two lists drifting out of step.
type PathVertex = ((i64, i64), (i32, i32));

/// The fewest straight chords an `a:cubicBezTo`/`a:quadBezTo` is flattened
/// into, however small it is.
///
/// **Measured, not chosen.** `lo_sd_cshapes.pptx` rendered against its
/// PowerPoint ground truth at 2/4/6/8/12/16 chords per curve:
///
/// | chords |  2   |  4   |  6   |  *8*  |  12  |  16  |
/// |--------|------|------|------|-------|------|------|
/// | score  |12.28 |12.04 |11.93 |*11.91*|11.90 |12.15 |
/// | SSIM   |.8169 |.8189 |.8206 |*.8210*|.8211 |.8175 |
///
/// Fidelity saturates at 8 on those small shapes — 12 differs by 0.01 score
/// and 0.0001 SSIM, which is noise — so 8 is the smallest value that costs
/// nothing, and a curve that small keeps it. **That table says nothing
/// about a large curve**, and it was never a statement that eight chords
/// are enough: a quarter circle 600 px in radius in eight chords is 3 px
/// off its curve. (16 scored WORSE only because 16 chords pushed
/// `curvedConnector5` and `doubleWave` past the vertex cap, which dropped
/// them to bounding boxes; the vertices have had no capacity since.)
/// [`curve_chords`] raises the count with the curve's size.
const CUSTOM_CURVE_CHORDS: i64 = 8;

/// The most chords one curve is given, so a pathological control net cannot
/// ask for millions of vertices.
const CUSTOM_CURVE_CHORDS_MAX: i64 = 512;

/// A second difference of a curve's control net (`a - 2b + c`), in EMU: the
/// path-unit vector scaled onto the shape (`ext_emu` over the sub-path's own
/// `(w, h)` box) and divided by `div`.
fn emu_vec(
    a: (i64, i64),
    b: (i64, i64),
    c: (i64, i64),
    (w, h): (i64, i64),
    ext_emu: (i64, i64),
    div: i64,
) -> (f64, f64) {
    #[allow(clippy::cast_precision_loss)]
    let axis = |a: i64, b: i64, c: i64, ext: i64, boxed: i64| -> f64 {
        (a - 2 * b + c) as f64 * ext as f64 / (boxed as f64 * div as f64)
    };
    (
        axis(a.0, b.0, c.0, ext_emu.0, w),
        axis(a.1, b.1, c.1, ext_emu.1, h),
    )
}

/// How many chords flatten a cubic Bezier to within [`CUSTOM_FLATNESS_EMU`]
/// of itself, given the two second differences `d1`, `d2` of its control net
/// in EMU (`p0 - 2 c1 + c2`, `c1 - 2 c2 + p3`).
///
/// A chord of `n` equal parameter steps leaves the curve by at most
/// `max|B''| / (8 n^2)`, and `|B''| <= 6 max(|d1|, |d2|)`, so
/// `n >= sqrt(3 max(|d1|, |d2|) / (4 flatness))`. Never fewer than
/// [`CUSTOM_CURVE_CHORDS`] and never more than [`CUSTOM_CURVE_CHORDS_MAX`].
/// Only `sqrt` and multiplications, which IEEE-754 rounds exactly, so the
/// count is the same on every platform.
fn curve_chords(d1: (f64, f64), d2: (f64, f64)) -> i64 {
    let mag = |d: (f64, f64)| (d.0 * d.0 + d.1 * d.1).sqrt();
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let need = (0.75 * mag(d1).max(mag(d2)) / CUSTOM_FLATNESS_EMU as f64)
        .sqrt()
        .ceil() as i64;
    need.clamp(CUSTOM_CURVE_CHORDS, CUSTOM_CURVE_CHORDS_MAX)
}

/// Flatten one cubic Bezier into `n` straight chords ([`curve_chords`]),
/// appending the chord *endpoints* (`t = 1/n .. 1`) — the start point is
/// the path's existing current point and is already recorded.
///
/// Evaluated as the Bernstein form scaled by `n^3` so the whole
/// computation is exact integer arithmetic, widened to `i128` before the
/// single divide through [`round_emu`] (App K B.46's one rounding site).
/// No `f64` touches this path, so the flattened outline is bit-identical
/// on every platform.
fn flatten_cubic(
    p0: (i64, i64),
    c1: (i64, i64),
    c2: (i64, i64),
    p3: (i64, i64),
    (w, h): (i64, i64),
    chords: i64,
    out: &mut Vec<PathVertex>,
) -> Option<()> {
    let n = i128::from(chords);
    let n3 = n * n * n;
    for k in 1..=chords {
        let k = i128::from(k);
        let u = n - k;
        let num = |a: i64, b: i64, c: i64, d: i64| -> i128 {
            u * u * u * i128::from(a)
                + 3 * u * u * k * i128::from(b)
                + 3 * u * k * k * i128::from(c)
                + k * k * k * i128::from(d)
        };
        push_curve_point(
            num(p0.0, c1.0, c2.0, p3.0),
            num(p0.1, c1.1, c2.1, p3.1),
            n3,
            (w, h),
            out,
        )?;
    }
    Some(())
}

/// Record one flattened curve vertex from its exact unreduced numerators.
///
/// The fraction is rounded **once**, straight from the exact rational
/// `num * 100_000 / (den * box)`. Rounding to a whole authored unit first
/// and scaling that would round twice, and on a small path box (`bevel`
/// declares `h="900"`) the intermediate quantum is 0.11% of the shape —
/// enough to pull a vertex visibly off its own curve. App K B.46's rule
/// is one rounding site per value, and this is why.
///
/// The raw value keeps its own separate rounding because it feeds the
/// next curve's start point; that is exact regardless, since at the final
/// chord the numerator is `den * endpoint` and divides through cleanly.
fn push_curve_point(
    num_x: i128,
    num_y: i128,
    den: i128,
    (w, h): (i64, i64),
    out: &mut Vec<PathVertex>,
) -> Option<()> {
    let frac_of = |num: i128, box_: i64| -> Option<i32> {
        let scaled = num.checked_mul(100_000)?;
        i32::try_from(round_emu(scaled, den.checked_mul(i128::from(box_))?)).ok()
    };
    let raw = (round_emu(num_x, den), round_emu(num_y, den));
    out.push((raw, (frac_of(num_x, w)?, frac_of(num_y, h)?)));
    Some(())
}

/// Flatten one **quadratic** Bezier by degree-elevating it to the cubic
/// that traces the identical curve, then reusing [`flatten_cubic`].
///
/// **This elevation is EXACT, not an approximation — do not "improve" it
/// into a bespoke quadratic evaluator.** Every quadratic Bezier *is* a
/// cubic one: with `c1 = (p0 + 2c)/3` and `c2 = (p2 + 2c)/3` the cubic
/// Bernstein polynomial reduces algebraically to the quadratic's own
/// `u^2 p0 + 2ut c + t^2 p2`, pointwise for every `t`, with no error term
/// (the same identity `crate::render`'s `stroke_open_contour` already
/// relies on to send straight segments through a cubic path builder, and
/// the one `PathKind::smiley_mouth_points` uses for the smiley's mouth).
///
/// The two thirds are never actually divided out: `3 * c1 = p0 + 2c`
/// cancels against the cubic's own `3u^2 t` coefficient, so the elevated
/// controls are passed pre-multiplied and the evaluation stays integral
/// with a single rounding at the end.
fn flatten_quad(
    p0: (i64, i64),
    c: (i64, i64),
    p2: (i64, i64),
    (w, h): (i64, i64),
    chords: i64,
    out: &mut Vec<PathVertex>,
) -> Option<()> {
    let n = i128::from(chords);
    let n3 = n * n * n;
    for k in 1..=chords {
        let k = i128::from(k);
        let u = n - k;
        // u^3*p0 + u^2*k*(p0 + 2c) + u*k^2*(p2 + 2c) + k^3*p2 -- the
        // cubic above with its two 3s cancelled against the elevated
        // controls' own denominators. Factoring `u + k = n` out of this
        // collapses it to `n * (u^2 p0 + 2uk c + k^2 p2)`, i.e. exactly
        // `n` times the quadratic's own Bernstein form over `n^2` -- the
        // algebraic identity that makes the elevation exact, and the one
        // `quad_bez_degree_elevation_is_exact_not_approximate` checks.
        let num = |a: i64, m: i64, b: i64| -> i128 {
            let (a, m, b) = (i128::from(a), i128::from(m), i128::from(b));
            u * u * u * a + u * u * k * (a + 2 * m) + u * k * k * (b + 2 * m) + k * k * k * b
        };
        push_curve_point(
            num(p0.0, c.0, p2.0),
            num(p0.1, c.1, p2.1),
            n3,
            (w, h),
            out,
        )?;
    }
    Some(())
}

/// Read exactly `N` `<a:pt>` children of the op element starting at
/// `op_start`, returning them and the index just past the op's own
/// closing tag.
///
/// Bounded to the op's own element span and asserting the exact child
/// count, so a malformed `<a:cubicBezTo>` carrying two points fails the
/// shape instead of silently stealing the next op's first point — which
/// would produce a plausible wrong curve rather than an obvious
/// bounding box.
fn read_op_pts<const N: usize>(
    body: &str,
    op_start: usize,
    op_name: &str,
    guides: &Guides,
) -> Option<([(i64, i64); N], usize)> {
    let open_end = body[op_start..].find('>')? + op_start + 1;
    let close = format!("</a:{op_name}>");
    let close_at = body[open_end..].find(&close)? + open_end;
    let span = &body[open_end..close_at];
    if span.matches("<a:pt").count() != N {
        return None;
    }
    let mut out = [(0i64, 0i64); N];
    let mut cursor = 0usize;
    for slot in &mut out {
        let (pt, after) = read_pt(span, cursor, guides)?;
        *slot = pt;
        cursor = after;
    }
    Some((out, close_at + close.len()))
}

/// Read the `<a:pt x=".." y=".."/>` inside a `moveTo`/`lnTo` op whose tag
/// starts at `op_start`; returns the parsed point and the index just past
/// the pt tag's own attribute span (enough for the caller's scan to make
/// forward progress without re-matching this same pt).
fn read_pt(body: &str, op_start: usize, guides: &Guides) -> Option<((i64, i64), usize)> {
    let pt_start = body[op_start..].find("<a:pt")? + op_start;
    // `ST_AdjCoordinate` is a union: either a literal number **or** a
    // guide name. `Guides::operand` accepts both, which is what lets one
    // reader serve hand-drawn freeforms (`x="4697"`) and presets written
    // out as custom geometry (`x="l"`, `y="x1"`) without branching.
    let x = guides.operand(&extract_own_attr(body, pt_start, "x")?)?;
    let y = guides.operand(&extract_own_attr(body, pt_start, "y")?)?;
    let pt_end = body[pt_start..].find('>')? + pt_start + 1;
    Some(((x, y), pt_end))
}

/// Every `<a:gd name= fmla=>` inside `text`'s own `<a:{section}>` element,
/// in document order. `None` when the section is absent (distinct from
/// present-but-empty, which yields an empty list and evaluates trivially).
fn read_gd_list(text: &str, section: &str) -> Option<Vec<(String, String)>> {
    // `<a:avLst` / `<a:gdLst`, requiring the delimiter byte so `avLst`
    // cannot match a longer name that merely starts the same way -- the
    // identical guard `find_path_element` uses for `<a:path` vs
    // `<a:pathLst`.
    let open = format!("<a:{section}");
    let Some(start) = text.match_indices(&open).find_map(|(i, _)| {
        matches!(text.as_bytes().get(i + open.len()), Some(b' ' | b'>' | b'/')).then_some(i)
    }) else {
        // Section absent entirely -- nothing to define, which is normal
        // (a literal-coordinate freeform has no guides at all).
        return Some(Vec::new());
    };
    let attrs_end = text[start..].find('>')? + start;
    if text.as_bytes().get(attrs_end.wrapping_sub(1)) == Some(&b'/') {
        return Some(Vec::new());
    }
    let close = format!("</a:{section}>");
    let end = text[attrs_end..].find(&close)? + attrs_end;
    let body = &text[attrs_end..end];
    let mut out = Vec::new();
    let mut idx = 0usize;
    while let Some(rel) = body[idx..].find("<a:gd ") {
        let gd = idx + rel;
        let name = extract_own_attr(body, gd, "name")?;
        let fmla = extract_own_attr(body, gd, "fmla")?;
        out.push((name, fmla));
        idx = body[gd..].find('>')? + gd + 1;
    }
    Some(out)
}

/// Every shape in `tree` whose `prstGeom` resolves to something other
/// than the default [`PathKind::Rect`] (i.e. currently: every `ellipse`)
/// — deliberately not a full `(id, kind)` table for every shape, since
/// [`xenon_raster::scene::build_scene_with_kinds`] already treats
/// "absent from the table" as `Rect`, so listing rect shapes explicitly
/// would be redundant work for the same result. Descends into groups
/// (a group's children may have their own `prstGeom` independent of the
/// group's).
///
/// Returns **two** tables, both keyed by [`ObjectId`]: the kinds, and the
/// [`CustomPath`] vertex data for the entries that are
/// [`PathKind::CustomPolygon`]. They are returned together, rather than
/// the paths being fetchable separately, because a `CustomPolygon` kind
/// whose path is missing from the side table paints nothing at all --
/// returning a pair makes it a compile error to take one and forget the
/// other.
#[must_use]
pub fn slide_path_kinds(
    tree: &ShapeTree,
) -> (Vec<(ObjectId, PathKind)>, Vec<(ObjectId, CustomPath)>) {
    let mut kinds = Vec::new();
    let mut paths = Vec::new();
    collect_kinds(&tree.shapes, &mut kinds, &mut paths);
    (kinds, paths)
}

/// What [`slide_path_kinds`] returns: the kinds, and the [`CustomPath`] vertex data of the entries that are [`PathKind::CustomPolygon`].
pub type PathKindTables = (Vec<(ObjectId, PathKind)>, Vec<(ObjectId, CustomPath)>);

/// [`slide_path_kinds`] for a slide whose placeholders inherit their geometry: a top-level `p:sp` or `p:pic` linked to a placeholder (`p:ph`)
/// whose own `p:spPr` has no `a:prstGeom` and no `a:custGeom` takes the `a:prstGeom` of its matching layout placeholder, else of the master's
/// (LR-A1 step 3, the same walk its `a:xfrm` takes through [`xenon_layout::placeholder::resolve_placeholder_xfrm`]). A shape with a geometry of
/// its own keeps it, even a plain `rect`.
///
/// **What the real file says.** `Test_Examples/pptx/lo_sd_customshape-bitmapfill-srcrect.pptx` slide 1 is one `p:pic` with `<p:ph idx="1"/>` and an
/// empty `p:spPr`; its layout's placeholder 1 is `prstGeom prst="roundRect"` with `adj` 10813, and PowerPoint's export, like LibreOffice's, clips the
/// picture to that rounded rectangle, where this engine read only the slide's own `p:spPr`, found nothing and drew it square-cornered (0.331 against
/// LibreOffice's 0.051). Only the preset half of the choice group is inherited here: an inherited `a:custGeom` would need the placeholder's
/// resolved extent for its guides and no fixture has one.
#[must_use]
pub fn slide_path_kinds_with_chain(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_tree: Option<&ShapeTree>,
) -> PathKindTables {
    let (mut kinds, paths) = slide_path_kinds(tree);
    for node in &tree.shapes {
        let (id, ph, sp_pr) = match node {
            ShapeNode::Shape(s) => (s.id, s.ph.as_ref(), s.sp_pr.as_ref()),
            ShapeNode::Picture(p) => (p.id, p.ph.as_ref(), p.sp_pr.as_ref()),
            ShapeNode::Connector(_) | ShapeNode::Group(_) | ShapeNode::GraphicFrame(_) => continue,
        };
        let Some(ph) = ph else {
            continue;
        };
        if sp_pr.is_some_and(|p| bag_has_own_geometry(&p.unknown)) {
            continue;
        }
        let inherited = resolve_placeholder_property(ph, layout_tree, master_tree, |candidate| {
            candidate
                .sp_pr
                .as_ref()
                .and_then(|p| prst_geom_kind(&p.unknown))
        });
        if let Some((kind, _level)) = inherited {
            if kind != PathKind::Rect {
                kinds.push((id, kind));
            }
        }
    }
    (kinds, paths)
}

/// Whether a `p:spPr` bag carries an `a:prstGeom` or an `a:custGeom` of its own.
fn bag_has_own_geometry(sp_pr_bag: &UnknownBag) -> bool {
    sp_pr_bag.entries().iter().any(|e| {
        matches!(
            element_local_name(&e.bytes),
            Some(b"prstGeom") | Some(b"custGeom")
        )
    })
}

/// A `p:spPr`'s own authored extent in EMU, or `(0, 0)` when it declares
/// no `a:xfrm`/`a:ext` (a placeholder inheriting its box from the
/// layout/master). `(0, 0)` makes [`cust_geom_path`]'s own
/// non-positive-box guard reject the shape, which is the honest outcome:
/// without an extent there is no coordinate space for guide-valued
/// points to resolve against.
fn sp_pr_ext_emu(sp_pr: &xenon_model::tree::SpPr) -> (i64, i64) {
    sp_pr
        .xfrm
        .as_ref()
        .and_then(|x| x.ext.as_ref())
        .map_or((0, 0), |e| (e.cx, e.cy))
}

/// Whether a `p:spPr`'s own transform leaves the shape's local axes
/// parallel to the slide's — no rotation and neither flip. A shape with
/// no `a:xfrm` at all inherits its box from the layout/master and
/// carries no rotation of its own, so it counts as axis-aligned.
///
/// [`scene3d_wireframe_kind`]'s own doc comment has why this gates the
/// extrusion: the offset is a screen-space displacement, and this
/// variant's vertices travel through the shape's own (rotated) device
/// quad.
fn sp_pr_axis_aligned(sp_pr: &xenon_model::tree::SpPr) -> bool {
    sp_pr
        .xfrm
        .as_ref()
        .is_none_or(|x| x.rot_60kdeg == 0 && !x.flip_h && !x.flip_v)
}

fn collect_kinds(
    nodes: &[ShapeNode],
    out: &mut Vec<(ObjectId, PathKind)>,
    paths: &mut Vec<(ObjectId, CustomPath)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    // `a:prstGeom` and `a:custGeom` are an ECMA choice
                    // group (one or the other, never both), so the
                    // `or_else` is a true either/or, not a precedence
                    // rule ([`cust_geom_path`]'s own doc comment has the
                    // custom-path slice's full disclosed scope).
                    //
                    // [`scene3d_wireframe_kind`] genuinely *is* a
                    // precedence rule, and comes first: it applies to a
                    // shape that already has a real `a:prstGeom`
                    // (`prst="rect"` is one of its own preconditions) and
                    // replaces that preset's plain filled outline with
                    // the unfilled extruded wireframe PowerPoint draws
                    // for `prstMaterial="legacyWireframe"` instead. It
                    // returns `None` for every other shape, so the
                    // pre-existing pair below is unaffected.
                    if let Some(wire) = scene3d_wireframe_kind(
                        &sp_pr.unknown,
                        sp_pr_ext_emu(sp_pr),
                        sp_pr_axis_aligned(sp_pr),
                    ) {
                        out.push((s.id, PathKind::CustomPolygon { id: s.id }));
                        paths.push((s.id, wire));
                    } else if let Some(kind) = prst_geom_kind(&sp_pr.unknown) {
                        if kind != PathKind::Rect {
                            out.push((s.id, kind));
                        }
                    } else if let Some(path) =
                        cust_geom_path(&sp_pr.unknown, sp_pr_ext_emu(sp_pr))
                    {
                        out.push((s.id, PathKind::CustomPolygon { id: s.id }));
                        paths.push((s.id, path));
                    }
                }
            }
            // `p:pic`'s own `p:spPr` carries a real `a:prstGeom` exactly
            // like `p:sp`'s/`p:cxnSp`'s own (this module's own doc
            // comment on [`Picture::sp_pr`] already says so) -- a picture
            // clipped to a non-rectangular outline (`prstGeom
            // prst="triangle"`, etc.) is real authored content, not an
            // edge case (`Test_Examples/pptx/lo_sd_tdf134174.pptx` slide1
            // is exactly this: a `p:pic` with `prstGeom prst="triangle"`).
            // Previously omitted here entirely -- every picture silently
            // got `PathKind::Rect` (this function's own "absent from the
            // table defaults to Rect" contract, [`slide_path_kinds`]'s own
            // doc comment), even when `xenon_raster::render`'s own paint
            // dispatch had a real clipped-image primitive ready and
            // waiting for a non-`Rect` kind that could never reach it.
            // Same "extract kind, skip the `Rect` default" shape as the
            // `Shape`/`Connector` arm above -- pictures share the
            // identical [`xenon_model::tree::SpPr`] type, so
            // [`prst_geom_kind`] needs no picture-specific variant.
            //
            // **`a:custGeom` too, for the same reason and by the same
            // either/or.** `p:pic`'s `p:spPr` is the identical
            // [`xenon_model::tree::SpPr`], so a picture may carry a
            // custom outline exactly as a `p:sp` may, and PowerPoint
            // clips the image to it exactly the same way. This arm was
            // written to mirror the `Shape`/`Connector` arm above but
            // resolved only the `prstGeom` half of that choice group, so
            // a `custGeom` picture fell through to the `Rect` default and
            // painted its full bounding box, unclipped -- the clipped-
            // image primitive was reachable for `prstGeom prst="ellipse"`
            // and unreachable for the same ellipse written as a path.
            //
            // Real fixture:
            // `Test_Examples/pptx/lo_sd_tdf153008-srcRect-smallNegBound.pptx`
            // slide1 "Picture 1" is a circle authored as `custGeom`
            // (one sub-path, `moveTo` + four `cubicBezTo` + `close`, 33
            // flattened vertices -- well inside the vertex budget). The
            // PowerPoint export paints the gear image clipped to that
            // circle; this painted the whole square, corners and all.
            ShapeNode::Picture(p) => {
                if let Some(sp_pr) = &p.sp_pr {
                    if let Some(kind) = prst_geom_kind(&sp_pr.unknown) {
                        if kind != PathKind::Rect {
                            out.push((p.id, kind));
                        }
                    } else if let Some(path) =
                        cust_geom_path(&sp_pr.unknown, sp_pr_ext_emu(sp_pr))
                    {
                        out.push((p.id, PathKind::CustomPolygon { id: p.id }));
                        paths.push((p.id, path));
                    }
                }
            }
            ShapeNode::Group(g) => collect_kinds(&g.children, out, paths),
            ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// Every [`ShapeNode::GraphicFrame`] id in `tree` (descending into groups)
/// -- shapes that must never receive a painted fill or stroke.
///
/// `CT_GraphicalObjectFrame` (ECMA's underlying type for `p:graphicFrame`)
/// has no `p:spPr` at all -- not "empty", *absent* -- so there is no
/// fill/line property a `GraphicFrame` could ever carry, in this deck or
/// any other (see [`xenon_model::tree::GraphicFrame`]'s own doc comment).
/// That is categorically different from e.g. [`ShapeNode::Picture`], whose
/// underlying `CT_Picture` *does* have a real `p:spPr` (this engine simply
/// doesn't resolve a picture's own stroke yet, a scoped-and-documented
/// gap elsewhere, not a structural impossibility) -- so only `GraphicFrame`
/// belongs in this list. A renderer that paints the resolved-geometry
/// hairline default for every shape regardless of kind (the pre-this-fix
/// behavior [`crate::render::render_slide_png_with_theme`] had) fabricates
/// pixels for a node type the model layer itself documents as paint-less;
/// this is the id list that lets the render path skip those shapes
/// specifically while still resolving (and exposing) their geometry.
#[must_use]
pub fn slide_unpaintable_ids(tree: &ShapeTree) -> Vec<ObjectId> {
    let mut out = Vec::new();
    collect_unpaintable(&tree.shapes, &mut out);
    out
}

fn collect_unpaintable(nodes: &[ShapeNode], out: &mut Vec<ObjectId>) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => out.push(gf.id),
            ShapeNode::Group(g) => collect_unpaintable(&g.children, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// Every object in `tree` that `p:cNvPr@hidden` marks as not displayed,
/// **including every descendant of a hidden group** — ECMA-376's
/// `hidden` is "specifies whether this DrawingML object shall be
/// displayed", and hiding a group necessarily hides what it contains.
///
/// Applied by the render path exactly the way
/// [`slide_unpaintable_ids`] already is: `retain`ed out of the scene
/// before it reaches the raster backend.
///
/// **Scope is painting, deliberately.** `hidden` is a *display*
/// property, not a deletion: the object still exists, still owns its
/// geometry, still round-trips byte-for-byte through the writer, and is
/// still reported by the model view and `inspect`. Only its pixels are
/// suppressed. Filtering it earlier — out of the lift, or out of
/// `xenon_layout`'s own transform walk — would make a hidden shape
/// vanish from the document model, which is a different and wrong claim.
///
/// The driving fixture is `Test_Examples/pptx/
/// lo_sd_hidden_group_shape.pptx`, whose whole slide is one
/// `<p:grpSp>` carrying `<p:cNvPr name="HiddenGroup" hidden="1"/>` around
/// a single red rectangle: PowerPoint renders a blank slide, and this
/// engine painted the rectangle. That is a correctness bug rather than a
/// fidelity gap — content the author explicitly hid was displayed — and
/// it scored 1.35 (rank 65 of 93, among the *best* fixtures in the
/// group) until the composite metric gained a `blur_abs` term, because
/// ground truth is blank so both ink masks were degenerate.
#[must_use]
pub fn slide_hidden_ids(tree: &ShapeTree) -> Vec<ObjectId> {
    let mut out = Vec::new();
    collect_hidden(&tree.shapes, false, &mut out);
    out
}

fn collect_hidden(nodes: &[ShapeNode], inherited: bool, out: &mut Vec<ObjectId>) {
    for node in nodes {
        let hidden = inherited
            || match node {
                ShapeNode::Shape(s) | ShapeNode::Connector(s) => cnvpr_hidden(&s.unknown),
                ShapeNode::Picture(p) => cnvpr_hidden(&p.unknown),
                ShapeNode::GraphicFrame(gf) => cnvpr_hidden(&gf.unknown),
                ShapeNode::Group(g) => cnvpr_hidden(&g.unknown),
            };
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if hidden {
                    out.push(s.id);
                }
            }
            ShapeNode::Picture(p) => {
                if hidden {
                    out.push(p.id);
                }
            }
            ShapeNode::GraphicFrame(gf) => {
                if hidden {
                    out.push(gf.id);
                }
            }
            ShapeNode::Group(g) => {
                if hidden {
                    out.push(g.id);
                }
                // `hidden` propagates down regardless of what a child
                // declares: a child cannot un-hide itself out of a hidden
                // parent, which is why this passes `hidden` rather than
                // `false`.
                collect_hidden(&g.children, hidden, out);
            }
        }
    }
}

/// Read `hidden` off the `p:cNvPr` inside a node's preserved
/// `p:nv*Pr` bag entry.
///
/// The non-visual properties element is unmodeled — it lives in the
/// shape's [`UnknownBag`] verbatim — so this is the same "scan the
/// already-captured bag entry" technique [`cust_geom_path`] uses, not a
/// general XML parser, and it reuses that function's own quote-aware
/// [`extract_own_attr`].
///
/// `ST_Boolean` admits four spellings; `1`/`true` hide. **Anything else,
/// including an unrecognized token, is treated as visible.** That
/// asymmetry is deliberate: erring toward *showing* content is
/// recoverable by eye, whereas silently hiding a shape because its flag
/// failed to parse would delete visible content with no signal.
fn cnvpr_hidden(bag: &UnknownBag) -> bool {
    bag.entries().iter().any(|e| {
        // Any of the five `p:nv*Pr` wrappers -- `nvSpPr`, `nvGrpSpPr`,
        // `nvPicPr`, `nvGraphicFramePr`, `nvCxnSpPr`. Matching on the
        // `nv` prefix and `Pr` suffix covers all five without listing
        // them, and no other preserved child has that shape.
        let Some(name) = element_local_name(&e.bytes) else {
            return false;
        };
        if !(name.starts_with(b"nv") && name.ends_with(b"Pr")) {
            return false;
        }
        let Ok(text) = std::str::from_utf8(&e.bytes) else {
            return false;
        };
        // The wrapper's own first `<p:cNvPr>` child is this object's.
        let Some(tag) = find_cnvpr_element(text) else {
            return false;
        };
        matches!(
            extract_own_attr(text, tag, "hidden").as_deref(),
            Some("1" | "true")
        )
    })
}

/// The first `<p:cNvPr>` element start in `text`, requiring the byte
/// after the name to end it so a longer name cannot match the prefix —
/// the identical guard [`find_path_element`] uses for `<a:path>` versus
/// `<a:pathLst>`.
fn find_cnvpr_element(text: &str) -> Option<usize> {
    let mut idx = 0usize;
    while let Some(rel) = text[idx..].find("<p:cNvPr") {
        let start = idx + rel;
        match text.as_bytes().get(start + 8) {
            Some(b' ' | b'>' | b'/') => return Some(start),
            _ => idx = start + 8,
        }
    }
    None
}

/// Recognized `a:graphicData@uri` for `p:oleObj`-bearing OLE/embedded-
/// object graphic frames (ECMA-376's own registered graphic-type URI for
/// this kind) — the one [`GraphicFrame`] "unpaintable" sub-kind (see
/// [`slide_unpaintable_ids`]'s own doc comment) SPEC-17's own asset-class
/// table calls for an explicit "framed placeholder (GraphicFrame bounds)"
/// instead of silence (its "OLE/embedded objects" row). Recognized purely
/// from this already-mined [`xenon_model::tree::GraphicRef::uri`] string —
/// never by inspecting the OLE payload itself, which stays preserved-
/// opaque per that same table row ("placeholder render = bounds + type
/// label from the relationship, never from parsing the payload").
///
/// [`GraphicFrame`]: xenon_model::tree::GraphicFrame
pub const OLE_OBJECT_GRAPHIC_DATA_URI: &str =
    "http://schemas.openxmlformats.org/presentationml/2006/ole";

/// Every [`ShapeNode::GraphicFrame`] id in `tree` (descending into groups)
/// whose own `graphic_ref.uri` is exactly [`OLE_OBJECT_GRAPHIC_DATA_URI`]
/// — a strict *subset* of [`slide_unpaintable_ids`]'s own return value
/// (every id returned here also appears there: every `GraphicFrame` is
/// unpaintable by the bare stroke/fill mechanism that function's own doc
/// comment explains, OLE-classified ones included). The render pipeline
/// (`xenon_core::render::resolve_slide_render_inputs`) uses this narrower
/// list to keep *these specific* shapes in the scene rather than dropping
/// them outright the way every other `GraphicFrame` kind still is, routing
/// them instead to `xenon_raster`'s own dedicated OLE-placeholder paint
/// step. A `graphic_ref` that is `None` or names some other URI (chart,
/// an unrecognized extension, an absent/unparseable
/// `a:graphicData@uri`, ...) is never returned here — those keep today's
/// pre-existing "resolved geometry, never painted" behavior completely
/// unchanged; this function's whole job is picking out the one sub-kind
/// this round adds explicit placeholder rendering for, not reclassifying
/// every `GraphicFrame` kind at once. (Tables and SmartArt diagrams,
/// once also in that never-painted remainder, each since gained their
/// own separate carve-out — [`slide_table_frame_ids`]/[`slide_tables`]
/// and [`slide_diagram_frames`] below.)
#[must_use]
pub fn slide_ole_object_ids(tree: &ShapeTree) -> Vec<ObjectId> {
    let mut out = Vec::new();
    collect_ole_objects(&tree.shapes, &mut out);
    out
}

fn collect_ole_objects(nodes: &[ShapeNode], out: &mut Vec<ObjectId>) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => {
                if gf
                    .graphic_ref
                    .as_ref()
                    .is_some_and(|r| r.uri == OLE_OBJECT_GRAPHIC_DATA_URI)
                {
                    out.push(gf.id);
                }
            }
            ShapeNode::Group(g) => collect_ole_objects(&g.children, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// Recognized `a:graphicData@uri` for `a:tbl`-bearing table graphic
/// frames (ECMA-376's own registered graphic-type URI for a DrawingML
/// table) — the *second* [`GraphicFrame`] "unpaintable" sub-kind (see
/// [`slide_unpaintable_ids`]'s own doc comment), mirroring
/// [`OLE_OBJECT_GRAPHIC_DATA_URI`]'s exact precedent one section up. Real
/// value confirmed against this project's own `Test_Examples/pptx/
/// python-pptx_test_slides.pptx` slide1 "Table 15" shape's raw XML (see
/// `crate::table`'s own module doc comment for the full fixture excerpt).
///
/// [`GraphicFrame`]: xenon_model::tree::GraphicFrame
pub const TABLE_GRAPHIC_DATA_URI: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/table";

/// Every [`ShapeNode::GraphicFrame`] id in `tree` (descending into groups)
/// whose own `graphic_ref.uri` is exactly [`TABLE_GRAPHIC_DATA_URI`] —
/// same "strict subset of [`slide_unpaintable_ids`]" relationship, same
/// group-descending walk, same URI-only classification (never re-parses
/// `a:tbl` itself to decide membership) as [`slide_ole_object_ids`]. Used
/// by [`crate::render::resolve_slide_render_inputs`] to keep a table
/// frame's own resolved geometry in the scene it hands to the raster
/// backend, the same "carve this sub-kind out of the blanket unpaintable
/// filter" mechanism [`slide_ole_object_ids`] already established —
/// **unlike** OLE frames, a table frame carved out this way still never
/// receives its own fill/stroke/glyph runs (nothing keys off `gf.id`
/// itself for paint purposes): this list exists purely so the frame's own
/// bounding box stays inspectable in [`xenon_layout::scene::
/// ResolvedScene`] for [`slide_tables`]'s own caller to anchor a table's
/// synthesized per-cell shapes against ([`crate::render`]'s own table
/// paint code does the actual cell synthesis + painting, keyed by
/// brand-new per-cell ids, never `gf.id`).
#[must_use]
pub fn slide_table_frame_ids(tree: &ShapeTree) -> Vec<ObjectId> {
    let mut out = Vec::new();
    collect_table_frames(&tree.shapes, &mut out);
    out
}

fn collect_table_frames(nodes: &[ShapeNode], out: &mut Vec<ObjectId>) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => {
                if gf
                    .graphic_ref
                    .as_ref()
                    .is_some_and(|r| r.uri == TABLE_GRAPHIC_DATA_URI)
                {
                    out.push(gf.id);
                }
            }
            ShapeNode::Group(g) => collect_table_frames(&g.children, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// Every real, parseable table on `tree` (descending into groups): the
/// [`slide_table_frame_ids`] classification, joined against
/// [`crate::table::table_in_graphic_frame_bag`]'s own scan of each
/// matching frame's `unknown` bag — a strict *subset* of
/// [`slide_table_frame_ids`]'s own return value (a table-URI frame whose
/// `a:tbl` itself fails to parse, e.g. a `tblGrid` with zero `gridCol`
/// entries, is classified but contributes nothing here — see
/// [`crate::table::table_in_graphic_frame_bag`]'s own doc comment for
/// exactly when that happens). This is the one function [`crate::render`]
/// actually needs real table *content* from, not just an id list —
/// [`slide_table_frame_ids`] stays a separate, narrower function anyway
/// (mirroring [`slide_ole_object_ids`]'s own id-only shape) since the
/// render path's unpaintable-filter carve-out only ever needs ids, and
/// keeping the two walks separate means a future caller that only needs
/// classification never pays for content extraction it does not want.
#[must_use]
pub fn slide_tables(tree: &ShapeTree) -> Vec<(ObjectId, RawTable)> {
    let mut out = Vec::new();
    collect_tables(&tree.shapes, &mut out);
    out
}

fn collect_tables(nodes: &[ShapeNode], out: &mut Vec<(ObjectId, RawTable)>) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => {
                let is_table = gf
                    .graphic_ref
                    .as_ref()
                    .is_some_and(|r| r.uri == TABLE_GRAPHIC_DATA_URI);
                if is_table {
                    if let Some(table) = table_in_graphic_frame_bag(&gf.unknown) {
                        out.push((gf.id, table));
                    }
                }
            }
            ShapeNode::Group(g) => collect_tables(&g.children, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// Recognized `a:graphicData@uri` for SmartArt/DrawingML-diagram graphic
/// frames (ECMA-376's own registered graphic-type URI for `dgm:relIds`
/// content) — the *third* [`GraphicFrame`] sub-kind carved out of
/// [`slide_unpaintable_ids`]'s blanket filter, mirroring
/// [`OLE_OBJECT_GRAPHIC_DATA_URI`]'s/[`TABLE_GRAPHIC_DATA_URI`]'s exact
/// precedent. Real value confirmed against this project's own
/// `Test_Examples/pptx/lo_oox_smartart-groupshape.pptx` slide1 "Diagram
/// 3" frame's raw XML (see [`crate::diagram`]'s own module doc comment
/// for the full fixture account).
///
/// [`GraphicFrame`]: xenon_model::tree::GraphicFrame
pub const DIAGRAM_GRAPHIC_DATA_URI: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/diagram";

/// Every diagram frame on `tree` (descending into groups) paired with
/// its own `dgm:relIds@r:dm` data-part rel id: the
/// [`DIAGRAM_GRAPHIC_DATA_URI`] classification (URI-only, from the
/// already-mined `graphic_ref`, same posture as
/// [`slide_table_frame_ids`]), joined against
/// [`crate::diagram::diagram_data_rel_id_in_graphic_frame_bag`]'s scan
/// of each matching frame's `unknown` bag — the exact
/// "classification here, content extraction in the sibling module"
/// split [`slide_tables`]/[`crate::table`] already established. A
/// diagram-URI frame with no scannable `r:dm` (nothing to chase into
/// the package) contributes nothing and keeps today's pre-existing
/// "resolved geometry, never painted" behavior — the same graceful
/// degrade [`crate::diagram::resolve_slide_diagrams`] applies at every
/// later step of the dsp chain too.
#[must_use]
pub fn slide_diagram_frames(tree: &ShapeTree) -> Vec<(ObjectId, String)> {
    let mut out = Vec::new();
    collect_diagram_frames(&tree.shapes, &mut out);
    out
}

fn collect_diagram_frames(nodes: &[ShapeNode], out: &mut Vec<(ObjectId, String)>) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => {
                let is_diagram = gf
                    .graphic_ref
                    .as_ref()
                    .is_some_and(|r| r.uri == DIAGRAM_GRAPHIC_DATA_URI);
                if is_diagram {
                    if let Some(rid) = diagram_data_rel_id_in_graphic_frame_bag(&gf.unknown) {
                        out.push((gf.id, rid));
                    }
                }
            }
            ShapeNode::Group(g) => collect_diagram_frames(&g.children, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// Recognized `a:graphicData@uri` for `c:chart`-bearing chart graphic
/// frames (ECMA-376's own registered graphic-type URI for a DrawingML
/// chart) — the *fourth* [`GraphicFrame`] "unpaintable" sub-kind (see
/// [`slide_unpaintable_ids`]'s own doc comment), mirroring
/// [`DIAGRAM_GRAPHIC_DATA_URI`]'s/[`TABLE_GRAPHIC_DATA_URI`]'s exact
/// precedent. Real value confirmed against this project's own
/// `Test_Examples/pptx/poi_bar-chart.pptx` slide1 "Chart 1" frame's raw
/// XML (see `crate::chart`'s own module doc comment for the full fixture
/// account).
///
/// [`GraphicFrame`]: xenon_model::tree::GraphicFrame
/// Implements stage 1 of CHT-REQ-3 (SPEC-23 § 4): chart frames are
/// classified by `a:graphicData@uri` alone.
pub const CHART_GRAPHIC_DATA_URI: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/chart";

/// Every chart frame on `tree` (descending into groups) paired with its
/// own `c:chart@r:id` relationship id: the [`CHART_GRAPHIC_DATA_URI`]
/// classification (URI-only, from the already-mined `graphic_ref`, same
/// posture as [`slide_table_frame_ids`]), joined against
/// [`crate::chart::chart_rel_id_in_graphic_frame_bag`]'s scan of each
/// matching frame's `unknown` bag — the exact "classification here,
/// content extraction in the sibling module" split
/// [`slide_diagram_frames`]/[`crate::diagram`] already established (a
/// chart's own content lives in a *separate part*, just like a diagram's,
/// unlike a table's embedded-inline `a:tbl`). A chart-URI frame with no
/// scannable `r:id` (nothing to chase into the package) contributes
/// nothing and keeps today's pre-existing "resolved geometry, never
/// painted" behavior — the same graceful degrade
/// [`crate::render::resolve_slide_charts`] applies at every later step of
/// the chain too — the whole chain being CHT-REQ-3 (SPEC-23 § 4).
#[must_use]
pub fn slide_chart_frames(tree: &ShapeTree) -> Vec<(ObjectId, String)> {
    let mut out = Vec::new();
    collect_chart_frames(&tree.shapes, &mut out);
    out
}

fn collect_chart_frames(nodes: &[ShapeNode], out: &mut Vec<(ObjectId, String)>) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(gf) => {
                let is_chart = gf
                    .graphic_ref
                    .as_ref()
                    .is_some_and(|r| r.uri == CHART_GRAPHIC_DATA_URI);
                if is_chart {
                    if let Some(rid) = chart_rel_id_in_graphic_frame_bag(&gf.unknown) {
                        out.push((gf.id, rid));
                    }
                }
            }
            ShapeNode::Group(g) => collect_chart_frames(&g.children, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// The local (prefix-stripped) element name of one `<tag …>`-starting
/// byte span, or `None` if `bytes` does not start with a `<` tag open.
/// Same helper as `crate::theme`'s (kept separate rather than shared —
/// both are tiny, single-purpose, and a future `xenon-model` typed read
/// path retires both raw-XML halves together, per each module's own
/// scope note).
fn element_local_name(bytes: &[u8]) -> Option<&[u8]> {
    let rest = bytes.strip_prefix(b"<")?;
    let end = rest.iter().position(|&b| {
        b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b'/' || b == b'>'
    })?;
    let name = &rest[..end];
    Some(match name.iter().rposition(|&b| b == b':') {
        Some(colon) => &name[colon + 1..],
        None => name,
    })
}

/// The value of `attr` on the tag opening at `tag_start` (0 = the whole
/// span starts with the tag, as `prst_geom_kind` calls it — `a:prstGeom`
/// is always the root of its own captured span).
/// The byte offset of the first `>` or `/` at or after `tag_start` that
/// is **outside** an attribute value — i.e. the true end of an opening
/// tag's attribute list.
///
/// Quote-awareness is load-bearing, not defensive: App K B.9 guide
/// formulas live in attribute values and routinely contain both
/// characters (`fmla="*/ w 4 5"`, `fmla="+/ h 1 2"`). A naive scan for
/// the first `>`/`/` truncates such a tag mid-value, and the attribute
/// then fails to extract at all — which is exactly how an earlier
/// revision of this module silently dropped every `gdLst` it was handed.
fn find_attrs_end(text: &str, tag_start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut in_quote = false;
    for (i, &b) in bytes.iter().enumerate().skip(tag_start) {
        match b {
            b'"' => in_quote = !in_quote,
            b'>' | b'/' if !in_quote => return Some(i),
            _ => {}
        }
    }
    None
}

fn extract_own_attr(text: &str, tag_start: usize, attr: &str) -> Option<String> {
    let attrs_end = find_attrs_end(text, tag_start)?;
    let tag_text = &text[tag_start..attrs_end];
    let needle = format!("{attr}=\"");
    let attr_start = tag_text.find(&needle)? + needle.len();
    let rest = &tag_text[attr_start..];
    let attr_end = rest.find('"')?;
    Some(rest[..attr_end].to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// `grep -c rightBrace crates/xenon-core/src/shape_kind.rs` returned
    /// `0` before this arm existed, so every `prstGeom prst="rightBrace"`
    /// in the corpus took the `_ => PathKind::Rect` fallback and painted
    /// its bounding rectangle. Both authored forms are covered: an empty
    /// `<a:avLst/>` (both braces on `poi_aascu.org_workarea_downloadasset
    /// .aspx_id=5864.pptx` slide22) and explicit guides (`poi_at.
    /// ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`
    /// slide21's `adj1="33395" adj2="50000"`).
    #[test]
    fn right_brace_maps_to_its_own_kind_with_both_adjustments_resolved() {
        assert_eq!(
            preset_name_kind("rightBrace", "<a:avLst/>"),
            PathKind::RightBrace {
                adj1: 8_333,
                adj2: 50_000
            },
            "an empty avLst takes the preset's own defaults, not Rect"
        );
        assert_eq!(
            preset_name_kind(
                "rightBrace",
                r#"<a:avLst><a:gd name="adj1" fmla="val 33395"/><a:gd name="adj2" fmla="val 50000"/></a:avLst>"#
            ),
            PathKind::RightBrace {
                adj1: 33_395,
                adj2: 50_000
            }
        );
        // Not speculatively extended to the rest of the brace/bracket
        // family: no corpus fixture authors one, so they keep the honest
        // bounding-box fallback.
        for prst in ["leftBrace", "bracePair", "leftBracket", "rightBracket", "bracketPair"] {
            assert_eq!(preset_name_kind(prst, "<a:avLst/>"), PathKind::Rect, "{prst}");
        }
    }
    use xenon_model::tree::{ChildRef, PhRef, Picture, Shape, SpPr, SrcRect};
    use xenon_xml::emit::Anchor;

    fn at() -> ChildRef {
        ChildRef {
            ordinal: 0,
            node: 0,
        }
    }

    fn bag_with(xml: &[u8]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    /// A `p:spPr` bag carrying several children — what
    /// [`scene3d_wireframe_kind`] needs, since it reads `a:prstGeom`,
    /// `a:scene3d` and `a:sp3d` together.
    fn bag_of(parts: &[&[u8]]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        for p in parts {
            bag.push(Anchor::AtStart, p.to_vec());
        }
        bag
    }

    /// The driving fixture's own `p:spPr` children
    /// (`Test_Examples/pptx/lo_oox_Scene3d_material_wireframe.pptx`
    /// slide1, "Rectangle 1"), verbatim.
    const FIXTURE_GEOM: &[u8] = br#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#;
    const FIXTURE_SCENE3D: &[u8] =
        br#"<a:scene3d><a:camera prst="obliqueTopLeft"/><a:lightRig rig="twoPt" dir="t"/></a:scene3d>"#;
    const FIXTURE_SP3D: &[u8] =
        br#"<a:sp3d extrusionH="1828800" prstMaterial="legacyWireframe"/>"#;
    /// That fixture's own authored `a:ext`.
    const FIXTURE_EXT: (i64, i64) = (4_320_000, 2_880_000);

    /// The extruded wireframe's back face lands where PowerPoint puts
    /// it.
    ///
    /// **The expected numbers come from PowerPoint's own export, not
    /// from this engine.** `lo_oox_Scene3d_material_wireframe.pptx`
    /// exported through COM `Slide.Export` at 907x605 puts the front
    /// face's left edge at x=248.87px and the back face's at x=208.00px,
    /// and the front/back top edges at y=150.07 and y=92.00-equivalent
    /// — a displacement of 40.87px on each axis (stroke centres
    /// recovered from antialiasing coverage; the back-face edges land on
    /// exact integers, so PowerPoint has snapped them and the true value
    /// carries about +/-0.5px).
    ///
    /// At that export's 907/8_640_763 px-per-EMU scale, the fractions
    /// asserted below are -8980/100_000 of cx = -387_936 EMU = -40.72px
    /// and the same EMU distance vertically. Both are inside
    /// PowerPoint's own snapping interval of the measured 40.87px.
    #[test]
    fn scene3d_wireframe_back_face_offset_matches_powerpoints_export() {
        let bag = bag_of(&[FIXTURE_GEOM, FIXTURE_SCENE3D, FIXTURE_SP3D]);
        let CustomPath { pts, contours } =
            scene3d_wireframe_kind(&bag, FIXTURE_EXT, true).expect("fixture is in scope");
        // Front outline, back outline, one connector per corner.
        assert_eq!(contours.len(), 6);
        assert_eq!(&pts[..4], &[(0, 0), (100_000, 0), (100_000, 100_000), (0, 100_000)]);
        // The back face is the front face translated by the projected
        // extrusion, up and to the left.
        assert_eq!(
            &pts[4..8],
            &[
                (-8_980, -13_470),
                (91_020, -13_470),
                (91_020, 86_530),
                (-8_980, 86_530)
            ]
        );
        // Every contour unfilled -- `prstMaterial="legacyWireframe"`
        // paints edges only, and this is what suppresses the shape's own
        // resolved `accent1` fill (probe `p07`, the identical slide at
        // `prstMaterial="matte"`, comes back a shaded solid instead).
        assert!(contours[..6].iter().all(|c| c.fill == PathFillMode::None));
        assert!(contours[..6].iter().all(|c| c.stroke));
        // The two faces close; the four connectors are single segments
        // and must not draw a closing edge back along themselves.
        assert_eq!(
            contours[..6].iter().map(|c| c.closed).collect::<Vec<_>>(),
            vec![true, true, false, false, false, false]
        );
        assert_eq!(
            contours[..6].iter().map(|c| c.len).collect::<Vec<_>>(),
            vec![4, 4, 2, 2, 2, 2]
        );
    }

    /// `a:sp3d` is inert without an `a:scene3d` sibling — so the shape
    /// keeps its ordinary filled `prstGeom`, and this producer declines.
    ///
    /// Measured, not assumed: probes `p09`/`p11` drop only the
    /// `a:scene3d` element and keep the identical
    /// `legacyWireframe` `a:sp3d`; PowerPoint paints a full solid
    /// rectangle (138_320 ink pixels against the wireframe's 6_507) at
    /// exactly the authored box.
    #[test]
    fn scene3d_wireframe_declines_sp3d_without_a_scene() {
        let bag = bag_of(&[FIXTURE_GEOM, FIXTURE_SP3D]);
        assert_eq!(scene3d_wireframe_kind(&bag, FIXTURE_EXT, true), None);
    }

    /// Only `legacyWireframe` suppresses the fill; every other
    /// `ST_PresetMaterialType` is a real shaded 3-D solid this engine
    /// does not draw, and must keep its existing appearance rather than
    /// silently losing its fill (probe `p07`).
    #[test]
    fn scene3d_wireframe_declines_other_preset_materials() {
        let bag = bag_of(&[
            FIXTURE_GEOM,
            FIXTURE_SCENE3D,
            br#"<a:sp3d extrusionH="1828800" prstMaterial="matte"/>"#,
        ]);
        assert_eq!(scene3d_wireframe_kind(&bag, FIXTURE_EXT, true), None);
    }

    /// A non-oblique camera projects the extrusion straight away from
    /// the viewer, so only the front outline is drawn — still unfilled.
    ///
    /// PowerPoint agrees exactly: probe `p08` (`orthographicFront`,
    /// `extrusionH="1828800"`) exports byte-identically to probe `p01`,
    /// the same slide with no `@extrusionH` at all — 3_040 ink pixels,
    /// one rectangle.
    #[test]
    fn scene3d_wireframe_draws_front_outline_only_under_a_non_oblique_camera() {
        let bag = bag_of(&[
            FIXTURE_GEOM,
            br#"<a:scene3d><a:camera prst="orthographicFront"/></a:scene3d>"#,
            FIXTURE_SP3D,
        ]);
        let kind = scene3d_wireframe_kind(&bag, FIXTURE_EXT, true).expect("still a wireframe");
        assert_eq!(
            kind.contours.len(),
            1,
            "front outline only, no extrusion"
        );
    }

    /// A rotated or flipped shape keeps the front outline only: the
    /// extrusion offset is a screen-space displacement and these
    /// vertices travel through the shape's own rotated device quad, so
    /// carrying it would rotate the extrusion with the shape.
    #[test]
    fn scene3d_wireframe_drops_the_extrusion_on_a_rotated_shape() {
        let bag = bag_of(&[FIXTURE_GEOM, FIXTURE_SCENE3D, FIXTURE_SP3D]);
        let kind = scene3d_wireframe_kind(&bag, FIXTURE_EXT, false).expect("still a wireframe");
        assert_eq!(kind.contours.len(), 1);
    }

    /// Disclosed scope: `prst="rect"` only. A curve's wireframe needs
    /// its tessellated silhouette plus a connector at every tessellated
    /// vertex (probe `p10`, an `ellipse`, comes back as a dense hatched
    /// band), which does not fit `CUSTOM_POLYGON_MAX_POINTS`.
    #[test]
    fn scene3d_wireframe_declines_non_rect_geometry() {
        let bag = bag_of(&[
            br#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#,
            FIXTURE_SCENE3D,
            FIXTURE_SP3D,
        ]);
        assert_eq!(scene3d_wireframe_kind(&bag, FIXTURE_EXT, true), None);
    }

    /// Each of the eight measurable `oblique*` cameras sends the back
    /// face the way its own compass name says, and the diagonals are
    /// **normalized** — the same displacement on both axes, not one full
    /// skew step each.
    ///
    /// Expected signs and the 1/sqrt(2) ratio both come from PowerPoint
    /// exports: one probe deck per camera, `obliqueTopLeft` displacing
    /// 40.86px on each axis where `obliqueTop` displaces 57.92px on one.
    #[test]
    fn oblique_camera_directions_are_unit_vectors_on_the_compass() {
        let d = std::f64::consts::FRAC_1_SQRT_2;
        for (prst, want) in [
            ("obliqueTopLeft", (-d, -d)),
            ("obliqueTop", (0.0, -1.0)),
            ("obliqueTopRight", (d, -d)),
            ("obliqueLeft", (-1.0, 0.0)),
            ("obliqueRight", (1.0, 0.0)),
            ("obliqueBottomLeft", (-d, d)),
            ("obliqueBottom", (0.0, 1.0)),
            ("obliqueBottomRight", (d, d)),
        ] {
            let got = oblique_camera_direction(prst).expect("an oblique preset");
            assert!(
                (got.0 - want.0).abs() < 1e-12 && (got.1 - want.1).abs() < 1e-12,
                "{prst}: got {got:?}, want {want:?}"
            );
            assert!(
                (got.0.hypot(got.1) - 1.0).abs() < 1e-12,
                "{prst} must be a unit vector"
            );
        }
        assert_eq!(oblique_camera_direction("isometricRightUp"), None);
        assert_eq!(oblique_camera_direction("orthographicFront"), None);
    }

    /// A cloud's text rect is the inscribed ellipse's, not its box --
    /// the one place this module answers with a rect it does NOT claim
    /// is ECMA's own. See the arm itself for why that is the safe
    /// direction and what it measured.
    /// REQ: SPEC-16 (preset geometry)
    #[test]
    fn a_cloud_takes_the_inscribed_ellipse_text_rect_not_its_box() {
        for prst in ["cloud", "cloudCallout"] {
            assert_eq!(
                preset_name_text_rect(prst, ""),
                PresetTextRect::InscribedEllipse,
                "{prst}"
            );
        }
        // The rect really is inside the box on every edge, which is the
        // property the arm's doc comment rests on: a wrap can only come
        // early, never overflow the shape.
        let (l, t, r, b) =
            preset_text_rect_insets_emu(PresetTextRect::InscribedEllipse, 210_000, 97_500);
        assert!(l > 0 && t > 0 && r > 0 && b > 0, "{l} {t} {r} {b}");
        // And the bounding box, which this replaces, insets by nothing.
        assert_eq!(
            preset_text_rect_insets_emu(PresetTextRect::BoundingBox, 210_000, 97_500),
            (0, 0, 0, 0)
        );
    }

    #[test]
    fn prst_geom_kind_reads_ellipse() {
        let bag = bag_with(br#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&bag), Some(PathKind::Ellipse));
    }

    /// This test's subject is the *fallback mechanism*, not any
    /// particular preset, so its example has to be a preset this engine
    /// genuinely does not implement yet. It used to use `star5` — which
    /// round 9 implemented (`PathKind::Star5`), so continuing to assert
    /// `star5 -> Rect` would have pinned the very bug that round fixed.
    /// `heart` is a real ECMA-376 preset with no arm here today; the
    /// synthetic name below additionally pins the mechanism in a way no
    /// future preset work can invalidate.
    #[test]
    fn prst_geom_kind_reads_rect_and_other_presets_as_rect() {
        let rect_bag = bag_with(br#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&rect_bag), Some(PathKind::Rect));
        let heart_bag = bag_with(br#"<a:prstGeom prst="heart"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&heart_bag), Some(PathKind::Rect));
        let unknown_bag = bag_with(br#"<a:prstGeom prst="notARealPresetName"/>"#);
        assert_eq!(prst_geom_kind(&unknown_bag), Some(PathKind::Rect));
    }

    #[test]
    fn prst_geom_kind_reads_diamond() {
        let bag = bag_with(br#"<a:prstGeom prst="diamond"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&bag), Some(PathKind::Diamond));
    }

    #[test]
    fn prst_geom_kind_reads_right_triangle() {
        let bag = bag_with(br#"<a:prstGeom prst="rtTriangle"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&bag), Some(PathKind::RightTriangle));
    }

    #[test]
    fn prst_geom_kind_reads_triangle() {
        let bag = bag_with(br#"<a:prstGeom prst="triangle"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&bag),
            Some(PathKind::Triangle { adj: 50_000 })
        );
    }

    /// `flowChartConnector`/`flowChartDecision` reuse `ellipse`/`diamond`'s
    /// own geometry verbatim (see this module's own doc comment) rather
    /// than getting a dedicated `PathKind` variant each.
    #[test]
    fn prst_geom_kind_reads_flow_chart_synonyms_onto_their_shared_geometry() {
        let connector =
            bag_with(br#"<a:prstGeom prst="flowChartConnector"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&connector), Some(PathKind::Ellipse));
        let decision = bag_with(br#"<a:prstGeom prst="flowChartDecision"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&decision), Some(PathKind::Diamond));
    }

    /// Round-2 addition: `flowChartOr`/`flowChartSummingJunction` are two
    /// *more* flowchart presets whose own filled region is the identical
    /// inscribed-ellipse arc geometry `ellipse`/`flowChartConnector`
    /// already paint (verified against a real `presetShapeDefinitions.xml`
    /// copy this round — see this module's own doc comment on the
    /// `match` arm itself for the exact provenance).
    #[test]
    fn prst_geom_kind_reads_the_second_pair_of_ellipse_synonyms() {
        let or_bag = bag_with(br#"<a:prstGeom prst="flowChartOr"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&or_bag), Some(PathKind::Ellipse));
        let summing_junction =
            bag_with(br#"<a:prstGeom prst="flowChartSummingJunction"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&summing_junction), Some(PathKind::Ellipse));
    }

    /// Round-2 addition: four more no-`avLst` flowchart presets, each its
    /// own distinct fixed polygon (see `xenon_raster::scene::PathKind`'s
    /// own doc comment for each one's verified source vertices) — this
    /// pins each preset name to its *own specific* `PathKind`, not just
    /// "some non-`Rect` kind", so a bug that collapsed all four onto one
    /// variant (or mixed up which name maps to which) would fail here.
    #[test]
    fn prst_geom_kind_reads_each_new_flow_chart_polygon_to_its_own_distinct_kind() {
        let input_output =
            bag_with(br#"<a:prstGeom prst="flowChartInputOutput"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&input_output),
            Some(PathKind::FlowChartInputOutput)
        );
        let manual_operation =
            bag_with(br#"<a:prstGeom prst="flowChartManualOperation"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&manual_operation),
            Some(PathKind::FlowChartManualOperation)
        );
        let preparation =
            bag_with(br#"<a:prstGeom prst="flowChartPreparation"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&preparation),
            Some(PathKind::FlowChartPreparation)
        );
        let manual_input =
            bag_with(br#"<a:prstGeom prst="flowChartManualInput"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&manual_input),
            Some(PathKind::FlowChartManualInput)
        );
    }

    /// Round-3 addition: `flowChartSort`/`flowChartExtract` are two more
    /// aliases onto round-1 geometry (`Diamond`/`Triangle` respectively)
    /// -- verified against the same real `presetShapeDefinitions.xml`
    /// copy as this round's five brand-new kinds (see this module's own
    /// doc comment on the `match` arms for the exact provenance).
    #[test]
    fn prst_geom_kind_reads_the_round3_aliases_onto_existing_geometry() {
        let sort = bag_with(br#"<a:prstGeom prst="flowChartSort"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&sort), Some(PathKind::Diamond));
        let extract = bag_with(br#"<a:prstGeom prst="flowChartExtract"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&extract),
            Some(PathKind::Triangle { adj: 50_000 })
        );
    }

    /// Round-3 addition, same "pins each preset name to its *own
    /// specific* `PathKind`" bar as the round-2 test above: five brand
    /// new distinct fixed polygons, plus `flowChartOfflineStorage`'s own
    /// alias onto `FlowChartMerge` (proven separately from
    /// `flowChartMerge` itself, since a bug that only wired one of the
    /// two names correctly would otherwise slip through).
    /// Round 9: `pentagon`/`hexagon` each reach their own distinct kind
    /// rather than the `_ => PathKind::Rect` bounding-box fallback they
    /// silently used to take.
    /// Round 10: the `bentConnector*` family reaches its own kinds, with
    /// each guide read by name and defaulted independently.
    #[test]
    fn prst_geom_kind_reads_the_bent_connector_family() {
        let b3 = bag_with(br#"<a:prstGeom prst="bentConnector3"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&b3),
            Some(PathKind::BentConnector3 { adj1: 50_000 })
        );
        let b3a = bag_with(
            br#"<a:prstGeom prst="bentConnector3"><a:avLst><a:gd name="adj1" fmla="val 31000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&b3a),
            Some(PathKind::BentConnector3 { adj1: 31_000 })
        );
        let b5 = bag_with(
            br#"<a:prstGeom prst="bentConnector5"><a:avLst><a:gd name="adj2" fmla="val 12000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&b5),
            Some(PathKind::BentConnector5 {
                adj1: 50_000,
                adj2: 12_000,
                adj3: 50_000
            }),
            "an authored adj2 must not disturb adj1/adj3's own defaults"
        );
    }

    /// `actionButtonBlank`'s real path is a plain rectangle, so `Rect` is
    /// the correct geometry rather than a fallback -- pinned explicitly so
    /// a future preset sweep does not re-flag it as a gap.
    #[test]
    fn prst_geom_kind_reads_action_button_blank_as_a_genuine_rect() {
        let bag = bag_with(br#"<a:prstGeom prst="actionButtonBlank"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&bag), Some(PathKind::Rect));
    }

    #[test]
    fn prst_geom_kind_reads_pentagon_and_hexagon_to_their_own_kinds() {
        let pentagon = bag_with(br#"<a:prstGeom prst="pentagon"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&pentagon), Some(PathKind::Pentagon));
        let hexagon = bag_with(br#"<a:prstGeom prst="hexagon"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&hexagon),
            Some(PathKind::Hexagon { adj: 25_000 }),
            "an empty avLst means 'absent, use the spec default', not adj=0"
        );
    }

    /// The three arc/hole presets map to their own kinds with ECMA's own
    /// defaults. `pie` is the first preset here whose guides are
    /// **angles**, so its defaults are `0`/`16200000` (60000ths of a
    /// degree) rather than a Pct1000 ratio — a mix-up that would silently
    /// produce an empty or wrongly-oriented wedge rather than an error.
    #[test]
    fn prst_geom_kind_reads_pie_donut_and_frame_with_their_own_defaults() {
        let pie = bag_with(br#"<a:prstGeom prst="pie"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&pie),
            Some(PathKind::Pie {
                st_ang: 0,
                en_ang: 16_200_000
            }),
            "an empty avLst means 'absent, use the spec default'"
        );
        let donut = bag_with(br#"<a:prstGeom prst="donut"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&donut), Some(PathKind::Donut { adj: 25_000 }));
        let frame = bag_with(br#"<a:prstGeom prst="frame"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&frame), Some(PathKind::Frame { adj: 12_500 }));
    }

    /// Authored guides are read, and each preset reads the *named* one it
    /// actually declares: `pie`/`frame` use `adj1`/`adj2`, `donut` a bare
    /// `adj`. Reading the wrong name would fall back to the default and
    /// look correct on every fixture that authors none — which is every
    /// shape on the driving fixture, hence this test.
    #[test]
    fn prst_geom_kind_reads_the_authored_pie_donut_and_frame_guides() {
        let pie = bag_with(
            br#"<a:prstGeom prst="pie"><a:avLst><a:gd name="adj1" fmla="val 5400000"/><a:gd name="adj2" fmla="val 10800000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&pie),
            Some(PathKind::Pie {
                st_ang: 5_400_000,
                en_ang: 10_800_000
            })
        );
        let donut = bag_with(
            br#"<a:prstGeom prst="donut"><a:avLst><a:gd name="adj" fmla="val 40000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(prst_geom_kind(&donut), Some(PathKind::Donut { adj: 40_000 }));
        let frame = bag_with(
            br#"<a:prstGeom prst="frame"><a:avLst><a:gd name="adj1" fmla="val 30000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(prst_geom_kind(&frame), Some(PathKind::Frame { adj: 30_000 }));
    }

    /// `blockArc` carries a *mixed* guide set — two angles in 60000ths
    /// and one Pct1000 ratio — which is the mistake this pins: reading
    /// `adj3` as an angle, or `adj1` as a ratio, would still produce a
    /// plausible-looking shape rather than an error.
    #[test]
    fn prst_geom_kind_reads_block_arc_and_plaque_with_their_own_defaults() {
        let bare = bag_with(br#"<a:prstGeom prst="blockArc"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&bare),
            Some(PathKind::BlockArc {
                st_ang: 10_800_000,
                i_st_ang: 0,
                adj3: 25_000
            })
        );
        let authored = bag_with(
            br#"<a:prstGeom prst="blockArc"><a:avLst><a:gd name="adj1" fmla="val 5400000"/><a:gd name="adj3" fmla="val 40000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&authored),
            Some(PathKind::BlockArc {
                st_ang: 5_400_000,
                i_st_ang: 0,
                adj3: 40_000
            }),
            "an authored adj1/adj3 must not disturb adj2's default"
        );
        let plaque = bag_with(br#"<a:prstGeom prst="plaque"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&plaque), Some(PathKind::Plaque { adj: 16_667 }));
    }

    #[test]
    fn prst_geom_kind_reads_no_smoking_with_its_own_default_and_authored_adj() {
        let bare = bag_with(br#"<a:prstGeom prst="noSmoking"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&bare),
            Some(PathKind::NoSmoking { adj: 18_750 })
        );
        let authored = bag_with(
            br#"<a:prstGeom prst="noSmoking"><a:avLst><a:gd name="adj" fmla="val 22000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&authored),
            Some(PathKind::NoSmoking { adj: 22_000 })
        );
    }

    /// `pentagon` is ECMA's regular pentagon and must not be confused
    /// with `flowChartOffpageConnector`'s own "home plate" pentagon,
    /// which this module already maps to a different kind.
    #[test]
    fn pentagon_is_distinct_from_the_home_plate_flow_chart_pentagon() {
        let pentagon = bag_with(br#"<a:prstGeom prst="pentagon"><a:avLst/></a:prstGeom>"#);
        let offpage =
            bag_with(br#"<a:prstGeom prst="flowChartOffpageConnector"><a:avLst/></a:prstGeom>"#);
        assert_ne!(prst_geom_kind(&pentagon), prst_geom_kind(&offpage));
    }

    /// `hexagon`'s own authored `adj` is read, and its fixed `vf` sibling
    /// guide is not mistaken for it.
    #[test]
    fn prst_geom_kind_reads_hexagons_authored_adj_and_ignores_vf() {
        let hexagon = bag_with(
            br#"<a:prstGeom prst="hexagon"><a:avLst><a:gd name="adj" fmla="val 12345"/><a:gd name="vf" fmla="val 115470"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&hexagon),
            Some(PathKind::Hexagon { adj: 12_345 })
        );
        // vf first in document order must still not be read as adj.
        let vf_first = bag_with(
            br#"<a:prstGeom prst="hexagon"><a:avLst><a:gd name="vf" fmla="val 115470"/><a:gd name="adj" fmla="val 7000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&vf_first),
            Some(PathKind::Hexagon { adj: 7_000 })
        );
    }

    #[test]
    fn prst_geom_kind_reads_each_round3_polygon_to_its_own_distinct_kind() {
        let dodecagon = bag_with(br#"<a:prstGeom prst="dodecagon"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&dodecagon), Some(PathKind::Dodecagon));
        let offpage =
            bag_with(br#"<a:prstGeom prst="flowChartOffpageConnector"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&offpage),
            Some(PathKind::FlowChartOffpageConnector)
        );
        let punched_card =
            bag_with(br#"<a:prstGeom prst="flowChartPunchedCard"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&punched_card),
            Some(PathKind::FlowChartPunchedCard)
        );
        let merge = bag_with(br#"<a:prstGeom prst="flowChartMerge"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&merge), Some(PathKind::FlowChartMerge));
        let offline_storage =
            bag_with(br#"<a:prstGeom prst="flowChartOfflineStorage"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&offline_storage),
            Some(PathKind::FlowChartMerge),
            "flowChartOfflineStorage's own main fill sub-path is byte-identical \
             to flowChartMerge's -- both alias the same variant"
        );
        let collate = bag_with(br#"<a:prstGeom prst="flowChartCollate"><a:avLst/></a:prstGeom>"#);
        assert_eq!(prst_geom_kind(&collate), Some(PathKind::FlowChartCollate));
    }

    /// Round-4 addition: `roundRect` with no `<a:gd name="adj">` override
    /// at all -- must resolve to ECMA-376's own documented default
    /// (16667, ~1/6), not zero or some other fallback.
    #[test]
    fn prst_geom_kind_reads_round_rect_with_no_avlst_override_as_the_ecma_default() {
        let no_avlst = bag_with(br#"<a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&no_avlst),
            Some(PathKind::RoundRect {
                radius_pct1000: 16_667
            })
        );
        let no_avlst_element = bag_with(br#"<a:prstGeom prst="roundRect"/>"#);
        assert_eq!(
            prst_geom_kind(&no_avlst_element),
            Some(PathKind::RoundRect {
                radius_pct1000: 16_667
            }),
            "an entirely absent <a:avLst> element (not just an empty one) \
             must also fall back to the ECMA default"
        );
    }

    /// Round-4 addition: `roundRect` with a real, non-default `adj`
    /// override -- proves the guide value is genuinely *read*, not just
    /// recognized-and-defaulted the way `triangle`'s own `adj` still is.
    #[test]
    fn prst_geom_kind_reads_round_rect_with_an_explicit_adj_override() {
        let custom = bag_with(
            br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 25000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&custom),
            Some(PathKind::RoundRect {
                radius_pct1000: 25_000
            })
        );
        // A second, distinct value -- proves this isn't just always
        // returning the first test's own literal.
        let near_max = bag_with(
            br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 50000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&near_max),
            Some(PathKind::RoundRect {
                radius_pct1000: 50_000
            })
        );
    }

    #[test]
    fn extract_adj_guide_value_reads_the_raw_fmla_integer_or_none() {
        assert_eq!(
            extract_adj_guide_value(
                r#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 12345"/></a:avLst></a:prstGeom>"#
            ),
            Some(12_345)
        );
        assert_eq!(
            extract_adj_guide_value(r#"<a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>"#),
            None,
            "no <a:gd name=\"adj\"> element at all"
        );
        assert_eq!(
            extract_adj_guide_value(r#"<a:prstGeom prst="triangle"/>"#),
            None,
            "no <a:avLst> element at all"
        );
    }

    /// Round-5 addition: `rightArrow`/`leftArrow` each map to their own
    /// dedicated `PathKind` variant (the actual `poi_pptx2svg.pptx`
    /// slide1 bug report this round fixes -- both preset names were
    /// previously absent from the `match`, silently falling through to
    /// `PathKind::Rect`, i.e. a plain rectangle instead of an arrow).
    #[test]
    fn prst_geom_kind_reads_the_round5_arrow_presets_to_their_own_distinct_kind() {
        let right = bag_with(br#"<a:prstGeom prst="rightArrow"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&right),
            Some(PathKind::RightArrow {
                adj1: 50_000,
                adj2: 50_000
            })
        );
        let left = bag_with(br#"<a:prstGeom prst="leftArrow"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&left),
            Some(PathKind::LeftArrow {
                adj1: 50_000,
                adj2: 50_000
            })
        );
    }

    /// Round-6 addition: `curvedConnector2` has no `avLst` at all (like
    /// `diamond`), so an empty/absent `<a:avLst>` must still resolve --
    /// no `adj`-guide field to default on this variant.
    #[test]
    fn prst_geom_kind_reads_curved_connector2_with_no_avlst() {
        let bag = bag_with(br#"<a:prstGeom prst="curvedConnector2"/>"#);
        assert_eq!(prst_geom_kind(&bag), Some(PathKind::CurvedConnector2));
    }

    /// Round-6 addition: `curvedConnector3`'s single `adj1` guide, no
    /// override present -- must resolve to ECMA-376's own documented
    /// default (50000), the same "absent = the spec default" posture
    /// `roundRect`'s own `adj` test already established.
    #[test]
    fn prst_geom_kind_reads_curved_connector3_with_no_avlst_override_as_the_ecma_default() {
        let no_avlst = bag_with(br#"<a:prstGeom prst="curvedConnector3"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&no_avlst),
            Some(PathKind::CurvedConnector3 { adj1: 50_000 })
        );
    }

    /// Round-6 addition: `curvedConnector3` with a real, non-default
    /// (negative, ECMA's `ahXY` guide is effectively unbounded) `adj1`
    /// override -- proves the value is genuinely read, matching the real
    /// fixture (`Test_Examples/pptx/lo_oox_curvedConnectors.pptx` slide1
    /// shape id=8, "Connector: Curved 7") this round's own confirmed bug
    /// report cites.
    #[test]
    fn prst_geom_kind_reads_curved_connector3_with_an_explicit_adj1_override() {
        let bag = bag_with(
            br#"<a:prstGeom prst="curvedConnector3"><a:avLst><a:gd name="adj1" fmla="val 274621"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&bag),
            Some(PathKind::CurvedConnector3 { adj1: 274_621 })
        );
    }

    /// Round-6 addition: `curvedConnector4`'s two guides (`adj1`, `adj2`)
    /// each keep their own distinct resolved value, one defaulted and one
    /// overridden -- proves this preset does not conflate the two guides
    /// or always default both together.
    #[test]
    fn prst_geom_kind_reads_curved_connector4_with_one_guide_defaulted_and_one_overridden() {
        let bag = bag_with(
            br#"<a:prstGeom prst="curvedConnector4"><a:avLst><a:gd name="adj2" fmla="val 12345"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&bag),
            Some(PathKind::CurvedConnector4 {
                adj1: 50_000,
                adj2: 12_345
            })
        );
    }

    /// Round-6 addition: `curvedConnector5`'s three guides, all three
    /// explicitly overridden with distinct values, matching the real
    /// fixture's own authored shape (`Test_Examples/pptx/
    /// lo_oox_curvedConnectors.pptx` slide1 shape id=7, "Connector: Curved
    /// 6": `adj1=-31551` (negative), `adj2=326191`, `adj3=127356`, all
    /// outside the `0..=100000` range `roundRect`'s own `adj` is
    /// constrained to -- proving this preset's own guides are read as
    /// plain signed integers, never clamped).
    #[test]
    fn prst_geom_kind_reads_curved_connector5_with_all_three_guides_overridden() {
        let bag = bag_with(
            br#"<a:prstGeom prst="curvedConnector5"><a:avLst><a:gd name="adj1" fmla="val -31551"/><a:gd name="adj2" fmla="val 326191"/><a:gd name="adj3" fmla="val 127356"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&bag),
            Some(PathKind::CurvedConnector5 {
                adj1: -31_551,
                adj2: 326_191,
                adj3: 127_356,
            })
        );
    }

    /// Round-7 addition: `snip1Rect` with no `<a:gd name="adj">` override
    /// at all -- must resolve to ECMA-376's own documented default
    /// (16667), the same "absent = the spec default" posture `roundRect`'s
    /// own `adj` test already established.
    #[test]
    fn prst_geom_kind_reads_snip1rect_with_no_avlst_override_as_the_ecma_default() {
        let no_avlst = bag_with(br#"<a:prstGeom prst="snip1Rect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&no_avlst),
            Some(PathKind::Snip1Rect { adj: 16_667 })
        );
    }

    /// Round-7 addition: `snip1Rect` with a real, non-default `adj`
    /// override -- proves the value is genuinely read, not just
    /// recognized-and-defaulted.
    #[test]
    fn prst_geom_kind_reads_snip1rect_with_an_explicit_adj_override() {
        let bag = bag_with(
            br#"<a:prstGeom prst="snip1Rect"><a:avLst><a:gd name="adj" fmla="val 30000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&bag),
            Some(PathKind::Snip1Rect { adj: 30_000 })
        );
    }

    /// Round-7 addition: `snip2SameRect` with no `avLst` override at all
    /// -- must resolve to each guide's own *distinct* ECMA-376 default
    /// (`adj1=16667`, `adj2=0`, not the same value for both, unlike
    /// `curvedConnector3`/`4`/`5`'s own shared `50000` default for every
    /// numbered guide).
    #[test]
    fn prst_geom_kind_reads_snip2samerect_with_no_avlst_override_as_the_ecma_defaults() {
        let no_avlst = bag_with(br#"<a:prstGeom prst="snip2SameRect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&no_avlst),
            Some(PathKind::Snip2SameRect {
                adj1: 16_667,
                adj2: 0
            })
        );
        let no_avlst_element = bag_with(br#"<a:prstGeom prst="snip2SameRect"/>"#);
        assert_eq!(
            prst_geom_kind(&no_avlst_element),
            Some(PathKind::Snip2SameRect {
                adj1: 16_667,
                adj2: 0
            }),
            "an entirely absent <a:avLst> element (not just an empty one) \
             must also fall back to both ECMA defaults"
        );
    }

    /// Round-7 addition: `snip2SameRect` matching the real confirmed-bug
    /// fixture's own authored shape (`Test_Examples/pptx/
    /// lo_oox_curvedConnectors.pptx` slide1 "Rectangle: Top Corners
    /// Snipped 1": `adj1=50000` explicitly overridden, `adj2=0` explicitly
    /// authored too, matching its own real default) -- proves `adj1` is
    /// genuinely read while `adj2` still resolves correctly even when
    /// explicitly (not just implicitly) authored at its own default value.
    #[test]
    fn prst_geom_kind_reads_snip2samerect_matching_the_real_fixtures_own_authored_shape() {
        let bag = bag_with(
            br#"<a:prstGeom prst="snip2SameRect"><a:avLst><a:gd name="adj1" fmla="val 50000"/><a:gd name="adj2" fmla="val 0"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&bag),
            Some(PathKind::Snip2SameRect {
                adj1: 50_000,
                adj2: 0
            })
        );
    }

    /// Round-8 addition, the confirmed bug's first half:
    /// `flowChartMagneticDisk` must resolve to its own kind, never the
    /// silent `PathKind::Rect` bounding-box fallback it used to get.
    /// Exercised with the *exact* `<a:prstGeom prst="flowChartMagneticDisk">
    /// <a:avLst/></a:prstGeom>` the real fixture (`Test_Examples/pptx/
    /// lo_oox_ThemeShapesReference.pptx` slide 1, "Flowchart: Magnetic
    /// Disk 3") authors, plus the entirely-absent-`avLst` spelling --
    /// this preset declares no `<a:avLst>` of its own at all, so neither
    /// form has any guide to read.
    #[test]
    fn prst_geom_kind_reads_flow_chart_magnetic_disk_as_its_own_kind_not_rect() {
        let fixture_form =
            bag_with(br#"<a:prstGeom prst="flowChartMagneticDisk"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&fixture_form),
            Some(PathKind::FlowChartMagneticDisk),
            "the real fixture's own authored spelling must not fall \
             through to the Rect bounding-box fallback"
        );
        let bare = bag_with(br#"<a:prstGeom prst="flowChartMagneticDisk"/>"#);
        assert_eq!(prst_geom_kind(&bare), Some(PathKind::FlowChartMagneticDisk));
        assert_ne!(
            prst_geom_kind(&fixture_form),
            Some(PathKind::Rect),
            "pre-fix behaviour, pinned so a regression is loud"
        );
    }

    /// Corpus sweep: the three presets `lo_sd_tdf114848.pptx` slide5
    /// reaches through its own `slideLayout4.xml` and that fell through
    /// to the silent `PathKind::Rect` bounding-box fallback. Each is
    /// exercised with the layout's own authored spelling.
    #[test]
    fn prst_geom_kind_reads_the_tdf114848_layout_presets_as_their_own_kinds() {
        let drum = bag_with(br#"<a:prstGeom prst="flowChartMagneticDrum"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&drum),
            Some(PathKind::FlowChartMagneticDrum),
            "pre-fix this fell through to the Rect bounding box"
        );
        let tape = bag_with(br#"<a:prstGeom prst="flowChartPunchedTape"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&tape),
            Some(PathKind::FlowChartPunchedTape),
            "pre-fix this fell through to the Rect bounding box"
        );
        // The layout authors both adjustments explicitly, and both put
        // the tail anchor well outside the shape -- the family's guides
        // are deliberately unpinned, so they must arrive verbatim.
        let callout = bag_with(
            br#"<a:prstGeom prst="wedgeRectCallout"><a:avLst><a:gd name="adj1" fmla="val 204620"/><a:gd name="adj2" fmla="val 370030"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&callout),
            Some(PathKind::WedgeRectCallout {
                adj1: 204_620,
                adj2: 370_030,
            }),
            "pre-fix this painted the body and dropped the leader tail"
        );
        // Absent guides fall back to the family's own ECMA defaults, the
        // same two `wedgeRoundRectCallout` already uses.
        let bare = bag_with(br#"<a:prstGeom prst="wedgeRectCallout"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            prst_geom_kind(&bare),
            Some(PathKind::WedgeRectCallout {
                adj1: -20_833,
                adj2: 62_500,
            })
        );
    }

    /// Round-8 addition, the confirmed bug's second half: `smileyFace`
    /// must resolve to its own kind carrying the authored `adj`.
    /// The first case is the real fixture's own authored shape
    /// (`Test_Examples/pptx/lo_oox_ThemeShapesReference.pptx` slide 1,
    /// "Smiley Face 4"), which restates the preset's own default
    /// `4653` explicitly rather than omitting the guide.
    #[test]
    fn prst_geom_kind_reads_smiley_face_with_the_authored_adj() {
        let fixture_form = bag_with(
            br#"<a:prstGeom prst="smileyFace"><a:avLst><a:gd name="adj" fmla="val 4653"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&fixture_form),
            Some(PathKind::SmileyFace { adj: 4_653 })
        );
        let non_default = bag_with(
            br#"<a:prstGeom prst="smileyFace"><a:avLst><a:gd name="adj" fmla="val 1200"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&non_default),
            Some(PathKind::SmileyFace { adj: 1_200 }),
            "a non-default value proves the guide is genuinely read, not \
             hard-coded to the default"
        );
    }

    /// Round-8 addition: `smileyFace` with no `adj` override falls back
    /// to ECMA-376's own documented default for this preset (`4653`) --
    /// deliberately not any of the other presets' defaults (`16667`,
    /// `50000`, `0`).
    #[test]
    fn prst_geom_kind_reads_smiley_face_with_no_override_as_the_ecma_default_4653() {
        for xml in [
            &br#"<a:prstGeom prst="smileyFace"><a:avLst/></a:prstGeom>"#[..],
            &br#"<a:prstGeom prst="smileyFace"/>"#[..],
        ] {
            assert_eq!(
                prst_geom_kind(&bag_with(xml)),
                Some(PathKind::SmileyFace { adj: 4_653 }),
                "absent guide must resolve to this preset's own default"
            );
        }
    }

    /// The driving fixture's own authoring: `Test_Examples/pptx/
    /// lo_sd_tdf125551.pptx` slide 1's `ppt/diagrams/drawing2.xml` writes
    /// `<a:prstGeom prst="chevron"><a:avLst/></a:prstGeom>` -- an empty
    /// guide list, so the preset's own default `adj` applies. Before this
    /// round `chevron` was absent from the match entirely and silently
    /// `homePlate` is mapped, and defaults to `50000` of its short side
    /// (a 45-degree point; it carried `16667` until PowerPoint's own
    /// export of `GeomLec1` slide 9 said otherwise -- see
    /// `HOME_PLATE_DEFAULT_ADJ`) -- before this arm existed it fell through
    /// to `PathKind::Rect` and painted a plain square.
    #[test]
    fn prst_geom_kind_maps_home_plate_and_defaults_its_adj() {
        for xml in [
            &br#"<a:prstGeom prst="homePlate"><a:avLst/></a:prstGeom>"#[..],
            &br#"<a:prstGeom prst="homePlate"/>"#[..],
        ] {
            assert_eq!(
                prst_geom_kind(&bag_with(xml)),
                Some(PathKind::HomePlate { adj: 50_000 }),
                "absent guide must resolve to this preset's own default"
            );
        }
    }

    /// `poi_45541_Footer.pptx` slide3's own authored value, carried
    /// through unclamped like every other adjustable preset here.
    #[test]
    fn prst_geom_kind_carries_an_authored_home_plate_adj_through_unclamped() {
        let authored = bag_with(
            &br#"<a:prstGeom prst="homePlate"><a:avLst><a:gd name="adj" fmla="val 25000"/></a:avLst></a:prstGeom>"#[..],
        );
        assert_eq!(
            prst_geom_kind(&authored),
            Some(PathKind::HomePlate { adj: 25_000 })
        );
    }

    /// became `PathKind::Rect`.
    #[test]
    fn prst_geom_kind_maps_chevron_and_defaults_its_adj() {
        for xml in [
            &br#"<a:prstGeom prst="chevron"><a:avLst/></a:prstGeom>"#[..],
            &br#"<a:prstGeom prst="chevron"/>"#[..],
        ] {
            assert_eq!(
                prst_geom_kind(&bag_with(xml)),
                Some(PathKind::Chevron { adj: 50_000 }),
                "absent guide must resolve to this preset's own default"
            );
        }
    }

    /// An authored `chevron` `adj` is carried through verbatim (its
    /// `maxAdj` bound is applied at evaluation in
    /// `xenon_raster::scene::PathKind::chevron_points`, not here -- the
    /// same "raw here, clamped at evaluation" split every other
    /// adjustable preset in this module uses).
    #[test]
    fn prst_geom_kind_carries_an_authored_chevron_adj_through_unclamped() {
        let shallow = bag_with(
            br#"<a:prstGeom prst="chevron"><a:avLst><a:gd name="adj" fmla="val 25000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&shallow),
            Some(PathKind::Chevron { adj: 25_000 })
        );
        let past_max = bag_with(
            br#"<a:prstGeom prst="chevron"><a:avLst><a:gd name="adj" fmla="val 900000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&past_max),
            Some(PathKind::Chevron { adj: 900_000 }),
            "out-of-range values are stored verbatim here; the maxAdj              bound belongs to chevron_points"
        );
    }

    /// Round-8 addition: `smileyFace`'s `adj` is the one guide in this
    /// module whose legal range is *signed* (`pin -4653 adj 4653`), and a
    /// negative value is meaningful (a frown). It must survive parsing
    /// intact -- stored raw here, clamped only at evaluation, the same
    /// split `roundRect`/`snip1Rect` already use.
    #[test]
    fn prst_geom_kind_carries_a_negative_smiley_face_adj_through_unclamped() {
        let frown = bag_with(
            br#"<a:prstGeom prst="smileyFace"><a:avLst><a:gd name="adj" fmla="val -4653"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&frown),
            Some(PathKind::SmileyFace { adj: -4_653 })
        );
        let past_the_pin = bag_with(
            br#"<a:prstGeom prst="smileyFace"><a:avLst><a:gd name="adj" fmla="val -9999"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            prst_geom_kind(&past_the_pin),
            Some(PathKind::SmileyFace { adj: -9_999 }),
            "out-of-range values are stored verbatim here; \
             `PathKind::smiley_mouth_points` applies the preset's own \
             `pin -4653 adj 4653` constraint"
        );
    }

    #[test]
    fn prst_geom_kind_none_without_a_prst_geom_element() {
        let bag = bag_with(br#"<a:custGeom><a:avLst/></a:custGeom>"#);
        assert_eq!(prst_geom_kind(&bag), None);
    }

    #[test]
    fn shape_path_kind_defaults_to_rect_when_absent() {
        let bag = bag_with(br#"<a:custGeom><a:avLst/></a:custGeom>"#);
        assert_eq!(shape_path_kind(&bag), PathKind::Rect);
    }

    fn shape_node(id_key: &str, prst_geom: Option<&[u8]>) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: prst_geom.map_or_else(UnknownBag::new, bag_with),
                at: at(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    /// A layout/master placeholder: [`shape_node`] linked as the placeholder `ph`.
    fn placeholder_shape_node(id_key: &str, ph: &PhRef, prst_geom: Option<&[u8]>) -> ShapeNode {
        let ShapeNode::Shape(mut s) = shape_node(id_key, prst_geom) else {
            unreachable!("shape_node builds a Shape")
        };
        s.ph = Some(ph.clone());
        ShapeNode::Shape(s)
    }

    fn tree_of(shapes: Vec<ShapeNode>) -> ShapeTree {
        ShapeTree {
            shapes,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    const ROUND_RECT_10813: &[u8] =
        br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 10813"/></a:avLst></a:prstGeom>"#;

    /// **A placeholder with no geometry of its own takes its layout's, as it takes its box.** `Test_Examples/pptx/
    /// lo_sd_customshape-bitmapfill-srcrect.pptx` slide 1 is one `p:pic` with `<p:ph idx="1"/>` and an empty `p:spPr`; its layout's placeholder
    /// 1 carries `a:prstGeom prst="roundRect"` (`adj` 10813), and PowerPoint's export clips the picture to that rounded rectangle where this
    /// engine drew it square-cornered: [`slide_path_kinds`] reads only the slide's own `p:spPr`.
    #[test]
    fn a_placeholder_with_no_geometry_of_its_own_inherits_its_layouts() {
        let ph = PhRef {
            ph_type: None,
            idx: Some(1),
        };
        let mut pic = picture_node("p#1", None);
        if let ShapeNode::Picture(p) = &mut pic {
            p.ph = Some(ph.clone());
        }
        let slide = tree_of(vec![pic]);
        let layout = tree_of(vec![placeholder_shape_node(
            "l#1",
            &ph,
            Some(ROUND_RECT_10813),
        )]);
        let (kinds, _) = slide_path_kinds_with_chain(&slide, Some(&layout), None);
        assert_eq!(
            kinds,
            vec![(
                ObjectId::from_key("p#1"),
                PathKind::RoundRect {
                    radius_pct1000: 10_813
                }
            )]
        );
        // a shape placeholder inherits the same way
        let mut text = shape_node("s#1", None);
        if let ShapeNode::Shape(s) = &mut text {
            s.ph = Some(ph.clone());
        }
        let (kinds, _) = slide_path_kinds_with_chain(&tree_of(vec![text]), Some(&layout), None);
        assert_eq!(kinds.len(), 1, "a shape placeholder too");
    }

    /// An explicit geometry, even the default `rect`, is the shape's own and is never replaced; a shape that is not a placeholder has nothing
    /// to inherit; the walk goes layout, then master, and skips a level whose placeholder has no geometry.
    #[test]
    fn inheritance_stops_at_the_shapes_own_geometry_and_walks_layout_then_master() {
        let ph = PhRef {
            ph_type: None,
            idx: Some(1),
        };
        let layout = tree_of(vec![placeholder_shape_node(
            "l#1",
            &ph,
            Some(ROUND_RECT_10813),
        )]);
        let mut own_rect = shape_node("s#1", Some(br#"<a:prstGeom prst="rect"/>"#));
        let mut own_ellipse = shape_node("s#2", Some(br#"<a:prstGeom prst="ellipse"/>"#));
        for node in [&mut own_rect, &mut own_ellipse] {
            if let ShapeNode::Shape(s) = node {
                s.ph = Some(ph.clone());
            }
        }
        let plain = shape_node("s#3", None);
        let slide = tree_of(vec![own_rect, own_ellipse, plain]);
        let (kinds, _) = slide_path_kinds_with_chain(&slide, Some(&layout), None);
        assert_eq!(
            kinds,
            vec![(ObjectId::from_key("s#2"), PathKind::Ellipse)],
            "an own rect stays a rect, an own ellipse stays an ellipse, a non-placeholder inherits nothing"
        );
        // the master supplies it when the layout's placeholder has no geometry
        let mut bare = shape_node("s#4", None);
        if let ShapeNode::Shape(s) = &mut bare {
            s.ph = Some(ph.clone());
        }
        let bare_layout = tree_of(vec![placeholder_shape_node("l#2", &ph, None)]);
        let master = tree_of(vec![placeholder_shape_node(
            "m#1",
            &ph,
            Some(br#"<a:prstGeom prst="ellipse"/>"#),
        )]);
        let (kinds, _) =
            slide_path_kinds_with_chain(&tree_of(vec![bare]), Some(&bare_layout), Some(&master));
        assert_eq!(kinds, vec![(ObjectId::from_key("s#4"), PathKind::Ellipse)]);
    }

    #[test]
    fn slide_path_kinds_lists_only_non_rect_shapes() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("a#1", Some(br#"<a:prstGeom prst="rect"/>"#)),
                shape_node("a#2", Some(br#"<a:prstGeom prst="ellipse"/>"#)),
                shape_node("a#3", None),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let (kinds, _custom_paths) = slide_path_kinds(&tree);
        assert_eq!(kinds, vec![(ObjectId::from_key("a#2"), PathKind::Ellipse)]);
    }

    fn picture_node(id_key: &str, prst_geom: Option<&[u8]>) -> ShapeNode {
        ShapeNode::Picture(Picture {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            image_rel: None,
            image_link: None,
            src_rect: SrcRect::default(),
            grayscale: false,
            alpha_mod_fix_pct1000: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: prst_geom.map_or_else(UnknownBag::new, bag_with),
                at: at(),
            }),
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    /// The regression this round's own fix closes: `lo_sd_tdf134174.pptx`
    /// slide1 is a real `p:pic` with `p:spPr/a:prstGeom prst="triangle"` --
    /// before this fix, `collect_kinds`'s own `ShapeNode::Picture(_) => {}`
    /// arm silently discarded every picture's own `prstGeom`, so this exact
    /// shape always resolved to the default `PathKind::Rect` regardless of
    /// what `xenon_raster::render`'s own paint dispatch could otherwise do
    /// with a genuine `Triangle` kind. Mirrors
    /// `slide_path_kinds_lists_only_non_rect_shapes`'s own `Shape` case,
    /// just for `ShapeNode::Picture`: a rect-preset and a no-`prstGeom`
    /// picture are both excluded, only the triangle-preset one is listed.
    #[test]
    fn slide_path_kinds_resolves_a_pictures_own_prst_geom_too() {
        let tree = ShapeTree {
            shapes: vec![
                picture_node("p#1", Some(br#"<a:prstGeom prst="rect"/>"#)),
                picture_node("p#2", Some(br#"<a:prstGeom prst="triangle"/>"#)),
                picture_node("p#3", None),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let (kinds, _custom_paths) = slide_path_kinds(&tree);
        assert_eq!(
            kinds,
            vec![(
                ObjectId::from_key("p#2"),
                PathKind::Triangle { adj: 50_000 }
            )]
        );
    }

    /// [`picture_node`]'s sibling for the `a:custGeom` half of the choice
    /// group: a picture needs a real `a:ext` for [`cust_geom_path`] to have
    /// a coordinate space at all, which `picture_node` deliberately leaves
    /// absent.
    fn picture_node_with_ext(id_key: &str, geom: &[u8], cx: i64, cy: i64) -> ShapeNode {
        let ShapeNode::Picture(mut p) = picture_node(id_key, Some(geom)) else {
            unreachable!("picture_node builds a Picture")
        };
        if let Some(sp_pr) = p.sp_pr.as_mut() {
            sp_pr.xfrm = Some(xenon_model::tree::Xfrm {
                rot_60kdeg: 0,
                flip_h: false,
                flip_v: false,
                off: None,
                ext: Some(xenon_model::tree::SizeEl {
                    cx,
                    cy,
                    unknown_attrs: vec![],
                    at: at(),
                }),
                ch_off: None,
                ch_ext: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            });
        }
        ShapeNode::Picture(p)
    }

    /// `a:prstGeom` and `a:custGeom` are one ECMA choice group, and a
    /// `p:pic` may carry either -- but this arm resolved only the
    /// `prstGeom` half, so a picture with a custom outline fell through to
    /// the `Rect` default and painted its full bounding box unclipped.
    ///
    /// Real fixture:
    /// `Test_Examples/pptx/lo_sd_tdf153008-srcRect-smallNegBound.pptx`
    /// slide1 "Picture 1" -- a circle authored as `custGeom` (`moveTo` +
    /// four `cubicBezTo` + `close`). PowerPoint clips the gear image to
    /// that circle; we painted the square.
    ///
    /// The degenerate case is asserted alongside, and it is specifically
    /// the **box-less** one: a path that declares no `w`/`h` has to fall
    /// back to the shape's own extent ([`sp_pr_ext_emu`]), and a picture
    /// with no `a:ext` then has no coordinate space at all, so no kind and
    /// no entry -- not a silently mis-scaled outline.
    ///
    /// A path that *does* declare `w`/`h` is deliberately NOT degenerate
    /// without an extent: since each axis defaults independently
    /// (`cust_geom_path_defaults_each_path_box_axis_on_its_own`), a
    /// declared box never consults the extent, and the real fixture's
    /// circle declares `w="1591056" h="1591056"`. An earlier draft of this
    /// test asserted the opposite and failed, correctly.
    #[test]
    fn slide_path_kinds_resolves_a_pictures_own_cust_geom_too() {
        const TRI_BOXED: &[u8] = br#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#;
        const TRI_BOXLESS: &[u8] = br#"<a:custGeom><a:pathLst><a:path><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#;
        let tree = ShapeTree {
            shapes: vec![
                picture_node_with_ext("p#1", TRI_BOXED, 914_400, 914_400),
                // No declared path box AND no extent: no coordinate space.
                picture_node("p#2", Some(TRI_BOXLESS)),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let (kinds, _custom_paths) = slide_path_kinds(&tree);
        assert_eq!(
            kinds.len(),
            1,
            "the boxless, extentless picture has no coordinate space and \
             must not resolve: {kinds:?}"
        );
        assert_eq!(kinds[0].0, ObjectId::from_key("p#1"));
        assert!(
            matches!(kinds[0].1, PathKind::CustomPolygon { .. }),
            "a custGeom picture must reach the clipped-image primitive as a \
             real outline, not the Rect default: {:?}",
            kinds[0].1
        );
    }

    /// A picture with no `p:spPr` at all (legal -- `Picture::sp_pr` is
    /// `Option`) must degrade to being omitted from the table (same "no
    /// resolvable kind, no entry" contract as a `Shape`/`Connector` with no
    /// `sp_pr`), never panic.
    #[test]
    fn slide_path_kinds_skips_a_picture_with_no_sp_pr_at_all() {
        let tree = ShapeTree {
            shapes: vec![ShapeNode::Picture(Picture {
                id: ObjectId::from_key("p#1"),
                cnvpr_id: 1,
                name: String::new(),
                ph: None,
                image_rel: None,
                image_link: None,
                src_rect: SrcRect::default(),
            grayscale: false,
            alpha_mod_fix_pct1000: None,
                sp_pr: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            })],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert_eq!(slide_path_kinds(&tree).0, vec![]);
    }

    /// STRUCTURE/ORDER, not just presence: five shapes, five *distinct*
    /// non-default kinds (including both `flowChart*` synonyms) in
    /// document order, interleaved with rect/no-`prstGeom` shapes that
    /// must be excluded -- a bug that e.g. always returned the first
    /// distinct kind it found for every subsequent shape too (an
    /// "overwriting" bug in the sense this project's own standing rules
    /// name: a later shape's own real, different value silently getting
    /// clobbered by an earlier one that happened to already be resolved)
    /// would still pass a test that only checked "the vector is
    /// non-empty" or "contains at least one Diamond".
    #[test]
    fn slide_path_kinds_distinguishes_every_new_kind_at_its_own_document_position() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("a#1", Some(br#"<a:prstGeom prst="triangle"/>"#)),
                shape_node("a#2", Some(br#"<a:prstGeom prst="rect"/>"#)),
                shape_node("a#3", Some(br#"<a:prstGeom prst="diamond"/>"#)),
                shape_node("a#4", Some(br#"<a:prstGeom prst="rtTriangle"/>"#)),
                shape_node("a#5", None),
                shape_node("a#6", Some(br#"<a:prstGeom prst="flowChartConnector"/>"#)),
                shape_node("a#7", Some(br#"<a:prstGeom prst="flowChartDecision"/>"#)),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let (kinds, _custom_paths) = slide_path_kinds(&tree);
        assert_eq!(
            kinds,
            vec![
                (
                    ObjectId::from_key("a#1"),
                    PathKind::Triangle { adj: 50_000 }
                ),
                (ObjectId::from_key("a#3"), PathKind::Diamond),
                (ObjectId::from_key("a#4"), PathKind::RightTriangle),
                (ObjectId::from_key("a#6"), PathKind::Ellipse),
                (ObjectId::from_key("a#7"), PathKind::Diamond),
            ],
            "each shape must keep its own document position and its own \
             specific, distinct kind -- rect/no-prstGeom shapes excluded, \
             every other shape's own value distinct and correct"
        );
    }

    /// Round-3 counterpart of the test above: this round's five brand-new
    /// kinds plus both of its new aliases onto existing geometry
    /// (`flowChartSort`->`Diamond`, `flowChartOfflineStorage`->
    /// `FlowChartMerge`), eight shapes total, each at its own distinct
    /// document position, interleaved with rect/no-`prstGeom` shapes that
    /// must stay excluded -- same overwrite/ordering bar as the round-1
    /// test: a bug that let an earlier shape's resolved kind leak onto a
    /// later, genuinely different shape would fail this, not just a
    /// "some non-Rect kind was found somewhere" check.
    #[test]
    fn slide_path_kinds_distinguishes_every_round3_kind_at_its_own_document_position() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("b#1", Some(br#"<a:prstGeom prst="dodecagon"/>"#)),
                shape_node("b#2", Some(br#"<a:prstGeom prst="rect"/>"#)),
                shape_node(
                    "b#3",
                    Some(br#"<a:prstGeom prst="flowChartOffpageConnector"/>"#),
                ),
                shape_node("b#4", None),
                shape_node("b#5", Some(br#"<a:prstGeom prst="flowChartPunchedCard"/>"#)),
                shape_node("b#6", Some(br#"<a:prstGeom prst="flowChartMerge"/>"#)),
                shape_node("b#7", Some(br#"<a:prstGeom prst="flowChartCollate"/>"#)),
                shape_node("b#8", Some(br#"<a:prstGeom prst="flowChartSort"/>"#)),
                shape_node(
                    "b#9",
                    Some(br#"<a:prstGeom prst="flowChartOfflineStorage"/>"#),
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let (kinds, _custom_paths) = slide_path_kinds(&tree);
        assert_eq!(
            kinds,
            vec![
                (ObjectId::from_key("b#1"), PathKind::Dodecagon),
                (
                    ObjectId::from_key("b#3"),
                    PathKind::FlowChartOffpageConnector
                ),
                (ObjectId::from_key("b#5"), PathKind::FlowChartPunchedCard),
                (ObjectId::from_key("b#6"), PathKind::FlowChartMerge),
                (ObjectId::from_key("b#7"), PathKind::FlowChartCollate),
                (ObjectId::from_key("b#8"), PathKind::Diamond),
                (ObjectId::from_key("b#9"), PathKind::FlowChartMerge),
            ],
            "every round-3 shape (five new kinds plus two new aliases) must \
             keep its own document position and its own correct kind -- \
             rect/no-prstGeom shapes excluded"
        );
    }

    /// `slide_path_kinds` end to end for `roundRect`: two shapes, two
    /// distinct `adj` values, each keeping its own -- same overwrite-bar
    /// as the round-1/round-3 structure tests above, but for a kind that
    /// (unlike every other one they cover) actually carries a per-shape
    /// payload.
    #[test]
    fn slide_path_kinds_carries_each_round_rect_shapes_own_adj_value() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("c#1", Some(br#"<a:prstGeom prst="roundRect"/>"#)),
                shape_node(
                    "c#2",
                    Some(
                        br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 8000"/></a:avLst></a:prstGeom>"#,
                    ),
                ),
                shape_node("c#3", Some(br#"<a:prstGeom prst="rect"/>"#)),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let (kinds, _custom_paths) = slide_path_kinds(&tree);
        assert_eq!(
            kinds,
            vec![
                (
                    ObjectId::from_key("c#1"),
                    PathKind::RoundRect {
                        radius_pct1000: 16_667
                    }
                ),
                (
                    ObjectId::from_key("c#2"),
                    PathKind::RoundRect {
                        radius_pct1000: 8_000
                    }
                ),
            ],
            "each roundRect shape must keep its own distinct adj value \
             (default vs explicit), and the plain rect shape stays excluded"
        );
    }

    fn graphic_frame_node(id_key: &str) -> ShapeNode {
        graphic_frame_node_with_uri(id_key, None)
    }

    fn graphic_frame_node_with_uri(id_key: &str, uri: Option<&str>) -> ShapeNode {
        ShapeNode::GraphicFrame(xenon_model::tree::GraphicFrame {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            xfrm: None,
            graphic_ref: uri.map(|u| xenon_model::tree::GraphicRef { uri: u.to_string() }),
            ole_spid: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    fn group_node(id_key: &str, children: Vec<ShapeNode>) -> ShapeNode {
        ShapeNode::Group(xenon_model::tree::GroupShape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            grp_sp_pr: None,
            children,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    #[test]
    fn slide_unpaintable_ids_lists_only_graphic_frames_including_nested_in_groups() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("a#1", Some(br#"<a:prstGeom prst="rect"/>"#)),
                graphic_frame_node("a#2"),
                group_node(
                    "a#3",
                    vec![graphic_frame_node("a#4"), shape_node("a#5", None)],
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let mut ids = slide_unpaintable_ids(&tree);
        ids.sort();
        let mut expected = vec![ObjectId::from_key("a#2"), ObjectId::from_key("a#4")];
        expected.sort();
        assert_eq!(ids, expected);
    }

    /// STRUCTURE, not just presence: five graphic frames -- one OLE, one
    /// chart, one with no `graphic_ref` at all, one OLE nested inside a
    /// group, one whose `uri` is a near-miss (same string plus a trailing
    /// character) -- interleaved with an ordinary shape. Only the two
    /// genuinely-OLE ids may come back, and the "OLE nested in a group"
    /// case proves group descent actually reaches this classification (an
    /// implementation that only checked `tree.shapes` top-level entries
    /// would still pass a test with no nested case).
    #[test]
    fn slide_ole_object_ids_recognizes_only_the_ole_graphic_data_uri_including_nested_in_groups() {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("a#1", Some(br#"<a:prstGeom prst="rect"/>"#)),
                graphic_frame_node_with_uri("a#2", Some(OLE_OBJECT_GRAPHIC_DATA_URI)),
                graphic_frame_node_with_uri(
                    "a#3",
                    Some("http://schemas.openxmlformats.org/drawingml/2006/chart"),
                ),
                graphic_frame_node_with_uri("a#4", None),
                group_node(
                    "a#5",
                    vec![graphic_frame_node_with_uri(
                        "a#6",
                        Some(OLE_OBJECT_GRAPHIC_DATA_URI),
                    )],
                ),
                graphic_frame_node_with_uri(
                    "a#7",
                    Some(&format!("{OLE_OBJECT_GRAPHIC_DATA_URI}x")),
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let mut ids = slide_ole_object_ids(&tree);
        ids.sort();
        let mut expected = vec![ObjectId::from_key("a#2"), ObjectId::from_key("a#6")];
        expected.sort();
        assert_eq!(
            ids, expected,
            "only the two exact-URI OLE graphic frames (one top-level, one \
             nested in a group) may be classified as OLE -- the chart URI, \
             the absent graphic_ref, and the near-miss URI must all be \
             excluded"
        );
    }

    /// Every id [`slide_ole_object_ids`] returns must also appear in
    /// [`slide_unpaintable_ids`]'s own return value -- the subset
    /// relationship both functions' own doc comments claim, checked as a
    /// real property rather than only asserted in prose.
    #[test]
    fn slide_ole_object_ids_is_always_a_subset_of_slide_unpaintable_ids() {
        let tree = ShapeTree {
            shapes: vec![
                graphic_frame_node_with_uri("a#1", Some(OLE_OBJECT_GRAPHIC_DATA_URI)),
                graphic_frame_node_with_uri(
                    "a#2",
                    Some("http://schemas.openxmlformats.org/drawingml/2006/chart"),
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let ole_ids = slide_ole_object_ids(&tree);
        let unpaintable_ids = slide_unpaintable_ids(&tree);
        assert!(
            !ole_ids.is_empty(),
            "sanity: this fixture has a real OLE frame"
        );
        for id in &ole_ids {
            assert!(
                unpaintable_ids.contains(id),
                "{id:?} is classified OLE but missing from slide_unpaintable_ids"
            );
        }
    }

    // -------------------------------------------------- table graphic frames

    fn graphic_frame_node_with_bag(id_key: &str, uri: &str, unknown: UnknownBag) -> ShapeNode {
        ShapeNode::GraphicFrame(xenon_model::tree::GraphicFrame {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            xfrm: None,
            graphic_ref: Some(xenon_model::tree::GraphicRef {
                uri: uri.to_string(),
            }),
            ole_spid: None,
            unknown_attrs: vec![],
            unknown,
            at: at(),
        })
    }

    /// A minimal but fully parseable one-cell table, bagged the same way
    /// `xenon_model::lift::build_graphic_frame` bags a real `a:graphic`
    /// child (one whole-element `UnknownChild` entry).
    fn table_graphic_bag() -> UnknownBag {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Hi</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    /// A table-URI frame whose own `a:tbl` fails to parse (zero
    /// `a:gridCol` entries -- `table_in_graphic_frame_bag`'s own
    /// documented `None` case) -- classified by
    /// [`slide_table_frame_ids`], but must contribute nothing to
    /// [`slide_tables`].
    fn unparseable_table_graphic_bag() -> UnknownBag {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid/></a:tbl></a:graphicData></a:graphic>"#;
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    /// STRUCTURE, not just presence -- same bar as
    /// `slide_ole_object_ids_recognizes_only_the_ole_graphic_data_uri_including_nested_in_groups`:
    /// one real table, one chart, one absent `graphic_ref`, one table
    /// nested inside a group, one near-miss URI (same string plus a
    /// trailing character), interleaved with an ordinary shape. Only the
    /// two genuinely-table-URI ids may come back, group descent included.
    #[test]
    fn slide_table_frame_ids_recognizes_only_the_table_graphic_data_uri_including_nested_in_groups()
    {
        let tree = ShapeTree {
            shapes: vec![
                shape_node("a#1", Some(br#"<a:prstGeom prst="rect"/>"#)),
                graphic_frame_node_with_bag("a#2", TABLE_GRAPHIC_DATA_URI, table_graphic_bag()),
                graphic_frame_node_with_uri(
                    "a#3",
                    Some("http://schemas.openxmlformats.org/drawingml/2006/chart"),
                ),
                graphic_frame_node_with_uri("a#4", None),
                group_node(
                    "a#5",
                    vec![graphic_frame_node_with_bag(
                        "a#6",
                        TABLE_GRAPHIC_DATA_URI,
                        table_graphic_bag(),
                    )],
                ),
                graphic_frame_node_with_uri("a#7", Some(&format!("{TABLE_GRAPHIC_DATA_URI}x"))),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let mut ids = slide_table_frame_ids(&tree);
        ids.sort();
        let mut expected = vec![ObjectId::from_key("a#2"), ObjectId::from_key("a#6")];
        expected.sort();
        assert_eq!(
            ids, expected,
            "only the two exact-URI table graphic frames (one top-level, one \
             nested in a group) may be classified as tables -- the chart URI, \
             the absent graphic_ref, and the near-miss URI must all be \
             excluded"
        );
    }

    /// Every id [`slide_table_frame_ids`] returns must also appear in
    /// [`slide_unpaintable_ids`]'s own return value -- same subset
    /// property [`slide_ole_object_ids_is_always_a_subset_of_slide_unpaintable_ids`]
    /// already proves for the OLE sub-kind.
    #[test]
    fn slide_table_frame_ids_is_always_a_subset_of_slide_unpaintable_ids() {
        let tree = ShapeTree {
            shapes: vec![
                graphic_frame_node_with_bag("a#1", TABLE_GRAPHIC_DATA_URI, table_graphic_bag()),
                graphic_frame_node_with_uri(
                    "a#2",
                    Some("http://schemas.openxmlformats.org/drawingml/2006/chart"),
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let table_ids = slide_table_frame_ids(&tree);
        let unpaintable_ids = slide_unpaintable_ids(&tree);
        assert!(
            !table_ids.is_empty(),
            "sanity: this fixture has a real table frame"
        );
        for id in &table_ids {
            assert!(
                unpaintable_ids.contains(id),
                "{id:?} is classified table but missing from slide_unpaintable_ids"
            );
        }
    }

    /// [`slide_tables`] joins the URI classification against real content
    /// extraction: a genuinely parseable table (top-level and nested in a
    /// group) contributes its real `RawTable`; a table-URI frame whose
    /// own `a:tbl` fails to parse and a chart-URI frame both contribute
    /// nothing, even though the former is still `slide_table_frame_ids`-
    /// classified.
    #[test]
    fn slide_tables_extracts_real_content_and_skips_unparseable_or_non_table_frames() {
        let tree = ShapeTree {
            shapes: vec![
                graphic_frame_node_with_bag("a#1", TABLE_GRAPHIC_DATA_URI, table_graphic_bag()),
                graphic_frame_node_with_bag(
                    "a#2",
                    TABLE_GRAPHIC_DATA_URI,
                    unparseable_table_graphic_bag(),
                ),
                graphic_frame_node_with_uri(
                    "a#3",
                    Some("http://schemas.openxmlformats.org/drawingml/2006/chart"),
                ),
                group_node(
                    "a#4",
                    vec![graphic_frame_node_with_bag(
                        "a#5",
                        TABLE_GRAPHIC_DATA_URI,
                        table_graphic_bag(),
                    )],
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let mut tables = slide_tables(&tree);
        tables.sort_by_key(|(id, _)| *id);
        let ids: Vec<ObjectId> = tables.iter().map(|(id, _)| *id).collect();
        let mut expected = vec![ObjectId::from_key("a#1"), ObjectId::from_key("a#5")];
        expected.sort();
        assert_eq!(
            ids, expected,
            "only the two genuinely-parseable table frames (one top-level, \
             one nested in a group) may contribute -- the unparseable table \
             and the chart frame must both be excluded"
        );
        for (_, table) in &tables {
            assert_eq!(table.col_widths_emu, vec![100]);
            assert_eq!(table.rows[0].cells[0].paragraphs[0].runs[0].text, "Hi");
        }
    }

    /// Every id [`slide_tables`] returns must also appear in
    /// [`slide_table_frame_ids`]'s own return value -- the subset
    /// relationship both functions' own doc comments claim.
    #[test]
    fn slide_tables_ids_are_a_subset_of_slide_table_frame_ids() {
        let tree = ShapeTree {
            shapes: vec![
                graphic_frame_node_with_bag("a#1", TABLE_GRAPHIC_DATA_URI, table_graphic_bag()),
                graphic_frame_node_with_bag(
                    "a#2",
                    TABLE_GRAPHIC_DATA_URI,
                    unparseable_table_graphic_bag(),
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let table_ids: Vec<ObjectId> = slide_tables(&tree).into_iter().map(|(id, _)| id).collect();
        let frame_ids = slide_table_frame_ids(&tree);
        assert!(!table_ids.is_empty(), "sanity: one real table here");
        assert!(
            frame_ids.len() > table_ids.len(),
            "sanity: the unparseable table frame must still classify as a \
             table frame even though it contributes no slide_tables entry"
        );
        for id in &table_ids {
            assert!(
                frame_ids.contains(id),
                "{id:?} is in slide_tables but missing from slide_table_frame_ids"
            );
        }
    }

    // -- cust_geom_path (`a:custGeom` straight-line sub-paths, the
    // aascu layout wedge fixture's own shape of data -- see the
    // function's doc comment for the disclosed v1 scope) --

    /// Unwrap a resolved [`CustomPath`] into its stored x100_000
    /// vertices and its contour table, asserting the table exactly
    /// partitions the vertex list (a slice that ran past its own contour
    /// would read a neighbour's points and still "look right").
    ///
    /// The partition assertion used to be `total <=
    /// CUSTOM_POLYGON_MAX_POINTS` -- a *capacity* check, which is now
    /// meaningless because there is no capacity. Equality against the
    /// real vertex count is the property that was always meant.
    #[track_caller]
    fn unwrap_polygon(
        path: Option<CustomPath>,
        what: &str,
    ) -> (Vec<(i32, i32)>, Vec<CustomContour>) {
        let Some(CustomPath { pts, contours }) = path else {
            panic!("{what} must resolve to a CustomPath, got None");
        };
        assert!(!contours.is_empty(), "{what}: a resolved polygon has contours");
        let total: usize = contours.iter().map(|c| c.span()).sum();
        assert_eq!(
            total,
            pts.len(),
            "{what}: the contour table must exactly partition the vertex list"
        );
        (pts, contours)
    }

    /// [`unwrap_polygon`] for the single-contour case, returning just the
    /// vertices and that contour's length.
    #[track_caller]
    fn unwrap_single(path: Option<CustomPath>, what: &str) -> (Vec<(i32, i32)>, u32) {
        let (pts, live) = unwrap_polygon(path, what);
        assert_eq!(live.len(), 1, "{what} must resolve to exactly one contour");
        let len = live[0].len;
        (pts, len)
    }

    /// The aascu layout's "Freeform 6" pattern: a closed triangle whose
    /// final `lnTo` lands back on the start point -- the duplicate is
    /// deduplicated, leaving the 3 real vertices, each converted to its
    /// x100_000 path-box fraction.
    #[test]
    fn cust_geom_path_reads_a_closed_straight_line_triangle() {
        let bag = bag_with(
            br#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="0" b="0"/><a:pathLst><a:path w="4697" h="367"><a:moveTo><a:pt x="4697" y="0"/></a:moveTo><a:lnTo><a:pt x="4697" y="367"/></a:lnTo><a:lnTo><a:pt x="0" y="218"/></a:lnTo><a:lnTo><a:pt x="4697" y="0"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, len) = unwrap_single(
            cust_geom_path(&bag, (914400, 914400)),
            "a straight-line closed triangle",
        );
        assert_eq!(len, 3, "the final lnTo back onto the start deduplicates");
        assert_eq!(pts[0], (100_000, 0));
        assert_eq!(pts[1], (100_000, 100_000));
        // 218/367 * 100000 = 59400.5..., nearest unit.
        assert_eq!(pts[2], (0, 59_401));
    }

    /// A single `<a:path>` of `moveTo` + `lnTo`, stroked (no `stroke`
    /// attribute, so stroked by ECMA default): one open 2-vertex contour,
    /// which paints as the line segment PowerPoint paints -- not as the
    /// shape's bounding box.
    ///
    /// Transcribed from `Test_Examples/pptx/lo_sd_cshapes.pptx` slide1's
    /// `line` shape, whose geometry is exactly this. `lineInv` and
    /// `straightConnector1` on the same slide are the same pattern. All
    /// three painted a solid 42x42 filled square where the PowerPoint
    /// export paints a thin diagonal (7% of the box inked).
    #[test]
    fn cust_geom_path_keeps_a_stroked_two_vertex_path_as_a_line() {
        let bag = bag_with(
            br#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="0" b="0"/><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, contours) = unwrap_polygon(
            cust_geom_path(&bag, (914_400, 914_400)),
            "a stroked two-vertex line",
        );
        assert_eq!(contours.len(), 1, "one sub-path, one contour");
        assert_eq!(contours[0].len, 2, "both authored vertices survive");
        assert!(
            !contours[0].closed,
            "no a:close was authored, so stroking must not draw a closing \
             edge back to the start"
        );
        assert!(contours[0].stroke, "stroked by ECMA default");
        assert_eq!(pts[0], (0, 0));
        assert_eq!(pts[1], (100_000, 100_000));
    }

    /// The aascu layout's "Freeform 7" pattern: an UNCLOSED path (no
    /// `a:close`, last point differs from the first) -- accepted, all 4
    /// authored vertices kept, filled via the implicit close.
    #[test]
    fn cust_geom_path_accepts_an_unclosed_path_as_implicitly_closed() {
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="5760" h="528"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="5760" y="0"/></a:lnTo><a:lnTo><a:pt x="5760" y="528"/></a:lnTo><a:lnTo><a:pt x="48" y="0"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, len) = unwrap_single(
            cust_geom_path(&bag, (914400, 914400)),
            "an unclosed straight-line path",
        );
        assert_eq!(len, 4, "no dedup: the last point differs from the first");
        assert_eq!(pts[0], (0, 0));
        assert_eq!(pts[1], (100_000, 0));
        assert_eq!(pts[2], (100_000, 100_000));
        // 48/5760 * 100000 = 833.3..., nearest unit.
        assert_eq!(pts[3], (833, 0));
    }

    /// Out-of-scope custom geometry stays on the honest `Rect` fallback
    /// (`None` here): unrecognised ops, malformed curve/arc operands, an
    /// unparseable `fill`/`stroke` attribute, and a lone 2-vertex contour
    /// that is not stroked (no area AND no outline). A 2-vertex contour
    /// that IS stroked is a line segment and now resolves -- see
    /// [`cust_geom_path_keeps_a_stroked_two_vertex_path_as_a_line`].
    ///
    /// A missing `<a:path w= h=>` box is deliberately **not** in this
    /// list any more: ECMA marks those attributes optional and every
    /// preset written out as `custGeom` omits them, so an absent box now
    /// falls back to the shape's own extent. See
    /// `cust_geom_path_defaults_an_absent_path_box_to_the_shape_extent`.
    #[test]
    fn cust_geom_path_rejects_out_of_scope_geometry_to_the_rect_fallback() {
        // `a:arcTo` is no longer out of scope -- see
        // `cust_geom_path_sweeps_an_arc_to_onto_its_own_ellipse`. What
        // remains out of scope is any op this walker does not recognise
        // at all, which must fail the shape rather than be skipped.
        let unknown_op = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:wobbleTo><a:pt x="5" y="5"/></a:wobbleTo></a:path></a:pathLst></a:custGeom>"#,
        );
        assert_eq!(
            cust_geom_path(&unknown_op, (914400, 914400)),
            None,
            "an unrecognised path op fails the shape, never silently skipped"
        );

        // Degenerate arc radii fail the shape rather than fabricating a
        // chord across the gap.
        let flat_arc = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:arcTo wR="0" hR="0" stAng="0" swAng="5400000"/></a:path></a:pathLst></a:custGeom>"#,
        );
        assert_eq!(cust_geom_path(&flat_arc, (914400, 914400)), None, "zero radii");

        // A curve op whose `<a:pt>` count is wrong fails the shape rather
        // than borrowing the next op's first point -- which would produce
        // a plausible wrong curve instead of an obvious bounding box.
        let short_cubic = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:cubicBezTo><a:pt x="1" y="1"/><a:pt x="2" y="2"/></a:cubicBezTo><a:lnTo><a:pt x="9" y="9"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        assert_eq!(
            cust_geom_path(&short_cubic, (914400, 914400)),
            None,
            "a cubicBezTo with 2 of its 3 points is malformed"
        );

        // A second *filled* `a:moveTo` inside ONE `<a:path>` is a real
        // hole. It used to be rejected here, because filling its contours
        // independently would have filled the hole solid -- a plausible
        // wrong answer -- and the nonzero-winding primitive that avoids
        // that did not exist. It does now
        // (`xenon_raster::backend::RasterBackend::fill_quad_polygon_multi`,
        // routed from `crate::render`'s `CustomPolygon` arm), so this must
        // resolve, and **both contours must report the same `sub`** --
        // that is the whole signal the painter keys off to decide they
        // share one winding path.
        let filled_hole = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo><a:close/><a:moveTo><a:pt x="2" y="2"/></a:moveTo><a:lnTo><a:pt x="8" y="2"/></a:lnTo><a:lnTo><a:pt x="8" y="8"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#,
        );
        let (_, hole_contours) =
            unwrap_polygon(cust_geom_path(&filled_hole, (914400, 914400)), "a hole");
        assert_eq!(hole_contours.len(), 2, "outer ring plus hole");
        assert_eq!(
            hole_contours[0].sub, hole_contours[1].sub,
            "one <a:path> means one winding path, however many a:moveTo it has"
        );
        assert!(
            hole_contours.iter().all(|c| c.fill == PathFillMode::Norm),
            "both contours fill; that is what makes it a hole rather than an overlay"
        );

        // An unknown `ST_PathFillMode` / `ST_Boolean` token fails the
        // shape rather than being silently read as the default.
        let bad_fill = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="10" h="10" fill="sparkle"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        assert_eq!(cust_geom_path(&bad_fill, (914400, 914400)), None, "unknown fill mode");
        let bad_stroke = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="10" h="10" stroke="maybe"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        assert_eq!(cust_geom_path(&bad_stroke, (914400, 914400)), None, "unknown stroke boolean");

        // A single 2-vertex contour that cannot be stroked either has
        // neither area nor length: nothing to paint, so the honest `Rect`
        // fallback stands. Its stroked sibling does NOT belong here -- see
        // `cust_geom_path_keeps_a_stroked_two_vertex_path_as_a_line`.
        let degenerate_unstrokable = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="10" h="10" stroke="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        assert_eq!(
            cust_geom_path(&degenerate_unstrokable, (914400, 914400)),
            None,
            "2 vertices and stroke=\"0\": no area and no outline either"
        );

        let no_cust_geom = bag_with(br#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(cust_geom_path(&no_cust_geom, (914400, 914400)), None, "no custGeom at all");
    }

    /// Several `<a:path>` ELEMENTS are independent overlays, each with
    /// its own fill mode and stroke flag, painted in document order --
    /// the `cube`/`bevel`/`callout*` shape of data. Transcribed from
    /// `presetShapeDefinitions.xml`'s own `cube` structure (a `norm`
    /// base, a `darkenLess` face, then a stroke-only edge overlay),
    /// shrunk to triangles.
    ///
    /// Contrast `cust_geom_path_rejects_out_of_scope_geometry_to_the_
    /// rect_fallback`'s `filled_hole` case: two filled contours inside
    /// ONE `<a:path>` mean a hole and are rejected. The nesting level is
    /// the whole distinction, and it is load-bearing.
    #[test]
    fn cust_geom_path_reads_independent_sub_paths_as_separate_contours() {
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo><a:close/></a:path><a:path w="10" h="10" fill="darkenLess" stroke="0"><a:moveTo><a:pt x="10" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo><a:close/></a:path><a:path w="10" h="10" fill="none"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, contours) = unwrap_polygon(cust_geom_path(&bag, (10, 10)), "a three-sub-path cube");
        assert_eq!(contours.len(), 3, "one contour per <a:path>");

        assert_eq!(contours[0].sub, 0);
        assert_eq!(contours[0].fill, PathFillMode::Norm, "no fill= means norm");
        assert!(contours[0].stroke, "no stroke= means stroked");
        assert!(contours[0].closed, "a:close authored");
        assert_eq!(contours[0].len, 3);

        assert_eq!(contours[1].sub, 1);
        assert_eq!(contours[1].fill, PathFillMode::DarkenLess);
        assert!(!contours[1].stroke, "stroke=\"0\" suppresses the outline");
        assert_eq!(contours[1].len, 3);

        assert_eq!(contours[2].sub, 2);
        assert_eq!(contours[2].fill, PathFillMode::None, "fill=\"none\" paints no fill");
        assert!(contours[2].stroke);
        assert!(!contours[2].closed, "no a:close: an open leader line");
        assert_eq!(contours[2].len, 2, "a 2-vertex line is a legal stroke-only contour");

        // The contour table must partition the point list in authored
        // order -- contour 1 starts where contour 0 ends.
        assert_eq!(&pts[..3], &[(0, 0), (100_000, 0), (0, 100_000)]);
        assert_eq!(&pts[3..6], &[(100_000, 0), (100_000, 100_000), (0, 100_000)]);
        assert_eq!(&pts[6..8], &[(0, 0), (100_000, 100_000)]);
    }

    /// `stroke="false"` and `stroke="0"` are the same `ST_Boolean` value
    /// and both occur in real data -- the catalogue writes `false`,
    /// LibreOffice's own export of that catalogue writes `0`. Matching
    /// only one silently strokes contours that must stay unstroked.
    #[test]
    fn cust_geom_path_accepts_both_st_boolean_spellings_of_stroke() {
        let make = |v: &str| {
            let xml = format!(
                r#"<a:custGeom><a:pathLst><a:path w="10" h="10" stroke="{v}"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#
            );
            bag_with(xml.as_bytes())
        };
        for off in ["0", "false"] {
            let (_, c) = unwrap_polygon(cust_geom_path(&make(off), (10, 10)), off);
            assert!(!c[0].stroke, "stroke=\"{off}\" must suppress the outline");
        }
        for on in ["1", "true"] {
            let (_, c) = unwrap_polygon(cust_geom_path(&make(on), (10, 10)), on);
            assert!(c[0].stroke, "stroke=\"{on}\" must keep the outline");
        }
    }

    /// Several `a:moveTo`s inside one `<a:path fill="none">` are several
    /// stroke-only contours, not a hole -- there is no fill for winding
    /// to cancel, so this needs no multi-contour primitive and resolves.
    /// `bevel`'s and `cube`'s edge overlays are exactly this (six and
    /// three `moveTo`s respectively, all unfilled).
    #[test]
    fn cust_geom_path_reads_several_unfilled_contours_in_one_sub_path() {
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo><a:close/></a:path><a:path w="10" h="10" fill="none"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:moveTo><a:pt x="0" y="10"/></a:moveTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let (_, contours) = unwrap_polygon(cust_geom_path(&bag, (10, 10)), "a bevel-style overlay");
        assert_eq!(contours.len(), 3, "1 filled + 2 unfilled edge lines");
        assert_eq!(contours[1].sub, 1);
        assert_eq!(contours[2].sub, 1, "both edge lines belong to sub-path 1");
        assert!(contours[1..].iter().all(|c| c.fill == PathFillMode::None));
        assert!(contours[1..].iter().all(|c| c.len == 2));
    }

    // -- slide_hidden_ids (`p:cNvPr@hidden`, ECMA-376's "shall be
    // displayed" flag; see that function's own doc comment) --

    /// A `p:nv*Pr` bag entry carrying `cNvPr@hidden` -- the shape the
    /// real lift preserves, since `p:nvSpPr` and its siblings are
    /// unmodeled and land in the node's own `UnknownBag` verbatim.
    fn nv_bag(wrapper: &str, hidden: Option<&str>) -> UnknownBag {
        let attr = hidden.map_or(String::new(), |v| format!(r#" hidden="{v}""#));
        bag_with(
            format!(r#"<p:{wrapper}><p:cNvPr id="1" name="X"{attr}/></p:{wrapper}>"#).as_bytes(),
        )
    }

    fn hidden_shape(id_key: &str, hidden: Option<&str>) -> ShapeNode {
        let ShapeNode::Shape(mut s) = shape_node(id_key, None) else {
            unreachable!()
        };
        s.unknown = nv_bag("nvSpPr", hidden);
        ShapeNode::Shape(s)
    }

    fn hidden_group(id_key: &str, hidden: Option<&str>, children: Vec<ShapeNode>) -> ShapeNode {
        let ShapeNode::Group(mut g) = group_node(id_key, children) else {
            unreachable!()
        };
        g.unknown = nv_bag("nvGrpSpPr", hidden);
        ShapeNode::Group(g)
    }

    /// `hidden="1"` on a **group** hides every descendant, not just the
    /// group node itself -- the driving fixture's exact shape, and the
    /// reason this cannot be a flat per-node filter.
    ///
    /// Also pins the direction of the recursion: a child that declares
    /// nothing is still hidden by its parent, and a child cannot un-hide
    /// itself out of a hidden parent.
    #[test]
    fn slide_hidden_ids_hides_every_descendant_of_a_hidden_group() {
        let tree = ShapeTree {
            shapes: vec![
                hidden_shape("vis#1", None),
                hidden_group(
                    "grp#2",
                    Some("1"),
                    vec![
                        hidden_shape("inner#3", None),
                        hidden_group(
                            "innergrp#4",
                            None,
                            vec![hidden_shape("deep#5", Some("0"))],
                        ),
                    ],
                ),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let hidden = slide_hidden_ids(&tree);
        let want: Vec<ObjectId> = ["grp#2", "inner#3", "innergrp#4", "deep#5"]
            .iter()
            .map(|k| ObjectId::from_key(k))
            .collect();
        assert_eq!(
            hidden, want,
            "the hidden group and everything under it at every depth --              including `deep#5`, which declares hidden=\"0\" and still              cannot un-hide itself out of a hidden ancestor"
        );
        assert!(
            !hidden.contains(&ObjectId::from_key("vis#1")),
            "a sibling outside the hidden group is untouched"
        );
    }

    /// `hidden` is an `ST_Boolean`, and only `1`/`true` hide. An
    /// unrecognized token is treated as **visible**: erring toward
    /// showing content is recoverable by eye, whereas hiding a shape
    /// because its flag failed to parse deletes visible content with no
    /// signal at all.
    #[test]
    fn slide_hidden_ids_reads_st_boolean_and_defaults_to_visible() {
        for (val, want) in [
            (Some("1"), true),
            (Some("true"), true),
            (Some("0"), false),
            (Some("false"), false),
            (Some("yes"), false),
            (Some(""), false),
            (None, false),
        ] {
            let tree = ShapeTree {
                shapes: vec![hidden_shape("s#1", val)],
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            };
            assert_eq!(
                !slide_hidden_ids(&tree).is_empty(),
                want,
                "hidden={val:?} must resolve to hidden={want}"
            );
        }
    }

    /// `hidden` applies to every drawable kind, not only `p:sp` --
    /// `lo_sd_tablescale.pptx` hides a `p:graphicFrame` AND a `p:pic` on
    /// its slideMaster, so a matcher that only knew `nvSpPr` would miss
    /// both of the corpus's other two real occurrences.
    #[test]
    fn slide_hidden_ids_covers_every_nv_pr_wrapper() {
        for wrapper in ["nvSpPr", "nvGrpSpPr", "nvPicPr", "nvGraphicFramePr", "nvCxnSpPr"] {
            let ShapeNode::Shape(mut s) = shape_node("k#1", None) else {
                unreachable!()
            };
            s.unknown = nv_bag(wrapper, Some("1"));
            let tree = ShapeTree {
                shapes: vec![ShapeNode::Shape(s)],
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            };
            assert_eq!(
                slide_hidden_ids(&tree).len(),
                1,
                "hidden must be read through the <p:{wrapper}> wrapper"
            );
        }
    }

    /// A `a:cubicBezTo` becomes exactly [`CUSTOM_CURVE_CHORDS`] chords,
    /// and every vertex lies on the **true** cubic — checked against the
    /// Bernstein polynomial computed independently here, not against a
    /// recorded run. The curve is the standard "circle quadrant"
    /// approximation control net, so a wrong evaluation (control points
    /// swapped, `t` off by one step, the elevation applied to a cubic)
    /// lands visibly off it.
    #[test]
    fn cust_geom_path_flattens_a_cubic_bezier_into_measured_chords() {
        // p0 (0,0) -> p3 (1000,1000), bulging through (0,552)/(448,1000).
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="1000" h="1000"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:cubicBezTo><a:pt x="0" y="552"/><a:pt x="448" y="1000"/><a:pt x="1000" y="1000"/></a:cubicBezTo><a:close/></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, contours) = unwrap_polygon(cust_geom_path(&bag, (1000, 1000)), "a cubic");
        assert_eq!(contours.len(), 1);
        let n = usize::try_from(CUSTOM_CURVE_CHORDS).expect("positive");
        assert_eq!(
            contours[0].span(),
            1 + n,
            "the moveTo start plus one vertex per chord"
        );

        // Independent Bernstein evaluation, in the same x100_000 units.
        let (p0, c1, c2, p3) = ((0.0, 0.0), (0.0, 552.0), (448.0, 1000.0), (1000.0, 1000.0));
        for k in 1..=n {
            #[allow(clippy::cast_precision_loss)]
            let t = k as f64 / n as f64;
            let u = 1.0 - t;
            let bez = |a: f64, b: f64, c: f64, d: f64| {
                u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
            };
            let want = (bez(p0.0, c1.0, c2.0, p3.0), bez(p0.1, c1.1, c2.1, p3.1));
            let got = pts[k];
            #[allow(clippy::cast_precision_loss)]
            let (gx, gy) = (f64::from(got.0) / 100.0, f64::from(got.1) / 100.0);
            assert!(
                (gx - want.0).abs() < 1.0 && (gy - want.1).abs() < 1.0,
                "chord {k} landed at ({gx:.1},{gy:.1}), the true cubic is at \
                 ({:.1},{:.1})",
                want.0,
                want.1
            );
        }
        assert_eq!(
            pts[n],
            (100_000, 100_000),
            "the last chord must land exactly on the curve's own endpoint"
        );
    }

    /// `a:arcTo` sweeps the ellipse it names, starting from the path's
    /// current point, which ECMA places ON that ellipse at `stAng`.
    ///
    /// A quarter turn of a circle, chosen so the endpoint is exact and
    /// hand-checkable: the current point `(200000,100000)` at `stAng=0`
    /// puts the centre at `(100000,100000)`, and sweeping `+90 degrees`
    /// must land on `(100000,200000)` -- straight down, a quarter of the
    /// way round. Every intermediate vertex must sit on the circle too,
    /// which is what catches a centre computed from the wrong end of the
    /// sweep.
    ///
    /// **The box is 200000 units rather than 200 on purpose.** Vertices
    /// are rounded to whole authored units, so on a 100-unit radius one
    /// unit of rounding is a whole 1% of the radius and swamps the
    /// property being tested; at 100000 it is 0.001% and what remains is
    /// the arc geometry itself. (The fractions asserted below are
    /// unchanged by the scaling -- they are fractions of the box.)
    #[test]
    fn cust_geom_path_sweeps_an_arc_to_onto_its_own_ellipse() {
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="200000" h="200000"><a:moveTo><a:pt x="200000" y="100000"/></a:moveTo><a:arcTo wR="100000" hR="100000" stAng="0" swAng="5400000"/><a:close/></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, contours) = unwrap_polygon(cust_geom_path(&bag, (200_000, 200_000)), "a quarter arc");
        assert_eq!(contours.len(), 1);
        let n = contours[0].span();
        assert!(n > 3, "a 90 degree sweep flattens to several chords, got {n}");
        assert_eq!(pts[0], (100_000, 50_000), "the authored start point");
        assert_eq!(
            pts[n - 1],
            (50_000, 100_000),
            "a +90 degree sweep from angle 0 lands a quarter turn on"
        );
        // Every vertex on the circle of radius 100 centred at (100,100),
        // in x100_000 fractions of the 200-unit box: centre (50_000,
        // 50_000), radius 50_000.
        for &(x, y) in &pts[..n] {
            let (dx, dy) = (i64::from(x) - 50_000, i64::from(y) - 50_000);
            let r2 = dx * dx + dy * dy;
            let want = 50_000i64 * 50_000;
            assert!(
                (r2 - want).abs() < want / 500,
                "vertex ({x},{y}) is not on the arc's own circle"
            );
        }
    }

    /// The largest gap, in EMU, between the TRUE curve (`curve(t)`, `t` in `0..=1`, sampled 4,000 times) and the polyline through `poly`.
    fn max_gap_to_polyline(curve: impl Fn(f64) -> (f64, f64), poly: &[(f64, f64)]) -> f64 {
        let seg_dist = |p: (f64, f64), a: (f64, f64), b: (f64, f64)| -> f64 {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 {
                (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
        };
        (0..=4000)
            .map(|i| {
                let p = curve(f64::from(i) / 4000.0);
                poly.windows(2)
                    .map(|w| seg_dist(p, w[0], w[1]))
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(0.0, f64::max)
    }

    /// One contour's vertices in EMU, from the x100_000 fractions of a square path box `box_emu` wide.
    fn contour_emu(
        pts: &[(i32, i32)],
        contours: &[CustomContour],
        which: usize,
        box_emu: f64,
    ) -> Vec<(f64, f64)> {
        let start: usize = contours[..which].iter().map(|c| c.span()).sum();
        pts[start..start + contours[which].span()]
            .iter()
            .map(|&(x, y)| {
                (
                    f64::from(x) * box_emu / 100_000.0,
                    f64::from(y) * box_emu / 100_000.0,
                )
            })
            .collect()
    }

    /// A tenth of a pixel at scale 1 (952.5 EMU), the flatness every curve of a `custGeom` is held to: a chord a tenth of a pixel off its curve is
    /// invisible under the corpus metric's sigma-2 blur, an 8-chord quarter circle 600 px wide (2.9 px off) is not.
    const FLAT_EMU: f64 = 1_000.0;

    /// A cubic Bezier is flattened into as many chords as its size needs, not a fixed eight. **A quarter circle of radius 600 px** (5,715,000 EMU,
    /// the standard four-control-point approximation) drawn in eight chords leaves each chord 2.9 px off its curve -- the faceted edge of the
    /// `lo_oox_tdf144742_funnel` custGeom funnel; held to [`FLAT_EMU`] it takes about sixty. The true curve is evaluated independently here from
    /// the Bernstein form.
    #[test]
    fn cust_geom_path_holds_a_large_cubic_bezier_within_a_tenth_of_a_pixel() {
        let r = 5_715_000.0_f64;
        let k = 0.552_284_749_8 * r;
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="5715000" h="5715000"><a:moveTo><a:pt x="5715000" y="0"/></a:moveTo><a:cubicBezTo><a:pt x="5715000" y="3156308"/><a:pt x="3156308" y="5715000"/><a:pt x="0" y="5715000"/></a:cubicBezTo><a:close/></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, contours) = unwrap_polygon(
            cust_geom_path(&bag, (5_715_000, 5_715_000)),
            "a large cubic quarter circle",
        );
        let poly = contour_emu(&pts, &contours, 0, r);
        let bez = |t: f64| {
            let u = 1.0 - t;
            let at = |a: f64, b: f64, c: f64, d: f64| {
                u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
            };
            (at(r, r, k, 0.0), at(0.0, k, r, r))
        };
        let gap = max_gap_to_polyline(bez, &poly);
        assert!(
            gap <= FLAT_EMU,
            "{} chords leave the curve {gap:.0} EMU ({:.2} px) off, more than {FLAT_EMU} EMU",
            poly.len() - 1,
            gap / 9_525.0
        );
    }

    /// An `a:arcTo` takes the chord step its own radius needs. **A full circle 300 px in radius** (2,857,500 EMU) at the old finest step, 5.625
    /// degrees, leaves each chord 3,400 EMU (0.36 px) off the circle; at 2.5 degrees it is 680 EMU. Every vertex stays on the circle and each
    /// chord's midpoint within [`FLAT_EMU`] of it.
    #[test]
    fn cust_geom_path_holds_a_large_arc_within_a_tenth_of_a_pixel() {
        let r = 2_857_500.0_f64;
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="5715000" h="5715000"><a:moveTo><a:pt x="5715000" y="2857500"/></a:moveTo><a:arcTo wR="2857500" hR="2857500" stAng="0" swAng="21600000"/><a:close/></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, contours) = unwrap_polygon(
            cust_geom_path(&bag, (5_715_000, 5_715_000)),
            "a large full circle arc",
        );
        let poly = contour_emu(&pts, &contours, 0, 5_715_000.0);
        let radial = |p: (f64, f64)| ((p.0 - r).powi(2) + (p.1 - r).powi(2)).sqrt();
        for (i, p) in poly.iter().enumerate() {
            assert!(
                (radial(*p) - r).abs() < 100.0,
                "vertex {i} is off the circle"
            );
        }
        for (i, w) in poly.windows(2).enumerate() {
            let mid = ((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0);
            let sag = r - radial(mid);
            assert!(
                sag <= FLAT_EMU,
                "chord {i} of {} cuts the circle by {sag:.0} EMU ({:.2} px), more than {FLAT_EMU} EMU",
                poly.len() - 1,
                sag / 9_525.0
            );
        }
    }

    /// An arc in a TINY path box is not snapped onto that box's unit grid. `lo_sd_cshapes` writes `flowChartMagneticDisk` out as `custGeom` with
    /// `<a:path w="6" h="6">` and `<a:arcTo wR="3" hR="1" ...>`: rounding every flattened vertex to a whole unit of a 6 x 6 box leaves a handful
    /// of distinct points, which at a fine chord step collapsed the cylinder into a box (and at the old 22.5 degrees a crude octagon). Each
    /// vertex now goes to its x100_000 fraction from its exact position, the way the Bezier flattener does it, so the half ellipse is smooth
    /// and every vertex sits on it.
    #[test]
    fn cust_geom_path_does_not_snap_an_arc_in_a_tiny_path_box_onto_its_unit_grid() {
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="6" h="6"><a:moveTo><a:pt x="0" y="1"/></a:moveTo><a:arcTo wR="3" hR="1" stAng="10800000" swAng="10800000"/><a:lnTo><a:pt x="6" y="5"/></a:lnTo><a:arcTo wR="3" hR="1" stAng="0" swAng="10800000"/><a:close/></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, contours) = unwrap_polygon(cust_geom_path(&bag, (400_000, 400_000)), "a disc");
        assert_eq!(contours.len(), 1);
        let on = |p: (i32, i32), cy: f64| -> f64 {
            // The ellipse centred (3, cy) with radii (3, 1) in the 6 x 6 box, as a normalised radius.
            let (x, y) = (
                f64::from(p.0) * 6.0 / 100_000.0,
                f64::from(p.1) * 6.0 / 100_000.0,
            );
            (((x - 3.0) / 3.0).powi(2) + ((y - cy) / 1.0).powi(2)).sqrt()
        };
        // The first half ellipse is centred at y = 1, the second at y = 5; each has many vertices, none off it.
        let first: Vec<_> = pts
            .iter()
            .copied()
            .take_while(|&(_, y)| y <= 100_000 / 6 + 1)
            .collect();
        assert!(
            first.len() > 20,
            "the top arc keeps its chords, got {}",
            first.len()
        );
        for &p in &pts[..first.len()] {
            assert!(
                (on(p, 1.0) - 1.0).abs() < 0.002,
                "vertex {p:?} is off the top ellipse"
            );
        }
        let distinct: std::collections::BTreeSet<_> = pts.iter().copied().collect();
        assert!(
            distinct.len() > 40,
            "a smooth disc has dozens of distinct vertices, a grid-snapped one a handful: {}",
            distinct.len()
        );
    }

    /// **How many other contours a shape has must not coarsen an arc.** The flattening used to be fitted to a vertex budget -- twelve contours
    /// (one past the eleven it allowed) fell back to the COARSEST step, 22.5 degrees, so a circle 150 px in radius was drawn as a 16-gon whose
    /// chords cut 27,000 EMU (2.8 px) deep: the faceted purple arc of `lo_sd_slide-section-test`'s slide 8. The vertices live in a side table
    /// with no capacity now, so the budget is gone and the radius alone picks the step.
    #[test]
    fn cust_geom_path_keeps_every_arc_fine_however_many_contours_the_shape_has() {
        let r = 1_428_750.0_f64;
        let one = r#"<a:path w="5715000" h="5715000"><a:moveTo><a:pt x="2857500" y="1428750"/></a:moveTo><a:arcTo wR="1428750" hR="1428750" stAng="0" swAng="21600000"/><a:close/></a:path>"#;
        let xml = format!(
            "<a:custGeom><a:pathLst>{}</a:pathLst></a:custGeom>",
            one.repeat(12)
        );
        let bag = bag_with(xml.as_bytes());
        let (pts, contours) = unwrap_polygon(
            cust_geom_path(&bag, (5_715_000, 5_715_000)),
            "twelve circles",
        );
        assert_eq!(contours.len(), 12);
        for which in [0, 11] {
            let poly = contour_emu(&pts, &contours, which, 5_715_000.0);
            let c = (r, r); // the arc's start (2857500, 1428750) is r to the right of its centre
            let radial = |p: (f64, f64)| ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt();
            for w in poly.windows(2) {
                let mid = ((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0);
                let sag = r - radial(mid);
                assert!(
                    sag <= FLAT_EMU,
                    "contour {which}: a chord cuts its circle by {sag:.0} EMU, more than {FLAT_EMU} EMU"
                );
            }
        }
    }

    /// **The quadratic-to-cubic degree elevation is EXACT.** This pins
    /// that as a property, not a hope: the flattened `quadBezTo` vertices
    /// must equal the quadratic Bernstein form `u^2 p0 + 2ut c + t^2 p2`
    /// evaluated independently, to the last integer unit.
    ///
    /// If someone later replaces the elevation with a "proper" quadratic
    /// evaluator this test keeps passing; if someone replaces it with an
    /// approximation, it fails. That is the point.
    #[test]
    fn quad_bez_degree_elevation_is_exact_not_approximate() {
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="1200" h="900"><a:moveTo><a:pt x="0" y="900"/></a:moveTo><a:quadBezTo><a:pt x="600" y="-300"/><a:pt x="1200" y="900"/></a:quadBezTo><a:close/></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, contours) = unwrap_polygon(cust_geom_path(&bag, (1200, 900)), "a quadratic");
        let n = i128::from(CUSTOM_CURVE_CHORDS);
        assert_eq!(contours[0].span(), 1 + usize::try_from(n).expect("positive"));

        // Exact integer quadratic Bernstein, scaled the same way the
        // producer scales: value * 100_000 / box, half-away-from-zero.
        let (p0, c, p2) = ((0i128, 900i128), (600i128, -300i128), (1200i128, 900i128));
        for k in 1..=n {
            let u = n - k;
            let q = |a: i128, m: i128, b: i128| u * u * a + 2 * u * k * m + k * k * b;
            let want = (
                round_emu(q(p0.0, c.0, p2.0) * 100_000, n * n * 1200),
                round_emu(q(p0.1, c.1, p2.1) * 100_000, n * n * 900),
            );
            let got = pts[usize::try_from(k).expect("positive")];
            assert_eq!(
                (i64::from(got.0), i64::from(got.1)),
                want,
                "chord {k}: the elevated cubic must reproduce the quadratic \
                 exactly, not approximately"
            );
        }
    }

    /// `<a:path>`'s `w`/`h` are **per-sub-path**, and real data varies
    /// them within one shape. Transcribed verbatim from
    /// `lo_sd_cshapes.pptx`'s `flowChartInternalStorage`: the body is
    /// authored in a `w="1" h="1"` box and the two divider lines in a
    /// `w="8" h="8"` one, so the dividers sit at exactly 1/8 of the
    /// shape (matching its own `<a:rect l="wd8" t="hd8">`).
    ///
    /// Reading the box once from the first sub-path scaled those dividers
    /// by 8 and painted a line seven shape-widths long across the slide —
    /// found by looking at the render, not by any test, which is why this
    /// one exists.
    #[test]
    fn cust_geom_path_reads_each_sub_paths_own_coordinate_box() {
        let bag = bag_with(
            br#"<a:custGeom><a:avLst/><a:gdLst/><a:pathLst><a:path w="1" h="1" stroke="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="1" y="0"/></a:lnTo><a:lnTo><a:pt x="1" y="1"/></a:lnTo><a:lnTo><a:pt x="0" y="1"/></a:lnTo><a:close/></a:path><a:path w="8" h="8" fill="none"><a:moveTo><a:pt x="1" y="0"/></a:moveTo><a:lnTo><a:pt x="1" y="8"/></a:lnTo><a:moveTo><a:pt x="0" y="1"/></a:moveTo><a:lnTo><a:pt x="8" y="1"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, contours) = unwrap_polygon(
            cust_geom_path(&bag, (914_400, 914_400)),
            "flowChartInternalStorage",
        );
        assert_eq!(contours.len(), 3, "the body plus two divider lines");
        assert_eq!(
            &pts[..4],
            &[(0, 0), (100_000, 0), (100_000, 100_000), (0, 100_000)],
            "the body spans its own w=1 h=1 box edge to edge"
        );
        assert_eq!(
            &pts[4..8],
            &[(12_500, 0), (12_500, 100_000), (0, 12_500), (100_000, 12_500)],
            "the dividers are fractions of their OWN w=8 h=8 box -- 1/8 \
             across and 1/8 down, spanning the full shape, NOT eight times \
             its width"
        );
        for &(x, y) in &pts[..8] {
            assert!(
                (0..=100_000).contains(&x) && (0..=100_000).contains(&y),
                "({x},{y}) escapes the shape box"
            );
        }
    }

    /// `a:close` resets the current point to the START of the figure it
    /// closed, so an `a:lnTo` after a `close` is well-formed: it begins a
    /// new contour from that start point. Transcribed from
    /// `lo_sd_cshapes.pptx`'s `accentCallout1` sub-path 1, whose accent
    /// bar is authored exactly `moveTo P, close, lnTo Q` and means the
    /// single line P->Q.
    ///
    /// Found by the `render_e2e` prediction assertion, not by reading:
    /// treating this as "ops after close, reject the shape" silently cost
    /// all six `accent*Callout*` shapes, and the census-predicted count
    /// came in at 90 instead of 96 until it was fixed.
    #[test]
    fn cust_geom_path_treats_an_ln_to_after_a_close_as_a_new_contour() {
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo><a:close/></a:path><a:path w="10" h="10" fill="none"><a:moveTo><a:pt x="2" y="2"/></a:moveTo><a:close/><a:lnTo><a:pt x="8" y="8"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, contours) =
            unwrap_polygon(cust_geom_path(&bag, (10, 10)), "an accent callout's bar");
        assert_eq!(
            contours.len(),
            2,
            "the degenerate one-point figure the close closed paints \
             nothing and is dropped, leaving the body and the bar"
        );
        assert_eq!(contours[1].len, 2, "the bar is the line P->Q");
        assert_eq!(contours[1].fill, PathFillMode::None);
        assert_eq!(
            &pts[3..5],
            &[(20_000, 20_000), (80_000, 80_000)],
            "the new contour starts at the closed figure's own start point"
        );
    }

    /// A lone `a:moveTo` with no `a:lnTo` after it draws nothing at all,
    /// so it is dropped rather than failing the shape or contributing a
    /// 1-vertex contour a slice could later read past.
    #[test]
    fn cust_geom_path_drops_a_contour_that_paints_nothing() {
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo><a:close/><a:moveTo><a:pt x="5" y="5"/></a:moveTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, contours) = unwrap_polygon(cust_geom_path(&bag, (10, 10)), "a trailing bare moveTo");
        assert_eq!(contours.len(), 1, "the bare moveTo contributes no contour");
        assert_eq!(contours[0].len, 3);
        // Was `pts[3] == (0, 0)`: with a fixed 128-entry array the only
        // way to say "no orphan vertex" was that the next slot still held
        // its zero padding. The vertex list is a `Vec` now, so the length
        // says it directly -- and says it more strongly, since a 3-entry
        // `Vec` cannot carry an orphan at all.
        assert_eq!(
            pts.len(),
            3,
            "and leaves no orphan vertex behind it in the point list"
        );
    }

    /// The App K B.9 case this whole ticket exists for: a preset written
    /// out as `custGeom`, with its own `gdLst` intact and its points
    /// naming guides rather than carrying numbers. Transcribed verbatim
    /// from `Test_Examples/pptx/lo_sd_cshapes.pptx`'s own
    /// `flowChartManualOperation` (an inverted trapezoid), which before
    /// the evaluator resolved nothing and painted a square.
    ///
    /// Against a 1000x600 box: `x2 = */ w 4 5` = 800 and
    /// `x3 = */ w 1 5` = 200, so the four vertices are (0,0), (1000,0),
    /// (800,600), (200,600) -- i.e. 0/100000, 100000/0, 80000/100000,
    /// 20000/100000 as x100_000 fractions.
    #[test]
    fn cust_geom_path_resolves_a_preset_written_out_with_guide_coordinates() {
        let bag = bag_with(
            br#"<a:custGeom><a:avLst/><a:gdLst><a:gd name="x2" fmla="*/ w 4 5"/><a:gd name="x3" fmla="*/ w 1 5"/></a:gdLst><a:pathLst><a:path><a:moveTo><a:pt x="l" y="t"/></a:moveTo><a:lnTo><a:pt x="r" y="t"/></a:lnTo><a:lnTo><a:pt x="x2" y="b"/></a:lnTo><a:lnTo><a:pt x="x3" y="b"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, len) = unwrap_single(
            cust_geom_path(&bag, (1000, 600)),
            "guide-valued custGeom",
        );
        assert_eq!(len, 4, "four vertices");
        assert_eq!(pts[0], (0, 0), "(l,t)");
        assert_eq!(pts[1], (100_000, 0), "(r,t)");
        assert_eq!(pts[2], (80_000, 100_000), "(x2,b) -> w*4/5");
        assert_eq!(pts[3], (20_000, 100_000), "(x3,b) -> w*1/5");
    }

    /// ECMA marks `<a:path>`'s `w`/`h` optional and every preset written
    /// out as `custGeom` omits them, so an absent box takes the shape's
    /// own extent as the coordinate space rather than rejecting the
    /// shape. With literal coordinates spanning a 10x10 box inside a
    /// 10x10 shape, the fractions are the full range.
    #[test]
    fn cust_geom_path_defaults_an_absent_path_box_to_the_shape_extent() {
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, len) = unwrap_single(
            cust_geom_path(&bag, (10, 10)),
            "an absent path box falling back to the shape extent",
        );
        assert_eq!(len, 3);
        assert_eq!(pts[0], (0, 0));
        assert_eq!(pts[1], (100_000, 0));
        assert_eq!(pts[2], (0, 100_000));
        // With no extent to fall back to there is no coordinate space at
        // all, so the shape honestly degrades instead of dividing by zero.
        assert_eq!(cust_geom_path(&bag, (0, 0)), None);
    }

    /// **`w` and `h` default independently.** One declared axis must
    /// survive its sibling's absence: ECMA has them as two separate
    /// optional attributes, and requiring both meant a `<a:path h="...">`
    /// with no `w` silently threw the declared `h` away and measured y
    /// against the shape extent instead.
    ///
    /// Real fixture: `poi_ArtisticEffectSample.pptx`'s `slideLayout2.xml`
    /// "bk object 37", a vertical rule authored `<a:path h="1146810">`
    /// drawing to `y="1146416"` inside a shape 567103 EMU tall. Losing
    /// the `h` drew it 2.02x too long.
    #[test]
    fn cust_geom_path_defaults_each_path_box_axis_on_its_own() {
        // `h` declared, `w` absent: y must divide by 200 (declared), x by
        // 10 (the shape's own width).
        let h_only = bag_with(
            br#"<a:custGeom><a:pathLst><a:path h="200"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="100"/></a:lnTo><a:lnTo><a:pt x="0" y="200"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, len) = unwrap_single(cust_geom_path(&h_only, (10, 20)), "h declared, w absent");
        assert_eq!(len, 3);
        assert_eq!(pts[0], (0, 0));
        assert_eq!(
            pts[1],
            (100_000, 50_000),
            "x against the shape width, y against the DECLARED h"
        );
        assert_eq!(pts[2], (0, 100_000));

        // The mirror image: `w` declared, `h` absent.
        let w_only = bag_with(
            br#"<a:custGeom><a:pathLst><a:path w="200"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="100" y="10"/></a:lnTo><a:lnTo><a:pt x="200" y="0"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let (pts, len) = unwrap_single(cust_geom_path(&w_only, (20, 10)), "w declared, h absent");
        assert_eq!(len, 3);
        assert_eq!(
            pts[1],
            (50_000, 100_000),
            "x against the DECLARED w, y against the shape height"
        );
    }

    /// `a:avLst` supplies the adjust values `a:gdLst` formulas consume,
    /// and a shape's own authored `avLst` value must drive the result --
    /// this is what makes adjustable presets adjustable.
    #[test]
    fn cust_geom_path_feeds_av_lst_adjustments_into_the_gd_list() {
        let make = |adj: &str| {
            let xml = format!(
                r#"<a:custGeom><a:avLst><a:gd name="adj" fmla="val {adj}"/></a:avLst><a:gdLst><a:gd name="x1" fmla="*/ w adj 100000"/></a:gdLst><a:pathLst><a:path><a:moveTo><a:pt x="l" y="t"/></a:moveTo><a:lnTo><a:pt x="x1" y="t"/></a:lnTo><a:lnTo><a:pt x="l" y="b"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#
            );
            bag_with(xml.as_bytes())
        };
        let (pts, _) = unwrap_single(cust_geom_path(&make("25000"), (1000, 600)), "adj 25000");
        assert_eq!(pts[1], (25_000, 0), "adj=25000 -> x1 = w/4");
        let (pts, _) = unwrap_single(cust_geom_path(&make("75000"), (1000, 600)), "adj 75000");
        assert_eq!(pts[1], (75_000, 0), "adj=75000 -> x1 = 3w/4");
    }

    /// A guide list this evaluator cannot fully resolve must fail the
    /// **whole** shape to the bounding box rather than resolving the
    /// points it happens to understand -- a half-resolved outline would
    /// be silently wrong.
    ///
    /// All seventeen ops B.9 actually defines are implemented now (`at2`,
    /// which this test used to reach for, included), so the unresolvable
    /// case has to be spelled with an op that does not exist. That is not
    /// a weaker test: the property under test is the *whole-shape* fail,
    /// not which op triggers it, and a made-up op reaches the identical
    /// `_ => None` arm a future unimplemented one would.
    #[test]
    fn cust_geom_path_falls_back_when_a_guide_formula_is_unsupported() {
        let bag = bag_with(
            br#"<a:custGeom><a:gdLst><a:gd name="ang" fmla="wobble w h"/><a:gd name="x1" fmla="*/ w 1 2"/></a:gdLst><a:pathLst><a:path><a:moveTo><a:pt x="l" y="t"/></a:moveTo><a:lnTo><a:pt x="x1" y="t"/></a:lnTo><a:lnTo><a:pt x="l" y="b"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        assert_eq!(cust_geom_path(&bag, (1000, 600)), None);

        // `at2` in particular must now RESOLVE, so this test cannot
        // quietly go back to passing for the old reason.
        let at2_bag = bag_with(
            br#"<a:custGeom><a:gdLst><a:gd name="ang" fmla="at2 w h"/><a:gd name="x1" fmla="*/ w 1 2"/></a:gdLst><a:pathLst><a:path><a:moveTo><a:pt x="l" y="t"/></a:moveTo><a:lnTo><a:pt x="x1" y="t"/></a:lnTo><a:lnTo><a:pt x="l" y="b"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        assert!(
            cust_geom_path(&at2_bag, (1000, 600)).is_some(),
            "at2 is implemented; only a genuinely unknown op fails the shape"
        );
    }

    /// A point naming a guide nothing defines resolves nothing -- never
    /// zero, which would silently drag a vertex to the shape's corner.
    #[test]
    fn cust_geom_path_rejects_an_undefined_guide_name() {
        let bag = bag_with(
            br#"<a:custGeom><a:pathLst><a:path><a:moveTo><a:pt x="l" y="t"/></a:moveTo><a:lnTo><a:pt x="nosuchguide" y="t"/></a:lnTo><a:lnTo><a:pt x="l" y="b"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        assert_eq!(cust_geom_path(&bag, (1000, 600)), None);
    }

    /// `slide_path_kinds` picks a custGeom polygon up through the same
    /// group descent every preset kind already gets (the aascu layout
    /// authors its freeforms inside a `p:grpSp`), and `prstGeom` shapes
    /// are untouched by the new fallback.
    #[test]
    fn slide_path_kinds_resolves_cust_geom_polygons_inside_groups() {
        let freeform = shape_node(
            "g#2",
            Some(
                br#"<a:custGeom><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="100" y="0"/></a:lnTo><a:lnTo><a:pt x="50" y="100"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#,
            ),
        );
        let tree = ShapeTree {
            shapes: vec![
                shape_node("g#1", Some(br#"<a:prstGeom prst="ellipse"/>"#)),
                ShapeNode::Group(xenon_model::tree::GroupShape {
                    id: ObjectId::from_key("g#grp"),
                    cnvpr_id: 9,
                    name: String::new(),
                    grp_sp_pr: None,
                    children: vec![freeform],
                    unknown_attrs: vec![],
                    unknown: UnknownBag::default(),
                    at: at(),
                }),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let (kinds, custom_paths) = slide_path_kinds(&tree);
        assert_eq!(kinds.len(), 2);
        assert_eq!(kinds[0], (ObjectId::from_key("g#1"), PathKind::Ellipse));
        let (id, kind) = kinds[1];
        assert_eq!(id, ObjectId::from_key("g#2"));
        assert_eq!(
            kind,
            PathKind::CustomPolygon { id },
            "a custGeom shape's kind is a key into the side table, and the              key is the shape's own id"
        );
        let path = custom_paths
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, p)| p.clone());
        let (pts, len) = unwrap_single(path, "a group member's custGeom");
        assert_eq!(len, 3);
        assert_eq!(
            &pts[..3],
            &[(0, 0), (100_000, 0), (50_000, 100_000)],
            "vertices land as x100_000 fractions of the declared path box"
        );
    }

    #[test]
    fn ellipse_resolves_the_inscribed_rectangle_as_its_text_rect() {
        assert_eq!(
            prst_geom_text_rect(&bag_with(br#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#)),
            PresetTextRect::InscribedEllipse,
        );
        for alias in [
            "flowChartConnector",
            "flowChartOr",
            "flowChartSummingJunction",
        ] {
            assert_eq!(
                preset_name_text_rect(alias, ""),
                PresetTextRect::InscribedEllipse,
                "{alias} declares the identical inscribed-ellipse a:rect guides"
            );
        }
    }

    #[test]
    fn a_rectangular_or_unmodeled_preset_keeps_the_whole_bounding_box() {
        assert_eq!(
            prst_geom_text_rect(&bag_with(br#"<a:prstGeom prst="rect"/>"#)),
            PresetTextRect::BoundingBox,
        );
        // `roundRect` stood here until it got a measured rect of its
        // own; `snipRoundRect` is its nearest unmeasured sibling and
        // takes its place, so this test keeps asserting what it was
        // written to assert.
        assert_eq!(
            prst_geom_text_rect(&bag_with(br#"<a:prstGeom prst="snipRoundRect"/>"#)),
            PresetTextRect::BoundingBox,
        );
        assert_eq!(
            prst_geom_text_rect(&UnknownBag::new()),
            PresetTextRect::BoundingBox,
            "a shape with no a:prstGeom at all lays text out in its own box"
        );
        assert_eq!(
            preset_text_rect_insets_emu(PresetTextRect::BoundingBox, 7_924_800, 4_191_000),
            (0, 0, 0, 0),
        );
    }

    #[test]
    fn the_inscribed_ellipse_rect_matches_the_measured_poi_custom_geo_slide41_export() {
        // `Test_Examples/pptx/poi_customGeo.pptx` slide41's own body
        // ellipse: `off (762000, 1828800)`, `ext (7924800, 4191000)`.
        // The real PowerPoint export's body ink spans columns 237..755
        // inside a text rectangle this predicts at 201.84..790.16 px
        // (9525 EMU per px) -- see `PresetTextRect`'s own doc comment
        // for the full colour-masked band profile.
        let (l, t, r, b) =
            preset_text_rect_insets_emu(PresetTextRect::InscribedEllipse, 7_924_800, 4_191_000);
        assert_eq!((l, r), (1_160_560, 1_160_560), "121.84px per side");
        assert_eq!((t, b), (613_758, 613_758), "64.44px per side");
        // The surviving frame is the box over sqrt(2), to the EMU.
        assert_eq!(7_924_800 - l - r, 5_603_680);
        assert_eq!(4_191_000 - t - b, 2_963_484);
    }

    #[test]
    fn a_box_with_no_authored_extent_takes_no_text_rect_inset() {
        assert_eq!(
            preset_text_rect_insets_emu(PresetTextRect::InscribedEllipse, 0, 0),
            (0, 0, 0, 0),
            "a placeholder inheriting its extent has no coordinate space              for the rect to resolve against"
        );
        assert_eq!(
            preset_text_rect_insets_emu(PresetTextRect::InscribedEllipse, 7_924_800, -1),
            (0, 0, 0, 0),
        );
    }

    #[test]
    fn diamond_merge_and_triangle_each_resolve_their_own_ecma_text_rect() {
        assert_eq!(
            prst_geom_text_rect(&bag_with(br#"<a:prstGeom prst="diamond"><a:avLst/></a:prstGeom>"#)),
            PresetTextRect::InscribedDiamond,
        );
        for alias in ["flowChartDecision", "flowChartSort"] {
            assert_eq!(preset_name_text_rect(alias, ""), PresetTextRect::InscribedDiamond);
        }
        for alias in ["flowChartMerge", "flowChartOfflineStorage"] {
            assert_eq!(preset_name_text_rect(alias, ""), PresetTextRect::FlowChartMerge);
        }
        assert_eq!(
            preset_name_text_rect("triangle", ""),
            PresetTextRect::LowerTriangle {
                adj: TRIANGLE_DEFAULT_ADJ
            },
            "no authored avLst rests at ECMA's own documented default"
        );
        assert_eq!(
            prst_geom_text_rect(&bag_with(
                br#"<a:prstGeom prst="triangle"><a:avLst><a:gd name="adj" fmla="val 20000"/></a:avLst></a:prstGeom>"#
            )),
            PresetTextRect::LowerTriangle { adj: 20_000 },
            "the rect's own left edge tracks an authored apex"
        );
        assert_eq!(
            preset_name_text_rect("flowChartExtract", ""),
            PresetTextRect::LowerTriangle {
                adj: TRIANGLE_DEFAULT_ADJ
            },
            "flowChartExtract declares no avLst and is pinned to the default"
        );
    }

    /// Both rounded-corner presets resolve the same rect, and each reads
    /// the adjust that actually carries its corner radius -- `adj` for
    /// `roundRect`, `adj3` for `wedgeRoundRectCallout`, whose first two
    /// adjusts place the tail and would be a wildly wrong radius if read
    /// here (`poi_customGeo.pptx` slide6 authors `adj1="-89365"`).
    #[test]
    fn the_rounded_corner_presets_read_their_own_radius_adjust() {
        assert_eq!(
            preset_name_text_rect("roundRect", ""),
            PresetTextRect::RoundedCorner {
                adj: ROUND_RECT_DEFAULT_ADJ
            },
            "no authored avLst rests at ECMA's own documented default"
        );
        assert_eq!(
            prst_geom_text_rect(&bag_with(
                br#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 50000"/></a:avLst></a:prstGeom>"#
            )),
            PresetTextRect::RoundedCorner { adj: 50_000 },
            "a fully rounded corner is read, not defaulted"
        );
        assert_eq!(
            preset_name_text_rect("wedgeRoundRectCallout", ""),
            PresetTextRect::RoundedCorner {
                adj: WEDGE_CALLOUT_DEFAULT_ADJ3
            },
        );
        // `poi_customGeo.pptx` slide6's own callout, verbatim: the tail
        // adjusts must not be mistaken for the radius.
        assert_eq!(
            prst_geom_text_rect(&bag_with(
                br#"<a:prstGeom prst="wedgeRoundRectCallout"><a:avLst><a:gd name="adj1" fmla="val -89365"/><a:gd name="adj2" fmla="val 13468"/><a:gd name="adj3" fmla="val 16667"/></a:avLst></a:prstGeom>"#
            )),
            PresetTextRect::RoundedCorner { adj: 16_667 },
            "adj3 is the radius; adj1/adj2 place the tail"
        );
    }

    /// The inset is `ss * pin(0, adj, 50000) / 100000 * 29289 / 100000`
    /// on every edge, with `ss = min(w, h)` -- so a wide, short box is
    /// inset by its HEIGHT's share, which is what keeps the corner arc
    /// circular rather than elliptical.
    ///
    /// Measured against `poi_customGeo.pptx` slide6's own callout, the
    /// shape that exposed the gap: a 240 by 112px box at the 16667
    /// default leaves 209.9px of content width after this engine's own
    /// 9.6px insets, where the full bounding box leaves 220.8px.
    /// PowerPoint's export takes three lines; 220.8px fits the two this
    /// engine used to take.
    #[test]
    fn a_rounded_corners_text_rect_is_inset_by_its_own_corner_radius() {
        // 2_286_000 x 1_066_800 EMU = 240 x 112 px.
        let (l, t, r, b) = preset_text_rect_insets_emu(
            PresetTextRect::RoundedCorner { adj: 16_667 },
            2_286_000,
            1_066_800,
        );
        assert_eq!((l, t, r, b), (52_077, 52_077, 52_077, 52_077));
        // 52_079 EMU is 5.467px; the content box is 240 - 2*5.467 px.
        let content_px = (2_286_000 - l - r) as f64 / 9525.0;
        assert!(
            (content_px - 229.07).abs() < 0.01,
            "text rect is {content_px}px wide, expected ~229.07"
        );

        // `ss` is the SHORT side: swapping the box's two extents leaves
        // the inset unchanged, because the corner radius cannot exceed
        // what the short side affords.
        let swapped = preset_text_rect_insets_emu(
            PresetTextRect::RoundedCorner { adj: 16_667 },
            1_066_800,
            2_286_000,
        );
        assert_eq!(swapped, (l, t, r, b), "ss = min(w, h) on either axis");
    }

    /// `adj` is pinned to ECMA's own `0..=50000`, and the rect can never
    /// invert: an out-of-range adjust and a degenerate box both have to
    /// degrade to something a layout can use rather than to a negative
    /// width.
    #[test]
    fn a_rounded_corners_text_rect_never_inverts() {
        let at = |adj, w, h| preset_text_rect_insets_emu(PresetTextRect::RoundedCorner { adj }, w, h);
        // Pinned high: 90000 behaves exactly as the 50000 ceiling.
        assert_eq!(at(90_000, 2_286_000, 1_066_800), at(50_000, 2_286_000, 1_066_800));
        // Pinned low: a negative adjust is no rounding, so no inset.
        assert_eq!(at(-30_000, 2_286_000, 1_066_800), (0, 0, 0, 0));
        // A non-positive box carries no rect at all, like every other
        // variant.
        assert_eq!(at(16_667, 0, 0), (0, 0, 0, 0));
        assert_eq!(at(16_667, 2_286_000, -1), (0, 0, 0, 0));
        // And even at the ceiling the two insets never swallow the box.
        let (l, t, r, b) = at(50_000, 914_400, 914_400);
        assert!(l + r < 914_400 && t + b < 914_400, "{l} {t} {r} {b}");
    }

    /// The presets this round did NOT measure keep the bounding box, so
    /// a later reader can tell "verified" from "not yet looked at".
    #[test]
    fn the_other_rounded_family_presets_are_still_on_the_bounding_box() {
        for prst in [
            "round1Rect",
            "round2SameRect",
            "round2DiagRect",
            "snip1Rect",
            "snipRoundRect",
            "plaque",
            "wedgeRectCallout",
            "wedgeEllipseCallout",
        ] {
            assert_eq!(
                preset_name_text_rect(prst, ""),
                PresetTextRect::BoundingBox,
                "{prst} has no measured rect yet and must not get a guessed one"
            );
        }
    }

    #[test]
    fn the_diamonds_text_rect_is_the_box_inset_one_quarter_on_every_side() {
        // `Test_Examples/pptx/lo_sd_tdf114848.pptx` slide3's own
        // `prst="diamond"` ("Raute 7"): a 217.5 by 112.5px box whose
        // real PowerPoint export takes three lines where this engine
        // took two -- see `PresetTextRect::InscribedDiamond`.
        let (l, t, r, b) =
            preset_text_rect_insets_emu(PresetTextRect::InscribedDiamond, 2_071_702, 1_071_570);
        assert_eq!((l, r), (517_926, 517_926), "54.37px per side");
        assert_eq!((t, b), (267_893, 267_893), "28.12px per side");
        assert_eq!(2_071_702 - l - r, 1_035_850, "half the box, centred");
    }

    #[test]
    fn the_flow_chart_merges_text_rect_is_the_upper_half_of_its_box() {
        // `..._id=5864.pptx` slide33's own five text-bearing
        // `prst="flowChartMerge"` shapes are each 1143000 by 1066800 EMU
        // (120 by 112px).
        let (l, t, r, b) =
            preset_text_rect_insets_emu(PresetTextRect::FlowChartMerge, 1_143_000, 1_066_800);
        assert_eq!((l, r), (285_750, 285_750), "w/4 per side");
        assert_eq!(t, 0, "the rect reaches the box's own top edge");
        assert_eq!(b, 533_400, "and stops at vc -- the half the shape is wide in");
    }

    #[test]
    fn the_triangles_text_rect_is_a_half_width_column_tracking_its_apex() {
        // `..._id=5864.pptx` slide21's own `prst="triangle"`: a 288 by
        // 152px box. At the default apex the column is centred.
        let (l, t, r, b) = preset_text_rect_insets_emu(
            PresetTextRect::LowerTriangle {
                adj: TRIANGLE_DEFAULT_ADJ,
            },
            2_743_200,
            1_447_800,
        );
        assert_eq!((l, r), (685_800, 685_800), "w/4 per side -- 72px, centred");
        assert_eq!((t, b), (723_900, 0), "the lower half of the box");
        // An apex driven all the way left takes the column with it: the
        // rect starts at the box's own left edge and is still w/2 wide.
        let (l0, _, r0, _) = preset_text_rect_insets_emu(
            PresetTextRect::LowerTriangle { adj: 0 },
            2_743_200,
            1_447_800,
        );
        assert_eq!((l0, r0), (0, 1_371_600));
        // And ECMA's own `pin 0 adj 100000` clamp holds at both ends.
        assert_eq!(
            preset_text_rect_insets_emu(
                PresetTextRect::LowerTriangle { adj: 400_000 },
                2_743_200,
                1_447_800,
            ),
            preset_text_rect_insets_emu(
                PresetTextRect::LowerTriangle { adj: 100_000 },
                2_743_200,
                1_447_800,
            ),
        );
    }

    #[test]
    fn the_right_arrows_text_rect_is_its_shaft_reaching_into_its_head() {
        assert_eq!(
            prst_geom_text_rect(&bag_with(
                br#"<a:prstGeom prst="rightArrow"><a:avLst/></a:prstGeom>"#
            )),
            PresetTextRect::RightArrow {
                adj1: ARROW_DEFAULT_ADJ,
                adj2: ARROW_DEFAULT_ADJ
            },
        );
        // `lo_sd_tdf114848.pptx` slide3's "Pfeil nach rechts 4": a
        // 202.5 by 67.5px box whose export wraps "Arrow + Texture" --
        // see `PresetTextRect::RightArrow`.
        let (l, t, r, b) = preset_text_rect_insets_emu(
            PresetTextRect::RightArrow {
                adj1: ARROW_DEFAULT_ADJ,
                adj2: ARROW_DEFAULT_ADJ,
            },
            1_928_826,
            642_942,
        );
        assert_eq!(l, 0, "the rect reaches the box's own left edge");
        assert_eq!((t, b), (160_735, 160_735), "16.875px -- the shaft's own edges");
        assert_eq!(r, 160_736, "16.875px -- half the head's own length");
        // The surviving column: 202.5px box -> 185.6px rect, centred on
        // x 92.8 rather than the box's own 101.25.
        assert_eq!(1_928_826 - l - r, 1_768_090);
    }

    /// `homePlate`'s text rectangle is its box less half the point's depth on the pointed side (`r = ir = (x1 + r) / 2`, `x1 = r - ss * a / 100000`),
    /// the whole of it on the left, top and bottom. `GeomLec1` slide 9's first SmartArt box is 5602582 x 918921 EMU (441.1 x 72.4 pt): at the default
    /// `adj` the point is `ss / 2` = 459460.5 EMU deep (48.2 px) and the rect loses half of that.
    #[test]
    fn a_home_plates_text_rect_loses_half_its_points_depth_on_the_pointed_side() {
        assert_eq!(
            prst_geom_text_rect(&bag_with(
                br#"<a:prstGeom prst="homePlate"><a:avLst/></a:prstGeom>"#
            )),
            PresetTextRect::HomePlate { adj: 50_000 },
            "the default adj"
        );
        assert_eq!(
            prst_geom_text_rect(&bag_with(
                br#"<a:prstGeom prst="homePlate"><a:avLst><a:gd name="adj" fmla="val 25000"/></a:avLst></a:prstGeom>"#
            )),
            PresetTextRect::HomePlate { adj: 25_000 },
            "an authored adj"
        );
        assert_eq!(
            preset_text_rect_insets_emu(
                PresetTextRect::HomePlate { adj: 50_000 },
                5_602_582,
                918_921
            ),
            (0, 0, 229_730, 0),
            "a quarter of ss = 918921 on the right (229730.25)"
        );
        // A deeper point than the box allows pins to `maxAdj`, as the outline does: the rect never loses more than a quarter of the width.
        let (_, _, r, _) = preset_text_rect_insets_emu(
            PresetTextRect::HomePlate { adj: 400_000 },
            1_000_000,
            1_000_000,
        );
        assert_eq!(r, 250_000);
        assert_eq!(
            preset_text_rect_insets_emu(PresetTextRect::HomePlate { adj: 50_000 }, 0, 918_921),
            (0, 0, 0, 0),
            "no box, no inset"
        );
    }
}
