//! Script itemization (SPEC-04 LR-A3 step 2's script half; LR-REQ-4/5;
//! App K B.1's "Script, segmentation" row -> `unicode-script`, dep-intake
//! 005, `docs/decisions/dep-intake-005-unicode-script.md`).
//!
//! **Deliberately narrow first slice**, the same posture every other
//! "first slice" in this engine has taken (the `Shaper` seam's own
//! single-run/LTR-only scope, [`crate::shape::advance_to_emu`]'s
//! glyph-level-only scope, …): [`itemize_by_script`] splits a run of text
//! into maximal same-[`Script`] byte ranges per UAX #24, using the
//! standard "Common/Inherited/Unknown characters extend whichever
//! explicit-script run surrounds them" rule (the same rule ICU's own
//! `UScriptRun` API and HarfBuzz's own itemizers use for the common case).
//! LR-A3 step 2 in full also needs UAX #9 BiDi (direction) and LR-A4 face
//! resolution joined into the same run boundaries — **neither lands
//! here**: BiDi is a separate, much larger algorithm (needs its own
//! `unicode-bidi` dependency intake, not yet done — see
//! `docs/dependency-intake.md`'s "still pending" list) and face
//! resolution needs the FontSet/production-font decision this project has
//! deliberately deferred to a human (see dep-intake-004's own
//! "Consequences" section). This module's own runs are therefore
//! script-only; a caller building the full LR-A3 step-2 run set still
//! needs to intersect these ranges with BiDi levels and resolved-face
//! boundaries once those exist. **Not wired into any render entry point
//! yet** — proven at the library level only, the same posture
//! [`crate::shape`] and its own `advance_to_emu` currently carry.
//!
//! Paired-character script inheritance (UAX #24 §5.1's recommendation
//! that e.g. a closing parenthesis take the script of its matching
//! opening one, so `"(汉)"` doesn't get a spurious three-way script split
//! around the punctuation) is **not** implemented — `Common`/`Inherited`/
//! `Unknown` characters here always attach by forward/backward adjacency
//! only, never by bracket-pairing. Flagged, not attempted this round: the
//! pairing table adds real complexity for a benefit this engine's own
//! renderer (which does not yet paint any text at all) cannot observe
//! yet.

use unicode_script::Script;

/// One maximal same-script byte range of the input `&str` (see this
/// module's own doc comment for exactly what "script" does and does not
/// account for). `range` is always a valid UTF-8 char boundary pair
/// (derived from `char_indices`), never a mid-codepoint split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptRun {
    /// Byte range into the original `text` passed to [`itemize_by_script`].
    pub range: std::ops::Range<usize>,
    /// The run's resolved script. `Script::Common` both for genuinely
    /// `Common`-script runs (e.g. all-digit/punctuation text) and for the
    /// degenerate case where the whole input contains no character with
    /// an explicit (non-`Common`/`Inherited`/`Unknown`) script at all.
    pub script: Script,
}

/// Split `text` into maximal same-[`Script`] runs (UAX #24; SPEC-04 LR-A3
/// step 2's script half, LR-REQ-4/5).
///
/// Algorithm (the standard "Common/Inherited/Unknown extends the
/// surrounding explicit-script run" rule, not full UAX #24 §5.1 bracket
/// pairing — see this module's own doc comment): scan `text` character by
/// character; a `Common`/`Inherited`/`Unknown`-script character never
/// itself forces a run boundary — it silently extends whatever run it
/// falls inside (leading neutrals attach to the *following* explicit-
/// script run; trailing/interior neutrals stay attached to the
/// *preceding* one). A boundary is drawn only where one explicit script
/// value is immediately followed by a *different* explicit script value.
/// A run that never contains any explicit-script character at all
/// (all-neutral input, including the empty string's own zero runs)
/// resolves to `Script::Common`.
///
/// Empty input returns an empty `Vec` (no zero-length run is ever
/// emitted) — consistent with [`crate::shape::Shaper::shape`]'s own
/// "empty in, empty (not degenerate-single-entry) out" contract.
#[must_use]
pub fn itemize_by_script(text: &str) -> Vec<ScriptRun> {
    if text.is_empty() {
        return Vec::new();
    }

    let mut runs: Vec<ScriptRun> = Vec::new();
    let mut run_start = 0usize;
    // None: only Common/Inherited/Unknown seen so far in the current run
    // (still open to being retroactively claimed by the next explicit
    // script). Some(s): the run's own resolved explicit script.
    let mut run_script: Option<Script> = None;

    for (byte_pos, ch) in text.char_indices() {
        let script = Script::from(ch);
        let is_neutral = matches!(script, Script::Common | Script::Inherited | Script::Unknown);
        if is_neutral {
            continue;
        }
        match run_script {
            None => run_script = Some(script),
            Some(current) if current == script => {}
            Some(_) => {
                runs.push(ScriptRun {
                    range: run_start..byte_pos,
                    script: run_script.unwrap_or(Script::Common),
                });
                run_start = byte_pos;
                run_script = Some(script);
            }
        }
    }

    runs.push(ScriptRun {
        range: run_start..text.len(),
        script: run_script.unwrap_or(Script::Common),
    });
    runs
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_itemizes_to_zero_runs() {
        assert_eq!(itemize_by_script(""), Vec::new());
    }

    #[test]
    fn pure_ascii_text_is_one_latin_run_spanning_the_whole_string() {
        let text = "Hello World";
        let runs = itemize_by_script(text);
        assert_eq!(
            runs,
            vec![ScriptRun {
                range: 0..text.len(),
                script: Script::Latin,
            }]
        );
    }

    #[test]
    fn pure_digits_and_punctuation_is_one_common_run() {
        let text = "123 456!";
        let runs = itemize_by_script(text);
        assert_eq!(
            runs,
            vec![ScriptRun {
                range: 0..text.len(),
                script: Script::Common,
            }]
        );
    }

    #[test]
    fn latin_then_han_splits_into_two_runs_at_the_real_script_boundary() {
        let text = "Hello世界";
        let runs = itemize_by_script(text);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].script, Script::Latin);
        assert_eq!(&text[runs[0].range.clone()], "Hello");
        assert_eq!(runs[1].script, Script::Han);
        assert_eq!(&text[runs[1].range.clone()], "世界");
    }

    #[test]
    fn leading_common_characters_merge_forward_into_the_following_run() {
        // Standard UAX #24 practice (ICU's own UScriptRun does this too):
        // characters before the first explicit script attach forward,
        // not their own separate "Common" run.
        let text = "  Hello";
        let runs = itemize_by_script(text);
        assert_eq!(
            runs,
            vec![ScriptRun {
                range: 0..text.len(),
                script: Script::Latin,
            }]
        );
    }

    #[test]
    fn trailing_and_interior_common_characters_stay_attached_to_the_preceding_run() {
        // The comma+space between "Hello" and "world" is Common; it must
        // stay part of the Latin run, not force a spurious boundary --
        // and the Han run afterward is exactly where the real boundary
        // is expected.
        let text = "Hello, 世界";
        let runs = itemize_by_script(text);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].script, Script::Latin);
        assert_eq!(&text[runs[0].range.clone()], "Hello, ");
        assert_eq!(runs[1].script, Script::Han);
        assert_eq!(&text[runs[1].range.clone()], "世界");
    }

    #[test]
    fn three_way_script_switch_with_attached_digits_produces_exactly_three_runs() {
        let text = "abc123日本語xyz";
        let runs = itemize_by_script(text);
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].script, Script::Latin);
        assert_eq!(&text[runs[0].range.clone()], "abc123");
        assert_eq!(runs[1].script, Script::Han);
        assert_eq!(&text[runs[1].range.clone()], "日本語");
        assert_eq!(runs[2].script, Script::Latin);
        assert_eq!(&text[runs[2].range.clone()], "xyz");
    }

    #[test]
    fn runs_exactly_tile_the_input_with_no_gap_or_overlap_property_style() {
        // A general invariant, checked against several real multi-script
        // strings rather than just the hand-picked cases above:
        // concatenating every run's own slice must reconstruct the
        // original text exactly, and each run's start must equal the
        // previous run's own end (no gap, no overlap, no reordering).
        for text in [
            "",
            "plain ascii",
            "Hello, 世界! Привет мир 123.",
            "  leading and trailing common  ",
            "アイウエオkatakana日本語Latinمرحبا",
        ] {
            let runs = itemize_by_script(text);
            let mut cursor = 0usize;
            let mut rebuilt = String::new();
            for run in &runs {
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
        // Multi-byte UTF-8 correctness: a byte-oriented off-by-one would
        // panic on this slice (Rust panics on a non-char-boundary str
        // index), so simply performing every slice below is itself the
        // assertion, not just its result.
        let text = "café日本語Ω";
        let runs = itemize_by_script(text);
        for run in &runs {
            let _ = &text[run.range.clone()]; // panics on a bad boundary
        }
        assert!(text.is_char_boundary(0) && text.is_char_boundary(text.len()));
    }
}
