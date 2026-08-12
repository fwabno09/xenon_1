//! SPEC-05 retained scene graph — deliberately narrow first slice: only
//! the `Group` and `Path` node kinds of the full `SceneNode` enum
//! (`Group | Path | GlyphRun | ImagePoster | Fill | Clip`, App K/SPEC-05
//! §3's data-structure table). No text, images, gradients, or clips exist
//! in this slice's model input, so their node kinds are simply not built
//! yet — not stubbed with fake data (DM-REQ-8's "subset membership changes
//! what can be said, never whether content survives" posture, applied to
//! the scene graph).
//!
//! **Honesty note (this slice's biggest simplification):** every `Path`
//! here is the shape's true resolved quadrilateral
//! (`ResolvedShape::device_corners`, from `xenon-layout::scene` —
//! RN-REQ-16), painted as either that quad's outline or (new:
//! [`build_scene_with_kinds`]) one of a small, honestly-scoped set of
//! [`PathKind`]s inscribed in that same quad. By confidence tier:
//! (1) `rect`/`ellipse` are exact by construction (a `rect`/`ellipse`
//! `prstGeom` *is* its bounding box / inscribed ellipse, no adjustable
//! guide involved at all); (2) `diamond`/`rtTriangle`/`triangle` (plus
//! the `flowChart*` presets that reuse one of those geometries verbatim
//! — see [`PathKind`]'s own doc comment) are straight-edge polygons
//! picked specifically because ECMA-376's own preset-geometry
//! definitions give them *no* adjustable `avLst` guide (`diamond`/
//! `rtTriangle`) or an unambiguous, universally-recognized default
//! appearance (`triangle`'s apex-centered default); (3) — new this round
//! — `flowChartInputOutput`/`flowChartManualOperation`/
//! `flowChartPreparation`/`flowChartManualInput` are a *different* class
//! of safe pick from tier (2): each has *no* `avLst` at all (like
//! `diamond`/`rtTriangle`) **and** each one's own `<a:path w="…" h="…">`
//! declares an explicit path-local coordinate space distinct from the
//! shape's own EMU `w`/`h` (App K B.9's own "custGeom guides evaluate in
//! the path's coordinate space" rule, which turns out to apply to these
//! *preset* geometries too) — so every one of their vertex fractions is
//! a plain per-axis `coord / declared_dim` ratio with no `ss = min(w, h)`
//! cross-dimension term anywhere, exactly like `diamond`'s edge
//! midpoints, and unlike (say) the real adjustable `parallelogram`/
//! `trapezoid`/`hexagon` presets (whose own default-`adj` insets *do*
//! scale by `ss`, so a single fixed local-frame fraction is only exact
//! at one specific aspect ratio for those three — correctly implementing
//! them needs the shape's own real device aspect ratio, not just this
//! module's fixed per-kind point list, so this round leaves them
//! unmapped rather than rendering a silently-aspect-wrong outline).
//! Verified this round against a real ECMA-376 `presetShapeDefinitions.xml`
//! copy (Apache POI's vendored copy, fetched over the network for this
//! verification only — *not* itself committed to this repo; the
//! project's own vendor-with-recorded-hash ticket, App K B.9, remains
//! separate, not-yet-done Phase-0 work) rather than from memory, the
//! same "never guess a primary-source fact" bar the tier-(2) doc comment
//! above states for round 1's own picks. App K B.9's full 187-preset
//! guide-formula evaluator (the ticket this slice is a deliberately
//! small, honest opening corner of) is still not implemented; every
//! preset outside this now-fourteen-name set (`custGeom` included) still
//! renders as [`PathKind::Rect`] — its bounding box, an honest under-
//! approximation, never a fabricated outline. `build_scene` (no kinds)
//! still renders everything as a rectangle, unchanged, for callers with
//! no shape-kind data to supply.
//!
//! **Round 3 addition** — five *more* distinct no-`avLst` polygons
//! ([`PathKind::Dodecagon`], [`PathKind::FlowChartOffpageConnector`],
//! [`PathKind::FlowChartPunchedCard`], [`PathKind::FlowChartMerge`],
//! [`PathKind::FlowChartCollate`]), plus three more `@prst` names that
//! alias onto geometry rather than getting their own variant (two onto
//! round-1 kinds — [`PathKind::Diamond`]/[`PathKind::Triangle`] — one
//! onto this round's own new [`PathKind::FlowChartMerge`] — see
//! `xenon_core::shape_kind`'s own match arms for the actual alias
//! wiring; this module only defines the shared geometry the aliases
//! point at). All five new kinds independently re-verified against the
//! *same* Apache POI `presetShapeDefinitions.xml`
//! copy the round-2 note above already cites (this round fetched a fresh
//! copy from the real upstream location — `poi/src/main/resources/org/
//! apache/poi/sl/draw/geom/presetShapeDefinitions.xml` on the `trunk`
//! branch, the actual current path; the file lives under the legacy
//! `poi` module, not `poi-ooxml`, on today's `trunk` — again network-
//! fetched for verification only, not committed here). Same two-part
//! honesty split as round 2's own new kinds: [`PathKind::Dodecagon`]'s
//! vertices come from `gdLst` guide formulas of the form `*/ w N 21600`
//! (a plain per-axis `N/21600` fraction, no `ss` cross-dimension term —
//! confirmed by inspecting every one of its eight guide formulas, not
//! assumed); the other four declare an explicit small-integer `<a:path
//! w="…" h="…">` local space exactly like round 2's four kinds did.
//!
//! **Round 4 addition** — the two presets a real-corpus audit found to be
//! both *unsupported* and *actually used*: [`PathKind::Pentagon`] and
//! [`PathKind::RoundRect`]. Two things make this round different from
//! rounds 1–3 and are called out here rather than buried:
//!
//! 1. **Provenance.** Rounds 2 and 3 verified their vertices against a
//!    real `presetShapeDefinitions.xml` copy fetched over the network.
//!    This round does **not**: vendoring or transcribing that file is
//!    blocked in this repo pending a human licence decision, so both
//!    geometries are *derived from first principles* — the regular
//!    pentagon stretched to its bounding box, and the four-quarter-arc
//!    rounded rectangle — with each derivation written out in full in the
//!    variant's own doc comment, and each corroborated empirically
//!    against a real PowerPoint-rendered reference bitmap rather than
//!    against a transcribed constant.
//! 2. **`roundRect` breaks two of this enum's standing assumptions.** It
//!    is the first kind that is not a straight-edge polygon (so
//!    [`PathKind::polygon_points`] returns `None` for it and it gets its
//!    own `crate::backend` paint methods, as `Ellipse` already does), and
//!    the first that carries a real adjust value (so the variant holds
//!    data — `adj` — rather than being a bare unit variant). It is also
//!    the first whose local-frame geometry genuinely depends on the
//!    shape's own aspect ratio: its corner radius is a fraction of
//!    `ss = min(w, h)`, a cross-dimension term of exactly the kind the
//!    round-2 note above cites as its reason for leaving `parallelogram`/
//!    `trapezoid`/`hexagon` unmapped. The difference is that those three
//!    would need an aspect-dependent *vertex list*, which this module's
//!    fixed `&'static [(f32, f32)]` representation cannot express at all,
//!    whereas `roundRect` is handled exactly and generally by computing
//!    its two local semi-axes from the quad's own edge lengths at paint
//!    time — so it is not an approximation forced to one aspect ratio,
//!    and `hexagon` (also present in the audited corpus) stays honestly
//!    unmapped rather than being faked alongside it.
//!
//! **Round 5 addition** — the three remaining presets the same real-corpus
//! audit found both *unsupported* and *actually used*: [`PathKind::Hexagon`],
//! [`PathKind::Star5`] and [`PathKind::Line`]. Provenance is round 4's, not
//! rounds 2–3's: vendoring/transcribing `presetShapeDefinitions.xml` stays
//! blocked pending a human licence decision, so all three are derived from
//! first principles, each derivation written out in full in its own variant
//! doc comment. What is new this round is the *corroboration method*: each
//! geometry was checked against purpose-built PowerPoint-rendered bitmaps
//! (a fixture deck carrying the same preset at seven different aspect
//! ratios, exported through PowerPoint's own COM `Slide.Export`), and the
//! measured silhouettes are quoted as numbers in each variant's doc
//! comment rather than merely asserted. That is measurement of a *rendered
//! result*, which is what this crate is actually judged on.
//!
//! Two of the three break assumptions this enum had held until now:
//!
//! 1. **[`PathKind::Hexagon`] is the aspect-ratio-dependent *polygon* the
//!    round-4 note above explicitly declined to fake.** Its horizontal
//!    inset is a fraction of `ss = min(w, h)` — the same cross-dimension
//!    term that kept it unmapped — so no fixed `&'static` vertex list can
//!    be right at more than one aspect ratio. It is now handled properly,
//!    by the same technique round 4 used for `roundRect`: recover the
//!    shape's own true `w`/`h` from the quad's own device-space edge
//!    lengths at paint time and compute the inset from them. Because that
//!    needs a *vertex list* rather than two scalars, the mechanism is a
//!    new caller-supplied-scratch method, [`PathKind::polygon_points_in_quad`],
//!    which keeps `hexagon` on the shared polygon fill/stroke/gradient
//!    paths instead of giving it three bespoke backend entry points.
//! 2. **[`PathKind::Line`] is the first kind with no interior at all.** It
//!    is an *open* single segment, never a closed region: it takes a
//!    stroke and must never take a fill, a gradient, an image, or a drop
//!    shadow. Every other kind in this enum is a closed region that may do
//!    all four.

use xenon_layout::math::{emu_to_px_scaled, SCALE_FX_ONE};
use xenon_layout::scene::{ObjectId, ResolvedScene, ResolvedShape};

/// Which `prstGeom` this slice can tell apart and paint distinctly (App
/// K B.9's 187-preset table, this slice's still-tiny opening corner —
/// see the module docs' two-tier honesty note for exactly why these five
/// preset names and no others). Every other preset (and `custGeom`)
/// renders as [`PathKind::Rect`] — its bounding box, same as before this
/// ticket — not a wrong shape, an honest under-approximation recorded
/// here rather than silently invented.
///
/// The three straight-edge variants ([`Self::Diamond`], [`Self::
/// RightTriangle`], [`Self::Triangle`]) share one representation: each
/// is a small closed polygon in the same centered `[-1,1]^2` local frame
/// `crate::backend`'s `quad_ellipse_transform` already established for
/// the inscribed-ellipse case — `(-1,-1)`/`(1,-1)`/`(-1,1)` map to the
/// shape's own true `quad_px` corners `[TL, TR, BL]` (`BR` implied by
/// affine-ness), so a straight edge between two local points stays a
/// straight edge after mapping onto a rotated/flipped shape (an affine
/// map sends lines to lines exactly — no curve-fitting concern the way
/// [`Self::Ellipse`]'s Bezier approximation has, though that one is
/// *also* exact for the reason its own module documents). See
/// [`Self::polygon_points`] for the actual per-kind vertex lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PathKind {
    /// The shape's true (possibly rotated/flipped) quadrilateral itself
    /// (also every unrecognized/unimplemented preset's fallback,
    /// including `flowChartProcess`, which ECMA-376 defines as literally
    /// this same plain-rectangle path — already correct via this
    /// fallback, so it earns no dedicated variant).
    #[default]
    Rect,
    /// The ellipse inscribed in the shape's true quadrilateral (`prstGeom
    /// prst="ellipse"`, or `"flowChartConnector"`, which ECMA-376 defines
    /// as the identical inscribed-circle path) — a true rotated ellipse
    /// when the shape (or an ancestor group) is rotated/flipped, not the
    /// ellipse inscribed in its unrotated bounding box.
    Ellipse,
    /// The rhombus connecting the four edge midpoints of the shape's true
    /// quadrilateral (`prstGeom prst="diamond"`, or `"flowChartDecision"`,
    /// which ECMA-376 defines as the identical path) — no adjustable
    /// `avLst` guide exists for this preset, so there is no default value
    /// to get wrong.
    Diamond,
    /// The right triangle with its right angle at the quad's own
    /// bottom-left corner (`prstGeom prst="rtTriangle"`: vertices
    /// top-left, bottom-left, bottom-right) — like [`Self::Diamond`], no
    /// adjustable `avLst` guide exists for this preset.
    RightTriangle,
    /// The isosceles triangle with its apex at the quad's own top-center
    /// and its base spanning the full bottom edge (`prstGeom
    /// prst="triangle"`, the default `adj=50000` — apex horizontally
    /// centered — appearance; PowerPoint's own default "Triangle"
    /// AutoShape). This preset *does* carry an adjustable guide (the
    /// apex's horizontal position), unlike [`Self::Diamond`]/[`Self::
    /// RightTriangle`], but the default is unambiguous and universally
    /// recognized, so this slice paints exactly that default rather than
    /// leaving `triangle` unrecognized — a non-default `adj` (not
    /// resolved anywhere in this engine yet) still renders as this
    /// default apex position, not a fabricated non-default one.
    Triangle,
    /// `prstGeom prst="flowChartInputOutput"` (the "Input/Output"
    /// flowchart parallelogram) — no `avLst`; verified vertices (`<a:path
    /// w="5" h="5">`, this module's own doc comment): `(0,5)`→bottom-left,
    /// `(1,0)`→top-left (20% in from the left), `(5,0)`→top-right,
    /// `(4,5)`→bottom-right (20% in from the right).
    FlowChartInputOutput,
    /// `prstGeom prst="flowChartManualOperation"` (an inverted, narrower-
    /// at-the-bottom trapezoid) — no `avLst`; verified vertices (`<a:path
    /// w="5" h="5">`): `(0,0)`→top-left, `(5,0)`→top-right, `(4,5)`→
    /// bottom-right (20% in from the right), `(1,5)`→bottom-left (20% in
    /// from the left).
    FlowChartManualOperation,
    /// `prstGeom prst="flowChartPreparation"` (an elongated hexagon,
    /// pointed left and right) — no `avLst`; verified vertices (`<a:path
    /// w="10" h="10">`): `(0,5)`→left-middle, `(2,0)`→upper-left (20% in),
    /// `(8,0)`→upper-right (20% in from the right), `(10,5)`→right-
    /// middle, `(8,10)`→lower-right, `(2,10)`→lower-left.
    FlowChartPreparation,
    /// `prstGeom prst="flowChartManualInput"` (a card with its top edge
    /// sloped up from the left) — no `avLst`; verified vertices (`<a:path
    /// w="5" h="5">`): `(0,1)`→left edge, 20% down from the top, `(5,0)`→
    /// top-right corner, `(5,5)`→bottom-right, `(0,5)`→bottom-left.
    FlowChartManualInput,
    /// `prstGeom prst="dodecagon"` (a regular-looking 12-sided polygon,
    /// every corner symmetrically cut) — round 3's addition; no `avLst`,
    /// but unlike every other kind in this enum its vertices come from
    /// `gdLst` guide formulas (`*/ w 2894 21600` and the symmetric
    /// `7906`/`13694`(`=21600-7906`)/`18706`(`=21600-2894`) siblings, one
    /// pair per axis), not a declared small-integer `<a:path w=… h=…>`
    /// local space — verified this round that every one of its eight
    /// guide formulas is a plain `axis_guide * N / 21600` with no `ss =
    /// min(w,h)` cross-dimension term anywhere (the same safety bar
    /// [`Self::Diamond`]'s own `wd4`/`hd4`/`ir`/`ib` guides already meet),
    /// so a single fixed local-frame fraction per guide is exact at
    /// every aspect ratio, same as every other kind here.
    Dodecagon,
    /// `prstGeom prst="flowChartOffpageConnector"` (a "home plate"-style
    /// pentagon, square on top, pointed at the bottom) — no `avLst`;
    /// verified vertices (`<a:path w="10" h="10">`): `(0,0)`→top-left,
    /// `(10,0)`→top-right, `(10,8)`→right side 80% down, `(5,10)`→bottom
    /// point, `(0,8)`→left side 80% down.
    FlowChartOffpageConnector,
    /// `prstGeom prst="flowChartPunchedCard"` (a rectangle missing its
    /// own top-left corner, cut by one diagonal) — no `avLst`; verified
    /// vertices (`<a:path w="5" h="5">`): `(0,1)`→left edge 20% down from
    /// the top, `(1,0)`→top edge 20% in from the left, `(5,0)`→top-right,
    /// `(5,5)`→bottom-right, `(0,5)`→bottom-left.
    FlowChartPunchedCard,
    /// `prstGeom prst="flowChartMerge"` (an inverted, apex-down triangle
    /// spanning the shape's full top edge) — no `avLst`; verified
    /// vertices (`<a:path w="2" h="2">`): `(0,0)`→top-left, `(2,0)`→
    /// top-right, `(1,2)`→apex, bottom-center. Byte-identical to
    /// `flowChartOfflineStorage`'s own main fill sub-path (that preset's
    /// pathLst has three sub-paths — this fill triangle with
    /// `stroke="false"`, an unrelated short internal decoration line
    /// with `fill="none"`, and a repeat of this same triangle with
    /// `fill="none"` supplying the actual stroke) — so
    /// `flowChartOfflineStorage`'s own *filled region* is exactly this
    /// geometry too; `xenon_core::shape_kind` maps both `@prst` names
    /// onto this one variant rather than duplicating it.
    FlowChartMerge,
    /// `prstGeom prst="flowChartCollate"` (an hourglass/bowtie: two
    /// triangles meeting at one single center point, not a self-crossing
    /// "bowknot") — no `avLst`; verified vertices (`<a:path w="2" h="2">`,
    /// six points including the center twice, exactly as the source
    /// defines it — see [`Self::polygon_points`] for why the repeat is
    /// harmless): `(0,0)`→top-left, `(2,0)`→top-right, `(1,1)`→center,
    /// `(2,2)`→bottom-right, `(0,2)`→bottom-left, `(1,1)`→center again
    /// (closing edge center→top-left). Painted via the same nonzero-
    /// winding polygon fill every other kind here uses — a bowtie that
    /// only *touches* itself at one vertex (never crosses an edge) fills
    /// both lobes correctly under that rule, unlike a genuinely self-
    /// intersecting path.
    FlowChartCollate,
    /// `prstGeom prst="pentagon"` (the regular, apex-at-top pentagon —
    /// *not* `homePlate`, ECMA-376's separate right-pointing "pentagon
    /// arrow" preset, which stays unmapped). No `avLst`.
    ///
    /// **Derived from first principles, not transcribed** (this repo
    /// blocks vendoring `presetShapeDefinitions.xml` pending a licence
    /// decision — see this module's own round-2/round-3 provenance notes
    /// for the contrasting cases where a real copy *was* consulted over
    /// the network for verification only). The construction is the one
    /// the shape's name already fixes uniquely: take the regular pentagon
    /// inscribed in the unit circle with one vertex at the top
    /// (`θ = 90° + 72°k`), then affinely stretch it per-axis so it
    /// exactly fills its bounding box (apex on the top edge, the two
    /// shoulder vertices on the left/right edges, the two base vertices
    /// on the bottom edge). In screen coordinates (`+y` down) the unit-
    /// circle vertices are `(0, -1)`, `(±cos 18°, -sin 18°)` and
    /// `(±cos 54°, sin 54°)`, i.e. x spans `±0.951057` and y spans
    /// `[-1, 0.809017]`; normalizing x by `cos 18°` and mapping y's range
    /// onto `[-1, 1]` yields vertices whose coordinates come out as exact
    /// golden-ratio constants — `±(√5 − 1)/2 = ±0.618034` for the base
    /// vertices' x, and `−(√5 − 2) = −0.236068` for the shoulders' y.
    /// That the normalization collapses to closed-form φ constants is the
    /// corroborating check that this is the intended construction and not
    /// an arbitrary fit; it is additionally verified empirically against a
    /// real PowerPoint-rendered reference bitmap (see this ticket's own
    /// measured pixel-diff result), which is stronger evidence for the
    /// *rendered* result than a transcribed constant would be.
    Pentagon,
    /// `prstGeom prst="roundRect"` (a rectangle with all four corners
    /// rounded by one shared radius) — the first kind in this enum that
    /// is **not** a straight-edge polygon and the first that carries an
    /// adjust value, so it is also the first with its own dedicated
    /// backend paint methods rather than a fixed
    /// [`Self::polygon_points`] list.
    ///
    /// `adj` is the preset's own `a:avLst`/`a:gd name="adj"` value in
    /// ECMA-376's thousandths-of-a-percent units (`100000` = 100%), i.e.
    /// the corner radius as a fraction of `ss = min(w, h)` — the shape's
    /// *shorter* side, which is why the radius is not simply a per-axis
    /// fraction the way every polygon vertex in this enum is. The
    /// preset's own default is `16667` (16.667% of the shorter side);
    /// `xenon_core::shape_kind` supplies that when `a:avLst` is empty or
    /// absent. Values are clamped to `0..=50000` at paint time, matching
    /// the preset's own `pin 0 adj 50000` guard (at `50000` on a square
    /// shape the geometry degenerates to a circle, which is correct, not
    /// a failure).
    ///
    /// **Derived from first principles, not transcribed**, same posture
    /// as [`Self::Pentagon`]: `roundRect`'s definition is four quarter-
    /// circle corner arcs of radius `ss * adj / 100000` joined by the
    /// four straight edge segments between them. Because the corner
    /// radius is a *circular* radius in the shape's own un-rotated frame
    /// but this crate's shared local frame scales x and y independently
    /// (`[-1,1]^2` onto a possibly non-square box), each arc is a quarter
    /// *ellipse* with distinct local semi-axes `2r/w` and `2r/h` — see
    /// `crate::backend`'s own round-rect path builder for the Bezier
    /// construction and the exactness note.
    RoundRect {
        /// Corner radius as thousandths of a percent of `min(w, h)` —
        /// see this variant's own doc comment. Clamped to `0..=50000`
        /// when the path is built, never at construction, so a value
        /// round-tripped out of a deck is preserved as authored.
        adj: i32,
    },
    /// `prstGeom prst="hexagon"` (the flat-topped hexagon: two horizontal
    /// parallel edges, one vertex pointing left and one pointing right) —
    /// **the first straight-edge polygon in this enum whose local-frame
    /// vertex list is not fixed**, because its horizontal inset is a
    /// fraction of `ss = min(w, h)` rather than of `w`. This is exactly
    /// the cross-dimension term this module's own round-2 and round-4
    /// notes cite as the reason `hexagon` stayed unmapped for four
    /// rounds; it is resolved here rather than approximated, so
    /// [`Self::polygon_points`] returns `None` for this kind and
    /// [`Self::polygon_points_in_quad`] (which is handed the shape's own
    /// device-space `w`/`h`) returns the real vertices.
    ///
    /// **Derived from first principles, not transcribed** (same blocked-
    /// licence posture as [`Self::Pentagon`]/[`Self::RoundRect`]). The
    /// hexagon's six vertices in shape space, for a box `w` wide and `h`
    /// tall with its origin at the top-left, are
    ///
    /// ```text
    ///   (x1, 0)    (w - x1, 0)          x1 = ss * adj / 100000
    ///   (w, h/2)                        ss = min(w, h)
    ///   (w - x1, h)  (x1, h)            adj default = 25000
    ///   (0, h/2)
    /// ```
    ///
    /// i.e. the top and bottom edges are inset by `x1` from each side, the
    /// left and right vertices sit on the vertical mid-line, and the shape
    /// fills its bounding box exactly. The single load-bearing claim — the
    /// one a fixed vertex list gets wrong — is that `x1` scales with the
    /// **shorter** side, not with the width.
    ///
    /// *Measured confirmation.* A fixture deck was rendered by real
    /// PowerPoint (COM `Slide.Export`, 1280x720 on a 12192000x6858000
    /// deck, i.e. exactly 9525 EMU per pixel) carrying this preset at
    /// seven aspect ratios. Least-squares fits of the upper-left slanted
    /// edge, extrapolated back to the top edge, recovered `x1` as:
    ///
    /// ```text
    ///   box (px)      ss    measured x1   ss/4     slanted-edge slope
    ///   200 x 200    200      49.813      50.00    -0.5000 (pred -0.5000)
    ///   400 x 200    200      49.813      50.00    -0.5000 (pred -0.5000)
    ///   200 x 400    200      49.938      50.00    -0.2500 (pred -0.2500)
    ///   280 x 200    200      49.813      50.00    -0.5000 (pred -0.5000)
    ///   600 x 150    150      37.313      37.50    -0.5000 (pred -0.5000)
    ///   150 x 150    150      37.313      37.50    -0.5000 (pred -0.5000)
    ///   150 x 200    150      37.405      37.50    -0.3754 (pred -0.3750)
    /// ```
    ///
    /// The 400x200 row is the decisive one: a `w`-proportional inset would
    /// have put `x1` at 100px there, and a fixed local-frame fraction
    /// would have had to pick one of the two. The uniform ~0.19px
    /// shortfall is the half-pixel sampling convention of the edge
    /// extractor (every measured *centre* in the same run came out exactly
    /// 0.50px low too), not a geometry difference — the fitted slopes
    /// match prediction to four decimals. Rasterising the derived vertex
    /// list and diffing it against those same PowerPoint bitmaps gives a
    /// hard-threshold silhouette mismatch of 0.00% of shape area on five
    /// of the seven boxes and 0.11%/0.17% on the two tall ones, with mean
    /// absolute coverage error 0.0004..0.0017 — antialiasing-edge
    /// residual, no systematic offset.
    Hexagon {
        /// Horizontal inset as thousandths of a percent of `ss =
        /// min(w, h)` (`100000` = 100%) — the preset's own `a:avLst`/
        /// `a:gd name="adj"` value; default [`HEXAGON_DEFAULT_ADJ`].
        /// Preserved exactly as authored (out-of-range values included);
        /// the geometric clamp is applied at paint time, never here, the
        /// same division of responsibility [`Self::RoundRect`]'s own `adj`
        /// documents.
        adj: i32,
    },
    /// `prstGeom prst="star5"` (the five-pointed star). Unlike
    /// [`Self::Hexagon`] this one *is* a fixed vertex list: every one of
    /// its ten coordinates is a plain per-axis fraction of the bounding
    /// box with no `ss` cross-dimension term, so it is exact at every
    /// aspect ratio (confirmed by measurement, below).
    ///
    /// **Derived from first principles, not transcribed.** The
    /// construction the shape's name fixes uniquely: five outer vertices
    /// on a circle of radius `R` at `θ = 90° + 72°k` (one point straight
    /// up), five inner vertices on a concentric circle of radius `r` at
    /// the interleaved angles `θ = 126° + 72°k`, joined outer-inner-outer-
    /// inner around the perimeter; then the whole figure is affinely
    /// stretched per-axis to fill its bounding box exactly.
    ///
    /// `r/R` is the classic pentagram ratio `1/φ² = (3 − √5)/2 =
    /// 0.381966`: the value at which each of the star's ten edges is
    /// collinear with a chord of the regular pentagon through the five
    /// outer points, which is what makes the figure the *pentagram* the
    /// preset is named for rather than an arbitrary ten-gon. Every other
    /// choice of `r` yields a star whose edges kink at the inner vertices.
    ///
    /// The normalisation is the same one [`Self::Pentagon`] already
    /// documents, and shares its arithmetic exactly: in screen
    /// coordinates (`+y` down) the outer vertices are `(0, −1)`,
    /// `(±cos 18°, −sin 18°)` and `(±cos 54°, sin 54°)`, spanning
    /// `x = ±0.951057` and `y ∈ [−1, 0.809017]`, so x is divided by
    /// `cos 18° = 0.951057` and y's range is mapped onto `[−1, 1]`
    /// (a scale of `2/1.809017 = 1.105573`). Two independent
    /// corroborations that this is the intended construction:
    ///
    /// 1. **The outer five vertices come out as exactly
    ///    [`Self::Pentagon`]'s own five vertices** — `(0, −1)`,
    ///    `(±1, −0.236068)`, `(±0.618034, 1)`. They must, since both
    ///    presets are the same stretched regular pentagon; that the two
    ///    independently-written derivations agree to the digit is a real
    ///    cross-check, not a restatement.
    /// 2. **Every inner coordinate collapses to a closed-form `√5`
    ///    constant** under the same normalisation: `±0.236068 = ±(√5 − 2)`
    ///    and `−0.236068` for the two upper inner vertices,
    ///    `±0.381966 = ±(3 − √5)/2` and `+0.236068` for the two side ones,
    ///    and `+0.527864 = 5 − 2√5` for the bottom one. An arbitrary fit
    ///    does not do that.
    ///
    /// *Measured confirmation*, from the same seven-aspect-ratio
    /// PowerPoint fixture [`Self::Hexagon`] describes:
    ///
    /// - **Aspect-independence.** The widest scanline — the row carrying
    ///   the two side outer points — landed at `y/h = 0.3800, 0.3800,
    ///   0.3825, 0.3800, 0.3800, 0.3800, 0.3800` across boxes of
    ///   200x200, 400x200, 200x400, 280x200, 600x150, 150x150 and
    ///   150x200. All seven are the nearest whole scanline to the
    ///   predicted `(1 − 0.236068)/2 = 0.381966`, at every aspect ratio,
    ///   which is what "no `ss` term anywhere" predicts and an
    ///   `ss`-dependent geometry would have broken. The ink bounding box
    ///   filled the full shape box in all seven.
    /// - **The inner radius.** Fitting the two straight edges that meet at
    ///   the right-hand concave vertex and intersecting them (a procedure
    ///   that reads only edge *directions*, so it is independent of any
    ///   antialiasing model) located that vertex at local x =
    ///   `0.3823, 0.3838, 0.3831, 0.3820, 0.3841, 0.3838, 0.3838` — mean
    ///   `0.3832` against the predicted `0.381966`, i.e. within 0.4px on
    ///   the 600px-wide box. Rasterising the derived list and diffing
    ///   against the PowerPoint bitmaps gives 0.25%..0.59% hard-threshold
    ///   silhouette mismatch (mean absolute coverage error
    ///   0.0019..0.0031), all of it a one-pixel band along the ten
    ///   antialiased edges and the five sharp tips.
    Star5,
    /// `prstGeom prst="line"` (a straight-line connector — by count the
    /// most-used unsupported preset in the audited corpus, and what
    /// Google Slides emits for every `p:cxnSp` straight connector).
    ///
    /// **The one kind in this enum with no interior.** ECMA-376 defines
    /// it as a single open segment from the shape box's own `(0, 0)` to
    /// `(w, h)` — one `moveTo` and one `lnTo`, never closed — so it is
    /// stroke-only by construction: it can carry no fill, no gradient, no
    /// image and no drop shadow, because it bounds no region for any of
    /// those to occupy. Every other variant here is a closed region.
    /// [`Self::polygon_points`] therefore returns `None` (that method's
    /// contract is closed polygons, and a two-point "polygon" would be
    /// closed into a degenerate there-and-back sliver), and the segment
    /// gets its own dedicated stroke-only backend entry point.
    ///
    /// In the shared centered `[-1,1]²` local frame the segment runs from
    /// `(-1, -1)` to `(1, 1)`. Rotation *and both flips* then come for
    /// free from the quad itself, with no per-flip special case here:
    /// `xenon_layout`'s `ResolvedShape::device_corners` already folds
    /// `flipH`/`flipV` and every ancestor rotation into the transform, so
    /// local `(-1,-1)` and `(1,1)` land on whichever two device corners
    /// the flips actually put there.
    ///
    /// *Measured confirmation* (same PowerPoint COM fixture as the two
    /// kinds above, a 300x200 box per case): unflipped renders top-left →
    /// bottom-right; `flipV` alone and `flipH` alone each render
    /// bottom-left → top-right; `flipH`+`flipV` together render top-left →
    /// bottom-right again. That is precisely the pattern mapping the fixed
    /// local segment through the already-flipped quad reproduces.
    ///
    /// Note that the *previous* `Rect` fallback happened to render the one
    /// shape of this preset that appears on this project's measured sample
    /// slides very nearly correctly, because those connectors are all
    /// horizontal (`cy=0`): a zero-height rectangle strokes as a
    /// horizontal line. That accident does not generalise — a `line` with
    /// both extents non-zero fell back to a stroked *rectangle*, four
    /// edges instead of one diagonal.
    Line,
}

/// `hexagon`'s own ECMA-376 default `adj` — the horizontal inset as
/// thousandths of a percent of the shape's *shorter* side `ss = min(w, h)`,
/// i.e. 25%. Used whenever a deck's `a:prstGeom` carries an empty or
/// absent `a:avLst`, which is what both PowerPoint and Google Slides emit
/// for an unmodified hexagon. See [`PathKind::Hexagon`]'s own doc comment
/// for the measurements this value is confirmed against (25% of `ss`, not
/// of `w` — the whole reason this preset needed the aspect-aware path).
pub const HEXAGON_DEFAULT_ADJ: i32 = 25_000;

/// `roundRect`'s own ECMA-376 default `adj` (its `a:avLst` ships
/// `<a:gd name="adj" fmla="val 16667"/>`) — the corner radius as
/// thousandths of a percent of the shape's shorter side, i.e. 16.667%.
/// Used whenever a deck's `a:prstGeom` carries an empty or absent
/// `a:avLst` (by far the common case: PowerPoint and Google Slides both
/// emit a bare `<a:avLst/>` for an unmodified rounded rectangle).
pub const ROUND_RECT_DEFAULT_ADJ: i32 = 16_667;

/// The inclusive upper bound `roundRect`'s own `pin 0 adj 50000` guide
/// formula clamps `adj` to (50% of the shorter side — the point at which
/// the two corner arcs on a side meet and the shape becomes a stadium,
/// or a circle when the shape is square).
pub const ROUND_RECT_MAX_ADJ: i32 = 50_000;

impl PathKind {
    /// This kind's straight-edge polygon vertices, in the shared centered
    /// `[-1,1]^2` local frame this type's own doc comment describes —
    /// `None` for [`Self::Rect`]/[`Self::Ellipse`], which paint via their
    /// own dedicated (non-polygon) backend methods instead. Each returned
    /// slice traces a simple (non-self-intersecting) polygon in one
    /// consistent winding order — required for `crate::backend`'s
    /// nonzero-winding fill rule to paint the polygon's true interior
    /// rather than a self-overlapping "bowtie".
    #[must_use]
    pub fn polygon_points(self) -> Option<&'static [(f32, f32)]> {
        match self {
            // `RoundRect` joins `Rect`/`Ellipse` here for a *different*
            // reason than those two: they are simple enough to have their
            // own dedicated backend methods, whereas `RoundRect` is
            // genuinely not expressible as a fixed vertex list at all (it
            // has curved edges, and its geometry depends on both `adj`
            // and the shape's own aspect ratio) — see its own doc comment.
            PathKind::Rect | PathKind::Ellipse | PathKind::RoundRect { .. } => None,
            // `Hexagon` returns `None` here for a third distinct reason:
            // it *is* a straight-edge polygon, but its vertex list is not
            // fixed (the inset scales with `ss = min(w, h)`), so it can
            // only be answered by `polygon_points_in_quad`, which is
            // given the shape's own width and height. `Line` returns
            // `None` for a fourth: it is an open segment, not a closed
            // region, so it has no polygon at all.
            PathKind::Hexagon { .. } | PathKind::Line => None,
            // Top, right, bottom, left edge midpoints, in that order.
            PathKind::Diamond => Some(&[(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)]),
            // Top-left, bottom-left, bottom-right — right angle at
            // bottom-left.
            PathKind::RightTriangle => Some(&[(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]),
            // Apex top-center, then bottom-right, then bottom-left.
            PathKind::Triangle => Some(&[(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]),
            // Bottom-left, top-left (20% in), top-right, bottom-right
            // (20% in) — this variant's own doc comment has the verified
            // path-space source coordinates this is derived from.
            PathKind::FlowChartInputOutput => {
                Some(&[(-1.0, 1.0), (-0.6, -1.0), (1.0, -1.0), (0.6, 1.0)])
            }
            // Top-left, top-right, bottom-right (20% in), bottom-left
            // (20% in).
            PathKind::FlowChartManualOperation => {
                Some(&[(-1.0, -1.0), (1.0, -1.0), (0.6, 1.0), (-0.6, 1.0)])
            }
            // Left-middle, upper-left (20% in), upper-right (20% in),
            // right-middle, lower-right (20% in), lower-left (20% in).
            PathKind::FlowChartPreparation => Some(&[
                (-1.0, 0.0),
                (-0.6, -1.0),
                (0.6, -1.0),
                (1.0, 0.0),
                (0.6, 1.0),
                (-0.6, 1.0),
            ]),
            // Left edge 20% down from the top, top-right, bottom-right,
            // bottom-left.
            PathKind::FlowChartManualInput => {
                Some(&[(-1.0, -0.6), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)])
            }
            // Round 3: twelve vertices, each pair `(x1,y1)`/`(x4,y4)` etc.
            // the `2f-1` local-frame conversion of a `gdLst` guide
            // fraction `N/21600` (see this variant's own doc comment for
            // the four underlying guide values and their exact source
            // numerators) -- l/t/r/b are the bounding box's own edges
            // (fraction 0 or 1, local -1 or 1). The two magnitudes below
            // are `2*2894/21600 - 1 = -15812/21600` and
            // `2*7906/21600 - 1 = -5788/21600` (and their positive
            // mirrors) stored as `f32` literals rounded to 6 decimal
            // digits (`-0.732037`/`-0.267963`, exact values
            // `-0.7320370...`/`-0.2679629...`) -- sub-micro-pixel of the
            // exact rational at any plausible render size, not a
            // fabricated approximation.
            PathKind::Dodecagon => Some(&[
                (-1.0, -0.267_963),
                (-0.732_037, -0.732_037),
                (-0.267_963, -1.0),
                (0.267_963, -1.0),
                (0.732_037, -0.732_037),
                (1.0, -0.267_963),
                (1.0, 0.267_963),
                (0.732_037, 0.732_037),
                (0.267_963, 1.0),
                (-0.267_963, 1.0),
                (-0.732_037, 0.732_037),
                (-1.0, 0.267_963),
            ]),
            // Top-left, top-right, right side 80% down, bottom point,
            // left side 80% down.
            PathKind::FlowChartOffpageConnector => Some(&[
                (-1.0, -1.0),
                (1.0, -1.0),
                (1.0, 0.6),
                (0.0, 1.0),
                (-1.0, 0.6),
            ]),
            // Left edge 20% down from the top, top edge 20% in from the
            // left, top-right, bottom-right, bottom-left.
            PathKind::FlowChartPunchedCard => Some(&[
                (-1.0, -0.6),
                (-0.6, -1.0),
                (1.0, -1.0),
                (1.0, 1.0),
                (-1.0, 1.0),
            ]),
            // Top-left, top-right, apex bottom-center (the inverted
            // mirror of `Self::Triangle`'s own apex-top-center default).
            PathKind::FlowChartMerge => Some(&[(-1.0, -1.0), (1.0, -1.0), (0.0, 1.0)]),
            // Top-left, top-right, center (the waist), bottom-right,
            // bottom-left, center again -- the repeated center point is
            // the source geometry's own closing vertex for the second
            // (lower) triangle lobe, not a bug; see this variant's own
            // doc comment.
            PathKind::FlowChartCollate => Some(&[
                (-1.0, -1.0),
                (1.0, -1.0),
                (0.0, 0.0),
                (1.0, 1.0),
                (-1.0, 1.0),
                (0.0, 0.0),
            ]),
            // Apex top-center, then clockwise (screen `+y` down): the
            // right shoulder, the two base vertices, the left shoulder.
            // `0.618034` is `(√5 − 1)/2` and `0.236068` is `√5 − 2` —
            // both stored as `f32` literals rounded to six decimal digits
            // (exact values `0.6180339...`/`0.2360679...`), sub-micro-
            // pixel of the exact irrational at any plausible render size,
            // the same precision posture `Self::Dodecagon`'s own rational
            // guide fractions already use. See this variant's own doc
            // comment for the full derivation these two constants fall
            // out of.
            PathKind::Pentagon => Some(&[
                (0.0, -1.0),
                (1.0, -0.236_068),
                (0.618_034, 1.0),
                (-0.618_034, 1.0),
                (-1.0, -0.236_068),
            ]),
            // Ten vertices, alternating outer/inner around the perimeter
            // starting at the apex and running clockwise in screen
            // coordinates (`+y` down) -- a simple, non-self-intersecting
            // decagon, as this method's own contract requires. The five
            // *outer* entries are byte-identical to `Self::Pentagon`'s own
            // list above (the two presets are the same stretched regular
            // pentagon; see this variant's doc comment, cross-check 1).
            // The three distinct magnitudes are the closed forms
            // `√5 − 2 = 0.236068`, `(3 − √5)/2 = 0.381966`,
            // `(√5 − 1)/2 = 0.618034` and `5 − 2√5 = 0.527864`, each
            // stored as an `f32` literal rounded to six decimal digits --
            // sub-micro-pixel of the exact irrational at any plausible
            // render size, the same precision posture `Self::Pentagon`
            // and `Self::Dodecagon` already use.
            PathKind::Star5 => Some(&[
                (0.0, -1.0),
                (0.236_068, -0.236_068),
                (1.0, -0.236_068),
                (0.381_966, 0.236_068),
                (0.618_034, 1.0),
                (0.0, 0.527_864),
                (-0.618_034, 1.0),
                (-0.381_966, 0.236_068),
                (-1.0, -0.236_068),
                (-0.236_068, -0.236_068),
            ]),
        }
    }

    /// The largest number of vertices any kind's polygon can have — the
    /// scratch-buffer size [`Self::polygon_points_in_quad`] callers must
    /// supply. [`Self::Dodecagon`]'s twelve is the current maximum.
    pub const MAX_POLYGON_VERTICES: usize = 12;

    /// [`Self::polygon_points`], extended to the kinds whose local-frame
    /// vertex list genuinely depends on the shape's own aspect ratio and
    /// therefore cannot be a `&'static` slice.
    ///
    /// `w`/`h` are the shape's true un-rotated device-space box size,
    /// which callers recover from the quad's own edge lengths (`|TR − TL|`
    /// and `|BL − TL|`) — rotation preserves lengths, so those are the
    /// real side lengths regardless of how the shape is turned. This is
    /// the identical technique `crate::backend`'s own `quad_round_rect_path`
    /// already uses for `roundRect`'s corner radius; the only difference is
    /// that this returns a vertex list rather than two scalars, hence the
    /// caller-supplied `scratch` (which keeps this allocation-free and lets
    /// the aspect-independent kinds keep returning their `&'static` slices
    /// untouched — the returned borrow simply outlives neither).
    ///
    /// Returns `None` for exactly the kinds [`Self::polygon_points`]
    /// returns `None` for *minus* the aspect-dependent ones — i.e. for
    /// [`Self::Rect`]/[`Self::Ellipse`]/[`Self::RoundRect`] (which have
    /// their own dedicated backend paint methods) and [`Self::Line`]
    /// (which has no polygon at all) — and additionally for a degenerate
    /// or non-finite `w`/`h`, where there is nothing to inscribe
    /// (REL-REQ-5: a `NaN` or zero edge length yields "paint nothing",
    /// never a `NaN`-poisoned vertex or a panic).
    #[must_use]
    pub fn polygon_points_in_quad(
        self,
        w: f32,
        h: f32,
        scratch: &mut [(f32, f32); Self::MAX_POLYGON_VERTICES],
    ) -> Option<&[(f32, f32)]> {
        let PathKind::Hexagon { adj } = self else {
            // Every aspect-*in*dependent kind, including `Line`'s and
            // `Rect`/`Ellipse`/`RoundRect`'s `None`s, is already answered
            // correctly by the fixed table.
            return self.polygon_points();
        };
        if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
            return None;
        }
        // The horizontal inset in *shape* pixels is `x1 = ss * adj /
        // 100000` with `ss = min(w, h)` (this variant's own doc comment
        // derives and measures that). The shared local frame spans the
        // full width `w` over two units, so one local unit is `w/2`
        // pixels and the inset in local units is
        //
        //     fx = x1 / (w/2) = 2 * ss * adj / (100000 * w).
        //
        // Computed in `f64` so a large `adj` cannot lose significance
        // before the clamp, then narrowed once.
        let ss = f64::from(w.min(h));
        let fx = 2.0 * ss * f64::from(adj) / (100_000.0 * f64::from(w));
        // The preset's own `pin 0 adj maxAdj` guard, in the form this
        // local frame states it. ECMA writes the ceiling as `maxAdj =
        // 50000 * w / ss`, but it needs no transcription: substituting it
        // above gives `fx = 1` exactly, and `fx = 1` is precisely the
        // point at which the two top vertices meet at the top edge's
        // midpoint and the hexagon degenerates into a diamond. Beyond it
        // the top edge would invert and the outline self-intersect, so the
        // geometric limit and the spec's guard are the same number,
        // derived rather than copied. `fx = 0` (a plain rectangle) is the
        // lower one. `clamp` also disposes of any hostile `adj`, including
        // `i32::MIN`, before it reaches a coordinate.
        #[allow(clippy::cast_possible_truncation)]
        let fx = fx.clamp(0.0, 1.0) as f32;
        // Top-left, top-right, right point, bottom-right, bottom-left,
        // left point -- one consistent winding, as the polygon contract
        // requires.
        let pts = [
            (-1.0 + fx, -1.0),
            (1.0 - fx, -1.0),
            (1.0, 0.0),
            (1.0 - fx, 1.0),
            (-1.0 + fx, 1.0),
            (-1.0, 0.0),
        ];
        scratch[..pts.len()].copy_from_slice(&pts);
        Some(&scratch[..pts.len()])
    }
}

/// One retained-scene node (SPEC-05 §3's table, `Group`/`Path` only).
#[derive(Debug, Clone, PartialEq)]
pub enum SceneNode {
    /// Children in z-order (RN-REQ-1); `transform` is this slice's
    /// identity placeholder (rotation is already baked into each child
    /// `Path`'s device-pixel rect via `xenon-layout`'s AABB — see the
    /// module docs' honesty note; a future ticket that draws true rotated
    /// quads instead of AABBs is what gives this field real content).
    Group {
        /// Child nodes, in paint order.
        children: Vec<SceneNode>,
    },
    /// A stroked (and optionally filled) shape in device pixels (RN-INV-2
    /// mapping, scale 1.0), `src` correlating back to the model (RN-REQ-3).
    Path {
        /// Device-pixel-space bounding rect: `(x, y, width, height)`,
        /// already `round_emu`-mapped from EMU. For a rotated shape this
        /// is the *axis-aligned bounding box* of `quad_px`, not the true
        /// (slanted) outline — both `PathKind::Rect` and
        /// `PathKind::Ellipse`'s renderers use `quad_px` instead so
        /// rotation renders correctly (RN-REQ-16); this field is kept
        /// for diagnostics/tests and any future consumer that genuinely
        /// wants the AABB rather than the true quad.
        rect_px: (i64, i64, i64, i64),
        /// The shape's four device-pixel corners in perimeter order
        /// (top-left, top-right, bottom-right, bottom-left — a valid,
        /// non-self-intersecting polygon winding), from
        /// [`xenon_layout::scene::ResolvedShape::device_corners`] mapped
        /// through `emu_to_px` per coordinate. Equal to `rect_px`'s four
        /// corners when the shape (and every ancestor group) carries no
        /// rotation/flip; the true rotated quad otherwise.
        ///
        /// The *unrounded* originals these are the rounding of are not
        /// stored beside them — [`perimeter_quad_emu`] recovers them from
        /// `src` on demand, for the one consumer
        /// (`crate::render::device_quad_f32`) that needs the fraction
        /// `emu_to_px` discards. Deliberately not a second field: that
        /// would double this variant's corner storage and leave two corner
        /// lists free to drift out of order.
        quad_px: [(i64, i64); 4],
        /// The originating shape's identity (RN-REQ-3 diagnostics
        /// correlation) — and, via [`perimeter_quad_emu`], the exact
        /// unrounded device-EMU geometry `quad_px` was rounded from.
        src: xenon_layout::scene::ResolvedShape,
        /// Which geometry to paint (see [`PathKind`]).
        kind: PathKind,
    },
}

/// Build the retained scene graph from a resolved slide (RN-INV-2: the
/// EMU-to-pixel mapping is applied exactly once, here, at drawable
/// construction — `px = round_emu(emu, 9525)` at the default 96 DPI,
/// render-scale `k` hardcoded to 1.0 for this slice, App K B.10). Every
/// shape paints as [`PathKind::Rect`] — see [`build_scene_with_kinds`]
/// for a caller that can distinguish `ellipse`.
#[must_use]
pub fn build_scene(resolved: &ResolvedScene) -> SceneNode {
    build_scene_with_kinds(resolved, &[])
}

/// Like [`build_scene`], but shapes whose `ObjectId` appears in `kinds`
/// paint as that [`PathKind`] instead of the default [`PathKind::Rect`]
/// (a linear scan against `kinds` per shape — no `HashMap`, App K B.2,
/// same posture as [`crate::render::render_scene_png_with_fills`]'s fill
/// table). Render scale fixed at 1.0 — see
/// [`build_scene_with_kinds_and_scale`] for the render-scale-aware
/// sibling.
#[must_use]
pub fn build_scene_with_kinds(
    resolved: &ResolvedScene,
    kinds: &[(ObjectId, PathKind)],
) -> SceneNode {
    build_scene_with_kinds_and_scale(resolved, kinds, SCALE_FX_ONE)
}

/// Like [`build_scene_with_kinds`], but the EMU-to-pixel mapping applies
/// `scale_fx` (App K B.10/B.52's render-scale `k`, Q16.16 fixed point —
/// [`xenon_layout::math::parse_scale_fx`] produces one from the
/// documented decimal-string grammar) instead of the fixed 1.0 every
/// other builder in this crate still uses. `scale_fx =
/// `[`SCALE_FX_ONE`]` is byte-identical to [`build_scene_with_kinds`]
/// (proven by `xenon-layout`'s own `emu_to_px_scaled`-vs-`emu_to_px`
/// equivalence test, reused transitively here rather than re-proven).
#[must_use]
pub fn build_scene_with_kinds_and_scale(
    resolved: &ResolvedScene,
    kinds: &[(ObjectId, PathKind)],
    scale_fx: i64,
) -> SceneNode {
    let children = resolved
        .shapes
        .iter()
        .map(|shape| {
            let (min_x, min_y, max_x, max_y) = shape.device_aabb();
            let x = emu_to_px_scaled(min_x, scale_fx);
            let y = emu_to_px_scaled(min_y, scale_fx);
            let w = emu_to_px_scaled(max_x, scale_fx) - x;
            let h = emu_to_px_scaled(max_y, scale_fx) - y;
            let quad_px = perimeter_quad_emu(shape).map(|(cx, cy)| {
                (
                    emu_to_px_scaled(cx, scale_fx),
                    emu_to_px_scaled(cy, scale_fx),
                )
            });
            let kind = kinds
                .iter()
                .find(|(id, _)| *id == shape.id)
                .map_or(PathKind::Rect, |(_, k)| *k);
            SceneNode::Path {
                rect_px: (x, y, w, h),
                quad_px,
                src: *shape,
                kind,
            }
        })
        .collect();
    SceneNode::Group { children }
}

/// One shape's four device-**EMU** corners in the perimeter order
/// [`SceneNode::Path`]'s own `quad_px` uses: `device_corners()` returns
/// `[TL, TR, BL, BR]` (the input-box corner order), which this reorders to
/// `[TL, TR, BR, BL]` so a path built by visiting them in order never
/// self-intersects (a "bowtie" would result from the raw order).
///
/// The single definition of that ordering, called from both sides of the
/// rounding boundary: [`build_scene_with_kinds_and_scale`] maps its result
/// through `emu_to_px_scaled` to build `quad_px`, and
/// `crate::render::device_quad_f32` calls it again on the node's own `src`
/// to recover the exact unrounded original of any corner it needs at
/// sub-pixel precision. Recomputing (four fixed-point affine applies)
/// rather than storing a second corner array beside `quad_px` keeps
/// `SceneNode`'s variants from diverging in size and makes "the two lists
/// agree index-for-index" true by construction rather than by discipline.
#[must_use]
pub fn perimeter_quad_emu(shape: &ResolvedShape) -> [(i64, i64); 4] {
    let raw = shape.device_corners();
    [raw[0], raw[1], raw[3], raw[2]]
}

/// Flatten the scene graph into paint order (RN-REQ-17: strict z-order,
/// no reordering) — the raster backend consumes a flat primitive stream;
/// building the tree above and flattening it here (rather than painting
/// while walking) keeps the two concerns separate for when `Group`
/// acquires a real transform/clip.
#[must_use]
pub fn paint_order(node: &SceneNode) -> Vec<&SceneNode> {
    let mut out = Vec::new();
    collect(node, &mut out);
    out
}

fn collect<'a>(node: &'a SceneNode, out: &mut Vec<&'a SceneNode>) {
    match node {
        SceneNode::Group { children } => {
            for child in children {
                collect(child, out);
            }
        }
        path @ SceneNode::Path { .. } => out.push(path),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_layout::affine::{shape_local_transform, Affine2Fx};
    use xenon_layout::scene::{ObjectId, ResolvedShape};

    fn shape(id_key: &str, off: (i64, i64), ext: (i64, i64)) -> ResolvedShape {
        ResolvedShape {
            id: ObjectId::from_key(id_key),
            transform: Affine2Fx::IDENTITY,
            local_off: off,
            local_ext: ext,
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
        }
    }

    /// Like [`shape`], but with a genuinely rotated `transform` (App K
    /// B.6, via [`shape_local_transform`]) instead of `Affine2Fx::IDENTITY`
    /// — `rot_60kdeg` here actually drives `transform`, unlike `shape`'s
    /// helper where the field is provenance-only dead weight.
    fn rotated_shape(
        id_key: &str,
        off: (i64, i64),
        ext: (i64, i64),
        rot_60kdeg: i32,
    ) -> ResolvedShape {
        let transform = shape_local_transform(off.0, off.1, ext.0, ext.1, rot_60kdeg, false, false);
        ResolvedShape {
            id: ObjectId::from_key(id_key),
            transform,
            local_off: off,
            local_ext: ext,
            rot_60kdeg: i64::from(rot_60kdeg),
            flip_h: false,
            flip_v: false,
        }
    }

    #[test]
    fn build_scene_maps_emu_rect_to_device_px() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("a#1", (914_400, 914_400), (1_828_800, 914_400))],
            notes: vec![],
        };
        let scene = build_scene(&resolved);
        let order = paint_order(&scene);
        assert_eq!(order.len(), 1);
        match order[0] {
            SceneNode::Path { rect_px, .. } => assert_eq!(*rect_px, (96, 96, 192, 96)),
            SceneNode::Group { .. } => panic!("expected a Path node"),
        }
    }

    #[test]
    fn build_scene_with_kinds_and_scale_scales_every_coordinate() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("a#1", (914_400, 914_400), (1_828_800, 914_400))],
            notes: vec![],
        };
        let scale_1 = build_scene_with_kinds_and_scale(&resolved, &[], SCALE_FX_ONE);
        let scale_1_5 = build_scene_with_kinds_and_scale(&resolved, &[], 98_304); // 1.5
        let rect_px = |scene: &SceneNode| match paint_order(scene)[0] {
            SceneNode::Path { rect_px, .. } => *rect_px,
            SceneNode::Group { .. } => unreachable!(),
        };
        assert_eq!(rect_px(&scale_1), (96, 96, 192, 96), "scale 1.0 baseline");
        assert_eq!(
            rect_px(&scale_1_5),
            (144, 144, 288, 144),
            "scale 1.5 must scale every coordinate by exactly 1.5x"
        );
    }

    #[test]
    fn paint_order_preserves_document_order() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![
                shape("a#1", (0, 0), (100, 100)),
                shape("a#2", (200, 200), (100, 100)),
            ],
            notes: vec![],
        };
        let scene = build_scene(&resolved);
        let order = paint_order(&scene);
        let ids: Vec<ObjectId> = order
            .iter()
            .map(|n| match n {
                SceneNode::Path { src, .. } => src.id,
                SceneNode::Group { .. } => unreachable!(),
            })
            .collect();
        assert_eq!(
            ids,
            vec![ObjectId::from_key("a#1"), ObjectId::from_key("a#2")]
        );
    }

    #[test]
    fn build_scene_defaults_every_shape_to_rect_kind() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape("a#1", (0, 0), (100, 100))],
            notes: vec![],
        };
        let scene = build_scene(&resolved);
        match &paint_order(&scene)[0] {
            SceneNode::Path { kind, .. } => assert_eq!(*kind, PathKind::Rect),
            SceneNode::Group { .. } => unreachable!(),
        }
    }

    #[test]
    fn build_scene_with_kinds_assigns_matching_shapes_and_defaults_the_rest() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![
                shape("a#1", (0, 0), (100, 100)),
                shape("a#2", (200, 200), (100, 100)),
            ],
            notes: vec![],
        };
        let kinds = [(ObjectId::from_key("a#1"), PathKind::Ellipse)];
        let scene = build_scene_with_kinds(&resolved, &kinds);
        let order = paint_order(&scene);
        let got: Vec<PathKind> = order
            .iter()
            .map(|n| match n {
                SceneNode::Path { kind, .. } => *kind,
                SceneNode::Group { .. } => unreachable!(),
            })
            .collect();
        assert_eq!(got, vec![PathKind::Ellipse, PathKind::Rect]);
    }

    /// STRUCTURE/ORDER, not just presence (this project's own standing
    /// test-coverage discipline): four shapes, four *distinct* non-default
    /// kinds plus one default, assigned out of document order in the
    /// `kinds` table -- a bug that collapsed every match onto the first
    /// (or last) `kinds` entry, or that lost the per-shape association
    /// entirely, would still pass a test that only checked "some shape got
    /// some non-Rect kind"; this one pins each shape's own specific kind
    /// at its own document position.
    #[test]
    fn build_scene_with_kinds_distinguishes_every_new_kind_independently() {
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![
                shape("a#1", (0, 0), (100, 100)),
                shape("a#2", (200, 200), (100, 100)),
                shape("a#3", (400, 400), (100, 100)),
                shape("a#4", (600, 600), (100, 100)),
            ],
            notes: vec![],
        };
        // Deliberately not in document order, and deliberately omitting
        // "a#3" (which must default to Rect).
        let kinds = [
            (ObjectId::from_key("a#4"), PathKind::Triangle),
            (ObjectId::from_key("a#1"), PathKind::Diamond),
            (ObjectId::from_key("a#2"), PathKind::RightTriangle),
        ];
        let scene = build_scene_with_kinds(&resolved, &kinds);
        let order = paint_order(&scene);
        let got: Vec<PathKind> = order
            .iter()
            .map(|n| match n {
                SceneNode::Path { kind, .. } => *kind,
                SceneNode::Group { .. } => unreachable!(),
            })
            .collect();
        assert_eq!(
            got,
            vec![
                PathKind::Diamond,
                PathKind::RightTriangle,
                PathKind::Rect,
                PathKind::Triangle,
            ],
            "each shape must keep its own document position and its own \
             specific kind, not the first/last kinds-table entry applied \
             to everyone"
        );
    }

    /// The derivation check that matters most for [`PathKind::Pentagon`],
    /// because this repo could not consult a real
    /// `presetShapeDefinitions.xml` for it (licence decision pending, see
    /// this module's own round-4 provenance note): the stored vertices
    /// are asserted to be a *genuinely regular* pentagon that has been
    /// stretched to its bounding box, by undoing the per-axis
    /// normalization and checking the recovered polygon has five equal
    /// side lengths and five vertices equidistant from its own center.
    /// A transcription slip, a swapped constant, or an "eyeballed" vertex
    /// list would fail this; the exact-value test below would not.
    #[test]
    fn pentagon_vertices_describe_a_regular_pentagon_stretched_to_its_bounding_box() {
        let pts = PathKind::Pentagon
            .polygon_points()
            .expect("pentagon is a polygon kind");
        // Undo the stretch: x was divided by cos18, and y's original
        // `[-1, sin54]` range was mapped onto `[-1, 1]`.
        let (cos18, sin54) = (18.0_f64.to_radians().cos(), 54.0_f64.to_radians().sin());
        let y_scale = 2.0 / (1.0 + sin54);
        let circle: Vec<(f64, f64)> = pts
            .iter()
            .map(|&(x, y)| {
                (
                    f64::from(x) * cos18,
                    (f64::from(y) + 1.0) / y_scale - 1.0,
                )
            })
            .collect();
        // Every recovered vertex must sit on the unit circle centered at
        // the origin...
        for &(x, y) in &circle {
            let r = x.hypot(y);
            assert!(
                (r - 1.0).abs() < 1e-5,
                "recovered vertex ({x:.6}, {y:.6}) is at radius {r:.6}, not on the unit circle"
            );
        }
        // ...and all five sides must be the same length (regularity).
        let side = |i: usize| {
            let (x0, y0) = circle[i];
            let (x1, y1) = circle[(i + 1) % circle.len()];
            (x1 - x0).hypot(y1 - y0)
        };
        let first = side(0);
        for i in 1..circle.len() {
            assert!(
                (side(i) - first).abs() < 1e-5,
                "side {i} has length {:.6} but side 0 has {first:.6} -- not a regular pentagon",
                side(i)
            );
        }
        // The apex must be exactly top-center, and the polygon must
        // actually reach all four box edges (that is what "stretched to
        // its bounding box" means, and it is what makes the shape fill
        // the shape's own extent rather than float inside it).
        assert_eq!(pts[0], (0.0, -1.0), "apex is top-center");
        let (min_x, max_x) = (
            pts.iter().map(|p| p.0).fold(f32::MAX, f32::min),
            pts.iter().map(|p| p.0).fold(f32::MIN, f32::max),
        );
        let (min_y, max_y) = (
            pts.iter().map(|p| p.1).fold(f32::MAX, f32::min),
            pts.iter().map(|p| p.1).fold(f32::MIN, f32::max),
        );
        assert_eq!(
            (min_x, max_x, min_y, max_y),
            (-1.0, 1.0, -1.0, 1.0),
            "the pentagon must touch all four edges of its bounding box"
        );
    }

    /// THE round-5 test that matters most, and the one a fixed
    /// `&'static` vertex list cannot pass: `hexagon`'s horizontal inset
    /// is a fraction of `ss = min(w, h)`, so its *local-frame* inset must
    /// come out **different at different aspect ratios**. The four cases
    /// below are the same shape at 1:1, 2:1, 1:2 and 4:1; a
    /// fixed-fraction implementation returns one number for all four and
    /// fails three of them.
    #[test]
    fn hexagon_local_inset_tracks_the_shorter_side_not_the_width() {
        let mut scratch = [(0.0_f32, 0.0_f32); PathKind::MAX_POLYGON_VERTICES];
        // (w, h, expected local inset `fx` = 0.5 * min(w,h) / w)
        for (w, h, want_fx) in [
            (200.0_f32, 200.0_f32, 0.5_f32),   // square: inset 25% of w
            (400.0, 200.0, 0.25),              // wide: ss = h, so 12.5% of w
            (200.0, 400.0, 0.5),               // tall: ss = w, back to 25%
            (600.0, 150.0, 0.125),             // very wide: 6.25% of w
        ] {
            let pts = PathKind::Hexagon {
                adj: HEXAGON_DEFAULT_ADJ,
            }
            .polygon_points_in_quad(w, h, &mut scratch)
            .expect("hexagon is a polygon kind at a non-degenerate quad");
            assert_eq!(pts.len(), 6, "a hexagon has six vertices");
            let fx = pts[0].0 + 1.0;
            assert!(
                (fx - want_fx).abs() < 1e-4,
                "at {w}x{h} the local inset came out {fx:.6}, want {want_fx:.6} \
                 (= 0.5 * min(w,h) / w) -- a fixed vertex list would give the \
                 same number at every aspect ratio, which is the bug this \
                 kind exists to avoid"
            );
            // Full-bounding-box fill and left/right points on the
            // mid-line, at every aspect ratio.
            assert_eq!(
                (pts[2], pts[5]),
                ((1.0, 0.0), (-1.0, 0.0)),
                "the left and right points sit on the vertical mid-line"
            );
            assert!(
                (pts[1].0 - (1.0 - fx)).abs() < 1e-6 && pts[1].1 == -1.0,
                "the top edge is inset symmetrically"
            );
        }
        // The decisive pair stated as a direct inequality, so the intent
        // survives even if someone "simplifies" the table above.
        let square = PathKind::Hexagon {
            adj: HEXAGON_DEFAULT_ADJ,
        }
        .polygon_points_in_quad(200.0, 200.0, &mut scratch)
        .expect("square hexagon")[0]
            .0;
        let mut scratch2 = [(0.0_f32, 0.0_f32); PathKind::MAX_POLYGON_VERTICES];
        let wide = PathKind::Hexagon {
            adj: HEXAGON_DEFAULT_ADJ,
        }
        .polygon_points_in_quad(400.0, 200.0, &mut scratch2)
        .expect("wide hexagon")[0]
            .0;
        assert_ne!(
            square, wide,
            "a 200x200 and a 400x200 hexagon must NOT share a local vertex list"
        );
    }

    /// `hexagon`'s adjust value reaches the geometry, and the geometric
    /// limits hold for any `i32` (REL-REQ-5: no panic, no self-
    /// intersecting outline). `fx = 1` is the diamond degeneracy the
    /// preset's own `pin 0 adj maxAdj` guard stops at; `fx = 0` is a plain
    /// rectangle.
    #[test]
    fn hexagon_adjust_value_reaches_the_geometry_and_is_clamped_at_both_ends() {
        let mut s = [(0.0_f32, 0.0_f32); PathKind::MAX_POLYGON_VERTICES];
        let fx_of = |adj: i32, w: f32, h: f32, s: &mut [(f32, f32); 12]| {
            PathKind::Hexagon { adj }
                .polygon_points_in_quad(w, h, s)
                .map(|p| p[0].0 + 1.0)
        };
        // A non-default adjust value must actually move the vertex.
        assert!(
            (fx_of(12_500, 200.0, 200.0, &mut s).expect("half-default") - 0.25).abs() < 1e-4,
            "half the default adj must halve the inset"
        );
        // `maxAdj = 50000 * w / ss`; on a square that is 50000, and there
        // the two top vertices meet at the top edge's midpoint (fx = 1).
        assert!(
            (fx_of(50_000, 200.0, 200.0, &mut s).expect("maxAdj") - 1.0).abs() < 1e-6,
            "at maxAdj a square hexagon degenerates to a diamond"
        );
        // Past it, and at every hostile value, the clamp holds.
        for adj in [50_001, 100_000, i32::MAX, 0, -1, -50_000, i32::MIN] {
            let fx = fx_of(adj, 400.0, 200.0, &mut s).expect("clamped, never absent");
            assert!(
                (0.0..=1.0).contains(&fx),
                "adj={adj} produced local inset {fx}, outside the geometric limits"
            );
        }
        // On a wide shape maxAdj is larger than 50000 (ss < w), so 50000
        // must NOT already saturate there -- a clamp written against a
        // fixed 50000 ceiling in the wrong units would fail this.
        let wide = fx_of(50_000, 400.0, 200.0, &mut s).expect("wide at 50000");
        assert!(
            (wide - 0.5).abs() < 1e-4,
            "on a 400x200 hexagon adj=50000 gives fx=0.5, not saturation: got {wide}"
        );
    }

    /// A degenerate or non-finite quad yields "paint nothing", never a
    /// `NaN`-poisoned vertex and never a panic (REL-REQ-5).
    #[test]
    fn hexagon_returns_none_rather_than_nan_vertices_on_a_degenerate_quad() {
        let mut s = [(0.0_f32, 0.0_f32); PathKind::MAX_POLYGON_VERTICES];
        for (w, h) in [
            (0.0_f32, 100.0_f32),
            (100.0, 0.0),
            (-5.0, 100.0),
            (f32::NAN, 100.0),
            (100.0, f32::INFINITY),
        ] {
            assert_eq!(
                PathKind::Hexagon { adj: 25_000 }.polygon_points_in_quad(w, h, &mut s),
                None,
                "a {w}x{h} quad has nothing to inscribe"
            );
        }
    }

    /// `polygon_points_in_quad` must be a pure pass-through for every kind
    /// whose geometry does *not* depend on aspect ratio — including the
    /// `None`-returning ones. A regression that made it e.g. rescale every
    /// kind's vertices would be caught here rather than only in a pixel
    /// diff.
    #[test]
    fn polygon_points_in_quad_passes_every_aspect_independent_kind_through_unchanged() {
        let kinds = [
            PathKind::Rect,
            PathKind::Ellipse,
            PathKind::RoundRect { adj: 16_667 },
            PathKind::Line,
            PathKind::Diamond,
            PathKind::RightTriangle,
            PathKind::Triangle,
            PathKind::FlowChartInputOutput,
            PathKind::FlowChartManualOperation,
            PathKind::FlowChartPreparation,
            PathKind::FlowChartManualInput,
            PathKind::Dodecagon,
            PathKind::FlowChartOffpageConnector,
            PathKind::FlowChartPunchedCard,
            PathKind::FlowChartMerge,
            PathKind::FlowChartCollate,
            PathKind::Pentagon,
            PathKind::Star5,
        ];
        for kind in kinds {
            for (w, h) in [(100.0_f32, 100.0_f32), (400.0, 50.0), (50.0, 400.0)] {
                let mut s = [(0.0_f32, 0.0_f32); PathKind::MAX_POLYGON_VERTICES];
                assert_eq!(
                    kind.polygon_points_in_quad(w, h, &mut s),
                    kind.polygon_points(),
                    "{kind:?} must be aspect-independent, but changed at {w}x{h}"
                );
            }
        }
        // ...and `Hexagon` must be the one kind that is NOT a pass-through
        // (otherwise the assertion above would pass vacuously for a build
        // where every kind had been made static again).
        let mut s = [(0.0_f32, 0.0_f32); PathKind::MAX_POLYGON_VERTICES];
        assert_eq!(PathKind::Hexagon { adj: 25_000 }.polygon_points(), None);
        assert!(PathKind::Hexagon { adj: 25_000 }
            .polygon_points_in_quad(400.0, 200.0, &mut s)
            .is_some());
    }

    /// `star5`'s five *outer* vertices must be exactly `pentagon`'s five
    /// vertices — the independent cross-check its own doc comment claims
    /// (both presets are the same regular pentagon stretched to the same
    /// bounding box, so if the two derivations disagree at least one is
    /// wrong). Also pins the alternation: entries 0, 2, 4, 6, 8 are the
    /// outer points and the odd entries the inner ones, which is what
    /// makes the decagon simple rather than self-intersecting.
    #[test]
    fn star5_outer_vertices_are_exactly_the_pentagon_vertices() {
        let star = PathKind::Star5.polygon_points().expect("star5 is a polygon");
        let pent = PathKind::Pentagon
            .polygon_points()
            .expect("pentagon is a polygon");
        assert_eq!(star.len(), 10, "five points plus five notches");
        let outer: Vec<(f32, f32)> = star.iter().step_by(2).copied().collect();
        let mut want = pent.to_vec();
        let mut got = outer.clone();
        let key = |p: &(f32, f32)| (p.0.to_bits(), p.1.to_bits());
        want.sort_by_key(key);
        got.sort_by_key(key);
        assert_eq!(
            got, want,
            "star5's outer vertices {outer:?} must be pentagon's own {pent:?}"
        );
        // Every inner vertex must be strictly closer to the centre than
        // the outer ones (in the *unstretched* frame), i.e. this really is
        // a star and not a convex decagon.
        let (cos18, sin54) = (18.0_f64.to_radians().cos(), 54.0_f64.to_radians().sin());
        let y_scale = 2.0 / (1.0 + sin54);
        let radius = |&(x, y): &(f32, f32)| {
            (f64::from(x) * cos18).hypot((f64::from(y) + 1.0) / y_scale - 1.0)
        };
        for (i, p) in star.iter().enumerate() {
            let r = radius(p);
            if i % 2 == 0 {
                assert!((r - 1.0).abs() < 1e-5, "outer vertex {i} at radius {r:.6}");
            } else {
                // 1/phi^2 = (3 - sqrt 5)/2, the pentagram ratio.
                let want = (3.0 - 5.0_f64.sqrt()) / 2.0;
                assert!(
                    (r - want).abs() < 1e-5,
                    "inner vertex {i} at radius {r:.6}, want {want:.6} (1/phi^2)"
                );
            }
        }
    }

    /// `star5`'s exact vertex list, and that it fills its bounding box —
    /// the same STRUCTURE bar every other kind's test in this file meets.
    #[test]
    fn polygon_points_returns_the_exact_round5_star5_vertices() {
        assert_eq!(
            PathKind::Star5.polygon_points(),
            Some(
                [
                    (0.0, -1.0),
                    (0.236_068, -0.236_068),
                    (1.0, -0.236_068),
                    (0.381_966, 0.236_068),
                    (0.618_034, 1.0),
                    (0.0, 0.527_864),
                    (-0.618_034, 1.0),
                    (-0.381_966, 0.236_068),
                    (-1.0, -0.236_068),
                    (-0.236_068, -0.236_068),
                ]
                .as_slice()
            )
        );
        let pts = PathKind::Star5.polygon_points().expect("star5");
        let (min_x, max_x) = (
            pts.iter().map(|p| p.0).fold(f32::MAX, f32::min),
            pts.iter().map(|p| p.0).fold(f32::MIN, f32::max),
        );
        let (min_y, max_y) = (
            pts.iter().map(|p| p.1).fold(f32::MAX, f32::min),
            pts.iter().map(|p| p.1).fold(f32::MIN, f32::max),
        );
        assert_eq!(
            (min_x, max_x, min_y, max_y),
            (-1.0, 1.0, -1.0, 1.0),
            "the star must touch all four edges of its bounding box"
        );
    }

    /// `Line` has no closed polygon at all — neither table may offer one,
    /// because anything that did would be closed and filled by the shared
    /// polygon paint path, which is precisely the bug (a stroked
    /// rectangle where a single segment belongs).
    #[test]
    fn line_has_no_polygon_in_either_table() {
        let mut s = [(0.0_f32, 0.0_f32); PathKind::MAX_POLYGON_VERTICES];
        assert_eq!(PathKind::Line.polygon_points(), None);
        assert_eq!(PathKind::Line.polygon_points_in_quad(300.0, 200.0, &mut s), None);
    }

    /// `polygon_points` STRUCTURE, not just "returns `Some`": every vertex
    /// must be exact, in the documented order, and Rect/Ellipse must stay
    /// `None` (they paint via dedicated non-polygon backend methods, not
    /// this generic path).
    #[test]
    fn polygon_points_returns_the_exact_documented_vertices_for_each_kind() {
        assert_eq!(PathKind::Rect.polygon_points(), None);
        assert_eq!(PathKind::Ellipse.polygon_points(), None);
        assert_eq!(
            PathKind::RoundRect {
                adj: ROUND_RECT_DEFAULT_ADJ
            }
            .polygon_points(),
            None,
            "roundRect has curved edges -- it must never be paintable \
             through the straight-edge polygon path"
        );
        assert_eq!(
            PathKind::Diamond.polygon_points(),
            Some([(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)].as_slice())
        );
        assert_eq!(
            PathKind::RightTriangle.polygon_points(),
            Some([(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].as_slice())
        );
        assert_eq!(
            PathKind::Triangle.polygon_points(),
            Some([(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].as_slice())
        );
    }

    /// Round-2 addition, same STRUCTURE-not-just-presence bar as the test
    /// above: every one of the four new flowchart polygons' vertices,
    /// exact and in the documented order (each one hand-derived from a
    /// real, verified `presetShapeDefinitions.xml` copy — see each
    /// variant's own doc comment).
    #[test]
    fn polygon_points_returns_the_exact_new_flow_chart_vertices() {
        assert_eq!(
            PathKind::FlowChartInputOutput.polygon_points(),
            Some([(-1.0, 1.0), (-0.6, -1.0), (1.0, -1.0), (0.6, 1.0)].as_slice())
        );
        assert_eq!(
            PathKind::FlowChartManualOperation.polygon_points(),
            Some([(-1.0, -1.0), (1.0, -1.0), (0.6, 1.0), (-0.6, 1.0)].as_slice())
        );
        assert_eq!(
            PathKind::FlowChartPreparation.polygon_points(),
            Some(
                [
                    (-1.0, 0.0),
                    (-0.6, -1.0),
                    (0.6, -1.0),
                    (1.0, 0.0),
                    (0.6, 1.0),
                    (-0.6, 1.0),
                ]
                .as_slice()
            )
        );
        assert_eq!(
            PathKind::FlowChartManualInput.polygon_points(),
            Some([(-1.0, -0.6), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].as_slice())
        );
    }

    /// Round-3 addition, same STRUCTURE-not-just-presence bar as the two
    /// tests above: every one of this round's five new kinds' vertices,
    /// exact and in the documented order (each hand-derived from a real,
    /// freshly-fetched `presetShapeDefinitions.xml` copy — see each
    /// variant's own doc comment). `Dodecagon`'s own twelve values are
    /// checked against the exact rational computed independently here
    /// (`2*N/21600 - 1`), not just re-asserting whatever literal the
    /// implementation happens to contain — a transcription slip in the
    /// implementation's own literals would still fail this comparison.
    #[test]
    fn polygon_points_returns_the_exact_round3_vertices() {
        // `Dodecagon`'s own literals are decimal-rounded (see the
        // implementation's own doc comment); comparing them to a
        // from-scratch f64 recomputation of the verified source rational
        // with a tight epsilon (not bit-exact `==`, which a legitimate
        // different-but-equally-valid rounding of the same rational could
        // fail) proves the *numeric value* is right without being
        // brittle to exactly how the implementation rounded it.
        let expected_a = -0.732_037_037_037_f64; // -15812/21600
        let expected_b = -0.267_962_962_963_f64; // -5788/21600
        let got = PathKind::Dodecagon
            .polygon_points()
            .expect("Dodecagon has vertices");
        assert_eq!(got.len(), 12, "dodecagon has twelve vertices");
        let expected_pattern: [(f64, f64); 12] = [
            (-1.0, expected_b),
            (expected_a, expected_a),
            (expected_b, -1.0),
            (-expected_b, -1.0),
            (-expected_a, expected_a),
            (1.0, expected_b),
            (1.0, -expected_b),
            (-expected_a, -expected_a),
            (-expected_b, 1.0),
            (expected_b, 1.0),
            (expected_a, -expected_a),
            (-1.0, -expected_b),
        ];
        for (i, (&(gx, gy), &(ex, ey))) in got.iter().zip(expected_pattern.iter()).enumerate() {
            assert!(
                (f64::from(gx) - ex).abs() < 1e-5 && (f64::from(gy) - ey).abs() < 1e-5,
                "vertex {i}: got ({gx}, {gy}), expected approximately ({ex}, {ey})"
            );
        }
        assert_eq!(
            PathKind::FlowChartOffpageConnector.polygon_points(),
            Some(
                [
                    (-1.0, -1.0),
                    (1.0, -1.0),
                    (1.0, 0.6),
                    (0.0, 1.0),
                    (-1.0, 0.6)
                ]
                .as_slice()
            )
        );
        assert_eq!(
            PathKind::FlowChartPunchedCard.polygon_points(),
            Some(
                [
                    (-1.0, -0.6),
                    (-0.6, -1.0),
                    (1.0, -1.0),
                    (1.0, 1.0),
                    (-1.0, 1.0),
                ]
                .as_slice()
            )
        );
        assert_eq!(
            PathKind::FlowChartMerge.polygon_points(),
            Some([(-1.0, -1.0), (1.0, -1.0), (0.0, 1.0)].as_slice())
        );
        assert_eq!(
            PathKind::FlowChartCollate.polygon_points(),
            Some(
                [
                    (-1.0, -1.0),
                    (1.0, -1.0),
                    (0.0, 0.0),
                    (1.0, 1.0),
                    (-1.0, 1.0),
                    (0.0, 0.0),
                ]
                .as_slice()
            ),
            "the hourglass's own repeated center vertex must survive \
             verbatim, not get deduplicated"
        );
        assert_eq!(
            PathKind::Pentagon.polygon_points(),
            Some(
                [
                    (0.0, -1.0),
                    (1.0, -0.236_068),
                    (0.618_034, 1.0),
                    (-0.618_034, 1.0),
                    (-1.0, -0.236_068),
                ]
                .as_slice()
            ),
            "apex top-center, then clockwise; the two magnitudes are the \
             golden-ratio constants (√5−1)/2 and √5−2 this variant's own \
             doc comment derives"
        );
    }

    /// RN-REQ-16: a rotated shape's `quad_px` must be the true (slanted)
    /// device-space quadrilateral, not just `rect_px`'s four AABB corners
    /// relisted. Proven the same way the rest of this project proves
    /// geometry claims — a concrete divergence, not an exact hand-derived
    /// trig oracle (this module has no business re-deriving
    /// `xenon-layout`'s own sin/cos table).
    #[test]
    fn build_scene_with_kinds_computes_true_rotated_quad_diverging_from_aabb() {
        let shape = rotated_shape(
            "a#1",
            (1_905_000, 1_905_000),
            (1_905_000, 952_500),
            1_800_000, // 30 degrees, in 1/60000ths
        );
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape],
            notes: vec![],
        };
        let scene = build_scene_with_kinds(&resolved, &[]);
        let order = paint_order(&scene);
        let (rect_px, quad_px) = match order[0] {
            SceneNode::Path {
                rect_px, quad_px, ..
            } => (*rect_px, *quad_px),
            SceneNode::Group { .. } => unreachable!(),
        };
        let (x, y, w, h) = rect_px;
        let aabb_corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)];
        assert!(
            quad_px.iter().any(|c| !aabb_corners.contains(c)),
            "a rotated shape's true quad must diverge from its bounding box's own \
             corners: quad_px = {quad_px:?}, aabb corners = {aabb_corners:?}"
        );
    }

    /// The invariant `crate::render::device_quad_f32` rests on:
    /// [`perimeter_quad_emu`] is the exact *unrounded* original of a
    /// node's own `quad_px`, index for index. That function is the only
    /// definition of the perimeter ordering, so a future edit that
    /// reorders one side and not the other would silently pair each
    /// sub-pixel edge with the wrong corner — this pins the pairing rather
    /// than trusting the shared call.
    ///
    /// Checked on a *rotated* shape (where all four corners are distinct
    /// and no two share a coordinate) and at a *non-unit* render scale, so
    /// neither a transposition nor a dropped `scale_fx` could pass.
    #[test]
    fn perimeter_quad_emu_is_the_exact_unrounded_original_of_quad_px_index_for_index() {
        let shape = rotated_shape(
            "a#1",
            (1_905_000, 1_905_000),
            (1_905_000, 952_500),
            1_800_000, // 30 degrees, in 1/60000ths
        );
        let resolved = ResolvedScene {
            slide_w_emu: 12_192_000,
            slide_h_emu: 6_858_000,
            shapes: vec![shape],
            notes: vec![],
        };
        let scale_fx = SCALE_FX_ONE * 2;
        let scene = build_scene_with_kinds_and_scale(&resolved, &[], scale_fx);
        let order = paint_order(&scene);
        let (quad_px, src) = match order[0] {
            SceneNode::Path { quad_px, src, .. } => (*quad_px, *src),
            SceneNode::Group { .. } => unreachable!(),
        };
        let quad_emu = perimeter_quad_emu(&src);
        let rounded = quad_emu.map(|(cx, cy)| {
            (
                emu_to_px_scaled(cx, scale_fx),
                emu_to_px_scaled(cy, scale_fx),
            )
        });
        assert_eq!(
            rounded, quad_px,
            "perimeter_quad_emu, rounded with the same scale_fx the node was \
             built with, must reproduce quad_px exactly: emu = {quad_emu:?}"
        );
        let distinct: std::collections::BTreeSet<_> = quad_emu.iter().collect();
        assert_eq!(
            distinct.len(),
            4,
            "sanity: this fixture's four corners really are all distinct, so a \
             transposed ordering could not have passed above: {quad_emu:?}"
        );
    }
}
