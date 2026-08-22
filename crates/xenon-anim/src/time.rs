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
//! the corpus evidence).
//!
//! **AC-REQ-11's third clause (percentage-of-parent-time resolution)**,
//! spec text verbatim (`specs/spec08.tex:26`): "percentage-of-parent times
//! resolve against the parent's normalized duration where defined, else
//! compile opaque." [`parse_clock_value_ms_with_parent`] below closes this
//! for **`p:cTn@dur`** specifically: [`crate::node::compile_container`]/
//! [`crate::node::compile_behavior`]'s recursive walk threads each node's
//! immediate parent's own already-resolved duration (a concrete
//! [`ClockValue::Ms`], when the parent has one) down to that node's own
//! `dur` parse. "Where defined" is read literally: only a parent whose own
//! `dur` resolved to a concrete millisecond count counts as defined —
//! absent, `"indefinite"`, or itself raw/unresolved all fall to "else
//! compile opaque" ([`ClockValue::Raw`] plus
//! [`crate::diag::Diagnostic::UnresolvedPercentageClockValue`]).
//! **`p:cond@delay`** (the other clock-value attribute this module
//! normalizes) is now threaded a parent duration too, reusing this exact
//! function rather than a second mechanism: every
//! [`crate::trigger::parse_cond`] call site
//! ([`crate::node::compile_common_time_node`]'s `start_triggers` and
//! [`crate::node::nav_conds`]'s `prevCondLst`/`nextCondLst`) now passes
//! down the same `parent_duration_ms` already threaded to that call site's
//! own sibling `dur` resolution — see [`crate::trigger::parse_cond`]'s own
//! doc comment for exactly which value each call site passes and why. A
//! percentage `delay` (e.g. `"50%"`) resolves through the identical
//! "where defined, else compile opaque" rule `dur` already used; a
//! non-percentage `delay` is unaffected (this function delegates to
//! [`parse_clock_value_ms`] unchanged for those).

use crate::diag::{Diagnostic, InvalidValueHandling};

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
                attr: context.to_string(),
                raw: raw.to_string(),
                handling: InvalidValueHandling::Clamped,
                clamped_to: Some("0".to_string()),
                detail: format!("{context}: negative clock value {n} clamped to 0 (AC-REQ-11)"),
            });
            ClockValue::Ms(0)
        }
        Ok(n) if n > i64::from(MAX_CLOCK_MS) => {
            diags.push(Diagnostic::InvalidValue {
                attr: context.to_string(),
                raw: raw.to_string(),
                handling: InvalidValueHandling::Clamped,
                clamped_to: Some(MAX_CLOCK_MS.to_string()),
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

/// [`parse_clock_value_ms`], plus AC-REQ-11's third clause: a `raw` value
/// ending in `%` (e.g. `"50%"`) is a percentage-of-parent-time value,
/// resolved against `parent_duration_ms` — the immediate parent `p:cTn`'s
/// own already-normalized duration, `Some` only when that parent's `dur`
/// resolved to a concrete [`ClockValue::Ms`] (never `Some` for an absent,
/// `"indefinite"`, or raw-preserved parent duration — see this module's
/// own top doc comment for the full "where defined" reasoning). A `raw`
/// value with no `%` suffix delegates to [`parse_clock_value_ms`]
/// unchanged (identical behavior/diagnostics either way — this function is
/// a strict superset, not a divergent parse path).
pub fn parse_clock_value_ms_with_parent(
    raw: &str,
    context: &str,
    parent_duration_ms: Option<u32>,
    diags: &mut Vec<Diagnostic>,
) -> ClockValue {
    match raw.strip_suffix('%') {
        Some(pct_raw) => {
            resolve_percentage_clock_value(pct_raw, raw, context, parent_duration_ms, diags)
        }
        None => parse_clock_value_ms(raw, context, diags),
    }
}

/// AC-REQ-11's third clause, the percentage-resolution half of
/// [`parse_clock_value_ms_with_parent`]. `pct_raw` is `raw` with its
/// trailing `%` already stripped (e.g. `raw = "50%"` -> `pct_raw = "50"`).
fn resolve_percentage_clock_value(
    pct_raw: &str,
    raw: &str,
    context: &str,
    parent_duration_ms: Option<u32>,
    diags: &mut Vec<Diagnostic>,
) -> ClockValue {
    // Malformed percentage text (`"abc%"`, `""%"`, `"NaN%"`, ...) is the
    // same "present but unparseable" shape `parse_clock_value_ms` already
    // diagnoses for a non-percentage value -- same diagnostic variant, so
    // a caller scanning diagnostics doesn't need a third "kind of
    // unparseable" to recognize.
    let Ok(pct) = pct_raw.parse::<f64>() else {
        diags.push(Diagnostic::UnparseableClockValue {
            context: context.to_string(),
            raw: raw.to_string(),
        });
        return ClockValue::Raw(raw.to_string());
    };
    if !pct.is_finite() {
        diags.push(Diagnostic::UnparseableClockValue {
            context: context.to_string(),
            raw: raw.to_string(),
        });
        return ClockValue::Raw(raw.to_string());
    }

    // "where defined" (spec08.tex, AC-REQ-11's third clause, verbatim) --
    // only a parent with a concretely resolved millisecond duration
    // counts; everything else is "else compile opaque".
    let Some(parent_ms) = parent_duration_ms else {
        diags.push(Diagnostic::UnresolvedPercentageClockValue {
            context: context.to_string(),
            raw: raw.to_string(),
        });
        return ClockValue::Raw(raw.to_string());
    };

    let resolved = (f64::from(parent_ms) * pct / 100.0).round();

    if resolved < 0.0 {
        diags.push(Diagnostic::InvalidValue {
            attr: context.to_string(),
            raw: raw.to_string(),
            handling: InvalidValueHandling::Clamped,
            clamped_to: Some("0".to_string()),
            detail: format!(
                "{context}: percentage clock value {raw:?} resolved to a negative \
                 value against parent duration {parent_ms}ms, clamped to 0 (AC-REQ-11)"
            ),
        });
        return ClockValue::Ms(0);
    }
    if resolved > f64::from(MAX_CLOCK_MS) {
        diags.push(Diagnostic::InvalidValue {
            attr: context.to_string(),
            raw: raw.to_string(),
            handling: InvalidValueHandling::Clamped,
            clamped_to: Some(MAX_CLOCK_MS.to_string()),
            detail: format!(
                "{context}: percentage clock value {raw:?} resolved to {resolved}ms against \
                 parent duration {parent_ms}ms, beyond the 24h ceiling, clamped to \
                 {MAX_CLOCK_MS}ms (AC-REQ-11)"
            ),
        });
        return ClockValue::Ms(MAX_CLOCK_MS);
    }

    // `resolved` is finite and within [0, MAX_CLOCK_MS] here (both branches
    // above are exhaustive over the excluded ranges), so this always fits
    // u32 -- the same reasoning `parse_clock_value_ms`'s own final arm
    // states for its i64 case.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let ms = resolved as u32;
    ClockValue::Ms(ms)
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
/// `p:cTn id="2" dur="indefinite" nodeType="mainSeq" ...` both author
/// (neither carries a `repeatCount` attribute at all — the mainSeq's other
/// attributes, today an `endSync`, never included one): PowerPoint's own top-level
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
        // The full Appendix E detail dictionary, not just the prose: the
        // clamp carries {attr, raw, handling, clamped_to} so the verify
        // layer can surface it without re-parsing the message.
        assert!(matches!(
            &diags[0],
            Diagnostic::InvalidValue { attr, raw, handling: InvalidValueHandling::Clamped, clamped_to: Some(c), detail }
                if attr == "p:cond@delay" && raw == "-50" && c == "0" && detail.contains("-50")
        ));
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
        assert!(matches!(
            &diags[0],
            Diagnostic::InvalidValue { attr, raw, handling: InvalidValueHandling::Clamped, clamped_to: Some(c), detail }
                if attr == "p:cTn@dur" && raw == "100000000" && c == "86400000"
                    && detail.contains("100000000")
        ));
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

    // -- parse_clock_value_ms_with_parent (AC-REQ-11's third clause) ----

    /// A non-percentage value delegates unchanged to
    /// `parse_clock_value_ms`, even with a parent duration available --
    /// the parent parameter must not leak into the plain-integer path.
    #[test]
    fn non_percentage_value_delegates_unchanged_regardless_of_parent() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms_with_parent("3000", "p:cTn@dur", Some(9000), &mut diags),
            ClockValue::Ms(3000)
        );
        assert!(diags.is_empty());
    }

    /// The headline case: a percentage resolves against a concretely
    /// defined parent duration -- the resolved value is computed here via
    /// the exact same "percent of parent" arithmetic the spec's own text
    /// describes, independently of the implementation, so a wrong
    /// percentage calculation in `resolve_percentage_clock_value` would
    /// actually be caught rather than rubber-stamped by a hardcoded
    /// expectation that happens to match.
    #[test]
    fn percentage_resolves_against_a_defined_parent_duration() {
        let parent_ms: u32 = 7400;
        let pct: f64 = 33.5;
        let expected = (f64::from(parent_ms) * pct / 100.0).round() as u32;
        // Sanity: this is a real, non-trivial rounding case (not a value
        // that would also pass under a broken formula like `pct` alone or
        // `parent_ms - pct`).
        assert_eq!(expected, 2479);

        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms_with_parent("33.5%", "p:cTn@dur", Some(parent_ms), &mut diags),
            ClockValue::Ms(expected)
        );
        assert!(
            diags.is_empty(),
            "a clean resolution has no diagnostic: {diags:?}"
        );
    }

    /// "where defined" (spec08.tex, AC-REQ-11's third clause, verbatim):
    /// no parent duration at all (`None`) -- e.g. a root `p:cTn`, or a
    /// parent whose own `dur` was absent/indefinite/raw -- "else compile
    /// opaque": kept raw, with `UnresolvedPercentageClockValue` pushed,
    /// not silently dropped or guessed as zero.
    #[test]
    fn percentage_with_no_defined_parent_duration_compiles_opaque() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms_with_parent("50%", "p:cTn@dur", None, &mut diags),
            ClockValue::Raw("50%".to_string())
        );
        assert_eq!(diags.len(), 1);
        assert!(matches!(
            &diags[0],
            Diagnostic::UnresolvedPercentageClockValue { context, raw }
                if context == "p:cTn@dur" && raw == "50%"
        ));
    }

    /// A percentage whose own numeric text doesn't parse at all (distinct
    /// from the "no parent" case above) is diagnosed as unparseable, the
    /// same variant a non-percentage garbage value gets -- even when a
    /// parent duration *is* available, since the failure is in the
    /// percentage syntax itself, not the resolution.
    #[test]
    fn malformed_percentage_text_is_unparseable_even_with_a_defined_parent() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms_with_parent("abc%", "p:cTn@dur", Some(5000), &mut diags),
            ClockValue::Raw("abc%".to_string())
        );
        assert_eq!(diags.len(), 1);
        assert!(matches!(
            &diags[0],
            Diagnostic::UnparseableClockValue { context, raw }
                if context == "p:cTn@dur" && raw == "abc%"
        ));
    }

    /// A percentage beyond 100% that pushes the resolved value past the
    /// 24h ceiling still clamps + diagnoses, per AC-REQ-11's fourth clause
    /// applying identically to a percentage-resolved value.
    #[test]
    fn percentage_resolution_beyond_24h_ceiling_clamps_and_diagnoses() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms_with_parent("200%", "p:cTn@dur", Some(MAX_CLOCK_MS), &mut diags),
            ClockValue::Ms(MAX_CLOCK_MS)
        );
        assert_eq!(diags.len(), 1);
        assert!(matches!(
            &diags[0],
            Diagnostic::InvalidValue { attr, raw, handling: InvalidValueHandling::Clamped, clamped_to: Some(c), detail }
                if attr == "p:cTn@dur" && raw == "200%" && c == "86400000"
                    && detail.contains("200%")
        ));
    }

    /// A negative percentage resolves to a negative value, clamped to 0 --
    /// AC-REQ-11's second clause applying identically here too.
    #[test]
    fn negative_percentage_resolution_clamps_to_zero_and_diagnoses() {
        let mut diags = Vec::new();
        assert_eq!(
            parse_clock_value_ms_with_parent("-10%", "p:cTn@dur", Some(5000), &mut diags),
            ClockValue::Ms(0)
        );
        assert_eq!(diags.len(), 1);
        assert!(matches!(
            &diags[0],
            Diagnostic::InvalidValue { attr, raw, handling: InvalidValueHandling::Clamped, clamped_to: Some(c), detail }
                if attr == "p:cTn@dur" && raw == "-10%" && c == "0" && detail.contains("-10%")
        ));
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
