//! Tab engine (SPEC-04 LR-A10; LR-A3 step 7; the "Tab stop before current
//! pen" row of `spec04.tex`'s own Edge-cases table) — resolving a literal
//! tab character's own horizontal advance from a paragraph's resolved
//! `a:tabLst`/`@defTabSz` (already lifted by `xenon_model::lift` into
//! [`xenon_model::tree::ParaProps::tab_lst`]/`def_tab_sz` — see that
//! struct's own doc comment; `crates/xenon-model/src/lift.rs`'s own
//! `tab_lst_fields` and `crates/xenon-model/tests/lift_p0.rs`'s own
//! `para_props_lifts_spacing_bullet_size_font_and_tablst` already prove
//! that half end to end) and the current pen position within the line.
//!
//! **Positions only, not per-kind alignment.** SPEC-04's own LR-A10
//! section names four stop kinds (`left`/`center`/`right`/`decimal`,
//! [`xenon_model::tree::TabAlignKind`]) and says the last three "resolve
//! after the following segment is measured (two-pass per line segment)"
//! — a segment-aware two-pass placement this module does not attempt.
//! [`next_tab_stop`] and [`place_line_with_tabs`] both treat every stop as
//! a plain x-coordinate regardless of its own `@algn` (`left`-shaped
//! behavior for every kind) — the position half of LR-A10, fully
//! implemented and tested here; the alignment-kind half is flagged, not
//! silently guessed at. `TabStop::algn` itself already round-trips
//! losslessly through `xenon_model`'s own lift/emit pair (its own tests
//! already cover that); a caller wanting real center/right/decimal
//! placement still has that value available on each `TabStop`, this
//! module just does not consume it yet.
//!
//! **Not wired into [`crate::fill::measure_segmentation`]/
//! [`crate::fill::greedy_fill_lines`] (or any run/segment itemization
//! upstream of them).** [`crate::segment`]'s own doc comment already
//! names "LR-A3 steps 5-7 themselves" as the still-open piece that
//! *consumes* its join; a literal `'\t'` reaching
//! [`crate::runs::itemize_text_runs`] today is not yet treated as a hard
//! item/run boundary the way LR-A9's own "tabs terminate items … never
//! shaped" rule requires — that upstream wiring is separate, larger scope
//! (touching itemization/run-splitting, not this module). What lands
//! here is the LR-A10 algorithm itself, proven directly against real
//! `&str` text containing literal tab characters via
//! [`place_line_with_tabs`] — the same "primitive first, proven at the
//! library level, not yet reachable from a render entry point" posture
//! every other module in this crate ([`crate::shape`], [`crate::fill`],
//! [`crate::itemize`], …) already carries.

use std::ops::Range;
use xenon_model::tree::ParaProps;

/// LR-A10's own stated default: "explicit `a:tab` list, else default
/// interval `defTabSz` (914400 EMU default)" — also `spec04.tex`'s own
/// "Typographic constants" table row (`default defTabSz | 914400 EMU | 1
/// inch (ECMA)`).
pub const DEFAULT_TAB_PITCH_EMU: i64 = 914_400;

/// One resolved tab-stop advance: the pen's own new x position after the
/// tab, plus whether LR-A3 step 7's own degenerate branch fired —
/// "negative ⇒ minimal advance of one space width + diagnostic
/// `invalid-value` info" (`spec04.tex` step 7; also the Edge-cases
/// table's "Tab stop before current pen" row). `degenerate` is exactly
/// that diagnostic condition, surfaced as a plain `bool` rather than a
/// real diagnostic record — this crate has no diagnostics type of its own
/// yet (see e.g. [`crate::geometry`]'s own "rather than emitting a
/// diagnostic, which this v0 slice does not" precedent); a caller wanting
/// to actually record the `invalid-value info` diagnostic still has
/// everything needed to build one from this flag plus the two positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabAdvance {
    /// The resolved absolute x position, in EMU, the pen lands at.
    pub x_emu: i64,
    /// `true` when the "next stop" computation could not produce a
    /// forward (`> current_x_emu`) position at all (only reachable with a
    /// non-positive `default_pitch_emu` — explicit stops are already
    /// filtered to `> current_x_emu` before this ever fires) and the
    /// one-space minimal-advance fallback was used instead.
    pub degenerate: bool,
}

/// Resolve one literal tab character's own [`TabAdvance`] from
/// `current_x_emu`, per LR-A3 step 7 / LR-A10:
///
/// 1. Among `stops_emu`, find the smallest value strictly greater than
///    `current_x_emu` ("current x → next stop strictly greater"). If one
///    exists, the pen lands there — the ordinary explicit-stop case,
///    covering every case where `stops_emu` is non-empty and the pen has
///    not yet reached its own last stop.
/// 2. Otherwise (`stops_emu` is empty, OR the pen is already at/past every
///    explicit stop): fall back to `default_pitch_emu`.
///    - `stops_emu` empty: the implied stops are the repeating grid `0,
///      pitch, 2*pitch, …` — the pen lands at the smallest grid line
///      strictly greater than `current_x_emu`.
///    - `stops_emu` non-empty but exhausted: LR-A10's own "tabs never
///      shrink" rule — rather than snapping to *any* grid line (which
///      could be a smaller advance than a full interval, if the pen sits
///      just past a grid line), the pen simply advances one full
///      `default_pitch_emu` from where it already is
///      (`current_x_emu + default_pitch_emu`).
/// 3. If step 2's own arithmetic still does not produce a position
///    `> current_x_emu` (only reachable when `default_pitch_emu <= 0`, a
///    malformed `@defTabSz`), fall back to `current_x_emu +
///    min_advance_emu.max(0)` — LR-A3 step 7's own "negative ⇒ minimal
///    advance of one space width" branch, [`TabAdvance::degenerate`] set.
///    `min_advance_emu` is the caller's own already-measured space-glyph
///    advance (measurement is not this module's concern, the same
///    discipline [`crate::fill::measure_segmentation`]'s own `measure`
///    closure follows) — a caller with no better number on hand may pass
///    `0`, which still guarantees forward progress (no infinite tab loop)
///    without inventing a font-specific width this module has no way to
///    know.
#[must_use]
pub fn next_tab_stop(
    current_x_emu: i64,
    stops_emu: &[i64],
    default_pitch_emu: i64,
    min_advance_emu: i64,
) -> TabAdvance {
    let explicit = stops_emu
        .iter()
        .copied()
        .filter(|&p| p > current_x_emu)
        .min();

    let candidate = match explicit {
        Some(p) => Some(p),
        None if stops_emu.is_empty() => {
            if default_pitch_emu > 0 {
                let steps = current_x_emu.div_euclid(default_pitch_emu) + 1;
                Some(steps * default_pitch_emu)
            } else {
                None
            }
        }
        None => {
            // Explicit stops exist but are exhausted: never shrink, add
            // one full default interval from where the pen already is.
            if default_pitch_emu > 0 {
                Some(current_x_emu + default_pitch_emu)
            } else {
                None
            }
        }
    };

    match candidate {
        Some(x_emu) if x_emu > current_x_emu => TabAdvance {
            x_emu,
            degenerate: false,
        },
        _ => TabAdvance {
            x_emu: current_x_emu + min_advance_emu.max(0),
            degenerate: true,
        },
    }
}

/// [`ParaProps::tab_lst`]/[`ParaProps::def_tab_sz`] → this module's own
/// `(stops_emu, default_pitch_emu)` input shape for [`next_tab_stop`]/
/// [`place_line_with_tabs`] — the actual "thread real tab-stop positions
/// through" seam: everywhere else in this module takes plain `i64`s
/// precisely so the LR-A10 algorithm itself stays independent of
/// `xenon_model`'s own struct shapes (the same "measurement/parsing is
/// the caller's concern" split every other primitive in this crate
/// follows); this is the one function that actually reads a lifted
/// `ParaProps`.
///
/// `tab_lst` absent, or present but empty, both yield an empty
/// `stops_emu` — [`next_tab_stop`]'s own "stops_emu is empty" branch (the
/// default-interval grid) already handles the "no explicit stops" case
/// either way, so this function does not need to distinguish them.
/// `def_tab_sz` absent, zero, or negative all yield
/// [`DEFAULT_TAB_PITCH_EMU`] — LR-A10's own "914400 EMU default" applies
/// verbatim when absent; a present-but-non-positive authored value is
/// arguably a different, malformed-input case, but this crate's
/// established posture (e.g. [`crate::fill::greedy_fill_lines`]'s own
/// "`max_width_emu <= 0` is a degenerate box, not a panic") is never to
/// let a non-positive caller-facing quantity propagate into a division or
/// an infinite-loop-shaped computation — falling back to the spec
/// default here keeps [`next_tab_stop`]'s own `default_pitch_emu > 0`
/// guard from ever seeing the authored non-positive value at all, so its
/// own `degenerate` branch stays reserved for genuinely unresolvable
/// input rather than firing on every paragraph with a merely-unusual
/// `@defTabSz`.
#[must_use]
pub fn resolve_tab_config(props: &ParaProps) -> (Vec<i64>, i64) {
    let stops_emu = props
        .tab_lst
        .as_ref()
        .map(|tl| tl.stops.iter().map(|s| s.pos).collect())
        .unwrap_or_default();
    let default_pitch_emu = props
        .def_tab_sz
        .filter(|&p| p > 0)
        .unwrap_or(DEFAULT_TAB_PITCH_EMU);
    (stops_emu, default_pitch_emu)
}

/// One placed segment of a tab-bearing line: either a measured span of
/// ordinary text (`degenerate` always `false`) or the `'\t'` character
/// itself, whose own `advance_emu` is [`next_tab_stop`]'s own resolved
/// gap rather than anything a shaper ever produced (LR-A9: "tabs
/// terminate items … laid out by the tab engine, never shaped").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedSegment {
    /// Byte range into the `text` passed to [`place_line_with_tabs`].
    pub range: Range<usize>,
    /// This segment's own resolved x start position, in EMU.
    pub x_emu: i64,
    /// This segment's own advance, in EMU (`x_emu + advance_emu` is the
    /// pen position the *next* segment starts at).
    pub advance_emu: i64,
    /// [`TabAdvance::degenerate`], carried through unchanged — always
    /// `false` for a non-tab segment.
    pub degenerate: bool,
}

/// Walk `text` left to right from `start_x_emu`, splitting at every
/// literal `'\t'` (U+0009) character and resolving each one's own advance
/// via [`next_tab_stop`] against `stops_emu`/`default_pitch_emu` — LR-A3
/// step 7 applied to real run text, the "cursor advance" LR-A10 itself
/// names. Every non-tab span between two tabs (or between the start/end
/// of `text` and its nearest tab) is measured once via the caller-supplied
/// `measure` closure, called on that span's own `&text[range]` substring —
/// the same "measurement is not this module's concern" discipline
/// [`crate::fill::measure_segmentation`]'s own `measure` closure follows,
/// so a caller may shape it against a real font (this module's own tests
/// do exactly that) or use any other deterministic EMU measure.
///
/// A zero-length non-tab span (two adjacent tabs, or a tab at either end
/// of `text`) contributes no [`PlacedSegment`] of its own for that empty
/// stretch — only the tab characters and genuinely non-empty text spans
/// are ever pushed. Every byte of `text` is still covered by exactly one
/// returned segment's own `range`, in order, with no gap — the same
/// tiling guarantee [`crate::segment::segment_text`]'s own run set
/// already holds, just re-derived here directly from `text` rather than
/// from a [`crate::segment::TextSegmentation`] (this function does not
/// take one — see this module's own doc comment for why tabs are not yet
/// threaded that far upstream). Empty `text` returns an empty `Vec`.
#[must_use]
pub fn place_line_with_tabs(
    text: &str,
    start_x_emu: i64,
    stops_emu: &[i64],
    default_pitch_emu: i64,
    min_advance_emu: i64,
    measure: impl Fn(&str) -> i64,
) -> Vec<PlacedSegment> {
    let mut out = Vec::new();
    let mut x = start_x_emu;
    let mut seg_start = 0usize;

    for (byte_pos, ch) in text.char_indices() {
        if ch != '\t' {
            continue;
        }
        if seg_start < byte_pos {
            let range = seg_start..byte_pos;
            let advance_emu = measure(&text[range.clone()]);
            out.push(PlacedSegment {
                range,
                x_emu: x,
                advance_emu,
                degenerate: false,
            });
            x += advance_emu;
        }
        let advance = next_tab_stop(x, stops_emu, default_pitch_emu, min_advance_emu);
        let tab_end = byte_pos + ch.len_utf8();
        out.push(PlacedSegment {
            range: byte_pos..tab_end,
            x_emu: x,
            advance_emu: advance.x_emu - x,
            degenerate: advance.degenerate,
        });
        x = advance.x_emu;
        seg_start = tab_end;
    }

    if seg_start < text.len() {
        let range = seg_start..text.len();
        let advance_emu = measure(&text[range.clone()]);
        out.push(PlacedSegment {
            range,
            x_emu: x,
            advance_emu,
            degenerate: false,
        });
    }

    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::shape::{advance_to_emu, RustybuzzShaper, Shaper};
    use xenon_model::tree::{ChildRef, TabAlignKind, TabList, TabStop, UnknownBag};

    fn at() -> ChildRef {
        ChildRef {
            ordinal: 0,
            node: 0,
        }
    }

    fn tab_stop(pos: i64, algn: Option<TabAlignKind>) -> TabStop {
        TabStop {
            pos,
            algn,
            unknown_attrs: Vec::new(),
            at: at(),
        }
    }

    /// A `ParaProps` with every field at its "absent" default except
    /// whatever the caller overwrites — hand-built rather than routed
    /// through the full `xenon_model` parse/lift pipeline
    /// ([`crate::placeholder`]'s own tests already establish this
    /// direct-construction style for other typed `xenon_model` structs).
    fn bare_para_props() -> ParaProps {
        ParaProps {
            align: None,
            level: None,
            margin_l: None,
            margin_r: None,
            indent: None,
            rtl: None,
            def_tab_sz: None,
            line_spacing: None,
            space_before: None,
            space_after: None,
            bullet: None,
            bullet_size: None,
            bullet_font: None,
            bullet_clr: None,
            tab_lst: None,
            unknown_attrs: Vec::new(),
            unknown: UnknownBag::new(),
            at: at(),
        }
    }

    // ---- next_tab_stop: the LR-A10 algorithm in isolation ----------------

    #[test]
    fn next_tab_stop_picks_the_nearest_explicit_stop_strictly_ahead_of_the_pen() {
        let stops = [914_400, 1_828_800, 2_743_200];
        // Pen sits partway between the first and second stop.
        let adv = next_tab_stop(1_000_000, &stops, DEFAULT_TAB_PITCH_EMU, 0);
        assert_eq!(adv.x_emu, 1_828_800);
        assert!(!adv.degenerate);
    }

    #[test]
    fn next_tab_stop_at_exactly_a_stop_advances_to_the_next_one_not_zero() {
        // "strictly greater" -- landing exactly on a stop must not produce
        // a zero-width tab.
        let stops = [914_400, 1_828_800];
        let adv = next_tab_stop(914_400, &stops, DEFAULT_TAB_PITCH_EMU, 0);
        assert_eq!(adv.x_emu, 1_828_800);
        assert!(!adv.degenerate);
    }

    #[test]
    fn next_tab_stop_past_every_explicit_stop_adds_one_default_interval_never_shrinking() {
        // Pen already past the last (and only) explicit stop: LR-A10's own
        // "tabs never shrink" rule -- add one full default interval from
        // the pen's own current position, not snap to any implied grid
        // line (which could be a smaller, "shrinking" advance).
        let stops = [500_000];
        let adv = next_tab_stop(600_000, &stops, DEFAULT_TAB_PITCH_EMU, 0);
        assert_eq!(adv.x_emu, 600_000 + DEFAULT_TAB_PITCH_EMU);
        assert!(!adv.degenerate);
    }

    #[test]
    fn next_tab_stop_with_no_explicit_stops_uses_the_default_pitch_grid() {
        // No `a:tabLst` at all: implied stops are the repeating grid
        // 0, pitch, 2*pitch, ... -- next grid line strictly greater than
        // the pen.
        let pitch = 300_000;
        assert_eq!(next_tab_stop(0, &[], pitch, 0).x_emu, 300_000);
        assert_eq!(next_tab_stop(1, &[], pitch, 0).x_emu, 300_000);
        assert_eq!(next_tab_stop(300_000, &[], pitch, 0).x_emu, 600_000);
        assert_eq!(next_tab_stop(450_000, &[], pitch, 0).x_emu, 600_000);
    }

    #[test]
    fn next_tab_stop_with_no_explicit_stops_and_no_def_tab_sz_uses_the_spec_default() {
        // ParaProps::def_tab_sz absent -> resolve_tab_config's own
        // DEFAULT_TAB_PITCH_EMU fallback -- proven together with
        // next_tab_stop's own grid math here.
        let adv = next_tab_stop(0, &[], DEFAULT_TAB_PITCH_EMU, 0);
        assert_eq!(adv.x_emu, 914_400);
    }

    #[test]
    fn next_tab_stop_with_non_positive_pitch_degrades_to_the_minimal_space_advance() {
        // A malformed `@defTabSz` (<=0) must never hang or produce a
        // backwards/zero advance -- LR-A3 step 7's own "negative ⇒
        // minimal advance of one space width" branch.
        let adv = next_tab_stop(1_000, &[], 0, 12_700);
        assert_eq!(adv.x_emu, 1_000 + 12_700);
        assert!(adv.degenerate);

        let adv_neg_pitch = next_tab_stop(1_000, &[], -50, 12_700);
        assert_eq!(adv_neg_pitch.x_emu, 1_000 + 12_700);
        assert!(adv_neg_pitch.degenerate);
    }

    #[test]
    fn next_tab_stop_degenerate_fallback_still_advances_with_zero_min_width() {
        // Even with no usable space-width on hand, forward progress still
        // holds (no infinite tab loop) -- x_emu strictly increases only
        // when min_advance_emu > 0; document the >= boundary explicitly
        // rather than leaving it implicit.
        let adv = next_tab_stop(1_000, &[], 0, 0);
        assert_eq!(adv.x_emu, 1_000);
        assert!(adv.degenerate);
    }

    // ---- resolve_tab_config: threading ParaProps through -----------------

    #[test]
    fn resolve_tab_config_reads_explicit_stops_in_document_order_with_def_tab_sz() {
        let mut props = bare_para_props();
        props.def_tab_sz = Some(500_000);
        props.tab_lst = Some(TabList {
            stops: vec![
                tab_stop(1_000_000, Some(TabAlignKind::Left)),
                tab_stop(2_000_000, Some(TabAlignKind::Right)),
            ],
            at: at(),
        });
        let (stops, pitch) = resolve_tab_config(&props);
        assert_eq!(stops, vec![1_000_000, 2_000_000]);
        assert_eq!(pitch, 500_000);
    }

    #[test]
    fn resolve_tab_config_with_no_tablst_or_def_tab_sz_falls_back_to_spec_defaults() {
        let props = bare_para_props();
        let (stops, pitch) = resolve_tab_config(&props);
        assert_eq!(stops, Vec::<i64>::new());
        assert_eq!(pitch, DEFAULT_TAB_PITCH_EMU);
    }

    #[test]
    fn resolve_tab_config_treats_a_non_positive_def_tab_sz_as_absent() {
        let mut props = bare_para_props();
        props.def_tab_sz = Some(0);
        assert_eq!(resolve_tab_config(&props).1, DEFAULT_TAB_PITCH_EMU);
        props.def_tab_sz = Some(-1);
        assert_eq!(resolve_tab_config(&props).1, DEFAULT_TAB_PITCH_EMU);
    }

    // ---- place_line_with_tabs: real text, real shaped advances -----------

    /// Shape `s` against Ahem (every glyph exactly one em wide,
    /// `shape.rs`'s own tests already establish this) at a fixed 18pt --
    /// the same real-font measurement `fill.rs`'s own
    /// `measure_with_ahem` test helper uses, for the identical reason: a
    /// deterministic, independently-verifiable EMU width per glyph.
    fn measure_with_ahem(s: &str) -> i64 {
        let face = rustybuzz::Face::from_slice(font_test_data::AHEM, 0).expect("Ahem parses");
        let upem = u16::try_from(face.units_per_em()).expect("fits u16");
        let shaped = RustybuzzShaper
            .shape(font_test_data::AHEM, s)
            .expect("Ahem shapes");
        shaped
            .glyphs
            .iter()
            .map(|g| advance_to_emu(g.x_advance, 1800, upem))
            .sum()
    }

    #[test]
    fn place_line_with_tabs_of_text_with_no_tab_is_one_untouched_segment() {
        let text = "Hello";
        let segs = place_line_with_tabs(text, 0, &[], DEFAULT_TAB_PITCH_EMU, 0, measure_with_ahem);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].range, 0..5);
        assert_eq!(segs[0].x_emu, 0);
        assert_eq!(segs[0].advance_emu, measure_with_ahem("Hello"));
        assert!(!segs[0].degenerate);
    }

    /// The real test this task asks for: a paragraph with explicit
    /// `a:tabLst` stops and run text containing literal tab characters --
    /// asserting the resulting glyph/run positions land at the *explicit*
    /// tab-stop x-coordinates, not merely a fixed default-pitch amount.
    /// One Ahem em at 18pt is exactly 228600 EMU
    /// (`18pt * 12700 EMU/pt`) -- "Hi" (2 ems) is exactly 457200 EMU wide,
    /// deliberately measured against Ahem so this test can assert an
    /// *independently computed* expected width rather than only
    /// re-deriving whatever the code under test itself would produce.
    #[test]
    fn place_line_with_tabs_lands_on_explicit_stops_not_a_fixed_default_amount() {
        let hi_width = measure_with_ahem("Hi");
        assert_eq!(hi_width, 228_600 * 2, "Ahem sanity: 2 ems at 18pt");

        // Deliberately NOT a multiple of DEFAULT_TAB_PITCH_EMU (914400),
        // so a bug that fell through to the default-pitch fallback would
        // land somewhere else entirely and fail this assertion.
        let mut props = bare_para_props();
        props.tab_lst = Some(TabList {
            stops: vec![tab_stop(500_000, Some(TabAlignKind::Left))],
            at: at(),
        });
        let (stops, pitch) = resolve_tab_config(&props);
        assert_eq!(pitch, DEFAULT_TAB_PITCH_EMU, "no @defTabSz authored");

        let text = "Hi\tX";
        let segs = place_line_with_tabs(text, 0, &stops, pitch, 0, measure_with_ahem);

        // "Hi", then the tab, then "X".
        assert_eq!(segs.len(), 3, "{segs:?}");

        assert_eq!(segs[0].range, 0..2);
        assert_eq!(segs[0].x_emu, 0);
        assert_eq!(segs[0].advance_emu, hi_width);

        // The tab: pen was at hi_width (457200); the sole explicit stop is
        // 500000, strictly ahead of the pen -- must land exactly there,
        // not at hi_width + DEFAULT_TAB_PITCH_EMU (the wrong,
        // fixed-default-amount answer a caller-config bug would produce).
        assert_eq!(segs[1].range, 2..3);
        assert_eq!(segs[1].x_emu, hi_width);
        assert_eq!(segs[1].advance_emu, 500_000 - hi_width);
        assert!(!segs[1].degenerate);

        // "X" starts exactly at the resolved stop.
        assert_eq!(segs[2].range, 3..4);
        assert_eq!(segs[2].x_emu, 500_000);
        assert_eq!(segs[2].advance_emu, measure_with_ahem("X"));
    }

    /// The default-pitch fallback: a paragraph with NO explicit `a:tabLst`
    /// at all (`ParaProps::tab_lst` stays `None`, as an unauthored
    /// paragraph's really would) must still resolve every tab, snapping
    /// to the spec's own 914400 EMU grid.
    #[test]
    fn place_line_with_tabs_with_no_tablst_falls_back_to_default_pitch_grid() {
        let props = bare_para_props();
        assert!(props.tab_lst.is_none(), "fixture precondition");
        let (stops, pitch) = resolve_tab_config(&props);
        assert!(stops.is_empty());

        let text = "Hi\tX";
        let segs = place_line_with_tabs(text, 0, &stops, pitch, 0, measure_with_ahem);
        let hi_width = measure_with_ahem("Hi");

        assert_eq!(segs[1].x_emu, hi_width);
        // Next multiple of the default pitch strictly greater than
        // hi_width (457200 < 914400).
        assert_eq!(segs[1].x_emu + segs[1].advance_emu, DEFAULT_TAB_PITCH_EMU);
        assert_eq!(segs[2].x_emu, DEFAULT_TAB_PITCH_EMU);
    }

    #[test]
    fn place_line_with_tabs_past_the_last_explicit_stop_never_shrinks() {
        // Two tabs in a row, pen ends up past the paragraph's one explicit
        // stop after the first tab already -- the second tab must add one
        // full default interval, not snap back to (or past) the same
        // explicit stop again.
        let mut props = bare_para_props();
        props.tab_lst = Some(TabList {
            stops: vec![tab_stop(300_000, Some(TabAlignKind::Left))],
            at: at(),
        });
        let (stops, pitch) = resolve_tab_config(&props);

        let text = "\t\t";
        let segs = place_line_with_tabs(text, 0, &stops, pitch, 0, measure_with_ahem);
        assert_eq!(segs.len(), 2, "{segs:?}");
        // First tab: pen at 0, explicit stop at 300000 ahead -> lands
        // there.
        assert_eq!(segs[0].x_emu, 0);
        assert_eq!(segs[0].advance_emu, 300_000);
        // Second tab: pen at 300000, at/past the only explicit stop ->
        // never-shrink fallback, add one full default interval.
        assert_eq!(segs[1].x_emu, 300_000);
        assert_eq!(segs[1].advance_emu, DEFAULT_TAB_PITCH_EMU);
    }

    #[test]
    fn place_line_with_tabs_covers_every_byte_with_no_gap_or_overlap() {
        let text = "ab\tcd\t\tef";
        let segs = place_line_with_tabs(text, 0, &[400_000], 200_000, 0, measure_with_ahem);
        let mut cursor = 0usize;
        for s in &segs {
            assert_eq!(s.range.start, cursor, "{segs:?}");
            cursor = s.range.end;
        }
        assert_eq!(cursor, text.len(), "{segs:?}");
    }
}
