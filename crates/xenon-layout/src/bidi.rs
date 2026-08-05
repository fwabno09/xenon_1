//! BiDi (UAX #9) paragraph-embedding-level resolution (SPEC-04 LR-A9 step
//! 2; LR-REQ-4/5; App K B.1's "BiDi" row -> `unicode-bidi`, dep-intake 006,
//! `docs/decisions/dep-intake-006-unicode-bidi.md`).
//!
//! Same "deliberately narrow first slice" posture every other text-pipeline
//! primitive in this engine has taken so far ([`crate::itemize::
//! itemize_by_script`]'s script-only scope, [`crate::shape::
//! advance_to_emu`]'s glyph-level-only scope, …): [`itemize_by_bidi_level`]
//! resolves one paragraph's own base embedding level (LR-A9 step 2's own
//! "RTL iff `@rtl="1"` or first-strong heuristic when unset — flag recorded
//! in provenance") and splits its text into maximal same-embedding-level
//! byte ranges via the full UAX #9 explicit + weak + neutral + implicit
//! resolution steps (X1-I2), delegated entirely to `unicode-bidi` rather
//! than reimplemented — this engine only owns the paragraph-level base-
//! direction policy (spec-mandated attribute-or-heuristic choice) and the
//! byte-range run-splitting on top of the crate's own resolved levels.
//!
//! **Not landed here**: L1 (the line-edge trailing-whitespace/segment-
//! separator level reset) and L3/L4 (combining-character reordering;
//! bracket/paren mirroring). [`itemize_by_bidi_level`]'s own runs remain
//! pre-line, resolution-only — exactly the same "primitive exists, not
//! yet a full pipeline" scope [`crate::itemize`]'s own doc comment already
//! carries for script — and this module itself is still **not wired into
//! any render entry point** — proven at the library level only.
//!
//! **L2 (the actual visual reordering) is landed, elsewhere**: LR-A3 step
//! 4's own "BiDi reorder per line" step needed real line boxes to reorder
//! within, which did not exist when this module was first written — it
//! now does ([`crate::fill::greedy_fill_lines`]'s [`crate::fill::
//! FilledLine`]), and [`crate::fill::visual_order`]/[`crate::fill::
//! visual_line_token_runs`] apply UAX #9 Rule L2 to one already-filled
//! line's own tokens, consuming exactly the per-byte-range `level` this
//! module resolves (via [`crate::runs::TextRun::level`]/[`crate::fill::
//! MeasuredToken::level`], carried through unchanged from here). This
//! module's own job stays the same either way: paragraph-level base-
//! direction policy and per-byte-range level resolution, not reordering.
//!
//! A caller assembling the full LR-A3 step-2 run set still has to
//! intersect these byte ranges with [`crate::itemize::itemize_by_script`]'s
//! own script ranges and LR-A4 face-resolution boundaries once the latter
//! exists (needs the still-open, human-facing font-bundling decision) —
//! not attempted here, same division of labor dep-intake-005 already
//! established between script and BiDi.

use unicode_bidi::{get_base_direction_full, BidiInfo, Direction, Level};

/// Where a paragraph's own base embedding level came from (LR-A1 step 7's
/// "record provenance" requirement, applied to LR-A9 step 2's own
/// attribute-or-heuristic choice).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParaLevelSource {
    /// The paragraph carried an explicit `a:pPr@rtl` value (`"1"` or
    /// `"0"`), passed in as [`itemize_by_bidi_level`]'s own
    /// `explicit_rtl: Some(_)` argument.
    Explicit,
    /// No `@rtl` attribute was present; the level was derived from the
    /// paragraph's own first strong (`L`/`R`/`AL`) character per UAX #9
    /// rules P2/P3, defaulting to LTR (level 0) when the paragraph
    /// contains no strong character at all (digits/punctuation/whitespace
    /// only, or empty text).
    FirstStrongHeuristic,
}

/// One maximal same-embedding-level byte range of the input `&str` (post
/// UAX #9 explicit/weak/neutral/implicit resolution, X1-I2 — pre-line,
/// pre-reorder; see this module's own doc comment). `range` is always a
/// byte-range whose ends fall on real UTF-8 char boundaries: `unicode-bidi`
/// documents that a multi-byte character's own resolved level is repeated
/// across every one of its own bytes, so a level change between adjacent
/// bytes can only ever occur exactly at a char boundary, never mid-
/// codepoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BidiRun {
    /// Byte range into the original `text` passed to
    /// [`itemize_by_bidi_level`].
    pub range: std::ops::Range<usize>,
    /// The run's resolved UAX #9 embedding level (0 = base LTR level;
    /// odd = RTL; higher values nest deeper explicit/isolate overrides).
    pub level: u8,
}

/// The full result of resolving one paragraph's BiDi state (SPEC-04 LR-A9
/// step 2): its own base embedding level plus that level's provenance, and
/// the paragraph's own text split into maximal same-level runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BidiItemization {
    /// The paragraph's own base embedding level: 0 (LTR) or 1 (RTL) —
    /// always exactly one of these two, never a deeper value, because
    /// [`itemize_by_bidi_level`] always derives it from either an explicit
    /// `@rtl` boolean or the plain (non-isolate-nested) UAX #9 P2/P3
    /// heuristic, both of which only ever produce the base level 0 or 1.
    pub para_level: u8,
    /// Where `para_level` came from.
    pub para_level_source: ParaLevelSource,
    /// `text`'s maximal same-embedding-level byte ranges, in order,
    /// tiling `text` exactly with no gap or overlap (empty `text` yields
    /// an empty `Vec`, consistent with
    /// [`crate::itemize::itemize_by_script`]'s own empty-input contract).
    pub runs: Vec<BidiRun>,
}

/// Resolve one paragraph's BiDi state per SPEC-04 LR-A9 step 2 (LR-REQ-4/5):
/// `explicit_rtl` mirrors `a:pPr@rtl` (`ST_OnOff`) — `Some(true)`/
/// `Some(false)` when the attribute is present (`"1"`/`"0"` already parsed
/// by the caller), `None` when it is absent, in which case the paragraph's
/// base level is derived from its own first strong character (UAX #9
/// P2/P3) instead.
///
/// The base level, however obtained, is then forced as `unicode-bidi`'s own
/// `default_para_level` for the *entire* input in one `BidiInfo::new` call
/// — deliberately, not merely for convenience: `unicode-bidi` itself
/// re-splits on any embedded Unicode paragraph-separator character (UAX #9
/// class `B` — a literal `\n`, `\r`, U+2029, U+001C-1E, or U+0085) and, left
/// to its own `default_para_level: None` heuristic, would derive **each**
/// resulting sub-paragraph's own base level independently — but this
/// engine's own `Paragraph` (one `a:p`) is the unit LR-A9 resolves a single
/// base level for, regardless of whether its assembled run text happens to
/// contain a stray `B`-class control character (soft line breaks are
/// authored as separate `a:br` elements, never embedded control bytes in
/// run text, under normal authoring — but nothing in the XML schema
/// actually forbids one, so this is a real edge case, not a hypothetical
/// one). Forcing one explicit `Level` up front — using
/// [`unicode_bidi::get_base_direction_full`] for the heuristic case
/// specifically, which (unlike a plain per-substring P2/P3 read) keeps
/// scanning *past* an embedded separator when the text before it has no
/// strong character of its own, per its own documented contract — keeps
/// every internal sub-paragraph pinned to the same single, correctly-
/// derived base level, verified empirically (not assumed) against
/// `unicode-bidi` 0.3.18's real behavior before this function was written
/// (see dep-intake-006's own verification section).
#[must_use]
pub fn itemize_by_bidi_level(text: &str, explicit_rtl: Option<bool>) -> BidiItemization {
    let (para_level, para_level_source) = match explicit_rtl {
        Some(true) => (Level::rtl(), ParaLevelSource::Explicit),
        Some(false) => (Level::ltr(), ParaLevelSource::Explicit),
        None => {
            let level = if get_base_direction_full(text) == Direction::Rtl {
                Level::rtl()
            } else {
                // UAX #9 P3: no strong character anywhere in the paragraph
                // (`Direction::Mixed`, `get_base_direction_full`'s own
                // documented "neutral/unknown" case) defaults to LTR, same
                // as a genuinely LTR-first paragraph (`Direction::Ltr`).
                Level::ltr()
            };
            (level, ParaLevelSource::FirstStrongHeuristic)
        }
    };

    let bidi_info = BidiInfo::new(text, Some(para_level));

    let mut runs: Vec<BidiRun> = Vec::new();
    let mut levels = bidi_info.levels.iter().enumerate();
    if let Some((_, &first)) = levels.next() {
        let mut run_start = 0usize;
        let mut run_level = first;
        for (byte_pos, &lvl) in levels {
            if lvl != run_level {
                runs.push(BidiRun {
                    range: run_start..byte_pos,
                    level: run_level.number(),
                });
                run_start = byte_pos;
                run_level = lvl;
            }
        }
        runs.push(BidiRun {
            range: run_start..text.len(),
            level: run_level.number(),
        });
    }

    BidiItemization {
        para_level: para_level.number(),
        para_level_source,
        runs,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_resolves_zero_runs_and_defaults_to_ltr_via_the_heuristic() {
        let result = itemize_by_bidi_level("", None);
        assert_eq!(result.para_level, 0);
        assert_eq!(
            result.para_level_source,
            ParaLevelSource::FirstStrongHeuristic
        );
        assert_eq!(result.runs, Vec::new());
    }

    #[test]
    fn empty_text_with_an_explicit_rtl_override_still_reports_rtl_provenance_and_zero_runs() {
        let result = itemize_by_bidi_level("", Some(true));
        assert_eq!(result.para_level, 1);
        assert_eq!(result.para_level_source, ParaLevelSource::Explicit);
        assert_eq!(result.runs, Vec::new());
    }

    #[test]
    fn pure_latin_text_heuristically_resolves_ltr_as_a_single_level_zero_run() {
        let text = "Hello World";
        let result = itemize_by_bidi_level(text, None);
        assert_eq!(result.para_level, 0);
        assert_eq!(
            result.para_level_source,
            ParaLevelSource::FirstStrongHeuristic
        );
        assert_eq!(
            result.runs,
            vec![BidiRun {
                range: 0..text.len(),
                level: 0,
            }]
        );
    }

    #[test]
    fn pure_hebrew_text_heuristically_resolves_rtl_as_a_single_level_one_run() {
        // Empirically probed (dep-intake-006's own verification section),
        // not assumed: a plain Hebrew phrase with an internal space
        // resolves as one uniform level-1 run, the whitespace included.
        let text = "שלום עולם";
        let result = itemize_by_bidi_level(text, None);
        assert_eq!(result.para_level, 1);
        assert_eq!(
            result.para_level_source,
            ParaLevelSource::FirstStrongHeuristic
        );
        assert_eq!(
            result.runs,
            vec![BidiRun {
                range: 0..text.len(),
                level: 1,
            }]
        );
    }

    #[test]
    fn digits_only_text_has_no_strong_character_and_defaults_to_ltr_per_uax9_p3() {
        let text = "12345";
        let result = itemize_by_bidi_level(text, None);
        assert_eq!(result.para_level, 0);
        assert_eq!(
            result.para_level_source,
            ParaLevelSource::FirstStrongHeuristic
        );
        assert_eq!(
            result.runs,
            vec![BidiRun {
                range: 0..text.len(),
                level: 0,
            }]
        );
    }

    #[test]
    fn an_explicit_rtl_override_raises_plain_latin_text_to_a_uniform_level_two_run() {
        // Empirically probed: forcing the RTL base level onto a purely
        // Latin (strong-L) paragraph raises every byte's own resolved
        // level to 2 (the next even level above the odd RTL base 1),
        // representing an embedded LTR run inside the forced-RTL
        // paragraph -- not left at level 0, and not left at the base
        // level 1 either.
        let text = "Hello World";
        let result = itemize_by_bidi_level(text, Some(true));
        assert_eq!(result.para_level, 1);
        assert_eq!(result.para_level_source, ParaLevelSource::Explicit);
        assert_eq!(
            result.runs,
            vec![BidiRun {
                range: 0..text.len(),
                level: 2,
            }]
        );
    }

    #[test]
    fn an_explicit_ltr_override_lowers_the_paragraph_level_of_hebrew_text_but_its_runs_stay_rtl() {
        // Empirically probed: forcing the LTR base level onto a purely
        // Hebrew (strong-R) paragraph reports para_level 0, but the
        // actual byte-level resolution still raises the Hebrew text
        // itself to level 1 (an embedded RTL run inside the forced-LTR
        // paragraph) -- provenance and per-run levels are genuinely
        // different questions.
        let text = "שלום עולם";
        let result = itemize_by_bidi_level(text, Some(false));
        assert_eq!(result.para_level, 0);
        assert_eq!(result.para_level_source, ParaLevelSource::Explicit);
        assert_eq!(
            result.runs,
            vec![BidiRun {
                range: 0..text.len(),
                level: 1,
            }]
        );
    }

    #[test]
    fn mixed_hebrew_digits_and_latin_resolves_the_paragraph_level_from_the_first_strong_character_and_splits_into_multiple_runs(
    ) {
        // The paragraph's own first strong character is Hebrew (R), so
        // the *paragraph* level is 1 even though the text also contains
        // an embedded Latin word -- provenance is heuristic either way.
        let text = "שלום 123 world";
        let result = itemize_by_bidi_level(text, None);
        assert_eq!(result.para_level, 1);
        assert_eq!(
            result.para_level_source,
            ParaLevelSource::FirstStrongHeuristic
        );
        assert!(
            result.runs.len() > 1,
            "a paragraph mixing Hebrew, digits, and Latin must not resolve as one flat run: {:?}",
            result.runs
        );
        assert_eq!(
            result.runs.first().map(|r| r.level),
            Some(1),
            "the paragraph opens on its own Hebrew (RTL) text: {:?}",
            result.runs
        );
        assert_eq!(
            result.runs.last().map(|r| r.level),
            Some(2),
            "the paragraph closes on its embedded Latin (LTR-in-RTL) word: {:?}",
            result.runs
        );
    }

    #[test]
    fn an_all_neutral_first_line_does_not_stop_the_heuristic_from_finding_a_later_strong_character()
    {
        // The real reason this module uses `get_base_direction_full`
        // rather than a naive "read unicode-bidi's own first paragraph's
        // level" shortcut: a plain per-substring P2/P3 read of just
        // "123\n" (digits only, no strong character) would default to
        // LTR per rule P3 -- but this whole string is *one* xenon
        // `Paragraph`, and its first (and only) strong character is the
        // Hebrew text after the embedded newline, so the correct base
        // level for the paragraph as a whole is RTL. Empirically
        // confirmed via `get_base_direction_full` before writing this
        // assertion (dep-intake-006's own verification section), not
        // assumed from the crate's prose doc comment alone.
        let text = "123\nשלום";
        let result = itemize_by_bidi_level(text, None);
        assert_eq!(result.para_level, 1);
        assert_eq!(
            result.para_level_source,
            ParaLevelSource::FirstStrongHeuristic
        );
    }

    #[test]
    fn an_explicit_override_forces_every_internal_sub_paragraph_across_an_embedded_separator_to_the_same_base(
    ) {
        // Left to unicode-bidi's own default_para_level: None heuristic,
        // an embedded Unicode paragraph-separator character splits the
        // text into *independently* re-detected sub-paragraphs --
        // empirically confirmed (dep-intake-006's own verification
        // section): "abc" alone resolves LTR/level 0, "שלום" alone
        // resolves RTL/level 1, entirely independently of each other.
        // This engine's own LR-A9 paragraph unit is the whole xenon
        // `Paragraph`, so an explicit `a:pPr@rtl="1"` override must win
        // for *all* of it, not just whichever internal sub-paragraph
        // `unicode-bidi` happens to process first: the Latin prefix must
        // itself be raised to level 2 (an LTR run embedded inside the
        // forced-RTL paragraph), not left at its own auto-detected
        // level 0 -- proving the forced level actually propagates through
        // `BidiInfo::new`'s own resolution, not merely through this
        // function's separately-reported `para_level` scalar.
        let text = "abc\nשלום";
        let result = itemize_by_bidi_level(text, Some(true));
        assert_eq!(result.para_level, 1);
        assert_eq!(result.para_level_source, ParaLevelSource::Explicit);
        assert_eq!(
            result.runs.first().map(|r| r.level),
            Some(2),
            "the Latin prefix must be forced under the RTL override, not left at its own independently-detected level 0: {:?}",
            result.runs
        );
    }

    #[test]
    fn runs_exactly_tile_the_input_with_no_gap_or_overlap_property_style() {
        // The same general invariant `itemize_by_script`'s own equivalent
        // test checks, applied to every case above plus a few more.
        for (text, explicit_rtl) in [
            ("", None),
            ("plain ascii", None),
            ("שלום עולם", None),
            ("שלום 123 world", None),
            ("Hello\nשלום", None),
            ("123\nשלום", None),
            ("Hello World", Some(true)),
            ("שלום עולם", Some(false)),
            ("abc\nשלום", Some(true)),
        ] {
            let result = itemize_by_bidi_level(text, explicit_rtl);
            let mut cursor = 0usize;
            let mut rebuilt = String::new();
            for run in &result.runs {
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
    }

    #[test]
    fn every_run_range_falls_on_a_real_char_boundary() {
        // Same reasoning as itemize_by_script's own equivalent test: a
        // bad byte-range would panic on slicing, not just assert wrong.
        let text = "café שלום 日本語";
        let result = itemize_by_bidi_level(text, None);
        for run in &result.runs {
            let _ = &text[run.range.clone()]; // panics on a bad boundary
        }
    }
}
