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
//! **Rotation (spec06.tex edge-case table, verbatim): "Rotated shape
//! off-slide test & test uses the rotated bounding box & off-slide
//! rule".** That row is now honored. Every containment test below runs
//! against [`ResolvedRect::rotated_aabb`] -- the axis-aligned box the
//! shape actually occupies once its own `a:xfrm@rot` is applied about its
//! centre -- not against the authored, pre-rotation rect. This closes a
//! **false negative**, the failure mode SPEC-06's honesty posture exists
//! to prevent: rotating a box about its centre generally *grows* its
//! axis-aligned extent, so a shape whose authored rect sits inside the
//! slide can have rotated corners hanging off it, and until this change
//! that overflow was silently not reported.
//!
//! Three consequences worth stating plainly, because each is a behaviour
//! commitment and not an implementation detail:
//!
//! 1. **Unrotated shapes are bit-identical to before.**
//!    `rotated_aabb()` at `rot_60kdeg == 0` is an exact identity, not an
//!    approximation (that function's own doc comment carries the
//!    arithmetic; `xenon-layout`'s
//!    `zero_rotation_aabb_is_a_bit_exact_identity` pins it, and
//!    [`tests::unrotated_shapes_are_byte_identical_to_the_pre_rotation_detector`]
//!    pins it again at this detector's own boundary). The entire existing
//!    corpus therefore cannot move.
//! 2. **The reported `geometry` is the box that was tested.** For a
//!    rotated shape that is the rotated AABB, so the emitted diagnostic
//!    is self-consistent: a reader can check the reported rectangle
//!    against the slide box and see the overflow for themselves, instead
//!    of being shown an authored rect that looks perfectly on-slide next
//!    to a message saying it is not. (For unrotated shapes the two are
//!    the same numbers, per point 1, so no existing `diagnostic_id`
//!    -- DX-REQ-19's hash of class/object_id/quantized geometry -- moves.)
//! 3. **The `move_shape` hint is computed on the AABB too**, which is
//!    what makes it still true: `dx`/`dy` are pure translations, and
//!    translation commutes with rotation about the centre, so applying
//!    them to the shape's authored offset moves its rotated AABB by
//!    exactly the same delta. The round-trip test below re-verifies a
//!    *rotated* shape after applying its own hint.
//!
//! Still out of scope, and stated rather than implied: an **ancestor
//! group's** rotation is not composed in (`xenon_layout::geometry`
//! resolves the scale/translate half of the transform stack only, and
//! `ResolvedRect::rot_60kdeg` is the shape's own declared value).
//! `xenon_layout::scene::ResolvedShape::device_aabb` is the
//! full-composition path; wiring the verify pass onto it is a separate
//! ticket, not something this detector can fake.
//!
//! **Scope of the claim, so nobody reads more into it.** What is closed
//! is the off-slide row, because spec06.tex names it in the edge-case
//! table and nowhere else in this workspace tests a rect against the
//! slide box. Two sibling detectors read the same `ResolvedRect` and
//! would inherit the same rotation blindness -- [`crate::collision`]
//! (DX-REQ-11's own predicate says "bbox intersection") and
//! [`crate::reading_order`] (DX-REQ-10's band geometry). Neither is
//! changed here: spec06.tex carries no edge-case row extending the
//! rotated-bounding-box rule to them, and inventing one is not this
//! module's call. [`ResolvedRect::rotated_aabb`] is public and now sits
//! one call away if a registry-disciplined spec change ever asks for it.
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
///
/// For a shape carrying its own `a:xfrm@rot`, the rect tested is its
/// **rotated** bounding box, per the spec06.tex edge-case row quoted in
/// this module's doc comment -- which also records why that is exactly a
/// no-op for every unrotated shape.
#[must_use]
pub fn detect_off_slide(
    shapes: &[ResolvedRect],
    slide_cx: i64,
    slide_cy: i64,
    slide: u32,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for shape in shapes {
        // The one substantive change from the pre-rotation detector: the
        // rect every line below reads is the rotated AABB. At rot == 0
        // this is a bit-exact copy of `shape` (see the module doc), so
        // the unrotated path is unchanged by construction rather than by
        // a branch that could drift out of sync with it.
        let rect = shape.rotated_aabb();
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
        let hint = move_shape_hint(&rect, slide_cx, slide_cy);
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
        rotated(key, off_x, off_y, ext_cx, ext_cy, 0)
    }

    fn rotated(
        key: &str,
        off_x: i64,
        off_y: i64,
        ext_cx: i64,
        ext_cy: i64,
        rot_60kdeg: i32,
    ) -> ResolvedRect {
        ResolvedRect {
            id: ObjectId::from_key(key),
            off_x,
            off_y,
            ext_cx,
            ext_cy,
            rot_60kdeg,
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

    // ---- spec06.tex edge-case row: "Rotated shape off-slide test & test
    // uses the rotated bounding box & off-slide rule" -------------------

    /// A wide, flat banner sitting comfortably inside the slide, rotated
    /// 90 degrees about its own centre: the rotation swaps its extents, so
    /// it now hangs 1,800,000 EMU (about 2 inches) off the top of the
    /// slide. This is the **false negative** the rotated-bbox rule exists
    /// to catch, and this test asserts both halves of it: the identical
    /// box *without* rotation is correctly silent, and *with* it the
    /// overflow is reported.
    #[test]
    fn rotation_that_pushes_a_contained_shape_off_slide_is_now_reported() {
        // centre (7000000, 200000); 90 deg -> AABB 200000 x 4000000 on
        // that same centre -> y spans [-1800000, 2200000].
        let unrotated = rect("banner", 5_000_000, 100_000, 4_000_000, 200_000);
        assert!(
            detect_off_slide(&[unrotated], SLIDE_CX, SLIDE_CY, 3).is_empty(),
            "precondition: the un-rotated box really is fully on-slide, so \
             anything this test reports comes from the rotation alone"
        );

        let spun = rotated("banner", 5_000_000, 100_000, 4_000_000, 200_000, 5_400_000);
        let out = detect_off_slide(&[spun], SLIDE_CX, SLIDE_CY, 3);
        assert_eq!(
            out.len(),
            1,
            "the rotated bounding box overflows the top edge and must be reported"
        );
        assert_eq!(out[0].class, DiagnosticClass::OffSlide);
        assert_eq!(out[0].severity, Severity::Error);
        assert_eq!(out[0].object_id, ObjectId::from_key("banner"));
        assert_eq!(
            out[0].geometry,
            Some(GeometryEmu {
                x: 6_900_000,
                y: -1_800_000,
                cx: 200_000,
                cy: 4_000_000
            }),
            "the reported geometry is the box that was actually tested"
        );
    }

    /// The other side of the same rule: rotation must not manufacture a
    /// diagnostic for a shape whose rotated bounding box still fits. A
    /// 1,000,000 x 500,000 box at the middle of the slide, rotated 45
    /// degrees (the worst-case growth angle), grows to roughly
    /// 1,060,660 EMU square -- still nowhere near an edge.
    #[test]
    fn shape_still_inside_after_rotation_stays_silent() {
        let spun = rotated("mid", 5_000_000, 3_000_000, 1_000_000, 500_000, 2_700_000);
        assert!(
            detect_off_slide(&[spun], SLIDE_CX, SLIDE_CY, 1).is_empty(),
            "a rotated shape that still fits must not be reported"
        );
    }

    /// The no-op guarantee the whole existing corpus rests on, asserted at
    /// this detector's own boundary rather than only inside
    /// `xenon-layout`: for `rot_60kdeg == 0` the detector's decision *and*
    /// its reported geometry must be exactly what the pre-rotation,
    /// axis-aligned-only implementation produced. The oracle below is
    /// that old implementation, transcribed verbatim from the code this
    /// change replaced.
    #[test]
    fn unrotated_shapes_are_byte_identical_to_the_pre_rotation_detector() {
        // The exact predicate `detect_off_slide` used before the rotated
        // bounding box landed.
        fn old_contained(r: &ResolvedRect, slide_cx: i64, slide_cy: i64) -> bool {
            r.off_x >= 0
                && r.off_y >= 0
                && r.off_x + r.ext_cx <= slide_cx
                && r.off_y + r.ext_cy <= slide_cy
        }

        let cases = [
            rect("inside", 914_400, 914_400, 6_096_000, 1_143_000),
            rect("flush", 0, 0, SLIDE_CX, SLIDE_CY),
            rect("one_emu_over_right", 0, 0, SLIDE_CX + 1, SLIDE_CY),
            rect("one_emu_over_bottom", 0, 0, SLIDE_CX, SLIDE_CY + 1),
            rect("negative_x", -1, 0, 100, 100),
            rect("negative_y", 0, -1, 100, 100),
            rect("odd_extents", 3_333_333, 1_111_111, 999_999, 777_777),
            rect("zero_size", 500_000, 500_000, 0, 0),
            rect(
                "wider_than_slide",
                -100_000,
                0,
                SLIDE_CX + 1_000_000,
                500_000,
            ),
            rect("far_right", 11_430_000, 1_828_800, 2_743_200, 1_828_800),
        ];
        for case in cases {
            let out = detect_off_slide(&[case], SLIDE_CX, SLIDE_CY, 7);
            let expected_reported = !old_contained(&case, SLIDE_CX, SLIDE_CY);
            assert_eq!(
                out.len(),
                usize::from(expected_reported),
                "unrotated decision changed for {case:?}"
            );
            if let Some(d) = out.first() {
                assert_eq!(
                    d.geometry,
                    Some(GeometryEmu {
                        x: case.off_x,
                        y: case.off_y,
                        cx: case.ext_cx,
                        cy: case.ext_cy,
                    }),
                    "unrotated geometry must be the authored rect, unchanged, for {case:?}"
                );
            }
        }
    }

    /// The cardinal angles are the arithmetic anchors: at 90/180/270 the
    /// fixed-point trig table holds exactly 0 and +-1.0, so the expected
    /// bounding box is hand-computable with no slack. 180 degrees maps a
    /// box onto itself (so the verdict must not move at all); 90 and 270
    /// swap the extents about the same centre (so they must agree with
    /// each other, and a negative `rot` must normalize into the same
    /// answer as its positive equivalent).
    #[test]
    fn cardinal_rotations_are_arithmetic_anchors() {
        let at = |rot| rotated("b", 5_000_000, 100_000, 4_000_000, 200_000, rot);

        let flat = detect_off_slide(&[at(0)], SLIDE_CX, SLIDE_CY, 1);
        assert!(flat.is_empty(), "0 degrees: on-slide");

        let half = detect_off_slide(&[at(10_800_000)], SLIDE_CX, SLIDE_CY, 1);
        assert!(
            half.is_empty(),
            "180 degrees maps the box onto itself, so the verdict cannot change"
        );

        let quarter = detect_off_slide(&[at(5_400_000)], SLIDE_CX, SLIDE_CY, 1);
        let three_quarter = detect_off_slide(&[at(16_200_000)], SLIDE_CX, SLIDE_CY, 1);
        let negative_quarter = detect_off_slide(&[at(-5_400_000)], SLIDE_CX, SLIDE_CY, 1);
        assert_eq!(quarter.len(), 1, "90 degrees pushes it off the top");
        assert_eq!(
            quarter.first().map(|d| d.geometry),
            three_quarter.first().map(|d| d.geometry),
            "90 and 270 degrees share one bounding box"
        );
        assert_eq!(
            three_quarter.first().map(|d| d.geometry),
            negative_quarter.first().map(|d| d.geometry),
            "rot = -5,400,000 normalizes to 16,200,000 (SPEC-04's own edge-case row)"
        );
        assert_eq!(
            quarter[0].geometry,
            Some(GeometryEmu {
                x: 6_900_000,
                y: -1_800_000,
                cx: 200_000,
                cy: 4_000_000
            })
        );
    }

    /// DX-REQ-18's "actionable, not just plausible" bar, for a *rotated*
    /// shape: `move_shape{dx,dy}` is computed on the rotated bounding box,
    /// but applied to the shape's authored offset -- which is only sound
    /// because translation commutes with rotation about the centre. Prove
    /// it end to end: apply the emitted deltas to the authored `off`, then
    /// re-run the detector on the still-rotated shape and require silence.
    #[test]
    fn applying_a_rotated_shapes_hint_clears_its_violation_round_trip() {
        let original = rotated("banner", 5_000_000, 100_000, 4_000_000, 200_000, 5_400_000);
        let first_pass = detect_off_slide(&[original], SLIDE_CX, SLIDE_CY, 3);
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
        assert_eq!(dx, 0, "the AABB is already horizontally inside");
        assert_eq!(dy, 1_800_000 + MOVE_SHAPE_MARGIN_EMU);

        let fixed = ResolvedRect {
            off_x: original.off_x + dx,
            off_y: original.off_y + dy,
            ..original
        };
        assert_eq!(
            fixed.rot_60kdeg, 5_400_000,
            "the fix is a move, not an un-rotate"
        );
        let second_pass = detect_off_slide(&[fixed], SLIDE_CX, SLIDE_CY, 3);
        assert!(
            second_pass.is_empty(),
            "applying the hint to the authored offset must clear the rotated \
             violation: fixed rect {fixed:?} still flagged as {second_pass:?}"
        );
    }
}
