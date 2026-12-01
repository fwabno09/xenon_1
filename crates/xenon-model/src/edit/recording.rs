//! What an edit declares it touched: the node paths its ChangeSet
//! records carry (IO-REQ-22).

use super::z_order::ZOrderMove;
use crate::object_id::ObjectId;

//
// SPEC-03 IO-REQ-22 / SPEC-07 API-REQ-17. `xenon_opc::changeset::ChangeSet`
// is "the model choke point's declaration of what it added, removed,
// renamed, or touched" (that type's own doc comment), and SPEC-03 §5 names
// this crate as its producer ("Consumes: ... ChangeSet from the model
// choke point" — the container layer's line, read from the other side).
// Until this section landed, `ChangeSet` had no producer anywhere in the
// workspace: `xenon_core::container_loss::verify_no_silent_loss` consumed
// one, but every caller hand-built it in a test.
//
// **Which write primitives record, and which do not.** THREE of this
// module's entry points record, deliberately chosen to cover all three
// record shapes IO-REQ-22 names rather than to maximize count:
//
//   * [`set_run_text_and_reserialize_recording`] — one content touch,
//     run-level node path. The op SPEC-07's own frozen transaction set
//     names first (`set_run_text`, App E's `transaction.schema.json`).
//   * [`set_shape_transform_and_reserialize_recording`] — one touch PER
//     APPLIED FIELD, shape-level node paths, so the log distinguishes a
//     move from a rotate from a resize. The frozen set's second op.
//   * [`add_slide_and_reserialize_recording`] — the only entry point in
//     this module that adds parts at all, and therefore the only one that
//     can exercise `PartAdded`/`RelAdded`/`ContentTypeChanged`. Its
//     records are genuinely computed at mutation time (the minted slide
//     number, `p:sldId@id`, and `r:id` are none of them knowable from the
//     call's arguments — it takes only `pptx_bytes`).
//
// Nineteen more joined them as DM-REQ-17's op set grew past its original three
// (see `xenon_core::transaction::OP_SET_VERSION` for that growth and the
// rule it follows):
//
//   * [`add_shape_and_reserialize_recording`] — one content touch naming
//     the newly minted `ObjectId`, which is also the value the call
//     returns, so an audit reader can join the record to the id a caller
//     went on to target.
//   * [`delete_shape_and_reserialize_recording`] — one content touch
//     naming the shape that is no longer there.
//   * [`set_run_style_and_reserialize_recording`] — one touch PER APPLIED
//     FIELD, run-level node paths, so a bolding is distinguishable from a
//     recolouring in an audit trail (the same reasoning
//     `set_shape_transform`'s five-field split already follows).
//   * [`set_paragraph_alignment_and_reserialize_recording`] — one touch on
//     `a:pPr@algn`, recorded in BOTH directions: removing the attribute to
//     restore inheritance is a real change, not an absence of one.
//   * [`set_shape_fill_and_reserialize_recording`] — one touch on the
//     `p:spPr` fill slot, for a solid fill and for an explicit `a:noFill`
//     alike.
//   * [`reorder_shape_z_order_and_reserialize_recording`] — one touch
//     naming the shape and the direction requested. Deliberately recorded
//     even when the move is a documented no-op; that function's own doc
//     comment explains why over-declaring is the safe side here.
//   * [`duplicate_shape_and_reserialize_recording`] — one content touch
//     naming the created id, PLUS (when the copy needed its own image
//     relationship) a second content touch on the `.rels` part and a
//     `RelAdded` structural record. The only reachable op whose log shape
//     depends on what it was pointed at, which is what makes it evidence.
//
//   * [`set_shape_line_and_reserialize_recording`] — one touch per applied
//     field (colour, width), the same split the run-style op makes.
//   * [`insert_paragraph_and_reserialize_recording`] /
//     [`delete_paragraph_and_reserialize_recording`] /
//     [`insert_run_and_reserialize_recording`] /
//     [`delete_run_and_reserialize_recording`] — one touch each, naming the
//     index acted at and marking it `+` or `-`.
//   * [`set_run_hyperlink_and_reserialize_recording`] — the richest log in
//     this module, and the ONLY producer of `RelRemoved` anywhere: setting,
//     replacing and clearing a link each declare a different combination of
//     touches and structural records (that function's own doc comment has
//     the four-case table).
//
//   * [`set_paragraph_bullet_and_reserialize_recording`],
//     [`set_slide_background_and_reserialize_recording`] and
//     [`set_shape_shadow_and_reserialize_recording`] — one touch each, for
//     every variant including the explicit "none" forms, which write an
//     override rather than removing a slot. The background's record is the
//     only one here naming no shape: a background belongs to the slide.
//   * [`group_shapes_and_reserialize_recording`] /
//     [`ungroup_shapes_and_reserialize_recording`] — one touch naming the
//     group created or dissolved, and none for its members, which are
//     re-parented rather than edited.
//   * [`add_title_and_reserialize_recording`] — one touch naming the title
//     created, the same record `add_shape` makes.
//
// Of these, `duplicate_shape` and `set_run_hyperlink` are the two that can
// record a `StructureChange`: every other rewrites one existing part and
// adds or removes no package member, so the package-level vocabulary would
// be an overclaim (each function's own doc comment carries the reasoning).
// `add_slide_and_reserialize_recording` records structure too, and is
// listed above.
//
// Every OTHER entry point in this module (the run-color convenience
// wrapper) does NOT record: calling them still returns correct bytes and no
// `ChangeSet` at all. That is a stated scope limit, not an oversight — a
// caller must not read "no records" as "nothing changed" for those paths.
// `Engine`'s own mutation surface (`xenon_core::engine`) therefore exposes
// only the recording primitives, so nothing reachable through it can
// produce undeclared bytes.
//
// **Shape of the split.** Each recording primitive holds the real
// implementation and returns `(bytes, ChangeSet)`; the long-standing
// byte-only entry point of the same name delegates to it and drops the
// log. That direction matters: the log is built from facts observed
// DURING the mutation, at the point they are resolved, so it cannot drift
// from what the bytes actually did the way an after-the-fact reconstructor
// built from the call's arguments could. The `ChangeSet` is returned only
// on `Ok`, so a mutation that fails part-way never hands a caller a
// partial declaration (see `ChangeSet::append`'s own doc comment for how
// the session layer relies on that).

/// The `node_path` an IO-REQ-22 touch carries for a run-level content edit
/// — the same `(shape_id, paragraph_index, run_index)` identity space
/// [`find_run_mut`](super::locate::find_run_mut) resolves, rendered as a `/`-joined breadcrumb in
/// `xenon_opc::changeset`'s own prefix-free example style (that module's
/// doc comment shows `p[0]/r[0]/t`).
///
/// The shape segment names the shape by its [`ObjectId`] hex rather than
/// by an element tag, because `find_shape_mut` resolves `p:sp` and
/// `p:cxnSp` alike (and at any `p:grpSp` nesting depth) — writing `p:sp`
/// here would be a lie for a connector, and writing the group ancestry
/// would require a second tree walk this function deliberately does not do.
///
/// **Deliberately NOT `crate::loss`'s `tag#k` breadcrumb.** That module's
/// scheme (`p:sp#0/p:txBody#0/a:p#1/...`) is resolved by walking the raw
/// tree, and its resolver is private to that module; this one is derived
/// from the already-resolved edit identity with no extra walk. The two are
/// not interchangeable and no code compares them: `xenon_opc::package_loss`
/// matches coverage on the touch's `part` ONLY and never reads
/// `node_path`, which is an audit/report locator here. Stated plainly so a
/// future reader does not assume the two path vocabularies must agree.
pub(super) fn run_text_node_path(
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
) -> String {
    format!(
        "shape({})/txBody/p[{paragraph_index}]/r[{run_index}]/t",
        shape_id.to_hex()
    )
}

/// The `node_path` for one shape-transform field's touch — `leaf` is the
/// `a:xfrm`-relative tail (`off`, `ext`, `@rot`, `@flipH`, `@flipV`), so a
/// child-element touch reads `.../xfrm/off` and an attribute touch reads
/// `.../xfrm@rot`. Same shape-identity segment and same "not `crate::loss`'s
/// scheme" caveat as [`run_text_node_path`]'s own doc comment.
pub(super) fn shape_xfrm_node_path(shape_id: ObjectId, leaf: &str) -> String {
    format!("shape({})/spPr/xfrm{leaf}", shape_id.to_hex())
}

/// The `node_path` for a shape-lifecycle touch. `verb` is `"+"` for a
/// creation and `"-"` for a removal, so an audit line says which of the
/// two happened to the named node rather than leaving a reader to infer it
/// from surrounding context that an audit log does not carry.
///
/// Same shape-identity segment and same "not `crate::loss`'s `tag#k`
/// scheme" caveat as [`run_text_node_path`]'s own doc comment: nothing
/// compares the two vocabularies, and `xenon_opc::package_loss` reads only
/// the touch's `part`.
fn shape_lifecycle_node_path(prefix: &str, shape_id: ObjectId, verb: &str) -> String {
    format!("{prefix}shape({}){verb}", shape_id.to_hex())
}

/// The `node_path` for one run-style field's touch. `leaf` is the
/// `a:rPr`-relative tail (`@b`, `@i`, `@u`, `@sz`, `/solidFill`), so an
/// attribute touch reads `.../rPr@b` and a child-element touch reads
/// `.../rPr/solidFill`.
///
/// **One touch per APPLIED field**, matching
/// [`set_shape_transform_and_reserialize_recording`](super::transform::set_shape_transform_and_reserialize_recording)'s own precedent
/// exactly and for the same reason: a caller that bolded a run and a
/// caller that recoloured it both rewrote one part, and a single
/// whole-part touch could not tell those two apart in an audit trail.
/// `crate::loss::EditOpKind` already splits the same fields for the
/// identical reason.
pub(super) fn run_style_node_path(
    shape_id: ObjectId,
    paragraph: u32,
    run: u32,
    leaf: &str,
) -> String {
    format!(
        "shape({})/txBody/p[{paragraph}]/r[{run}]/rPr{leaf}",
        shape_id.to_hex()
    )
}

/// The `node_path` for a paragraph-property touch — `a:pPr@algn`, or the
/// same path when the attribute is being REMOVED (an `align` of `None`,
/// which restores inheritance rather than writing a value).
pub(super) fn paragraph_props_node_path(shape_id: ObjectId, paragraph: u32, leaf: &str) -> String {
    format!(
        "shape({})/txBody/p[{paragraph}]/pPr{leaf}",
        shape_id.to_hex()
    )
}

/// The `node_path` for a `p:spPr`-level shape-appearance touch (`/fill`).
pub(super) fn shape_pr_node_path(shape_id: ObjectId, leaf: &str) -> String {
    format!("shape({})/spPr{leaf}", shape_id.to_hex())
}

/// The `node_path` for a z-order move: the shape's position among its own
/// parent's children changed, so the record names the shape and the
/// direction it was asked to move.
///
/// **The direction, not the resulting index.** `ZOrderMove::Forward` on a
/// shape already last is a documented no-op, and reporting a computed
/// index would mean either recomputing the tree walk here or reporting a
/// position that may not have changed. The request is what this op is;
/// the resulting order is readable from the document itself.
pub(super) fn z_order_node_path(shape_id: ObjectId, direction: ZOrderMove) -> String {
    let word = match direction {
        ZOrderMove::Forward => "forward",
        ZOrderMove::Backward => "backward",
        ZOrderMove::ToFront => "front",
        ZOrderMove::ToBack => "back",
    };
    format!("shape({})@z:{word}", shape_id.to_hex())
}

/// The `node_path` for a paragraph-lifecycle touch inside one shape's
/// text body. `verb` is `"+"` for an insertion and `"-"` for a removal,
/// matching [`shape_lifecycle_node_path`]'s own convention so one reader
/// learns one vocabulary.
pub(super) fn paragraph_lifecycle_node_path(shape_id: ObjectId, index: u32, verb: &str) -> String {
    format!("shape({})/txBody/p[{index}]{verb}", shape_id.to_hex())
}

/// The `node_path` for a run-lifecycle touch inside one paragraph.
pub(super) fn run_lifecycle_node_path(
    shape_id: ObjectId,
    paragraph: u32,
    run: u32,
    verb: &str,
) -> String {
    format!(
        "shape({})/txBody/p[{paragraph}]/r[{run}]{verb}",
        shape_id.to_hex()
    )
}

/// The `node_path` for a slide-level property touch (`p:cSld/p:bg`). A
/// slide background belongs to the slide, not to any shape on it, so this
/// path has no `shape(...)` segment at all.
pub(super) fn slide_node_path(leaf: &str) -> String {
    format!("cSld{leaf}")
}

pub(super) fn added_shape_node_path(shape_id: ObjectId) -> String {
    shape_lifecycle_node_path("spTree/", shape_id, "+")
}

pub(super) fn deleted_shape_node_path(shape_id: ObjectId) -> String {
    // No `spTree/` prefix, unlike the added path: `delete_shape_and_
    // reserialize` reaches any `p:grpSp` nesting depth, so asserting a
    // top-level position here would be wrong for exactly the targets that
    // op reaches and the append-only one does not.
    shape_lifecycle_node_path("", shape_id, "-")
}

/// One `a:bodyPr` attribute's ChangeSet node path, the body-properties
/// counterpart of [`paragraph_props_node_path`] one level over.
pub(super) fn body_props_node_path(shape_id: ObjectId, leaf: &str) -> String {
    format!("/sp[{}]/txBody/bodyPr{leaf}", shape_id.to_hex())
}
