//! DX-A2's detector: **collision/occlusion**. The class registry table's
//! rule, quoted verbatim (spec06.tex "Diagnostic class registry
//! (normative; full)"):
//!
//! > DX-REQ-11 procedural predicate (amended v1.7): content-bearing
//! > shapes sorted by z; pair (upper *u*, lower *l*) with bbox
//! > intersection *A* >= max(0.02*area(l), 1 cm^2 = 1.296x10^11 EMU^2);
//! > emitted iff *u*'s effective fill is opaque, decided *without media
//! > decoding*: solid fill alpha 100%, or a picture whose *header*
//! > declares no transparency (JPEG always opaque; PNG opaque iff color
//! > type lacks alpha and no tRNS; GIF opaque iff no transparency flag);
//! > opacity is tri-state, and `unknown` (undecodable header) never
//! > asserts a collision --- it emits at *info* severity with
//! > `opacity:"unknown"` in the detail (App. K B.11). No alpha-channel
//! > rasterization in v0.1; precise occlusion is the registered upgrade.
//!
//! **Real input, no invented plumbing**: the geometry is
//! [`xenon_layout::geometry::ResolvedRect`], the same already-shipping
//! SPEC-04 output [`crate::off_slide`] consumes. The two facts this
//! crate cannot derive itself -- whether a shape is *content-bearing*,
//! and the *tri-state opacity* of its effective fill -- arrive as
//! caller-supplied per-shape values ([`CollisionShape`]), for the
//! ARCH-REQ-1 reason `detect_off_slide`'s slide-size parameters already
//! document: `xenon-verify` has no `xenon-model` edge, and the caller
//! (`xenon-core`) is the layer that already holds the lifted `p:spPr`
//! fill properties and the part's own text bodies.
//!
//! # Severity: a four-way spec self-contradiction, and the reading taken
//!
//! This class is the one Gaps.md flags as a severity trap, and it is
//! worse than a two-way disagreement. The sources:
//!
//! 1. the class registry table's own `Sev` **column**: `warning`, flat,
//!    no qualification;
//! 2. the **same table row's own prose** (quoted above): `unknown`
//!    opacity "emits at *info* severity";
//! 3. **DX-A2's reference pseudocode**: `known_opaque => warning (error
//!    if text fully occluded)`, `known_transparent => skip`, `unknown =>
//!    info`;
//! 4. **Appendix E's "Severity policy rationale (per class)"**:
//!    "collision = warning ... Severity is per-class fixed in 0.x ---
//!    per-record severity overrides were considered and rejected
//!    (registered decision)". Its worked example is likewise `warning`,
//!    with `opacity:"known_opaque"`.
//!
//! Source 4 forbids exactly what sources 2 and 3 require, and Appendix E
//! contradicts itself inside its own appendix: its normative per-class
//! detail dictionary types `opacity` as "required;
//! `"known_opaque"|"unknown"`", i.e. an `unknown`-opacity collision
//! record is a schema-legal record that must exist -- which under
//! source 4's flat rule could only be emitted at `warning`, asserting a
//! collision the detector explicitly does not know is real.
//!
//! **This module follows sources 2 + 3**: `known_opaque` -> `warning`,
//! `unknown` -> `info`, `known_transparent` -> no diagnostic. Why:
//! sources 2 and 3 agree with each other, are *specific to this class's
//! detection rule*, and one of them is the normative registry row itself
//! (not an appendix gloss on it) -- the same "more specific, more
//! normative material wins" precedent [`crate::diagnostic`]'s own module
//! doc comment already applies to this spec family's field-naming
//! contradictions. DX-REQ-8's own severity clause also sanctions grading
//! that varies "with recorded cause", and the `opacity` detail field
//! required on every record *is* that recorded cause, carried on the
//! wire where a consumer can branch on it.
//!
//! **What this module refuses to implement, and why**: DX-A2's
//! parenthetical escalation `known_opaque => warning (error if text fully
//! occluded)`. Deciding "text fully occluded" needs the laid-out text
//! block's own rect, which requires SPEC-04 vertical stacking + autofit
//! -- both listed as unimplemented in `xenon-layout`'s own crate doc
//! comment. Emitting `error` here would mean guessing that a shape's box
//! and its text block coincide. Source 4's registered decision against
//! per-record escalation independently points the same way, so the
//! escalation is omitted with both reasons recorded rather than
//! approximated.
//!
//! # The overlap floor: 2% or 25%? (a second, numeric contradiction)
//!
//! The registry rule says `A >= max(0.02*area(l), 1 cm^2)`. Appendix E's
//! detail dictionary for this class types `overlap_pct_of_lower` as
//! "required; integer **25--100**", and its severity rationale speaks of
//! "the **25%** floor and opacity gating". 2% and 25% are an order of
//! magnitude apart and cannot both be the threshold.
//!
//! **This module applies the registry's own 2% rule**, because the
//! registry table is the normative statement of the *detection rule*
//! (that is literally its column heading, "Deterministic detection rule
//! (input source)") while Appendix E's number appears only inside a
//! *field-range annotation* and a rationale aside. The visible
//! consequence is disclosed rather than hidden: a record emitted by this
//! detector may carry `overlap_pct_of_lower` below Appendix E's stated
//! 25 floor. A consumer validating against that annotation will see it;
//! that is the correct outcome for a genuine spec conflict, and it is
//! pinned by
//! `overlap_between_the_two_and_twentyfive_percent_floors_is_emitted`
//! below so re-grading to 25% is a deliberate, test-visible edit.

use xenon_layout::geometry::{ObjectId, ResolvedRect};

use crate::diagnostic::{Diagnostic, DiagnosticClass, GeometryEmu, Hint, HintAction, Severity};
use crate::json::JsonValue;

/// The registry's own absolute floor: "1 cm^2 = 1.296x10^11 EMU^2".
/// Spelled out from the definition rather than pasted as a magic number:
/// 1 cm = 360,000 EMU, so 1 cm^2 = 360,000^2 = 129,600,000,000, which is
/// exactly the 1.296x10^11 the spec writes -- pinned by
/// `the_one_square_centimetre_floor_is_the_spec_s_own_number` below.
pub const MIN_OVERLAP_EMU2: i128 = 360_000 * 360_000;

/// The registry's own relative floor, `0.02*area(l)`, as an exact
/// integer ratio (no floating point, no percentage rounding: a 1.999%
/// overlap must not be rounded up into a finding).
const RELATIVE_FLOOR_NUMERATOR: i128 = 2;
/// Denominator of the 2% relative overlap floor; see
/// [`RELATIVE_FLOOR_NUMERATOR`].
const RELATIVE_FLOOR_DENOMINATOR: i128 = 100;

/// DX-A2's `opacity_of(upper)` tri-state. The detector never computes
/// this itself (see this module's doc comment); it is the caller's
/// classification, carried through so the emitted record's own
/// `opacity` detail field is exactly what the caller decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opacity {
    /// "solid fill alpha 100%, or a picture whose header declares no
    /// transparency".
    KnownOpaque,
    /// Provably not opaque (`a:noFill`, or a solid fill whose alpha
    /// transform reduces it below 100%). DX-A2: `known_transparent =>
    /// skip`.
    KnownTransparent,
    /// Undecidable without work v0.1 forbids (media decoding) or without
    /// resolution this engine does not yet do. Never asserts a
    /// collision; emits at `info` with `opacity:"unknown"`.
    Unknown,
}

impl Opacity {
    /// The wire spelling, matching DX-A2's own pseudocode literals and
    /// Appendix E's `opacity` detail enum.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Opacity::KnownOpaque => "known_opaque",
            Opacity::KnownTransparent => "known_transparent",
            Opacity::Unknown => "unknown",
        }
    }
}

/// One shape as this detector sees it, in **z order** (index 0 =
/// bottom-most; `ShapeTree::shapes` is already document = z order and
/// `resolve_shape_rects` never reorders, so a caller passes its rects
/// through unchanged).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollisionShape {
    /// The shape's resolved device-space rectangle (SPEC-04 output).
    pub rect: ResolvedRect,
    /// Whether this shape carries content that *can* be occluded -- the
    /// registry's own "content-bearing shapes sorted by z" filter. Only
    /// content-bearing shapes are eligible to be the **lower** shape of
    /// a pair; a non-content-bearing shape can still be the occluder.
    pub content_bearing: bool,
    /// This shape's effective-fill opacity when it acts as the **upper**
    /// shape of a pair.
    pub opacity: Opacity,
}

/// `[left, right)` x `[top, bottom)` for a rect, normalized so a
/// negative authored extent still yields a non-inverted box (the model
/// preserves authored values verbatim and never "corrects" them, so the
/// detector must).
fn bounds(rect: &ResolvedRect) -> (i64, i64, i64, i64) {
    let (x0, x1) = {
        let a = rect.off_x;
        let b = rect.off_x.saturating_add(rect.ext_cx);
        if a <= b {
            (a, b)
        } else {
            (b, a)
        }
    };
    let (y0, y1) = {
        let a = rect.off_y;
        let b = rect.off_y.saturating_add(rect.ext_cy);
        if a <= b {
            (a, b)
        } else {
            (b, a)
        }
    };
    (x0, y0, x1, y1)
}

/// The bbox intersection area in EMU^2, as `i128` -- a full-slide
/// overlap is 12,192,000 x 6,858,000 = 8.36x10^13 EMU^2, which fits
/// `i64`, but the *product* form used by the cross-multiplied 2%
/// comparison below (`area * 100`) does not reliably, and Appendix E
/// already names `overlap_emu2` an "i128-as-string when above i64"
/// field. Doing the whole computation in `i128` keeps one width for the
/// whole path.
///
/// Returns `0` for a zero-area intersection, which the edge-case table
/// requires to be a non-finding: "Two shapes abutting (touching edges)
/// -> intersection area 0 => no collision".
fn intersection_area_emu2(lower: &ResolvedRect, upper: &ResolvedRect) -> i128 {
    let (lx0, ly0, lx1, ly1) = bounds(lower);
    let (ux0, uy0, ux1, uy1) = bounds(upper);
    let w = i128::from(lx1.min(ux1)) - i128::from(lx0.max(ux0));
    let h = i128::from(ly1.min(uy1)) - i128::from(ly0.max(uy0));
    if w <= 0 || h <= 0 {
        return 0;
    }
    w * h
}

fn area_emu2(rect: &ResolvedRect) -> i128 {
    let (x0, y0, x1, y1) = bounds(rect);
    (i128::from(x1) - i128::from(x0)) * (i128::from(y1) - i128::from(y0))
}

/// The registry's own threshold test, `A >= max(0.02*area(l), 1 cm^2)`,
/// cross-multiplied to stay in exact integers.
fn meets_overlap_floor(overlap_emu2: i128, lower_area_emu2: i128) -> bool {
    if overlap_emu2 < MIN_OVERLAP_EMU2 {
        return false;
    }
    overlap_emu2 * RELATIVE_FLOOR_DENOMINATOR >= lower_area_emu2 * RELATIVE_FLOOR_NUMERATOR
}

/// Appendix E's required `overlap_pct_of_lower`, an integer percentage.
/// Truncating division (not rounding): the field is a floor-style
/// "at least this much is covered" statement, and truncation is the only
/// direction that can never overstate the occlusion.
fn overlap_pct_of_lower(overlap_emu2: i128, lower_area_emu2: i128) -> i64 {
    if lower_area_emu2 <= 0 {
        return 0;
    }
    i64::try_from(overlap_emu2 * 100 / lower_area_emu2).unwrap_or(i64::MAX)
}

/// Appendix E's `overlap_emu2` field: "required; i128-as-string when
/// above i64 --- documented JSON convention for areas". Emitted as an
/// `Int` while it fits `i64` and as a decimal `Str` when it does not,
/// exactly as that sentence directs.
fn overlap_emu2_json(overlap_emu2: i128) -> JsonValue {
    match i64::try_from(overlap_emu2) {
        Ok(n) => JsonValue::Int(n),
        Err(_) => JsonValue::str(overlap_emu2.to_string()),
    }
}

/// The `reorder_z` hint for one collision pair.
///
/// spec06's "Hint parameter dictionaries" types the action
/// `reorder_z: {above}` -- "ObjectId to place above" -- and Appendix E's
/// own collision example fills `above` with the *occluder's* ObjectId
/// (the same value its `occluded_by` detail field carries). So the hint
/// says: re-attach the occluded shape above the shape that is occluding
/// it.
///
/// **DX-REQ-18's anti-oscillation downgrade, applied on its own terms**:
/// the REQ requires a hint whose application "would create a new
/// error-severity diagnostic of another class" to become `none` with
/// detail `no_safe_hint`, and states its purpose plainly -- "prevents
/// repair oscillation". Promoting an *opaque* lower shape above its
/// occluder does exactly what that clause exists to prevent: the pair
/// simply swaps roles and the identical finding is re-emitted against
/// the other shape, forever. So when the lower shape is itself
/// [`Opacity::KnownOpaque`] this module downgrades to `none` /
/// `no_safe_hint`. The literal wording ("another class", "error
/// severity") does not cover a same-class warning, so this is an
/// extension of the rule rather than a citation of it -- flagged as
/// such, the same way [`crate::off_slide`]'s own no-safe-hint case
/// documents its extension of the identical principle.
fn reorder_z_hint(occluder: ObjectId, lower_opacity: Opacity) -> Hint {
    if lower_opacity == Opacity::KnownOpaque {
        return Hint {
            action: HintAction::None,
            params: vec![("reason".to_string(), JsonValue::str("no_safe_hint"))],
        };
    }
    Hint {
        action: HintAction::ReorderZ,
        params: vec![("above".to_string(), JsonValue::str(occluder.to_hex()))],
    }
}

/// DX-A2 collision detector: one diagnostic per (lower, upper) pair
/// whose bbox intersection meets the registry's floor and whose upper
/// shape's fill is not provably transparent.
///
/// `shapes` arrive in z order (index 0 bottom-most); `slide` is the
/// 1-based presentation-order slide number.
///
/// **Complexity**: spec06's own performance section declares this
/// detector "O(n log n) (sweep-line for collisions) per slide". The pair
/// enumeration below is a real x-axis sweep -- shapes sorted by left
/// edge, an active list pruned by right edge -- so the sort dominates
/// and only genuinely x-overlapping pairs are ever compared. The
/// worst case is still quadratic in *output* (n shapes all mutually
/// overlapping produce n(n-1)/2 findings, which no algorithm can
/// enumerate faster than it can emit), which is the standard reading of
/// that contract and is stated here rather than left as a claim the code
/// does not support.
///
/// The active list is a `Vec` (ARCH-REQ-18 bans `HashMap`/`HashSet` on
/// output-affecting paths, and this is one).
#[must_use]
pub fn detect_collision(shapes: &[CollisionShape], slide: u32) -> Vec<Diagnostic> {
    // Sweep order: by left edge, then by a stable tiebreak so equal left
    // edges cannot make the sweep's own traversal input-order-dependent
    // (DX-INV-3: the report is a pure function of its inputs).
    let mut by_left: Vec<usize> = (0..shapes.len()).collect();
    by_left.sort_by_key(|&i| (bounds(&shapes[i].rect).0, shapes[i].rect.id, i));

    let mut out = Vec::new();
    // Indices into `shapes`, in sweep order, whose right edge has not
    // yet been passed.
    let mut active: Vec<usize> = Vec::new();
    for &i in &by_left {
        let (i_left, _, _, _) = bounds(&shapes[i].rect);
        active.retain(|&a| bounds(&shapes[a].rect).2 > i_left);
        for &a in &active {
            // z decides which of the pair is upper; the sweep order does
            // not. `a` and `i` are both indices into the original z-
            // ordered slice, so the comparison is just their order there.
            let (lower_idx, upper_idx) = if a < i { (a, i) } else { (i, a) };
            if let Some(d) = pair_diagnostic(shapes, lower_idx, upper_idx, slide) {
                out.push(d);
            }
        }
        active.push(i);
    }
    out
}

/// The per-pair predicate + record assembly, factored out so
/// [`detect_collision`]'s sweep stays readable and so the rule can be
/// unit-tested against a single pair without staging a sweep.
fn pair_diagnostic(
    shapes: &[CollisionShape],
    lower_idx: usize,
    upper_idx: usize,
    slide: u32,
) -> Option<Diagnostic> {
    let lower = shapes.get(lower_idx)?;
    let upper = shapes.get(upper_idx)?;
    // "content-bearing shapes sorted by z" -- only a shape with content
    // has anything to lose by being covered.
    if !lower.content_bearing {
        return None;
    }
    // DX-A2: `known_transparent => skip`.
    if upper.opacity == Opacity::KnownTransparent {
        return None;
    }
    let overlap = intersection_area_emu2(&lower.rect, &upper.rect);
    let lower_area = area_emu2(&lower.rect);
    if !meets_overlap_floor(overlap, lower_area) {
        return None;
    }
    let severity = match upper.opacity {
        Opacity::KnownOpaque => Severity::Warning,
        // See this module's doc comment: the registry row's own prose and
        // DX-A2 both put an undecidable occluder at `info`.
        Opacity::Unknown => Severity::Info,
        Opacity::KnownTransparent => return None,
    };
    let pct = overlap_pct_of_lower(overlap, lower_area);
    let geometry = GeometryEmu {
        x: lower.rect.off_x,
        y: lower.rect.off_y,
        cx: lower.rect.ext_cx,
        cy: lower.rect.ext_cy,
    };
    let detail = vec![
        (
            "occluded_by".to_string(),
            JsonValue::str(upper.rect.id.to_hex()),
        ),
        (
            "opacity".to_string(),
            JsonValue::str(upper.opacity.as_str()),
        ),
        ("overlap_emu2".to_string(), overlap_emu2_json(overlap)),
        ("overlap_pct_of_lower".to_string(), JsonValue::Int(pct)),
    ];
    let message = match upper.opacity {
        Opacity::KnownOpaque => {
            format!("shape is {pct}% occluded by an opaque shape above it")
        }
        _ => format!(
            "shape is {pct}% overlapped by a shape above it whose fill opacity could not be decided"
        ),
    };
    Some(
        Diagnostic::new(
            DiagnosticClass::Collision,
            severity,
            slide,
            lower.rect.id,
            Some(geometry),
            message,
        )
        .with_detail(detail)
        .with_hint(reorder_z_hint(upper.rect.id, lower.opacity)),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn sh(
        key: &str,
        x: i64,
        y: i64,
        cx: i64,
        cy: i64,
        content_bearing: bool,
        opacity: Opacity,
    ) -> CollisionShape {
        CollisionShape {
            rect: ResolvedRect {
                id: ObjectId::from_key(key),
                off_x: x,
                off_y: y,
                ext_cx: cx,
                ext_cy: cy,
                rot_60kdeg: 0,
            },
            content_bearing,
            opacity,
        }
    }

    /// A content-bearing, non-opaque lower shape (a text box with
    /// `a:noFill` -- the canonical occlusion victim).
    fn text_box(key: &str, x: i64, y: i64, cx: i64, cy: i64) -> CollisionShape {
        sh(key, x, y, cx, cy, true, Opacity::KnownTransparent)
    }

    fn detail_of(d: &Diagnostic, key: &str) -> JsonValue {
        d.detail
            .as_ref()
            .and_then(|v| v.iter().find(|(k, _)| k == key))
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| panic!("detail {key} missing from {d:?}"))
    }

    #[test]
    fn the_one_square_centimetre_floor_is_the_spec_s_own_number() {
        // The registry writes it as "1 cm^2 = 1.296x10^11 EMU^2".
        assert_eq!(MIN_OVERLAP_EMU2, 129_600_000_000);
    }

    #[test]
    fn abutting_shapes_share_no_area_and_never_collide() {
        // spec06 edge-case table: "Two shapes abutting (touching edges)
        // -> intersection area 0 => no collision".
        //
        // The two shapes touch along a *horizontal* edge (identical x
        // spans, upper's top == lower's bottom) rather than a vertical
        // one, on purpose: a vertical touch is also rejected by the
        // x-sweep's own strict `right > left` active-list pruning, so it
        // would pass even with the area predicate broken and would prove
        // nothing about this rule. Sharing the full x span forces the
        // pair into the same sweep window, leaving the zero-area
        // intersection as the only thing that can reject it.
        let shapes = [
            text_box("lower", 0, 0, 3_000_000, 3_000_000),
            sh(
                "upper",
                0,
                3_000_000,
                3_000_000,
                3_000_000,
                false,
                Opacity::KnownOpaque,
            ),
        ];
        let out = detect_collision(&shapes, 1);
        assert!(out.is_empty(), "edge-touching is not a collision: {out:?}");

        // The vertical-touch arrangement must be silent too; it just is
        // not what makes this test load-bearing.
        let shapes = [
            text_box("lower", 0, 0, 3_000_000, 3_000_000),
            sh(
                "upper",
                3_000_000,
                0,
                3_000_000,
                3_000_000,
                false,
                Opacity::KnownOpaque,
            ),
        ];
        assert!(detect_collision(&shapes, 1).is_empty());
    }

    #[test]
    fn an_opaque_shape_over_a_text_box_is_a_warning_with_the_appendix_e_detail_set() {
        // Lower: 4,000,000 x 2,000,000 EMU. Upper covers exactly half of
        // it: overlap 2,000,000 x 2,000,000 = 4x10^12 EMU^2, 50%.
        let shapes = [
            text_box("lower", 1_000_000, 1_000_000, 4_000_000, 2_000_000),
            sh(
                "upper",
                3_000_000,
                1_000_000,
                2_000_000,
                2_000_000,
                false,
                Opacity::KnownOpaque,
            ),
        ];
        let out = detect_collision(&shapes, 2);
        assert_eq!(out.len(), 1, "{out:?}");
        let d = &out[0];
        assert_eq!(d.class, DiagnosticClass::Collision);
        assert_eq!(d.severity, Severity::Warning);
        assert_eq!(d.slide, 2);
        assert_eq!(d.object_id, ObjectId::from_key("lower"));
        assert_eq!(
            detail_of(d, "occluded_by"),
            JsonValue::str(ObjectId::from_key("upper").to_hex())
        );
        assert_eq!(detail_of(d, "opacity"), JsonValue::str("known_opaque"));
        assert_eq!(
            detail_of(d, "overlap_emu2"),
            JsonValue::Int(4_000_000_000_000)
        );
        assert_eq!(detail_of(d, "overlap_pct_of_lower"), JsonValue::Int(50));
        assert_eq!(
            d.message,
            "shape is 50% occluded by an opaque shape above it"
        );
    }

    #[test]
    fn a_transparent_occluder_is_skipped_entirely() {
        // DX-A2: `known_transparent => skip`. Identical geometry to the
        // warning test above; only the upper shape's opacity changes.
        let shapes = [
            text_box("lower", 1_000_000, 1_000_000, 4_000_000, 2_000_000),
            sh(
                "upper",
                3_000_000,
                1_000_000,
                2_000_000,
                2_000_000,
                false,
                Opacity::KnownTransparent,
            ),
        ];
        assert!(detect_collision(&shapes, 1).is_empty());
    }

    #[test]
    fn an_undecidable_occluder_emits_info_never_warning() {
        // The registry row's own carve-out: `unknown` "never asserts a
        // collision -- it emits at info severity with opacity:"unknown"
        // in the detail". Same geometry again, so severity is the ONLY
        // thing the opacity input changes.
        let shapes = [
            text_box("lower", 1_000_000, 1_000_000, 4_000_000, 2_000_000),
            sh(
                "upper",
                3_000_000,
                1_000_000,
                2_000_000,
                2_000_000,
                false,
                Opacity::Unknown,
            ),
        ];
        let out = detect_collision(&shapes, 1);
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(out[0].severity, Severity::Info);
        assert_eq!(detail_of(&out[0], "opacity"), JsonValue::str("unknown"));
    }

    #[test]
    fn a_non_content_bearing_lower_shape_is_not_a_victim() {
        // "content-bearing shapes sorted by z" -- an empty decorative
        // rectangle under an opaque one loses nothing.
        let shapes = [
            sh(
                "lower",
                1_000_000,
                1_000_000,
                4_000_000,
                2_000_000,
                false,
                Opacity::KnownTransparent,
            ),
            sh(
                "upper",
                3_000_000,
                1_000_000,
                2_000_000,
                2_000_000,
                false,
                Opacity::KnownOpaque,
            ),
        ];
        assert!(detect_collision(&shapes, 1).is_empty());
    }

    #[test]
    fn z_order_decides_the_pair_direction_not_the_sweep_order() {
        // The occluder is attached FIRST (bottom of the z stack) and the
        // text box second, so nothing is occluded -- even though the
        // sweep visits the occluder first because its left edge is
        // smaller. Sabotaging `detect_collision`'s `if a < i` z test into
        // an unconditional `(a, i)` makes this fixture emit.
        let shapes = [
            sh(
                "opaque_below",
                0,
                1_000_000,
                4_000_000,
                2_000_000,
                false,
                Opacity::KnownOpaque,
            ),
            text_box("text_above", 1_000_000, 1_000_000, 4_000_000, 2_000_000),
        ];
        assert!(detect_collision(&shapes, 1).is_empty());
    }

    #[test]
    fn an_overlap_under_one_square_centimetre_is_below_the_absolute_floor() {
        // Lower is deliberately tiny (600,000 x 600,000 = 3.6x10^11
        // EMU^2) so that a 100%-of-lower overlap would clear the 2%
        // relative floor easily; the absolute 1 cm^2 floor is what must
        // reject this pair. Overlap: 300,000 x 300,000 = 9x10^10 EMU^2,
        // under 1.296x10^11.
        let shapes = [
            text_box("lower", 0, 0, 600_000, 600_000),
            sh(
                "upper",
                300_000,
                300_000,
                600_000,
                600_000,
                false,
                Opacity::KnownOpaque,
            ),
        ];
        assert!(detect_collision(&shapes, 1).is_empty());

        // 360,000 x 360,000 = exactly 1 cm^2 clears it (">=").
        let shapes = [
            text_box("lower", 0, 0, 600_000, 600_000),
            sh(
                "upper",
                240_000,
                240_000,
                600_000,
                600_000,
                false,
                Opacity::KnownOpaque,
            ),
        ];
        assert_eq!(
            detect_collision(&shapes, 1).len(),
            1,
            "exactly 1 cm^2 meets the >= floor"
        );
    }

    #[test]
    fn an_overlap_under_two_percent_of_the_lower_shape_is_below_the_relative_floor() {
        // Lower: 10,000,000 x 5,000,000 = 5x10^13 EMU^2. 2% of that is
        // 1x10^12 EMU^2, far above the 1 cm^2 absolute floor, so the
        // RELATIVE floor is the binding one here.
        // Overlap 1,000,000 x 999,000 = 9.99x10^11 < 1x10^12.
        let shapes = [
            text_box("lower", 0, 0, 10_000_000, 5_000_000),
            sh(
                "upper",
                9_000_000,
                0,
                1_000_000,
                999_000,
                false,
                Opacity::KnownOpaque,
            ),
        ];
        assert!(detect_collision(&shapes, 1).is_empty());

        // One more EMU of height crosses exactly 2%.
        let shapes = [
            text_box("lower", 0, 0, 10_000_000, 5_000_000),
            sh(
                "upper",
                9_000_000,
                0,
                1_000_000,
                1_000_000,
                false,
                Opacity::KnownOpaque,
            ),
        ];
        assert_eq!(detect_collision(&shapes, 1).len(), 1);
    }

    #[test]
    fn overlap_between_the_two_and_twentyfive_percent_floors_is_emitted() {
        // The registry's 2% rule vs Appendix E's "integer 25--100" field
        // range (see this module's doc comment). This fixture sits
        // squarely between them: overlap 1,000,000 x 1,000,000 = 1x10^12
        // EMU^2 against a 10,000,000 x 5,000,000 lower shape = exactly
        // 2%. Under the registry rule it is a finding carrying
        // `overlap_pct_of_lower: 2`; under Appendix E's annotation it
        // could not exist. Which side this workspace took is pinned
        // here, in a test, not only in prose.
        let shapes = [
            text_box("lower", 0, 0, 10_000_000, 5_000_000),
            sh(
                "upper",
                9_000_000,
                0,
                1_000_000,
                1_000_000,
                false,
                Opacity::KnownOpaque,
            ),
        ];
        let out = detect_collision(&shapes, 1);
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(
            detail_of(&out[0], "overlap_pct_of_lower"),
            JsonValue::Int(2)
        );
    }

    #[test]
    fn applying_the_reorder_z_hint_actually_clears_the_collision_round_trip() {
        // DX-REQ-18's actionability bar, the same round-trip shape
        // `off_slide.rs` proves for `move_shape`: apply the emitted
        // `above` param mechanically (re-attach the occluded shape
        // immediately above the shape it names) and re-run.
        let lower = text_box("lower", 1_000_000, 1_000_000, 4_000_000, 2_000_000);
        let upper = sh(
            "upper",
            3_000_000,
            1_000_000,
            2_000_000,
            2_000_000,
            false,
            Opacity::KnownOpaque,
        );
        let attached = [lower, upper];

        let first_pass = detect_collision(&attached, 1);
        assert_eq!(first_pass.len(), 1, "{first_pass:?}");
        let hint = first_pass[0].hint.as_ref().expect("hint present");
        assert_eq!(hint.action, HintAction::ReorderZ);
        let above = match hint
            .params
            .iter()
            .find(|(k, _)| k == "above")
            .map(|(_, v)| v)
        {
            Some(JsonValue::Str(s)) => s.clone(),
            other => panic!("expected a string `above` param, got {other:?}"),
        };
        assert_eq!(above, ObjectId::from_key("upper").to_hex());

        let mut applied: Vec<CollisionShape> = attached
            .iter()
            .copied()
            .filter(|s| s.rect.id != lower.rect.id)
            .collect();
        let anchor = applied
            .iter()
            .position(|s| s.rect.id.to_hex() == above)
            .expect("the `above` param names a shape still on the slide");
        applied.insert(anchor + 1, lower);

        let second_pass = detect_collision(&applied, 1);
        assert!(
            second_pass.is_empty(),
            "applying the hint must clear the collision, got {second_pass:?}"
        );
    }

    #[test]
    fn an_opaque_victim_gets_no_safe_hint_instead_of_an_oscillating_one() {
        // Both shapes opaque and content-bearing: promoting the lower one
        // above the upper one just re-emits the identical finding with
        // the roles swapped. DX-REQ-18's anti-oscillation clause (as
        // extended, see `reorder_z_hint`'s doc comment) requires `none` /
        // `no_safe_hint` here.
        let lower = sh(
            "lower",
            1_000_000,
            1_000_000,
            4_000_000,
            2_000_000,
            true,
            Opacity::KnownOpaque,
        );
        let upper = sh(
            "upper",
            3_000_000,
            1_000_000,
            2_000_000,
            2_000_000,
            true,
            Opacity::KnownOpaque,
        );
        let out = detect_collision(&[lower, upper], 1);
        assert_eq!(out.len(), 1, "{out:?}");
        let hint = out[0].hint.as_ref().expect("hint present");
        assert_eq!(hint.action, HintAction::None);
        assert_eq!(
            hint.params,
            vec![("reason".to_string(), JsonValue::str("no_safe_hint"))]
        );

        // And the oscillation the downgrade prevents is real: swapping
        // them by hand produces the mirror-image finding.
        let swapped = detect_collision(&[upper, lower], 1);
        assert_eq!(swapped.len(), 1);
        assert_eq!(swapped[0].object_id, ObjectId::from_key("upper"));
    }

    #[test]
    fn one_victim_under_two_occluders_gets_one_diagnostic_per_pair() {
        // "Same defect detected by two classes -> both emitted; no dedup"
        // is the edge table's rule across classes; within this class the
        // pair set is what the registry names, so two occluders are two
        // findings, each naming its own `occluded_by`.
        let shapes = [
            text_box("victim", 0, 0, 8_000_000, 4_000_000),
            sh(
                "up1",
                0,
                0,
                2_000_000,
                2_000_000,
                false,
                Opacity::KnownOpaque,
            ),
            sh(
                "up2",
                6_000_000,
                2_000_000,
                2_000_000,
                2_000_000,
                false,
                Opacity::KnownOpaque,
            ),
        ];
        let out = detect_collision(&shapes, 1);
        assert_eq!(out.len(), 2, "{out:?}");
        let occluders: std::collections::BTreeSet<String> = out
            .iter()
            .map(|d| match detail_of(d, "occluded_by") {
                JsonValue::Str(s) => s,
                other => panic!("occluded_by must be a string, got {other:?}"),
            })
            .collect();
        assert_eq!(
            occluders,
            [
                ObjectId::from_key("up1").to_hex(),
                ObjectId::from_key("up2").to_hex()
            ]
            .into_iter()
            .collect()
        );
    }

    #[test]
    fn the_sweep_finds_the_same_pairs_regardless_of_input_x_ordering() {
        // DX-INV-3 in miniature: the x-sweep is an implementation detail,
        // so a slide whose shapes are attached in a different *spatial*
        // arrangement but the same z relationship must still be found.
        // Here the occluder's left edge is to the LEFT of the victim's,
        // so the sweep encounters it first and the pair is only found if
        // the active-list comparison is symmetric.
        let shapes = [
            text_box("victim", 4_000_000, 0, 4_000_000, 3_000_000),
            sh(
                "occluder",
                0,
                0,
                6_000_000,
                3_000_000,
                false,
                Opacity::KnownOpaque,
            ),
        ];
        let out = detect_collision(&shapes, 1);
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(out[0].object_id, ObjectId::from_key("victim"));
    }
}
