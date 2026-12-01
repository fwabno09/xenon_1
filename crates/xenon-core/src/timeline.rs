//! SPEC-07 API-REQ-18 / App L C.2 `compile_timeline`'s serializer: the
//! Timeline IR JSON that [`crate::engine::Engine::compile_timeline`]
//! returns.
//!
//! **This module adds no compilation capability at all.** Every field
//! below is a projection of something `xenon-anim` already computes
//! (`xenon_anim::node::compile_timing` -> `xenon_anim::flatten::flatten`,
//! and `xenon_anim::transition::compile_transition` for `transition`);
//! this module's entire job is to turn that Rust tree into the versioned,
//! byte-stable JSON document App L C.2 promises callers ("emits TimelineIR
//! JSON with `ir_version`"), because until this run `xenon-anim` had **no
//! production call site whatsoever** — it was reachable only from its own
//! test suite and from `crates/xenon-core/tests/anim_e2e.rs`. That is the
//! gap this module and [`crate::engine::Engine::compile_timeline`] close.
//!
//! ## Honest coverage: what fraction of the IR schema this actually fills
//!
//! Appendix E §3 (`xenon-ir-0.1.json`) is the normative schema. Counting
//! its leaf fields: 6 at the document level (`ir_version`, `slide`,
//! `transition`, `nodes`, `edges`, `media_deps`), 5 inside `transition`
//! (`kind`, `dir`, `duration_ms`, `advance.on_click`, `advance.after_ms`),
//! 15 on a node (`id`, `kind`, `effect`, `class`, `target.object_id`,
//! `duration_ms`, `delay_ms`, `dir`, `iterate.unit`, `iterate.interval_ms`,
//! `repeat`, `autoreverse`, `children`, `trigger`, `reason`, counting
//! `source.part`/`source.path` as one), and 4 on an edge (`edge`, `from`,
//! `relation`, `delay_ms`) — about thirty in total.
//!
//! **This emitter fills nineteen of the ~thirty** — five at the document
//! level (`ir_version`, `slide`, `transition`, `nodes`, `media_deps`),
//! all five inside `transition` (see [`push_transition`]), and nine on a
//! node (`id`, `kind`, `target.object_id`, `duration_ms`, `repeat`,
//! `children`, `trigger`, `reason`, `source.part`; 5 + 5 + 9 = 19, stated
//! as explicit arithmetic because earlier revisions of this paragraph
//! miscounted their own lists) — plus the v1.9-only
//! `requires_media_runtime` envelope field (`specs/spec08.tex:124`;
//! Appendix E §3's own document-level table has no row for it at all, so
//! it is emitted as a named extension field, same posture as `span_end_ms`
//! below). It does **not** emit `edges`, `effect`, `class`, `delay_ms`,
//! a node's `dir`, `iterate`, or `autoreverse`, and it cannot: the
//! compiler behind it models none of them (see `xenon_anim`'s own
//! top-level "What this slice deliberately does NOT do" list — typed
//! effect classification against `effects_set_v0`, `p:bldLst`, and
//! keyframe/`tavLst` parsing are all still absent; `media_deps`
//! collection closed as of `xenon_anim::media::collect_media_deps`, and
//! `p:transition` — plain or in PowerPoint's `mc:AlternateContent` form —
//! as of `xenon_anim::transition::compile_transition`). Emitting a
//! `"class":"entrance"` or an `"effect":"fade"` here would be this layer
//! inventing a classification no layer below it performed — exactly the
//! kind of fabricated breadth this codebase's own scope notes exist to
//! prevent.
//!
//! **End conditions have no Appendix E §3 slot at all — a real schema
//! gap, verified against the schema text, not an emitter omission.**
//! SPEC-08's "Trigger & condition mapping (expanded)" table, row 7
//! ("repeat + end conditions | `{repeat_x1000, end:trigger?}` | `endSync`
//! recorded verbatim (consumer semantics)", `specs/spec08.tex:114`)
//! mandates recording both, and `xenon_anim::node::CommonTimeNode` has
//! carried them (`end_triggers`/`end_sync`) since that crate's own
//! end-condition slice landed — but Appendix E §3's node object declares
//! no key for either: its property list runs `id`, `kind`, `effect`,
//! `class`, `target`, `duration_ms`, `delay_ms`, `dir`, `iterate`,
//! `repeat`, `autoreverse`, `children`, `trigger`, `reason`, `source`,
//! and stops (`appendix/appE.tex`, "Timeline IR JSON Schema (condensed)").
//! So both cross as **named extension fields** (`end_triggers`/
//! `end_sync`, see the extension-field list below for the naming
//! rationale), not as schema fields, and neither is counted in the
//! thirteen above. Absence takes the only representation Appendix E's
//! schema itself offers for every non-`required` node key (`required` is
//! `["id","kind"]` alone): the key is **omitted entirely** — not `null`,
//! not `[]` — the same "an absent attribute stays absent" rule
//! [`push_common_time_node`] already applies to every other optional key
//! it emits.
//!
//! ## Extension fields (named, not smuggled)
//!
//! `xenon-anim` models a few things Appendix E §3 has no slot for. Rather
//! than drop them on the last hop (a silent loss between the compiler and
//! its only consumer, which AC-REQ-3's "the IR can always say what it
//! didn't understand" contract argues against), they are emitted under
//! names that are clearly not schema fields: `span_end_ms` (document
//! level — [`xenon_anim::flatten::flatten`]'s own returned overall span
//! end), `start_ms` (per node — the absolute start the AC-REQ-10
//! flattening pass computed; Appendix E has only the *relative*
//! `delay_ms`, which is a different quantity), `element` (a behavior's own
//! raw tag name, the honest stand-in for the `effect`/`class` pair this
//! slice cannot fill), `ctn_id`/`fill`/`node_type` (the authored
//! `p:cTn@id`/`@fill`/`@nodeType`), `nav_triggers` (a `p:seq`'s own
//! `prevCondLst`/`nextCondLst`, which the v1.9 mapping table says to
//! record but Appendix E gives no field for), `start_triggers` (a node's
//! own full `p:stCondLst` OR-list, verbatim and in document order, when it
//! carries more than one `p:cond` — Appendix E's own `trigger` slot is a
//! single object, so it is filled from whichever listed condition actually
//! governs, [`xenon_anim::node::CommonTimeNode::effective_start_trigger`],
//! and the full list survives alongside it under this name rather than
//! being silently narrowed to one entry), `end_triggers` (a node's own
//! full `p:endCondLst` OR-list, verbatim and in document order, whenever
//! it is non-empty — the end-condition mirror of `start_triggers`,
//! mandated by trigger-table row 7 but given no Appendix E key at all,
//! see the coverage note above; unlike the start side there is **no**
//! singular companion key: Appendix E has no end slot to fill, and no
//! layer below computes an effective *end* trigger the way
//! [`xenon_anim::node::CommonTimeNode::effective_start_trigger`] does for
//! starts, so emitting row 7's own `end:trigger?` singular shape would
//! mean this serializer choosing which of several OR'd conditions "wins"
//! — a semantic judgment this module's own "adds no compilation
//! capability" charter forbids), `end_sync` (`p:cTn@endSync` exactly as
//! [`xenon_anim::node::CommonTimeNode::end_sync`] captured it — verbatim
//! and unclassified, row 7's own "recorded verbatim (consumer semantics)"
//! directive taken at face value; both names follow the schema's own
//! snake_case convention and deliberately match the compiler's own field
//! names, the same choice `start_triggers`/`nav_triggers` already made),
//! `approx` (the v1.9 mapping
//! table's own `approx:"excl_as_par"`/`approx:"unmapped_element"` marks,
//! plus `approx:"opaque_as_cut"` with a `reason` on a `transition` whose
//! effect is outside Appendix E's six kinds — see [`push_transition`]),
//! `from_ctn_id` (see below), `diagnostics` (which Appendix E §3 omits
//! but spec08.tex's own "Worked IR example" shows at the document level,
//! `"diagnostics":[]`), and `requires_media_runtime` (named only by the
//! v1.9 "Self-contained core reference" envelope listing, not by Appendix
//! E §3's own document-level field table). The schema declares no
//! `additionalProperties: false`, so a 0.1-pinned consumer still parses
//! this document.
//!
//! **`from_ctn_id`, not `from`.** Appendix E's `edge` definition says
//! `from` "resolves to a node id or the edge compiles opaque". An
//! `evt="onBegin"`/`"onEnd"` condition carries a `p:tn@val` pointing at an
//! *authored* `p:cTn@id`, and `xenon-anim` deliberately stops there
//! ([`xenon_anim::trigger::Trigger::NodeBegin`]'s own doc comment: "not
//! yet an IR node id"). Emitting that raw number in a field named `from`
//! would tell a consumer it is an `"n"`+ordinal node id when it is not, so
//! it is emitted under a distinct name; `ctn_id` on every node is what
//! makes the reference resolvable client-side in the meantime.
//!
//! ## Two spec shapes, and which one this follows
//!
//! spec08.tex carries two mutually inconsistent IR encodings: Appendix
//! E §3's flat `nodes[]` array with `children` as id references, and the
//! v1.9 "Worked IR example"'s nested `{"root":{"t":"seq","ch":[…]}}` form
//! with abbreviated keys. They cannot both be produced. This module
//! follows **Appendix E §3**, on the grounds that App E is the section
//! spec08.tex's own "IR full schema (normative)" heading points at
//! ("Appendix E §3 carries the JSON Schema") while the worked example is
//! illustrative prose — flagged here rather than silently resolved, the
//! same posture `xenon_anim::flatten`'s own top doc comment takes for
//! AC-REQ-10's three-way self-contradiction.
//!
//! ## Determinism
//!
//! AC-REQ-10 requires `nodes[]` in id order. Ids come from
//! [`xenon_anim::flatten::flatten`]'s monotonic pre-order counter, so a
//! pre-order emission walk *is* id order — no sort is performed, and none
//! is needed. Every optional key is emitted at a fixed position in a fixed
//! order (see [`push_node`]), so the same document always produces the
//! same bytes; the tests in this module and in
//! `crates/xenon-core/tests/compile_timeline_e2e.rs` pin the exact string,
//! not a `contains` check — the same posture `crate::error::XnError::
//! record` and `crate::engine::Engine::model_view`'s `"meta"` response
//! already established, for the same reason (no JSON library exists in
//! this workspace to guarantee key order for us).

use xenon_anim::diag::Diagnostic;
use xenon_anim::flatten::FlatNode;
use xenon_anim::node::{CommonTimeNode, ContainerKind};
use xenon_anim::time::{ClockValue, RepeatCount};
use xenon_anim::transition::{TransitionClassification, TransitionInfo, TransitionKind};
use xenon_anim::trigger::Trigger;

use crate::error::json_string;

/// `xenon-ir-0.1.json`'s version this emitter implements (AC-INV-4/
/// API-REQ-18: the IR is independently versioned from the engine).
/// Bump alongside any field-shape change to the JSON built below.
pub(crate) const IR_VERSION: &str = "0.1";

/// Serialize one slide's compiled timeline into the Appendix E §3
/// document. `root` is `None` for the "no `p:timing`" / "empty
/// `p:timing`" cases, which spec08.tex's own edge-case table requires to
/// produce "IR with no nodes; no diagnostics" — an empty `nodes[]`, not
/// an error and not a missing document.
///
/// `span_end` is [`xenon_anim::flatten::flatten`]'s own second return
/// value (the whole tree's overall span end, `None` when a click/nav gate
/// or an indefinite duration makes it genuinely unknowable at compile
/// time); it is emitted as the extension field `span_end_ms`.
///
/// `part_name` is the slide part this timeline was compiled from — it
/// backs Appendix E's `source.part` on opaque nodes, and is threaded in
/// rather than read off the nodes because `xenon_anim::flatten::
/// FlatUnmapped` records no part of its own (every node in one call comes
/// from one part by construction).
///
/// `media_deps`/`requires_media_runtime` are `xenon_anim::media::
/// collect_media_deps`'s own return value, verbatim — already AC-REQ-10-
/// sorted and deduplicated by that function, so this emitter does no
/// further ordering work on them (same "the field-owning layer sorts;
/// this layer just prints" division `push_node`'s own pre-order walk
/// already relies on for `nodes[]`). Both stay present (`[]`/`false`,
/// never a missing key) on the "no `p:timing`" path too — the same
/// "absence is empty, not null" posture `nodes`/`diagnostics` already
/// take.
///
/// `transition` is [`xenon_anim::transition::compile_transition`]'s own
/// result for the same slide, independent of `root` (a slide can have a
/// transition and no `p:timing`, or the reverse); see [`push_transition`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn timeline_ir_json(
    slide_index: u32,
    part_name: &str,
    transition: Option<&TransitionInfo>,
    root: Option<&FlatNode>,
    span_end: Option<u32>,
    media_deps: &[String],
    requires_media_runtime: bool,
    diags: &[Diagnostic],
) -> String {
    let mut out = String::new();
    out.push_str("{\"ir_version\":");
    out.push_str(&json_string(IR_VERSION));
    out.push_str(",\"slide\":");
    out.push_str(&slide_index.to_string());
    if let Some(t) = transition {
        out.push_str(",\"transition\":");
        push_transition(t, &mut out);
    }
    out.push_str(",\"span_end_ms\":");
    push_opt_u32(span_end, &mut out);
    out.push_str(",\"nodes\":[");
    if let Some(node) = root {
        let mut first = true;
        push_node(node, part_name, &mut first, &mut out);
    }
    out.push_str("],\"diagnostics\":[");
    for (i, d) in diags.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_diagnostic(d, &mut out);
    }
    out.push_str("],\"requires_media_runtime\":");
    out.push_str(if requires_media_runtime {
        "true"
    } else {
        "false"
    });
    out.push_str(",\"media_deps\":[");
    for (i, name) in media_deps.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&json_string(name));
    }
    out.push_str("]}");
    out
}

/// Appendix E's `Transition` object, keys in the schema's own order:
/// `kind`, `dir`, `duration_ms`, `advance{on_click, after_ms}`.
///
/// - `kind` is always one of the schema's six. An opaque effect (a real
///   ECMA-376 transition outside them, such as `p:zoom`) crosses as
///   `"cut"` -- an instant change, inventing no motion -- followed by
///   `"approx":"opaque_as_cut"` and the compiler's own `reason`, the same
///   nearest-shape-plus-mark posture as `p:excl` -> `par` +
///   `approx:"excl_as_par"`; its `unsupported-feature` diagnostic is
///   already in `diagnostics`.
/// - `dir` and `advance.after_ms` are optional in the schema and omitted
///   when not authored.
/// - `duration_ms` is required by the schema, but a slide authors a
///   number only through PowerPoint's `p14:dur`; most give just the
///   qualitative `spd`. Then it is an explicit `null` -- never a guess
///   mapped from `spd`, and never a silently absent required key (the
///   same posture as a node's unresolvable `"target":null`). An authored
///   value crosses through [`push_clock_value`], like every other
///   duration in this document.
fn push_transition(t: &TransitionInfo, out: &mut String) {
    out.push_str("{\"kind\":");
    match &t.classification {
        TransitionClassification::Typed { kind, dir } => {
            out.push_str(match kind {
                TransitionKind::None => "\"none\"",
                TransitionKind::Cut => "\"cut\"",
                TransitionKind::Fade => "\"fade\"",
                TransitionKind::Push => "\"push\"",
                TransitionKind::Wipe => "\"wipe\"",
                TransitionKind::Split => "\"split\"",
            });
            if let Some(dir) = dir {
                out.push_str(",\"dir\":");
                out.push_str(&json_string(dir));
            }
        }
        TransitionClassification::Opaque { reason } => {
            out.push_str("\"cut\",\"approx\":\"opaque_as_cut\",\"reason\":");
            out.push_str(&json_string(reason));
        }
    }
    out.push_str(",\"duration_ms\":");
    match &t.duration_ms {
        Some(d) => push_clock_value(d, out),
        None => out.push_str("null"),
    }
    out.push_str(",\"advance\":{\"on_click\":");
    out.push_str(if t.advance.on_click { "true" } else { "false" });
    if let Some(after) = &t.advance.after_ms {
        out.push_str(",\"after_ms\":");
        push_clock_value(after, out);
    }
    out.push_str("}}");
}

/// Emit `node` and then, recursively and in document order, its children
/// — a pre-order walk, which is exactly AC-REQ-10's own id order (see
/// this module's "Determinism" note). `first` tracks comma placement
/// across the whole flattened array rather than per recursion level.
fn push_node(node: &FlatNode, part_name: &str, first: &mut bool, out: &mut String) {
    if *first {
        *first = false;
    } else {
        out.push(',');
    }
    match node {
        FlatNode::Container(c) => {
            out.push_str("{\"id\":");
            out.push_str(&json_string(&c.id));
            out.push_str(",\"kind\":");
            out.push_str(match c.kind {
                ContainerKind::Par => "\"par\"",
                ContainerKind::Seq => "\"seq\"",
            });
            if c.excl_as_par {
                // v1.9 node-mapping table: `p:excl` -> "par +
                // approx:"excl_as_par"".
                out.push_str(",\"approx\":\"excl_as_par\"");
            }
            out.push_str(",\"start_ms\":");
            push_opt_u32(c.start_ms, out);
            push_common_time_node(&c.ctn, out);
            if !c.nav_triggers.is_empty() {
                out.push_str(",\"nav_triggers\":[");
                for (i, t) in c.nav_triggers.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    push_trigger(t, out);
                }
                out.push(']');
            }
            out.push_str(",\"children\":[");
            for (i, child) in c.children.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&json_string(child.id()));
            }
            out.push_str("]}");
            for child in &c.children {
                push_node(child, part_name, first, out);
            }
        }
        FlatNode::Behavior(b) => {
            out.push_str("{\"id\":");
            out.push_str(&json_string(&b.id));
            // Appendix E's node `kind` enum is seq|par|effect|opaque. A
            // behavior this slice parsed successfully (target resolved,
            // duration normalized) is genuinely more than "opaque", so it
            // is an `effect` — but with no `effect`/`class` pair, because
            // no layer below classified it (see this module's coverage
            // note). `element` carries the raw tag name instead.
            out.push_str(",\"kind\":\"effect\",\"element\":");
            out.push_str(&json_string(&b.element));
            out.push_str(",\"start_ms\":");
            push_opt_u32(b.start_ms, out);
            push_common_time_node(&b.ctn, out);
            out.push_str(",\"target\":");
            match &b.target {
                Some(id) => {
                    out.push_str("{\"object_id\":");
                    out.push_str(&json_string(&id.to_hex()));
                    out.push('}');
                }
                // AC-REQ-2: an unresolvable `p:spTgt@spid` keeps its
                // node, with an explicit null target plus the
                // `broken-reference` diagnostic already in `diagnostics`
                // — never a dropped node, never a silently absent key.
                None => out.push_str("null"),
            }
            out.push('}');
        }
        FlatNode::Unmapped(u) => {
            out.push_str("{\"id\":");
            out.push_str(&json_string(&u.id));
            out.push_str(",\"kind\":\"opaque\",\"approx\":\"unmapped_element\",\"reason\":");
            // spec08.tex names exactly two `reason` prefixes,
            // `unsupported-effect:` and `broken-target:`. An unmapped
            // *timing element* is neither, strictly — it is the v1.9
            // table's own "generic raw-preserve path". This picks the
            // closer of the two named prefixes ("not in the supported
            // set") and additionally emits the table's own
            // `approx:"unmapped_element"` mark above, so a consumer can
            // tell this apart from a genuinely unsupported *effect*
            // without guessing from the string.
            out.push_str(&json_string(&format!("unsupported-effect:p:{}", u.tag)));
            out.push_str(",\"start_ms\":");
            push_opt_u32(u.start_ms, out);
            // Appendix E's `source` is `{part, path}`. The part is real;
            // `path` (an XPath-ish pointer into the source XML) is not
            // modeled by `xenon-anim` at all, so the key is omitted
            // rather than filled with a guess.
            out.push_str(",\"source\":{\"part\":");
            out.push_str(&json_string(part_name));
            out.push_str("}}");
        }
    }
}

/// The `p:cTn`-derived keys every node kind shares, in fixed order:
/// `ctn_id`, `fill`, `node_type`, `duration_ms`, `repeat`, `trigger`,
/// `start_triggers`, `end_triggers`, `end_sync`. Each is emitted only when
/// the source authored it (an absent attribute stays absent — this emitter
/// never invents a default, so a consumer can tell "authored 0" from "not
/// authored"; for end conditions specifically that omission is also the
/// only absence representation Appendix E's schema offers, see the module
/// doc comment's end-condition coverage note).
fn push_common_time_node(ctn: &CommonTimeNode, out: &mut String) {
    if let Some(id) = ctn.id {
        out.push_str(",\"ctn_id\":");
        out.push_str(&id.to_string());
    }
    if let Some(fill) = &ctn.fill {
        out.push_str(",\"fill\":");
        out.push_str(&json_string(fill));
    }
    if let Some(node_type) = &ctn.node_type {
        out.push_str(",\"node_type\":");
        out.push_str(&json_string(node_type));
    }
    if let Some(dur) = &ctn.dur_ms {
        out.push_str(",\"duration_ms\":");
        push_clock_value(dur, out);
    }
    if let Some(repeat) = &ctn.repeat {
        out.push_str(",\"repeat\":");
        push_repeat(repeat, out);
    }
    // Appendix E's own `trigger` slot on a node is a single object, not an
    // array -- `p:stCondLst` is an OR-list (`xenon_anim::node::
    // CommonTimeNode::start_triggers`), so the schema-compatible singular
    // key is filled from whichever listed condition actually governs
    // (`effective_start_trigger` -- see that method's own doc comment for
    // why a proven-dead broken click target does not get to shadow a
    // later, real, satisfiable condition). When the OR-list carries more
    // than one entry, the full list also survives, verbatim and in
    // document order, under the named extension key `start_triggers` (same
    // "never drop what the compiler saw" posture as this module's own
    // pre-existing `nav_triggers` extension) -- so a consumer that wants
    // every authored condition, not just the effective one, still can.
    if let Some(trigger) = ctn.effective_start_trigger() {
        out.push_str(",\"trigger\":");
        push_trigger(trigger, out);
    }
    if ctn.start_triggers.len() > 1 {
        out.push_str(",\"start_triggers\":[");
        for (i, t) in ctn.start_triggers.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            push_trigger(t, out);
        }
        out.push(']');
    }
    // Trigger-table row 7's end conditions ("repeat + end conditions |
    // `{repeat_x1000, end:trigger?}` | `endSync` recorded verbatim
    // (consumer semantics)", `specs/spec08.tex:114`), emitted through the
    // exact same `push_trigger` mapping the start side uses -- one
    // Trigger -> JSON table, not two. Both are named extensions because
    // Appendix E's node object has no end key of any kind (see the module
    // doc comment's coverage note for the full finding, and the
    // extension-field list for why no singular `end` key accompanies the
    // list). Emission rule differs from `start_triggers` deliberately:
    // the full OR-list crosses whenever it is non-empty (not only at
    // len > 1), because there is no schema-slot single `trigger`-style
    // key already carrying the one-entry case the way the start side has.
    if !ctn.end_triggers.is_empty() {
        out.push_str(",\"end_triggers\":[");
        for (i, t) in ctn.end_triggers.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            push_trigger(t, out);
        }
        out.push(']');
    }
    if let Some(end_sync) = &ctn.end_sync {
        out.push_str(",\"end_sync\":");
        out.push_str(&json_string(end_sync));
    }
}

/// AC-REQ-11 / v1.9 mapping table: `"indefinite"` crosses as the string,
/// "never a sentinel number". An unparseable value crosses as
/// `{"raw":"…"}` — a distinct shape, so a consumer can never confuse a
/// literal authored `"indefinite"` with an authored `"3s"` this slice
/// failed to parse (both already carry a diagnostic).
///
/// Note this contradicts Appendix E §3's own `"duration_ms":{"type":
/// "integer"}`; the v1.9 mapping table is the later and more specific
/// statement, and a sentinel integer would lose information the compiler
/// really has.
fn push_clock_value(v: &ClockValue, out: &mut String) {
    match v {
        ClockValue::Ms(n) => out.push_str(&n.to_string()),
        ClockValue::Indefinite => out.push_str("\"indefinite\""),
        ClockValue::Raw(raw) => {
            out.push_str("{\"raw\":");
            out.push_str(&json_string(raw));
            out.push('}');
        }
    }
}

/// v1.9 mapping table: `cTn@repeatCount` -> `repeat{count_x1000}`,
/// thousandths of a repeat (a different unit from every millisecond field
/// around it, hence the explicit key name rather than a bare number). Also
/// AC-REQ-11's fourth clause (`RepeatCount::UntilNextClick` — see
/// `xenon_anim::time::resolve_repeat`'s own doc comment): the "IR full
/// schema (normative)" table's own `Node(kind=effect)` row names this exact
/// shape, `repeat?{count|until_next_click}` (`specs/spec08.tex:19`), so
/// `{"until_next_click":true}` follows the same object-with-one-key
/// convention as `{"indefinite":true}` right below it, not a schema this
/// emitter had to invent.
fn push_repeat(v: &RepeatCount, out: &mut String) {
    match v {
        RepeatCount::CountX1000(n) => {
            out.push_str("{\"count_x1000\":");
            out.push_str(&n.to_string());
            out.push('}');
        }
        RepeatCount::Indefinite => out.push_str("{\"indefinite\":true}"),
        RepeatCount::Raw(raw) => {
            out.push_str("{\"raw\":");
            out.push_str(&json_string(raw));
            out.push('}');
        }
        RepeatCount::UntilNextClick => out.push_str("{\"until_next_click\":true}"),
    }
}

/// SPEC-08's "Trigger & condition mapping (expanded)" table, projected
/// onto Appendix E's `edge` definition where that definition has a row
/// (`{"edge":"on_click"}`; `relation` in `with-previous|after-previous|
/// on-begin|on-end` plus `delay_ms`) and onto named extensions where it
/// does not (`nav-prev`/`nav-next`/`unrecognized`, none of which appear in
/// Appendix E's `relation` enum at all even though the trigger table
/// mandates the `onPrev`/`onNext` rows, and `from_ctn_id` — see this
/// module's own doc comment for why that is not called `from`).
fn push_trigger(t: &Trigger, out: &mut String) {
    match t {
        Trigger::Auto { delay_ms } => {
            // Trigger table: "delay alone = after-previous".
            out.push_str("{\"relation\":\"after-previous\",\"delay_ms\":");
            out.push_str(&delay_ms.to_string());
            out.push('}');
        }
        Trigger::Click => out.push_str("{\"edge\":\"on_click\"}"),
        Trigger::ClickTarget { target } => {
            out.push_str("{\"edge\":\"on_click\",\"target\":");
            match target {
                Some(id) => {
                    out.push_str("{\"object_id\":");
                    out.push_str(&json_string(&id.to_hex()));
                    out.push('}');
                }
                None => out.push_str("null"),
            }
            out.push('}');
        }
        Trigger::NavPrev => out.push_str("{\"relation\":\"nav-prev\"}"),
        Trigger::NavNext => out.push_str("{\"relation\":\"nav-next\"}"),
        Trigger::NodeBegin { ctn_id } => {
            out.push_str("{\"relation\":\"on-begin\",\"from_ctn_id\":");
            out.push_str(&ctn_id.to_string());
            out.push('}');
        }
        Trigger::NodeEnd { ctn_id } => {
            out.push_str("{\"relation\":\"on-end\",\"from_ctn_id\":");
            out.push_str(&ctn_id.to_string());
            out.push('}');
        }
        Trigger::Unrecognized { raw } => {
            out.push_str("{\"relation\":\"unrecognized\",\"raw\":");
            out.push_str(&json_string(raw));
            out.push('}');
        }
    }
}

/// `xenon_anim::diag::Diagnostic` -> the project-wide diagnostic
/// *vocabulary* spec08.tex names (`broken-reference`/`unsupported-
/// feature`/`invalid-value`/`invalid-structure`). This is a class + detail
/// pair only, deliberately **not** the full SPEC-06 `Diagnostic` envelope
/// (`diagnostic_id`, `severity`, `object_id`, `source`, `hint`): mapping
/// `xenon-anim`'s crate-scoped enum into that shared catalog is explicitly
/// out of scope in `xenon_anim::diag`'s own module doc comment, and
/// inventing a `diagnostic_id` here — App L C.2 defines it as a truncated
/// SHA-256 over (class, object_id, quantized geometry), none of which a
/// timing diagnostic has — would be a fabricated identity, not a
/// projection.
fn push_diagnostic(d: &Diagnostic, out: &mut String) {
    let (class, detail) = match d {
        Diagnostic::BrokenTarget { spid } => (
            "broken-reference",
            format!("p:spTgt@spid={spid} does not resolve to a shape on this slide"),
        ),
        Diagnostic::UnsupportedFeature { detail } => ("unsupported-feature", detail.clone()),
        // The IR envelope's diagnostic rows are the class + human-detail
        // vocabulary projection only (see this function's own doc
        // comment); the structured {attr, raw, handling, clamped_to}
        // fields ride the *verify* surface (`xenon_core::verify::
        // map_invalid_value`), not this one -- the envelope's `detail` is
        // a string by published shape, and widening it is a schema event
        // this projection has no mandate for.
        Diagnostic::InvalidValue { detail, .. } => ("invalid-value", detail.clone()),
        Diagnostic::UnparseableClockValue { context, raw } => (
            "invalid-value",
            format!("{context}: unparseable clock value {raw:?}"),
        ),
        Diagnostic::UnresolvedPercentageClockValue { context, raw } => (
            "invalid-value",
            format!(
                "{context}: percentage clock value {raw:?} has no concretely resolved \
                 parent duration to resolve against (AC-REQ-11)"
            ),
        ),
        Diagnostic::InvalidStructure { detail } => ("invalid-structure", detail.clone()),
        Diagnostic::DanglingNodeReference { evt } => (
            "unsupported-feature",
            format!("evt={evt:?}: no usable p:tn@val node reference"),
        ),
        Diagnostic::BrokenMediaReference { rid, name } => (
            "broken-reference",
            format!("media relationship {rid:?} does not resolve to a present part (media_deps still lists {name:?})"),
        ),
    };
    out.push_str("{\"class\":");
    out.push_str(&json_string(class));
    out.push_str(",\"detail\":");
    out.push_str(&json_string(&detail));
    out.push('}');
}

fn push_opt_u32(v: Option<u32>, out: &mut String) {
    match v {
        Some(n) => out.push_str(&n.to_string()),
        None => out.push_str("null"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// spec08.tex's own edge-case table, first row: "Empty `p:timing` ->
    /// IR with no nodes; no diagnostics". The document still exists and
    /// still carries its `ir_version` — an absent timing block is not an
    /// absent answer.
    #[test]
    fn absent_timing_tree_serializes_to_an_empty_but_versioned_document() {
        assert_eq!(
            timeline_ir_json(
                4,
                "/ppt/slides/slide5.xml",
                None,
                None,
                None,
                &[],
                false,
                &[]
            ),
            r#"{"ir_version":"0.1","slide":4,"span_end_ms":null,"nodes":[],"diagnostics":[],"requires_media_runtime":false,"media_deps":[]}"#
        );
    }

    /// Every [`Diagnostic`] variant maps to one of the four class strings
    /// spec08.tex's shared vocabulary names — pinned exactly, because the
    /// class string is the machine-matchable half of the pair.
    #[test]
    fn every_diagnostic_variant_maps_to_a_named_vocabulary_class() {
        let diags = vec![
            Diagnostic::BrokenTarget { spid: 99 },
            Diagnostic::UnsupportedFeature {
                detail: "unmapped timing element p:animClr".to_string(),
            },
            Diagnostic::InvalidValue {
                attr: "p:cTn@dur".to_string(),
                raw: "-1".to_string(),
                handling: xenon_anim::diag::InvalidValueHandling::Clamped,
                clamped_to: Some("0".to_string()),
                detail: "clamped".to_string(),
            },
            Diagnostic::UnparseableClockValue {
                context: "p:cTn@dur".to_string(),
                raw: "3s".to_string(),
            },
            Diagnostic::InvalidStructure {
                detail: "bad".to_string(),
            },
            Diagnostic::DanglingNodeReference {
                evt: "onBegin".to_string(),
            },
            Diagnostic::BrokenMediaReference {
                rid: "rId9".to_string(),
                name: "../media/media9.mp4".to_string(),
            },
        ];
        assert_eq!(
            timeline_ir_json(
                0,
                "/ppt/slides/slide1.xml",
                None,
                None,
                None,
                &[],
                false,
                &diags
            ),
            concat!(
                r#"{"ir_version":"0.1","slide":0,"span_end_ms":null,"nodes":[],"diagnostics":["#,
                r#"{"class":"broken-reference","detail":"p:spTgt@spid=99 does not resolve to a shape on this slide"},"#,
                r#"{"class":"unsupported-feature","detail":"unmapped timing element p:animClr"},"#,
                r#"{"class":"invalid-value","detail":"clamped"},"#,
                r#"{"class":"invalid-value","detail":"p:cTn@dur: unparseable clock value \"3s\""},"#,
                r#"{"class":"invalid-structure","detail":"bad"},"#,
                r#"{"class":"unsupported-feature","detail":"evt=\"onBegin\": no usable p:tn@val node reference"},"#,
                r#"{"class":"broken-reference","detail":"media relationship \"rId9\" does not resolve to a present part (media_deps still lists \"../media/media9.mp4\")"}"#,
                r#"],"requires_media_runtime":false,"media_deps":[]}"#
            )
        );
    }

    /// `media_deps`/`requires_media_runtime` are emitted verbatim, already
    /// sorted by the caller (`xenon_anim::media::collect_media_deps`'s own
    /// contract — this emitter does no ordering work of its own): this
    /// pins the exact key placement (after `diagnostics`) and that
    /// `requires_media_runtime` is a bare JSON boolean, never a quoted
    /// string.
    #[test]
    fn media_deps_and_requires_media_runtime_are_emitted_verbatim_after_diagnostics() {
        let media_deps = vec![
            "/ppt/media/media1.mp4".to_string(),
            "/ppt/media/media2.mp3".to_string(),
        ];
        assert_eq!(
            timeline_ir_json(
                2,
                "/ppt/slides/slide3.xml",
                None,
                None,
                None,
                &media_deps,
                true,
                &[]
            ),
            concat!(
                r#"{"ir_version":"0.1","slide":2,"span_end_ms":null,"nodes":[],"diagnostics":[],"#,
                r#""requires_media_runtime":true,"media_deps":["/ppt/media/media1.mp4","/ppt/media/media2.mp3"]}"#
            )
        );
    }

    /// AC-REQ-11's fourth clause, at the serializer boundary: `push_repeat`
    /// emits `RepeatCount::UntilNextClick` under the exact key name
    /// spec08.tex's own IR schema table gives it (`repeat?{count|
    /// until_next_click}`), in the same one-key-object shape as its
    /// `RepeatCount::Indefinite` sibling right above it in the match.
    #[test]
    fn push_repeat_emits_until_next_click_as_a_one_key_object() {
        let mut out = String::new();
        push_repeat(&RepeatCount::UntilNextClick, &mut out);
        assert_eq!(out, r#"{"until_next_click":true}"#);
    }

    /// Trigger-table row 7 at the serializer boundary: a non-empty
    /// `end_triggers` OR-list crosses in full, in document order, through
    /// the same `push_trigger` mapping the start side uses, and
    /// `end_sync` crosses verbatim (JSON-escaped, proving it really goes
    /// through `json_string` and not a raw paste) — pinned as one exact
    /// string so the fixed key order (`trigger`, `start_triggers`,
    /// `end_triggers`, `end_sync`) is load-bearing, not incidental.
    #[test]
    fn end_conditions_are_emitted_in_document_order_after_start_triggers() {
        let ctn = CommonTimeNode {
            id: Some(5),
            start_triggers: vec![Trigger::Click, Trigger::Auto { delay_ms: 250 }],
            end_triggers: vec![Trigger::NavNext, Trigger::NodeEnd { ctn_id: 8 }],
            end_sync: Some("a\"b".to_string()),
            ..CommonTimeNode::default()
        };
        let mut out = String::new();
        push_common_time_node(&ctn, &mut out);
        assert_eq!(
            out,
            concat!(
                r#","ctn_id":5,"trigger":{"edge":"on_click"},"#,
                r#""start_triggers":[{"edge":"on_click"},{"relation":"after-previous","delay_ms":250}],"#,
                r#""end_triggers":[{"relation":"nav-next"},{"relation":"on-end","from_ctn_id":8}],"#,
                r#""end_sync":"a\"b""#
            )
        );
    }

    /// The absent case, exactly as Appendix E's schema shapes it (its node
    /// object requires only `id`/`kind`; every other key is optional with
    /// no null/empty-sentinel convention anywhere in the schema): a node
    /// with no authored end conditions emits **no** end key at all — not
    /// `"end_triggers":[]`, not `"end_sync":null`. A default
    /// `CommonTimeNode` authored nothing, so the shared-key emitter
    /// contributes zero bytes.
    #[test]
    fn absent_end_conditions_emit_no_keys_at_all() {
        let mut out = String::new();
        push_common_time_node(&CommonTimeNode::default(), &mut out);
        assert_eq!(out, "");

        // And a single-entry list still crosses (the start side's own
        // len > 1 gate does NOT apply here -- there is no schema-slot
        // singular key carrying the one-entry case for ends).
        let one = CommonTimeNode {
            end_triggers: vec![Trigger::Auto { delay_ms: 0 }],
            ..CommonTimeNode::default()
        };
        let mut out_one = String::new();
        push_common_time_node(&one, &mut out_one);
        assert_eq!(
            out_one,
            r#","end_triggers":[{"relation":"after-previous","delay_ms":0}]"#
        );
    }

    fn transition(
        classification: TransitionClassification,
        duration_ms: Option<ClockValue>,
        on_click: bool,
        after_ms: Option<ClockValue>,
    ) -> TransitionInfo {
        TransitionInfo {
            classification,
            duration_ms,
            advance: xenon_anim::transition::Advance { on_click, after_ms },
        }
    }

    /// A transition sits right after `slide`, Appendix E's own property
    /// order, with every key filled and in the schema's order.
    #[test]
    fn a_transition_crosses_after_slide_with_every_key_in_schema_order() {
        let t = transition(
            TransitionClassification::Typed {
                kind: TransitionKind::Push,
                dir: Some("u".to_string()),
            },
            Some(ClockValue::Ms(2000)),
            true,
            Some(ClockValue::Ms(4000)),
        );
        assert_eq!(
            timeline_ir_json(
                1,
                "/ppt/slides/slide2.xml",
                Some(&t),
                None,
                None,
                &[],
                false,
                &[]
            ),
            concat!(
                r#"{"ir_version":"0.1","slide":1,"#,
                r#""transition":{"kind":"push","dir":"u","duration_ms":2000,"advance":{"on_click":true,"after_ms":4000}},"#,
                r#""span_end_ms":null,"nodes":[],"diagnostics":[],"requires_media_runtime":false,"media_deps":[]}"#
            )
        );
    }

    /// The optional keys are omitted when not authored; the required
    /// `duration_ms` is an explicit null, never a number guessed from
    /// `spd`.
    #[test]
    fn an_unauthored_duration_is_null_and_optional_keys_are_omitted() {
        let mut out = String::new();
        push_transition(
            &transition(
                TransitionClassification::Typed {
                    kind: TransitionKind::None,
                    dir: None,
                },
                None,
                false,
                None,
            ),
            &mut out,
        );
        assert_eq!(
            out,
            r#"{"kind":"none","duration_ms":null,"advance":{"on_click":false}}"#
        );
    }

    /// An effect outside the six kinds stays inside the closed enum as an
    /// instant change, marked and explained.
    #[test]
    fn an_opaque_transition_crosses_as_a_marked_cut_with_its_reason() {
        let mut out = String::new();
        push_transition(
            &transition(
                TransitionClassification::Opaque {
                    reason: "unsupported-transition: p:zoom".to_string(),
                },
                Some(ClockValue::Ms(500)),
                true,
                None,
            ),
            &mut out,
        );
        assert_eq!(
            out,
            concat!(
                r#"{"kind":"cut","approx":"opaque_as_cut","reason":"unsupported-transition: p:zoom","#,
                r#""duration_ms":500,"advance":{"on_click":true}}"#
            )
        );
    }

    /// The diagnostics array preserves the compiler's own emission order
    /// (document order), rather than sorting or de-duplicating: two
    /// diagnostics of the *same* class with different details must both
    /// survive, in the order given.
    #[test]
    fn diagnostics_preserve_emission_order_and_are_not_deduplicated() {
        let diags = vec![
            Diagnostic::UnsupportedFeature {
                detail: "second".to_string(),
            },
            Diagnostic::UnsupportedFeature {
                detail: "first".to_string(),
            },
        ];
        let json = timeline_ir_json(
            0,
            "/ppt/slides/slide1.xml",
            None,
            None,
            None,
            &[],
            false,
            &diags,
        );
        let second = json.find("second").expect("both diagnostics present");
        let first = json.find("first").expect("both diagnostics present");
        assert!(
            second < first,
            "emission order must survive verbatim, not be sorted: {json}"
        );
    }
}
