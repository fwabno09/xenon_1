//! AC-REQ-11 time normalization.
//!
//! ECMA-376's `ST_TLTime`-shaped clock values (`p:cTn@dur`, `p:cond@delay`)
//! are already authored as a plain millisecond integer, or the literal
//! string `"indefinite"` — there is no unit *scaling* to do here (unlike
//! `p:cTn@repeatCount`, a distinct thousandths-of-a-repeat integer handled
//! by [`RepeatCount`] below). AC-REQ-11 (`specs/spec08.tex:26`) states four
//! normalization rules: recognize `"indefinite"`; clamp a negative value to
//! 0 with a diagnostic; clamp a value beyond 24h (86,400,000 ms — the same
//! ceiling the IR schema table puts on `duration_ms`) with a diagnostic;
//! and treat anything that parses as neither `"indefinite"` nor an integer
//! as raw-preserved, per the v1.9 node-mapping table's own "delays/
//! conditions" row (clock values parsed to ms integers, unparseable kept
//! raw with a diagnostic).
//!
//! This module's own doc comment used to stop there, silently omitting the
//! requirement's fourth clause — flagged in `docs/Gaps.md` §4 ("AC-REQ-11
//! until-next-click gap") and closed by [`resolve_repeat`] below:
//! "indefinite durations map to `repeat.until_next_click`". That fourth
//! clause is about a *duration* (`p:cTn@dur="indefinite"`) resolving into
//! the *repeat* field, a distinct concept from `p:cTn@repeatCount=
//! "indefinite"` ([`RepeatCount::Indefinite`], "repeat this fixed-length
//! cycle forever"): a node whose own `dur` is indefinite has no fixed cycle
//! to repeat at all, it simply keeps running until the next click or
//! navigation event ends it — real PowerPoint's `mainSeq`/`tmRoot` nodes
//! are the canonical example (see `resolve_repeat`'s own doc comment for
//! the corpus evidence). AC-REQ-11's third clause (percentage-of-parent-
//! time resolution) remains unaddressed — out of this round's own stated
//! scope, and still an open gap per `docs/Gaps.md` §4's own prior-pass
//! finding.

use crate::diag::Diagnostic;

/// AC-REQ-11's own stated ceiling: "clock values beyond 24h clamp".
pub const MAX_CLOCK_MS: u32 = 86_400_000;

/// One normalized clock value: a concrete millisecond count, or
/// PowerPoint's `"indefinite"` sentinel — kept as its own variant, never
/// folded into a numeric sentinel (v1.9 node-mapping table: `dur:
/// "indefinite"` … "string form, never a sentinel number").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClockValue {
    /// A concrete duration/delay, already clamped into `0..=MAX_CLOCK_MS`.
    Ms(u32),
    /// The `"indefinite"` sentinel.
    Indefinite,
    /// Present but neither `"indefinite"` nor a parseable integer — kept
    /// verbatim (the diagnostic itself is pushed by this module; this
    /// variant only carries the raw text forward for the caller).
    Raw(String),
}

/// Parse one `ST_TLTime`-shaped clock-value attribute (`dur` or `delay`),
/// already in milliseconds. `context` names the attribute for diagnostic
/// text (e.g. `"p:cTn@dur"`, `"p:cond@delay"`) — never round-tripped into
/// any IR field, purely a human-readable detail.
pub fn parse_clock_value_ms(raw: &str, context: &str, diags: &mut Vec<Diagnostic>) -> ClockValue {
    if raw == "indefinite" {
        return ClockValue::Indefinite;
    }
    match raw.parse::<i64>() {
        Ok(n) if n < 0 => {
            diags.push(Diagnostic::InvalidValue {
                detail: format!("{context}: negative clock value {n} clamped to 0 (AC-REQ-11)"),
            });
            ClockValue::Ms(0)
        }
        Ok(n) if n > i64::from(MAX_CLOCK_MS) => {
            diags.push(Diagnostic::InvalidValue {
                detail: format!(
                    "{context}: clock value {n}ms beyond the 24h ceiling, clamped to \
                     {MAX_CLOCK_MS}ms (AC-REQ-11)"
                ),
            });
            ClockValue::Ms(MAX_CLOCK_MS)
        }
        // n is in [0, MAX_CLOCK_MS] here (both branches above are
        // exhaustive over the excluded ranges), so this always fits u32.
        Ok(n) => ClockValue::Ms(u32::try_from(n).unwrap_or(MAX_CLOCK_MS)),
        Err(_) => {
            diags.push(Diagnostic::UnparseableClockValue {
                context: context.to_string(),
                raw: raw.to_string(),
            });
            ClockValue::Raw(raw.to_string())
        }
    }
}

/// One normalized `p:cTn@repeatCount`: already authored in thousandths of
/// a repeat (ECMA `ST_TLTimeNodeRepeatCount`, e.g. `"200000"` means 200
/// repeats — a distinct unit convention from [`ClockValue`]'s plain
/// milliseconds), or `"indefinite"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepeatCount {
    /// The authored integer, verbatim (thousandths of a repeat).
    CountX1000(u32),
    /// The `"indefinite"` sentinel (`p:cTn@repeatCount="indefinite"`,
    /// authored on the attribute this variant's own enum models): repeat a
    /// fixed-length cycle forever. **Not** the same thing as
    /// [`RepeatCount::UntilNextClick`] below — that variant is never
    /// parsed off `repeatCount` at all, it is *derived* from a completely
    /// different attribute (`p:cTn@dur`).
    Indefinite,
    /// Present but neither `"indefinite"` nor a parseable non-negative
    /// integer — kept verbatim.
    Raw(String),
    /// AC-REQ-11's fourth normalization clause: derived (never parsed
    /// directly off any one attribute) when `p:cTn@dur="indefinite"` and
    /// the node's own `p:cTn@repeatCount` was not itself authored — see
    /// [`resolve_repeat`]'s own doc comment for exactly when this applies
    /// and why it never overwrites an explicitly authored `repeatCount`.
    UntilNextClick,
}

/// AC-REQ-11's fourth normalization clause, applied after both `dur` and
/// `repeatCount` have already been independently parsed off one `p:cTn`:
/// "indefinite durations map to `repeat.until_next_click`."
///
/// **Precedence: an explicitly authored `repeatCount` always wins.** This
/// crate's own standing posture is to never let a derived/inferred value
/// override authored data (the same posture [`crate::node::BehaviorNode::
/// target`] takes — a resolved value is never replaced by a guess). A real
/// deck could in principle author both `dur="indefinite"` *and* an explicit
/// `repeatCount` on the same `p:cTn` (however semantically unusual that
/// combination would be); when it does, `repeat` here comes back exactly
/// as [`parse_repeat_count`] produced it, untouched by this function.
///
/// **When `repeat` is `None` (no `repeatCount` attribute authored at all)
/// and `dur` parsed to [`ClockValue::Indefinite`]**, this returns
/// `Some(RepeatCount::UntilNextClick)` instead of leaving `repeat` absent —
/// the real-world shape `corpus/00_smoke/anim-timing.pptx`'s own
/// `p:cTn id="1" dur="indefinite" ... nodeType="tmRoot"` and
/// `p:cTn id="2" dur="indefinite" nodeType="mainSeq"` both author (neither
/// carries a `repeatCount` attribute at all): PowerPoint's own top-level
/// timing containers, which have no natural end of their own and simply
/// keep running until the viewer clicks or navigates past the slide.
///
/// Every other combination (`dur` not indefinite, or already `None`) is a
/// no-op: `repeat` passes through unchanged.
#[must_use]
pub fn resolve_repeat(
    dur: Option<&ClockValue>,
    repeat: Option<RepeatCount>,
) -> Option<RepeatCount> {
    match (repeat, dur) {
        (Some(explicit), _) => Some(explicit),
        (None, Some(ClockValue::Indefinite)) => Some(RepeatCount::UntilNextClick),
        (None, _) => None,
    }
}

/// Parse one `p:cTn@repeatCount` value.
pub fn parse_repeat_count(raw: &str, diags: &mut Vec<Diagnostic>) -> RepeatCount {
    if raw == "indefinite" {
        return RepeatCount::Indefinite;
    }
    match raw.parse::<u32>() {
        Ok(n) => RepeatCount::CountX1000(n),
        Err(_) => {
            diags.push(Diagnostic::UnparseableClockValue {
                context: "p:cTn@repeatCount".to_string(),
                raw: raw.to_string(),
            });
            RepeatCount::Raw(raw.to_string())
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn indefinite_dur_has_no_diagnostic() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms("indefinite", "p:cTn@dur", &mut diags),
            ClockValue::Indefinite
        );
        assert!(diags.is_empty(), "indefinite is not an anomaly: {diags:?}");
    }

    /// Real value observed in `Test_Examples/pptx/poi_keyframes.pptx`'s
    /// own `p:animEffect/p:cBhvr/p:cTn@dur="3000"`.
    #[test]
    fn plain_millisecond_value_round_trips_with_no_diagnostic() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms("3000", "p:cTn@dur", &mut diags),
            ClockValue::Ms(3000)
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn negative_delay_clamps_to_zero_and_diagnoses() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms("-50", "p:cond@delay", &mut diags),
            ClockValue::Ms(0)
        );
        assert_eq!(diags.len(), 1);
        assert!(matches!(&diags[0], Diagnostic::InvalidValue { detail } if detail.contains("-50")));
    }

    #[test]
    fn value_at_exactly_24h_is_not_clamped() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms("86400000", "p:cTn@dur", &mut diags),
            ClockValue::Ms(86_400_000)
        );
        assert!(diags.is_empty(), "the boundary itself is legal: {diags:?}");
    }

    #[test]
    fn value_beyond_24h_clamps_and_diagnoses() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms("100000000", "p:cTn@dur", &mut diags),
            ClockValue::Ms(86_400_000)
        );
        assert_eq!(diags.len(), 1);
        assert!(
            matches!(&diags[0], Diagnostic::InvalidValue { detail } if detail.contains("100000000"))
        );
    }

    #[test]
    fn unparseable_value_is_kept_raw_and_diagnosed() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms("PT3S", "p:cond@delay", &mut diags),
            ClockValue::Raw("PT3S".to_string())
        );
        assert_eq!(diags.len(), 1);
        assert!(matches!(
            &diags[0],
            Diagnostic::UnparseableClockValue { context, raw }
                if context == "p:cond@delay" && raw == "PT3S"
        ));
    }

    /// Order/structure check (standing discipline): a pre-existing
    /// diagnostic must survive untouched, and the new one must be
    /// *appended* after it, not prepended or replacing it.
    #[test]
    fn diagnostic_is_appended_after_any_pre_existing_entries() {
        let mut diags = vec![Diagnostic::UnsupportedFeature {
            detail: "pre-existing".to_string(),
        }];
        parse_clock_value_ms("-1", "p:cond@delay", &mut diags);
        assert_eq!(diags.len(), 2);
        assert!(
            matches!(&diags[0], Diagnostic::UnsupportedFeature { detail } if detail == "pre-existing")
        );
        assert!(matches!(&diags[1], Diagnostic::InvalidValue { .. }));
    }

    #[test]
    fn repeat_count_indefinite() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_repeat_count("indefinite", &mut diags),
            RepeatCount::Indefinite
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn repeat_count_thousandths_integer() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_repeat_count("200000", &mut diags),
            RepeatCount::CountX1000(200_000)
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn repeat_count_unparseable_is_raw_and_diagnosed() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_repeat_count("oops", &mut diags),
            RepeatCount::Raw("oops".to_string())
        );
        assert_eq!(diags.len(), 1);
        assert!(matches!(
            &diags[0],
            Diagnostic::UnparseableClockValue { context, raw }
                if context == "p:cTn@repeatCount" && raw == "oops"
        ));
    }

    // -- resolve_repeat (AC-REQ-11's fourth clause) --------------------

    /// The headline case this round closes: `dur="indefinite"` with no
    /// `repeatCount` authored at all derives `UntilNextClick` — the real
    /// shape `corpus/00_smoke/anim-timing.pptx`'s own `tmRoot`/`mainSeq`
    /// nodes author (see `resolve_repeat`'s own doc comment).
    #[test]
    fn indefinite_dur_with_no_repeat_count_derives_until_next_click() {
        assert_eq!(
            resolve_repeat(Some(&ClockValue::Indefinite), None),
            Some(RepeatCount::UntilNextClick)
        );
    }

    /// An explicitly authored `repeatCount` is never overwritten by the
    /// derivation, even when `dur="indefinite"` is *also* present —
    /// authored data always wins over an inferred default.
    #[test]
    fn explicit_repeat_count_is_not_overwritten_by_an_indefinite_dur() {
        assert_eq!(
            resolve_repeat(
                Some(&ClockValue::Indefinite),
                Some(RepeatCount::CountX1000(2000))
            ),
            Some(RepeatCount::CountX1000(2000)),
            "the explicitly authored repeatCount survives untouched"
        );
    }

    /// Same precedence check, but the explicit value is itself
    /// `RepeatCount::Indefinite` (`repeatCount="indefinite"`, a real,
    /// different attribute from `dur`) — must not be silently coerced into
    /// `UntilNextClick` just because both happen to say "indefinite".
    #[test]
    fn explicit_indefinite_repeat_count_is_not_coerced_into_until_next_click() {
        assert_eq!(
            resolve_repeat(Some(&ClockValue::Indefinite), Some(RepeatCount::Indefinite)),
            Some(RepeatCount::Indefinite),
            "repeatCount=\"indefinite\" and dur=\"indefinite\" are different \
             attributes with different meanings; the authored one wins"
        );
    }

    /// A concrete, finite `dur` never derives anything — `repeat` stays
    /// `None` when the attribute was never authored.
    #[test]
    fn finite_dur_with_no_repeat_count_derives_nothing() {
        assert_eq!(resolve_repeat(Some(&ClockValue::Ms(500)), None), None);
    }

    /// No `dur` attribute authored at all (the common case for a bare
    /// `p:set`) is likewise a no-op.
    #[test]
    fn absent_dur_with_no_repeat_count_derives_nothing() {
        assert_eq!(resolve_repeat(None, None), None);
    }
}
