//! AC-REQ-10 deterministic node ids + the v1.7/v1.9 `assign(node, t0)`
//! depth-first flattening pass (absolute-time accumulation).
//!
//! This module is round 2's own real slice: round 1 (see this crate's own
//! top-level doc comment, "What this slice deliberately does NOT do")
//! deliberately left both deterministic ids and the flattening pass
//! unimplemented, and flagged AC-REQ-10 itself as a three-way spec
//! self-contradiction. Both gaps are closed here, on top of the
//! already-compiled [`crate::node::TimingNode`] tree (structural parse +
//! target resolution + time/trigger normalization) — this module adds no
//! new XML parsing surface at all, it only walks the tree round 1 already
//! produced.
//!
//! ## AC-REQ-10, resolved (a spec self-contradiction, read plainly)
//!
//! spec08.tex states **three** different node-id schemes for the same
//! requirement:
//!
//! 1. The "IR full schema (normative)" table's `Node.id` row: `"n"` plus
//!    an ordinal (e.g. `"n1"`, `"n2"`) — deterministic, unique per slide.
//! 2. AC-REQ-10's own prose ("Ordering rules"): "Node ids are assigned by
//!    a deterministic pre-order walk of the authored timing tree;
//!    `nodes[]` serializes in id order" — this names the *walk order*
//!    but not the string format, so it is compatible with (1) and (3)
//!    below, but not obviously with (4).
//! 3. The "Worked IR example"'s own concrete ids: `"t01"`, `"t02"`,
//!    `"t03"`, `"t04"`, `"t05"` — a flat, sequential, `"t"`-prefixed
//!    ordinal (zero-padded in that example) across the *whole* tree in
//!    pre-order, structurally the same scheme as (1) modulo the prefix
//!    letter and padding.
//! 4. The "Self-contained core reference (v1.9)" section, which
//!    self-identifies as "AC-REQ-10, restated in full": a **path**-shaped
//!    id, `t{slide}.{child-index chain}` (e.g. `t0.0.2.1`) — a
//!    structurally different scheme (hierarchical position, not a flat
//!    counter), motivated by stability under edits to unrelated
//!    subtrees.
//!
//! This slice picks **(1)/(2)/(3)'s shared scheme — a flat, monotonic,
//! pre-order counter, formatted `"n"` + ordinal** (following (1)'s own
//! prefix, since that table is the section explicitly labeled
//! "(normative)") — for three reasons, not just "majority wins":
//!
//! - **Internal consistency.** AC-REQ-10's own words say `nodes[]`
//!   "serializes in id order." A flat counter satisfies that trivially
//!   (numeric/lexicographic order on the id *is* pre-order). The
//!   path-shaped scheme (4) does **not**: `"t0.10"` sorts *before*
//!   `"t0.2"` as a plain string once any sibling list reaches ten
//!   children, so naively "serializing in id order" would silently
//!   scramble document order for any timing tree wide enough to hit that
//!   — a real bug baked into the very rule (4) claims to restate, unless
//!   a bespoke dotted-tuple comparator is layered on top (never
//!   specified anywhere in the spec). That internal tension is itself
//!   evidence (4) is the less carefully checked of the two competing
//!   full descriptions, not proof it's wrong, but enough to prefer the
//!   scheme that doesn't need a footnote to keep its own stated
//!   invariant true.
//! - **2-against-1.** (1) and (3) already agree on the *fundamental*
//!   shape (flat monotonic counter); they disagree only cosmetically
//!   (prefix letter, zero-padding). Only (4) proposes a categorically
//!   different design (hierarchical path vs. flat counter). Reading (4)
//!   as the one outlier is a more parsimonious repair of the
//!   contradiction than reading (1)+(3) as the outliers.
//! - **Not silently discarding (4)'s own real point.** Path-stable ids
//!   (unaffected by edits to sibling subtrees) are a legitimate design
//!   goal for a *future* revision that needs cross-version IR diffing —
//!   spec08.tex's own "Trigger & condition mapping (expanded)" section
//!   even names that exact product feature ("animation regression
//!   testing for deck pipelines"). This slice does not implement that;
//!   it is flagged here as a real, deliberately-deferred alternative,
//!   the same posture this project already takes on other flagged
//!   interpretation calls (see `docs/PROGRESS.md`'s own (h)/(j)/(k)/(l)/
//!   (m) lineage), not a claim that the contradiction is now fully
//!   settled for all future rounds.
//!
//! ## The flattening pass, as implemented
//!
//! Per the v1.7/v1.9 normative text: `assign(node, t0)` returns the
//! node's own absolute span end (`None` when genuinely open-ended);
//! `Par` = the max over children of `assign(child, t0 + child.delay)`;
//! `Seq` = a left fold, `t = assign(child, t)`, starting from `t0`;
//! `Behavior` = record `t0` as the node's own absolute start, return
//! `t0 + dur`. This module implements exactly that recursion
//! ([`assign`]), plus these necessary, documented policy calls the
//! spec's own restated formula leaves open:
//!
//! - **What is "`child.delay`"?** Read from the child's own
//!   [`crate::node::CommonTimeNode::start_triggers`] — an OR-list, per
//!   `p:stCondLst`'s own real ECMA-376 semantics: the node starts the
//!   first time *any* listed condition is satisfied, so this pass must
//!   pick the one that actually governs rather than blindly reading
//!   position `[0]` (this round's own closed gap — see
//!   [`crate::node::CommonTimeNode::effective_start_trigger`]'s own doc
//!   comment for the exact selection rule). Absent (an empty list
//!   — no `p:stCondLst/p:cond` authored at all) is delay `0`;
//!   [`Trigger::Auto`] is that delay, verbatim; every other trigger kind
//!   ([`Trigger::Click`], [`Trigger::ClickTarget`], [`Trigger::NavPrev`]/
//!   [`Trigger::NavNext`], [`Trigger::NodeBegin`]/[`Trigger::NodeEnd`],
//!   [`Trigger::Unrecognized`]) is **not** a numeric offset this
//!   compile-time pass can resolve — an interactive click, a
//!   cross-reference to another node's own runtime begin/end, and slide
//!   navigation are all genuinely unknowable without a player (AC-REQ-7's
//!   own tier boundary: "iteration expansion (player tier)" — the same
//!   boundary this reasoning generalizes to "resolving what a click or a
//!   node-begin cross-reference concretely resolves to, at compile
//!   time"), so these compile to `None`, per the spec's own "null-
//!   absorbing" language.
//! - **What does an absent/indefinite/unparseable `dur` return as a
//!   span?** No `dur` attribute authored at all: `Some(0)` (a
//!   zero-length behavior, e.g. a bare `p:set` with no explicit
//!   duration — matches every real `p:set` this crate's own fixtures
//!   observe, which either omit `dur` or author `dur="1"`). `dur=
//!   "indefinite"`: `None` (open-ended, the literal case the spec's own
//!   "indefinite propagates as null" sentence names). An unparseable raw
//!   `dur` (already diagnosed by [`crate::time::parse_clock_value_ms`]
//!   at parse time): also `None` — honestly "unknown," not a guessed `0`.
//! - **`Par`'s "max" skips `None` children; `Seq`'s fold propagates
//!   `None` forward — deliberately asymmetric, not a copy-paste
//!   inconsistency.** The spec's own restated text uses one phrase
//!   ("never participates in max/folds numerically") for both operations,
//!   but applying literally the *same* behavior to both produces a
//!   physically incoherent `Seq`: if a `None` from one step were simply
//!   *skipped* (leaving `t` unchanged) rather than propagated, an
//!   indefinite-duration step in the middle of a sequence would
//!   contribute zero elapsed time to its own successors, which
//!   contradicts what "sequential accumulation" means. `Par`'s children
//!   run concurrently and independently — one open-ended sibling
//!   genuinely does not prevent computing when the *other* siblings
//!   finish, so skipping it out of the `max` (rather than letting it
//!   poison the whole thing to `None`) is exactly the stated intent
//!   ("so a click-gated child doesn't corrupt sibling arithmetic").
//!   `Seq`'s children are causally chained — an unknown end genuinely
//!   does block knowing when the *next* one starts, so `None` has to
//!   propagate forward once it appears. Both readings honor "an
//!   indefinite node doesn't corrupt *unrelated* computations"; they
//!   differ because `max` and sequential chaining are not the same
//!   operation, whatever the spec's own shared wording for both might
//!   suggest.
//! - **A residual gap, disclosed rather than silently patched: `Seq`
//!   does not itself consult a child's own `start_triggers`.** The
//!   literal restated formula is `t = assign(child, t)` for `Seq` — no
//!   `+ child.delay` term at all (that term appears only in the `Par`
//!   row). Followed literally (as this module does), a `Seq` child whose
//!   own condition is click-gated (`Trigger::Click`) — PowerPoint's own
//!   most common interactive pattern, and the exact shape
//!   `Test_Examples/pptx/poi_keyframes.pptx`'s own `mainSeq/par(id=3)`
//!   authors (see `crates/xenon-core/tests/anim_e2e.rs`) — still receives
//!   a concrete numeric `start_ms` from this pass (wherever the prior
//!   sibling's span ended), rather than `None`. This is very likely a
//!   real omission in the spec's own restated algorithm (a `Seq`
//!   child's click-gating is exactly the kind of "can't be known at
//!   compile time" case `Par`'s own `child.delay` term exists to handle),
//!   but this module implements the formula as literally written rather
//!   than quietly inventing a fix the spec text doesn't state — flagged
//!   here, not silently patched, matching this project's own standing
//!   practice for the *other* interpretation calls in this same crate.
//! - **A container's own authored `p:cTn@dur` is not consulted to cap
//!   its computed span.** Real ECMA-376 semantics let an explicit
//!   container-level `dur` override the computed max/sum (early-cut a
//!   `Par`/`Seq` group short). The spec's own restated `assign()`
//!   formula never mentions reading the container's own `dur` for this
//!   purpose (only children feed the `Par`/`Seq` computation) — this
//!   module does not invent that override either, for the same "follow
//!   the stated algorithm, disclose the gap" reason as the point above.

use crate::node::{
    BehaviorNode, CommonTimeNode, ContainerKind, EffectClassification, TimingContainer, TimingNode,
};
use crate::time::ClockValue;
use crate::trigger::Trigger;
use xenon_model::object_id::ObjectId;

/// One flattened `p:par`/`p:seq` (or `p:excl`, folded in) container —
/// [`crate::node::TimingContainer`] plus a deterministic id (AC-REQ-10)
/// and its own absolute start time (`None` when not compile-time
/// resolvable — see this module's own top doc comment).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatContainer {
    pub id: String,
    pub kind: ContainerKind,
    pub excl_as_par: bool,
    pub start_ms: Option<u32>,
    pub ctn: CommonTimeNode,
    pub nav_triggers: Vec<Trigger>,
    pub children: Vec<FlatNode>,
}

/// One flattened behavior leaf — [`crate::node::BehaviorNode`] plus a
/// deterministic id and its own absolute start time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatBehavior {
    pub id: String,
    pub element: String,
    pub start_ms: Option<u32>,
    pub ctn: CommonTimeNode,
    pub target: Option<ObjectId>,
    /// [`crate::node::BehaviorNode::classification`], carried through
    /// unchanged (see this module's own top doc comment's "residual gap"
    /// precedent: fields are cloned verbatim, never rebuilt from
    /// scratch).
    pub classification: Option<EffectClassification>,
}

/// One flattened unmapped element — [`crate::node::TimingNode::Unmapped`]
/// plus a deterministic id and its own absolute start time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatUnmapped {
    pub id: String,
    pub tag: String,
    pub start_ms: Option<u32>,
}

/// One node of the flattened (deterministic-id-assigned, absolute-time)
/// timing tree — the [`crate::node::TimingNode`] tree run through
/// [`flatten`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlatNode {
    Container(FlatContainer),
    Behavior(FlatBehavior),
    Unmapped(FlatUnmapped),
}

impl FlatNode {
    /// This node's own deterministic id (AC-REQ-10).
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            FlatNode::Container(c) => &c.id,
            FlatNode::Behavior(b) => &b.id,
            FlatNode::Unmapped(u) => &u.id,
        }
    }

    /// This node's own absolute start time in ms, or `None` when this
    /// pass could not resolve one (see this module's own top doc
    /// comment — a click/nav/node-reference gate, or an ancestor's own
    /// already-unresolvable start).
    #[must_use]
    pub fn start_ms(&self) -> Option<u32> {
        match self {
            FlatNode::Container(c) => c.start_ms,
            FlatNode::Behavior(b) => b.start_ms,
            FlatNode::Unmapped(u) => u.start_ms,
        }
    }
}

/// A simple monotonic pre-order counter, formatted `"n"` + ordinal
/// (AC-REQ-10, resolved — see this module's own top doc comment). Shared
/// across every node kind (container, behavior, unmapped) encountered
/// during one [`flatten`] call, so ids are unique, and strictly
/// increasing, across the whole tree in visitation order.
struct IdAssigner(u32);

impl IdAssigner {
    fn new() -> Self {
        Self(0)
    }

    fn next(&mut self) -> String {
        self.0 += 1;
        format!("n{}", self.0)
    }
}

/// Flatten `root`: assign deterministic ids (AC-REQ-10) and absolute
/// start times (the v1.7/v1.9 `assign(node, t0)` pass), with the whole
/// tree's own timeline beginning at `t0 = Some(0)` (the point the
/// containing `p:timing` block itself becomes active, e.g. slide entry).
///
/// Returns the flattened tree plus its own overall span end (`None` when
/// genuinely open-ended, per this module's own documented null-
/// propagation policy — not a defect, an honest "unknowable without a
/// player").
#[must_use]
pub fn flatten(root: &TimingNode) -> (FlatNode, Option<u32>) {
    let mut ids = IdAssigner::new();
    assign(root, Some(0), &mut ids)
}

fn assign(node: &TimingNode, t0: Option<u32>, ids: &mut IdAssigner) -> (FlatNode, Option<u32>) {
    match node {
        TimingNode::Container(c) => assign_container(c, t0, ids),
        TimingNode::Behavior(b) => assign_behavior(b, t0, ids),
        TimingNode::Unmapped { tag } => {
            // Opaque, so nothing here says how long it lasts -- record
            // where it started and let its own span end match its own
            // start (contributes nothing extra to a parent's own
            // accumulation, the least presumptuous default for a node
            // this pass cannot interpret at all).
            let id = ids.next();
            (
                FlatNode::Unmapped(FlatUnmapped {
                    id,
                    tag: tag.clone(),
                    start_ms: t0,
                }),
                t0,
            )
        }
    }
}

fn assign_container(
    c: &TimingContainer,
    t0: Option<u32>,
    ids: &mut IdAssigner,
) -> (FlatNode, Option<u32>) {
    // Pre-order: this container's own id is claimed before recursing
    // into any child (AC-REQ-10 "pre-order walk" -- parent before its
    // own children, children left-to-right in document order).
    let id = ids.next();
    let (children, span_end) = match c.kind {
        ContainerKind::Par => assign_par_children(&c.children, t0, ids),
        ContainerKind::Seq => assign_seq_children(&c.children, t0, ids),
    };
    (
        FlatNode::Container(FlatContainer {
            id,
            kind: c.kind,
            excl_as_par: c.excl_as_par,
            start_ms: t0,
            ctn: c.ctn.clone(),
            nav_triggers: c.nav_triggers.clone(),
            children,
        }),
        span_end,
    )
}

/// `Par`: every child starts at `t0 + child.delay`; the container's own
/// span end is the max over children (skipping, not poisoned by, any
/// child whose own span is `None` -- see this module's own top doc
/// comment on why `max` and `Seq`'s fold treat `None` differently). An
/// empty `p:par` (no `p:childTnLst`, or an empty one) spans exactly
/// `t0` -- zero elapsed time, not `None`.
fn assign_par_children(
    children: &[TimingNode],
    t0: Option<u32>,
    ids: &mut IdAssigner,
) -> (Vec<FlatNode>, Option<u32>) {
    if children.is_empty() {
        return (Vec::new(), t0);
    }
    let mut flat = Vec::with_capacity(children.len());
    let mut max_end: Option<u32> = None;
    for child in children {
        let child_t0 = combine_add(t0, own_delay_ms(child));
        let (flat_child, child_end) = assign(child, child_t0, ids);
        flat.push(flat_child);
        max_end = fold_max_skip_none(max_end, child_end);
    }
    (flat, max_end)
}

/// `Seq`: a left fold, `t = assign(child, t)`, starting from `t0` -- each
/// child starts exactly where the previous one's own span ended (see
/// this module's own top doc comment for why a child's own
/// `start_triggers` is *not* separately consulted here, unlike `Par`).
/// Once any child's own span end is `None`, every later sibling's own
/// start (and hence span) is `None` too -- an unknown midpoint genuinely
/// blocks knowing what comes after it. An empty `p:seq` spans exactly
/// `t0`, same as an empty `p:par`.
fn assign_seq_children(
    children: &[TimingNode],
    t0: Option<u32>,
    ids: &mut IdAssigner,
) -> (Vec<FlatNode>, Option<u32>) {
    if children.is_empty() {
        return (Vec::new(), t0);
    }
    let mut flat = Vec::with_capacity(children.len());
    let mut t = t0;
    for child in children {
        let (flat_child, child_end) = assign(child, t, ids);
        flat.push(flat_child);
        t = child_end;
    }
    (flat, t)
}

fn assign_behavior(
    b: &BehaviorNode,
    t0: Option<u32>,
    ids: &mut IdAssigner,
) -> (FlatNode, Option<u32>) {
    let id = ids.next();
    let dur = duration_ms(&b.ctn.dur_ms);
    let end = combine_add(t0, dur);
    (
        FlatNode::Behavior(FlatBehavior {
            id,
            element: b.element.clone(),
            start_ms: t0,
            ctn: b.ctn.clone(),
            target: b.target,
            classification: b.classification.clone(),
        }),
        end,
    )
}

/// A behavior node's own duration, resolved to an `assign()`-ready
/// `Option<u32>` span length (see this module's own top doc comment for
/// the policy on each `ClockValue` case, and the absent-attribute case).
fn duration_ms(dur: &Option<ClockValue>) -> Option<u32> {
    match dur {
        None => Some(0),
        Some(ClockValue::Ms(n)) => Some(*n),
        Some(ClockValue::Indefinite | ClockValue::Raw(_)) => None,
    }
}

/// A node's own start delay relative to whatever reference point its
/// *container* (a `Par`, specifically -- see [`assign_par_children`])
/// hands it, derived from the node's own `start_triggers` OR-list via
/// [`CommonTimeNode::effective_start_trigger`] (see this module's own top
/// doc comment for the per-[`Trigger`]-variant policy, and that method's
/// own doc comment for how a multi-condition list picks the one entry
/// that governs).
fn own_delay_ms(node: &TimingNode) -> Option<u32> {
    let ctn = match node {
        TimingNode::Container(c) => &c.ctn,
        TimingNode::Behavior(b) => &b.ctn,
        TimingNode::Unmapped { .. } => return Some(0),
    };
    match ctn.effective_start_trigger() {
        None => Some(0),
        Some(Trigger::Auto { delay_ms }) => Some(*delay_ms),
        Some(
            Trigger::Click
            | Trigger::ClickTarget { .. }
            | Trigger::NavPrev
            | Trigger::NavNext
            | Trigger::NodeBegin { .. }
            | Trigger::NodeEnd { .. }
            | Trigger::Unrecognized { .. },
        ) => None,
    }
}

fn combine_add(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.saturating_add(y)),
        _ => None,
    }
}

/// `max`, except a `None` operand is skipped rather than propagated (see
/// this module's own top doc comment for why `Par`'s own max and `Seq`'s
/// own fold deliberately treat `None` differently).
fn fold_max_skip_none(acc: Option<u32>, val: Option<u32>) -> Option<u32> {
    match (acc, val) {
        (None, v) => v,
        (a, None) => a,
        (Some(a), Some(v)) => Some(a.max(v)),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::diag::Diagnostic;
    use crate::node::compile_timing_bytes;
    use crate::test_support::{lift, slide_xml, PART_NAME};
    use xenon_model::tree::XmlLimits;

    /// Compile `timing_xml` (a full `<p:timing>...</p:timing>` span)
    /// through the real parser, exactly like `node.rs`'s own tests, then
    /// hand back the compiled (not-yet-flattened) root -- panics loudly
    /// on any diagnostic, since every fixture in this module is meant to
    /// be clean input (the diagnostic-producing paths are `node.rs`'s/
    /// `time.rs`'s/`trigger.rs`'s own concern, not this module's).
    fn compile_clean(timing_xml: &str) -> TimingNode {
        let xml = slide_xml("", timing_xml);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing_bytes(
            timing_xml.as_bytes(),
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("fixture compiles to a non-empty tree");
        assert!(diags.is_empty(), "expected clean input: {diags:?}");
        root
    }

    fn as_container(node: &FlatNode) -> &FlatContainer {
        match node {
            FlatNode::Container(c) => c,
            other => panic!("expected Container, got {other:?}"),
        }
    }

    fn as_behavior(node: &FlatNode) -> &FlatBehavior {
        match node {
            FlatNode::Behavior(b) => b,
            other => panic!("expected Behavior, got {other:?}"),
        }
    }

    /// `Par` children start together (both at the container's own `t0`);
    /// the container's own span is the *max* of its children's spans,
    /// not their sum -- distinguishes this from the `Seq` case below.
    #[test]
    fn par_children_start_together_and_span_is_the_max_child_duration() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"500\"/></p:cBhvr></p:set>\
               <p:animEffect transition=\"in\" filter=\"fade\">\
                 <p:cBhvr><p:cTn id=\"3\" dur=\"1000\"/></p:cBhvr></p:animEffect>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let root = compile_clean(timing);
        let (flat, span) = flatten(&root);

        let par = as_container(&flat);
        assert_eq!(par.id, "n1");
        assert_eq!(par.start_ms, Some(0));

        let set_node = as_behavior(&par.children[0]);
        assert_eq!(set_node.id, "n2");
        assert_eq!(set_node.start_ms, Some(0), "par children start together");

        let effect_node = as_behavior(&par.children[1]);
        assert_eq!(effect_node.id, "n3");
        assert_eq!(effect_node.start_ms, Some(0), "par children start together");

        assert_eq!(
            span,
            Some(1000),
            "par span is the max child duration (1000), not the sum (1500)"
        );
    }

    /// `Seq` children chain: the second starts exactly where the first
    /// ends, and the container's own span is the *sum*, not the max --
    /// an order/structure check (swap-detecting: a bug that used `max`
    /// here instead of a running fold, or reversed accumulation order,
    /// would report `1000` instead of `1500`, or start the second child
    /// at `0` instead of `500`).
    #[test]
    fn seq_children_chain_sequentially_and_span_is_the_sum() {
        let timing = "<p:timing><p:tnLst><p:seq><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"500\"/></p:cBhvr></p:set>\
               <p:animEffect transition=\"in\" filter=\"fade\">\
                 <p:cBhvr><p:cTn id=\"3\" dur=\"1000\"/></p:cBhvr></p:animEffect>\
             </p:childTnLst></p:cTn></p:seq></p:tnLst></p:timing>";
        let root = compile_clean(timing);
        let (flat, span) = flatten(&root);

        let seq = as_container(&flat);
        let set_node = as_behavior(&seq.children[0]);
        assert_eq!(set_node.start_ms, Some(0));

        let effect_node = as_behavior(&seq.children[1]);
        assert_eq!(
            effect_node.start_ms,
            Some(500),
            "second seq child starts exactly where the first ends"
        );

        assert_eq!(span, Some(1500), "seq span is the sum of its children");
    }

    /// Swapping the two children's order in the source must swap the
    /// computed timings too -- catches an implementation that
    /// accidentally iterates in reverse, or by some other order than
    /// authored document order.
    #[test]
    fn seq_timing_follows_authored_order_not_some_other_order() {
        let timing = "<p:timing><p:tnLst><p:seq><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:animEffect transition=\"in\" filter=\"fade\">\
                 <p:cBhvr><p:cTn id=\"3\" dur=\"1000\"/></p:cBhvr></p:animEffect>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"500\"/></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:seq></p:tnLst></p:timing>";
        let root = compile_clean(timing);
        let (flat, span) = flatten(&root);

        let seq = as_container(&flat);
        let first = as_behavior(&seq.children[0]);
        assert_eq!(first.element, "animEffect");
        assert_eq!(first.start_ms, Some(0));

        let second = as_behavior(&seq.children[1]);
        assert_eq!(second.element, "set");
        assert_eq!(
            second.start_ms,
            Some(1000),
            "set now starts after animEffect's 1000ms, since it's authored second"
        );

        assert_eq!(span, Some(1500));
    }

    /// `Par`'s own max skips a `None` (indefinite-duration) child rather
    /// than being poisoned by it -- the spec's own explicit "a click-
    /// gated child doesn't corrupt sibling arithmetic" case, exercised
    /// here via an indefinite `dur` rather than a click gate (same null-
    /// producing mechanism, easier to author as a clean fixture).
    #[test]
    fn par_span_skips_an_indefinite_child_instead_of_going_null() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"indefinite\"/></p:cBhvr></p:set>\
               <p:animEffect transition=\"in\" filter=\"fade\">\
                 <p:cBhvr><p:cTn id=\"3\" dur=\"500\"/></p:cBhvr></p:animEffect>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let root = compile_clean(timing);
        let (flat, span) = flatten(&root);

        let par = as_container(&flat);
        let indefinite_child = as_behavior(&par.children[0]);
        assert_eq!(
            indefinite_child.start_ms,
            Some(0),
            "still starts together with its sibling"
        );

        assert_eq!(
            span,
            Some(500),
            "the concrete sibling's span wins -- the indefinite one is skipped, not poisoning"
        );
    }

    /// `Seq`'s own fold, by contrast, *does* propagate a `None` forward:
    /// once one step's own end is unknown, every later step's own start
    /// is unknown too (see this module's own top doc comment on why this
    /// is deliberately asymmetric with the `Par` case above).
    #[test]
    fn seq_span_propagates_an_indefinite_step_to_every_later_sibling() {
        let timing = "<p:timing><p:tnLst><p:seq><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"indefinite\"/></p:cBhvr></p:set>\
               <p:animEffect transition=\"in\" filter=\"fade\">\
                 <p:cBhvr><p:cTn id=\"3\" dur=\"500\"/></p:cBhvr></p:animEffect>\
             </p:childTnLst></p:cTn></p:seq></p:tnLst></p:timing>";
        let root = compile_clean(timing);
        let (flat, span) = flatten(&root);

        let seq = as_container(&flat);
        let first = as_behavior(&seq.children[0]);
        assert_eq!(first.start_ms, Some(0));

        let second = as_behavior(&seq.children[1]);
        assert_eq!(
            second.start_ms, None,
            "can't know when the second step starts if the first's own end is unknown"
        );

        assert_eq!(span, None);
    }

    /// A `Par` child gated by an interactive trigger (`Trigger::Click`,
    /// PowerPoint's own click-to-advance encoding, `p:cond
    /// delay="indefinite"` with no `evt`) is exactly as unresolvable as
    /// an indefinite `dur` -- it is *not* silently treated as delay `0`.
    #[test]
    fn par_child_gated_by_a_click_trigger_has_no_computable_start() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"1\">\
                 <p:stCondLst><p:cond delay=\"indefinite\"/></p:stCondLst></p:cTn></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let root = compile_clean(timing);
        let (flat, _span) = flatten(&root);

        let par = as_container(&flat);
        let click_gated = as_behavior(&par.children[0]);
        assert_eq!(
            click_gated.start_ms, None,
            "a click gate is not a numeric delay of 0"
        );
    }

    // -- Multi-condition OR-lists reaching `own_delay_ms`/`effective_
    // trigger` (this round's own closed gap) -----------------------------

    /// The headline case, and the real test this round's own fix exists
    /// for: a `p:stCondLst` OR-list whose *first* `p:cond` is an
    /// `onClick` gated on a `p:spTgt@spid` that resolves to **no real
    /// shape on the slide** (spid="999" -- never authored anywhere in
    /// this fixture, so `Diagnostic::BrokenTarget` fires and
    /// `Trigger::ClickTarget{target:None}` comes back) -- a condition
    /// that, by construction, can never itself be satisfied, since there
    /// is no such shape to click. The *second* `p:cond` is a plain
    /// `delay="750"` -- deterministically satisfiable, and (since the
    /// first condition is provably dead) the one that actually governs
    /// this node's own start.
    ///
    /// Under the old "read only the first `p:cond`" simplification, this
    /// node's compiled `start_trigger` would have been the broken
    /// `ClickTarget` alone, `own_delay_ms` would have returned `None`
    /// (an interactive trigger, unresolvable at compile time), and this
    /// node's own `start_ms` would have come out `None` -- silently wrong,
    /// since the node in fact deterministically starts 750ms after its
    /// container's own reference point (the broken click condition can
    /// never preempt it). This fix must produce `Some(750)` instead.
    #[test]
    fn par_child_with_a_broken_click_gate_falls_through_to_a_later_satisfiable_delay() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"1\">\
                 <p:stCondLst>\
                   <p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"999\"/></p:tgtEl></p:cond>\
                   <p:cond delay=\"750\"/>\
                 </p:stCondLst>\
               </p:cTn></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml("", timing); // no shapes at all -- spid=999 never existed
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing_bytes(
            timing.as_bytes(),
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");
        assert_eq!(
            diags,
            vec![Diagnostic::BrokenTarget { spid: 999 }],
            "the first cond's own unresolvable spid=999 is diagnosed, and nothing else"
        );

        let (flat, _span) = flatten(&root);
        let par = as_container(&flat);
        let gated = as_behavior(&par.children[0]);
        assert_eq!(
            gated.start_ms,
            Some(750),
            "the first cond can never fire (no such shape to click) -- the second, \
             real, satisfiable delay=\"750\" cond is the one that actually governs \
             this node's own start, not the first"
        );
    }

    /// Sanity companion to the test above, proving the assertion is really
    /// exercising OR-list *selection* and not some other effect: with the
    /// exact same two conditions but the *plain, satisfiable* delay
    /// authored *first* and the broken click gate authored *second*, the
    /// result must be identical (`Some(750)`) -- selection is order-
    /// independent (it always finds the one non-dead entry), not a
    /// "first-wins-when-valid, otherwise-fall-through" coincidence that
    /// only happens to work in document order.
    #[test]
    fn par_child_with_a_broken_click_gate_authored_second_still_resolves_to_750() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"1\">\
                 <p:stCondLst>\
                   <p:cond delay=\"750\"/>\
                   <p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"999\"/></p:tgtEl></p:cond>\
                 </p:stCondLst>\
               </p:cTn></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing_bytes(
            timing.as_bytes(),
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");

        let (flat, _span) = flatten(&root);
        let par = as_container(&flat);
        let gated = as_behavior(&par.children[0]);
        assert_eq!(gated.start_ms, Some(750));
    }

    /// The conservative flip side: when *every* listed condition is
    /// provably dead (both `p:cond`s target a nonexistent shape), this
    /// pass has no real, satisfiable condition to fall through to --
    /// `effective_trigger` falls back to the first entry (matching this
    /// module's own pre-existing single-trigger behavior for an
    /// unresolvable trigger), so the start stays honestly unknown
    /// (`None`), not fabricated as `Some(0)`.
    #[test]
    fn par_child_with_every_cond_broken_still_has_no_computable_start() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"1\">\
                 <p:stCondLst>\
                   <p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"997\"/></p:tgtEl></p:cond>\
                   <p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"998\"/></p:tgtEl></p:cond>\
                 </p:stCondLst>\
               </p:cTn></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing_bytes(
            timing.as_bytes(),
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");
        assert_eq!(diags.len(), 2, "both broken spids are diagnosed: {diags:?}");

        let (flat, _span) = flatten(&root);
        let par = as_container(&flat);
        let gated = as_behavior(&par.children[0]);
        assert_eq!(
            gated.start_ms, None,
            "no real, satisfiable condition anywhere in the list -- honestly unknown"
        );
    }

    /// Deterministic ids (AC-REQ-10, this module's own resolved reading):
    /// a monotonic pre-order counter shared across every node kind
    /// (container, behavior, *and* unmapped), parent before children,
    /// children in document order -- exercised on a nested tree mixing
    /// all three kinds so a implementation that only counted one kind,
    /// or restarted the counter per subtree, would be caught.
    #[test]
    fn ids_are_assigned_in_deterministic_pre_order_across_all_node_kinds() {
        let timing = "<p:timing><p:tnLst><p:seq><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:par><p:cTn id=\"2\">\
                 <p:childTnLst>\
                   <p:set><p:cBhvr><p:cTn id=\"3\" dur=\"1\"/></p:cBhvr></p:set>\
                   <p:somethingNew/>\
                 </p:childTnLst>\
               </p:cTn></p:par>\
               <p:animEffect transition=\"in\" filter=\"fade\">\
                 <p:cBhvr><p:cTn id=\"4\" dur=\"10\"/></p:cBhvr></p:animEffect>\
             </p:childTnLst></p:cTn></p:seq></p:tnLst></p:timing>";
        // This fixture authors one `p:somethingNew` -- unmapped, so
        // `compile_clean`'s "no diagnostics" assertion doesn't apply;
        // compile directly instead.
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut diags = Vec::new();
        let root = compile_timing_bytes(
            timing.as_bytes(),
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut diags,
        )
        .expect("compiles");
        assert_eq!(diags.len(), 1);
        assert!(matches!(&diags[0], Diagnostic::UnsupportedFeature { .. }));

        let (flat, _span) = flatten(&root);
        let seq = as_container(&flat); // n1
        assert_eq!(seq.id, "n1");

        let par = as_container(&seq.children[0]); // n2
        assert_eq!(par.id, "n2");

        let set_node = as_behavior(&par.children[0]); // n3
        assert_eq!(set_node.id, "n3");

        let FlatNode::Unmapped(unmapped) = &par.children[1] else {
            panic!("expected Unmapped");
        };
        assert_eq!(unmapped.id, "n4", "unmapped nodes share the same counter");

        let effect_node = as_behavior(&seq.children[1]); // n5
        assert_eq!(
            effect_node.id, "n5",
            "the counter isn't reset when the walk returns from the nested par"
        );
    }

    /// Overwrite-class check (this project's own standing discipline): a
    /// behavior node whose `CommonTimeNode` has *every* field populated
    /// (not left at `Default`) must come out of `flatten` with every one
    /// of those fields intact, verbatim -- not reset, not partially
    /// dropped. A implementation that rebuilt `ctn` via
    /// `CommonTimeNode::default()` instead of cloning the original would
    /// fail this (every field would silently go back to `None`).
    #[test]
    fn flatten_preserves_every_ctn_field_verbatim_not_just_some() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set fill=\"hold\">\
                 <p:cBhvr><p:cTn id=\"9\" dur=\"42\" repeatCount=\"3000\" \
                   fill=\"hold\" nodeType=\"clickEffect\">\
                   <p:stCondLst><p:cond delay=\"7\"/></p:stCondLst>\
                 </p:cTn></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let root = compile_clean(timing);

        // Pull the original (pre-flatten) ctn straight out of the
        // compiled tree, so this test compares against the *real*
        // parsed values, not hand-typed expectations that could drift.
        let TimingNode::Container(par) = &root else {
            panic!("expected Container");
        };
        let TimingNode::Behavior(original) = &par.children[0] else {
            panic!("expected Behavior");
        };
        let original_ctn = original.ctn.clone();
        // Sanity: this fixture really does populate every field (a test
        // that accidentally left one at `Default` would prove nothing).
        assert_eq!(original_ctn.id, Some(9));
        assert_eq!(original_ctn.dur_ms, Some(ClockValue::Ms(42)));
        assert!(original_ctn.repeat.is_some());
        assert!(original_ctn.fill.is_some());
        assert!(original_ctn.node_type.is_some());
        assert!(!original_ctn.start_triggers.is_empty());

        let (flat, _span) = flatten(&root);
        let par = as_container(&flat);
        let set_node = as_behavior(&par.children[0]);
        assert_eq!(
            set_node.ctn, original_ctn,
            "every ctn field must survive flatten unchanged"
        );
    }

    /// An empty `p:par` (no `p:childTnLst` at all) spans exactly its own
    /// `t0` -- zero elapsed time, not `None` (a implementation that
    /// defaulted an empty accumulation to `None` would fail this).
    #[test]
    fn empty_par_spans_exactly_its_own_start() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"5000\"/></p:par>\
                       </p:tnLst></p:timing>";
        let root = compile_clean(timing);
        let (flat, span) = flatten(&root);
        let par = as_container(&flat);
        assert_eq!(par.children.len(), 0);
        assert_eq!(par.start_ms, Some(0));
        assert_eq!(
            span,
            Some(0),
            "no children to accumulate over -- span equals t0, not None, \
             and the container's own dur=5000 is not consulted (see this \
             module's own top doc comment)"
        );
    }

    /// The root of the whole tree always starts at absolute `0`.
    #[test]
    fn root_always_starts_at_zero() {
        let timing =
            "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"1\"/></p:par></p:tnLst></p:timing>";
        let root = compile_clean(timing);
        let (flat, _span) = flatten(&root);
        assert_eq!(flat.start_ms(), Some(0));
        assert_eq!(flat.id(), "n1");
    }

    /// [`crate::node::BehaviorNode::classification`] survives `flatten`
    /// unchanged -- same "overwrite/verbatim" discipline as this module's
    /// own pre-existing `flatten_preserves_every_ctn_field_verbatim_not_
    /// just_some` test above, extended to the new field this round adds.
    /// An implementation that rebuilt `FlatBehavior` without copying
    /// `classification` (or defaulted it to `None`) would fail this.
    #[test]
    fn flatten_preserves_effect_classification_verbatim() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:animEffect transition=\"in\" filter=\"wipe(right)\">\
                 <p:cBhvr><p:cTn id=\"2\" dur=\"500\"/></p:cBhvr></p:animEffect>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let root = compile_clean(timing);

        let TimingNode::Container(par) = &root else {
            panic!("expected Container");
        };
        let TimingNode::Behavior(original) = &par.children[0] else {
            panic!("expected Behavior");
        };
        let original_classification = original.classification.clone();
        assert!(
            matches!(
                original_classification,
                Some(crate::node::EffectClassification::Typed { .. })
            ),
            "sanity: this fixture really does classify Typed, not None -- \
             a test that accidentally used an unclassifiable fixture would \
             prove nothing: {original_classification:?}"
        );

        let (flat, _span) = flatten(&root);
        let par = as_container(&flat);
        let effect_node = as_behavior(&par.children[0]);
        assert_eq!(
            effect_node.classification, original_classification,
            "classification must survive flatten unchanged, not reset to None"
        );
    }
}
