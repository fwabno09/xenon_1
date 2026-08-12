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
}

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
        }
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
