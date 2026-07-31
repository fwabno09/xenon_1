//! LR-A3 step 5's greedy first-fit line-fill algorithm (SPEC-04, LR-REQ-7b
//! steps 1-5) and step 6's justification (LR-REQ-8) — the next piece of
//! SPEC-04's paragraph-layout pipeline, built directly on top of
//! [`crate::segment::segment_text`]'s already-landed script+BiDi+break-
//! opportunity join, the same "next piece" continuation
//! [`crate::segment`]'s own doc comment names explicitly ("LR-A3 steps 5-7
//! themselves … that *consumes* this join").
//!
//! **Works over abstract measured tokens, not real shaped glyphs.**
//! [`measure_segmentation`] turns a [`crate::segment::TextSegmentation`]
//! into a flat, ordered [`MeasuredToken`] list by calling a caller-supplied
//! `measure` closure on each break-delimited substring — it does not shape
//! anything itself. Mapping a break's byte offset through to a glyph index
//! in that run's own *shaped* output remains the separate, still-open item
//! [`crate::segment`]'s own doc comment already names; a caller that
//! measures each token by independently re-shaping its own substring (this
//! module's own tests do exactly that, against real fonts) accepts the same
//! cross-token-kerning tradeoff `xenon_core::text`'s own per-run-not-
//! per-paragraph shaping already documents and accepts for the identical
//! reason — this is not a new, lower bar.
//!
//! [`greedy_fill_lines`] implements LR-REQ-7b's own four rules: accumulate
//! integer-EMU advances; emit a line at the *last* break opportunity that
//! still fits; a mandatory break always emits, regardless of remaining
//! width budget; an unbreakable over-wide token (or unbreakable stretch —
//! see [`MeasuredToken::break_after`]'s `None` case) overflows its own line
//! rather than being force-split, with the overflow flagged on
//! [`FilledLine::overflow`] so a caller can record the extent (LR-REQ-7b.4)
//! instead of silently clipping or panicking.
//!
//! [`justify_deltas`] is LR-REQ-8's own "distribute deficit at spaces only,
//! largest-remainder rounding, one pass": given a count of stretchable gaps
//! and a total width deficit, it returns each gap's own extra EMU amount,
//! summing to *exactly* the deficit (integer division's quotient plus a
//! remainder pass, the classic largest-remainder apportionment applied to
//! equal-weight buckets) — never a per-gap float division that could drift
//! from the total under repeated rounding. Which gaps count as "spaces"
//! (LR-REQ-8's own restriction) is the caller's own concern — this function
//! only distributes an already-decided deficit across an already-decided
//! gap count.
//!
//! **Still not landed**: BiDi visual reordering per line (LR-A3 step 5's
//! own "BiDi reorder per line" clause — needs real line boxes, which this
//! module now provides the token-range half of, but the actual UAX #9
//! L1-L4 reorder pass itself is untouched); vertical stacking / line-height
//! (`lnSpc`, App K B.8 — needs real font ascent/descent/lineGap metrics
//! this module has no access to); step 7 (tab stops). **Not wired into any
//! render entry point** — same posture every text-pipeline primitive in
//! this crate has carried so far ([`crate::itemize`], [`crate::bidi`],
//! [`crate::runs`], [`crate::linebreak`], [`crate::segment`] all landed
//! unwired first too).

use crate::linebreak::BreakOpportunity;
use crate::segment::TextSegmentation;
use std::ops::Range;
use unicode_script::Script;

/// One break-delimited span of text, already measured into an EMU advance
/// by the caller's own `measure` closure ([`measure_segmentation`]) — see
/// this module's own doc comment for why measurement is not this module's
/// concern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasuredToken {
    /// Byte range into the original `text` this token covers.
    pub range: Range<usize>,
    /// This token's own already-computed EMU advance (LR-A3 step 3's own
    /// output unit — see `crate::shape::advance_to_emu`).
    pub advance_emu: i64,
    /// The token's own script, carried through from
    /// [`crate::runs::TextRun::script`] unchanged — not consumed by
    /// [`greedy_fill_lines`] itself, but kept so a future BiDi-reorder-per-
    /// line pass has it without re-deriving.
    pub script: Script,
    /// The token's own UAX #9 embedding level, carried through from
    /// [`crate::runs::TextRun::level`] unchanged — same "kept for a future
    /// pass" reasoning as [`Self::script`].
    pub level: u8,
    /// `Some(kind)` when a break opportunity falls at this token's own
    /// trailing edge (this token is a legal place to end a line);
    /// `None` when this token is glued to the one immediately following it
    /// with no legal break in between (e.g. a run with zero interior/
    /// trailing break opportunities at all — [`crate::segment`]'s own
    /// "middle run of a three-run BiDi group with no whitespace or CJK
    /// character at either of its own boundaries" case). A `None` token
    /// can never end a line on its own; [`greedy_fill_lines`] only ever
    /// closes a line at a `Some` token.
    pub break_after: Option<BreakOpportunity>,
}

/// Turn one paragraph's [`TextSegmentation`] into a flat, ordered
/// [`MeasuredToken`] list — one token per run-interior break-delimited
/// span, plus, for any run with unconsumed trailing text (a run whose own
/// break list doesn't reach its `range.end` at all — the "zero break
/// opportunities" case), one further `break_after: None` token covering
/// that whole leftover span, left for [`greedy_fill_lines`] to glue onto
/// whatever follows.
///
/// `measure` is called once per token, on that token's own `&text[range]`
/// substring — a caller may shape it against a real font and sum the
/// resulting glyph advances (this module's own tests do exactly that), or
/// use any other deterministic EMU measure. Empty `text`/segmentation
/// yields an empty `Vec`, the same contract every itemizer in this crate's
/// text pipeline already shares.
#[must_use]
pub fn measure_segmentation(
    text: &str,
    segmentation: &TextSegmentation,
    measure: impl Fn(&str) -> i64,
) -> Vec<MeasuredToken> {
    let mut tokens = Vec::new();
    for run_breaks in &segmentation.runs {
        let mut start = run_breaks.run.range.start;
        for b in &run_breaks.breaks {
            let range = start..b.offset;
            let advance_emu = measure(&text[range.clone()]);
            tokens.push(MeasuredToken {
                range,
                advance_emu,
                script: run_breaks.run.script,
                level: run_breaks.run.level,
                break_after: Some(b.kind),
            });
            start = b.offset;
        }
        if start < run_breaks.run.range.end {
            let range = start..run_breaks.run.range.end;
            let advance_emu = measure(&text[range.clone()]);
            tokens.push(MeasuredToken {
                range,
                advance_emu,
                script: run_breaks.run.script,
                level: run_breaks.run.level,
                break_after: None,
            });
        }
    }
    tokens
}

/// One greedily-filled line: the inclusive range of [`MeasuredToken`]
/// indices it covers, in the token slice [`greedy_fill_lines`] was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilledLine {
    /// First token index this line covers (always `<= last`).
    pub first: usize,
    /// Last token index this line covers, inclusive.
    pub last: usize,
    /// Sum of every covered token's own `advance_emu`.
    pub advance_emu: i64,
    /// `true` when this line's own content already exceeds the requested
    /// max width entirely on its own (LR-REQ-7b.4: "unbreakable over-wide
    /// token overflows with recorded extent") — always because there was
    /// no earlier fitting break to retreat to on this line, never because
    /// greedy accumulation merely filled the width exactly (an exact fit
    /// is not an overflow).
    pub overflow: bool,
}

/// LR-A3 step 5's greedy first-fit fill (LR-REQ-7b steps 1-5): pack
/// `tokens` into [`FilledLine`]s of at most `max_width_emu` each,
/// preferring the *last* legal break that still fits. Empty `tokens`
/// yields an empty `Vec`. `max_width_emu <= 0` is a degenerate box, not a
/// panic (REL-REQ-5) — every break-bearing token becomes its own
/// (overflowing) line.
///
/// Algorithm: walk tokens left to right, accumulating `advance_emu`.
/// Remember the last token seen so far on the current line whose own
/// `break_after` is `Some` *and* whose cumulative advance up to and
/// including it still fits — the candidate retreat point. When the next
/// token would push the running total over budget: if a candidate retreat
/// point exists, close the line there and re-process the current token
/// against a fresh line (it may still overflow *that* line on its own, in
/// which case the "no candidate yet" branch below applies to it); if no
/// candidate exists yet, there is nowhere earlier to break, so the token is
/// accepted anyway (the line is already overflowing) and accumulation
/// continues until an actual break-bearing token is reached, at which point
/// the whole overflowing stretch closes as one line with
/// [`FilledLine::overflow`] set. A `Some(BreakOpportunity::Mandatory)`
/// token that still fits closes its line immediately regardless of
/// remaining budget (mandatory breaks are about content, not width).
#[must_use]
pub fn greedy_fill_lines(tokens: &[MeasuredToken], max_width_emu: i64) -> Vec<FilledLine> {
    let mut lines = Vec::new();
    if tokens.is_empty() {
        return lines;
    }

    let mut line_start = 0usize;
    let mut running: i64 = 0;
    // (token index, running total through it) of the last break-bearing
    // token on the current line whose own cumulative advance still fits.
    let mut last_fit_break: Option<(usize, i64)> = None;

    let mut i = 0usize;
    while i < tokens.len() {
        let next_running = running + tokens[i].advance_emu;

        if next_running > max_width_emu && i > line_start {
            if let Some((break_idx, break_running)) = last_fit_break {
                lines.push(FilledLine {
                    first: line_start,
                    last: break_idx,
                    advance_emu: break_running,
                    overflow: false,
                });
                line_start = break_idx + 1;
                running = 0;
                last_fit_break = None;
                continue; // re-process token i against the fresh line
            }
            // No earlier break to retreat to: this line is already
            // overflowing. Accept the overrun and keep accumulating until
            // an actual break-bearing token closes it, below.
        }

        running = next_running;
        if let Some(kind) = tokens[i].break_after {
            let overflow = running > max_width_emu;
            last_fit_break = if overflow { None } else { Some((i, running)) };
            let mandatory = matches!(kind, BreakOpportunity::Mandatory);
            if overflow || mandatory {
                lines.push(FilledLine {
                    first: line_start,
                    last: i,
                    advance_emu: running,
                    overflow,
                });
                line_start = i + 1;
                running = 0;
                last_fit_break = None;
            }
        }
        i += 1;
    }

    // Defensive trailing line: every real `measure_segmentation` output
    // ends its last token at end-of-text's own Mandatory break (see
    // `crate::linebreak`'s own guarantee), so this normally never fires —
    // kept so a hand-built token list missing that trailing break still
    // never silently drops its own tail content.
    if line_start < tokens.len() {
        let advance_emu: i64 = tokens[line_start..].iter().map(|t| t.advance_emu).sum();
        lines.push(FilledLine {
            first: line_start,
            last: tokens.len() - 1,
            advance_emu,
            overflow: advance_emu > max_width_emu,
        });
    }

    lines
}

/// LR-REQ-8's own justification rule applied to one line: "distribute
/// deficit at spaces only, largest-remainder rounding, one pass". Returns
/// exactly `gap_count` deltas (each the extra EMU width that gap should
/// gain) summing to *exactly* `deficit_emu` — never a per-gap float share
/// that could drift from the total under independent rounding. `gap_count
/// == 0` or `deficit_emu <= 0` (nothing to distribute, or the line already
/// overflows rather than falling short) returns all-zero deltas, never a
/// division by zero or a negative delta.
///
/// Tie-break policy for which gaps receive the extra unit when
/// `deficit_emu` doesn't divide evenly: the first `deficit_emu %
/// gap_count` gaps, in order — a documented, deterministic engine policy
/// (every gap here is an equal-weight bucket before rounding, so "largest
/// remainder" has no other ordering to prefer), the same "arbitrary but
/// deterministic, spec doesn't pin one" posture this engine's fixed 8.0
/// miter limit / `FAUX_ITALIC_SKEW_KX` / double-decoration-offset constants
/// already establish elsewhere.
#[must_use]
pub fn justify_deltas(gap_count: usize, deficit_emu: i64) -> Vec<i64> {
    if gap_count == 0 || deficit_emu <= 0 {
        return vec![0; gap_count];
    }
    let n = gap_count as i64;
    let base = deficit_emu / n;
    let remainder = deficit_emu % n;
    (0..gap_count)
        .map(|idx| {
            if (idx as i64) < remainder {
                base + 1
            } else {
                base
            }
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::segment::segment_text;
    use crate::shape::{advance_to_emu, RustybuzzShaper, Shaper};

    fn token(advance_emu: i64, break_after: Option<BreakOpportunity>) -> MeasuredToken {
        MeasuredToken {
            range: 0..0,
            advance_emu,
            script: Script::Latin,
            level: 0,
            break_after,
        }
    }

    // ---- measure_segmentation -------------------------------------------

    #[test]
    fn measure_segmentation_of_empty_text_yields_zero_tokens() {
        let seg = segment_text("", None);
        assert_eq!(measure_segmentation("", &seg, |s| s.len() as i64), vec![]);
    }

    #[test]
    fn measure_segmentation_gives_one_token_per_break_span_using_the_measure_closure() {
        // "Hello world!" (linebreak.rs's own fixture): break after "Hello "
        // (offset 6, Allowed) and at end of text (offset 12, Mandatory).
        let text = "Hello world!";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, |s| s.len() as i64);
        assert_eq!(
            tokens,
            vec![
                MeasuredToken {
                    range: 0..6,
                    advance_emu: 6,
                    script: Script::Latin,
                    level: 0,
                    break_after: Some(BreakOpportunity::Allowed),
                },
                MeasuredToken {
                    range: 6..12,
                    advance_emu: 6,
                    script: Script::Latin,
                    level: 0,
                    break_after: Some(BreakOpportunity::Mandatory),
                },
            ]
        );
    }

    #[test]
    fn measure_segmentation_gives_a_run_with_no_break_of_its_own_a_glued_none_token() {
        // "Hello שלום 123 world" (runs.rs's/segment.rs's own five-run
        // fixture): the middle run (15..18, "123") has zero break
        // opportunities of its own -- must surface as one `break_after:
        // None` token covering its whole span, not silently dropped and
        // not merged into a neighboring run's own token.
        let text = "Hello שלום 123 world";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, |s| s.len() as i64);
        let glued: Vec<&MeasuredToken> =
            tokens.iter().filter(|t| t.break_after.is_none()).collect();
        assert_eq!(glued.len(), 1, "exactly one glued token: {tokens:?}");
        assert_eq!(glued[0].range, 15..18);
        assert_eq!(glued[0].advance_emu, 3);
        // Every byte of `text` is still covered by exactly one token, in
        // order, with no gap/overlap -- the same tiling invariant every
        // other module in this crate's text pipeline checks.
        let mut cursor = 0usize;
        for t in &tokens {
            assert_eq!(t.range.start, cursor);
            cursor = t.range.end;
        }
        assert_eq!(cursor, text.len());
    }

    #[test]
    fn measure_segmentation_tiles_every_fixture_the_rest_of_this_crate_already_uses() {
        for text in [
            "",
            "plain ascii",
            "Hello world!",
            "abc日本語",
            "שלום 123",
            "Hello שלום 123 world",
            "日本語のテキストです",
            "Supercalifragilisticexpialidocious",
        ] {
            let seg = segment_text(text, None);
            let tokens = measure_segmentation(text, &seg, |s| s.len() as i64);
            let mut cursor = 0usize;
            let mut rebuilt = String::new();
            for t in &tokens {
                assert_eq!(t.range.start, cursor, "gap/overlap in {text:?}: {tokens:?}");
                rebuilt.push_str(&text[t.range.clone()]);
                cursor = t.range.end;
            }
            assert_eq!(cursor, text.len(), "must cover all of {text:?}");
            assert_eq!(rebuilt, text);
        }
    }

    // ---- greedy_fill_lines: synthetic tokens ------------------------------

    #[test]
    fn empty_tokens_yield_zero_lines() {
        assert_eq!(greedy_fill_lines(&[], 1000), vec![]);
    }

    #[test]
    fn tokens_that_all_fit_on_one_line_stay_on_one_line() {
        // Three 100-wide tokens, only the last one break-bearing (e.g. one
        // run with no interior breaks, only a trailing mandatory one) --
        // budget 1000 comfortably fits all three.
        let tokens = vec![
            token(100, None),
            token(100, None),
            token(100, Some(BreakOpportunity::Mandatory)),
        ];
        let lines = greedy_fill_lines(&tokens, 1000);
        assert_eq!(
            lines,
            vec![FilledLine {
                first: 0,
                last: 2,
                advance_emu: 300,
                overflow: false,
            }]
        );
    }

    #[test]
    fn greedy_fill_breaks_at_the_last_break_that_still_fits() {
        // Four 100-wide words each followed by an Allowed break, budget
        // 250: "word word " (200) fits, a third would make 300 > 250, so
        // the line closes after the *second* word, not the first.
        let tokens = vec![
            token(100, Some(BreakOpportunity::Allowed)),
            token(100, Some(BreakOpportunity::Allowed)),
            token(100, Some(BreakOpportunity::Allowed)),
            token(100, Some(BreakOpportunity::Mandatory)),
        ];
        let lines = greedy_fill_lines(&tokens, 250);
        assert_eq!(
            lines,
            vec![
                FilledLine {
                    first: 0,
                    last: 1,
                    advance_emu: 200,
                    overflow: false,
                },
                FilledLine {
                    first: 2,
                    last: 3,
                    advance_emu: 200,
                    overflow: false,
                },
            ],
            "{lines:?}"
        );
    }

    #[test]
    fn a_mandatory_break_closes_its_line_even_with_budget_to_spare() {
        let tokens = vec![
            token(10, Some(BreakOpportunity::Mandatory)),
            token(10, Some(BreakOpportunity::Mandatory)),
        ];
        let lines = greedy_fill_lines(&tokens, 1_000_000);
        assert_eq!(
            lines,
            vec![
                FilledLine {
                    first: 0,
                    last: 0,
                    advance_emu: 10,
                    overflow: false,
                },
                FilledLine {
                    first: 1,
                    last: 1,
                    advance_emu: 10,
                    overflow: false,
                },
            ],
            "a mandatory break must close its own line regardless of remaining budget: {lines:?}"
        );
    }

    #[test]
    fn a_single_unbreakable_over_wide_token_overflows_its_own_line() {
        // LR-REQ-7b.4: one token wider than the whole box, with nowhere
        // earlier to retreat to, must still emit (not panic, not silently
        // clip) with `overflow: true`.
        let tokens = vec![token(5000, Some(BreakOpportunity::Allowed))];
        let lines = greedy_fill_lines(&tokens, 100);
        assert_eq!(
            lines,
            vec![FilledLine {
                first: 0,
                last: 0,
                advance_emu: 5000,
                overflow: true,
            }]
        );
    }

    #[test]
    fn an_over_wide_token_in_the_middle_does_not_corrupt_the_surrounding_fitting_lines() {
        // fits(50) then one 5000-wide overflow token, then fits(50) again
        // -- the overflow must not swallow either neighbor, and normal
        // fill must resume cleanly afterward.
        let tokens = vec![
            token(50, Some(BreakOpportunity::Allowed)),
            token(5000, Some(BreakOpportunity::Allowed)),
            token(50, Some(BreakOpportunity::Mandatory)),
        ];
        let lines = greedy_fill_lines(&tokens, 100);
        assert_eq!(
            lines,
            vec![
                FilledLine {
                    first: 0,
                    last: 0,
                    advance_emu: 50,
                    overflow: false,
                },
                FilledLine {
                    first: 1,
                    last: 1,
                    advance_emu: 5000,
                    overflow: true,
                },
                FilledLine {
                    first: 2,
                    last: 2,
                    advance_emu: 50,
                    overflow: false,
                },
            ],
            "{lines:?}"
        );
    }

    #[test]
    fn a_glued_none_token_cannot_end_a_line_on_its_own_even_when_it_alone_would_fit() {
        // Two glued (break_after: None) 40-wide tokens followed by a
        // 40-wide break-bearing one, budget 60: the first glued token
        // alone (40) fits under 60, but must NOT become its own line --
        // there is no break opportunity there. The line can only close at
        // index 2 (the first `Some`), even though the cumulative total by
        // then (120) exceeds the budget -- an unbreakable stretch, same
        // "nowhere earlier to retreat to" rule as a single over-wide token.
        let tokens = vec![
            token(40, None),
            token(40, None),
            token(40, Some(BreakOpportunity::Allowed)),
        ];
        let lines = greedy_fill_lines(&tokens, 60);
        assert_eq!(
            lines,
            vec![FilledLine {
                first: 0,
                last: 2,
                advance_emu: 120,
                overflow: true,
            }],
            "{lines:?}"
        );
    }

    #[test]
    fn zero_or_negative_max_width_never_panics_every_break_bearing_token_gets_its_own_line() {
        let tokens = vec![
            token(1, Some(BreakOpportunity::Allowed)),
            token(1, Some(BreakOpportunity::Mandatory)),
        ];
        for degenerate_width in [0, -1, -1000] {
            let lines = greedy_fill_lines(&tokens, degenerate_width);
            assert_eq!(lines.len(), 2, "width {degenerate_width}: {lines:?}");
            assert!(
                lines.iter().all(|l| l.overflow),
                "width {degenerate_width}: {lines:?}"
            );
        }
    }

    #[test]
    fn every_token_index_is_covered_by_exactly_one_line_in_order_property_style() {
        let cases: Vec<(Vec<MeasuredToken>, i64)> = vec![
            (
                vec![
                    token(30, Some(BreakOpportunity::Allowed)),
                    token(30, Some(BreakOpportunity::Allowed)),
                    token(30, Some(BreakOpportunity::Allowed)),
                    token(30, Some(BreakOpportunity::Mandatory)),
                ],
                50,
            ),
            (
                vec![
                    token(200, Some(BreakOpportunity::Allowed)),
                    token(10, None),
                    token(10, Some(BreakOpportunity::Mandatory)),
                ],
                15,
            ),
            (vec![token(1, Some(BreakOpportunity::Mandatory))], 1_000),
        ];
        for (tokens, width) in cases {
            let lines = greedy_fill_lines(&tokens, width);
            let mut cursor = 0usize;
            for l in &lines {
                assert_eq!(l.first, cursor, "gap/overlap: {lines:?}");
                assert!(l.last >= l.first);
                cursor = l.last + 1;
            }
            assert_eq!(cursor, tokens.len(), "must cover every token: {lines:?}");
        }
    }

    // ---- greedy_fill_lines: real shaped advances --------------------------

    /// Shape `s` against a real font (Ahem — every glyph exactly one em
    /// wide, `shape.rs`'s own tests already establish this) and sum its
    /// glyphs' own EMU advances at a fixed 18pt — a real, if independently-
    /// re-shaped-per-token (see this module's own doc comment for that
    /// tradeoff), measurement.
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
    fn real_shaped_text_through_segment_text_and_measure_segmentation_wraps_at_a_real_word_boundary(
    ) {
        // "Hello world" in Ahem, 18pt: each of the two 5-letter words is
        // exactly 5 ems wide (Ahem's own defining property), the space is
        // one more em. Pick a max width just under two words' combined
        // width so only the first word fits.
        let text = "Hello world";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, measure_with_ahem);
        let one_word_emu = measure_with_ahem("Hello");
        let lines = greedy_fill_lines(&tokens, one_word_emu + one_word_emu / 2);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(!lines[0].overflow && !lines[1].overflow);
        // Reconstruct each line's own text from its own token range and
        // confirm the wrap actually happened at the real word boundary,
        // not mid-word.
        let line_text = |l: &FilledLine| -> String {
            tokens[l.first..=l.last]
                .iter()
                .map(|t| &text[t.range.clone()])
                .collect()
        };
        assert_eq!(line_text(&lines[0]), "Hello ");
        assert_eq!(line_text(&lines[1]), "world");
    }

    #[test]
    fn real_shaped_multi_script_paragraph_still_tiles_and_fits_after_fill() {
        // "Hello שלום 123 world" (the five-run script+BiDi fixture) through
        // the real Ahem-shaped pipeline end to end, generous width (every
        // line must fit, none overflow) -- proves the whole
        // segment_text -> measure_segmentation -> greedy_fill_lines chain
        // runs on genuinely mixed-script/BiDi text without panicking or
        // dropping content.
        let text = "Hello שלום 123 world";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, measure_with_ahem);
        let whole_line_emu: i64 = tokens.iter().map(|t| t.advance_emu).sum();
        let lines = greedy_fill_lines(&tokens, whole_line_emu * 2);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(!lines[0].overflow);
        let rebuilt: String = tokens[lines[0].first..=lines[0].last]
            .iter()
            .map(|t| &text[t.range.clone()])
            .collect();
        assert_eq!(
            rebuilt, text,
            "no content dropped or reordered by the fill pass"
        );
    }

    // ---- justify_deltas ----------------------------------------------------

    #[test]
    fn justify_deltas_of_zero_gaps_or_nonpositive_deficit_is_all_zero() {
        assert_eq!(justify_deltas(0, 1000), Vec::<i64>::new());
        assert_eq!(justify_deltas(3, 0), vec![0, 0, 0]);
        assert_eq!(justify_deltas(3, -50), vec![0, 0, 0]);
    }

    #[test]
    fn justify_deltas_divides_evenly_when_it_divides_evenly() {
        assert_eq!(justify_deltas(4, 400), vec![100, 100, 100, 100]);
    }

    #[test]
    fn justify_deltas_gives_the_remainder_to_the_first_gaps_and_sums_to_the_exact_deficit() {
        // 400 / 3 = 133 remainder 1 -- exactly one gap (the first) gets
        // the extra unit, the rest get the floor.
        let deltas = justify_deltas(3, 400);
        assert_eq!(deltas, vec![134, 133, 133]);
        assert_eq!(
            deltas.iter().sum::<i64>(),
            400,
            "must sum to the exact deficit, never drift"
        );
    }

    #[test]
    fn justify_deltas_sums_to_the_exact_deficit_for_a_range_of_awkward_divisions() {
        for gap_count in 1usize..=11 {
            for deficit_emu in [1i64, 7, 100, 9999, 1_000_003] {
                let deltas = justify_deltas(gap_count, deficit_emu);
                assert_eq!(deltas.len(), gap_count);
                assert_eq!(
                    deltas.iter().sum::<i64>(),
                    deficit_emu,
                    "gap_count={gap_count} deficit_emu={deficit_emu}: {deltas:?}"
                );
                assert!(
                    deltas.iter().all(|&d| d >= 0),
                    "no gap may ever get a negative delta: {deltas:?}"
                );
                let (max, min) = (*deltas.iter().max().unwrap(), *deltas.iter().min().unwrap());
                assert!(
                    max - min <= 1,
                    "largest-remainder rounding must keep every gap within one EMU of every \
                     other: {deltas:?}"
                );
            }
        }
    }
}
