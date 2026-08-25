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
//! **BiDi visual reordering per line, the L1/L2 half**: [`visual_order`]
//! (UAX #9 Rule L2, delegated to [`unicode_bidi::BidiInfo::reorder_visual`])
//! and [`visual_line_token_runs`] (the [`FilledLine`]-token-range-shaped
//! application of it a caller building painted entries actually needs) now
//! close LR-A3 step 5's own "BiDi reorder per line" clause — the exact gap
//! this module's own doc comment previously named as still open once real
//! line boxes existed. **Still not landed, named plainly rather than
//! silently half-done**: UAX #9 Rule L1 (trailing-whitespace/segment-
//! separator level reset at a line edge) and Rules L3/L4 (combining-
//! character reordering; character mirroring for brackets/parens in RTL
//! text) — none of the three are attempted here. Nor is a reordered RTL
//! token's own *internal* glyph order corrected: [`visual_order`]/
//! [`visual_line_token_runs`] only reorder which already-shaped token (or
//! token group) appears *where* along a line, never re-shape one — an
//! RTL run's own interior glyph sequence is still whatever
//! [`crate::shape::RustybuzzShaper::shape`]'s own hardcoded
//! `rustybuzz::Direction::LeftToRight` produced for it (that module's own
//! doc comment, and dep-intake-006/007's own follow-up work, name fixing
//! shape()'s own direction handling as a separate, larger, deliberately
//! deferred ticket). Vertical stacking / line-height (`lnSpc`, App K B.8 —
//! needs real font ascent/descent/lineGap metrics this module has no
//! access to) also remains unimplemented. Step 7 (tab stops, LR-A10) now
//! has its own position-resolution primitive, [`crate::tabs`] -- see that
//! module's own doc comment for exactly what it covers (explicit
//! `a:tabLst`/`@defTabSz` position resolution against real tab-bearing
//! text) and what it does not yet (per-stop `@algn` placement; wiring
//! into this module's own [`measure_segmentation`]/[`greedy_fill_lines`]
//! upstream of it -- a literal `'\t'` reaching those two today is still
//! just measured as ordinary text by whatever `measure` closure the
//! caller supplies, not yet hard-segmented and routed through the tab
//! engine). **Not
//! wired into any render entry point from *this* module's own
//! perspective** — same posture every text-pipeline primitive in this
//! crate has carried so far ([`crate::itemize`], [`crate::bidi`],
//! [`crate::runs`], [`crate::linebreak`], [`crate::segment`] all landed
//! unwired first too) — though as of this pass, `xenon_core::render`'s own
//! `wrap_single_run_paragraph`/`wrap_multi_run_paragraph` *do* call
//! [`visual_line_token_runs`] directly, for the lines they themselves
//! already produce (see that crate's own doc comments for the further,
//! honestly-scoped restriction that only a paragraph which already needs
//! to wrap goes through that call at all — a paragraph short enough to
//! fit its shape on one line still takes the pre-existing, unreordered
//! fast path, unchanged by this pass).
//!
//! **Trailing spaces hang.** SPEC-04's own Line-break class reference
//! table (`specs/spec04.tex`), the "SP" row, quoted verbatim: "the
//! canonical opportunity provider; trailing spaces hang (do not count
//! toward line width --- observed PowerPoint behavior, capture-linked)".
//! [`MeasuredToken::trailing_space_emu`] carries each token's own trailing
//! run of UAX #14 class-SP codepoints' measured width (`0` when the token
//! does not end in one); [`greedy_fill_lines`] excludes exactly that
//! amount both from the fit test that decides whether a candidate break
//! point still fits and from the width it reports on the [`FilledLine`]
//! it closes there. Before this, a line whose own visible text fit the
//! box exactly, with only its own trailing word-space spilling a few EMU
//! into the margin, would wrap one word earlier than real PowerPoint does
//! — this is the fix. The exclusion applies only to whichever token ends
//! up closing a line: a trailing-space-bearing token that turns out *not*
//! to end the line (more content follows it on the same line) keeps its
//! space fully counted, because a space with visible content after it on
//! the same line is an ordinary inter-word gap, not one hanging past the
//! margin. [`trailing_space_advance_emu`]/[`trailing_space_byte_start`]
//! are `pub` so a caller building its own [`MeasuredToken`] list outside
//! [`measure_segmentation`] — `xenon_core::render`'s own
//! `measure_paragraph_tokens`, which cannot call `measure_segmentation`
//! itself because it needs each token's own *absolute* byte range to
//! measure per-run sub-pieces (that function's own doc comment explains
//! why) — computes this field identically rather than reimplementing the
//! UAX #14 SP-class scan a second time (see each function's own doc
//! comment for which one fits a `&str`-measure vs. a range-measure
//! caller).

use crate::linebreak::BreakOpportunity;
use crate::segment::TextSegmentation;
use std::ops::Range;
use unicode_bidi::{BidiInfo, Level};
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
    /// How much of `advance_emu` is a trailing run of UAX #14 class-SP
    /// codepoints at this token's own end (`0` when it doesn't end in
    /// one) — SPEC-04's own Line-break class reference table, the "SP"
    /// row's own "trailing spaces hang (do not count toward line width)"
    /// (see this module's own doc comment for the full quote). Always in
    /// `0..=advance_emu` ([`trailing_space_advance_emu`]'s own clamp).
    /// [`greedy_fill_lines`] subtracts this from a token's own
    /// contribution to a line's *reported and fit-tested* width exactly
    /// when that token ends the line; it stays fully counted while more
    /// content still follows it on the same line — a trailing space that
    /// isn't actually at a line's own edge is an ordinary, visible
    /// inter-word gap, not one hanging past the margin.
    pub trailing_space_emu: i64,
    /// The token's own script, carried through from
    /// [`crate::runs::TextRun::script`] unchanged — not consumed by
    /// [`greedy_fill_lines`] itself (still kept only for a caller's own
    /// possible future use; no per-script reordering or shaping decision
    /// in this crate reads it yet).
    pub script: Script,
    /// The token's own UAX #9 embedding level, carried through from
    /// [`crate::runs::TextRun::level`] unchanged. Not read by
    /// [`greedy_fill_lines`] itself (line-*filling* is level-agnostic —
    /// width is width regardless of direction), but now consumed by
    /// [`visual_line_token_runs`], this module's own BiDi-reorder-per-line
    /// application of [`visual_order`] over one already-filled
    /// [`FilledLine`]'s own token range.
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

/// SPEC-04's own Line-break class reference table (`specs/spec04.tex`),
/// the "SP" row: `unicode_linebreak::BreakClass::Space` is exactly UAX
/// #14's own SP class (the pinned `unicode-linebreak` crate's own source
/// spells the variant out as `Space`; UAX #14's own two-letter
/// abbreviation for the identical class is "SP" — same class, this is
/// just the crate's own naming for it).
fn is_trailing_space_class(c: char) -> bool {
    unicode_linebreak::break_property(u32::from(c)) == unicode_linebreak::BreakClass::Space
}

/// The byte offset within `s` where its own trailing run of
/// [`is_trailing_space_class`] codepoints begins — `s.len()` (an empty
/// trailing range) when `s` does not end in one at all, `0` when `s` is
/// entirely such codepoints.
///
/// `pub` (unlike [`is_trailing_space_class`]) so a caller whose own
/// `measure` closure is range-based rather than substring-based —
/// `xenon_core::render`'s own `measure_paragraph_tokens`, which measures
/// by *absolute* byte range into a shared `para_text` because a token can
/// span a run boundary (that function's own doc comment explains why) —
/// can still find the split point with this same UAX #14 SP-class scan
/// and then apply its own `measure` to the resulting sub-range, without
/// needing [`trailing_space_advance_emu`]'s `&str`-measure-specific
/// signature.
#[must_use]
pub fn trailing_space_byte_start(s: &str) -> usize {
    let mut start = s.len();
    for (i, c) in s.char_indices().rev() {
        if is_trailing_space_class(c) {
            start = i;
        } else {
            break;
        }
    }
    start
}

/// One token's own trailing-space width for
/// [`MeasuredToken::trailing_space_emu`] (SPEC-04's "SP" row, quoted in
/// full on this module's own doc comment): `0` when `token_text` does not
/// end in a run of UAX #14 class-SP codepoints, otherwise `measure`
/// applied to just that trailing run — clamped to `0..=token_advance_emu`
/// so a caller's own possibly-adversarial `measure` closure (REL-REQ-5)
/// can never hand [`greedy_fill_lines`] a trailing width that exceeds the
/// token's own full advance.
///
/// `pub` for any other caller with a genuinely `&str`-shaped `measure`
/// closure building its own [`MeasuredToken`] list outside
/// [`measure_segmentation`] (a range-based caller instead wants
/// [`trailing_space_byte_start`] directly — see that function's own doc
/// comment).
#[must_use]
pub fn trailing_space_advance_emu(
    token_text: &str,
    token_advance_emu: i64,
    measure: &impl Fn(&str) -> i64,
) -> i64 {
    let trail_start = trailing_space_byte_start(token_text);
    if trail_start == token_text.len() {
        return 0;
    }
    measure(&token_text[trail_start..]).clamp(0, token_advance_emu.max(0))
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
/// text pipeline already shares. Each token's own
/// [`MeasuredToken::trailing_space_emu`] is computed via
/// [`trailing_space_advance_emu`] against this same `measure` closure.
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
            let trailing_space_emu =
                trailing_space_advance_emu(&text[range.clone()], advance_emu, &measure);
            tokens.push(MeasuredToken {
                range,
                advance_emu,
                trailing_space_emu,
                script: run_breaks.run.script,
                level: run_breaks.run.level,
                break_after: Some(b.kind),
            });
            start = b.offset;
        }
        if start < run_breaks.run.range.end {
            let range = start..run_breaks.run.range.end;
            let advance_emu = measure(&text[range.clone()]);
            let trailing_space_emu =
                trailing_space_advance_emu(&text[range.clone()], advance_emu, &measure);
            tokens.push(MeasuredToken {
                range,
                advance_emu,
                trailing_space_emu,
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
    /// Sum of every covered token's own `advance_emu`, minus the closing
    /// (`last`) token's own [`MeasuredToken::trailing_space_emu`] —
    /// SPEC-04's own "SP" row: "trailing spaces hang (do not count toward
    /// line width)" (see this module's own doc comment for the full
    /// quote). This is the line's own *visible* extent: what LR-A5's fit
    /// test and a `wrap="none"` block's own natural width should both
    /// measure against, not the raw sum including a hanging trailing
    /// space.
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
///
/// **Trailing spaces hang** (SPEC-04's "SP" row, this module's own doc
/// comment): every fit test below compares a token's own cumulative
/// *visible* width — `running - tokens[i].trailing_space_emu` — against
/// `max_width_emu`, not the raw running total, and [`FilledLine::advance_emu`]
/// is always that visible width at the line's own closing token. A token
/// that is accepted onto a line this way but does *not* end up closing it
/// (more content follows on the same line) is unaffected: `running`
/// itself always carries the token's full, untrimmed advance forward, so
/// a trailing space with visible content after it on the same line counts
/// in full, exactly as an ordinary inter-word gap should.
#[must_use]
pub fn greedy_fill_lines(tokens: &[MeasuredToken], max_width_emu: i64) -> Vec<FilledLine> {
    let mut lines = Vec::new();
    if tokens.is_empty() {
        return lines;
    }

    let mut line_start = 0usize;
    let mut running: i64 = 0;
    // (token index, visible running total through it -- trailing space
    // already excluded) of the last break-bearing token on the current
    // line whose own cumulative visible advance still fits.
    let mut last_fit_break: Option<(usize, i64)> = None;

    let mut i = 0usize;
    while i < tokens.len() {
        let next_running = running + tokens[i].advance_emu;
        let next_visible = next_running - tokens[i].trailing_space_emu;

        if next_visible > max_width_emu && i > line_start {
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
            let visible = running - tokens[i].trailing_space_emu;
            let overflow = visible > max_width_emu;
            last_fit_break = if overflow { None } else { Some((i, visible)) };
            let mandatory = matches!(kind, BreakOpportunity::Mandatory);
            if overflow || mandatory {
                lines.push(FilledLine {
                    first: line_start,
                    last: i,
                    advance_emu: visible,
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
        let raw_advance_emu: i64 = tokens[line_start..].iter().map(|t| t.advance_emu).sum();
        let advance_emu = raw_advance_emu - tokens[tokens.len() - 1].trailing_space_emu;
        lines.push(FilledLine {
            first: line_start,
            last: tokens.len() - 1,
            advance_emu,
            overflow: advance_emu > max_width_emu,
        });
    }

    lines
}

/// UAX #9 [Rule L2](https://www.unicode.org/reports/tr9/#L2) — quoted
/// directly: *"From the highest level found in the text to the lowest odd
/// level on each line, including intermediate levels not actually present
/// in the text, reverse any contiguous sequence of characters that are at
/// that level or higher."* Applied here to one line's own already-resolved
/// embedding `levels`, one entry per reorderable item, in **logical**
/// (authored/document) order.
///
/// `levels` must be one entry per finest-available reorderable atom —
/// [`visual_line_token_runs`] always calls this with one entry per
/// [`MeasuredToken`], never pre-merged. **An earlier version of this doc
/// comment claimed pre-merging adjacent equal-level tokens into one atom
/// before calling this function was "provably invariant" and safe; it is
/// not**, and [`visual_line_token_runs`]'s own doc comment now records why
/// as a correction, the same "flag and fix a wrong initial assumption
/// rather than silently transcribe it" posture as the `[0,2,2,0]` note
/// below. In short: whether a maximal same-level run's *own* internal
/// token order ends up reversed in the final output depends on how many
/// enclosing higher-or-equal-threshold reversal passes contain it — a
/// property of its *surroundings*, not of the run in isolation — so
/// collapsing 2+ tokens into one opaque atom before this function ever
/// runs forecloses a reversal the real algorithm may require between
/// them. [`visual_order`]`(&[1, 1, 1])` (three separate same-level atoms)
/// demonstrably reverses to `[2, 1, 0]` below; a caller that pre-merged
/// those same three tokens into one atom would get identity instead —
/// silently wrong, not just conservatively approximate.
///
/// Returns `levels.len()` indices, `index_map`, such that
/// `index_map[visual_position] == logical_index` — [`unicode_bidi::
/// BidiInfo::reorder_visual`]'s own documented contract, which this
/// function delegates to entirely (dep-intake-006's already-pinned
/// `unicode-bidi = "0.3.18"`). That associated function needs nothing but
/// a bare `&[Level]` slice — no [`BidiInfo`] instance, no paragraph text —
/// confirmed directly against its real 0.3.18 source (`lib.rs`'s own
/// `reorder_visual` free function, `BidiInfo::reorder_visual`'s own thin
/// wrapper around it) before this function was written, not assumed from
/// its prose doc comment alone: a clean fit for this crate's own post-hoc,
/// already-measured-and-broken-into-lines token arrays, which never built
/// (and have no need to build) a `BidiInfo` of their own this far into the
/// pipeline.
///
/// **A level [`Level::new`] itself rejects** (> 126,
/// `unicode_bidi::level::MAX_IMPLICIT_DEPTH`) **degrades to the identity
/// permutation for the whole input, never a panic** (REL-REQ-5) — every
/// level [`crate::bidi::itemize_by_bidi_level`] ever produces already
/// round-trips through a real `unicode_bidi::Level` in the first place
/// (unreachable for genuine pipeline data), but [`MeasuredToken::level`]
/// is a plain public `u8` a caller could in principle hand-construct with
/// any value.
///
/// **Empirically verified against the real, pinned dependency by direct
/// execution, not just hand-traced** (this module's own test below prints/
/// asserts every case named here): `[0,0,0]` is already-identity,
/// untouched (`[0,1,2]`); `[0,1,0]` is also identity — a lone odd-level
/// item of length 1 is its own reversal, a no-op (`[0,1,2]`); `[0,1,1,0]`
/// swaps the middle two (`[0,2,1,3]`). **`[0,2,2,0]`, by contrast, is ALSO
/// identity** (`[0,1,2,3]`), not a swap: an even level greater than its
/// surroundings does not automatically participate in reversal the way an
/// odd one does, because a nested *even* (LTR) region directly inside
/// another *even* (LTR) region is never an actual direction flip — a real,
/// constructible case: an `LRE`…`PDF`-bracketed plain-LTR span nested
/// directly inside an LTR (level 0) paragraph resolves its interior to
/// level 2 with no level-1 character anywhere in it at all, and correctly
/// never visually reorders relative to its LTR surroundings, since nesting
/// LTR-in-LTR is not itself a reason to reverse anything. This is a
/// deliberate correction of an initial hand-traced assumption made before
/// this function was written that the two would swap — this module's own
/// [`tests::visual_order_of_a_contiguous_even_level_pair_above_zero_is_identity_not_a_swap`]
/// test below records the correction, the same "flag and fix a wrong
/// initial assumption rather than silently transcribe it" posture App K
/// B.15 already established for a genuine spec-arithmetic error
/// (`crate::shape::advance_to_emu`'s own doc comment). A `[0,1,2,0,0]`
/// pattern (this crate's own "Hello שלום 123 world" fixture shape —
/// [`crate::segment`]'s/[`crate::runs`]'s own five-run test text) resolves
/// to `[0,2,1,3,4]`: the level-2 digits move to *before* the level-1
/// Hebrew word they followed in logical/authored order — the well-known
/// real-world "digits after a Hebrew word visually pull to its left" BiDi
/// rendering behavior, not an arbitrarily chosen example.
#[must_use]
pub fn visual_order(levels: &[u8]) -> Vec<usize> {
    let as_levels: Option<Vec<Level>> = levels.iter().map(|&n| Level::new(n).ok()).collect();
    match as_levels {
        Some(ls) => BidiInfo::reorder_visual(&ls),
        None => (0..levels.len()).collect(),
    }
}

/// One line's own tokens ([`FilledLine::first`]`..=`[`FilledLine::last`],
/// indices into the same `tokens` slice [`greedy_fill_lines`] itself
/// consumed), split into maximal same-[`MeasuredToken::level`] contiguous
/// sub-ranges and returned in [`visual_order`]'s VISUAL (left-to-right
/// on-screen) order rather than logical (authored/document) order — LR-A3
/// step 5's own "BiDi reorder per line" clause, applied at exactly the
/// granularity a caller building painted entries needs.
///
/// Each returned `Range<usize>` is a **token-index** range (into `tokens`,
/// half-open — e.g. usable as `tokens[range.start].range.start ..
/// tokens[range.end - 1].range.end` for the underlying *byte* span) —
/// always non-empty, always a subrange of `line.first..(line.last + 1)`,
/// and always internally byte-contiguous: every token inside one returned
/// range shares one [`MeasuredToken::level`], and a level only ever
/// changes at a [`crate::runs::TextRun`] boundary — itself always a real,
/// gapless byte-range boundary ([`crate::segment::segment_text`]'s own
/// tiling guarantee) — so no returned range can ever skip a byte within
/// its own span.
///
/// **A line whose tokens are all the same level (the overwhelmingly
/// common, pure-LTR-paragraph case) returns exactly one range, `line.first
/// ..(line.last + 1)`** — this function does not even call
/// [`visual_order`] in that case (nothing to reorder among a single item),
/// so a pure-LTR line's own downstream reshape/paint stays completely
/// untouched by this function existing at all — the single most important
/// regression-safety property this whole reorder pass carries (verified
/// directly, not just by construction, in this module's own
/// [`tests::visual_line_token_runs_of_an_all_same_level_line_is_the_untouched_whole_line_identity`]
/// test below).
///
/// **Reorders at per-token granularity, then merges — never the other way
/// round.** An earlier version of this function first coalesced adjacent
/// same-level tokens into opaque runs and called [`visual_order`] on
/// *those* — which silently discards the ability to ever reverse the
/// internal order of 2+ tokens that landed in one merged run, something a
/// true UAX #9 L2 pass can require (see [`visual_order`]'s own doc comment
/// for why "pre-merge, then reorder" is unsound in general, not just here).
/// This function instead calls [`visual_order`] once with one entry per
/// token in `line.first..=line.last`, then walks the returned permutation
/// and coalesces a returned range only where consecutive *visual*
/// positions are also consecutive *token indices* sharing one level —
/// i.e. grouping happens strictly after the correct order is already
/// established, purely to hand a caller fewer, larger byte-contiguous
/// spans to shape/paint, never to decide that order. Regression-pinned in
/// [`tests::visual_line_token_runs_reorders_two_adjacent_same_level_tokens_the_merge_first_version_would_have_missed`]
/// below, using the exact `[0, 1, 1, 0]` shape [`visual_order`]'s own doc
/// comment already names as a swap.
///
/// Trusts the same `tokens`/`line` invariant [`greedy_fill_lines`]'s own
/// callers already trust (`line`'s indices are valid into `tokens`) —
/// unchecked, the same posture `xenon_core::render`'s own pre-existing
/// `tokens[line.first].range.start`/`tokens[line.last].range.end` direct
/// indexing already takes at its two call sites into this exact contract.
///
/// **Downstream caveat, not this function's own bug**: a caller that
/// builds paint entries in the order returned here and then justifies
/// them can no longer assume "last array entry" means "logically last" —
/// `xenon_core::render`'s own `justify_line` doc comment names the
/// resulting gap plainly rather than silently.
#[must_use]
pub fn visual_line_token_runs(tokens: &[MeasuredToken], line: &FilledLine) -> Vec<Range<usize>> {
    let first_level = tokens[line.first].level;
    if tokens[line.first..=line.last]
        .iter()
        .all(|t| t.level == first_level)
    {
        // Intentionally a one-element Vec<Range<usize>> (this function's
        // own return type), not a flattened Vec<usize> -- clippy's
        // suggested `.collect()` fix would change the meaning.
        #[allow(clippy::single_range_in_vec_init)]
        return vec![line.first..(line.last + 1)];
    }

    let levels: Vec<u8> = tokens[line.first..=line.last]
        .iter()
        .map(|t| t.level)
        .collect();
    let perm = visual_order(&levels);

    let mut out: Vec<Range<usize>> = Vec::new();
    let mut j = 0;
    while j < perm.len() {
        let start = perm[j];
        let mut end = start + 1;
        while j + 1 < perm.len() && perm[j + 1] == end && levels[end] == levels[start] {
            end += 1;
            j += 1;
        }
        out.push((line.first + start)..(line.first + end));
        j += 1;
    }
    out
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
            trailing_space_emu: 0,
            script: Script::Latin,
            level: 0,
            break_after,
        }
    }

    /// Like [`token`], but carrying a nonzero
    /// [`MeasuredToken::trailing_space_emu`] — for the "trailing spaces
    /// hang" tests below, which need a token whose own advance includes a
    /// trailing-space portion [`greedy_fill_lines`] should exclude from
    /// the fit test and reported width exactly when this token closes a
    /// line.
    fn token_with_trailing_space(
        advance_emu: i64,
        trailing_space_emu: i64,
        break_after: Option<BreakOpportunity>,
    ) -> MeasuredToken {
        MeasuredToken {
            range: 0..0,
            advance_emu,
            trailing_space_emu,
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
                    // "Hello " ends in one space -- the `|s| s.len()`
                    // closure measures that trailing " " as 1.
                    trailing_space_emu: 1,
                    script: Script::Latin,
                    level: 0,
                    break_after: Some(BreakOpportunity::Allowed),
                },
                MeasuredToken {
                    range: 6..12,
                    advance_emu: 6,
                    // "world!" ends in punctuation, not a space.
                    trailing_space_emu: 0,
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

    // ---- trailing_space_advance_emu / is_trailing_space_class -------------

    #[test]
    fn trailing_space_advance_emu_is_zero_when_the_token_does_not_end_in_a_space() {
        assert_eq!(
            trailing_space_advance_emu("world!", 6, &|s| s.len() as i64),
            0
        );
    }

    #[test]
    fn trailing_space_advance_emu_measures_a_single_trailing_space() {
        assert_eq!(
            trailing_space_advance_emu("Hello ", 6, &|s| s.len() as i64),
            1
        );
    }

    #[test]
    fn trailing_space_advance_emu_measures_a_run_of_multiple_trailing_spaces() {
        assert_eq!(
            trailing_space_advance_emu("Hello   ", 8, &|s| s.len() as i64),
            3
        );
    }

    #[test]
    fn trailing_space_advance_emu_of_an_all_space_token_is_the_whole_advance() {
        assert_eq!(trailing_space_advance_emu("   ", 3, &|s| s.len() as i64), 3);
    }

    #[test]
    fn trailing_space_advance_emu_of_empty_text_is_zero() {
        assert_eq!(trailing_space_advance_emu("", 0, &|s| s.len() as i64), 0);
    }

    #[test]
    fn trailing_space_advance_emu_does_not_treat_a_non_breaking_space_as_a_hanging_space() {
        // U+00A0 NO-BREAK SPACE is UAX #14 class GL (glue: never a break),
        // not SP -- SPEC-04's own Line-break class reference table lists
        // them as two distinct rows with distinct behavior ("GL ... glue:
        // never a break" vs "SP ... trailing spaces hang"). A non-breaking
        // space must never hang: it is never a legal line-break point at
        // all, so there is no line edge for it to hang past.
        assert_eq!(
            trailing_space_advance_emu("Hello\u{00A0}", 6, &|s| s.len() as i64),
            0
        );
    }

    #[test]
    fn trailing_space_advance_emu_clamps_a_measure_closure_that_overreports_the_suffix() {
        // REL-REQ-5: a caller-supplied `measure` closure is not assumed
        // trustworthy -- clamp to `0..=token_advance_emu` regardless of
        // what it reports for the isolated trailing-space substring.
        assert_eq!(
            trailing_space_advance_emu("Hello ", 6, &|_| 1_000_000),
            6,
            "must clamp to the token's own full advance, never exceed it"
        );
        assert_eq!(
            trailing_space_advance_emu("Hello ", 6, &|_| -50),
            0,
            "must clamp to zero, never a negative trailing width"
        );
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

    // ---- greedy_fill_lines: trailing spaces hang --------------------------

    #[test]
    fn a_trailing_space_right_at_the_margin_lets_the_line_close_without_wrapping_early() {
        // A 100-wide word plus a 10-wide trailing space (110 total),
        // budget 100: the raw 110 would overflow, but the space is
        // allowed to hang past the margin, so the *visible* 100 fits
        // exactly -- no overflow, and the line closes right here rather
        // than needing an earlier retreat point (there is none) or being
        // wrongly flagged overflowing.
        let tokens = vec![
            token_with_trailing_space(110, 10, Some(BreakOpportunity::Allowed)),
            token(100, Some(BreakOpportunity::Mandatory)),
        ];
        let lines = greedy_fill_lines(&tokens, 100);
        assert_eq!(
            lines,
            vec![
                FilledLine {
                    first: 0,
                    last: 0,
                    advance_emu: 100,
                    overflow: false,
                },
                FilledLine {
                    first: 1,
                    last: 1,
                    advance_emu: 100,
                    overflow: false,
                },
            ],
            "{lines:?}"
        );
    }

    #[test]
    fn a_trailing_space_counts_in_full_when_more_content_follows_it_on_the_same_line() {
        // The same 100+10 word-then-space token as above, but now budget
        // 95 fits the *combined* word+space+next-word total (60 + 30 =
        // 90) comfortably: both tokens land on one line, so the first
        // token's own "trailing" space is not actually at the line's own
        // edge -- it is an ordinary, fully-visible inter-word gap, and the
        // reported width (90) must include it in full, not the trimmed 50.
        let tokens = vec![
            token_with_trailing_space(60, 10, Some(BreakOpportunity::Allowed)),
            token(30, Some(BreakOpportunity::Mandatory)),
        ];
        let lines = greedy_fill_lines(&tokens, 95);
        assert_eq!(
            lines,
            vec![FilledLine {
                first: 0,
                last: 1,
                advance_emu: 90,
                overflow: false,
            }],
            "{lines:?}"
        );
    }

    #[test]
    fn a_line_of_only_trailing_space_reports_zero_visible_width() {
        // A single token that is entirely trailing-space class (advance
        // and trailing_space_emu both 20) closed by a mandatory break: its
        // own visible width is exactly zero, matching real PowerPoint's
        // collapse of an all-whitespace line to no visible extent.
        let tokens = vec![token_with_trailing_space(
            20,
            20,
            Some(BreakOpportunity::Mandatory),
        )];
        let lines = greedy_fill_lines(&tokens, 100);
        assert_eq!(
            lines,
            vec![FilledLine {
                first: 0,
                last: 0,
                advance_emu: 0,
                overflow: false,
            }],
            "{lines:?}"
        );
    }

    #[test]
    fn overflow_is_decided_on_visible_width_a_trailing_space_cannot_hide_a_real_overflow() {
        // 200-wide token with a 10-wide trailing space, budget 100: even
        // after excluding the trailing space, 190 still exceeds the
        // budget -- the hang rule narrows the margin by exactly the
        // trailing space's own width, it does not exempt genuinely
        // over-wide content from LR-REQ-7b.4's overflow accounting.
        let tokens = vec![token_with_trailing_space(
            200,
            10,
            Some(BreakOpportunity::Mandatory),
        )];
        let lines = greedy_fill_lines(&tokens, 100);
        assert_eq!(
            lines,
            vec![FilledLine {
                first: 0,
                last: 0,
                advance_emu: 190,
                overflow: true,
            }],
            "{lines:?}"
        );
    }

    #[test]
    fn the_defensive_trailing_line_fallback_also_excludes_its_own_last_tokens_trailing_space() {
        // A hand-built single-token list whose only token is `break_after:
        // None` never triggers the main loop's own closing branch at all
        // (there is no break opportunity anywhere) -- this exercises
        // `greedy_fill_lines`'s own "defensive trailing line" fallback
        // path, which must apply the identical trailing-space exclusion
        // to whatever it flushes, not just the main loop's own closes.
        let tokens = vec![token_with_trailing_space(50, 10, None)];
        let lines = greedy_fill_lines(&tokens, 1_000);
        assert_eq!(
            lines,
            vec![FilledLine {
                first: 0,
                last: 0,
                advance_emu: 40,
                overflow: false,
            }],
            "{lines:?}"
        );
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
    fn real_shaped_trailing_space_at_the_exact_word_boundary_does_not_force_an_extra_overflowing_line(
    ) {
        // "Hello world" in Ahem, 18pt: "Hello" alone is exactly 5 ems; the
        // space right after it is one more em (6 ems total for the
        // "Hello " token). A box exactly one word wide (5 ems -- no room
        // at all for the space) must still take "Hello " as a single,
        // non-overflowing line: SPEC-04's own "SP" row, "trailing spaces
        // hang (do not count toward line width)". Before this fix,
        // `greedy_fill_lines` compared the token's raw 6-em advance
        // against the 5-em budget and wrongly flagged this line as
        // overflowing one word early.
        let text = "Hello world";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, measure_with_ahem);
        let one_word_emu = measure_with_ahem("Hello");
        let lines = greedy_fill_lines(&tokens, one_word_emu);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            !lines[0].overflow,
            "\"Hello\"'s own visible width (without its hanging trailing \
             space) fits the box exactly: {lines:?}"
        );
        assert_eq!(
            lines[0].advance_emu, one_word_emu,
            "the reported width must exclude the hanging trailing space: {lines:?}"
        );
        assert!(!lines[1].overflow, "{lines:?}");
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

    // ---- visual_order: hand-built UAX #9 Rule L2 test vectors -------------
    //
    // Every case here was also independently confirmed by direct execution
    // of the real, pinned `unicode_bidi::BidiInfo::reorder_visual` (not
    // merely hand-traced) before being pinned as an assertion below -- see
    // `visual_order`'s own doc comment for the full citation and worked
    // reasoning behind each one, especially the `[0,2,2,0]` case.

    #[test]
    fn visual_order_of_uniform_level_zero_is_the_identity_permutation() {
        assert_eq!(visual_order(&[0, 0, 0]), vec![0, 1, 2]);
    }

    #[test]
    fn visual_order_of_a_lone_odd_level_item_is_also_identity_a_length_one_reversal_is_a_no_op() {
        // A single odd-level (RTL) item surrounded by level-0 items: UAX #9
        // L2 still "reverses" the level-1 stretch, but that stretch is only
        // one item long, so the reversal is a no-op -- not to be confused
        // with "odd levels never move."
        assert_eq!(visual_order(&[0, 1, 0]), vec![0, 1, 2]);
    }

    #[test]
    fn visual_order_swaps_a_contiguous_pair_of_odd_level_items() {
        assert_eq!(visual_order(&[0, 1, 1, 0]), vec![0, 2, 1, 3]);
    }

    #[test]
    fn visual_order_of_a_contiguous_even_level_pair_above_zero_is_identity_not_a_swap() {
        // The corrected case (see `visual_order`'s own doc comment for the
        // full reasoning): an even level greater than its surroundings is
        // an LTR region nested inside another LTR region -- never an
        // actual direction flip, so it does NOT participate in reversal
        // the way a contiguous pair of *odd*-level items
        // (`visual_order_swaps_a_contiguous_pair_of_odd_level_items` above)
        // does. This is the specific "off-by-parity" trap L2's own
        // "highest level down to the lowest ODD level" wording invites if
        // misread as "any level above the surrounding one."
        assert_eq!(visual_order(&[0, 2, 2, 0]), vec![0, 1, 2, 3]);
    }

    #[test]
    fn visual_order_reproduces_the_hello_shalom_123_world_fixtures_own_level_pattern() {
        // [0,1,2,0,0] is exactly the per-token level sequence
        // `crate::segment::segment_text`/`crate::runs::itemize_text_runs`
        // already resolve, real end to end, for this crate's own
        // established "Hello שלום 123 world" fixture (see
        // `measure_segmentation_gives_a_run_with_no_break_of_its_own_a_
        // glued_none_token` above, and `crate::segment`'s own tests) --
        // not an arbitrary array. The level-2 digits move to *before* the
        // level-1 Hebrew word they followed in logical order: the
        // well-known real-world "digits after a Hebrew word visually pull
        // to its left" BiDi rendering behavior.
        assert_eq!(visual_order(&[0, 1, 2, 0, 0]), vec![0, 2, 1, 3, 4]);
    }

    #[test]
    fn visual_order_proves_genuine_nested_reversal_across_three_distinct_levels_not_just_a_single_swap(
    ) {
        // A deeper nested-embedding shape (levels 0 through 3) than any
        // single-swap case above can prove on its own -- the multi-pass
        // "reverse at max, then max-1, then ... down to the lowest odd
        // level" algorithm must compose correctly across three nested
        // reversal passes, not just apply one.
        assert_eq!(visual_order(&[0, 1, 2, 3, 0]), vec![0, 2, 3, 1, 4]);
    }

    #[test]
    fn visual_order_fully_reverses_a_uniformly_rtl_line() {
        assert_eq!(visual_order(&[1, 1, 1]), vec![2, 1, 0]);
    }

    #[test]
    fn visual_order_of_empty_levels_is_empty() {
        assert_eq!(visual_order(&[]), Vec::<usize>::new());
    }

    #[test]
    fn visual_order_degrades_to_identity_on_an_out_of_range_level_rather_than_panicking() {
        // REL-REQ-5: 200 exceeds unicode_bidi::level::MAX_IMPLICIT_DEPTH
        // (126) -- unreachable for any level this crate's own
        // `itemize_by_bidi_level` ever produces, but `MeasuredToken::level`
        // is a plain public `u8` a caller could hand-construct with any
        // value, and this function must never panic on one.
        assert_eq!(visual_order(&[0, 200, 0]), vec![0, 1, 2]);
    }

    // ---- visual_line_token_runs --------------------------------------------

    #[test]
    fn visual_line_token_runs_of_an_all_same_level_line_is_the_untouched_whole_line_identity() {
        // The single most important regression-safety property of this
        // whole reorder pass: a pure-LTR (all-level-0) line, built through
        // the exact same real `segment_text` -> `measure_segmentation`
        // pipeline production uses, must come back as one single range
        // spanning the whole line -- not a fragmented one-range-per-token
        // list that would merely happen to reassemble the same order.
        let text = "Hello world!";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, |s| s.len() as i64);
        assert_eq!(tokens.len(), 2, "sanity: two tokens, {tokens:?}");
        assert!(
            tokens.iter().all(|t| t.level == 0),
            "sanity: this fixture must be genuinely all-level-0, or this \
             test cannot distinguish the identity fast path from a \
             reorder that merely happens to be a no-op: {tokens:?}"
        );
        let line = FilledLine {
            first: 0,
            last: tokens.len() - 1,
            advance_emu: 0,
            overflow: false,
        };
        assert_eq!(
            visual_line_token_runs(&tokens, &line),
            vec![0..tokens.len()],
            "an all-same-level line must return exactly one range covering \
             the whole line, untouched"
        );
    }

    #[test]
    fn visual_line_token_runs_reorders_the_hello_shalom_123_world_lines_own_level_runs() {
        // The real per-token levels this crate's own segmentation pipeline
        // resolves for "Hello שלום 123 world" (confirmed above and in
        // `crate::segment`'s own tests): tokens 0="Hello "(level 0),
        // 1="שלום "(level 1), 2="123"(level 2, glued), 3=" "(level 0) --
        // four separate single-token level-runs (not merged: token 3's
        // level coincides with token 0's, but they are not adjacent, so
        // they stay two distinct runs, not one). This test covers only
        // tokens 0..=3 as one line (mirroring exactly the line
        // `xenon_core::render::wrap_single_run_paragraph`'s own real fill
        // decision produces for this text at a matching width -- see
        // `xenon-core`'s own integration test using this identical
        // fixture) -- token 4 ("world") is a separate, single-level,
        // trivially-unreordered second line, not this test's concern.
        let text = "Hello שלום 123 world";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, |s| s.len() as i64);
        assert_eq!(tokens.len(), 5, "sanity: five tokens, {tokens:?}");
        assert_eq!(
            tokens.iter().map(|t| t.level).collect::<Vec<_>>(),
            vec![0, 1, 2, 0, 0],
            "sanity: the real resolved per-token levels must match this \
             crate's own already-established fixture shape: {tokens:?}"
        );
        let line = FilledLine {
            first: 0,
            last: 3,
            advance_emu: 0,
            overflow: false,
        };
        let runs = visual_line_token_runs(&tokens, &line);
        assert_eq!(
            runs,
            vec![0..1, 2..3, 1..2, 3..4],
            "visual order must be: \"Hello \"(token 0), \"123\"(token 2), \
             \"שלום \"(token 1), \" \"(token 3) -- the level-2 digits move \
             before the level-1 Hebrew word they followed in logical \
             order: {runs:?}"
        );
        // Byte-range sanity: reading each returned range's own underlying
        // substring in visual order must give "Hello " + "123" + "שלום " +
        // " ", not the original logical-order text.
        let visual_text: String = runs
            .iter()
            .map(|r| &text[tokens[r.start].range.start..tokens[r.end - 1].range.end])
            .collect();
        assert_eq!(visual_text, "Hello 123שלום  ");
    }

    #[test]
    fn visual_line_token_runs_reorders_two_adjacent_same_level_tokens_the_merge_first_version_would_have_missed(
    ) {
        // The exact regression this function's own doc comment now names:
        // an earlier version coalesced adjacent same-level tokens into one
        // opaque run *before* reordering, which for `[0, 1, 1, 0]` fed
        // `visual_order` only 3 atoms (`[0, 1, 0]`, a single isolated
        // level-1 atom of length 1 -- a no-op self-reversal), silently
        // keeping tokens 1 and 2 in their original logical order. The real,
        // per-token UAX #9 L2 pass -- `visual_order(&[0, 1, 1, 0])`, pinned
        // directly above as `vec![0, 2, 1, 3]` -- swaps them. Two adjacent
        // tokens sharing one non-zero level is exactly the shape of any
        // real multi-word RTL phrase (every segmentation boundary is a
        // token boundary, script does not collapse word breaks), so this
        // is not a corner case.
        let tokens: Vec<MeasuredToken> = [0u8, 1, 1, 0]
            .iter()
            .map(|&level| MeasuredToken {
                range: 0..0,
                advance_emu: 0,
                trailing_space_emu: 0,
                script: Script::Latin,
                level,
                break_after: Some(BreakOpportunity::Allowed),
            })
            .collect();
        let line = FilledLine {
            first: 0,
            last: 3,
            advance_emu: 0,
            overflow: false,
        };
        let runs = visual_line_token_runs(&tokens, &line);
        assert_eq!(
            runs,
            vec![0..1, 2..3, 1..2, 3..4],
            "tokens 1 and 2 (both level 1) must swap relative to each \
             other, matching visual_order(&[0,1,1,0]) == [0,2,1,3] at the \
             per-token level, never merged into one untouched 1..3 run: \
             {runs:?}"
        );
    }

    #[test]
    fn visual_line_token_runs_reorders_two_adjacent_rtl_words_not_just_one() {
        // Real pipeline (segment_text -> measure_segmentation), not
        // hand-built levels: the specific gap an independent review found
        // in this function's earlier merge-first version -- a line with
        // TWO adjacent same-level (both level 1) Hebrew words -- which the
        // sibling "hello_shalom_123_world" test above cannot exercise,
        // since that fixture has only one Hebrew word (a single level-1
        // token, never two adjacent ones to silently merge).
        let text = "Hello שלום עולם world";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, |s| s.len() as i64);
        let levels: Vec<u8> = tokens.iter().map(|t| t.level).collect();
        assert_eq!(
            levels,
            vec![0, 1, 1, 0, 0],
            "sanity: this fixture must resolve to two ADJACENT level-1 \
             tokens (one per Hebrew word) for this test to exercise the \
             merge-first gap at all: {levels:?}"
        );
        let line = FilledLine {
            first: 0,
            last: tokens.len() - 1,
            advance_emu: 0,
            overflow: false,
        };
        let runs = visual_line_token_runs(&tokens, &line);
        assert_eq!(
            runs,
            vec![0..1, 2..3, 1..2, 3..5],
            "token 2 (עולם) must move before token 1 (שלום) -- the two \
             Hebrew words swapping relative to EACH OTHER, not just moving \
             as an untouched pair relative to the LTR text around them; \
             the trailing space+\"world\" tokens (3, 4) legitimately stay \
             merged into one range since they are genuinely adjacent both \
             logically and visually at the same level: {runs:?}"
        );
        let visual_text: String = runs
            .iter()
            .map(|r| &text[tokens[r.start].range.start..tokens[r.end - 1].range.end])
            .collect();
        assert_eq!(
            visual_text, "Hello עולםשלום  world",
            "visual order was {runs:?}"
        );
    }

    #[test]
    fn visual_line_token_runs_ranges_always_tile_the_lines_own_token_span_regardless_of_order() {
        // The same general "no gap, no overlap, no duplicate" invariant
        // every other itemizer in this crate's text pipeline already
        // checks, applied here: whatever order visual_line_token_runs
        // returns its ranges in, they must -- as a *set* -- exactly
        // partition `line.first..(line.last + 1)`.
        let cases: Vec<Vec<u8>> = vec![
            vec![0],
            vec![0, 0, 0],
            vec![0, 1, 0],
            vec![1, 1, 1],
            vec![0, 1, 2, 0, 0],
            vec![0, 2, 2, 0],
            vec![0, 1, 2, 3, 0, 1, 2],
        ];
        for levels in cases {
            let tokens: Vec<MeasuredToken> = levels
                .iter()
                .map(|&level| MeasuredToken {
                    range: 0..0,
                    advance_emu: 0,
                    trailing_space_emu: 0,
                    script: Script::Latin,
                    level,
                    break_after: Some(BreakOpportunity::Allowed),
                })
                .collect();
            let line = FilledLine {
                first: 0,
                last: tokens.len() - 1,
                advance_emu: 0,
                overflow: false,
            };
            let runs = visual_line_token_runs(&tokens, &line);
            let mut covered: Vec<usize> = runs.iter().flat_map(|r| r.clone()).collect();
            covered.sort_unstable();
            let expected: Vec<usize> = (0..tokens.len()).collect();
            assert_eq!(
                covered,
                expected,
                "levels {levels:?}: ranges {runs:?} must exactly partition \
                 0..{} with no gap, overlap, or duplicate",
                tokens.len()
            );
        }
    }
}
