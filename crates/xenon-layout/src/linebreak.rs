//! UAX #14 line-break-opportunity enumeration (SPEC-04 LR-A3 step 4's own
//! "Enumerate break opportunities (UAX #14 classes; kinsoku filter for
//! CJK-horizontal)" clause; LR-REQ-7a; App K B.1's "Line break" row ->
//! `unicode-linebreak`, dep-intake 007,
//! `docs/decisions/dep-intake-007-unicode-linebreak.md`).
//!
//! **Deliberately narrow first slice**, the same posture every other
//! "first slice" in this text pipeline has taken so far (script
//! itemization's own UAX #24-only scope, BiDi's own resolution-only scope,
//! …): [`enumerate_break_opportunities`] delegates the *entire* UAX #14
//! pair-table algorithm to `unicode-linebreak`, including its own default
//! tailoring (Complex-Context (SA) characters resolved to plain
//! Alphabetic/Symbol). This already resolves a real majority of
//! spec16.tex's own "kinsoku sets" for free, because Unicode's own
//! `Line_Break` property already assigns the right non-tailorable classes
//! (`OP`/`CL`/`EX`/…) to most of that JIS-derived common set (closing
//! brackets and quotes, the ideographic full stop/comma, …) — empirically
//! confirmed against the real crate before this module was written (see
//! `docs/decisions/dep-intake-007-unicode-linebreak.md`'s own verification
//! section: e.g. `"「こんにちは」"` already forbids a break right after the
//! opening quote and right before the closing one, with no extra code
//! here).
//!
//! It does **not** land spec16.tex's own *additional* tailoring on top of
//! the bare algorithm: the small-kana / iteration-mark / prolonged-sound-
//! mark exceptions, the extra ASCII forms, and the oshidashi/oikomi
//! "declared unsupported" diagnostic. That is real, separate scope — a
//! curated per-codepoint override table checked against spec16.tex's own
//! normative list, not just a call into this crate — flagged for a future
//! run, not attempted here. Nor does it land LR-A3 steps 5-7 (the actual
//! greedy line-fill, justification, or vertical stacking that *consumes*
//! these opportunities) or map these byte offsets back through the glyph
//! cluster indices B.8's own pipeline step 5 calls for (that mapping needs
//! real shaped runs from [`crate::shape`], not attempted here either).
//!
//! **One tailoring is PowerPoint's own and measured**, applied on top of the bare algorithm: [`NO_BREAK_AFTER`], the marks PowerPoint allows no
//! break after inside a word although UAX #14 does (a solidus above all: "developmental/general" is one word to it).
//!
//! **Not wired into any render entry point** — same posture every other
//! text-pipeline primitive here carries (script/BiDi itemization, the
//! `Shaper` seam, font-unit-to-EMU conversion, the LR-A3 step 2 run join).

use unicode_linebreak::linebreaks;

/// Mirrors `unicode_linebreak::BreakOpportunity` locally rather than
/// re-exporting the crate's own type through this engine's public API —
/// the same "don't leak a third-party enum" discipline
/// `xenon_raster::backend`'s `LineCap`/`LineJoin` already established for
/// `tiny_skia`'s equivalents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakOpportunity {
    /// A line **must** break at this spot (UAX #14 mandatory break: a hard
    /// line feed, or end of text).
    Mandatory,
    /// A line **may** break at this spot — whether it actually does is
    /// LR-A3 step 5's own later greedy-fill decision, not this module's.
    Allowed,
}

/// One UAX #14 break opportunity over some `&str`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineBreakOpportunity {
    /// Byte offset into the original `text`: the break falls immediately
    /// *before* this offset (equivalently, right after the character
    /// ending at this offset) — `unicode-linebreak`'s own documented
    /// convention. Always a real UTF-8 char boundary (derived from
    /// `char_indices`, chained with the fixed `text.len()` end-of-text
    /// position), never a mid-codepoint split.
    pub offset: usize,
    /// Whether the break at `offset` is mandatory or merely allowed.
    pub kind: BreakOpportunity,
}

/// The characters PowerPoint allows no line break after INSIDE a word, although UAX #14 allows one before the next letter or digit: a solidus,
/// U+2010 HYPHEN, an exclamation or question mark, a closing curly bracket, a vertical line and a horizontal ellipsis. Measured against
/// PowerPoint with `tools/ppt-calibration/gen_break_decks.py` -- a box one word wide holding "xx nnnnnnCnnnnnnnn", a break after C leaving "xx nnnnnnC"
/// on line 1 and none leaving "xx" alone, 67 characters in Calibri 20 pt. Of the 67 exactly these seven broke in this engine and not in the export;
/// the hyphen-minus, the en and em dashes and the soft hyphen break in both, every other mark in neither. A break after the mark that falls
/// before a space is the space's own and is not touched; neither is one before a CJK character.
const NO_BREAK_AFTER: [char; 7] = ['/', '\u{2010}', '!', '?', '}', '|', '\u{2026}'];

/// Whether PowerPoint refuses the UAX #14 break at `offset`: the character before it is one of [`NO_BREAK_AFTER`] and the one after it is
/// neither whitespace nor CJK (U+2E80 and up).
fn powerpoint_forbids_break_at(text: &str, offset: usize) -> bool {
    let before = text[..offset].chars().next_back();
    let after = text[offset..].chars().next();
    matches!(
        (before, after),
        (Some(b), Some(a)) if NO_BREAK_AFTER.contains(&b) && !a.is_whitespace() && u32::from(a) < 0x2E80
    )
}

/// Enumerate UAX #14 break opportunities over `text` (SPEC-04 LR-A3 step
/// 4's first clause; LR-REQ-7a). See this module's own doc comment for
/// exactly which part of "kinsoku rules" this does and does not cover.
///
/// Empty input returns an empty `Vec` — consistent with every other
/// itemizer in this crate ([`crate::itemize::itemize_by_script`],
/// [`crate::bidi::itemize_by_bidi_level`]'s own "empty in, empty out"
/// contract). Non-empty input always ends with a `Mandatory` entry at
/// `offset: text.len()` (`unicode-linebreak`'s own documented "so that
/// there always is at least one [break]" guarantee), so a caller never
/// needs a separate end-of-text special case.
#[must_use]
pub fn enumerate_break_opportunities(text: &str) -> Vec<LineBreakOpportunity> {
    linebreaks(text)
        .filter(|&(offset, kind)| {
            kind == unicode_linebreak::BreakOpportunity::Mandatory
                || !powerpoint_forbids_break_at(text, offset)
        })
        .map(|(offset, kind)| LineBreakOpportunity {
            offset,
            kind: match kind {
                unicode_linebreak::BreakOpportunity::Mandatory => BreakOpportunity::Mandatory,
                unicode_linebreak::BreakOpportunity::Allowed => BreakOpportunity::Allowed,
            },
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// PowerPoint sets "developmental/general" as one word: it allows no break after a solidus, an exclamation or question mark, a closing
    /// curly bracket, a vertical line, an ellipsis or U+2010 HYPHEN inside a word, where UAX #14 allows one before the next letter. Measured with
    /// `tools/ppt-calibration/gen_break_decks.py` (a box one word wide, "xx nnnnnnCnnnnnnnn": a break after C leaves "xx nnnnnnC" on line 1, none
    /// leaves "xx" alone, 67 characters in Calibri 20 pt); it is what wraps `poi_aascu` cooper_ slides 13-16's table cells where the export does.
    /// The breaks it DOES take after a hyphen-minus, an en dash, an em dash and a soft hyphen are untouched.
    #[test]
    fn powerpoint_allows_no_break_after_a_slash_or_the_other_marks_it_does_not_break_at() {
        for c in ['/', '!', '?', '}', '|', '\u{2026}', '\u{2010}'] {
            for next in ["bb", "42"] {
                let text = format!("aa{c}{next}");
                let allowed: Vec<_> = enumerate_break_opportunities(&text)
                    .into_iter()
                    .filter(|b| b.kind == BreakOpportunity::Allowed)
                    .collect();
                assert!(
                    allowed.is_empty(),
                    "{text:?}: PowerPoint breaks nowhere inside this word, got {allowed:?}"
                );
            }
        }
        for c in ['-', '\u{2013}', '\u{2014}', '\u{00AD}'] {
            let text = format!("aa{c}bb");
            let after = "aa".len() + c.len_utf8();
            assert!(
                enumerate_break_opportunities(&text)
                    .iter()
                    .any(|b| b.offset == after && b.kind == BreakOpportunity::Allowed),
                "{text:?}: PowerPoint breaks after {c:?}"
            );
        }
        // A space after the mark still ends the line there, as before.
        let spaced = enumerate_break_opportunities("see a/ b");
        assert!(spaced
            .iter()
            .any(|b| b.offset == "see a/ ".len() && b.kind == BreakOpportunity::Allowed));
    }

    #[test]
    fn empty_text_enumerates_zero_break_opportunities() {
        assert_eq!(enumerate_break_opportunities(""), Vec::new());
    }

    #[test]
    fn two_ascii_words_break_after_the_space_and_mandatorily_at_end_of_text() {
        // Empirically probed (docs/decisions/dep-intake-007's own
        // verification section) against the real crate, and also its own
        // published doc example.
        let text = "Hello world!";
        assert_eq!(
            enumerate_break_opportunities(text),
            vec![
                LineBreakOpportunity {
                    offset: 6,
                    kind: BreakOpportunity::Allowed,
                },
                LineBreakOpportunity {
                    offset: 12,
                    kind: BreakOpportunity::Mandatory,
                },
            ]
        );
    }

    #[test]
    fn an_embedded_line_feed_is_a_mandatory_break_distinct_from_the_final_one() {
        let text = "a b \nc";
        assert_eq!(
            enumerate_break_opportunities(text),
            vec![
                LineBreakOpportunity {
                    offset: 2,
                    kind: BreakOpportunity::Allowed,
                },
                LineBreakOpportunity {
                    offset: 5,
                    kind: BreakOpportunity::Mandatory,
                },
                LineBreakOpportunity {
                    offset: 6,
                    kind: BreakOpportunity::Mandatory,
                },
            ]
        );
    }

    #[test]
    fn a_single_unbreakable_word_has_no_allowed_break_only_the_final_mandatory_one() {
        // LR-REQ-7b.4's own "unbreakable over-wide token overflows" case
        // depends on this: a caller must see zero *allowed* opportunities
        // inside the word itself.
        let text = "Supercalifragilisticexpialidocious";
        let breaks = enumerate_break_opportunities(text);
        assert_eq!(
            breaks,
            vec![LineBreakOpportunity {
                offset: text.len(),
                kind: BreakOpportunity::Mandatory,
            }]
        );
    }

    #[test]
    fn cjk_text_with_no_spaces_allows_a_break_between_almost_every_character() {
        // Unlike Latin text, CJK ideographs (Line_Break class ID) permit a
        // break between nearly every adjacent pair with no explicit space
        // -- the classic "fill algorithm doesn't need whitespace for CJK"
        // case LR-REQ-7b's own fill step relies on.
        let text = "日本語のテキストです"; // 10 chars, each 3 bytes
        let breaks = enumerate_break_opportunities(text);
        // 9 interior boundaries (all Allowed) + the final Mandatory one.
        assert_eq!(breaks.len(), 10);
        for b in &breaks[..9] {
            assert_eq!(b.kind, BreakOpportunity::Allowed);
        }
        assert_eq!(breaks[9].kind, BreakOpportunity::Mandatory);
        assert_eq!(breaks[9].offset, text.len());
    }

    #[test]
    fn a_cjk_closing_quote_forbids_the_break_immediately_before_it() {
        // spec16.tex's own kinsoku set names closing brackets/quotes
        // (U+300D among them) as line-*end*-prohibited -- confirming this
        // already falls out of the bare UAX #14 algorithm (Line_Break
        // class CL), with no extra code in this module: there must be no
        // break opportunity at the closing quote's own start offset.
        let text = "「こんにちは」"; // U+300C ... U+300D, each 3 bytes
        let closing_quote_start = text.len() - "」".len();
        let breaks = enumerate_break_opportunities(text);
        assert!(
            !breaks
                .iter()
                .any(|b| b.offset == closing_quote_start && b.kind == BreakOpportunity::Allowed),
            "no break should be allowed immediately before a closing quote: {breaks:?}"
        );
    }

    #[test]
    fn a_cjk_opening_quote_forbids_the_break_immediately_after_it() {
        // The kinsoku-set sibling of the previous test: an opening
        // bracket/quote (U+300C, Line_Break class OP) is line-*start*-
        // prohibited -- there must be no break opportunity right after it
        // either, again falling out of the bare algorithm for free.
        let text = "「こんにちは」";
        let after_opening_quote = "「".len();
        let breaks = enumerate_break_opportunities(text);
        assert!(
            !breaks.iter().any(|b| b.offset == after_opening_quote),
            "no break should be allowed right after an opening quote: {breaks:?}"
        );
    }

    #[test]
    fn runs_exactly_tile_the_input_no_offset_ever_exceeds_text_len_or_goes_backward() {
        // A general monotonicity/bounds property check, the same style
        // itemize_by_script/itemize_by_bidi_level's own equivalents use.
        for text in [
            "",
            "plain ascii text",
            "Hello, 世界! Привет мир 123.",
            "日本語のテキストです",
            "a\u{200B}b",
            "word ",
            "wrap-around",
        ] {
            let breaks = enumerate_break_opportunities(text);
            let mut prev = 0usize;
            for b in &breaks {
                assert!(
                    b.offset >= prev,
                    "offsets must be non-decreasing in {text:?}: {breaks:?}"
                );
                assert!(
                    b.offset <= text.len(),
                    "offset must never exceed text.len() in {text:?}: {breaks:?}"
                );
                assert!(
                    text.is_char_boundary(b.offset),
                    "offset {} must be a real char boundary in {text:?}",
                    b.offset
                );
                prev = b.offset;
            }
            if !text.is_empty() {
                let last = breaks.last().expect("non-empty text has >=1 break");
                assert_eq!(last.offset, text.len(), "last break must be at end of text");
                assert_eq!(
                    last.kind,
                    BreakOpportunity::Mandatory,
                    "the final break must always be Mandatory"
                );
            }
        }
    }
}
