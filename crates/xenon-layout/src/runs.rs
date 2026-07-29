//! Joining [`crate::itemize::itemize_by_script`]'s script runs with
//! [`crate::bidi::itemize_by_bidi_level`]'s BiDi-level runs into the one
//! combined run set SPEC-04's LR-A3 step 2 actually asks for: "Itemize runs
//! by (script via UAX #24 properties, direction via UAX #9 levels, resolved
//! face via LR-A4) --- LR-REQ-4/5." [`itemize_text_runs`] computes the
//! common refinement of the two independently-partitioned run sets -- a
//! boundary in *either* input forces a boundary in the joined output, so
//! every [`TextRun`] has both one constant script and one constant BiDi
//! level across its own range. Both [`crate::itemize::itemize_by_script`]
//! and [`crate::bidi::itemize_by_bidi_level`] already flagged this exact
//! join as the missing piece in their own doc comments (dep-intake-005/006);
//! this module is that piece.
//!
//! **Still not landed here**, the same "primitive, not yet a full pipeline"
//! posture every text-pipeline module in this engine has carried so far:
//! LR-A4 face resolution -- the parenthetical's third clause -- needs the
//! still-deferred, human-owned font-bundling decision (its own boundaries
//! would join in here too, as a third partition, once that decision lands);
//! and BiDi's own L1-L4 *visual reordering* (needs real line boxes, LR-A3
//! steps 4-7, same gap [`crate::bidi`]'s own doc comment already names).
//! **Not wired into any render entry point yet** -- proven at the library
//! level only, same posture [`crate::itemize`] and [`crate::bidi`] both
//! currently carry.

use crate::bidi::{itemize_by_bidi_level, ParaLevelSource};
use crate::itemize::itemize_by_script;
use unicode_script::Script;

/// One maximal byte range of the input `&str` with both a single constant
/// UAX #9 embedding level and a single constant UAX #24 script -- the
/// common refinement of [`crate::bidi::BidiRun`]'s own ranges and
/// [`crate::itemize::ScriptRun`]'s own ranges. `range` is always a byte
/// range whose ends fall on real UTF-8 char boundaries (both inputs already
/// guarantee this on their own ranges; a common refinement of two
/// char-boundary-respecting partitions can only ever cut at points both
/// already agree are legal).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRun {
    /// Byte range into the original `text` passed to [`itemize_text_runs`].
    pub range: std::ops::Range<usize>,
    /// The run's resolved UAX #9 embedding level -- see
    /// [`crate::bidi::BidiRun::level`].
    pub level: u8,
    /// The run's resolved UAX #24 script -- see
    /// [`crate::itemize::ScriptRun::script`].
    pub script: Script,
}

/// The full result of joining one paragraph's script and BiDi itemization
/// into LR-A3 step 2's own combined run set (LR-REQ-4/5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextItemization {
    /// The paragraph's own base embedding level -- see
    /// [`crate::bidi::BidiItemization::para_level`].
    pub para_level: u8,
    /// Where `para_level` came from -- see
    /// [`crate::bidi::BidiItemization::para_level_source`].
    pub para_level_source: ParaLevelSource,
    /// `text`'s maximal same-script-and-same-level byte ranges, in order,
    /// tiling `text` exactly with no gap or overlap (empty `text` yields an
    /// empty `Vec`, the same contract both inputs already share).
    pub runs: Vec<TextRun>,
}

/// Join one paragraph's script itemization
/// ([`crate::itemize::itemize_by_script`]) with its BiDi itemization
/// ([`crate::bidi::itemize_by_bidi_level`]) into LR-A3 step 2's own full run
/// set (LR-REQ-4/5). `explicit_rtl` is forwarded verbatim to
/// `itemize_by_bidi_level` (see its own doc comment for exactly what it
/// means and how the paragraph's base level is derived from it).
///
/// Algorithm: a standard sorted two-partition merge (the same shape as a
/// merge-join over two sorted interval lists) -- walk both run sets in
/// lockstep, and at each step emit a joined run ending at whichever of the
/// two current input runs ends first, carrying that position's script and
/// level. Both `itemize_by_script` and `itemize_by_bidi_level` share the
/// same "empty text -> empty runs; non-empty text -> runs that fully tile
/// it, in order, with no gap or overlap" contract, which is exactly what
/// this merge needs to never index past either `Vec`'s own end while
/// `pos < text.len()`.
#[must_use]
pub fn itemize_text_runs(text: &str, explicit_rtl: Option<bool>) -> TextItemization {
    let bidi = itemize_by_bidi_level(text, explicit_rtl);
    let scripts = itemize_by_script(text);

    let mut runs = Vec::new();
    let mut bi = 0usize;
    let mut si = 0usize;
    let mut pos = 0usize;
    while pos < text.len() {
        while bidi.runs[bi].range.end <= pos {
            bi += 1;
        }
        while scripts[si].range.end <= pos {
            si += 1;
        }
        let end = bidi.runs[bi].range.end.min(scripts[si].range.end);
        runs.push(TextRun {
            range: pos..end,
            level: bidi.runs[bi].level,
            script: scripts[si].script,
        });
        pos = end;
    }

    TextItemization {
        para_level: bidi.para_level,
        para_level_source: bidi.para_level_source,
        runs,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// General tiling-invariant helper, the same shape both
    /// `itemize_by_script`'s and `itemize_by_bidi_level`'s own equivalent
    /// tests already use.
    fn assert_tiles_exactly(text: &str, runs: &[TextRun]) {
        let mut cursor = 0usize;
        let mut rebuilt = String::new();
        for run in runs {
            assert_eq!(
                run.range.start, cursor,
                "gap/overlap before {:?} in {text:?}",
                run.range
            );
            rebuilt.push_str(&text[run.range.clone()]);
            cursor = run.range.end;
        }
        assert_eq!(cursor, text.len(), "runs must cover all of {text:?}");
        assert_eq!(rebuilt, text, "runs must reconstruct {text:?} exactly");
    }

    #[test]
    fn empty_text_itemizes_to_zero_runs() {
        let result = itemize_text_runs("", None);
        assert_eq!(result.para_level, 0);
        assert_eq!(
            result.para_level_source,
            ParaLevelSource::FirstStrongHeuristic
        );
        assert_eq!(result.runs, Vec::new());
    }

    #[test]
    fn single_script_single_level_text_joins_to_exactly_one_run() {
        let text = "Hello World";
        let result = itemize_text_runs(text, None);
        assert_eq!(
            result.runs,
            vec![TextRun {
                range: 0..text.len(),
                level: 0,
                script: Script::Latin,
            }]
        );
    }

    #[test]
    fn a_script_only_boundary_with_no_bidi_boundary_still_splits_the_joined_runs() {
        // "abc日本語" is entirely level-0 (Latin and Han are both strong-LTR,
        // so itemize_by_bidi_level reports one flat run) but two scripts --
        // empirically probed (a scratch, deleted-after-use example) before
        // this assertion was written. The joined run set must still split
        // at the pure script boundary even though BiDi alone never would.
        let text = "abc日本語";
        let result = itemize_text_runs(text, None);
        assert_eq!(
            result.runs,
            vec![
                TextRun {
                    range: 0..3,
                    level: 0,
                    script: Script::Latin,
                },
                TextRun {
                    range: 3..text.len(),
                    level: 0,
                    script: Script::Han,
                },
            ]
        );
        assert_tiles_exactly(text, &result.runs);
    }

    #[test]
    fn a_bidi_only_boundary_with_no_script_boundary_still_splits_the_joined_runs() {
        // "שלום 123" is one flat Hebrew script run (the trailing space and
        // digits are Script::Common, attaching backward to the preceding
        // explicit Hebrew run per itemize_by_script's own documented rule)
        // but two BiDi levels: the Hebrew word itself resolves to level 1,
        // and the European-number digits resolve to level 2 (UAX #9's own
        // EN-in-RTL-context rule) -- empirically probed before this
        // assertion was written. The joined run set must still split at the
        // pure BiDi boundary even though script itemization alone never
        // would, and both runs keep the same Hebrew script.
        let text = "שלום 123";
        let result = itemize_text_runs(text, None);
        assert_eq!(result.para_level, 1);
        assert_eq!(
            result.runs,
            vec![
                TextRun {
                    range: 0..9,
                    level: 1,
                    script: Script::Hebrew,
                },
                TextRun {
                    range: 9..text.len(),
                    level: 2,
                    script: Script::Hebrew,
                },
            ]
        );
        assert_tiles_exactly(text, &result.runs);
    }

    #[test]
    fn a_mixed_paragraph_joins_to_more_runs_than_either_input_produces_alone() {
        // "Hello שלום 123 world" (empirically probed, scratch example,
        // before this assertion was written):
        //   bidi runs:   [0..6 lvl0]["Hello "] [6..15 lvl1]["שלום "]
        //                [15..18 lvl2]["123"] [18..24 lvl0][" world"]  (4 runs)
        //   script runs: [0..6 Latin]["Hello "] [6..19 Hebrew]["שלום 123 "]
        //                [19..24 Latin]["world"]                       (3 runs)
        // The two boundary sets don't coincide (bidi breaks at 18, script
        // breaks at 19) so the joined run set has 5 runs -- strictly more
        // than either input alone -- including a one-character run (the
        // space at 18..19) whose script (Hebrew, inherited from the
        // preceding script run) and level (0, inherited from the following
        // bidi run) are each driven by a *different* one of the two inputs,
        // proving this is a genuine independent join, not just one input's
        // boundaries relabeled with the other's values.
        let text = "Hello שלום 123 world";
        let result = itemize_text_runs(text, None);
        assert_eq!(result.para_level, 0);
        assert_eq!(
            result.para_level_source,
            ParaLevelSource::FirstStrongHeuristic
        );
        assert_eq!(
            result.runs,
            vec![
                TextRun {
                    range: 0..6,
                    level: 0,
                    script: Script::Latin,
                },
                TextRun {
                    range: 6..15,
                    level: 1,
                    script: Script::Hebrew,
                },
                TextRun {
                    range: 15..18,
                    level: 2,
                    script: Script::Hebrew,
                },
                TextRun {
                    range: 18..19,
                    level: 0,
                    script: Script::Hebrew,
                },
                TextRun {
                    range: 19..24,
                    level: 0,
                    script: Script::Latin,
                },
            ],
            "joined runs: {:?}",
            result.runs
        );
        assert_tiles_exactly(text, &result.runs);
    }

    #[test]
    fn explicit_rtl_provenance_passes_through_the_join_unchanged() {
        // Reuses itemize_by_bidi_level's own "explicit override raises
        // plain Latin text to a uniform level-two run" case (bidi.rs's own
        // test); script itemization contributes no extra boundary here
        // (the whole string is one Latin run), so the joined result is
        // still exactly one run, now at level 2 with Explicit provenance.
        let text = "Hello World";
        let result = itemize_text_runs(text, Some(true));
        assert_eq!(result.para_level, 1);
        assert_eq!(result.para_level_source, ParaLevelSource::Explicit);
        assert_eq!(
            result.runs,
            vec![TextRun {
                range: 0..text.len(),
                level: 2,
                script: Script::Latin,
            }]
        );
    }

    #[test]
    fn runs_exactly_tile_the_input_with_no_gap_or_overlap_property_style() {
        // The same general invariant itemize_by_script's and
        // itemize_by_bidi_level's own equivalent tests each check,
        // applied to the join.
        for (text, explicit_rtl) in [
            ("", None),
            ("plain ascii", None),
            ("abc日本語", None),
            ("שלום 123", None),
            ("Hello שלום 123 world", None),
            ("abcשלום123xyz", None),
            ("日本語שלום", None),
            ("Hello World", Some(true)),
            ("שלום עולם", Some(false)),
        ] {
            let result = itemize_text_runs(text, explicit_rtl);
            assert_tiles_exactly(text, &result.runs);
        }
    }

    #[test]
    fn every_run_range_falls_on_a_real_char_boundary() {
        // Same reasoning as itemize_by_script's/itemize_by_bidi_level's own
        // equivalent tests: a bad byte-range would panic on slicing, not
        // just assert wrong.
        let text = "café שלום 日本語 123";
        let result = itemize_text_runs(text, None);
        for run in &result.runs {
            let _ = &text[run.range.clone()]; // panics on a bad boundary
        }
    }
}
