//! LR-A5's autofit **recomputation** (SPEC-04 `specs/spec04.tex:47`) — the
//! integer bisection over `a:normAutofit@fontScale`, and nothing else.
//!
//! The spec paragraph this module implements, quoted verbatim (de-TeX'd
//! from `specs/spec04.tex:47`, Algorithm LR-A5, amended v1.7 / App. K
//! B.8.2):
//!
//! > **Fidelity rule first:** if the file carries
//! > `a:normAutofit@fontScale`/`@lnSpcReduction` and the body's text was
//! > *not* mutated this session, the stored values are honored verbatim —
//! > recomputation is only for mutated text. **Recomputation:** integer
//! > bisection of `fontScale` over [25000, 100000] (1000ths of %; never
//! > `f32`); fit test = stacked height <= content height *and* maximum
//! > line extent <= content width (both against the box minus insets; the
//! > width clause catches unbreakable tokens no scale can wrap); terminate
//! > when the bracket <= 250 (0.25%) or after 24 iterations; take the
//! > largest passing scale, rounded down to a multiple of 250. v0.1
//! > adjusts `fontScale` only; `lnSpcReduction` stays at its stored value
//! > or 0. If even the floor overflows, the overflow extent is recorded
//! > for SPEC-06 (LR-REQ-12). `spAutoFit` grows the box height to content;
//! > no scaling. **Determinism:** fixed bracket/iteration bounds and
//! > integer arithmetic => identical scale on all platforms.
//!
//! # What this module is, and deliberately is not
//!
//! [`recompute_font_scale`] is the *search*, split cleanly from the
//! *measurement*: the caller supplies a `probe` closure that reports, for
//! one candidate `fontScale`, the two numbers LR-A5's fit test consumes —
//! the paragraph stack's total height and its widest line's extent, both
//! already reduced by the box insets. That seam is not an abstraction
//! invented for its own sake; it is the only honest shape available today,
//! because the measurement half does not exist yet anywhere in this crate.
//! [`crate::fill::greedy_fill_lines`] produces line boxes and their widths
//! (so `max_line_extent_emu` is nearly in reach), but **vertical stacking
//! is still unimplemented** — `crate::fill`'s own module doc names it
//! plainly ("Vertical stacking / line-height (`lnSpc`, App K B.8 — needs
//! real font ascent/descent/lineGap metrics this module has no access
//! to)"), and without it there is no `stacked_height_emu` to feed the
//! height clause. Building a fake stacked height here to make the seam
//! disappear would be worse than naming the seam.
//!
//! Equally out of scope, and equally deliberate:
//!
//! * **The fidelity rule's own precondition.** LR-A5 honors a stored
//!   `@fontScale` verbatim *only if* "the body's text was not mutated this
//!   session". Nothing in this workspace tracks that: a grep across
//!   `crates/` for a mutation-state signal (`mutated this session`,
//!   `text_mutated`, `MutationState`, `dirty_text`) returns nothing, and
//!   `xenon_core::text` (`text.rs:1697`) applies a shape's stored
//!   `@fontScale` to every run *unconditionally*. This module therefore
//!   never decides *whether* to recompute — it only computes, when asked.
//!   Wiring the decision needs that missing signal, which is a separate
//!   ticket, not something to fake with a bool parameter no caller can
//!   populate truthfully.
//! * **`@lnSpcReduction`.** LR-A5 is explicit that "v0.1 adjusts
//!   `fontScale` only; `lnSpcReduction` stays at its stored value or 0",
//!   so there is nothing for this module to solve for; a caller carries
//!   the stored value through untouched.
//! * **`spAutoFit`.** LR-A5's other half (grow the box height to content,
//!   no scaling) is a different algorithm with no bisection in it, and is
//!   not implemented here or anywhere else.
//! * **Wiring.** Nothing calls [`recompute_font_scale`] from a render
//!   entry point. That is the same posture every text-pipeline primitive
//!   in this crate landed with first ([`crate::itemize`], [`crate::bidi`],
//!   [`crate::runs`], [`crate::linebreak`], [`crate::segment`],
//!   [`crate::fill`]) and it is stated here rather than left for a reader
//!   to discover.
//!
//! # No floats, and no `round_emu` either
//!
//! ARCH-REQ-18 / LR-INV-1 keep this crate float-free; LR-A5 says "never
//! `f32`" in its own words. Every value here is `i32` (scales, in 1000ths
//! of a percent) or `i64` (EMU extents), and the only divisions are by 2
//! (the bisection midpoint) and by 250 (the quantum floor).
//!
//! Neither of those goes through [`crate::math::round_emu`], and that is a
//! considered decision rather than an oversight of LR-REQ-15's
//! single-rounding-site rule. `round_emu` is the one site for
//! *round-half-away-from-zero conversion of an exact rational into an
//! integer EMU value*. A bisection midpoint is not a converted value at
//! all — it is a search step whose only requirement is that it lie
//! strictly inside the bracket — and LR-A5's quantization is specified as
//! "rounded **down** to a multiple of 250", a floor in the scale's own
//! already-integral unit, which is precisely *not* what `round_emu` does.
//! Routing either through `round_emu` would change the answer.

/// LR-A5's bisection floor: `fontScale = 25000` (25%), in ST_Percentage
/// 1000ths-of-a-percent. Also the value returned when even the floor
/// overflows — LR-A5 records the overflow extent rather than scaling any
/// further down.
pub const FONT_SCALE_FLOOR_PCT1000: i32 = 25_000;

/// LR-A5's bisection ceiling: `fontScale = 100000` (100%, i.e. unscaled).
/// Probed first, because "the authored text already fits" is the common
/// case and costs exactly one probe.
pub const FONT_SCALE_CEILING_PCT1000: i32 = 100_000;

/// LR-A5's quantum: the winning scale is "rounded down to a multiple of
/// 250" (0.25%). Deliberately a *separate* constant from
/// [`BRACKET_TERMINATION_PCT1000`] despite sharing the value 250 — one is
/// the width at which the search stops, the other is the granularity of
/// the answer, and they are independently specified quantities that a
/// future spec amendment could move apart.
pub const FONT_SCALE_QUANTUM_PCT1000: i32 = 250;

/// LR-A5's first termination condition: stop "when the bracket <= 250
/// (0.25%)". See [`FONT_SCALE_QUANTUM_PCT1000`] for why this is its own
/// constant.
pub const BRACKET_TERMINATION_PCT1000: i32 = 250;

/// LR-A5's second termination condition: stop "after 24 iterations".
///
/// With LR-A5's own bounds this cap never binds — the bracket starts at
/// 75000 and halves every iteration, so it reaches <= 250 after
/// `ceil(log2(75000/250)) = 9` iterations, and the module's own tests
/// observe exactly 9. The cap is implemented anyway because it is
/// normative, because it is what makes the loop's termination independent
/// of the bracket arithmetic, and because a spec amendment that widens the
/// bracket must not silently turn this search unbounded.
pub const MAX_BISECTION_ITERATIONS: u32 = 24;

/// The content box LR-A5's fit test measures against — "the box minus
/// insets", already reduced by the caller (this module does not know about
/// `a:bodyPr@lIns`/`@tIns`/`@rIns`/`@bIns`).
///
/// A degenerate (zero or negative) box is not a panic (REL-REQ-5): nothing
/// fits it, so [`recompute_font_scale`] returns the floor with an overflow
/// extent recorded, which is exactly LR-A5's own "if even the floor
/// overflows" branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentBox {
    /// Content width in EMU (box width minus left/right insets).
    pub width_emu: i64,
    /// Content height in EMU (box height minus top/bottom insets).
    pub height_emu: i64,
}

/// One probe's measurement: what the body's text actually occupies when
/// laid out at a given candidate `fontScale`. These are the two numbers —
/// and the only two — LR-A5's fit test consumes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeExtent {
    /// Total height of the stacked paragraph lines, in EMU.
    pub stacked_height_emu: i64,
    /// The widest single line's extent, in EMU. LR-A5 keeps this clause
    /// separate from the height clause because it "catches unbreakable
    /// tokens no scale can wrap" — a token wider than the content box
    /// fails the fit test at every scale, and the height clause alone
    /// would never notice.
    pub max_line_extent_emu: i64,
}

/// How far past the content box the text still runs at the floor scale —
/// LR-A5's "if even the floor overflows, the overflow extent is recorded
/// for SPEC-06 (LR-REQ-12)".
///
/// Both fields are clamped at zero, so a body that overflows in only one
/// axis reports `0` for the other rather than a negative slack figure. At
/// least one field is strictly positive whenever this struct exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverflowExtent {
    /// `stacked_height_emu - content.height_emu`, clamped at 0.
    pub height_excess_emu: i64,
    /// `max_line_extent_emu - content.width_emu`, clamped at 0.
    pub width_excess_emu: i64,
}

/// What [`recompute_font_scale`] decided, plus the two facts a caller
/// needs for observability (`layout.autofit` is already a known stage in
/// `xenon_core::obs`) and for SPEC-06's overflow detector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutofitOutcome {
    /// The recomputed `a:normAutofit@fontScale`, in 1000ths of a percent.
    /// Always in `[`[`FONT_SCALE_FLOOR_PCT1000`]`, `[`FONT_SCALE_CEILING_PCT1000`]`]`
    /// and always an exact multiple of [`FONT_SCALE_QUANTUM_PCT1000`].
    pub font_scale_pct1000: i32,
    /// Bisection iterations actually executed (0 on either fast path).
    /// Never exceeds [`MAX_BISECTION_ITERATIONS`].
    pub iterations: u32,
    /// `Some` only in LR-A5's "even the floor overflows" branch, carrying
    /// the extent measured at [`FONT_SCALE_FLOOR_PCT1000`].
    pub overflow: Option<OverflowExtent>,
}

/// LR-A5's fit test, verbatim: "stacked height <= content height *and*
/// maximum line extent <= content width".
#[must_use]
fn fits(extent: ProbeExtent, content: ContentBox) -> bool {
    extent.stacked_height_emu <= content.height_emu
        && extent.max_line_extent_emu <= content.width_emu
}

/// LR-A5's "rounded down to a multiple of 250" — a floor, not a rounding
/// (see this module's doc comment on why [`crate::math::round_emu`] is
/// deliberately not involved). `rem_euclid` rather than `%` so the floor
/// stays a true floor for a negative input; callers inside this module
/// never pass one, but the function is `pub` and the two differ.
#[must_use]
pub fn floor_to_quantum(scale_pct1000: i32) -> i32 {
    scale_pct1000 - scale_pct1000.rem_euclid(FONT_SCALE_QUANTUM_PCT1000)
}

/// LR-A5's autofit recomputation: integer bisection of `fontScale` over
/// `[25000, 100000]`, returning the largest scale proved to fit, floored
/// to a multiple of 250.
///
/// `probe` is called once per candidate scale and must report that scale's
/// stacked height and maximum line extent (see [`ProbeExtent`]). It is
/// `FnMut` so a caller may cache or count inside it; this function calls
/// it a bounded number of times (at most `2 + `[`MAX_BISECTION_ITERATIONS`])
/// and never concurrently.
///
/// # Algorithm
///
/// 1. Probe the ceiling (100000). If the authored, unscaled text already
///    fits, return 100000 immediately — no bisection, one probe. LR-A5
///    does not spell this fast path out, but it is not an optimisation
///    that changes the answer: 100000 is the bracket's own upper end and
///    is itself a multiple of 250, so the general path would return the
///    same value after burning nine more probes.
/// 2. Probe the floor (25000). If even that overflows, return the floor
///    with the measured [`OverflowExtent`] recorded — LR-A5's own
///    LR-REQ-12 branch. This probe is what establishes the bisection's
///    invariant, so it is not skippable.
/// 3. Bisect with `lo` always known-passing and `hi` always known-failing,
///    stopping when `hi - lo <= 250` **or** after 24 iterations.
/// 4. Return `floor_to_quantum(lo)`.
///
/// # Preconditions the caller owns
///
/// The fit test is assumed **monotone** in scale (a body that fits at
/// scale *s* also fits at every scale below *s*), which is true of any
/// real text measurement. Monotonicity is what makes step 4 safe without
/// re-probing: the floored result is `<= lo`, and `lo` passed. A
/// non-monotone probe still terminates and still returns the same answer
/// for the same inputs — determinism does not depend on monotonicity —
/// but the result is then merely "a scale that probed passing", not a
/// supremum.
///
/// # The precision LR-A5 knowingly gives up
///
/// The `<= 250` bracket and the round-down together can land up to two
/// quanta below the true supremum. That is the spec's own trade, not a
/// defect: this module's `bisection_result_can_sit_two_quanta_below_the_
/// true_supremum` test pins a case whose exact supremum is 40000 and whose
/// LR-A5 answer is 39750, so the shortfall is a recorded, tested property
/// rather than a surprise for whoever compares against PowerPoint. (LR-A5
/// carries a spike tag over exactly this area — "PowerPoint's exact step
/// quantization ... confirmed against oracle decks in Spike wk 3-5; the
/// bracket and quantum above are the registered starting constants".)
///
/// # Determinism
///
/// LR-A5: "fixed bracket/iteration bounds and integer arithmetic =>
/// identical scale on all platforms." There is no float, no hash
/// iteration, no allocation and no clock in this function; given the same
/// `content` and the same `probe` behaviour it performs the identical
/// probe *sequence* and returns the identical outcome on every platform.
/// The tests pin the probe sequence itself, not just the final answer.
#[must_use]
pub fn recompute_font_scale<F>(content: ContentBox, mut probe: F) -> AutofitOutcome
where
    F: FnMut(i32) -> ProbeExtent,
{
    // Step 1: the unscaled fast path.
    if fits(probe(FONT_SCALE_CEILING_PCT1000), content) {
        return AutofitOutcome {
            font_scale_pct1000: FONT_SCALE_CEILING_PCT1000,
            iterations: 0,
            overflow: None,
        };
    }

    // Step 2: establish the invariant, or take LR-REQ-12's branch.
    let floor_extent = probe(FONT_SCALE_FLOOR_PCT1000);
    if !fits(floor_extent, content) {
        return AutofitOutcome {
            font_scale_pct1000: FONT_SCALE_FLOOR_PCT1000,
            iterations: 0,
            overflow: Some(OverflowExtent {
                height_excess_emu: floor_extent
                    .stacked_height_emu
                    .saturating_sub(content.height_emu)
                    .max(0),
                width_excess_emu: floor_extent
                    .max_line_extent_emu
                    .saturating_sub(content.width_emu)
                    .max(0),
            }),
        };
    }

    // Step 3. Invariant, held by construction from here to the loop's end:
    // `lo` has been probed and fits; `hi` has been probed and does not.
    // The loop always makes progress and can never spin: the guard admits
    // only brackets of at least 251, so `(hi - lo) / 2 >= 125`, hence
    // `lo < mid < hi` strictly and the bracket shrinks every pass.
    let mut lo = FONT_SCALE_FLOOR_PCT1000;
    let mut hi = FONT_SCALE_CEILING_PCT1000;
    let mut iterations: u32 = 0;
    while hi - lo > BRACKET_TERMINATION_PCT1000 && iterations < MAX_BISECTION_ITERATIONS {
        let mid = lo + (hi - lo) / 2;
        if fits(probe(mid), content) {
            lo = mid;
        } else {
            hi = mid;
        }
        iterations += 1;
    }

    // Step 4: "take the largest passing scale, rounded down to a multiple
    // of 250".
    AutofitOutcome {
        font_scale_pct1000: floor_to_quantum(lo),
        iterations,
        overflow: None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::math::round_emu;

    /// A deterministic synthetic probe whose extents are exactly linear in
    /// `fontScale`: at scale *s* the body occupies `base * s / 100000` in
    /// each axis, converted with the crate's own single rounding site so
    /// the test fixture cannot drift from engine rounding conventions.
    ///
    /// Linearity is the right model for the *height* clause only
    /// approximately (real text re-wraps as it shrinks, so stacked height
    /// falls in steps, not on a line) — but the bisection under test does
    /// not care about the shape of the curve, only that the caller reports
    /// *something* deterministic. What linearity buys the tests is an
    /// exactly hand-computable supremum to compare the algorithm's answer
    /// against.
    fn linear_probe(base: ProbeExtent) -> impl FnMut(i32) -> ProbeExtent {
        move |scale| ProbeExtent {
            stacked_height_emu: round_emu(
                i128::from(base.stacked_height_emu) * i128::from(scale),
                100_000,
            ),
            max_line_extent_emu: round_emu(
                i128::from(base.max_line_extent_emu) * i128::from(scale),
                100_000,
            ),
        }
    }

    /// Same as [`linear_probe`], but records every scale it is asked
    /// about, so a test can assert the exact probe *sequence* (the
    /// strongest available statement of LR-A5's determinism claim: not
    /// merely "the same answer", but "the same search").
    fn recording_linear_probe(
        base: ProbeExtent,
        log: &mut Vec<i32>,
    ) -> impl FnMut(i32) -> ProbeExtent + '_ {
        let mut inner = linear_probe(base);
        move |scale| {
            log.push(scale);
            inner(scale)
        }
    }

    /// The unscaled fast path: authored text already fits, so LR-A5's
    /// answer is 100% with no bisection at all.
    #[test]
    fn text_that_already_fits_returns_the_ceiling_with_no_bisection() {
        let mut log = Vec::new();
        let outcome = recompute_font_scale(
            ContentBox {
                width_emu: 5_000_000,
                height_emu: 3_000_000,
            },
            recording_linear_probe(
                ProbeExtent {
                    stacked_height_emu: 2_999_999,
                    max_line_extent_emu: 4_999_999,
                },
                &mut log,
            ),
        );
        assert_eq!(outcome.font_scale_pct1000, FONT_SCALE_CEILING_PCT1000);
        assert_eq!(outcome.iterations, 0);
        assert_eq!(outcome.overflow, None);
        assert_eq!(log, vec![100_000], "exactly one probe, at the ceiling");
    }

    /// The fit test is a conjunction: an exactly-equal extent still fits
    /// (LR-A5 says `<=`, not `<`), and one axis over by a single EMU is
    /// enough to fail it.
    #[test]
    fn fit_test_is_inclusive_and_conjunctive_on_both_axes() {
        let content = ContentBox {
            width_emu: 1_000,
            height_emu: 2_000,
        };
        assert!(fits(
            ProbeExtent {
                stacked_height_emu: 2_000,
                max_line_extent_emu: 1_000,
            },
            content
        ));
        assert!(!fits(
            ProbeExtent {
                stacked_height_emu: 2_001,
                max_line_extent_emu: 1_000,
            },
            content
        ));
        assert!(!fits(
            ProbeExtent {
                stacked_height_emu: 2_000,
                max_line_extent_emu: 1_001,
            },
            content
        ));
    }

    /// The worked case this module's numbers are pinned to. Base stacked
    /// height 1600100 EMU against a 1000000 EMU content height: the exact
    /// supremum is `s < 100000 * (1000000 + 1/2) / 1600100`, i.e. the
    /// largest passing integer scale is 62496. LR-A5's bisection proves
    /// 62353 passing before the bracket falls to 147 (<= 250), then floors
    /// that to 62250.
    #[test]
    fn bisection_terminates_on_the_250_bracket_and_floors_to_a_multiple_of_250() {
        let outcome = recompute_font_scale(
            ContentBox {
                width_emu: 10_000_000,
                height_emu: 1_000_000,
            },
            linear_probe(ProbeExtent {
                stacked_height_emu: 1_600_100,
                max_line_extent_emu: 1_000_000,
            }),
        );
        assert_eq!(outcome.font_scale_pct1000, 62_250);
        assert_eq!(outcome.iterations, 9);
        assert_eq!(outcome.overflow, None);
    }

    /// LR-A5's determinism claim stated as strongly as it can be: the
    /// bisection visits an exact, fixed sequence of candidate scales.
    /// Ceiling first, then floor to establish the invariant, then nine
    /// midpoints. Any change to the midpoint arithmetic, the probe order,
    /// or either termination bound moves this list.
    #[test]
    fn bisection_probes_a_fixed_deterministic_scale_sequence() {
        let mut log = Vec::new();
        let outcome = recompute_font_scale(
            ContentBox {
                width_emu: 10_000_000,
                height_emu: 1_000_000,
            },
            recording_linear_probe(
                ProbeExtent {
                    stacked_height_emu: 1_600_100,
                    max_line_extent_emu: 1_000_000,
                },
                &mut log,
            ),
        );
        assert_eq!(
            log,
            vec![
                100_000, 25_000, 62_500, 43_750, 53_125, 57_812, 60_156, 61_328, 61_914, 62_207,
                62_353,
            ]
        );
        assert_eq!(outcome.font_scale_pct1000, 62_250);
    }

    /// LR-A5's width clause on its own: an unbreakable token wider than
    /// the content box fails the fit test at *every* scale here, so the
    /// height clause never binds and the search is driven entirely by
    /// width. The exact supremum is 40000 (10 * s <= 400000); LR-A5
    /// returns 39750 — the `<= 250` bracket stops with `lo = 39941` and
    /// the quantum floor takes it to 39750, two quanta below the true
    /// answer. This shortfall is the spec's own accepted trade (see
    /// [`recompute_font_scale`]'s doc comment), pinned here so nobody
    /// "fixes" it into a different algorithm by accident.
    #[test]
    fn bisection_result_can_sit_two_quanta_below_the_true_supremum() {
        let outcome = recompute_font_scale(
            ContentBox {
                width_emu: 400_000,
                height_emu: i64::from(i32::MAX),
            },
            linear_probe(ProbeExtent {
                stacked_height_emu: 1_000,
                max_line_extent_emu: 1_000_000,
            }),
        );
        assert_eq!(outcome.font_scale_pct1000, 39_750);
        assert_eq!(outcome.iterations, 9);
        assert_eq!(outcome.overflow, None);
    }

    /// LR-A5 / LR-REQ-12's "if even the floor overflows" branch: return
    /// the floor, record the extent, and do not bisect. The height axis is
    /// over by 1150000 EMU; the width axis has slack, so its excess is
    /// clamped to 0 rather than reported as a negative.
    #[test]
    fn floor_that_still_overflows_records_the_extent_and_stops() {
        let mut log = Vec::new();
        let outcome = recompute_font_scale(
            ContentBox {
                width_emu: 100_000,
                height_emu: 100_000,
            },
            recording_linear_probe(
                ProbeExtent {
                    stacked_height_emu: 5_000_000,
                    max_line_extent_emu: 200_000,
                },
                &mut log,
            ),
        );
        assert_eq!(outcome.font_scale_pct1000, FONT_SCALE_FLOOR_PCT1000);
        assert_eq!(outcome.iterations, 0);
        assert_eq!(
            outcome.overflow,
            Some(OverflowExtent {
                height_excess_emu: 1_150_000,
                width_excess_emu: 0,
            })
        );
        assert_eq!(log, vec![100_000, 25_000], "ceiling then floor, then stop");
    }

    /// The same LR-REQ-12 branch driven by the width clause alone — the
    /// "unbreakable token no scale can wrap" case LR-A5 calls out by name.
    #[test]
    fn floor_overflow_can_be_width_only() {
        let outcome = recompute_font_scale(
            ContentBox {
                width_emu: 10_000,
                height_emu: 100_000_000,
            },
            linear_probe(ProbeExtent {
                stacked_height_emu: 1_000,
                max_line_extent_emu: 400_000,
            }),
        );
        assert_eq!(outcome.font_scale_pct1000, FONT_SCALE_FLOOR_PCT1000);
        assert_eq!(
            outcome.overflow,
            Some(OverflowExtent {
                height_excess_emu: 0,
                width_excess_emu: 90_000,
            })
        );
    }

    /// A degenerate content box is not a panic (REL-REQ-5) — it is just a
    /// box nothing fits, which is already a branch LR-A5 specifies.
    #[test]
    fn degenerate_content_box_takes_the_overflow_branch_without_panicking() {
        for (w, h) in [(0i64, 0i64), (-1, 1_000), (1_000, -1)] {
            let outcome = recompute_font_scale(
                ContentBox {
                    width_emu: w,
                    height_emu: h,
                },
                linear_probe(ProbeExtent {
                    stacked_height_emu: 1_000,
                    max_line_extent_emu: 1_000,
                }),
            );
            assert_eq!(
                outcome.font_scale_pct1000, FONT_SCALE_FLOOR_PCT1000,
                "degenerate box {w}x{h}"
            );
            assert!(outcome.overflow.is_some(), "degenerate box {w}x{h}");
        }
    }

    /// Sweep: every outcome over a wide range of content heights is inside
    /// LR-A5's bracket, is an exact multiple of the 250 quantum, and cost
    /// no more than the 24-iteration cap.
    #[test]
    fn every_outcome_is_quantized_bracketed_and_within_the_iteration_cap() {
        for height_emu in (100_000i64..=2_000_000).step_by(7_919) {
            let outcome = recompute_font_scale(
                ContentBox {
                    width_emu: 10_000_000,
                    height_emu,
                },
                linear_probe(ProbeExtent {
                    stacked_height_emu: 1_600_100,
                    max_line_extent_emu: 1_000_000,
                }),
            );
            let scale = outcome.font_scale_pct1000;
            assert!(
                (FONT_SCALE_FLOOR_PCT1000..=FONT_SCALE_CEILING_PCT1000).contains(&scale),
                "scale {scale} outside LR-A5's bracket at height {height_emu}"
            );
            assert_eq!(
                scale % FONT_SCALE_QUANTUM_PCT1000,
                0,
                "scale {scale} is not a multiple of 250 at height {height_emu}"
            );
            assert!(
                outcome.iterations <= MAX_BISECTION_ITERATIONS,
                "{} iterations at height {height_emu}",
                outcome.iterations
            );
        }
    }

    /// The property that makes the quantum floor safe without a
    /// confirming re-probe: under a monotone probe, the returned scale
    /// itself fits (whenever no overflow was recorded).
    #[test]
    fn returned_scale_itself_fits_under_a_monotone_probe() {
        for height_emu in (100_000i64..=2_000_000).step_by(7_919) {
            let base = ProbeExtent {
                stacked_height_emu: 1_600_100,
                max_line_extent_emu: 1_000_000,
            };
            let content = ContentBox {
                width_emu: 10_000_000,
                height_emu,
            };
            let outcome = recompute_font_scale(content, linear_probe(base));
            if outcome.overflow.is_some() {
                continue;
            }
            let mut confirm = linear_probe(base);
            assert!(
                fits(confirm(outcome.font_scale_pct1000), content),
                "returned scale {} does not fit at height {height_emu}",
                outcome.font_scale_pct1000
            );
        }
    }

    /// LR-A5's determinism requirement, stated the way the brief asks for
    /// it: the same input always yields the same `fontScale`. Run the
    /// whole sweep twice, in opposite directions, and compare outcome for
    /// outcome — nothing here may depend on call order, warm-up, or any
    /// hidden state.
    #[test]
    fn recomputation_is_deterministic_across_repeated_and_reordered_runs() {
        let base = ProbeExtent {
            stacked_height_emu: 1_600_100,
            max_line_extent_emu: 1_000_000,
        };
        let heights: Vec<i64> = (100_000i64..=2_000_000).step_by(3_907).collect();
        let forward: Vec<AutofitOutcome> = heights
            .iter()
            .map(|&height_emu| {
                recompute_font_scale(
                    ContentBox {
                        width_emu: 10_000_000,
                        height_emu,
                    },
                    linear_probe(base),
                )
            })
            .collect();
        let backward: Vec<AutofitOutcome> = heights
            .iter()
            .rev()
            .map(|&height_emu| {
                recompute_font_scale(
                    ContentBox {
                        width_emu: 10_000_000,
                        height_emu,
                    },
                    linear_probe(base),
                )
            })
            .collect();
        assert_eq!(forward.len(), heights.len());
        assert_eq!(
            forward,
            backward.into_iter().rev().collect::<Vec<_>>(),
            "identical inputs must yield identical outcomes regardless of order"
        );
    }

    /// The quantum floor in isolation. 100000 and 25000 are themselves
    /// multiples of 250, which is why both fast paths can return them
    /// unfloored and stay consistent with the general path.
    #[test]
    fn floor_to_quantum_table() {
        assert_eq!(floor_to_quantum(100_000), 100_000);
        assert_eq!(floor_to_quantum(25_000), 25_000);
        assert_eq!(floor_to_quantum(62_353), 62_250);
        assert_eq!(floor_to_quantum(62_500), 62_500, "already on a boundary");
        assert_eq!(floor_to_quantum(62_499), 62_250);
        assert_eq!(floor_to_quantum(62_749), 62_500);
        assert_eq!(floor_to_quantum(0), 0);
        assert_eq!(floor_to_quantum(-1), -250, "rem_euclid keeps it a floor");
    }
}
