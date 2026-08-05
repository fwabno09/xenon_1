//! DX-A1's sibling detector: **off-slide** (spec06.tex class registry
//! table row: "resolved rect ∩ slide rect ≠ resolved rect" -> error,
//! hint `move_shape`).
//!
//! **Real input, no invented plumbing**: this consumes
//! [`xenon_layout::geometry::ResolvedRect`] as-is -- the actual SPEC-04
//! geometry-resolution output that already exists and already ships
//! (`resolve_shape_rects`, real end-to-end tested against
//! `corpus/00_smoke/ascii-text.pptx` in `xenon-core`'s own
//! `render_e2e.rs`). Slide dimensions are a plain `(i64, i64)` parameter
//! rather than a `xenon-core`-owned lookup, because the ARCH-REQ-1 edge
//! set (`crates/xenon-core/tests/layer_check.rs`) only allows
//! `xenon-verify -> xenon-model, xenon-layout, xenon-raster` -- the
//! future caller (`xenon-core`, which *can* see both `xenon-verify` and
//! its own `presentation::slide_size_emu`) is expected to pass the real
//! resolved `p:sldSz` through, not this crate to fabricate or reach for
//! it itself.
//!
//! **Known, documented limitation**: the edge-case table's own "Rotated
//! shape off-slide test" row requires testing the shape's *rotated*
//! bounding box. `ResolvedRect` is pre-rotation
//! (`xenon_layout::geometry`'s own module doc comment: "a rotated
//! shape's resolved rect here is its *pre-rotation* axis-aligned box").
//! This detector inherits that scope boundary honestly rather than
//! silently claiming rotation coverage it cannot have -- a follow-up once
//! geometry resolution grows a rotated-AABB output.
use xenon_layout::geometry::ResolvedRect;

use crate::diagnostic::{Diagnostic, DiagnosticClass, GeometryEmu, Hint, HintAction, Severity};
use crate::json::JsonValue;

/// DX-REQ-18's own worked margin ("a 91,440 EMU (0.1'') margin").
pub const MOVE_SHAPE_MARGIN_EMU: i64 = 91_440;

/// The corrected position for one axis, or `None` if no translation can
/// make this axis fit at all (`extent` alone exceeds `slide_extent`).
///
/// When `extent` fits the slide but not with a full margin on *both*
/// sides, the margin is relaxed rather than declared impossible (a
/// shape 99% as wide as the slide is still movable, just not with a
/// tenth of an inch to spare on each side) -- flush-to-edge placement is
/// still a real, mechanically-correct fix in that case.
fn fixed_axis_position(pos: i64, extent: i64, slide_extent: i64, margin: i64) -> Option<i64> {
    if extent > slide_extent {
        return None;
    }
    let (lo, hi) = if extent <= slide_extent - 2 * margin {
        (margin, slide_extent - margin - extent)
    } else {
        (0, slide_extent - extent)
    };
    Some(pos.clamp(lo, hi))
}

fn move_shape_hint(rect: &ResolvedRect, slide_cx: i64, slide_cy: i64) -> Hint {
    let fixed_x = fixed_axis_position(rect.off_x, rect.ext_cx, slide_cx, MOVE_SHAPE_MARGIN_EMU);
    let fixed_y = fixed_axis_position(rect.off_y, rect.ext_cy, slide_cy, MOVE_SHAPE_MARGIN_EMU);
    match (fixed_x, fixed_y) {
        (Some(fx), Some(fy)) => Hint {
            action: HintAction::MoveShape,
            params: vec![
                ("dx".to_string(), JsonValue::Int(fx - rect.off_x)),
                ("dy".to_string(), JsonValue::Int(fy - rect.off_y)),
            ],
        },
        // DX-REQ-18: "A hint whose application would create a new
        // error-severity diagnostic ... must instead be downgraded to
        // `none` with detail `no_safe_hint`". DX-REQ-18's own wording
        // covers a different trigger (fixing one violation creating
        // another); this extends the identical principle to "no
        // translation clears *this* violation at all" -- a hint this
        // engine cannot make true is not a hint, by the same "never
        // assert an action the consumer can't mechanically trust" rule.
        _ => Hint {
            action: HintAction::None,
            params: vec![("reason".to_string(), JsonValue::str("no_safe_hint"))],
        },
    }
}

/// DX-A1-sibling off-slide detector: emits one error diagnostic per shape
/// whose resolved rect is not fully contained in `[0, slide_cx] x
/// [0, slide_cy]` (strict containment -- a shape flush against an edge,
/// `off + ext == slide_extent`, is *not* off-slide, matching the
/// registry rule's own set semantics: `rect ∩ slide == rect`).
#[must_use]
pub fn detect_off_slide(
    shapes: &[ResolvedRect],
    slide_cx: i64,
    slide_cy: i64,
    slide: u32,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for rect in shapes {
        let contained = rect.off_x >= 0
            && rect.off_y >= 0
            && rect.off_x + rect.ext_cx <= slide_cx
            && rect.off_y + rect.ext_cy <= slide_cy;
        if contained {
            continue;
        }
        let geometry = GeometryEmu {
            x: rect.off_x,
            y: rect.off_y,
            cx: rect.ext_cx,
            cy: rect.ext_cy,
        };
        let hint = move_shape_hint(rect, slide_cx, slide_cy);
        out.push(
            Diagnostic::new(
                DiagnosticClass::OffSlide,
                Severity::Error,
                slide,
                rect.id,
                Some(geometry),
                "shape extends beyond slide bounds",
            )
            .with_hint(hint),
        );
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_layout::geometry::ObjectId;

    const SLIDE_CX: i64 = 12_192_000; // 16:9 default, matches corpus/00_smoke
    const SLIDE_CY: i64 = 6_858_000;

    fn rect(key: &str, off_x: i64, off_y: i64, ext_cx: i64, ext_cy: i64) -> ResolvedRect {
        ResolvedRect {
            id: ObjectId::from_key(key),
            off_x,
            off_y,
            ext_cx,
            ext_cy,
        }
    }

    #[test]
    fn shape_fully_inside_the_slide_emits_nothing() {
        let shapes = [rect("a", 914_400, 914_400, 6_096_000, 1_143_000)];
        let out = detect_off_slide(&shapes, SLIDE_CX, SLIDE_CY, 1);
        assert!(out.is_empty(), "on-slide shape must emit no diagnostic");
    }

    #[test]
    fn shape_flush_against_the_edge_is_not_off_slide_strict_containment() {
        // off + ext == slide extent exactly on every edge -- the registry
        // rule is `rect ∩ slide == rect`, a closed-set containment, not a
        // strict interior test.
        let shapes = [rect("a", 0, 0, SLIDE_CX, SLIDE_CY)];
        let out = detect_off_slide(&shapes, SLIDE_CX, SLIDE_CY, 1);
        assert!(out.is_empty());
    }

    #[test]
    fn shape_extending_past_the_right_edge_emits_one_error_with_geometry() {
        let shapes = [rect("a", 11_430_000, 1_828_800, 2_743_200, 1_828_800)];
        let out = detect_off_slide(&shapes, SLIDE_CX, SLIDE_CY, 2);
        assert_eq!(out.len(), 1);
        let d = &out[0];
        assert_eq!(d.class, DiagnosticClass::OffSlide);
        assert_eq!(d.severity, Severity::Error);
        assert_eq!(d.slide, 2);
        assert_eq!(d.object_id, ObjectId::from_key("a"));
        assert_eq!(
            d.geometry,
            Some(GeometryEmu {
                x: 11_430_000,
                y: 1_828_800,
                cx: 2_743_200,
                cy: 1_828_800
            })
        );
        assert_eq!(d.message, "shape extends beyond slide bounds");
    }

    #[test]
    fn negative_offset_off_slide_top_left_gets_a_move_shape_hint_with_positive_deltas() {
        let shapes = [rect("a", -500_000, -200_000, 1_000_000, 1_000_000)];
        let out = detect_off_slide(&shapes, SLIDE_CX, SLIDE_CY, 0);
        assert_eq!(out.len(), 1);
        let hint = out[0].hint.as_ref().expect("hint present");
        assert_eq!(hint.action, HintAction::MoveShape);
        let dx = hint
            .params
            .iter()
            .find(|(k, _)| k == "dx")
            .map(|(_, v)| v.clone());
        let dy = hint
            .params
            .iter()
            .find(|(k, _)| k == "dy")
            .map(|(_, v)| v.clone());
        assert_eq!(dx, Some(JsonValue::Int(500_000 + MOVE_SHAPE_MARGIN_EMU)));
        assert_eq!(dy, Some(JsonValue::Int(200_000 + MOVE_SHAPE_MARGIN_EMU)));
    }

    #[test]
    fn applying_the_move_shape_hint_actually_clears_the_violation_round_trip() {
        // The DX-REQ-18 "actionable, not just plausible" bar, made
        // concrete: apply the emitted dx/dy and re-run the detector --
        // this is also the render-verify loop's own convergence shape
        // (generate -> verify -> apply hints -> re-verify) at its
        // smallest possible scale, and doubles as the "overwriting an
        // already-flagged state" proof: the same shape id goes from
        // flagged to clean across two detector runs.
        let original = rect("a", -500_000, 3_000_000, 1_000_000, 1_000_000);
        let first_pass = detect_off_slide(&[original], SLIDE_CX, SLIDE_CY, 0);
        assert_eq!(first_pass.len(), 1);
        let hint = first_pass[0].hint.as_ref().expect("hint present");
        assert_eq!(hint.action, HintAction::MoveShape);
        let get = |k: &str| -> i64 {
            match hint.params.iter().find(|(pk, _)| pk == k).map(|(_, v)| v) {
                Some(JsonValue::Int(n)) => *n,
                other => panic!("expected integer param {k}, got {other:?}"),
            }
        };
        let (dx, dy) = (get("dx"), get("dy"));

        let fixed = ResolvedRect {
            off_x: original.off_x + dx,
            off_y: original.off_y + dy,
            ..original
        };
        let second_pass = detect_off_slide(&[fixed], SLIDE_CX, SLIDE_CY, 0);
        assert!(
            second_pass.is_empty(),
            "applying the hint's own dx/dy must clear the violation: fixed rect {fixed:?} \
             still flagged as {second_pass:?}"
        );
    }

    #[test]
    fn shape_wider_than_the_slide_gets_no_safe_hint_not_a_fabricated_one() {
        let shapes = [rect("a", -100_000, 0, SLIDE_CX + 1_000_000, 500_000)];
        let out = detect_off_slide(&shapes, SLIDE_CX, SLIDE_CY, 0);
        assert_eq!(out.len(), 1);
        let hint = out[0].hint.as_ref().expect("hint present");
        assert_eq!(hint.action, HintAction::None);
        assert_eq!(
            hint.params,
            vec![("reason".to_string(), JsonValue::str("no_safe_hint"))]
        );
    }

    #[test]
    fn multiple_off_slide_shapes_each_get_their_own_diagnostic_order_independent_of_detection_order(
    ) {
        let shapes = [rect("z", -1, 0, 100, 100), rect("a", -1, 0, 100, 100)];
        let out = detect_off_slide(&shapes, SLIDE_CX, SLIDE_CY, 0);
        assert_eq!(out.len(), 2, "both off-slide shapes must be reported");
        // Detector itself does not sort (Report::set_diagnostics does) --
        // this only pins that neither shape is silently dropped.
        let ids: std::collections::BTreeSet<_> = out.iter().map(|d| d.object_id).collect();
        assert_eq!(
            ids,
            [ObjectId::from_key("z"), ObjectId::from_key("a")]
                .into_iter()
                .collect()
        );
    }
}
