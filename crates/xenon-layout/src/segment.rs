//! Joining [`crate::linebreak::enumerate_break_opportunities`]'s UAX #14
//! break opportunities onto [`crate::runs::itemize_text_runs`]'s
//! already-joined script+BiDi run set -- exactly the "joining these break
//! opportunities with the already-landed script+BiDi run set" gap
//! dep-intake-007's own commit note (and [`crate::runs`]'s and
//! [`crate::linebreak`]'s own doc comments) named as the next piece of
//! SPEC-04's LR-A3.
//!
//! [`segment_text`] does **not** re-split a [`crate::runs::TextRun`] at an
//! interior break point -- a run stays the shaping engine's own atomic
//! unit (LR-A3 step 3 shapes one run at a time; splitting it further just
//! because a line *could* break inside it risks a different glyph
//! sequence than shaping the run whole, the same reason a HarfBuzz-style
//! shaper never re-splits a script/direction run at a line-break
//! candidate). Instead, each run keeps its own byte range unchanged and
//! gains the ordered subset of break opportunities that fall inside it (or
//! at its own trailing edge) -- exactly the association LR-A3 step 5's
//! greedy fill needs: given a candidate break, which run (and so which
//! shaped glyphs, script, and BiDi level) does it belong to.
//!
//! **Still not landed**: mapping a break's byte offset through to a glyph
//! index in that run's own shaped output (needs real shaped runs from
//! [`crate::shape`] and its own cluster map -- [`crate::linebreak`]'s own
//! doc comment already flagged this); LR-A3 steps 5-7 themselves (the
//! actual greedy fill/justify/tabs/vertical-stack that *consumes* this
//! join); LR-A4 face resolution (blocked on the deferred font-bundling
//! decision); spec16.tex's own additional kinsoku tailoring beyond the
//! bare UAX #14 algorithm ([`crate::linebreak`]'s own still-open item,
//! unaffected by this join). **Not wired into any render entry point** --
//! same posture every text-pipeline primitive in this crate carries so
//! far.

use crate::bidi::ParaLevelSource;
use crate::linebreak::{enumerate_break_opportunities, LineBreakOpportunity};
use crate::runs::{itemize_text_runs, TextRun};

/// One [`TextRun`] plus the UAX #14 break opportunities that fall inside
/// it -- see this module's own doc comment for exactly which offset each
/// run "owns" and why every break lands on exactly one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunBreaks {
    /// Unchanged from [`itemize_text_runs`]'s own output -- this join
    /// never re-splits or re-labels a run.
    pub run: TextRun,
    /// In byte-offset order, every break whose own offset satisfies
    /// `run.range.start < offset <= run.range.end`. May be empty (a run
    /// can have zero interior/trailing break opportunities, e.g. the
    /// middle run of a three-run BiDi group with no whitespace or CJK
    /// character at either of its own boundaries).
    pub breaks: Vec<LineBreakOpportunity>,
}

/// Full result of joining one paragraph's script+BiDi run set with its
/// UAX #14 break opportunities -- the continuation of
/// [`crate::runs::TextItemization`] once break-opportunity enumeration
/// ([`enumerate_break_opportunities`]) is folded in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSegmentation {
    /// See [`crate::runs::TextItemization::para_level`].
    pub para_level: u8,
    /// See [`crate::runs::TextItemization::para_level_source`].
    pub para_level_source: ParaLevelSource,
    /// Each entry's own `run.range` still exactly tiles `text`, in order,
    /// with no gap or overlap -- unaffected by this join (see this
    /// module's own doc comment for why runs are never re-split at a break
    /// point). Empty `text` yields an empty `Vec`, the same contract every
    /// itemizer in this crate already shares.
    pub runs: Vec<RunBreaks>,
}

/// Join `text`'s script+BiDi run set ([`itemize_text_runs`]) with its UAX
/// #14 break opportunities ([`enumerate_break_opportunities`]).
///
/// Algorithm: every break's own offset `o` satisfies `run.range.start < o
/// <= run.range.end` for **exactly one** run in the run set, because the
/// runs are non-overlapping and fully tile `text`: an interior break has
/// `start < o < end` trivially; a break exactly at a run boundary (`o ==
/// end`) satisfies the condition for the run ending there, but fails the
/// *next* run's own `start < o` (since that run's `start == o`) -- so a
/// boundary-coincident break always attributes to the earlier run, never
/// both and never neither. A single forward-only pointer walk over the
/// (both byte-offset-sorted) run list and break list suffices; `text`
/// itself is only threaded through to the two functions being joined, not
/// otherwise inspected here.
#[must_use]
pub fn segment_text(text: &str, explicit_rtl: Option<bool>) -> TextSegmentation {
    let itemization = itemize_text_runs(text, explicit_rtl);
    let breaks = enumerate_break_opportunities(text);

    let mut runs: Vec<RunBreaks> = itemization
        .runs
        .into_iter()
        .map(|run| RunBreaks {
            run,
            breaks: Vec::new(),
        })
        .collect();

    let mut ri = 0usize;
    for b in breaks {
        while runs[ri].run.range.end < b.offset {
            ri += 1;
        }
        runs[ri].breaks.push(b);
    }

    TextSegmentation {
        para_level: itemization.para_level,
        para_level_source: itemization.para_level_source,
        runs,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::linebreak::BreakOpportunity;
    use unicode_script::Script;

    #[test]
    fn empty_text_segments_to_zero_runs() {
        let result = segment_text("", None);
        assert_eq!(result.para_level, 0);
        assert_eq!(result.runs, Vec::new());
    }

    #[test]
    fn a_single_run_paragraph_gets_every_break_opportunity_attached() {
        // "Hello world!" (linebreak.rs's own fixture): one Latin/level-0
        // run, two break opportunities -- both belong to the one run since
        // there is nowhere else for them to go.
        let text = "Hello world!";
        let result = segment_text(text, None);
        assert_eq!(
            result.runs,
            vec![RunBreaks {
                run: TextRun {
                    range: 0..12,
                    level: 0,
                    script: Script::Latin,
                },
                breaks: vec![
                    LineBreakOpportunity {
                        offset: 6,
                        kind: BreakOpportunity::Allowed,
                    },
                    LineBreakOpportunity {
                        offset: 12,
                        kind: BreakOpportunity::Mandatory,
                    },
                ],
            }]
        );
    }

    #[test]
    fn a_break_exactly_at_a_run_boundary_attributes_to_the_earlier_run_only() {
        // "abc日本語" (empirically probed, scratch example, before this
        // assertion was written): a pure script boundary at offset 3
        // (Latin -> Han, runs.rs's own test fixture) coincides exactly
        // with a real UAX #14 break opportunity at that same offset. The
        // boundary-coincident break must land on the *first* run's own
        // trailing entry, not the second run's leading one, and not both.
        let text = "abc日本語";
        let result = segment_text(text, None);
        assert_eq!(
            result.runs,
            vec![
                RunBreaks {
                    run: TextRun {
                        range: 0..3,
                        level: 0,
                        script: Script::Latin,
                    },
                    breaks: vec![LineBreakOpportunity {
                        offset: 3,
                        kind: BreakOpportunity::Allowed,
                    }],
                },
                RunBreaks {
                    run: TextRun {
                        range: 3..12,
                        level: 0,
                        script: Script::Han,
                    },
                    breaks: vec![
                        LineBreakOpportunity {
                            offset: 6,
                            kind: BreakOpportunity::Allowed,
                        },
                        LineBreakOpportunity {
                            offset: 9,
                            kind: BreakOpportunity::Allowed,
                        },
                        LineBreakOpportunity {
                            offset: 12,
                            kind: BreakOpportunity::Mandatory,
                        },
                    ],
                },
            ]
        );
    }

    #[test]
    fn a_run_with_no_break_opportunity_of_its_own_gets_an_empty_list() {
        // "Hello שלום 123 world" (runs.rs's own five-run fixture,
        // empirically probed here for its break opportunities): the middle
        // run (15..18, the European-number digits "123") has no break
        // opportunity at its own start, inside it, or at its own end --
        // the next break (at 19) belongs to the run after it. A join that
        // silently attributed every break to the "nearest" run instead of
        // the precise s<o<=e rule would get this one wrong.
        let text = "Hello שלום 123 world";
        let result = segment_text(text, None);
        assert_eq!(result.para_level, 0);
        assert_eq!(
            result.runs,
            vec![
                RunBreaks {
                    run: TextRun {
                        range: 0..6,
                        level: 0,
                        script: Script::Latin,
                    },
                    breaks: vec![LineBreakOpportunity {
                        offset: 6,
                        kind: BreakOpportunity::Allowed,
                    }],
                },
                RunBreaks {
                    run: TextRun {
                        range: 6..15,
                        level: 1,
                        script: Script::Hebrew,
                    },
                    breaks: vec![LineBreakOpportunity {
                        offset: 15,
                        kind: BreakOpportunity::Allowed,
                    }],
                },
                RunBreaks {
                    run: TextRun {
                        range: 15..18,
                        level: 2,
                        script: Script::Hebrew,
                    },
                    breaks: vec![],
                },
                RunBreaks {
                    run: TextRun {
                        range: 18..19,
                        level: 0,
                        script: Script::Hebrew,
                    },
                    breaks: vec![LineBreakOpportunity {
                        offset: 19,
                        kind: BreakOpportunity::Allowed,
                    }],
                },
                RunBreaks {
                    run: TextRun {
                        range: 19..24,
                        level: 0,
                        script: Script::Latin,
                    },
                    breaks: vec![LineBreakOpportunity {
                        offset: 24,
                        kind: BreakOpportunity::Mandatory,
                    }],
                },
            ]
        );
    }

    /// General round-trip/tiling property, the same style every other
    /// itemizer in this crate already checks: flattening every run's own
    /// breaks back out, in order, must reproduce
    /// `enumerate_break_opportunities(text)` exactly (no break lost,
    /// duplicated, or reordered by the join), and every run's own `range`
    /// must still exactly tile `text`.
    fn assert_join_is_lossless_and_tiles(text: &str, explicit_rtl: Option<bool>) {
        let result = segment_text(text, explicit_rtl);
        let expected_breaks = enumerate_break_opportunities(text);

        let flattened: Vec<LineBreakOpportunity> = result
            .runs
            .iter()
            .flat_map(|rb| rb.breaks.iter().copied())
            .collect();
        assert_eq!(
            flattened, expected_breaks,
            "flattened per-run breaks must reproduce enumerate_break_opportunities exactly for {text:?}"
        );

        let mut cursor = 0usize;
        for rb in &result.runs {
            assert_eq!(
                rb.run.range.start, cursor,
                "run ranges must still tile {text:?} with no gap/overlap"
            );
            cursor = rb.run.range.end;
            for b in &rb.breaks {
                assert!(
                    rb.run.range.start < b.offset && b.offset <= rb.run.range.end,
                    "break {b:?} must satisfy start < offset <= end for its own run {:?} in {text:?}",
                    rb.run.range
                );
            }
        }
        assert_eq!(cursor, text.len(), "runs must cover all of {text:?}");
    }

    #[test]
    fn the_join_is_lossless_and_tiles_property_style() {
        for (text, explicit_rtl) in [
            ("", None),
            ("plain ascii", None),
            ("abc日本語", None),
            ("שלום 123", None),
            ("Hello שלום 123 world", None),
            ("Hello world!", None),
            ("日本語のテキストです", None),
            ("a\u{200B}b", None),
            ("Supercalifragilisticexpialidocious", None),
            ("Hello World", Some(true)),
            ("שלום עולם", Some(false)),
        ] {
            assert_join_is_lossless_and_tiles(text, explicit_rtl);
        }
    }
}
