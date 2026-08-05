//! The `p:timing` container/behavior walk.
//!
//! Scope of this module (see this crate's own top-level doc comment for
//! the full "done vs. deferred" account): structural containers
//! (`p:par`/`p:seq`, with `p:excl` folded into `par` + a diagnostic, per
//! the v1.9 node-mapping table); generic behavior leaves (`p:set`/
//! `p:anim`/`p:animEffect`/`p:animMotion`/`p:animRot`/`p:animScale`/
//! `p:cmd`/`p:audio`/`p:video`, kept by their own raw tag name rather than
//! typed per-kind fields — typed-vs-opaque effect classification against
//! `effects_set_v0`/`transitions_set_v0` is deferred); target resolution
//! (`p:spTgt@spid` -> `ObjectId`, [`crate::target::resolve_spid`]); and
//! time/trigger normalization ([`crate::time`]/[`crate::trigger`]) applied
//! to each `p:cTn`/`p:cond` encountered along the way.

use crate::diag::Diagnostic;
use crate::raw;
use crate::target::resolve_spid;
use crate::time::{parse_clock_value_ms, parse_repeat_count, ClockValue, RepeatCount};
use crate::trigger::{parse_cond, Trigger};
use xenon_model::object_id::ObjectId;
use xenon_model::tree::{RawTree, ShapeTree, UnknownBag, XmlLimits};

/// SEC-REQ-7's own 256-deep nesting ceiling — the identical number
/// `xenon_xml::guard::XmlLimits::default().max_depth` already enforces
/// (see this crate's own top-level doc comment on why a *breach* of it
/// collapses to a whole-tree `InvalidStructure` diagnostic in this slice,
/// not the edge-case table's own more granular per-subtree opaquing).
/// Re-stated here as its own named constant purely so a reader doesn't
/// have to cross-reference `XmlLimits::default()` to see the number
/// spec08.tex's own edge-case table cites.
pub const MAX_TIMING_DEPTH: u32 = 256;

/// `p:par` vs. `p:seq` (the two structural container kinds this slice
/// models; `p:excl` is folded into `Par` — see [`TimingContainer::
/// excl_as_par`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerKind {
    Par,
    Seq,
}

/// The subset of `p:cTn`'s own attributes/children this slice normalizes,
/// shared by both container and behavior nodes (every `p:par`/`p:seq`/
/// behavior element wraps exactly one `p:cTn`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommonTimeNode {
    /// `p:cTn@id`, the authored numeric id, mined verbatim — **not** an
    /// IR node id (AC-REQ-10's deterministic id assignment is out of this
    /// slice's scope; see [`crate::trigger::Trigger::NodeBegin`]'s own
    /// doc comment).
    pub id: Option<u32>,
    /// `p:cTn@dur`, time-normalized (AC-REQ-11).
    pub dur_ms: Option<ClockValue>,
    /// `p:cTn@repeatCount`, normalized (thousandths-of-a-repeat units).
    pub repeat: Option<RepeatCount>,
    /// `p:cTn@fill`, raw (unmapped in this slice).
    pub fill: Option<String>,
    /// `p:cTn@nodeType`, raw (unmapped in this slice).
    pub node_type: Option<String>,
    /// Every `p:stCondLst/p:cond` child, normalized, in document order.
    /// OOXML's own `stCondLst` is an OR-list: the node's start fires the
    /// first time *any* listed condition is satisfied — real fixtures do
    /// author more than one (e.g. `Test_Examples/pptx/
    /// lo_sd_narration.pptx`'s own `<p:cond delay="indefinite"/><p:cond
    /// evt="onBegin" delay="0"><p:tn val="2"/></p:cond>` pair: "on click,
    /// OR when node 2 begins"). Empty when `p:stCondLst` is absent (or
    /// present with no `p:cond` children at all).
    pub start_triggers: Vec<Trigger>,
}

/// One `p:par`/`p:seq` (or `p:excl`, folded in) container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimingContainer {
    pub kind: ContainerKind,
    /// `true` when the source element was `p:excl` (v1.9 table: "par +
    /// approx:\"excl_as_par\"" — one [`Diagnostic::UnsupportedFeature`]
    /// pushed per instance, at the point this container was built).
    pub excl_as_par: bool,
    pub ctn: CommonTimeNode,
    /// `Seq` only: every `p:prevCondLst/p:cond`, in document order, then
    /// every `p:nextCondLst/p:cond`, in document order (empty for `Par`,
    /// and for a `Seq` that authors neither list) — same per-list OR-list
    /// semantics as [`CommonTimeNode::start_triggers`], grouped
    /// prev-then-next rather than merged.
    pub nav_triggers: Vec<Trigger>,
    /// `p:childTnLst`'s own children, in document order.
    pub children: Vec<TimingNode>,
}

/// One behavior leaf (`p:set`/`p:anim`/`p:animEffect`/`p:animMotion`/
/// `p:animRot`/`p:animScale`/`p:cmd`/`p:audio`/`p:video`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BehaviorNode {
    /// The behavior element's own local tag name (e.g. `"set"`,
    /// `"animEffect"`) — typed-vs-opaque effect classification is
    /// deferred (this crate's own top-level scope note), so this is the
    /// closest honest field this slice offers; a future slice narrows
    /// this to a real `effect`/`class` pair per the IR schema table.
    pub element: String,
    pub ctn: CommonTimeNode,
    /// The behavior's own `p:tgtEl/p:spTgt@spid`, resolved (`None` when
    /// absent — a `p:cmd`/media node targeting only `p:sldTgt`, say — or
    /// unresolvable, in which case a [`Diagnostic::BrokenTarget`] was
    /// already pushed).
    pub target: Option<ObjectId>,
}

/// One node of the compiled (but not yet flattened/id-assigned/typed)
/// timing tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimingNode {
    Container(TimingContainer),
    Behavior(BehaviorNode),
    /// An element under a `p:childTnLst` this slice's own mapping doesn't
    /// recognize — kept, never dropped (v1.9 table: "the generic
    /// raw-preserve path"; one [`Diagnostic::UnsupportedFeature`] pushed
    /// per instance).
    Unmapped {
        tag: String,
    },
}

const BEHAVIOR_TAGS: &[&str] = &[
    "set",
    "anim",
    "animEffect",
    "animMotion",
    "animRot",
    "animScale",
    "cmd",
    "audio",
    "video",
];

/// Compile the `p:timing` subtree recorded in `root_unknown` (a
/// `LiftedPart::root_unknown` bag; see [`raw::find_element_bytes`]) for
/// one slide, resolving targets against `shapes`.
///
/// Returns `None` with no diagnostics pushed for the "no `p:timing`" /
/// "empty `p:timing`" edge cases (spec08.tex's own edge-case table:
/// "Empty p:timing -> IR with no nodes; no diagnostics") — an absent
/// `p:timing` element, an absent `p:tnLst`, or a `p:tnLst` with no
/// children all collapse to this same, intentionally quiet, `None`.
#[must_use]
pub fn compile_timing(
    root_unknown: &UnknownBag,
    part_name: &str,
    shapes: &ShapeTree,
    limits: &XmlLimits,
    diags: &mut Vec<Diagnostic>,
) -> Option<TimingNode> {
    let timing_bytes = raw::find_element_bytes(root_unknown, b"timing", limits)?;
    compile_timing_bytes(timing_bytes, part_name, shapes, limits, diags)
}

/// [`compile_timing`], starting from already-extracted `<p:timing>…
/// </p:timing>` bytes directly — the entry point this module's own unit
/// tests use for focused container/behavior fixtures that don't need a
/// full slide lift just to get to the bytes.
///
/// A malformed/oversized `<p:timing>` subtree (SEC-REQ-2 guard rejection
/// — including the SEC-REQ-7 [`MAX_TIMING_DEPTH`]-deep nesting ceiling —
/// or a plain well-formedness failure) is reported as one
/// [`Diagnostic::InvalidStructure`] and `None` for the **whole** tree,
/// not the edge-case table's own more granular "beyond depth 256 -> that
/// one subtree opaque, the rest still compiles" behavior. That finer-
/// grained per-subtree recovery would need a depth-tracking parse that
/// keeps producing sibling nodes past the ceiling instead of refusing the
/// input outright — a bigger, separate piece of work than this slice's
/// stated scope (timing-tree parse / target resolution / time+trigger
/// normalization), stated here plainly rather than silently narrowed.
#[must_use]
pub fn compile_timing_bytes(
    timing_bytes: &[u8],
    part_name: &str,
    shapes: &ShapeTree,
    limits: &XmlLimits,
    diags: &mut Vec<Diagnostic>,
) -> Option<TimingNode> {
    let tree = match RawTree::parse(timing_bytes, limits) {
        Ok(t) => t,
        Err(e) => {
            diags.push(Diagnostic::InvalidStructure {
                detail: format!("p:timing failed to (re-)parse: {e}"),
            });
            return None;
        }
    };
    let timing_root = tree.root_index();
    let tn_lst = raw::find_child(&tree, timing_root, b"tnLst")?;
    let root_child = *raw::element_children(&tree, tn_lst).first()?;
    Some(compile_node(&tree, root_child, part_name, shapes, diags))
}

fn compile_node(
    tree: &RawTree,
    idx: usize,
    part_name: &str,
    shapes: &ShapeTree,
    diags: &mut Vec<Diagnostic>,
) -> TimingNode {
    let tag = String::from_utf8_lossy(raw::tag_local_name(tree, idx)).into_owned();
    match tag.as_str() {
        "par" => TimingNode::Container(compile_container(
            tree,
            idx,
            ContainerKind::Par,
            false,
            part_name,
            shapes,
            diags,
        )),
        "seq" => TimingNode::Container(compile_container(
            tree,
            idx,
            ContainerKind::Seq,
            false,
            part_name,
            shapes,
            diags,
        )),
        "excl" => {
            diags.push(Diagnostic::UnsupportedFeature {
                detail: "p:excl compiled as p:par (v0.1 does not model exclusive-timing semantics)"
                    .to_string(),
            });
            TimingNode::Container(compile_container(
                tree,
                idx,
                ContainerKind::Par,
                true,
                part_name,
                shapes,
                diags,
            ))
        }
        t if BEHAVIOR_TAGS.contains(&t) => {
            TimingNode::Behavior(compile_behavior(tree, idx, &tag, part_name, shapes, diags))
        }
        _ => {
            diags.push(Diagnostic::UnsupportedFeature {
                detail: format!("unmapped timing element p:{tag}"),
            });
            TimingNode::Unmapped { tag }
        }
    }
}

fn compile_container(
    tree: &RawTree,
    idx: usize,
    kind: ContainerKind,
    excl_as_par: bool,
    part_name: &str,
    shapes: &ShapeTree,
    diags: &mut Vec<Diagnostic>,
) -> TimingContainer {
    let ctn_idx = raw::find_child(tree, idx, b"cTn");
    let ctn = ctn_idx
        .map(|c| compile_common_time_node(tree, c, part_name, shapes, diags))
        .unwrap_or_default();

    let mut children = Vec::new();
    if let Some(c) = ctn_idx {
        if let Some(child_tn_lst) = raw::find_child(tree, c, b"childTnLst") {
            for child in raw::element_children(tree, child_tn_lst) {
                children.push(compile_node(tree, child, part_name, shapes, diags));
            }
        }
    }

    let mut nav_triggers = Vec::new();
    if matches!(kind, ContainerKind::Seq) {
        nav_triggers.extend(nav_conds(
            tree,
            idx,
            b"prevCondLst",
            part_name,
            shapes,
            diags,
        ));
        nav_triggers.extend(nav_conds(
            tree,
            idx,
            b"nextCondLst",
            part_name,
            shapes,
            diags,
        ));
    }

    TimingContainer {
        kind,
        excl_as_par,
        ctn,
        nav_triggers,
        children,
    }
}

/// Every `p:cond` child of the named list element (`p:prevCondLst`/
/// `p:nextCondLst`) directly under `seq_idx`'s own `p:seq`, in document
/// order — empty when the list itself is absent, or present but childless.
fn nav_conds(
    tree: &RawTree,
    seq_idx: usize,
    list_local: &[u8],
    part_name: &str,
    shapes: &ShapeTree,
    diags: &mut Vec<Diagnostic>,
) -> Vec<Trigger> {
    let Some(list) = raw::find_child(tree, seq_idx, list_local) else {
        return Vec::new();
    };
    raw::find_children(tree, list, b"cond")
        .into_iter()
        .map(|cond| parse_cond(tree, cond, part_name, shapes, diags))
        .collect()
}

fn compile_behavior(
    tree: &RawTree,
    idx: usize,
    tag: &str,
    part_name: &str,
    shapes: &ShapeTree,
    diags: &mut Vec<Diagnostic>,
) -> BehaviorNode {
    // `p:cBhvr` (set/anim/animEffect/animMotion/animRot/animScale/cmd) or
    // `p:cMediaNode` (audio/video) -- both wrap the identical `p:cTn` +
    // `p:tgtEl` shape (see this module's own top doc comment).
    let wrapper =
        raw::find_child(tree, idx, b"cBhvr").or_else(|| raw::find_child(tree, idx, b"cMediaNode"));

    let ctn = wrapper
        .and_then(|w| raw::find_child(tree, w, b"cTn"))
        .map(|c| compile_common_time_node(tree, c, part_name, shapes, diags))
        .unwrap_or_default();

    let target = wrapper
        .and_then(|w| raw::find_child(tree, w, b"tgtEl"))
        .and_then(|t| raw::find_child(tree, t, b"spTgt"))
        .and_then(|sp| raw::attr(tree, sp, b"spid"))
        .and_then(|v| v.parse::<u32>().ok())
        .and_then(|spid| {
            let resolved = resolve_spid(part_name, spid, shapes);
            if resolved.is_none() {
                diags.push(Diagnostic::BrokenTarget { spid });
            }
            resolved
        });

    BehaviorNode {
        element: tag.to_string(),
        ctn,
        target,
    }
}

fn compile_common_time_node(
    tree: &RawTree,
    ctn_idx: usize,
    part_name: &str,
    shapes: &ShapeTree,
    diags: &mut Vec<Diagnostic>,
) -> CommonTimeNode {
    let id = raw::attr(tree, ctn_idx, b"id").and_then(|v| v.parse::<u32>().ok());
    let dur_ms =
        raw::attr(tree, ctn_idx, b"dur").map(|v| parse_clock_value_ms(&v, "p:cTn@dur", diags));
    let repeat = raw::attr(tree, ctn_idx, b"repeatCount").map(|v| parse_repeat_count(&v, diags));
    let fill = raw::attr(tree, ctn_idx, b"fill");
    let node_type = raw::attr(tree, ctn_idx, b"nodeType");
    let start_triggers = raw::find_child(tree, ctn_idx, b"stCondLst")
        .map(|list| {
            raw::find_children(tree, list, b"cond")
                .into_iter()
                .map(|cond| parse_cond(tree, cond, part_name, shapes, diags))
                .collect()
        })
        .unwrap_or_default();

    CommonTimeNode {
        id,
        dur_ms,
        repeat,
        fill,
        node_type,
        start_triggers,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::test_support::{lift, slide_xml, PART_NAME};

    fn sp(id: u32) -> String {
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"S{id}\"/><p:cNvSpPr/><p:nvPr/>\
             </p:nvSpPr><p:spPr/></p:sp>"
        )
    }

    #[test]
    fn no_p_timing_element_at_all_compiles_to_none_with_no_diagnostics() {
        let xml = slide_xml("", "");
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let result = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        );
        assert_eq!(result, None);
        assert!(diags.is_empty());
    }

    #[test]
    fn empty_tn_lst_compiles_to_none_with_no_diagnostics() {
        let xml = slide_xml("", "<p:timing><p:tnLst/></p:timing>");
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let result = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        );
        assert_eq!(result, None);
        assert!(diags.is_empty());
    }

    /// A minimal `p:par` containing one `p:set` and one `p:animEffect`
    /// targeting the same real shape -- a smaller, hand-assembled analog
    /// of `Test_Examples/pptx/poi_keyframes.pptx`'s own timing shape
    /// (that exact real file gets its own end-to-end proof in
    /// `crates/xenon-core/tests/anim_e2e.rs`; this test pins the same
    /// structural shape in isolation, with a synthetic id, so it stays
    /// fast and self-contained).
    #[test]
    fn compiles_a_par_with_two_behavior_children_and_resolves_their_shared_target() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"indefinite\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"1\"/>\
                 <p:tgtEl><p:spTgt spid=\"11\"/></p:tgtEl></p:cBhvr></p:set>\
               <p:animEffect transition=\"in\" filter=\"fade\"><p:cBhvr><p:cTn id=\"3\" dur=\"3000\"/>\
                 <p:tgtEl><p:spTgt spid=\"11\"/></p:tgtEl></p:cBhvr></p:animEffect>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml(&sp(11), timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("non-empty timing tree");
        assert!(
            diags.is_empty(),
            "clean input, no diagnostics expected: {diags:?}"
        );

        let TimingNode::Container(par) = root else {
            panic!("expected a Container(Par) root, got {root:?}");
        };
        assert_eq!(par.kind, ContainerKind::Par);
        assert!(!par.excl_as_par);
        assert_eq!(par.ctn.id, Some(1));
        assert_eq!(par.ctn.dur_ms, Some(ClockValue::Indefinite));
        assert_eq!(
            par.children.len(),
            2,
            "both behavior children kept, in order"
        );

        let TimingNode::Behavior(set_node) = &par.children[0] else {
            panic!("expected the first child to be a Behavior(set)");
        };
        assert_eq!(set_node.element, "set");
        assert_eq!(set_node.ctn.dur_ms, Some(ClockValue::Ms(1)));
        assert_eq!(set_node.target, Some(ObjectId::derive_shape(PART_NAME, 11)));

        let TimingNode::Behavior(effect_node) = &par.children[1] else {
            panic!("expected the second child to be a Behavior(animEffect)");
        };
        assert_eq!(effect_node.element, "animEffect");
        assert_eq!(effect_node.ctn.dur_ms, Some(ClockValue::Ms(3000)));
        assert_eq!(
            effect_node.target,
            Some(ObjectId::derive_shape(PART_NAME, 11))
        );
    }

    /// Order/structure check: swap the two children and confirm the
    /// compiled tree's own order swaps too -- catches an implementation
    /// that happened to sort by tag name or accidentally reversed
    /// document order.
    #[test]
    fn behavior_children_preserve_document_order_not_some_other_order() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:animEffect transition=\"in\" filter=\"fade\"><p:cBhvr><p:cTn id=\"2\" dur=\"3000\"/>\
                 <p:tgtEl><p:spTgt spid=\"11\"/></p:tgtEl></p:cBhvr></p:animEffect>\
               <p:set><p:cBhvr><p:cTn id=\"3\" dur=\"1\"/>\
                 <p:tgtEl><p:spTgt spid=\"11\"/></p:tgtEl></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml(&sp(11), timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("non-empty timing tree");
        let TimingNode::Container(par) = root else {
            panic!("expected Container(Par)");
        };
        let TimingNode::Behavior(first) = &par.children[0] else {
            panic!("expected Behavior first");
        };
        assert_eq!(first.element, "animEffect", "animEffect authored first");
        let TimingNode::Behavior(second) = &par.children[1] else {
            panic!("expected Behavior second");
        };
        assert_eq!(second.element, "set", "set authored second");
    }

    #[test]
    fn behavior_target_on_a_deleted_shape_is_broken_reference() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"1\"/>\
                 <p:tgtEl><p:spTgt spid=\"999\"/></p:tgtEl></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml("", timing); // no shapes at all -- spid=999 never existed
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("timing tree still compiles");
        let TimingNode::Container(par) = root else {
            panic!("expected Container(Par)");
        };
        let TimingNode::Behavior(set_node) = &par.children[0] else {
            panic!("expected Behavior(set)");
        };
        // AC-REQ-2: the node is *kept*, target is None, not dropped.
        assert_eq!(set_node.target, None);
        assert_eq!(diags, vec![Diagnostic::BrokenTarget { spid: 999 }]);
    }

    #[test]
    fn excl_compiles_as_par_with_one_unsupported_feature_diagnostic() {
        let timing = "<p:timing><p:tnLst><p:excl><p:cTn id=\"1\" dur=\"indefinite\"/></p:excl>\
                       </p:tnLst></p:timing>";
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");
        let TimingNode::Container(par) = root else {
            panic!("expected Container");
        };
        assert_eq!(par.kind, ContainerKind::Par, "p:excl folds into Par");
        assert!(par.excl_as_par);
        assert_eq!(diags.len(), 1);
        assert!(matches!(&diags[0], Diagnostic::UnsupportedFeature { .. }));
    }

    #[test]
    fn seq_nav_triggers_are_collected_in_prev_then_next_order() {
        let timing = "<p:timing><p:tnLst><p:seq>\
             <p:cTn id=\"1\" dur=\"indefinite\"/>\
             <p:prevCondLst><p:cond evt=\"onPrev\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst>\
             <p:nextCondLst><p:cond evt=\"onNext\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst>\
             </p:seq></p:tnLst></p:timing>";
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");
        let TimingNode::Container(seq) = root else {
            panic!("expected Container(Seq)");
        };
        assert_eq!(seq.kind, ContainerKind::Seq);
        assert_eq!(
            seq.nav_triggers,
            vec![Trigger::NavPrev, Trigger::NavNext],
            "prev before next, matching document order"
        );
    }

    /// Multi-condition OR-list, `p:stCondLst`: real shape found in
    /// `Test_Examples/pptx/lo_sd_narration.pptx` (and repeated verbatim in
    /// several `poi_*.pptx` fixtures) — `<p:cond delay="indefinite"/>`
    /// **then** `<p:cond evt="onBegin"><p:tn val="2"/></p:cond>` on the
    /// same `p:stCondLst`: "start on click, OR when node 2 begins". Both
    /// conditions must be kept, in document order — not just the first
    /// (this module's own prior simplification) and not e.g. the second
    /// silently overwriting the first.
    #[test]
    fn multi_condition_st_cond_lst_keeps_every_cond_in_document_order() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:stCondLst><p:cond delay=\"indefinite\"/>\
             <p:cond evt=\"onBegin\" delay=\"0\"><p:tn val=\"2\"/></p:cond></p:stCondLst>\
             </p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");
        let TimingNode::Container(par) = root else {
            panic!("expected Container(Par)");
        };
        assert_eq!(
            par.ctn.start_triggers,
            vec![Trigger::Click, Trigger::NodeBegin { ctn_id: 2 }],
            "both OR-list conditions kept, in document order"
        );
        assert!(diags.is_empty(), "clean input: {diags:?}");
    }

    /// The reverse authoring order round-trips too — a swap check proving
    /// this isn't coincidentally passing because of some fixed internal
    /// ordering (e.g. sorted by trigger kind) rather than actual document
    /// order.
    #[test]
    fn multi_condition_st_cond_lst_preserves_order_when_conds_are_swapped() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:stCondLst><p:cond evt=\"onBegin\" delay=\"0\"><p:tn val=\"2\"/></p:cond>\
             <p:cond delay=\"indefinite\"/></p:stCondLst>\
             </p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");
        let TimingNode::Container(par) = root else {
            panic!("expected Container(Par)");
        };
        assert_eq!(
            par.ctn.start_triggers,
            vec![Trigger::NodeBegin { ctn_id: 2 }, Trigger::Click],
            "swapped authoring order flips the compiled order too"
        );
    }

    #[test]
    fn absent_st_cond_lst_yields_an_empty_start_triggers_vec() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"500\"/></p:par></p:tnLst>\
                       </p:timing>";
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");
        let TimingNode::Container(par) = root else {
            panic!("expected Container(Par)");
        };
        assert_eq!(par.ctn.start_triggers, Vec::new());
    }

    /// `p:prevCondLst`/`p:nextCondLst` are OR-lists too — two conds each,
    /// all four kept, prev-list's own document order first, then
    /// next-list's own document order (not merged/interleaved/sorted).
    #[test]
    fn seq_nav_cond_lists_each_keep_every_cond_in_document_order() {
        let timing = "<p:timing><p:tnLst><p:seq>\
             <p:cTn id=\"1\" dur=\"indefinite\"/>\
             <p:prevCondLst>\
               <p:cond evt=\"onPrev\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond>\
               <p:cond delay=\"0\"/>\
             </p:prevCondLst>\
             <p:nextCondLst>\
               <p:cond evt=\"onNext\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond>\
               <p:cond delay=\"indefinite\"/>\
             </p:nextCondLst>\
             </p:seq></p:tnLst></p:timing>";
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");
        let TimingNode::Container(seq) = root else {
            panic!("expected Container(Seq)");
        };
        assert_eq!(
            seq.nav_triggers,
            vec![
                Trigger::NavPrev,
                Trigger::Auto { delay_ms: 0 },
                Trigger::NavNext,
                Trigger::Click,
            ],
            "both prevCondLst conds (in order), then both nextCondLst conds (in order)"
        );
    }

    #[test]
    fn unmapped_element_is_kept_with_a_diagnostic() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst><p:somethingNew/></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");
        let TimingNode::Container(par) = root else {
            panic!("expected Container(Par)");
        };
        assert_eq!(par.children.len(), 1);
        assert_eq!(
            par.children[0],
            TimingNode::Unmapped {
                tag: "somethingNew".to_string()
            }
        );
        assert_eq!(diags.len(), 1);
        assert!(matches!(&diags[0], Diagnostic::UnsupportedFeature { .. }));
    }

    /// Nested `par`-inside-`seq`-inside-`par` (the real
    /// `poi_keyframes.pptx` shape is seven levels deep) — proves the walk
    /// actually recurses, not just one level.
    #[test]
    fn nested_containers_compile_to_the_matching_nested_structure() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst><p:seq><p:cTn id=\"2\">\
               <p:childTnLst><p:par><p:cTn id=\"3\" dur=\"500\"/></p:par></p:childTnLst>\
             </p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing(
            &lifted.root_unknown,
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");
        let TimingNode::Container(outer_par) = root else {
            panic!("expected outer Par");
        };
        assert_eq!(outer_par.ctn.id, Some(1));
        let TimingNode::Container(inner_seq) = &outer_par.children[0] else {
            panic!("expected nested Seq");
        };
        assert_eq!(inner_seq.kind, ContainerKind::Seq);
        assert_eq!(inner_seq.ctn.id, Some(2));
        let TimingNode::Container(innermost_par) = &inner_seq.children[0] else {
            panic!("expected doubly-nested Par");
        };
        assert_eq!(innermost_par.ctn.id, Some(3));
        assert_eq!(innermost_par.ctn.dur_ms, Some(ClockValue::Ms(500)));
    }

    #[test]
    fn malformed_timing_bytes_report_invalid_structure_and_no_node() {
        let empty = lift(&slide_xml("", ""));
        let mut diags = Vec::new();
        let result = compile_timing_bytes(
            b"<p:timing><p:tnLst><p:par>", // truncated, unclosed
            PART_NAME,
            &empty.tree,
            &XmlLimits::default(),
            &mut diags,
        );
        assert_eq!(result, None);
        assert_eq!(diags.len(), 1);
        assert!(matches!(&diags[0], Diagnostic::InvalidStructure { .. }));
    }
}
