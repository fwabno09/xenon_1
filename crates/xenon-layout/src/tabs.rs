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
//! **Per-kind alignment (`left`/`center`/`right`/`decimal`).** SPEC-04's
//! own LR-A10 section: "stop kinds left/center/right/decimal — center/
//! right resolve after the following segment is measured (two-pass per
//! line segment); decimal aligns on the first decimal separator of the
//! following text (locale-fixed to `.` in v0.1 …)". [`next_tab_stop`]
//! resolves *which* stop a tab lands on (position only, exactly as
//! before) and now also returns that stop's [`TabKind`]; the two-pass
//! part — measuring the *following* segment (up to the next tab or end of
//! text) and placing it relative to the resolved stop according to its
//! kind — lives in [`place_line_with_tabs`], the one function here that
//! already has that following text on hand. `left` (and every implicit
//! stop: the default-pitch grid, and the "past every explicit stop, add
//! one interval" fallback — neither carries an authored `@algn` at all)
//! keeps the original "segment starts exactly at the stop" behavior;
//! `center` starts the segment at `stop − width/2`; `right` starts it at
//! `stop − width`; `decimal` starts it at `stop − width_before_first('.')`.
//! Two judgment calls the spec text itself leaves open, documented at
//! [`segment_start_for_kind`] rather than silently guessed at: (1) a
//! `decimal` stop whose following segment has no `.` at all falls back to
//! `right` behavior (Word/PowerPoint-observed, not itself capture-linked
//! here); (2) the spec's own "diagnosed when locale hints suggest
//! otherwise" clause names no concrete detection rule, so no locale-hint
//! diagnostic is attempted — only the literal `.` search LR-A10's own text
//! actually specifies. Center/right/decimal placement can start a segment
//! *before* the pen position the tab itself sits at (when the following
//! text is wider than the gap up to the stop) — the formulas above are
//! applied exactly as stated with no clamping, the same real-world overlap
//! every desktop-publishing engine's right/decimal tabs exhibit under
//! overflow; not specially guarded because SPEC-04 does not ask for a
//! guard. `TabStop::algn` itself already round-trips losslessly through
//! `xenon_model`'s own lift/emit pair (its own tests already cover that).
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
use xenon_model::tree::{ParaProps, TabAlignKind};

/// LR-A10's own stated default: "explicit `a:tab` list, else default
/// interval `defTabSz` (914400 EMU default)" — also `spec04.tex`'s own
/// "Typographic constants" table row (`default defTabSz | 914400 EMU | 1
/// inch (ECMA)`).
pub const DEFAULT_TAB_PITCH_EMU: i64 = 914_400;

/// LR-A10's own four stop kinds, mirrored locally rather than re-exporting
/// [`xenon_model::tree::TabAlignKind`] — the same "plain values, not
/// `xenon_model` struct shapes" independence [`next_tab_stop`]'s own doc
/// comment already establishes for positions (`stops_emu: &[i64]` there,
/// now `&[(i64, TabKind)]`): the LR-A10 *algorithm* stays expressible
/// without a dependency on the model crate's own attribute-lift types.
/// [`TabKind::from_model`] is the one place that bridges the two, mirroring
/// [`resolve_tab_config`]'s own role for positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKind {
    /// `l` (also every *implicit* stop with no authored `@algn` at all: the
    /// default-pitch grid, and the "past every explicit stop" fallback).
    Left,
    /// `ctr`: the following segment centers under the stop.
    Center,
    /// `r`: the following segment ends at the stop.
    Right,
    /// `dec`: the following segment's first `.` lands at the stop.
    Decimal,
}

impl TabKind {
    /// `a:tab@algn` absent → `Left` — LR-A10 names no behavior for an
    /// unauthored `@algn`, and `ST_TextTabAlignType`'s own ECMA-376 schema
    /// default is `l`; unlike [`xenon_model::tree::TabAlignKind`]'s own
    /// deliberate choice to leave the *typed model field* `None` rather
    /// than synthesize that schema default (a model-fidelity call: don't
    /// invent an attribute value nothing authored), resolving `None` to a
    /// concrete `Left` *here*, at layout time, mangles nothing — it is
    /// exactly LR-A1's own "engine default" step applied to one more
    /// property, the same resolve-a-concrete-value posture every other
    /// piece of this crate already follows (LR-INV-3: "resolve, don't
    /// mangle").
    #[must_use]
    pub fn from_model(algn: Option<TabAlignKind>) -> Self {
        match algn {
            None | Some(TabAlignKind::Left) => TabKind::Left,
            Some(TabAlignKind::Center) => TabKind::Center,
            Some(TabAlignKind::Right) => TabKind::Right,
            Some(TabAlignKind::Decimal) => TabKind::Decimal,
        }
    }
}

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
    /// The resolved absolute x position, in EMU, the pen lands at — for
    /// `kind != TabKind::Left` this is the *stop*'s own position, not
    /// necessarily where the following segment's text actually starts;
    /// see [`segment_start_for_kind`] for the two-pass adjustment.
    pub x_emu: i64,
    /// `true` when the "next stop" computation could not produce a
    /// forward (`> current_x_emu`) position at all (only reachable with a
    /// non-positive `default_pitch_emu` — explicit stops are already
    /// filtered to `> current_x_emu` before this ever fires) and the
    /// one-space minimal-advance fallback was used instead.
    pub degenerate: bool,
    /// The winning stop's own alignment kind (`TabKind::Left` for every
    /// implicit stop — the default-pitch grid, the "past every explicit
    /// stop" fallback, and the `degenerate` branch all carry no authored
    /// `@algn` to consult).
    pub kind: TabKind,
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
    stops: &[(i64, TabKind)],
    default_pitch_emu: i64,
    min_advance_emu: i64,
) -> TabAdvance {
    let explicit = stops
        .iter()
        .copied()
        .filter(|&(p, _)| p > current_x_emu)
        .min_by_key(|&(p, _)| p);

    let (candidate, kind) = match explicit {
        Some((p, k)) => (Some(p), k),
        None if stops.is_empty() => {
            if default_pitch_emu > 0 {
                let steps = current_x_emu.div_euclid(default_pitch_emu) + 1;
                (Some(steps * default_pitch_emu), TabKind::Left)
            } else {
                (None, TabKind::Left)
            }
        }
        None => {
            // Explicit stops exist but are exhausted: never shrink, add
            // one full default interval from where the pen already is.
            // No authored stop governs this position, so it is `Left`-
            // shaped regardless of the exhausted stops' own kinds.
            if default_pitch_emu > 0 {
                (Some(current_x_emu + default_pitch_emu), TabKind::Left)
            } else {
                (None, TabKind::Left)
            }
        }
    };

    match candidate {
        Some(x_emu) if x_emu > current_x_emu => TabAdvance {
            x_emu,
            degenerate: false,
            kind,
        },
        _ => TabAdvance {
            x_emu: current_x_emu + min_advance_emu.max(0),
            degenerate: true,
            // Malformed-input safety net, not a real stop: no kind-based
            // placement makes sense over a fabricated minimal advance.
            kind: TabKind::Left,
        },
    }
}

/// LR-A10's own "center/right resolve after the following segment is
/// measured (two-pass per line segment)" step, applied to one already-
/// resolved stop ([`TabAdvance::x_emu`]/[`TabAdvance::kind`], from
/// [`next_tab_stop`]) and the literal text of the segment that follows the
/// tab (up to the next tab, or the end of the line — [`place_line_with_tabs`]
/// is the one caller that has that text on hand). Returns the x position,
/// in EMU, that segment's own first byte should start at.
///
/// - `Left`: the segment starts exactly at the stop (the pre-existing,
///   already-tested behavior).
/// - `Center`: the segment centers on the stop — starts at
///   `stop − width/2` (integer, truncating division: EMU is already the
///   engine's finest geometry-affecting unit, so no half-EMU quantity
///   exists for a more careful rounding to preserve; a one-EMU tie either
///   way is sub-visible at any real DPI).
/// - `Right`: the segment ends at the stop — starts at `stop − width`.
/// - `Decimal`: the segment's first `.` lands at the stop — starts at
///   `stop − width_before_the_dot`. When the segment has no `.` at all,
///   falls back to `Right`'s whole-segment placement (LR-A10's own text
///   does not say what happens without a separator; every real word
///   processor's observed decimal-tab behavior treats a dot-less run as a
///   plain right tab, so this mirrors that rather than inventing a third
///   answer — an explicit judgment call, not a silent guess).
///
/// No result here is clamped to `>= ` the stop's own pen-position input:
/// see this module's own doc comment for why overlap is left unguarded.
#[must_use]
pub fn segment_start_for_kind(
    stop_x_emu: i64,
    kind: TabKind,
    following_text: &str,
    measure: &impl Fn(&str) -> i64,
) -> i64 {
    match kind {
        TabKind::Left => stop_x_emu,
        TabKind::Center => stop_x_emu - measure(following_text) / 2,
        TabKind::Right => stop_x_emu - measure(following_text),
        TabKind::Decimal => match following_text.find('.') {
            Some(dot_byte) => stop_x_emu - measure(&following_text[..dot_byte]),
            None => stop_x_emu - measure(following_text),
        },
    }
}

/// [`ParaProps::tab_lst`]/[`ParaProps::def_tab_sz`] → this module's own
/// `(stops, default_pitch_emu)` input shape for [`next_tab_stop`]/
/// [`place_line_with_tabs`] — the actual "thread real tab-stop positions
/// (and kinds) through" seam: everywhere else in this module takes plain
/// `i64`/[`TabKind`] values precisely so the LR-A10 algorithm itself stays
/// independent of `xenon_model`'s own struct shapes (the same
/// "measurement/parsing is the caller's concern" split every other
/// primitive in this crate follows; [`TabKind::from_model`] is the actual
/// per-stop bridge, called once per `a:tab` here); this is the one
/// function that actually reads a lifted `ParaProps`.
///
/// `tab_lst` absent, or present but empty, both yield an empty
/// `stops` — [`next_tab_stop`]'s own "stops is empty" branch (the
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
pub fn resolve_tab_config(props: &ParaProps) -> (Vec<(i64, TabKind)>, i64) {
    let stops_emu = props
        .tab_lst
        .as_ref()
        .map(|tl| {
            tl.stops
                .iter()
                .map(|s| (s.pos, TabKind::from_model(s.algn)))
                .collect()
        })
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
/// via [`next_tab_stop`] (which stop, and its [`TabKind`]) then
/// [`segment_start_for_kind`] (where the *following* segment actually
/// starts, per that kind) against `stops`/`default_pitch_emu` — LR-A3
/// step 7 applied to real run text, the "cursor advance" LR-A10 itself
/// names, including its own "center/right resolve after the following
/// segment is measured (two-pass per line segment)" clause. Every non-tab
/// span between two tabs (or between the start/end of `text` and its
/// nearest tab) is measured via the caller-supplied `measure` closure,
/// called on that span's own `&text[range]` substring — the same
/// "measurement is not this module's concern" discipline
/// [`crate::fill::measure_segmentation`]'s own `measure` closure follows,
/// so a caller may shape it against a real font (this module's own tests
/// do exactly that) or use any other deterministic EMU measure. A segment
/// immediately after a `Center`/`Right`/`Decimal` tab is measured twice
/// (once here, once again inside [`segment_start_for_kind`]'s own two-pass
/// placement) — cheap and side-effect-free for every `measure` closure
/// this crate builds today (plain shaping over already-itemized text), so
/// not specially memoized.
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
    stops: &[(i64, TabKind)],
    default_pitch_emu: i64,
    min_advance_emu: i64,
    measure: impl Fn(&str) -> i64,
) -> Vec<PlacedSegment> {
    let mut out = Vec::new();
    let mut x = start_x_emu;
    let mut seg_start = 0usize;

    // Every '\t' byte offset up front, so a tab's own two-pass placement
    // can look ahead to *its* following segment's end (the next tab, or
    // text.len()) without re-scanning from scratch each time.
    let tab_bytes: Vec<usize> = text
        .char_indices()
        .filter(|&(_, ch)| ch == '\t')
        .map(|(byte_pos, _)| byte_pos)
        .collect();

    for (i, &byte_pos) in tab_bytes.iter().enumerate() {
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
        let advance = next_tab_stop(x, stops, default_pitch_emu, min_advance_emu);
        let tab_end = byte_pos + '\t'.len_utf8();

        // The segment this tab's own kind places: from just after the tab
        // to the next tab (or end of text) — LR-A10's own "following
        // segment", measured before this tab's final advance is known.
        let following_end = tab_bytes.get(i + 1).copied().unwrap_or(text.len());
        let following_text = &text[tab_end..following_end];
        let segment_start_x = if advance.degenerate {
            // Malformed-input safety net (see next_tab_stop): kind-based
            // placement does not apply over a fabricated minimal advance.
            advance.x_emu
        } else {
            segment_start_for_kind(advance.x_emu, advance.kind, following_text, &measure)
        };

        out.push(PlacedSegment {
            range: byte_pos..tab_end,
            x_emu: x,
            advance_emu: segment_start_x - x,
            degenerate: advance.degenerate,
        });
        x = segment_start_x;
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
        let stops = [
            (914_400, TabKind::Left),
            (1_828_800, TabKind::Left),
            (2_743_200, TabKind::Left),
        ];
        // Pen sits partway between the first and second stop.
        let adv = next_tab_stop(1_000_000, &stops, DEFAULT_TAB_PITCH_EMU, 0);
        assert_eq!(adv.x_emu, 1_828_800);
        assert!(!adv.degenerate);
        assert_eq!(adv.kind, TabKind::Left);
    }

    #[test]
    fn next_tab_stop_at_exactly_a_stop_advances_to_the_next_one_not_zero() {
        // "strictly greater" -- landing exactly on a stop must not produce
        // a zero-width tab.
        let stops = [(914_400, TabKind::Left), (1_828_800, TabKind::Left)];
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
        let stops = [(500_000, TabKind::Left)];
        let adv = next_tab_stop(600_000, &stops, DEFAULT_TAB_PITCH_EMU, 0);
        assert_eq!(adv.x_emu, 600_000 + DEFAULT_TAB_PITCH_EMU);
        assert!(!adv.degenerate);
        // No authored stop governs this synthesized position -- Left
        // regardless of the exhausted stop's own (irrelevant here) kind.
        assert_eq!(adv.kind, TabKind::Left);
    }

    #[test]
    fn next_tab_stop_reports_the_winning_explicit_stop_own_kind() {
        // Two candidate stops ahead of the pen; the nearer one's kind is
        // the one that wins, not the farther one's.
        let stops = [(1_000_000, TabKind::Center), (2_000_000, TabKind::Right)];
        let adv = next_tab_stop(0, &stops, DEFAULT_TAB_PITCH_EMU, 0);
        assert_eq!(adv.x_emu, 1_000_000);
        assert_eq!(adv.kind, TabKind::Center);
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
        assert_eq!(
            stops,
            vec![(1_000_000, TabKind::Left), (2_000_000, TabKind::Right)]
        );
        assert_eq!(pitch, 500_000);
    }

    #[test]
    fn resolve_tab_config_maps_every_algn_value_to_its_own_tabkind() {
        let mut props = bare_para_props();
        props.tab_lst = Some(TabList {
            stops: vec![
                tab_stop(100, None),
                tab_stop(200, Some(TabAlignKind::Left)),
                tab_stop(300, Some(TabAlignKind::Center)),
                tab_stop(400, Some(TabAlignKind::Right)),
                tab_stop(500, Some(TabAlignKind::Decimal)),
            ],
            at: at(),
        });
        let (stops, _) = resolve_tab_config(&props);
        assert_eq!(
            stops,
            vec![
                (100, TabKind::Left),
                (200, TabKind::Left),
                (300, TabKind::Center),
                (400, TabKind::Right),
                (500, TabKind::Decimal),
            ]
        );
    }

    #[test]
    fn resolve_tab_config_with_no_tablst_or_def_tab_sz_falls_back_to_spec_defaults() {
        let props = bare_para_props();
        let (stops, pitch) = resolve_tab_config(&props);
        assert_eq!(stops, Vec::<(i64, TabKind)>::new());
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
        let stops = [(400_000, TabKind::Left)];
        let segs = place_line_with_tabs(text, 0, &stops, 200_000, 0, measure_with_ahem);
        let mut cursor = 0usize;
        for s in &segs {
            assert_eq!(s.range.start, cursor, "{segs:?}");
            cursor = s.range.end;
        }
        assert_eq!(cursor, text.len(), "{segs:?}");
    }

    // ---- segment_start_for_kind: the two-pass per-kind placement math ----
    //
    // Plain "one unit per char" measurement here (not Ahem/EMU) -- these
    // tests are about the placement arithmetic itself, already isolated
    // from real shaping; the Ahem-based place_line_with_tabs tests below
    // prove the same formulas wired to real glyph advances end to end.

    #[test]
    fn segment_start_for_kind_left_starts_exactly_at_the_stop() {
        let x = segment_start_for_kind(1_000, TabKind::Left, "hello", &|s| s.len() as i64);
        assert_eq!(x, 1_000);
    }

    #[test]
    fn segment_start_for_kind_center_starts_at_stop_minus_half_width() {
        // "hello" -- 5 units wide; half is 2 by truncating integer division
        // (this module's own documented rounding choice).
        let x = segment_start_for_kind(1_000, TabKind::Center, "hello", &|s| s.len() as i64);
        assert_eq!(x, 1_000 - 5 / 2);
    }

    #[test]
    fn segment_start_for_kind_right_starts_at_stop_minus_full_width() {
        let x = segment_start_for_kind(1_000, TabKind::Right, "hello", &|s| s.len() as i64);
        assert_eq!(x, 1_000 - 5);
    }

    #[test]
    fn segment_start_for_kind_decimal_aligns_the_dot_at_the_stop() {
        // "12.50" -- the '.' sits after "12" (2 units); everything from
        // the '.' onward is *not* subtracted -- only the digits ahead of
        // it right-align to the stop.
        let x = segment_start_for_kind(1_000, TabKind::Decimal, "12.50", &|s| s.len() as i64);
        assert_eq!(x, 1_000 - 2);
    }

    #[test]
    fn segment_start_for_kind_decimal_with_no_separator_falls_back_to_right() {
        // Documented judgment call: LR-A10's own text names no behavior
        // for a dot-less decimal-tab segment, so this mirrors `Right`.
        let with_no_dot =
            segment_start_for_kind(1_000, TabKind::Decimal, "hello", &|s| s.len() as i64);
        let right = segment_start_for_kind(1_000, TabKind::Right, "hello", &|s| s.len() as i64);
        assert_eq!(with_no_dot, right);
    }

    #[test]
    fn segment_start_for_kind_on_empty_following_text_collapses_every_kind_to_the_stop() {
        // Two adjacent tabs (or a trailing tab): the "following segment"
        // is empty, so every kind's own offset term is zero.
        for kind in [
            TabKind::Left,
            TabKind::Center,
            TabKind::Right,
            TabKind::Decimal,
        ] {
            assert_eq!(
                segment_start_for_kind(1_000, kind, "", &|s| s.len() as i64),
                1_000,
                "{kind:?}"
            );
        }
    }

    // ---- place_line_with_tabs: per-kind placement over real Ahem text ----

    #[test]
    fn place_line_with_tabs_center_tab_centers_the_following_segment_on_the_stop() {
        let mut props = bare_para_props();
        props.tab_lst = Some(TabList {
            stops: vec![tab_stop(1_000_000, Some(TabAlignKind::Center))],
            at: at(),
        });
        let (stops, pitch) = resolve_tab_config(&props);

        let text = "AB\tCD";
        let segs = place_line_with_tabs(text, 0, &stops, pitch, 0, measure_with_ahem);
        assert_eq!(segs.len(), 3, "{segs:?}");

        let ab_width = measure_with_ahem("AB");
        let cd_width = measure_with_ahem("CD");
        assert_eq!(segs[0].advance_emu, ab_width);

        // "CD" centers on the resolved stop (1_000_000): starts at
        // stop - cd_width/2, not at the stop itself (the old, kind-blind
        // "left" answer this test would also pass if the bug regressed).
        let expected_cd_start = 1_000_000 - cd_width / 2;
        assert_ne!(
            expected_cd_start, 1_000_000,
            "fixture sanity: centering must actually move the start"
        );
        assert_eq!(segs[1].x_emu, ab_width);
        assert_eq!(segs[1].advance_emu, expected_cd_start - ab_width);
        assert!(!segs[1].degenerate);
        assert_eq!(segs[2].x_emu, expected_cd_start);
        assert_eq!(segs[2].advance_emu, cd_width);
    }

    #[test]
    fn place_line_with_tabs_right_tab_ends_the_following_segment_at_the_stop() {
        let mut props = bare_para_props();
        props.tab_lst = Some(TabList {
            stops: vec![tab_stop(1_000_000, Some(TabAlignKind::Right))],
            at: at(),
        });
        let (stops, pitch) = resolve_tab_config(&props);

        let text = "AB\tCD";
        let segs = place_line_with_tabs(text, 0, &stops, pitch, 0, measure_with_ahem);
        let cd_width = measure_with_ahem("CD");
        let expected_cd_start = 1_000_000 - cd_width;

        assert_eq!(segs[2].x_emu, expected_cd_start);
        assert_eq!(segs[2].advance_emu, cd_width);
        // The segment's own trailing edge lands exactly on the stop.
        assert_eq!(expected_cd_start + cd_width, 1_000_000);
    }

    #[test]
    fn place_line_with_tabs_decimal_tab_aligns_the_dot_at_the_stop() {
        let mut props = bare_para_props();
        props.tab_lst = Some(TabList {
            stops: vec![tab_stop(1_000_000, Some(TabAlignKind::Decimal))],
            at: at(),
        });
        let (stops, pitch) = resolve_tab_config(&props);

        let text = "AB\t12.5";
        let segs = place_line_with_tabs(text, 0, &stops, pitch, 0, measure_with_ahem);
        assert_eq!(segs.len(), 3, "{segs:?}");
        assert_eq!(segs[2].range, 3..7, "\"12.5\" byte range after \"AB\\t\"");

        let before_dot_width = measure_with_ahem("12");
        let expected_start = 1_000_000 - before_dot_width;
        assert_eq!(segs[2].x_emu, expected_start);
        // The '.' itself (the third Ahem em in the segment) lands exactly
        // on the stop.
        assert_eq!(expected_start + before_dot_width, 1_000_000);
    }

    #[test]
    fn place_line_with_tabs_decimal_tab_with_no_separator_behaves_like_right() {
        let mut props = bare_para_props();
        props.tab_lst = Some(TabList {
            stops: vec![tab_stop(1_000_000, Some(TabAlignKind::Decimal))],
            at: at(),
        });
        let (stops, pitch) = resolve_tab_config(&props);

        let text = "AB\tCD"; // no '.' anywhere in the following segment
        let segs = place_line_with_tabs(text, 0, &stops, pitch, 0, measure_with_ahem);
        let cd_width = measure_with_ahem("CD");
        assert_eq!(segs[2].x_emu, 1_000_000 - cd_width);
    }
}
