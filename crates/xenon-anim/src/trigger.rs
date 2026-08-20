//! Trigger/condition normalization — SPEC-08's own "Trigger & condition
//! mapping (expanded)" table, applied to one `p:cond` element at a time.
//!
//! Priority order (not spelled out as a numbered list in the spec table
//! itself, but required by a real fixture that authors both at once —
//! `Test_Examples/pptx/poi_keyframes.pptx`'s own `p:seq/p:prevCondLst/
//! p:cond` carries *both* `evt="onPrev"` **and** `delay="0"`
//! simultaneously): an `evt`-named row (`onPrev`/`onNext`/`onBegin`/
//! `onEnd`/`onClick`+`spTgt`) is matched *before* falling back to the
//! generic `delay`-only rows — otherwise that real condition would
//! misclassify as `Auto{delay_ms:0}` instead of `NavPrev`.

use crate::diag::Diagnostic;
use crate::raw;
use crate::target::{resolve_spid, tgtel_child_kind};
use crate::time::{parse_clock_value_ms_with_parent, ClockValue};
use xenon_model::object_id::ObjectId;
use xenon_model::tree::{RawTree, ShapeTree};

/// One normalized trigger/condition (SPEC-08 "Trigger & condition mapping
/// (expanded)").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    /// `cond@delay="N"` (no more specific `evt` match below) — "delay
    /// alone = after-previous".
    Auto {
        /// The normalized delay, already clamped per AC-REQ-11.
        delay_ms: u32,
    },
    /// `cond@delay="indefinite"` with no `evt` — PowerPoint's
    /// click-to-advance encoding.
    Click,
    /// `cond/tgtEl + evt="onClick"` — an interactive trigger gated on a
    /// specific shape.
    ClickTarget {
        /// `None` either when the `spTgt@spid` didn't resolve (AC-REQ-2's
        /// own "target resolved or diagnosed" — a [`Diagnostic::
        /// BrokenTarget`] was already pushed in that case) or when
        /// `p:tgtEl` names a kind other than `p:spTgt` (`p:sldTgt`,
        /// `p:inkTgt`, etc. — a [`Diagnostic::UnsupportedFeature`] was
        /// already pushed instead; see [`click_target_trigger`]'s own doc
        /// comment for the full breakdown of which case pushes which
        /// diagnostic).
        target: Option<ObjectId>,
    },
    /// `evt="onPrev"`.
    NavPrev,
    /// `evt="onNext"`.
    NavNext,
    /// `evt="onBegin" + p:tn@val="N"` — `N` is the **authored** `p:cTn@id`
    /// being referenced, not yet an eventual IR node id: AC-REQ-10's
    /// deterministic id assignment (this spec's own two disagreeing
    /// schemes — the IR-schema table's `"n"+ordinal` vs. the
    /// self-contained-core-reference section's `t{slide}.{child-index
    /// chain}` path form) is out of this slice's scope (see this crate's
    /// own top-level doc comment), so there is no IR node id yet for this
    /// to resolve *to*.
    NodeBegin {
        /// The referenced `p:cTn@id`, verbatim.
        ctn_id: u32,
    },
    /// `evt="onEnd" + p:tn@val="N"` — see [`Trigger::NodeBegin`].
    NodeEnd {
        /// The referenced `p:cTn@id`, verbatim.
        ctn_id: u32,
    },
    /// A `p:cond` shape this slice's table doesn't map at all: an `evt`
    /// token outside the five this enum specially names, with **no**
    /// `delay` attribute either to fall back on (see this variant's own
    /// "priority order" caveat below); an `onClick` with no `p:tgtEl` at
    /// all and no `delay` either (an `onClick` whose own `tgtEl` names a
    /// non-`spTgt` kind — `p:sldTgt`, `p:inkTgt`, etc. — no longer reaches
    /// this variant at all: see [`click_target_trigger`]'s own doc
    /// comment); or a `p:cond` with neither `delay` nor `evt` at all.
    /// Carried forward verbatim rather than dropped or misclassified. Deliberately
    /// **not** diagnosed: an authored-but-unclassified shape is a real
    /// gap in this slice's own table coverage, not an anomaly in the
    /// *input* the way a broken target or an out-of-range clock value is
    /// — see [`Diagnostic::DanglingNodeReference`] for the one
    /// `onBegin`/`onEnd` sub-case that *does* get diagnosed (a
    /// structurally absent `p:tn` reference, which the table's own text
    /// calls "dangling").
    ///
    /// **A real, verified simplification worth stating plainly**: an
    /// `evt` token outside the five named rows that *does* also carry a
    /// `delay` (real fixtures always author one on `endCondLst`-style
    /// conditions — e.g. `evt="onStopAudio" delay="0"`,
    /// `Test_Examples/pptx/lo_sd_narration.pptx`'s own shape) does
    /// **not** reach this variant at all: it falls through to the
    /// generic delay-based rows below and comes out as `Auto`/`Click`,
    /// its own `evt` name silently dropped. This slice's own trigger
    /// table only names five `evt` values as taking priority over
    /// `delay`; every other `evt` value is, in effect, currently treated
    /// as if it weren't there.
    Unrecognized {
        /// Human-readable detail of what was actually authored.
        raw: String,
    },
}

/// Parse one `p:cond` element into a [`Trigger`]. `part_name`/`shapes`
/// back the `onClick`+`spTgt` row's own target resolution.
/// `parent_duration_ms` is AC-REQ-11's third clause threaded down to this
/// `p:cond@delay`'s own percentage resolution (see
/// [`crate::time::parse_clock_value_ms_with_parent`]'s own doc comment for
/// the "where defined, else compile opaque" rule) — each caller passes the
/// exact same value it already threads to its own sibling `p:cTn@dur`
/// resolution: [`crate::node::compile_common_time_node`] passes down its
/// own `parent_duration_ms` parameter unchanged (this `p:cond` lives in
/// that same `p:cTn`'s own `p:stCondLst`, a sibling of `dur`, not a child
/// of it — so it shares `dur`'s own parent, not the `p:cTn`'s own
/// resolved duration); [`crate::node::nav_trigger`] does the same for a
/// `p:seq@prevCondLst`/`nextCondLst` cond, which lives directly under the
/// `p:seq` element itself (a sibling of that seq's own `p:cTn`, not nested
/// inside it) — so it too shares the seq's own parent duration, not the
/// seq's own resolved value.
pub fn parse_cond(
    tree: &RawTree,
    cond: usize,
    part_name: &str,
    shapes: &ShapeTree,
    parent_duration_ms: Option<u32>,
    diags: &mut Vec<Diagnostic>,
) -> Trigger {
    let evt = raw::attr(tree, cond, b"evt");
    let delay = raw::attr(tree, cond, b"delay");

    match evt.as_deref() {
        Some("onPrev") => return Trigger::NavPrev,
        Some("onNext") => return Trigger::NavNext,
        Some("onBegin") | Some("onEnd") => {
            return node_ref_trigger(tree, cond, evt.as_deref().unwrap_or_default(), diags);
        }
        Some("onClick") => {
            if let Some(target_trigger) = click_target_trigger(tree, cond, part_name, shapes, diags)
            {
                return target_trigger;
            }
            // Falls through only when `p:tgtEl` is absent entirely --
            // isn't one of this slice's own named rows, see
            // `Trigger::Unrecognized`'s own doc comment. A present
            // `p:tgtEl` naming a non-`spTgt` kind (`p:sldTgt`, `p:inkTgt`,
            // etc.) is now handled *inside* `click_target_trigger` itself
            // (diagnosed, `Some(..)` returned) -- see that function's own
            // doc comment.
        }
        _ => {}
    }

    if let Some(delay_raw) = delay.as_deref() {
        return match parse_clock_value_ms_with_parent(
            delay_raw,
            "p:cond@delay",
            parent_duration_ms,
            diags,
        ) {
            ClockValue::Indefinite if evt.is_none() => Trigger::Click,
            ClockValue::Ms(ms) => Trigger::Auto { delay_ms: ms },
            ClockValue::Indefinite => Trigger::Unrecognized {
                raw: format!("evt={evt:?} delay=indefinite"),
            },
            // `raw_delay` reaches here either genuinely unparseable (a
            // `Diagnostic::UnparseableClockValue` was already pushed) or a
            // syntactically valid percentage with nothing concrete to
            // resolve against (a `Diagnostic::UnresolvedPercentageClockValue`
            // was already pushed instead) -- the diagnostic already pushed
            // (by `parse_clock_value_ms_with_parent`) distinguishes the two
            // precisely; this label just says "not resolved to a concrete
            // ms value", not which of the two reasons.
            ClockValue::Raw(raw_delay) => Trigger::Unrecognized {
                raw: format!("delay={raw_delay:?} (raw, not resolved to ms)"),
            },
        };
    }

    Trigger::Unrecognized {
        raw: format!("evt={evt:?} delay={delay:?} (no table row matched)"),
    }
}

/// `evt="onBegin"/"onEnd"` row: resolve the `p:tn@val` back-reference, or
/// diagnose it as dangling when structurally absent (see
/// [`Diagnostic::DanglingNodeReference`]'s own doc comment for the exact,
/// narrower-than-the-table scope of what "dangling" means here).
fn node_ref_trigger(
    tree: &RawTree,
    cond: usize,
    evt: &str,
    diags: &mut Vec<Diagnostic>,
) -> Trigger {
    let ctn_id = raw::find_child(tree, cond, b"tn")
        .and_then(|t| raw::attr(tree, t, b"val"))
        .and_then(|v| v.parse::<u32>().ok());
    match (evt, ctn_id) {
        ("onBegin", Some(id)) => Trigger::NodeBegin { ctn_id: id },
        ("onEnd", Some(id)) => Trigger::NodeEnd { ctn_id: id },
        _ => {
            diags.push(Diagnostic::DanglingNodeReference {
                evt: evt.to_string(),
            });
            Trigger::Unrecognized {
                raw: format!("evt={evt} (dangling p:tn reference)"),
            }
        }
    }
}

/// `evt="onClick"` row: `Some(ClickTarget{..})` whenever `p:tgtEl` is
/// present at all (the row this slice's table actually names); `None`
/// only when `p:tgtEl` itself is absent entirely, signalling the caller to
/// fall through to the generic rows instead.
///
/// Two sub-shapes reach `Some(ClickTarget{..})`:
/// - `p:tgtEl/p:spTgt` present: `spid` resolved (or diagnosed as
///   [`Diagnostic::BrokenTarget`] per AC-REQ-2's "target resolved or
///   diagnosed" when it doesn't).
/// - `p:tgtEl` present but naming a kind other than `p:spTgt`
///   (`p:sldTgt`, `p:inkTgt`, or any other kind this slice doesn't model)
///   — the exact sibling shape `node.rs`'s own `compile_behavior` already
///   diagnoses for a *behavior's* own `p:tgtEl` (see that function's doc
///   comment): `target: None`, plus [`Diagnostic::UnsupportedFeature`]
///   pushed with the identical `"unmodeled p:tgtEl target kind: p:<kind>"`
///   wording, per the v1.9 node-mapping table's own `p:tgtEl/inkTgt` etc.
///   row ("unmodeled target kinds: raw + approx mark"). Previously this
///   sub-shape silently fell through to the generic delay-based rows
///   below and came out as `Auto`/`Click`/`Unrecognized` with the
///   `onClick` intent dropped entirely and nothing diagnosed — this is
///   the gap this function now closes, deliberately left open by the
///   `compile_behavior` round that fixed the sibling case (see that
///   commit's own message).
///
/// A `p:tgtEl` with no element child at all (nothing for
/// [`tgtel_child_kind`] to name) still resolves `Some(ClickTarget{target:
/// None})` here, but with no diagnostic — there is no kind to report, and
/// unlike a `spTgt` this isn't a resolution failure either. Judgment call:
/// the table's own "target resolved or diagnosed" language presumes a
/// named target exists to resolve or diagnose; a `p:tgtEl` authored empty
/// isn't a shape this crate has observed in a real fixture, so this is
/// documented here rather than guessed at silently.
fn click_target_trigger(
    tree: &RawTree,
    cond: usize,
    part_name: &str,
    shapes: &ShapeTree,
    diags: &mut Vec<Diagnostic>,
) -> Option<Trigger> {
    let tgt_el = raw::find_child(tree, cond, b"tgtEl")?;

    if let Some(sp_tgt) = raw::find_child(tree, tgt_el, b"spTgt") {
        let spid = raw::attr(tree, sp_tgt, b"spid").and_then(|v| v.parse::<u32>().ok());
        let target = spid.and_then(|id| {
            let resolved = resolve_spid(part_name, id, shapes);
            if resolved.is_none() {
                diags.push(Diagnostic::BrokenTarget { spid: id });
            }
            resolved
        });
        return Some(Trigger::ClickTarget { target });
    }

    if let Some(kind) = tgtel_child_kind(tree, tgt_el) {
        diags.push(Diagnostic::UnsupportedFeature {
            detail: format!("unmodeled p:tgtEl target kind: p:{kind}"),
        });
    }
    Some(Trigger::ClickTarget { target: None })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::test_support::{lift, slide_xml, PART_NAME};
    use xenon_model::tree::XmlLimits;

    fn cond_tree(cond_xml: &str) -> RawTree {
        let wrapped = format!(
            "<p:stCondLst xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">\
             {cond_xml}</p:stCondLst>"
        );
        RawTree::parse(wrapped.as_bytes(), &XmlLimits::default()).expect("test XML parses")
    }

    fn sp(id: u32) -> String {
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"S{id}\"/><p:cNvSpPr/><p:nvPr/>\
             </p:nvSpPr><p:spPr/></p:sp>"
        )
    }

    #[test]
    fn delay_alone_is_auto() {
        let tree = cond_tree("<p:cond delay=\"0\"/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::Auto { delay_ms: 0 }
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn indefinite_delay_with_no_evt_is_click() {
        let tree = cond_tree("<p:cond delay=\"indefinite\"/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::Click
        );
        assert!(diags.is_empty());
    }

    /// Priority check (this module's own doc comment): `evt="onPrev"`
    /// wins even though `delay="0"` is *also* present on the same
    /// element — the exact real-fixture shape
    /// `poi_keyframes.pptx`'s own `p:seq/p:prevCondLst/p:cond` authors.
    #[test]
    fn evt_on_prev_wins_over_a_simultaneously_present_delay() {
        let tree = cond_tree("<p:cond evt=\"onPrev\" delay=\"0\"/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::NavPrev
        );
    }

    #[test]
    fn evt_on_next() {
        let tree = cond_tree("<p:cond evt=\"onNext\" delay=\"0\"/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::NavNext
        );
    }

    #[test]
    fn on_click_with_resolvable_sp_tgt_resolves_the_target() {
        let tree = cond_tree(
            "<p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"4\"/></p:tgtEl></p:cond>",
        );
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let with_shape = lift(&slide_xml(&sp(4), ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &with_shape.tree, None, &mut diags),
            Trigger::ClickTarget {
                target: Some(ObjectId::derive_shape(PART_NAME, 4))
            }
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn on_click_with_unresolvable_sp_tgt_diagnoses_broken_target() {
        let tree = cond_tree(
            "<p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"999\"/></p:tgtEl></p:cond>",
        );
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::ClickTarget { target: None }
        );
        assert_eq!(diags, vec![Diagnostic::BrokenTarget { spid: 999 }]);
    }

    /// This round's own closed gap (the sibling of `node.rs`'s own
    /// `compile_behavior` non-`spTgt`-kind fix, applied here to the
    /// `onClick` trigger row): a `p:cond evt="onClick"` whose own
    /// `p:tgtEl` names `p:sldTgt` rather than `p:spTgt` must not silently
    /// fall through to a delay-based/`Unrecognized` trigger — it's still
    /// `ClickTarget` (target `None`), with a real
    /// [`Diagnostic::UnsupportedFeature`] pushed, matching
    /// `compile_behavior`'s own diagnostic shape/wording exactly.
    #[test]
    fn on_click_with_sldtgt_kind_is_diagnosed_not_silently_dropped() {
        let tree = cond_tree(
            "<p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond>",
        );
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::ClickTarget { target: None }
        );
        assert_eq!(
            diags,
            vec![Diagnostic::UnsupportedFeature {
                detail: "unmodeled p:tgtEl target kind: p:sldTgt".to_string()
            }]
        );
    }

    /// Same non-`spTgt`-kind case, but with `p:inkTgt` instead of
    /// `p:sldTgt` -- confirms the marking isn't accidentally specific to
    /// one tag name, and (unlike the case above) with no `delay`
    /// attribute at all, confirming the fix doesn't depend on a `delay`
    /// being present alongside `evt="onClick"`.
    #[test]
    fn on_click_with_inktgt_kind_and_no_delay_is_diagnosed_not_silently_dropped() {
        let tree = cond_tree("<p:cond evt=\"onClick\"><p:tgtEl><p:inkTgt/></p:tgtEl></p:cond>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::ClickTarget { target: None }
        );
        assert_eq!(
            diags,
            vec![Diagnostic::UnsupportedFeature {
                detail: "unmodeled p:tgtEl target kind: p:inkTgt".to_string()
            }]
        );
    }

    /// Regression check (unchanged behavior): an `onClick` with no
    /// `p:tgtEl` at all still falls through to the generic delay-based
    /// rows -- only a *present* `p:tgtEl` naming a non-`spTgt` kind is
    /// affected by this round's fix.
    #[test]
    fn on_click_with_no_tgtel_at_all_still_falls_through_to_delay() {
        let tree = cond_tree("<p:cond evt=\"onClick\" delay=\"0\"/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::Auto { delay_ms: 0 }
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn on_begin_with_tn_val_resolves_the_raw_ctn_id() {
        let tree = cond_tree("<p:cond evt=\"onBegin\" delay=\"0\"><p:tn val=\"7\"/></p:cond>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::NodeBegin { ctn_id: 7 }
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn on_end_with_tn_val_resolves_the_raw_ctn_id() {
        let tree = cond_tree("<p:cond evt=\"onEnd\" delay=\"0\"><p:tn val=\"9\"/></p:cond>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::NodeEnd { ctn_id: 9 }
        );
    }

    #[test]
    fn on_begin_with_no_tn_child_is_dangling_and_diagnosed() {
        let tree = cond_tree("<p:cond evt=\"onBegin\" delay=\"0\"/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        let trigger = parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags);
        assert!(matches!(trigger, Trigger::Unrecognized { .. }));
        assert_eq!(
            diags,
            vec![Diagnostic::DanglingNodeReference {
                evt: "onBegin".to_string()
            }]
        );
    }

    #[test]
    fn unrecognized_evt_with_no_delay_is_carried_forward_without_a_diagnostic() {
        let tree = cond_tree("<p:cond evt=\"onStopAudio\"/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        let trigger = parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags);
        assert!(matches!(trigger, Trigger::Unrecognized { .. }));
        assert!(
            diags.is_empty(),
            "an unclassified-but-authored evt is not diagnosed: {diags:?}"
        );
    }

    /// Real shape (`Test_Examples/pptx/lo_sd_narration.pptx`'s own
    /// `p:cMediaNode/p:endCondLst/p:cond`): an `evt` this table doesn't
    /// name, *with* a `delay` also present, falls through to the generic
    /// delay-based row instead of `Unrecognized` — see
    /// [`Trigger::Unrecognized`]'s own doc comment for why this is a
    /// real, deliberate simplification, not an oversight.
    #[test]
    fn unrecognized_evt_with_a_delay_present_falls_through_to_auto() {
        let tree = cond_tree("<p:cond evt=\"onStopAudio\" delay=\"0\"/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::Auto { delay_ms: 0 }
        );
    }

    #[test]
    fn cond_with_neither_delay_nor_evt_is_unrecognized() {
        let tree = cond_tree("<p:cond/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert!(matches!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::Unrecognized { .. }
        ));
    }

    /// A negative delay still goes through AC-REQ-11 normalization (via
    /// `parse_clock_value_ms`) even when reached through the trigger
    /// path, not just directly.
    #[test]
    fn negative_delay_reached_through_trigger_parsing_still_clamps_and_diagnoses() {
        let tree = cond_tree("<p:cond delay=\"-10\"/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags),
            Trigger::Auto { delay_ms: 0 }
        );
        assert_eq!(diags.len(), 1);
        assert!(matches!(&diags[0], Diagnostic::InvalidValue { .. }));
    }

    // -- AC-REQ-11's third clause reaching `p:cond@delay` through the
    // trigger path (this round's own closed gap) -----------------------

    /// The headline case: `delay="50%"` resolves against a real,
    /// concretely-defined parent duration, reusing the exact same
    /// "percent of parent" arithmetic AC-REQ-11's third clause already
    /// uses for `p:cTn@dur` (see [`crate::time::
    /// parse_clock_value_ms_with_parent`]) -- the expected value is
    /// computed here independently, not hardcoded, so a wrong percentage
    /// calculation would actually fail this assertion.
    #[test]
    fn percentage_delay_resolves_against_a_real_parent_duration() {
        let parent_ms: u32 = 9000;
        let pct: f64 = 50.0;
        let expected_ms = (f64::from(parent_ms) * pct / 100.0).round() as u32;
        assert_eq!(expected_ms, 4500);

        let tree = cond_tree("<p:cond delay=\"50%\"/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        assert_eq!(
            parse_cond(
                &tree,
                cond,
                PART_NAME,
                &empty.tree,
                Some(parent_ms),
                &mut diags
            ),
            Trigger::Auto {
                delay_ms: expected_ms
            }
        );
        assert!(
            diags.is_empty(),
            "a clean resolution has no diagnostic: {diags:?}"
        );
    }

    /// "Where defined" (AC-REQ-11's third clause, verbatim): no parent
    /// duration threaded at all (`None` -- e.g. a root-level `p:cond`, or
    /// a parent whose own `dur` never resolved to a concrete ms value)
    /// "else compile[s] opaque" -- kept as `Unrecognized`, with
    /// `UnresolvedPercentageClockValue` pushed, not silently guessed as
    /// zero or dropped.
    #[test]
    fn percentage_delay_with_no_parent_duration_compiles_opaque() {
        let tree = cond_tree("<p:cond delay=\"50%\"/>");
        let cond = raw::find_child(&tree, tree.root_index(), b"cond").unwrap();
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        let trigger = parse_cond(&tree, cond, PART_NAME, &empty.tree, None, &mut diags);
        assert!(
            matches!(&trigger, Trigger::Unrecognized { raw } if raw.contains("50%")),
            "got {trigger:?}"
        );
        assert_eq!(diags.len(), 1);
        assert!(matches!(
            &diags[0],
            Diagnostic::UnresolvedPercentageClockValue { context, raw }
                if context == "p:cond@delay" && raw == "50%"
        ));
    }
}
