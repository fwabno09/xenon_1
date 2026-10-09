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
//! RTL run's own interior glyph sequence is whatever
//! [`crate::shape::RustybuzzShaper::shape`] produced for it -- which, as
//! of [`crate::shape::shaping_direction_is_rtl`], is correct: `shape()`
//! now picks its buffer direction from the substring's own first strong
//! character (UAX #9 P2/P3) instead of hardcoding
//! `rustybuzz::Direction::LeftToRight`, so an RTL token comes back in
//! visual order internally too. This paragraph recorded the opposite
//! while that direction was still hardcoded. Vertical stacking / line-height (`lnSpc`, App K B.8 —
//! needs real font ascent/descent/lineGap metrics this module has no
//! access to) and step 7 (tab stops) also remain unimplemented. **Not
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
    /// How much of `advance_emu` is this token's own **trailing
    /// whitespace** — the part a line that *ends* here does not have to
    /// pay for.
    ///
    /// A UAX #14 break falls *after* the space (or run of spaces) that
    /// offered it, so every token but a paragraph's last ordinarily ends
    /// with one. That space is never painted at a line edge and no real
    /// layout engine charges it against the line's own width; charging it
    /// rejects lines that genuinely fit and breaks a word early.
    /// [`greedy_fill_lines`] therefore fits a candidate line on
    /// `advance_emu - trailing_emu` for its own last token while still
    /// *accumulating* `advance_emu` across the line (a space between two
    /// words on the same line is real width).
    ///
    /// [`measure_segmentation`] fills this in by measuring the token's own
    /// [`str::trim_end`]-trimmed text with the same closure and
    /// subtracting. `0` — the value every hand-built token in a test
    /// carries unless it says otherwise — restores the exact
    /// trailing-space-inclusive fit this module shipped before the field
    /// existed.
    pub trailing_emu: i64,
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
    // One token's own `(full advance, trailing-whitespace advance)`: the
    // same closure called twice, on the token's own text and on its
    // `trim_end`-trimmed prefix. A token that ends in a visible glyph
    // trims to itself and costs one extra call; the difference is the
    // width [`MeasuredToken::trailing_emu`] documents.
    let widths = |s: &str| -> (i64, i64) {
        let full = measure(s);
        let trimmed = s.trim_end();
        if trimmed.len() == s.len() {
            (full, 0)
        } else {
            (full, full - measure(trimmed))
        }
    };
    let mut tokens = Vec::new();
    for run_breaks in &segmentation.runs {
        let mut start = run_breaks.run.range.start;
        for b in &run_breaks.breaks {
            let range = start..b.offset;
            let (advance_emu, trailing_emu) = widths(&text[range.clone()]);
            tokens.push(MeasuredToken {
                range,
                advance_emu,
                trailing_emu,
                script: run_breaks.run.script,
                level: run_breaks.run.level,
                break_after: Some(b.kind),
            });
            start = b.offset;
        }
        if start < run_breaks.run.range.end {
            let range = start..run_breaks.run.range.end;
            let (advance_emu, trailing_emu) = widths(&text[range.clone()]);
            tokens.push(MeasuredToken {
                range,
                advance_emu,
                trailing_emu,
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
    greedy_fill_lines_hanging(tokens, max_width_emu, max_width_emu)
}

/// [`greedy_fill_lines`] with a **separate budget for the paragraph's own
/// first line** — ECMA-376 §21.1.2.2.7's `a:pPr@indent`, which offsets
/// only that first line's own start from the paragraph's own `@marL`.
///
/// Every word of [`greedy_fill_lines`]'s own algorithm description applies
/// unchanged; the only difference is which budget a given line is measured
/// against: the line at index 0 takes `first_line_max_width_emu`, every
/// later line takes `max_width_emu`. Passing the same value for both is
/// exactly [`greedy_fill_lines`], which is how that function is now
/// implemented — a paragraph with no authored/inherited `@indent` fills
/// byte-identically to before this budget existed.
///
/// A *hanging* indent (negative `@indent`, what PowerPoint writes on every
/// bulleted outline level: `marL="342900" indent="-342900"`) starts the
/// first line to the LEFT of `marL`, so that line has **more** room than
/// its successors; a positive first-line indent has less. Both fall out of
/// the caller simply subtracting the resolved `@indent` from the content
/// width it already computed.
///
/// `first_line_max_width_emu <= 0` is a degenerate box, handled exactly as
/// [`greedy_fill_lines`] already handles a degenerate `max_width_emu`
/// (REL-REQ-5): no panic, every break-bearing token becomes its own
/// overflowing line.
#[must_use]
pub fn greedy_fill_lines_hanging(
    tokens: &[MeasuredToken],
    first_line_max_width_emu: i64,
    max_width_emu: i64,
) -> Vec<FilledLine> {
    let mut lines: Vec<FilledLine> = Vec::new();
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
        // Which budget the line currently being filled is measured
        // against. Recomputed every iteration rather than hoisted: a line
        // can close anywhere in this loop body (and the retreat branch
        // below `continue`s without advancing `i`), so "how many lines
        // have already been pushed" is the only reading of "is this still
        // the first line" that stays correct at every one of those exits.
        let max_width_emu = if lines.is_empty() {
            first_line_max_width_emu
        } else {
            max_width_emu
        };
        let next_running = running + tokens[i].advance_emu;
        // What this line would MEASURE if it ended at token `i`: every
        // earlier token's full advance, plus this one's own *visible*
        // width. A line's own trailing whitespace hangs past the edge
        // rather than counting against it (`MeasuredToken::trailing_emu`),
        // so the fit test and the overflow flag both read `candidate`,
        // while `running`/`FilledLine::advance_emu` keep accumulating the
        // full advance -- a space BETWEEN two words on one line is real
        // width, only the one at the edge is not.
        let candidate = next_running - tokens[i].trailing_emu;

        if candidate > max_width_emu && i > line_start {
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
            let overflow = candidate > max_width_emu;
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
        let budget = if lines.is_empty() {
            first_line_max_width_emu
        } else {
            max_width_emu
        };
        let trailing_emu = tokens[tokens.len() - 1].trailing_emu;
        lines.push(FilledLine {
            first: line_start,
            last: tokens.len() - 1,
            advance_emu,
            overflow: advance_emu - trailing_emu > budget,
        });
    }

    lines
}

/// Whether a line may be broken immediately **before** the byte offset
/// `at` as a last resort — [`split_overlong_tokens`]'s own legality test.
///
/// UAX #14 §5.2 permits an implementation to break "at an arbitrary
/// position" when no tailorable opportunity lets an over-wide word fit,
/// but "arbitrary" still cannot mean *mid-grapheme*: splitting a base
/// character from the combining marks that attach to it puts the marks at
/// the start of the next line, over nothing. This engine has no grapheme
/// segmenter (and this pass deliberately does not take a dependency on
/// one for a rule that fires on two paragraphs in the whole corpus), so
/// the test is the narrower, already-available one: `at` must be a char
/// boundary whose following character is neither a **non-spacing mark**
/// (`BidiClass::NSM`, which is exactly Unicode's `Mn` + `Me`, so it covers
/// every combining accent, every variation selector and every Hebrew/
/// Arabic point) nor a **boundary-neutral** format character
/// (`BidiClass::BN` — `ZWJ`, `ZWNJ` and the other invisible joiners, which
/// exist precisely to glue what surrounds them) — and whose *preceding*
/// character is not one of those `BN` joiners either, since a `ZWJ` left
/// at the tail of a line has been separated from what it joins just as
/// surely as one moved to the head of the next. A preceding **mark** is
/// fine and is deliberately allowed: an accent belongs to the base
/// character before it, so a line ending in one ends on a whole
/// grapheme.
///
/// What it does **not** cover, stated rather than hidden: Indic *spacing*
/// combining marks (`Mc`) carry `BidiClass::L`, so a Devanagari syllable
/// could still be split at one of those. No corpus fixture has an
/// over-wide token in any Indic script, and the alternative — hard-coding
/// a mark table here — would be a worse kind of guess than naming the
/// gap.
#[must_use]
fn may_break_before(text: &str, at: usize) -> bool {
    if !text.is_char_boundary(at) {
        return false;
    }
    let glues = |c: char| {
        matches!(
            unicode_bidi::bidi_class(c),
            unicode_bidi::BidiClass::NSM | unicode_bidi::BidiClass::BN
        )
    };
    match text[at..].chars().next() {
        None => false,
        // A mark or joiner must not START a line ...
        Some(c) if glues(c) => false,
        // ... and a *joiner* must not END one either: `ZWJ` exists to
        // bind what follows it to what precedes it, so breaking on its
        // far side splits the sequence just as surely as breaking on its
        // near side would. A trailing **mark** is a different matter and
        // is deliberately allowed: a combining accent belongs to the base
        // character before it, so a line ending in one is a complete
        // grapheme, not a severed half of the next.
        Some(_) => !text[..at]
            .chars()
            .next_back()
            .is_some_and(|c| matches!(unicode_bidi::bidi_class(c), unicode_bidi::BidiClass::BN)),
    }
}

/// UAX #14's **last-resort break**: split any token that cannot fit on a
/// line of its own into character-boundary pieces that can
/// (UAX #14 §5.2's "if there is no break opportunity that allows the line
/// to fit, break at an arbitrary position"). Every token that already
/// fits is returned untouched, byte for byte, so this is a no-op for all
/// but the pathological case.
///
/// **The confirmed bug it closes.** `Test_Examples/pptx/
/// poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide22 has two
/// ordinary `prst="rect"` text boxes, 381000 EMU wide with ECMA's default
/// `lIns`/`rIns`, holding the single words "SUPPORT" and "PRESS" at 18pt
/// bold. That leaves 198120 EMU = 15.6pt of text width, and one capital is
/// wider than that, so PowerPoint stacks the words one letter per line.
/// Its own `<a:spAutoFit>` heights record that it did: 2031325 EMU and
/// 1477328 EMU, which at this engine's own measured PowerPoint line height
/// (1.2122 x the point size, plus `tIns + bIns`) are exactly 7 and 5
/// lines — one per letter of "SUPPORT" and of "PRESS". Neither box is
/// rotated and neither carries `a:bodyPr@vert`; the stacking is pure line
/// breaking. [`greedy_fill_lines`] had no rule for it and let both words
/// run horizontally out past the braces beside them and into the body
/// text.
///
/// **The rule, stated exactly.** A token is split only when its own
/// *visible* width (`advance_emu - trailing_emu`, the same measure
/// [`greedy_fill_lines`] fits against) exceeds `max_width_emu`. It is then
/// cut greedily, **as late as possible**: each piece takes as many
/// characters as still fit, never fewer, and never zero — a single
/// character wider than the whole box becomes a piece of its own and
/// overflows, because the alternative is an empty line and an infinite
/// loop. Only the token's `trim_end`-trimmed extent is cut; its trailing
/// whitespace stays attached to the final piece, which also inherits the
/// original token's own `break_after` and `trailing_emu`. Earlier pieces
/// carry `Some(BreakOpportunity::Allowed)`, so [`greedy_fill_lines`] packs
/// them back onto a line exactly as it packs ordinary words — which is
/// what makes "as many characters as fit" come out right per line even
/// when the first line's own budget differs from its successors'.
///
/// **"As late as possible", not "every character"**, is a deliberate
/// choice and the one claim here the corpus cannot settle: the two
/// affected boxes are one character wide, so both rules predict the same
/// seven and five lines, and a census of the whole corpus (real Carlito
/// advances against every shape's own resolved text width) finds no other
/// paragraph, no table cell and no grouped shape whose longest token
/// overflows. Greedy is what UAX #14 §5.2 itself describes, and what
/// `greedy_fill_lines` already does one level up for whole words, so the
/// engine stays internally consistent rather than growing a second,
/// differently-behaved filler.
///
/// `max_width_emu <= 0` is a degenerate box and returns `tokens`
/// unchanged (REL-REQ-5): there is no width to fit characters into, and
/// splitting against it would cut every token into single characters for
/// nothing.
///
/// `measure` is called on **byte ranges into `text`**, not substrings,
/// because a token may span several differently-styled runs and only the
/// caller knows how to price each piece. Each piece is measured from its
/// own start rather than as a prefix of the whole token, so the work is
/// linear in the token's length times one line's own character capacity,
/// not quadratic in the token's length.
#[must_use]
pub fn split_overlong_tokens(
    text: &str,
    tokens: Vec<MeasuredToken>,
    max_width_emu: i64,
    measure: impl Fn(Range<usize>) -> i64,
) -> Vec<MeasuredToken> {
    if max_width_emu <= 0 {
        return tokens;
    }
    if !tokens
        .iter()
        .any(|t| t.advance_emu - t.trailing_emu > max_width_emu)
    {
        // The overwhelmingly common path: nothing overflows, so the
        // caller's own token list is handed straight back with no
        // reallocation and no measurement at all.
        return tokens;
    }

    let mut out: Vec<MeasuredToken> = Vec::with_capacity(tokens.len() + 1);
    for token in tokens {
        if token.advance_emu - token.trailing_emu <= max_width_emu {
            out.push(token);
            continue;
        }
        let whole = token.range.clone();
        // Cut only the visible extent; the trailing whitespace run rides
        // along with whatever piece ends the token.
        let visible_end = whole.start + text[whole.clone()].trim_end().len();
        let mut start = whole.start;
        while start < visible_end {
            // Everything still ahead already fits: it is the final piece,
            // handled below, and cutting one more character off it would
            // be breaking a word that no longer needs breaking.
            if measure(start..visible_end) <= max_width_emu {
                break;
            }
            // The largest legal boundary `b` in `(start, visible_end]`
            // whose piece still fits, or -- when not even the first
            // character fits -- that first boundary anyway.
            let mut cut = None;
            let mut first_legal = None;
            for (offset, _) in text[start..visible_end].char_indices().skip(1) {
                let b = start + offset;
                if !may_break_before(text, b) {
                    continue;
                }
                if first_legal.is_none() {
                    first_legal = Some(b);
                }
                if measure(start..b) <= max_width_emu {
                    cut = Some(b);
                } else {
                    break;
                }
            }
            let end = match cut.or(first_legal) {
                // The remainder is one grapheme (or the rest fits): this
                // is the token's own last piece, so it keeps the original
                // token's trailing whitespace, advance and break.
                None => break,
                Some(b) => b,
            };
            out.push(MeasuredToken {
                range: start..end,
                advance_emu: measure(start..end),
                trailing_emu: 0,
                script: token.script,
                level: token.level,
                break_after: Some(BreakOpportunity::Allowed),
            });
            start = end;
        }
        // Whatever is left -- the final visible piece plus the token's own
        // trailing whitespace. `start == whole.start` exactly when the
        // token could not be cut at all (one grapheme, or no legal
        // boundary in it), in which case this restores the input token
        // unchanged rather than re-measuring it.
        if start == whole.start {
            out.push(token);
        } else {
            let advance_emu = measure(start..whole.end);
            out.push(MeasuredToken {
                range: start..whole.end,
                advance_emu,
                trailing_emu: token.trailing_emu.min(advance_emu),
                script: token.script,
                level: token.level,
                break_after: token.break_after,
            });
        }
    }
    out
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
            // A hand-built token is pure width with no text behind it:
            // nothing to trim, so nothing hangs. Every assertion in this
            // module that predates `trailing_emu` therefore still pins
            // exactly the behaviour it always did.
            trailing_emu: 0,
            script: Script::Latin,
            level: 0,
            break_after,
        }
    }

    /// One EMU per byte, so a test can state widths in characters.
    fn by_byte(r: Range<usize>) -> i64 {
        (r.end - r.start) as i64
    }

    // ---- split_overlong_tokens ------------------------------------------

    /// The confirmed bug: a single word wider than its own box is not
    /// broken at all, so it runs out past the shape.
    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide22's
    /// "SUPPORT" box is 15.6pt of text width holding 18pt bold capitals,
    /// and PowerPoint's own `<a:spAutoFit>` height records seven lines —
    /// one per letter. At one unit per character and a one-unit box, the
    /// same thing has to happen here.
    #[test]
    fn a_word_wider_than_the_box_breaks_between_characters() {
        let text = "SUPPORT";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, |s| s.len() as i64);
        assert_eq!(tokens.len(), 1, "one unbreakable token to start with");
        assert_eq!(
            greedy_fill_lines(&tokens, 1).len(),
            1,
            "and before this rule it stayed one overflowing line"
        );

        let split = split_overlong_tokens(text, tokens, 1, by_byte);
        assert_eq!(
            split.iter().map(|t| &text[t.range.clone()]).collect::<Vec<_>>(),
            vec!["S", "U", "P", "P", "O", "R", "T"]
        );
        assert_eq!(greedy_fill_lines(&split, 1).len(), 7, "seven one-letter lines");
        // Only the last piece may close the paragraph.
        assert_eq!(
            split.last().unwrap().break_after,
            Some(BreakOpportunity::Mandatory)
        );
        for t in &split[..split.len() - 1] {
            assert_eq!(t.break_after, Some(BreakOpportunity::Allowed));
        }
    }

    /// Greedy, not one-character-at-a-time: each piece takes as many
    /// characters as still fit. With a four-unit box, "ABCDEFGHIJ" has to
    /// come back as three pieces of 4/4/2, not ten of one.
    #[test]
    fn an_overlong_word_is_cut_as_late_as_it_fits_not_at_every_character() {
        let text = "ABCDEFGHIJ";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, |s| s.len() as i64);
        let split = split_overlong_tokens(text, tokens, 4, by_byte);
        assert_eq!(
            split.iter().map(|t| &text[t.range.clone()]).collect::<Vec<_>>(),
            vec!["ABCD", "EFGH", "IJ"]
        );
        let lines = greedy_fill_lines(&split, 4);
        assert_eq!(lines.len(), 3);
        assert!(!lines.iter().any(|l| l.overflow), "every line now fits");
    }

    /// A token that already fits is returned byte for byte, and so is
    /// every token in a paragraph where nothing overflows — this rule
    /// must be invisible to the whole rest of the corpus.
    #[test]
    fn tokens_that_already_fit_are_returned_untouched() {
        let text = "Hello world!";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, |s| s.len() as i64);
        assert_eq!(
            split_overlong_tokens(text, tokens.clone(), 6, by_byte),
            tokens,
            "both tokens are six units in a six-unit box"
        );
        // A degenerate box is not an excuse to cut everything up.
        assert_eq!(split_overlong_tokens(text, tokens.clone(), 0, by_byte), tokens);
        assert_eq!(split_overlong_tokens(text, tokens.clone(), -5, by_byte), tokens);
        // And a paragraph where only ONE token overflows keeps the others
        // exactly as they were.
        let text = "hi ABCDEFGH";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, |s| s.len() as i64);
        let split = split_overlong_tokens(text, tokens, 3, by_byte);
        assert_eq!(
            split.iter().map(|t| &text[t.range.clone()]).collect::<Vec<_>>(),
            vec!["hi ", "ABC", "DEF", "GH"]
        );
        assert_eq!(split[0].trailing_emu, 1, "the space still hangs");
    }

    /// A character wider than the whole box still has to go somewhere: it
    /// gets a line of its own and overflows it, rather than producing an
    /// empty line (and an infinite loop).
    #[test]
    fn a_character_wider_than_the_box_overflows_on_a_line_of_its_own() {
        let text = "ABC";
        let seg = segment_text(text, None);
        // Three units per character against a two-unit box.
        let tokens = measure_segmentation(text, &seg, |s| 3 * s.len() as i64);
        let split = split_overlong_tokens(text, tokens, 2, |r| 3 * by_byte(r));
        assert_eq!(
            split.iter().map(|t| &text[t.range.clone()]).collect::<Vec<_>>(),
            vec!["A", "B", "C"]
        );
        let lines = greedy_fill_lines(&split, 2);
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|l| l.overflow), "each one still too wide");
    }

    /// Never mid-grapheme. "e" + U+0301 COMBINING ACUTE is two chars and
    /// one grapheme; the only legal cut in "éé" (decomposed) is between
    /// the two base letters, so an over-wide run of them breaks there and
    /// nowhere else — the accent never starts a line on its own.
    #[test]
    fn a_combining_mark_never_starts_an_emergency_broken_line() {
        let text = "e\u{301}e\u{301}e\u{301}";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, |s| s.chars().count() as i64);
        let split = split_overlong_tokens(text, tokens, 2, |r| {
            text[r].chars().count() as i64
        });
        assert_eq!(
            split.iter().map(|t| &text[t.range.clone()]).collect::<Vec<_>>(),
            vec!["e\u{301}", "e\u{301}", "e\u{301}"]
        );
        for t in &split {
            assert!(
                may_break_before(text, t.range.start),
                "piece starts mid-grapheme at {}",
                t.range.start
            );
        }
        // A zero-width joiner glues on BOTH sides: offset 1 would put the
        // joiner at the head of a line, offset 4 would strand it at the
        // tail of one, so a ZWJ sequence has no legal interior cut at all
        // and travels as a single unbreakable unit.
        assert!(!may_break_before("a\u{200d}b", 1), "joiner would start a line");
        assert!(!may_break_before("a\u{200d}b", 4), "joiner would end a line");
        assert!(!may_break_before("a\u{200d}b", 2), "not a char boundary");
    }

    /// Real shaping, not a byte count: Ahem at 18pt makes every glyph
    /// exactly one em (228600 EMU), so a box of two-and-a-half ems must
    /// produce pieces of exactly two characters and every one of them
    /// must genuinely fit. This is the same real-font measurement path
    /// `real_shaped_text_through_segment_text_and_measure_segmentation_
    /// wraps_at_a_real_word_boundary` already uses one level up.
    #[test]
    fn every_emergency_piece_fits_the_box_under_real_shaped_advances() {
        let text = "SUPPORT";
        let em = measure_with_ahem("S");
        assert_eq!(em, 228_600, "Ahem at 18pt is one em per glyph");
        let box_emu = em * 5 / 2;
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, measure_with_ahem);
        let split =
            split_overlong_tokens(text, tokens, box_emu, |r| measure_with_ahem(&text[r]));
        assert_eq!(
            split.iter().map(|t| &text[t.range.clone()]).collect::<Vec<_>>(),
            vec!["SU", "PP", "OR", "T"]
        );
        for t in &split {
            assert!(
                t.advance_emu - t.trailing_emu <= box_emu,
                "{:?} measures {} against a {box_emu} box",
                &text[t.range.clone()],
                t.advance_emu
            );
        }
        let lines = greedy_fill_lines(&split, box_emu);
        assert_eq!(lines.len(), 4);
        assert!(!lines.iter().any(|l| l.overflow));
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
                    // "Hello " under this test's own byte-count measure:
                    // six bytes in all, one of them the trailing space.
                    trailing_emu: 1,
                    script: Script::Latin,
                    level: 0,
                    break_after: Some(BreakOpportunity::Allowed),
                },
                MeasuredToken {
                    range: 6..12,
                    advance_emu: 6,
                    trailing_emu: 0,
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

    #[test]
    fn a_line_whose_break_bearing_trailing_space_is_what_overflows_still_holds_that_word() {
        // Ahem, 18pt: every glyph exactly one em, so "Hello world again"
        // tokenises to "Hello " (6 em), "world " (6 em), "again" (5 em).
        //
        // Give the line a box of exactly 11 em -- the width of the
        // *visible* text "Hello world", with no room at all for the
        // break-bearing space that follows it. A line's trailing
        // whitespace is never painted and must not be charged against the
        // width (the same rule `xenon_core::render`'s own table path
        // already measured against PowerPoint), so "world" belongs on
        // line 1 and only "again" wraps.
        //
        // This is the real `poi_alterman_security` slide 1 defect in
        // miniature: that title's first line measures 794.245 px of
        // visible text in a 796.80 px box, 809.062 px with the space, and
        // PowerPoint keeps it whole.
        let text = "Hello world again";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, measure_with_ahem);
        let em = measure_with_ahem("H");
        let lines = greedy_fill_lines(&tokens, em * 11);
        let line_text = |l: &FilledLine| -> String {
            tokens[l.first..=l.last]
                .iter()
                .map(|t| &text[t.range.clone()])
                .collect()
        };
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(line_text(&lines[0]), "Hello world ");
        assert_eq!(line_text(&lines[1]), "again");
        assert!(!lines[0].overflow && !lines[1].overflow, "{lines:?}");
    }

    #[test]
    fn a_whole_run_of_trailing_spaces_hangs_not_just_the_last_one() {
        // A double-spaced source ("sentence.  Next"): UAX #14 puts the
        // break after the *run* of spaces, so the whole run lands in one
        // token and ALL of it hangs, not just its last space.
        //
        // The box is exactly 5 em -- "Hello" and not one space more. If
        // only the final space hung, the first token would measure 6 em
        // against it and close an OVERFLOWING line; with the whole run
        // hanging it fits exactly.
        let text = "Hello  again";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, measure_with_ahem);
        let em = measure_with_ahem("H");
        assert_eq!(
            tokens[0].trailing_emu,
            em * 2,
            "both spaces are trailing: {tokens:?}"
        );
        let lines = greedy_fill_lines(&tokens, em * 5);
        let line_text = |l: &FilledLine| -> String {
            tokens[l.first..=l.last]
                .iter()
                .map(|t| &text[t.range.clone()])
                .collect()
        };
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(line_text(&lines[0]), "Hello  ");
        assert_eq!(line_text(&lines[1]), "again");
        assert!(
            !lines[0].overflow,
            "a 5 em box holds 'Hello' plus two hanging spaces: {lines:?}"
        );
    }

    #[test]
    fn a_paragraphs_own_last_line_also_hangs_its_trailing_space() {
        // "Hello world " -- the final token carries the paragraph's own
        // end-of-text Mandatory break AND a trailing space. 11 em of
        // visible text in an 11 em box is one line, not two.
        let text = "Hello world ";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, measure_with_ahem);
        let em = measure_with_ahem("H");
        let lines = greedy_fill_lines(&tokens, em * 11);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(!lines[0].overflow, "{lines:?}");
    }

    #[test]
    fn trailing_emu_is_zero_for_a_token_that_ends_in_a_visible_glyph() {
        let text = "Hello world";
        let seg = segment_text(text, None);
        let tokens = measure_segmentation(text, &seg, measure_with_ahem);
        assert_eq!(tokens.last().unwrap().trailing_emu, 0, "{tokens:?}");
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
                trailing_emu: 0,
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
                    trailing_emu: 0,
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

    // ---- greedy_fill_lines_hanging --------------------------------------

    #[test]
    fn a_hanging_indent_lets_the_first_line_alone_hold_a_token_the_others_could_not() {
        // Four equal tokens, every one break-bearing. The continuation
        // budget (250) holds two per line; the first line's own budget
        // (350) holds three -- the real shape of a hanging indent, where
        // `indent` is negative and the first line starts LEFT of `marL`.
        let tokens = vec![
            token(100, Some(BreakOpportunity::Allowed)),
            token(100, Some(BreakOpportunity::Allowed)),
            token(100, Some(BreakOpportunity::Allowed)),
            token(100, Some(BreakOpportunity::Mandatory)),
        ];
        let lines = greedy_fill_lines_hanging(&tokens, 350, 250);
        assert_eq!(
            lines.iter().map(|l| (l.first, l.last)).collect::<Vec<_>>(),
            vec![(0, 2), (3, 3)],
            "the first line takes its own wider budget, the rest the              narrower one: {lines:?}"
        );
        assert_eq!(
            greedy_fill_lines(&tokens, 250)
                .iter()
                .map(|l| (l.first, l.last))
                .collect::<Vec<_>>(),
            vec![(0, 1), (2, 3)],
            "sanity: with no indent at all the same tokens fill two-by-two"
        );
    }

    #[test]
    fn a_first_line_indent_narrows_only_the_first_line() {
        // The mirror case: a POSITIVE `@indent` (a classic first-line
        // indent) leaves the first line LESS room than its successors.
        let tokens = vec![
            token(100, Some(BreakOpportunity::Allowed)),
            token(100, Some(BreakOpportunity::Allowed)),
            token(100, Some(BreakOpportunity::Allowed)),
            token(100, Some(BreakOpportunity::Mandatory)),
        ];
        let lines = greedy_fill_lines_hanging(&tokens, 150, 350);
        assert_eq!(
            lines.iter().map(|l| (l.first, l.last)).collect::<Vec<_>>(),
            vec![(0, 0), (1, 3)],
            "one token fits the narrowed first line, three the rest: {lines:?}"
        );
    }

    #[test]
    fn equal_budgets_are_exactly_the_plain_fill() {
        // The identity `greedy_fill_lines` itself now relies on: a
        // paragraph with no authored/inherited `@indent` must fill
        // exactly as it did before a first-line budget existed.
        let tokens = vec![
            token(100, Some(BreakOpportunity::Allowed)),
            token(400, Some(BreakOpportunity::Allowed)),
            token(100, None),
            token(100, Some(BreakOpportunity::Mandatory)),
        ];
        for budget in [0, 1, 99, 250, 350, 1000, 10_000] {
            assert_eq!(
                greedy_fill_lines_hanging(&tokens, budget, budget),
                greedy_fill_lines(&tokens, budget),
                "budget {budget}"
            );
        }
    }

    #[test]
    fn a_degenerate_first_line_budget_never_panics() {
        // REL-REQ-5: a non-positive budget is a degenerate box, not a
        // crash -- the same contract `greedy_fill_lines` already carries
        // for `max_width_emu`.
        let tokens = vec![
            token(100, Some(BreakOpportunity::Allowed)),
            token(100, Some(BreakOpportunity::Mandatory)),
        ];
        for first in [i64::MIN, -1, 0] {
            let lines = greedy_fill_lines_hanging(&tokens, first, 1000);
            assert!(!lines.is_empty(), "first budget {first} dropped all content");
            assert_eq!(
                lines.last().expect("non-empty").last,
                tokens.len() - 1,
                "first budget {first} must still cover every token"
            );
        }
    }
}
