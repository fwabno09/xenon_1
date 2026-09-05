//! DX-A4's detector: **reading-order** (spec06.tex class registry table
//! row, quoted verbatim: "z/attachment order contradicts the derived
//! order (DX-REQ-10, procedural v1.7): candidate order = placeholder-role
//! order (title, then body by idx, then others); spatial order = band
//! sort --- bands seeded top-to-bottom, a shape joins the current band if
//! vertical overlap $\geq$ 50% of the smaller height; within a band sort
//! by leading edge in paragraph direction (min-x LTR, descending max-x
//! RTL)" -> **info**, hint `reorder_z`).
//!
//! **Real input, no invented plumbing**: like [`crate::off_slide`], this
//! consumes [`xenon_layout::geometry::ResolvedRect`] as-is -- the actual
//! SPEC-04 geometry-resolution output that already ships and is already
//! end-to-end tested against real corpus `.pptx` bytes. The one extra
//! per-shape input, the paragraph direction flag, is a plain `bool` the
//! caller supplies from `a:pPr@rtl` (already typed as
//! `xenon_model::tree::ParaProps::rtl`) rather than something this crate
//! reaches for: `xenon-verify` has no `xenon-model` edge declared, the
//! same "the caller that already lifted the part passes the fact through"
//! posture `detect_off_slide`'s slide-size parameters follow.
//!
//! # Which derivation this implements, and why (a real spec conflict)
//!
//! spec06 describes the derived order **twice, differently**:
//!
//! - the class-registry row above names *two* orders -- a
//!   placeholder-role "candidate order" (title, then body by idx, then
//!   others) *and* a spatial band sort -- and DX-REQ-10's own one-line
//!   summary ("reading-order derivation: placeholder-role order then
//!   spatial order") reads as a composition of the two;
//! - DX-A4's reference pseudocode (spec06.tex "Remaining detector
//!   pseudocode") derives the order with the **band sort alone**, over
//!   `text_bearing_shapes(slide)`, with no placeholder-role tier
//!   anywhere in it.
//!
//! This module implements DX-A4's band-sort-only derivation. The
//! deciding evidence is not a preference between two prose readings but
//! the *report schema itself*: Appendix E's normative per-class detail
//! dictionary types this class's `derivation` field as "required;
//! currently only `band_sort_50pct` --- versioned so a future derivation
//! change is visible per record". The wire format has exactly one legal
//! derivation tag, and it names the band sort. A role-tier-composed order
//! would be a *different* derivation that the 0.1 schema has no value to
//! record it with, so emitting one would either mislabel itself
//! `band_sort_50pct` or invent an unversioned enum member. Composing the
//! placeholder-role tier in is therefore left for the schema-minor event
//! that adds its own `derivation` tag -- named here, not silently
//! skipped.
//!
//! **Second, smaller ambiguity, resolved and disclosed**: "a shape joins
//! the current band if vertical overlap >= 50% of the smaller height"
//! does not say what "the current band"'s own vertical extent is once the
//! band holds more than one shape -- the union span of its members, or
//! its seed shape's span. This module uses the **union span** (the band
//! *is* its members, and DX-A4's `bands.last_overlapping_50pct_vertical`
//! tests the band, not a seed). The seed reading is the other defensible
//! one; the two differ only for bands whose members stagger downward, and
//! the choice is pinned by
//! `band_membership_is_tested_against_the_bands_union_span_not_its_seed`
//! below so a future change to it is a visible edit rather than a drift.
//!
//! **Scope boundary, stated rather than implied**: the "leading edge in
//! paragraph direction" rule is implemented for both directions (min-x
//! LTR, max-x descending RTL) from the caller-supplied `rtl` flag, but
//! this detector never itself inspects text -- deciding *which* shapes
//! are "text-bearing" (DX-A4's own `text_bearing_shapes(slide)`) is the
//! caller's filter, for the same layering reason the `rtl` flag is.

use xenon_layout::geometry::{ObjectId, ResolvedRect};

use crate::diagnostic::{Diagnostic, DiagnosticClass, GeometryEmu, Hint, HintAction, Severity};
use crate::json::JsonValue;

/// Appendix E's `derivation` tag for this class -- "required; currently
/// only `band_sort_50pct`". A constant rather than a literal at the emit
/// site so the "50pct" in the name and the [`BAND_OVERLAP_NUMERATOR`] /
/// [`BAND_OVERLAP_DENOMINATOR`] ratio the code actually applies cannot
/// drift apart silently.
pub const DERIVATION_TAG: &str = "band_sort_50pct";

/// The registry's own band-membership threshold, "vertical overlap >= 50%
/// of the smaller height", as an exact integer ratio -- no floating point
/// and no percentage rounding anywhere on this path (ARCH-REQ-18's
/// integer discipline; a `>= 50%` test done as `overlap * 100 / smaller`
/// would round a 49.6% overlap up to 50 and change the answer).
const BAND_OVERLAP_NUMERATOR: i64 = 1;
/// Denominator of the 50% band-membership threshold; see
/// [`BAND_OVERLAP_NUMERATOR`].
const BAND_OVERLAP_DENOMINATOR: i64 = 2;

/// One text-bearing shape as this detector sees it, in **attachment
/// order** (= z order: `ShapeTree::shapes` is already document order, and
/// `resolve_shape_rects` never reorders). The slice index *is* the
/// `attachment_index` Appendix E's detail dictionary requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadingOrderShape {
    /// The shape's resolved device-space rectangle (SPEC-04 output).
    pub rect: ResolvedRect,
    /// Paragraph direction for the "leading edge in paragraph direction"
    /// within-band sort: `false` = LTR (leading edge = min-x), `true` =
    /// RTL (leading edge = max-x, sorted descending). Sourced from
    /// `a:pPr@rtl` by the caller.
    pub rtl: bool,
}

/// The within-band sort key for one shape: "sort by leading edge in
/// paragraph direction (min-x LTR, descending max-x RTL), then stable
/// id".
///
/// Returned as a plain ascending `i64` for both directions by negating
/// the RTL case (`-max_x` ascending == `max_x` descending), so a single
/// `sort_by_key` expresses both rules without a direction branch inside
/// the comparator -- a comparator that is a pure function of one shape is
/// also what keeps the sort total and therefore deterministic.
fn leading_edge_key(shape: &ReadingOrderShape) -> i64 {
    if shape.rtl {
        // `saturating_neg` rather than `-`: an `i64::MIN` right edge is
        // unreachable from real EMU geometry, but a detector must not be
        // the place a hostile file finds an overflow panic.
        shape
            .rect
            .off_x
            .saturating_add(shape.rect.ext_cx)
            .saturating_neg()
    } else {
        shape.rect.off_x
    }
}

/// The vertical span `[top, bottom)` a shape occupies, normalized so a
/// negative extent (authorable, and lifted verbatim -- the model never
/// "corrects" an authored value) still yields `top <= bottom` instead of
/// an inverted span that would silently never overlap anything.
fn vertical_span(rect: &ResolvedRect) -> (i64, i64) {
    let a = rect.off_y;
    let b = rect.off_y.saturating_add(rect.ext_cy);
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Whether `rect` joins a band whose current union span is
/// `(band_top, band_bottom)`: "vertical overlap >= 50% of the smaller
/// height".
///
/// Zero-height participants: a shape with `ext_cy == 0` (a real, authored
/// possibility -- a degenerate or line-like shape) makes "the smaller
/// height" zero, and `overlap >= 0` is then trivially true for any
/// touching span. That is the arithmetically correct reading of the rule
/// as written and is kept rather than special-cased, but only when the
/// spans genuinely touch (`overlap >= 0` is reached only after the
/// clamped intersection is computed), so a zero-height shape does not
/// join a band it is nowhere near.
fn joins_band(rect: &ResolvedRect, band_top: i64, band_bottom: i64) -> bool {
    let (top, bottom) = vertical_span(rect);
    let overlap = bottom.min(band_bottom).saturating_sub(top.max(band_top));
    if overlap < 0 {
        return false;
    }
    let smaller_height = (bottom.saturating_sub(top)).min(band_bottom.saturating_sub(band_top));
    // overlap >= smaller_height * 1/2, cross-multiplied to stay integer.
    overlap.saturating_mul(BAND_OVERLAP_DENOMINATOR)
        >= smaller_height.saturating_mul(BAND_OVERLAP_NUMERATOR)
}

/// DX-A4's `derived_order(slide)`: band-sort `shapes` (which arrive in
/// attachment order) and return the derived reading order as indices back
/// into `shapes`.
///
/// Follows the pseudocode step for step: boxes sorted by top edge then
/// stable id; each box joins the current band or seeds a new one; each
/// band sorted by leading edge in paragraph direction then stable id;
/// bands flattened.
#[must_use]
fn derived_order(shapes: &[ReadingOrderShape]) -> Vec<usize> {
    // "boxes.sorted_by(top_edge, then_stable_id)". `ObjectId` is the
    // stable id (DX-INV-2's own addressing unit); the attachment index is
    // appended as a final key so two shapes that share an ObjectId (the
    // duplicate-`cNvPr`-id case `ObjectId::derive_shape_dup` exists for,
    // which a caller may or may not have disambiguated) still sort
    // totally rather than in input-dependent order.
    let mut by_top: Vec<usize> = (0..shapes.len()).collect();
    by_top.sort_by_key(|&i| (vertical_span(&shapes[i].rect).0, shapes[i].rect.id, i));

    let mut bands: Vec<Vec<usize>> = Vec::new();
    let mut band_span: Option<(i64, i64)> = None;
    for i in by_top {
        let (top, bottom) = vertical_span(&shapes[i].rect);
        let joins = match band_span {
            Some((band_top, band_bottom)) => joins_band(&shapes[i].rect, band_top, band_bottom),
            None => false,
        };
        match (joins, bands.last_mut(), band_span) {
            (true, Some(band), Some((band_top, band_bottom))) => {
                band.push(i);
                band_span = Some((band_top.min(top), band_bottom.max(bottom)));
            }
            _ => {
                bands.push(vec![i]);
                band_span = Some((top, bottom));
            }
        }
    }

    let mut out = Vec::with_capacity(shapes.len());
    for mut band in bands {
        band.sort_by_key(|&i| (leading_edge_key(&shapes[i]), shapes[i].rect.id, i));
        out.extend(band);
    }
    out
}

/// The `reorder_z` hint for a shape whose attachment index diverges from
/// its derived index.
///
/// spec06's "Hint parameter dictionaries" types this action
/// `reorder_z: {above}` -- "ObjectId to place above". Applied to a
/// reading-order finding that means: re-attach this shape immediately
/// after (above, in z) whichever shape *precedes* it in the derived
/// order, which is the one re-attachment that puts it at its derived
/// index without needing the consumer to re-run the derivation.
///
/// **DX-REQ-18's no-safe-hint downgrade, the honest case here**: a shape
/// whose derived index is `0` has no derived predecessor, so `{above}`
/// cannot name the placement at all (there is no "bottom of the z stack"
/// spelling in the 0.1 param dictionary). Rather than emit `above` with a
/// fabricated or absent value -- which would fail DX-REQ-18's own bar
/// that params be "sufficient for mechanical application ... without
/// re-analysis" -- the hint downgrades to `none` with detail
/// `no_safe_hint`, the identical treatment (and identical reasoning)
/// [`crate::off_slide`] already applies to an off-slide shape no
/// translation can fix.
///
/// Appendix E is itself inconsistent about this class's hint and the
/// reading taken is recorded here: its older "One example per emitted
/// class" section shows `{"action":"reorder_z","params":{}}` -- an
/// *empty* param object, which DX-REQ-18 forbids outright -- while its
/// newer "Complete per-class diagnostic examples (v1.9)" record for
/// reading-order carries **no `hint` member at all**, and the
/// quick-reference card calls it "reorder advisory". The class registry
/// table, the one normative source of the class->hint mapping, says
/// `reorder_z`. This module emits `reorder_z` with a real, complete
/// `above` param (satisfying both the registry and DX-REQ-18) and falls
/// back to `none` only where `above` provably cannot be filled in.
fn reorder_z_hint(derived_predecessor: Option<ObjectId>) -> Hint {
    match derived_predecessor {
        Some(prev) => Hint {
            action: HintAction::ReorderZ,
            params: vec![("above".to_string(), JsonValue::str(prev.to_hex()))],
        },
        None => Hint {
            action: HintAction::None,
            params: vec![("reason".to_string(), JsonValue::str("no_safe_hint"))],
        },
    }
}

/// DX-A4 reading-order detector: emits one **info** diagnostic per shape
/// whose attachment index differs from its band-sort-derived index.
///
/// `shapes` arrive in attachment (= z, = document) order; `slide` is the
/// 1-based presentation-order slide number the report records.
///
/// **Severity is `info`, and here the spec does *not* contradict
/// itself** -- worth stating explicitly, because two of this crate's
/// other classes do: the class registry table's `Sev` column says
/// `info`, Appendix E's worked examples label both of their
/// reading-order records `"severity":"info"`, and Appendix E's own
/// "Severity policy rationale (per class)" independently argues the same
/// grade ("reading-order = info (assistive-order divergence is a review
/// prompt, not a verdict)"). All three agree, so no reading had to be
/// picked.
#[must_use]
pub fn detect_reading_order(shapes: &[ReadingOrderShape], slide: u32) -> Vec<Diagnostic> {
    let order = derived_order(shapes);
    let mut out = Vec::new();
    for (derived_index, &attachment_index) in order.iter().enumerate() {
        if derived_index == attachment_index {
            continue;
        }
        let shape = &shapes[attachment_index];
        let geometry = GeometryEmu {
            x: shape.rect.off_x,
            y: shape.rect.off_y,
            cx: shape.rect.ext_cx,
            cy: shape.rect.ext_cy,
        };
        let predecessor = derived_index
            .checked_sub(1)
            .and_then(|p| order.get(p))
            .map(|&i| shapes[i].rect.id);
        let detail = vec![
            (
                "attachment_index".to_string(),
                JsonValue::Int(i64::try_from(attachment_index).unwrap_or(i64::MAX)),
            ),
            (
                "derived_index".to_string(),
                JsonValue::Int(i64::try_from(derived_index).unwrap_or(i64::MAX)),
            ),
            ("derivation".to_string(), JsonValue::str(DERIVATION_TAG)),
        ];
        out.push(
            Diagnostic::new(
                DiagnosticClass::ReadingOrder,
                Severity::Info,
                slide,
                shape.rect.id,
                Some(geometry),
                "attachment order diverges from derived reading order",
            )
            .with_detail(detail)
            .with_hint(reorder_z_hint(predecessor)),
        );
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn shape(key: &str, x: i64, y: i64, cx: i64, cy: i64) -> ReadingOrderShape {
        ReadingOrderShape {
            rect: ResolvedRect {
                id: ObjectId::from_key(key),
                off_x: x,
                off_y: y,
                ext_cx: cx,
                ext_cy: cy,
                rot_60kdeg: 0,
            },
            rtl: false,
        }
    }

    fn rtl(mut s: ReadingOrderShape) -> ReadingOrderShape {
        s.rtl = true;
        s
    }

    fn detail_int(d: &Diagnostic, key: &str) -> i64 {
        match d
            .detail
            .as_ref()
            .and_then(|v| v.iter().find(|(k, _)| k == key))
            .map(|(_, v)| v)
        {
            Some(JsonValue::Int(n)) => *n,
            other => panic!("expected integer detail {key}, got {other:?}"),
        }
    }

    #[test]
    fn attachment_order_already_equal_to_the_derived_order_emits_nothing() {
        // Two stacked bands, attached top-to-bottom: nothing diverges.
        let shapes = [
            shape("a", 914_400, 500_000, 3_000_000, 800_000),
            shape("b", 914_400, 3_000_000, 3_000_000, 800_000),
        ];
        let out = detect_reading_order(&shapes, 1);
        assert!(out.is_empty(), "clean order must emit nothing: {out:?}");
    }

    #[test]
    fn two_shapes_attached_bottom_first_both_diverge_at_info_severity() {
        let shapes = [
            shape("low", 914_400, 3_000_000, 3_000_000, 800_000),
            shape("high", 914_400, 500_000, 3_000_000, 800_000),
        ];
        let out = detect_reading_order(&shapes, 4);
        assert_eq!(out.len(), 2, "both shapes diverge: {out:?}");
        for d in &out {
            assert_eq!(d.class, DiagnosticClass::ReadingOrder);
            assert_eq!(d.severity, Severity::Info);
            assert_eq!(d.slide, 4);
            assert_eq!(
                d.message,
                "attachment order diverges from derived reading order"
            );
        }
        // "high" is attached second (index 1) but derives first (index 0).
        let high = out
            .iter()
            .find(|d| d.object_id == ObjectId::from_key("high"))
            .expect("a diagnostic for the top shape");
        assert_eq!(detail_int(high, "attachment_index"), 1);
        assert_eq!(detail_int(high, "derived_index"), 0);
        assert_eq!(
            high.detail
                .as_ref()
                .and_then(|v| v.iter().find(|(k, _)| k == "derivation"))
                .map(|(_, v)| v.clone()),
            Some(JsonValue::str(DERIVATION_TAG))
        );
        // Derived-first => no derived predecessor => DX-REQ-18 downgrade.
        let hint = high.hint.as_ref().expect("hint present");
        assert_eq!(hint.action, HintAction::None);
        assert_eq!(
            hint.params,
            vec![("reason".to_string(), JsonValue::str("no_safe_hint"))]
        );
    }

    #[test]
    fn shapes_in_one_band_sort_left_to_right_not_by_top_edge() {
        // Two side-by-side boxes with a 100% vertical overlap: one band,
        // so the *horizontal* leading edge decides, not the (identical)
        // top edge. Attached right-then-left => the left one diverges.
        let shapes = [
            shape("right", 6_000_000, 1_000_000, 2_000_000, 1_000_000),
            shape("left", 1_000_000, 1_000_000, 2_000_000, 1_000_000),
        ];
        let out = detect_reading_order(&shapes, 1);
        assert_eq!(out.len(), 2, "{out:?}");
        let left = out
            .iter()
            .find(|d| d.object_id == ObjectId::from_key("left"))
            .expect("diagnostic for the left box");
        assert_eq!(detail_int(left, "attachment_index"), 1);
        assert_eq!(detail_int(left, "derived_index"), 0);
    }

    #[test]
    fn rtl_paragraph_direction_reverses_the_within_band_order() {
        // Identical geometry to the LTR test above, but both shapes carry
        // `a:pPr@rtl="1"`: the leading edge is now max-x descending, so
        // the RIGHT box derives first and the attachment order
        // (right, left) is already correct -- nothing diverges. This is
        // the rule's own "descending max-x RTL" clause, and it is the one
        // input that flips this fixture's verdict.
        let shapes = [
            rtl(shape("right", 6_000_000, 1_000_000, 2_000_000, 1_000_000)),
            rtl(shape("left", 1_000_000, 1_000_000, 2_000_000, 1_000_000)),
        ];
        let out = detect_reading_order(&shapes, 1);
        assert!(out.is_empty(), "RTL leading edge is max-x: {out:?}");
    }

    #[test]
    fn vertical_overlap_just_under_half_the_smaller_height_starts_a_new_band() {
        // Band seed: y in [0, 1_000_000). Candidate: y in [500_001,
        // 1_500_001) -- overlap 499_999, one EMU short of 50% of the
        // (equal) 1_000_000 heights. Two bands => the top-edge order
        // decides, so the left/right positions must NOT be consulted.
        let shapes = [
            shape("seed", 5_000_000, 0, 1_000_000, 1_000_000),
            shape("below", 100_000, 500_001, 1_000_000, 1_000_000),
        ];
        let out = detect_reading_order(&shapes, 1);
        assert!(
            out.is_empty(),
            "separate bands keep the top-to-bottom attachment order clean: {out:?}"
        );

        // One EMU more overlap and they share a band, where the far-left
        // "below" box now leads -- proving the 50% boundary is real and
        // is what flips the answer.
        let shapes = [
            shape("seed", 5_000_000, 0, 1_000_000, 1_000_000),
            shape("below", 100_000, 500_000, 1_000_000, 1_000_000),
        ];
        let out = detect_reading_order(&shapes, 1);
        assert_eq!(out.len(), 2, "exactly-50% overlap bands them: {out:?}");
    }

    #[test]
    fn band_membership_is_tested_against_the_bands_union_span_not_its_seed() {
        // Three boxes each 1_000_000 tall, stepping down by 500_000:
        //   A: [0, 1_000_000)   B: [500_000, 1_500_000)   C: [1_000_000, 2_000_000)
        // A and B share a band (overlap 500_000 = 50%). The band's union
        // span is then [0, 1_500_000). C overlaps that union by 500_000,
        // and the smaller height is C's own 1_000_000, so C joins too --
        // whereas against B *alone* (the seed reading) C would also join,
        // and against A alone (the true seed) it would not. This fixture
        // therefore pins the union reading specifically: C is banded with
        // A, so the within-band leading-edge sort applies to all three
        // and C's far-left x wins.
        let shapes = [
            shape("a", 9_000_000, 0, 1_000_000, 1_000_000),
            shape("b", 5_000_000, 500_000, 1_000_000, 1_000_000),
            shape("c", 1_000_000, 1_000_000, 1_000_000, 1_000_000),
        ];
        let order = derived_order(&shapes);
        assert_eq!(
            order,
            vec![2, 1, 0],
            "one band containing all three, sorted left to right"
        );
    }

    #[test]
    fn applying_the_reorder_z_hint_actually_clears_the_divergence_round_trip() {
        // DX-REQ-18's "actionable, not just plausible" bar made concrete,
        // the same round-trip shape `off_slide.rs` already proves for
        // `move_shape`: attachment order (c, a, b) against a derived
        // order (a, b, c). Applying c's own `above` param -- re-attach c
        // immediately above b -- must make the whole slide clean, without
        // the consumer re-deriving anything.
        let c = shape("c", 1_000_000, 5_000_000, 1_000_000, 500_000);
        let a = shape("a", 1_000_000, 1_000_000, 1_000_000, 500_000);
        let b = shape("b", 1_000_000, 3_000_000, 1_000_000, 500_000);
        let attached = [c, a, b];

        let first_pass = detect_reading_order(&attached, 1);
        assert_eq!(first_pass.len(), 3, "all three diverge: {first_pass:?}");

        let c_diag = first_pass
            .iter()
            .find(|d| d.object_id == ObjectId::from_key("c"))
            .expect("a diagnostic for c");
        let hint = c_diag.hint.as_ref().expect("hint present");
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
        assert_eq!(
            above,
            ObjectId::from_key("b").to_hex(),
            "c belongs immediately above b in the derived order"
        );

        // Apply it mechanically: remove c, re-insert immediately after
        // the shape named by `above`.
        let mut applied: Vec<ReadingOrderShape> = attached
            .iter()
            .copied()
            .filter(|s| s.rect.id != c.rect.id)
            .collect();
        let anchor = applied
            .iter()
            .position(|s| s.rect.id.to_hex() == above)
            .expect("the `above` param names a shape still on the slide");
        applied.insert(anchor + 1, c);

        let second_pass = detect_reading_order(&applied, 1);
        assert!(
            second_pass.is_empty(),
            "applying the hint's own `above` param must clear every divergence, got {second_pass:?}"
        );
    }

    #[test]
    fn a_single_shape_can_never_diverge() {
        let shapes = [shape("only", 4_000_000, 4_000_000, 1_000_000, 1_000_000)];
        assert!(detect_reading_order(&shapes, 1).is_empty());
        assert!(detect_reading_order(&[], 1).is_empty());
    }
}
