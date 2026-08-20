//! The `p:timing` container/behavior walk.
//!
//! Scope of this module (see this crate's own top-level doc comment for
//! the full "done vs. deferred" account): structural containers
//! (`p:par`/`p:seq`, with `p:excl` folded into `par` + a diagnostic, per
//! the v1.9 node-mapping table); generic behavior leaves (`p:set`/
//! `p:anim`/`p:animEffect`/`p:animMotion`/`p:animRot`/`p:animScale`/
//! `p:cmd`/`p:audio`/`p:video`, kept by their own raw tag name rather than
//! typed per-kind fields, **except** `p:animEffect`, which additionally
//! gets a real typed-vs-opaque classification against `effects_set_v0`
//! now (see [`EffectClassification`]'s own doc comment — round 1/round 2
//! deferred this in full; this round closes it for `p:animEffect`
//! specifically, the one element the v1.9 node-mapping table names as the
//! effect-class source; `p:anim`/`p:animMotion`/`p:animRot`/`p:animScale`
//! and `transitions_set_v0` (`p:transition`) remain deferred); target
//! resolution (`p:spTgt@spid` -> `ObjectId`,
//! [`crate::target::resolve_spid`]); and time/trigger normalization
//! ([`crate::time`]/[`crate::trigger`]) applied to each `p:cTn`/`p:cond`
//! encountered along the way.

use crate::diag::Diagnostic;
use crate::raw;
use crate::target::{resolve_spid, tgtel_child_kind};
use crate::time::{
    parse_clock_value_ms_with_parent, parse_repeat_count, resolve_repeat, ClockValue, RepeatCount,
};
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
    /// `p:cTn@dur`, time-normalized (AC-REQ-11) -- including its third
    /// clause, percentage-of-parent resolution: a `dur="N%"` value is
    /// resolved against this node's own immediate parent's already-
    /// resolved duration when that parent duration is concretely defined,
    /// else kept [`ClockValue::Raw`] ("compile opaque") -- see
    /// [`compile_node`]'s own `parent_duration_ms` doc comment for exactly
    /// how the parent value is threaded down the recursive walk.
    pub dur_ms: Option<ClockValue>,
    /// `p:cTn@repeatCount`, normalized (thousandths-of-a-repeat units) —
    /// or, when that attribute was never authored at all and `dur_ms`
    /// resolved to [`ClockValue::Indefinite`], the AC-REQ-11-derived
    /// [`RepeatCount::UntilNextClick`] instead (see [`resolve_repeat`]).
    /// An explicitly authored `repeatCount` always wins over that
    /// derivation — this field is never overwritten once it has a real,
    /// parsed value.
    pub repeat: Option<RepeatCount>,
    /// `p:cTn@fill`, raw (unmapped in this slice).
    pub fill: Option<String>,
    /// `p:cTn@nodeType`, raw (unmapped in this slice).
    pub node_type: Option<String>,
    /// Every `p:stCondLst/p:cond` child, normalized, in document order.
    /// OOXML's own `stCondLst` is an OR-list: the node's start fires the
    /// first time *any* listed condition is satisfied — real fixtures do
    /// author more than one (e.g. `Test_Examples/pptx/lo_sd_narration.pptx`'s
    /// own `<p:cond delay="indefinite"/><p:cond evt="onBegin" delay="0">
    /// <p:tn val="2"/></p:cond>` pair: "on click, OR when node 2 begins").
    /// Empty when `p:stCondLst` is absent (or present with no `p:cond`
    /// children at all) — the pre-existing "no `start_trigger` authored"
    /// case, unchanged.
    pub start_triggers: Vec<Trigger>,
    /// Every `p:endCondLst/p:cond` child, normalized, in document order —
    /// the end-condition mirror of [`Self::start_triggers`] (SPEC-08's own
    /// "Trigger & condition mapping (expanded)" table, row 7: "repeat + end
    /// conditions | `{repeat_x1000, end:trigger?}` | `endSync` recorded
    /// verbatim (consumer semantics)"). Same OR-list semantics as
    /// `stCondLst`: OOXML fires the node's end the first time *any* listed
    /// condition is satisfied. Empty when `p:endCondLst` is absent (or
    /// present with no `p:cond` children at all).
    pub end_triggers: Vec<Trigger>,
    /// `p:cTn@endSync`, raw (unmapped in this slice) — the same table row's
    /// own "`endSync` recorded verbatim (consumer semantics)" directive,
    /// taken at face value: this slice makes no attempt to classify or
    /// interpret the authored value (it names a sibling `p:cTn@id` per real
    /// ECMA-376 `ST_TLTriggerRuntimeNode`/`p:cTn` semantics, a back-
    /// reference this slice does not resolve, matching
    /// [`Trigger::NodeBegin`]/[`Trigger::NodeEnd`]'s own "not yet an IR
    /// node id" posture), same raw-field precedent as [`Self::fill`]/
    /// [`Self::node_type`] rather than a new enum. `None` when the
    /// attribute was never authored.
    pub end_sync: Option<String>,
}

impl CommonTimeNode {
    /// Pick the one condition, among [`Self::start_triggers`]'s own
    /// OR-list, that actually governs this node's own start — real
    /// ECMA-376 semantics: the node starts the first time *any* listed
    /// condition is satisfied, so a condition this compiler can *prove*
    /// can never itself be satisfied does not get to shadow a later
    /// condition that can (this crate's own closed "read only the first
    /// `p:cond`" gap).
    ///
    /// The one shape this crate can prove dead outright is
    /// [`Trigger::ClickTarget`] with `target: None` — AC-REQ-2's own
    /// "target resolved or diagnosed" contract already establishes that an
    /// unresolvable `p:spTgt@spid` never refers to a real shape on the
    /// slide (a [`Diagnostic::BrokenTarget`] was pushed at parse time), so
    /// a click gated on it can never fire: there is nothing to click.
    /// Every other trigger kind (including [`Trigger::Unrecognized`],
    /// whose real-world firing behavior this slice simply does not
    /// understand) is left alone — skipping it would be *guessing* it
    /// never fires, not proving it, and this crate's own standing posture
    /// (see this crate's own top-level doc comment) is to disclose what it
    /// doesn't know rather than paper over it with an invented judgment
    /// call.
    ///
    /// Returns the first non-provably-dead trigger in document order, or
    /// (when every listed condition is provably dead, or the list holds
    /// exactly one entry, or is empty) the same "just look at what's
    /// there" behavior this crate already had before OR-lists were
    /// modeled at all — `None` for an empty list, the sole entry
    /// otherwise.
    #[must_use]
    pub fn effective_start_trigger(&self) -> Option<&Trigger> {
        self.start_triggers
            .iter()
            .find(|t| !matches!(t, Trigger::ClickTarget { target: None }))
            .or_else(|| self.start_triggers.first())
    }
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

/// SPEC-08's `effects_set_v0` — the base (parenthetical-direction-suffix
/// stripped, see [`split_filter`]) `p:animEffect@filter` values this
/// slice recognizes as *typed*, chosen from real-world evidence rather
/// than invented: spec08.tex's own last section lists "final typed set"
/// as an open question (never resolved anywhere in the spec text), so
/// this slice grounds `effects_set_v0` in every filter value actually
/// observed across this repo's entire available real-world corpus
/// (`Test_Examples/` + `corpus/`, 241 real `.pptx` files scanned by a
/// one-off scan script matching every `filter="..."` attribute in every
/// `ppt/slides/slideN.xml` part of every file the glob found) —
/// exactly seven raw `filter` values appear anywhere in that corpus
/// (`fade` ×122, `slide(fromLeft)`, `slide(fromTop)`, `wipe(down)`,
/// `wipe(left)`, `blinds(horizontal)`, `barn(inVertical)`), reducing to
/// exactly these five base names. This is deliberately a *v0*, not a
/// claim of completeness — a real deck can author any PowerPoint preset
/// filter name (there are hundreds); anything outside this five-name set
/// compiles opaque (see [`EffectClassification::Opaque`]), same posture
/// as the spec's own worked "spiral" exotic-effect example (AC-TC-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectFilter {
    Fade,
    Slide,
    Wipe,
    Blinds,
    Barn,
}

impl EffectFilter {
    fn from_base(base: &str) -> Option<Self> {
        match base {
            "fade" => Some(Self::Fade),
            "slide" => Some(Self::Slide),
            "wipe" => Some(Self::Wipe),
            "blinds" => Some(Self::Blinds),
            "barn" => Some(Self::Barn),
            _ => None,
        }
    }
}

/// The IR schema's `Node(kind=effect)` own `class` field (spec08.tex "IR
/// full schema" table: "class (entrance/emphasis/exit)"; appE.tex's own
/// JSON Schema pins the identical three-value enum). Derived from
/// `p:animEffect@transition`, per real ECMA-376 `ST_TLBehaviorTransition`
/// semantics: that attribute is only ever authored `"in"` or `"out"`, or
/// left off entirely for an emphasis-family effect (never a third
/// literal value) — the catch-all `Emphasis` arm below is a defensive
/// total match, not evidence a third value is expected in practice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectClass {
    Entrance,
    Emphasis,
    Exit,
}

/// The typed-vs-opaque classification of one `p:animEffect` behavior
/// (spec08.tex's own "typed-vs-opaque classification against
/// `effects_set_v0`/`transitions_set_v0`" — deferred in full by round 1/
/// round 2's own top-level doc comments; closed here for `p:animEffect`
/// specifically, per the v1.9 node-mapping table's own "effect class from
/// `p:animEffect@filter`" row. `p:anim`/`p:animMotion`/`p:animRot`/
/// `p:animScale` classification and `transitions_set_v0` (`p:transition`)
/// remain out of this slice's scope — see [`BehaviorNode::classification`]
/// for exactly which elements populate this).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectClassification {
    /// `filter`'s base name is in [`EffectFilter`] (`effects_set_v0`).
    Typed {
        filter: EffectFilter,
        class: EffectClass,
        /// The filter's own parenthesized parameter, verbatim, when
        /// present (e.g. `"fromLeft"` out of `filter="slide(fromLeft)"`)
        /// — the IR schema's own `dir` field is a plain string
        /// (appE.tex: `"dir":{"type":"string"}`, not a closed enum), so
        /// this slice keeps it exactly that: unmapped-to-8-way, verbatim.
        dir: Option<String>,
    },
    /// `filter`'s base name is outside `effects_set_v0` (or `filter` is
    /// absent entirely) — the v1.9 "IR full schema" table's own
    /// `Node(kind=opaque)` row: "reason (string, prefixed
    /// `unsupported-effect:` ...)". A matching
    /// [`Diagnostic::UnsupportedFeature`] is also pushed at the point
    /// this variant is built (spec08.tex's own edge-case table: "spiral
    /// exotic effect -> opaque + unsupported-feature").
    Opaque { reason: String },
}

/// Split a raw `p:animEffect@filter` value into its base name and
/// optional parenthesized parameter — e.g. `"slide(fromLeft)"` ->
/// `("slide", Some("fromLeft"))`; `"fade"` -> `("fade", None)`. A value
/// with an opening `(` but no matching trailing `)` (malformed/unparsed
/// authoring) is treated as having no parameter at all, the base kept
/// verbatim including the stray `(` — never panics, total over any input.
fn split_filter(raw: &str) -> (String, Option<String>) {
    match raw.find('(') {
        Some(open) if raw.ends_with(')') && raw.len() > open + 1 => {
            let base = raw[..open].to_string();
            let dir = raw[open + 1..raw.len() - 1].to_string();
            (base, Some(dir))
        }
        _ => (raw.to_string(), None),
    }
}

/// Classify one `<p:animEffect>` element (`idx`) per [`EffectClassification`].
fn classify_anim_effect(
    tree: &RawTree,
    idx: usize,
    diags: &mut Vec<Diagnostic>,
) -> EffectClassification {
    let filter_raw = raw::attr(tree, idx, b"filter").unwrap_or_default();
    let (base, dir) = split_filter(&filter_raw);
    let class = match raw::attr(tree, idx, b"transition").as_deref() {
        Some("in") => EffectClass::Entrance,
        Some("out") => EffectClass::Exit,
        _ => EffectClass::Emphasis,
    };
    match EffectFilter::from_base(&base) {
        Some(filter) => EffectClassification::Typed { filter, class, dir },
        None => {
            let reason = format!("unsupported-effect: p:animEffect@filter={filter_raw:?}");
            diags.push(Diagnostic::UnsupportedFeature {
                detail: reason.clone(),
            });
            EffectClassification::Opaque { reason }
        }
    }
}

/// One behavior leaf (`p:set`/`p:anim`/`p:animEffect`/`p:animMotion`/
/// `p:animRot`/`p:animScale`/`p:cmd`/`p:audio`/`p:video`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BehaviorNode {
    /// The behavior element's own local tag name (e.g. `"set"`,
    /// `"animEffect"`) — kept for every behavior kind regardless of
    /// [`BehaviorNode::classification`] (a future slice may narrow other
    /// kinds to their own typed fields per the IR schema table).
    pub element: String,
    pub ctn: CommonTimeNode,
    /// The behavior's own `p:tgtEl/p:spTgt@spid`, resolved (`None` when
    /// `p:tgtEl` itself is absent entirely — a `p:cmd`/media node with no
    /// target at all — or when a present `p:spTgt@spid` is unresolvable,
    /// in which case a [`Diagnostic::BrokenTarget`] was already pushed).
    /// A `p:tgtEl` naming a kind other than `p:spTgt` (`p:inkTgt`,
    /// `p:sldTgt`, or any other kind this slice doesn't model) also
    /// resolves `None`, but with a distinct [`Diagnostic::
    /// UnsupportedFeature`] pushed instead — see this crate's own private
    /// `compile_behavior`'s `p:tgtEl` handling (this module).
    pub target: Option<ObjectId>,
    /// [`EffectClassification`], populated only when `element ==
    /// "animEffect"` — `None` for every other behavior kind (`set`,
    /// `anim`, `animMotion`, `animRot`, `animScale`, `cmd`, `audio`,
    /// `video`); this slice's scope boundary, not an unresolved case.
    pub classification: Option<EffectClassification>,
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
    // The tree root has no parent of its own -- AC-REQ-11's third clause
    // "where defined" is never satisfied for a root-level percentage `dur`
    // (see `compile_node`'s own `parent_duration_ms` doc comment).
    Some(compile_node(
        &tree, root_child, part_name, shapes, diags, None,
    ))
}

/// Compile one timing element. `parent_duration_ms` is this node's
/// *immediate parent* `p:cTn`'s own already-resolved duration -- `Some`
/// only when that parent's `dur` resolved to a concrete
/// [`ClockValue::Ms`] (`None` for the tree root, an absent parent `dur`,
/// `"indefinite"`, or a parent `dur` that is itself raw/unresolved) --
/// AC-REQ-11's third clause, "percentage-of-parent times resolve against
/// the parent's normalized duration where defined" (see
/// [`crate::time`]'s own top doc comment for the full reasoning). Threaded
/// down so this node's own `dur`, if authored as a percentage, has
/// something real to resolve against.
fn compile_node(
    tree: &RawTree,
    idx: usize,
    part_name: &str,
    shapes: &ShapeTree,
    diags: &mut Vec<Diagnostic>,
    parent_duration_ms: Option<u32>,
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
            parent_duration_ms,
        )),
        "seq" => TimingNode::Container(compile_container(
            tree,
            idx,
            ContainerKind::Seq,
            false,
            part_name,
            shapes,
            diags,
            parent_duration_ms,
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
                parent_duration_ms,
            ))
        }
        t if BEHAVIOR_TAGS.contains(&t) => TimingNode::Behavior(compile_behavior(
            tree,
            idx,
            &tag,
            part_name,
            shapes,
            diags,
            parent_duration_ms,
        )),
        _ => {
            diags.push(Diagnostic::UnsupportedFeature {
                detail: format!("unmapped timing element p:{tag}"),
            });
            TimingNode::Unmapped { tag }
        }
    }
}

#[allow(clippy::too_many_arguments)] // one more than the existing 7 (this
                                     // round's own `parent_duration_ms` -- AC-REQ-11's third clause, see
                                     // `compile_node`'s own doc comment); same posture this codebase already
                                     // takes elsewhere (e.g. `xenon-core/src/theme.rs:4271`) rather than
                                     // bundling into a context struct for one extra parameter.
fn compile_container(
    tree: &RawTree,
    idx: usize,
    kind: ContainerKind,
    excl_as_par: bool,
    part_name: &str,
    shapes: &ShapeTree,
    diags: &mut Vec<Diagnostic>,
    parent_duration_ms: Option<u32>,
) -> TimingContainer {
    let ctn_idx = raw::find_child(tree, idx, b"cTn");
    let ctn = ctn_idx
        .map(|c| compile_common_time_node(tree, c, part_name, shapes, diags, parent_duration_ms))
        .unwrap_or_default();

    // This container's own resolved duration -- passed down as *its*
    // children's `parent_duration_ms`, so a chain of nested percentages
    // (grandparent concrete -> parent "50%" -> child "50%") resolves each
    // level against the previous level's own already-resolved value, not
    // the raw grandparent value.
    let own_duration_ms = match &ctn.dur_ms {
        Some(ClockValue::Ms(v)) => Some(*v),
        _ => None,
    };

    let mut children = Vec::new();
    if let Some(c) = ctn_idx {
        if let Some(child_tn_lst) = raw::find_child(tree, c, b"childTnLst") {
            for child in raw::element_children(tree, child_tn_lst) {
                children.push(compile_node(
                    tree,
                    child,
                    part_name,
                    shapes,
                    diags,
                    own_duration_ms,
                ));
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
            parent_duration_ms,
            diags,
        ));
        nav_triggers.extend(nav_conds(
            tree,
            idx,
            b"nextCondLst",
            part_name,
            shapes,
            parent_duration_ms,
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

/// `parent_duration_ms` is the enclosing `p:seq`'s own immediate parent's
/// resolved duration (the exact same value [`compile_container`] already
/// threads to that `p:seq`'s own `p:cTn@dur` resolution) — a
/// `prevCondLst`/`nextCondLst` `p:cond` lives directly under the `p:seq`
/// element itself, a sibling of that seq's own `p:cTn`, not nested inside
/// it, so its own `delay="N%"` shares the seq's parent, not the seq's own
/// resolved value (see [`parse_cond`]'s own doc comment).
/// Every `p:cond` child of the named list element (`p:prevCondLst`/
/// `p:nextCondLst`) directly under `seq_idx`'s own `p:seq`, in document
/// order — empty when the list itself is absent, or present but childless.
fn nav_conds(
    tree: &RawTree,
    seq_idx: usize,
    list_local: &[u8],
    part_name: &str,
    shapes: &ShapeTree,
    parent_duration_ms: Option<u32>,
    diags: &mut Vec<Diagnostic>,
) -> Vec<Trigger> {
    let Some(list) = raw::find_child(tree, seq_idx, list_local) else {
        return Vec::new();
    };
    raw::find_children(tree, list, b"cond")
        .into_iter()
        .map(|cond| parse_cond(tree, cond, part_name, shapes, parent_duration_ms, diags))
        .collect()
}

fn compile_behavior(
    tree: &RawTree,
    idx: usize,
    tag: &str,
    part_name: &str,
    shapes: &ShapeTree,
    diags: &mut Vec<Diagnostic>,
    parent_duration_ms: Option<u32>,
) -> BehaviorNode {
    // `p:cBhvr` (set/anim/animEffect/animMotion/animRot/animScale/cmd) or
    // `p:cMediaNode` (audio/video) -- both wrap the identical `p:cTn` +
    // `p:tgtEl` shape (see this module's own top doc comment).
    let wrapper =
        raw::find_child(tree, idx, b"cBhvr").or_else(|| raw::find_child(tree, idx, b"cMediaNode"));

    let ctn = wrapper
        .and_then(|w| raw::find_child(tree, w, b"cTn"))
        .map(|c| compile_common_time_node(tree, c, part_name, shapes, diags, parent_duration_ms))
        .unwrap_or_default();

    let tgt_el = wrapper.and_then(|w| raw::find_child(tree, w, b"tgtEl"));

    let target = tgt_el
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

    // A `p:tgtEl` naming a kind other than `p:spTgt` (`p:inkTgt`,
    // `p:sldTgt`, or any other kind this slice doesn't model) is a
    // different case from a genuinely broken `spTgt` -- v1.9's own
    // node-mapping table: "p:tgtEl/inkTgt etc.: unmodeled target kinds:
    // raw + approx mark". Only reached when `target` is still `None`
    // *and* `p:tgtEl` has no `p:spTgt` child at all, so an actually
    // present-but-unresolvable `spTgt` (already diagnosed above as
    // `BrokenTarget`) is never double-counted here.
    if target.is_none() {
        if let Some(t) = tgt_el {
            let has_sptgt = raw::find_child(tree, t, b"spTgt").is_some();
            if !has_sptgt {
                if let Some(kind) = tgtel_child_kind(tree, t) {
                    diags.push(Diagnostic::UnsupportedFeature {
                        detail: format!("unmodeled p:tgtEl target kind: p:{kind}"),
                    });
                }
            }
        }
    }

    let classification = if tag == "animEffect" {
        Some(classify_anim_effect(tree, idx, diags))
    } else {
        None
    };

    BehaviorNode {
        element: tag.to_string(),
        ctn,
        target,
        classification,
    }
}

fn compile_common_time_node(
    tree: &RawTree,
    ctn_idx: usize,
    part_name: &str,
    shapes: &ShapeTree,
    diags: &mut Vec<Diagnostic>,
    parent_duration_ms: Option<u32>,
) -> CommonTimeNode {
    let id = raw::attr(tree, ctn_idx, b"id").and_then(|v| v.parse::<u32>().ok());
    let dur_ms = raw::attr(tree, ctn_idx, b"dur")
        .map(|v| parse_clock_value_ms_with_parent(&v, "p:cTn@dur", parent_duration_ms, diags));
    let repeat = raw::attr(tree, ctn_idx, b"repeatCount").map(|v| parse_repeat_count(&v, diags));
    // AC-REQ-11's fourth clause: "indefinite durations map to
    // repeat.until_next_click" — a real repeatCount, when authored, is
    // never overwritten (see `resolve_repeat`'s own doc comment).
    let repeat = resolve_repeat(dur_ms.as_ref(), repeat);
    let fill = raw::attr(tree, ctn_idx, b"fill");
    let node_type = raw::attr(tree, ctn_idx, b"nodeType");
    let start_triggers = raw::find_child(tree, ctn_idx, b"stCondLst")
        .map(|list| {
            raw::find_children(tree, list, b"cond")
                .into_iter()
                .map(|cond| parse_cond(tree, cond, part_name, shapes, parent_duration_ms, diags))
                .collect()
        })
        .unwrap_or_default();
    let end_triggers = raw::find_child(tree, ctn_idx, b"endCondLst")
        .map(|list| {
            raw::find_children(tree, list, b"cond")
                .into_iter()
                .map(|cond| parse_cond(tree, cond, part_name, shapes, parent_duration_ms, diags))
                .collect()
        })
        .unwrap_or_default();
    let end_sync = raw::attr(tree, ctn_idx, b"endSync");

    CommonTimeNode {
        id,
        dur_ms,
        repeat,
        fill,
        node_type,
        start_triggers,
        end_triggers,
        end_sync,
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
            par.ctn.repeat,
            Some(RepeatCount::UntilNextClick),
            "AC-REQ-11: an indefinite dur with no authored repeatCount \
             derives repeat.until_next_click"
        );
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

    /// v1.9 node-mapping table: `p:tgtEl/inkTgt` (a non-`spTgt` target
    /// kind) must produce a real diagnostic marking, not silently resolve
    /// to `None` with nothing recorded -- distinct from the `spid`-
    /// unresolvable `BrokenTarget` case above.
    #[test]
    fn tgtel_with_a_non_sptgt_kind_is_kept_with_an_unsupported_feature_diagnostic() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"1\"/>\
                 <p:tgtEl><p:inkTgt spid=\"11\"/></p:tgtEl></p:cBhvr></p:set>\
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
        .expect("timing tree still compiles");
        let TimingNode::Container(par) = root else {
            panic!("expected Container(Par)");
        };
        let TimingNode::Behavior(set_node) = &par.children[0] else {
            panic!("expected Behavior(set)");
        };
        // The node is kept, target is None -- but *not* silently: a real
        // diagnostic distinct from BrokenTarget was pushed.
        assert_eq!(set_node.target, None);
        assert_eq!(
            diags,
            vec![Diagnostic::UnsupportedFeature {
                detail: "unmodeled p:tgtEl target kind: p:inkTgt".to_string()
            }]
        );
    }

    /// Same non-`spTgt`-kind case, but with `p:sldTgt` (the kind actually
    /// named in this task's own gap report) instead of `p:inkTgt` --
    /// confirms the marking isn't accidentally specific to one tag name.
    #[test]
    fn tgtel_with_sldtgt_kind_is_kept_with_an_unsupported_feature_diagnostic() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"1\"/>\
                 <p:tgtEl><p:sldTgt/></p:tgtEl></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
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
        .expect("timing tree still compiles");
        let TimingNode::Container(par) = root else {
            panic!("expected Container(Par)");
        };
        let TimingNode::Behavior(set_node) = &par.children[0] else {
            panic!("expected Behavior(set)");
        };
        assert_eq!(set_node.target, None);
        assert_eq!(
            diags,
            vec![Diagnostic::UnsupportedFeature {
                detail: "unmodeled p:tgtEl target kind: p:sldTgt".to_string()
            }]
        );
    }

    /// Regression check (unchanged behavior): a genuinely broken `spTgt`
    /// (spid names no shape in the tree) must still push exactly
    /// `BrokenTarget`, never the new `UnsupportedFeature` marking --
    /// pinned again here alongside the new non-`spTgt`-kind tests so a
    /// future change to the `p:tgtEl` branch can't quietly conflate the
    /// two cases.
    #[test]
    fn broken_sptgt_still_produces_broken_target_not_unsupported_feature() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"1\"/>\
                 <p:tgtEl><p:spTgt spid=\"777\"/></p:tgtEl></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml("", timing); // no shapes at all -- spid=777 never existed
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
        assert_eq!(set_node.target, None);
        assert_eq!(diags, vec![Diagnostic::BrokenTarget { spid: 777 }]);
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

    /// AC-REQ-11's fourth clause, precedence half: a `p:cTn` that authors
    /// **both** `dur="indefinite"` **and** an explicit `repeatCount` must
    /// keep the explicit value, not have it silently replaced by the
    /// derived `UntilNextClick` — same "authored data always wins" posture
    /// this crate takes on target resolution (see `resolve_repeat`'s own
    /// doc comment).
    #[test]
    fn indefinite_dur_does_not_override_an_explicitly_authored_repeat_count() {
        let timing = "<p:timing><p:tnLst><p:par>\
             <p:cTn id=\"1\" dur=\"indefinite\" repeatCount=\"2000\"/>\
             </p:par></p:tnLst></p:timing>";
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
        assert_eq!(par.ctn.dur_ms, Some(ClockValue::Indefinite));
        assert_eq!(
            par.ctn.repeat,
            Some(RepeatCount::CountX1000(2000)),
            "the explicitly authored repeatCount=\"2000\" must survive, \
             not be overwritten by the dur=\"indefinite\" derivation"
        );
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

    // -- Multi-condition OR-lists (this round's own closed gap): every
    // `p:cond` in a `p:stCondLst`/`p:prevCondLst`/`p:nextCondLst`, not
    // just the first -----------------------------------------------------

    /// Multi-condition OR-list, `p:stCondLst`: the real shape
    /// `Test_Examples/pptx/lo_sd_narration.pptx` authors (and several
    /// `poi_*.pptx` fixtures repeat verbatim) — `<p:cond
    /// delay="indefinite"/>` **then** `<p:cond evt="onBegin"><p:tn
    /// val="2"/></p:cond>` on the same `p:stCondLst`: "start on click, OR
    /// when node 2 begins". Both conditions must be kept, in document
    /// order — not just the first (this module's own prior simplification)
    /// and not e.g. the second silently overwriting the first.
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
    /// ordering rather than actual document order.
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

    /// The real, satisfiability-sensitive case: a `p:stCondLst` whose
    /// *first* `p:cond` is an `onClick` gated on a `p:spTgt@spid` that does
    /// **not** resolve to any real shape on this slide (AC-REQ-2's own
    /// proven "broken reference" case — a `Diagnostic::BrokenTarget` is
    /// pushed, and [`Trigger::ClickTarget`]'s own `target` comes back
    /// `None`), with a *second* `p:cond` that resolves to a real,
    /// clickable shape. Under the old "first `p:cond` only" simplification
    /// this whole node's compiled `start_trigger` would have been the
    /// broken one, with the second condition's own real, working target
    /// silently dropped. This round's own fix keeps both, in order — the
    /// downstream consumer that decides which one actually governs (see
    /// `crate::flatten::own_delay_ms`'s own "effective trigger" doc
    /// comment) is exercised end-to-end in `flatten.rs`'s own test of the
    /// identical shape.
    #[test]
    fn multi_condition_or_list_keeps_a_broken_click_target_alongside_a_real_one() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:stCondLst>\
               <p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"999\"/></p:tgtEl></p:cond>\
               <p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"11\"/></p:tgtEl></p:cond>\
             </p:stCondLst>\
             </p:cTn></p:par></p:tnLst></p:timing>";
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
        .expect("compiles");
        let TimingNode::Container(par) = root else {
            panic!("expected Container(Par)");
        };
        assert_eq!(
            par.ctn.start_triggers,
            vec![
                Trigger::ClickTarget { target: None },
                Trigger::ClickTarget {
                    target: Some(ObjectId::derive_shape(PART_NAME, 11))
                },
            ],
            "the first (broken-target) cond is kept, not silently replaced by, \
             or dropped in favor of, the second (real-target) one -- both survive, \
             in document order"
        );
        assert_eq!(
            diags,
            vec![Diagnostic::BrokenTarget { spid: 999 }],
            "only the first cond's own unresolvable spid=999 is diagnosed"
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

    // -- AC-REQ-11's third clause: percentage-of-parent-time resolution,
    // exercised through the full recursive walk (not just the isolated
    // `time` module function) ------------------------------------------

    /// The headline case: a child `p:cTn@dur` authored as a percentage
    /// resolves against its immediate parent's own concretely-resolved
    /// duration. The expected value is computed here independently, via
    /// the same "percent of parent" formula the spec text describes,
    /// rather than a hardcoded literal that happens to match whatever the
    /// implementation currently does -- a wrong percentage calculation in
    /// `resolve_percentage_clock_value` would make this assertion fail.
    #[test]
    fn child_dur_percentage_resolves_against_parents_concrete_duration() {
        let parent_dur_ms: u32 = 4000;
        let pct: f64 = 62.5;
        let expected_child_ms = (f64::from(parent_dur_ms) * pct / 100.0).round() as u32;
        assert_eq!(expected_child_ms, 2500, "a real, non-trivial percentage");

        let timing = format!(
            "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"{parent_dur_ms}\">\
             <p:childTnLst>\
               <p:seq><p:cTn id=\"2\" dur=\"{pct}%\"/></p:seq>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"
        );
        let xml = slide_xml("", &timing);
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
        assert!(
            diags.is_empty(),
            "a clean resolution has no diagnostic: {diags:?}"
        );

        let TimingNode::Container(outer_par) = root else {
            panic!("expected outer Par");
        };
        assert_eq!(outer_par.ctn.dur_ms, Some(ClockValue::Ms(parent_dur_ms)));
        let TimingNode::Container(inner_seq) = &outer_par.children[0] else {
            panic!("expected nested Seq");
        };
        assert_eq!(
            inner_seq.ctn.dur_ms,
            Some(ClockValue::Ms(expected_child_ms)),
            "child dur=\"{pct}%\" must resolve against the parent's own \
             {parent_dur_ms}ms, not be left unresolved or misclassified"
        );
    }

    /// Two-level chain: a grandparent's concrete duration resolves the
    /// parent's own percentage `dur`, and the *parent's resolved value*
    /// (not the grandparent's raw value) is what the child's own
    /// percentage resolves against -- proves the walk threads each node's
    /// own freshly-resolved duration one level down, not a single
    /// snapshot from the root.
    #[test]
    fn nested_percentage_durations_resolve_against_each_immediate_parent_in_turn() {
        let grandparent_ms: u32 = 8000;
        // parent = 25% of grandparent
        let parent_ms = (f64::from(grandparent_ms) * 25.0 / 100.0).round() as u32;
        // child = 50% of parent's own resolved value (NOT of grandparent)
        let child_ms = (f64::from(parent_ms) * 50.0 / 100.0).round() as u32;
        assert_eq!(parent_ms, 2000);
        assert_eq!(child_ms, 1000);
        // A wrong implementation that resolved every percentage against
        // the grandparent instead of the immediate parent would compute
        // child = 50% of 8000 = 4000, a different, distinguishable value.
        assert_ne!(child_ms, 4000);

        let timing = format!(
            "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"{grandparent_ms}\">\
             <p:childTnLst>\
               <p:seq><p:cTn id=\"2\" dur=\"25%\">\
                 <p:childTnLst>\
                   <p:par><p:cTn id=\"3\" dur=\"50%\"/></p:par>\
                 </p:childTnLst>\
               </p:cTn></p:seq>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"
        );
        let xml = slide_xml("", &timing);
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
        assert!(diags.is_empty(), "clean input: {diags:?}");

        let TimingNode::Container(grandparent) = root else {
            panic!("expected Container(Par)");
        };
        let TimingNode::Container(parent) = &grandparent.children[0] else {
            panic!("expected nested Seq");
        };
        assert_eq!(parent.ctn.dur_ms, Some(ClockValue::Ms(parent_ms)));
        let TimingNode::Container(child) = &parent.children[0] else {
            panic!("expected doubly-nested Par");
        };
        assert_eq!(child.ctn.dur_ms, Some(ClockValue::Ms(child_ms)));
    }

    /// "where defined" (spec08.tex, AC-REQ-11's third clause, verbatim):
    /// a root `p:cTn@dur="N%"` has no parent at all, so it "else compile
    /// opaque[s]" -- kept raw, with `UnresolvedPercentageClockValue`
    /// pushed, exactly per [`crate::time::parse_clock_value_ms_with_parent`]'s
    /// own doc comment.
    #[test]
    fn root_level_percentage_dur_has_no_parent_and_compiles_opaque() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"50%\"/></p:par>\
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
            panic!("expected Container(Par)");
        };
        assert_eq!(par.ctn.dur_ms, Some(ClockValue::Raw("50%".to_string())));
        assert_eq!(diags.len(), 1);
        assert!(matches!(
            &diags[0],
            Diagnostic::UnresolvedPercentageClockValue { context, raw }
                if context == "p:cTn@dur" && raw == "50%"
        ));
    }

    /// A parent whose own `dur="indefinite"` is a real, authored duration
    /// -- but not a *concrete millisecond* one. "where defined" excludes
    /// it: the child's percentage still compiles opaque, the same as an
    /// entirely absent parent duration, not silently treated as some
    /// default numeric value.
    #[test]
    fn child_percentage_with_an_indefinite_parent_duration_compiles_opaque() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"indefinite\">\
             <p:childTnLst>\
               <p:seq><p:cTn id=\"2\" dur=\"50%\"/></p:seq>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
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
        assert_eq!(par.ctn.dur_ms, Some(ClockValue::Indefinite));
        let TimingNode::Container(seq) = &par.children[0] else {
            panic!("expected nested Seq");
        };
        assert_eq!(
            seq.ctn.dur_ms,
            Some(ClockValue::Raw("50%".to_string())),
            "an indefinite parent duration is not a concrete Ms -- \"where \
             defined\" is not satisfied, so this must compile opaque too"
        );
        assert!(diags
            .iter()
            .any(|d| matches!(d, Diagnostic::UnresolvedPercentageClockValue { .. })));
    }

    /// Sibling isolation: two sibling children of the same parent, one
    /// with a concrete `dur` and one with a percentage `dur`, must each
    /// resolve independently against the *shared parent* -- not against
    /// each other, and the concrete sibling's own value must be
    /// unaffected by the percentage machinery existing at all.
    #[test]
    fn sibling_percentage_and_concrete_durations_each_resolve_independently() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"1000\">\
             <p:childTnLst>\
               <p:seq><p:cTn id=\"2\" dur=\"250\"/></p:seq>\
               <p:seq><p:cTn id=\"3\" dur=\"25%\"/></p:seq>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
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
        assert!(diags.is_empty(), "clean input: {diags:?}");
        let TimingNode::Container(par) = root else {
            panic!("expected Container(Par)");
        };
        let TimingNode::Container(first) = &par.children[0] else {
            panic!("expected first Seq");
        };
        assert_eq!(
            first.ctn.dur_ms,
            Some(ClockValue::Ms(250)),
            "the concrete sibling's own dur is untouched"
        );
        let TimingNode::Container(second) = &par.children[1] else {
            panic!("expected second Seq");
        };
        assert_eq!(
            second.ctn.dur_ms,
            Some(ClockValue::Ms(250)),
            "25% of the shared parent's 1000ms is 250ms"
        );
    }

    // -- AC-REQ-11's third clause reaching `p:cond@delay` through the
    // full recursive walk (not just the isolated `trigger`-module
    // function) -- this round's own closed gap ---------------------------

    /// The headline case: a `p:stCondLst/p:cond@delay="N%"` on a *child*
    /// `p:cTn` resolves against that child's own immediate parent's
    /// concretely-resolved duration -- the same parent value already
    /// threaded to that child's own sibling `dur` attribute. The expected
    /// value is computed here independently (not hardcoded), so a wrong
    /// percentage calculation would actually fail this assertion, not be
    /// rubber-stamped by a literal that happens to match.
    #[test]
    fn cond_delay_percentage_resolves_against_the_real_parent_duration() {
        let parent_dur_ms: u32 = 4000;
        let pct: f64 = 62.5;
        let expected_delay_ms = (f64::from(parent_dur_ms) * pct / 100.0).round() as u32;
        assert_eq!(expected_delay_ms, 2500, "a real, non-trivial percentage");

        let timing = format!(
            "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"{parent_dur_ms}\">\
             <p:childTnLst>\
               <p:seq><p:cTn id=\"2\"><p:stCondLst>\
                 <p:cond delay=\"{pct}%\"/>\
               </p:stCondLst></p:cTn></p:seq>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"
        );
        let xml = slide_xml("", &timing);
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
        assert!(
            diags.is_empty(),
            "a clean resolution has no diagnostic: {diags:?}"
        );

        let TimingNode::Container(outer_par) = root else {
            panic!("expected outer Par");
        };
        assert_eq!(outer_par.ctn.dur_ms, Some(ClockValue::Ms(parent_dur_ms)));
        let TimingNode::Container(inner_seq) = &outer_par.children[0] else {
            panic!("expected nested Seq");
        };
        assert_eq!(
            inner_seq.ctn.start_triggers,
            vec![Trigger::Auto {
                delay_ms: expected_delay_ms
            }],
            "child cond delay=\"{pct}%\" must resolve against the parent's own \
             {parent_dur_ms}ms, not be left unresolved or misclassified"
        );
    }

    /// A `p:seq@prevCondLst`/`nextCondLst` `p:cond@delay="N%"` shares the
    /// *seq's own parent* duration (not the seq's own resolved value) --
    /// these conditions live directly under `p:seq`, a sibling of that
    /// seq's own `p:cTn`, not nested inside it (see `nav_trigger`'s own
    /// doc comment).
    #[test]
    fn nav_trigger_cond_delay_percentage_resolves_against_the_seqs_own_parent() {
        let parent_dur_ms: u32 = 8000;
        let pct: f64 = 12.5;
        let expected_delay_ms = (f64::from(parent_dur_ms) * pct / 100.0).round() as u32;
        assert_eq!(expected_delay_ms, 1000);

        let timing = format!(
            "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"{parent_dur_ms}\">\
             <p:childTnLst>\
               <p:seq><p:cTn id=\"2\" dur=\"indefinite\"/>\
                 <p:nextCondLst><p:cond delay=\"{pct}%\"/></p:nextCondLst>\
               </p:seq>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"
        );
        let xml = slide_xml("", &timing);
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
        assert!(
            diags.is_empty(),
            "a clean resolution has no diagnostic: {diags:?}"
        );
        let TimingNode::Container(outer_par) = root else {
            panic!("expected outer Par");
        };
        let TimingNode::Container(inner_seq) = &outer_par.children[0] else {
            panic!("expected nested Seq");
        };
        assert_eq!(
            inner_seq.nav_triggers,
            vec![Trigger::Auto {
                delay_ms: expected_delay_ms
            }],
            "nextCondLst delay=\"{pct}%\" must resolve against the seq's own \
             parent ({parent_dur_ms}ms), not its own indefinite dur"
        );
    }

    /// "Where defined" (AC-REQ-11's third clause): a root-level `p:cond`
    /// has no parent duration to resolve against at all -- "else compile
    /// opaque", not silently guessed.
    #[test]
    fn root_level_cond_delay_percentage_has_no_parent_and_compiles_opaque() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\"><p:stCondLst>\
             <p:cond delay=\"50%\"/></p:stCondLst></p:cTn></p:par></p:tnLst></p:timing>";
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
        assert!(
            matches!(par.ctn.start_triggers.as_slice(), [Trigger::Unrecognized { raw }] if raw.contains("50%")),
            "got {:?}",
            par.ctn.start_triggers
        );
        assert!(diags
            .iter()
            .any(|d| matches!(d, Diagnostic::UnresolvedPercentageClockValue { .. })));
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

    /// Pull the single `p:animEffect` behavior out of a `p:par` fixture
    /// with exactly one `p:animEffect` child -- shared setup for every
    /// classification test below.
    fn compile_single_anim_effect(animeffect_open_tag: &str) -> (BehaviorNode, Vec<Diagnostic>) {
        let timing = format!(
            "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>{animeffect_open_tag}\
               <p:cBhvr><p:cTn id=\"2\" dur=\"500\"/></p:cBhvr>\
             </p:animEffect></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"
        );
        let xml = slide_xml("", &timing);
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
        let TimingNode::Behavior(effect) = par.children.into_iter().next().expect("one child")
        else {
            panic!("expected Behavior(animEffect)");
        };
        (effect, diags)
    }

    /// `effects_set_v0` membership + `transition="in"` -> `Entrance`, no
    /// diagnostics -- the crate's own pre-existing canonical fixture shape
    /// (`transition="in" filter="fade"`, already used throughout
    /// `node.rs`'s/`flatten.rs`'s own earlier tests before this field
    /// existed).
    #[test]
    fn typed_filter_with_in_transition_classifies_as_entrance() {
        let (effect, diags) =
            compile_single_anim_effect("<p:animEffect transition=\"in\" filter=\"fade\">");
        assert_eq!(
            effect.classification,
            Some(EffectClassification::Typed {
                filter: EffectFilter::Fade,
                class: EffectClass::Entrance,
                dir: None,
            })
        );
        assert!(diags.is_empty());
    }

    /// Same typed filter, `transition="out"` -> `Exit` (not silently
    /// reusing `Entrance` — an order/value check that the class really
    /// tracks the authored attribute, not a hardcoded default).
    #[test]
    fn typed_filter_with_out_transition_classifies_as_exit() {
        let (effect, _diags) =
            compile_single_anim_effect("<p:animEffect transition=\"out\" filter=\"fade\">");
        assert_eq!(
            effect.classification,
            Some(EffectClassification::Typed {
                filter: EffectFilter::Fade,
                class: EffectClass::Exit,
                dir: None,
            })
        );
    }

    /// No `transition` attribute authored at all -> `Emphasis` (the
    /// catch-all default, per real `ST_TLBehaviorTransition` semantics —
    /// see [`EffectClass`]'s own doc comment).
    #[test]
    fn typed_filter_with_no_transition_attr_classifies_as_emphasis() {
        let (effect, _diags) = compile_single_anim_effect("<p:animEffect filter=\"fade\">");
        assert_eq!(
            effect.classification,
            Some(EffectClassification::Typed {
                filter: EffectFilter::Fade,
                class: EffectClass::Emphasis,
                dir: None,
            })
        );
    }

    /// A filter with a parenthesized parameter splits into base + `dir`
    /// -- the exact shape `Test_Examples/pptx/poi_keyframes.pptx`'s own
    /// real `filter="slide(fromLeft)"` authors (proven end-to-end against
    /// that real file in `xenon-core/tests/anim_e2e.rs`; this is the
    /// same split logic exercised in isolation).
    #[test]
    fn filter_with_parenthesized_parameter_splits_base_and_dir() {
        let (effect, diags) =
            compile_single_anim_effect("<p:animEffect transition=\"in\" filter=\"wipe(right)\">");
        assert_eq!(
            effect.classification,
            Some(EffectClassification::Typed {
                filter: EffectFilter::Wipe,
                class: EffectClass::Entrance,
                dir: Some("right".to_string()),
            })
        );
        assert!(diags.is_empty());
    }

    /// Every one of the five `effects_set_v0` base names classifies typed
    /// -- not just `fade` (an implementation that special-cased only the
    /// one filter used elsewhere in this file's other fixtures would pass
    /// every test above but fail this one).
    #[test]
    fn every_effects_set_v0_base_name_classifies_typed() {
        for (raw_filter, expected) in [
            ("fade", EffectFilter::Fade),
            ("slide", EffectFilter::Slide),
            ("wipe", EffectFilter::Wipe),
            ("blinds", EffectFilter::Blinds),
            ("barn", EffectFilter::Barn),
        ] {
            let tag = format!("<p:animEffect transition=\"in\" filter=\"{raw_filter}\">");
            let (effect, diags) = compile_single_anim_effect(&tag);
            assert_eq!(
                effect.classification,
                Some(EffectClassification::Typed {
                    filter: expected,
                    class: EffectClass::Entrance,
                    dir: None,
                }),
                "filter={raw_filter}"
            );
            assert!(diags.is_empty(), "filter={raw_filter}: {diags:?}");
        }
    }

    /// spec08.tex's own edge-case table, verbatim: "spiral exotic effect
    /// -> opaque + unsupported-feature" (AC-TC-2). Also the reason string
    /// carries the IR schema's own required `unsupported-effect:` prefix
    /// (distinct from the `Diagnostic::UnsupportedFeature` variant name).
    #[test]
    fn exotic_filter_outside_effects_set_v0_is_opaque_with_unsupported_feature_diagnostic() {
        let (effect, diags) =
            compile_single_anim_effect("<p:animEffect transition=\"in\" filter=\"spiral\">");
        let Some(EffectClassification::Opaque { reason }) = &effect.classification else {
            panic!("expected Opaque, got {:?}", effect.classification);
        };
        assert!(
            reason.starts_with("unsupported-effect:"),
            "reason must carry the IR schema's own required prefix: {reason:?}"
        );
        assert!(reason.contains("spiral"), "reason: {reason:?}");
        assert_eq!(diags.len(), 1);
        assert!(matches!(&diags[0], Diagnostic::UnsupportedFeature { .. }));
    }

    /// A `p:animEffect` with no `filter` attribute at all is honestly
    /// opaque, not silently guessed as any typed member.
    #[test]
    fn missing_filter_attribute_is_opaque_not_guessed() {
        let (effect, diags) = compile_single_anim_effect("<p:animEffect transition=\"in\">");
        assert!(
            matches!(
                effect.classification,
                Some(EffectClassification::Opaque { .. })
            ),
            "got {:?}",
            effect.classification
        );
        assert_eq!(diags.len(), 1);
    }

    /// Every non-`animEffect` behavior kind (here `p:set`) gets `None`,
    /// never a stray classification leaking in from elsewhere -- this
    /// slice's own stated scope boundary, checked as a real negative case
    /// rather than left implicit.
    #[test]
    fn non_animeffect_behaviors_have_no_classification() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst><p:set><p:cBhvr><p:cTn id=\"2\" dur=\"1\"/></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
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
        let TimingNode::Behavior(set_node) = &par.children[0] else {
            panic!("expected Behavior(set)");
        };
        assert_eq!(set_node.classification, None);
    }

    /// Order/structure check: two `p:animEffect` siblings with *different*
    /// filters must each keep their own classification, in document
    /// order -- catches an implementation that classified only the first
    /// child, or accidentally shared/overwrote state across siblings.
    #[test]
    fn sibling_anim_effects_each_keep_their_own_classification_in_order() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:childTnLst>\
               <p:animEffect transition=\"in\" filter=\"fade\">\
                 <p:cBhvr><p:cTn id=\"2\" dur=\"1\"/></p:cBhvr></p:animEffect>\
               <p:animEffect transition=\"out\" filter=\"spiral\">\
                 <p:cBhvr><p:cTn id=\"3\" dur=\"1\"/></p:cBhvr></p:animEffect>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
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
        let TimingNode::Behavior(first) = &par.children[0] else {
            panic!("expected first Behavior");
        };
        assert_eq!(
            first.classification,
            Some(EffectClassification::Typed {
                filter: EffectFilter::Fade,
                class: EffectClass::Entrance,
                dir: None,
            }),
            "first sibling (fade/in) must not be overwritten by the second"
        );
        let TimingNode::Behavior(second) = &par.children[1] else {
            panic!("expected second Behavior");
        };
        assert!(
            matches!(
                second.classification,
                Some(EffectClassification::Opaque { .. })
            ),
            "second sibling (spiral/out) must classify opaque on its own terms, got {:?}",
            second.classification
        );
        assert_eq!(diags.len(), 1, "only the second sibling is unsupported");
    }

    // -- End conditions (`p:cTn@endSync` / `p:endCondLst`) -- this round's
    // own closed gap: spec08.tex's own "Trigger & condition mapping
    // (expanded)" table, row 7 ("repeat + end conditions |
    // `{repeat_x1000, end:trigger?}` | `endSync` recorded verbatim
    // (consumer semantics)") -------------------------------------------

    /// Multi-condition OR-list, `p:endCondLst`: same shape/semantics proof
    /// as `multi_condition_st_cond_lst_keeps_every_cond_in_document_order`
    /// above, mirrored onto the end-condition list -- both `p:cond`
    /// children kept, in document order, not just the first.
    #[test]
    fn multi_condition_end_cond_lst_keeps_every_cond_in_document_order() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\">\
             <p:endCondLst><p:cond evt=\"onNext\" delay=\"0\"/>\
             <p:cond evt=\"onBegin\" delay=\"0\"><p:tn val=\"2\"/></p:cond></p:endCondLst>\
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
            par.ctn.end_triggers,
            vec![Trigger::NavNext, Trigger::NodeBegin { ctn_id: 2 }],
            "both endCondLst OR-list conditions kept, in document order"
        );
        assert!(diags.is_empty(), "clean input: {diags:?}");
        // Sanity: reading endCondLst must not disturb the unrelated
        // stCondLst-derived field (both default-empty here, but pinned so a
        // future implementation that accidentally aliased the two fields
        // would fail this).
        assert_eq!(par.ctn.start_triggers, Vec::new());
    }

    /// `p:cTn@endSync` present: captured raw/verbatim, per the spec table's
    /// own "recorded verbatim (consumer semantics)" directive -- no
    /// classification, just the authored string carried through unchanged.
    #[test]
    fn end_sync_attribute_is_captured_verbatim() {
        let timing = "<p:timing><p:tnLst><p:par>\
             <p:cTn id=\"1\" endSync=\"2\"/>\
             </p:par></p:tnLst></p:timing>";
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
        assert_eq!(par.ctn.end_sync.as_deref(), Some("2"));
    }

    /// Absent case: neither `p:endCondLst` nor `@endSync` authored --
    /// `end_triggers` stays an empty `Vec`, `end_sync` stays `None`, the
    /// same "no `start_trigger` authored" quiet-default posture
    /// `absent_st_cond_lst_yields_an_empty_start_triggers_vec` already pins
    /// for the start-condition side.
    #[test]
    fn absent_end_cond_lst_and_end_sync_yield_quiet_defaults() {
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
        assert_eq!(par.ctn.end_triggers, Vec::new());
        assert_eq!(par.ctn.end_sync, None);
        assert!(diags.is_empty());
    }
}
