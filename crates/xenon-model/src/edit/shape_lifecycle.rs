//! Adding a shape to a slide and taking one away.

use super::error::EditError;
use super::package::reassemble_with_edited_part;
use super::recording::{added_shape_node_path, deleted_shape_node_path};
use super::run_text::contains_illegal_xml_char;
use crate::emit::{
    emit_part_with_appended_shape, emit_part_with_deleted_shape, shape_or_subtree_contains,
    synthesize_new_connector_xml, synthesize_new_shape_xml,
};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use crate::tree::ShapeNode;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// Which insertable shape kind [`add_shape_and_reserialize`] should
/// synthesize.
///
/// **`Line` is not "one more preset".** A line is ECMA `p:cxnSp`
/// (`CT_Connector`), a structurally different element from `p:sp`
/// (`CT_Shape`): no `p:txBody`, a different non-visual-properties
/// wrapper. It is a variant here because inserting one is the same
/// request from a caller's side -- a kind, a place, a size -- but it is
/// written by its own synthesizer
/// ([`crate::emit::synthesize_new_connector_xml`]) and never passes
/// through the `p:sp` one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewShapeKind {
    /// `p:cNvSpPr@txBox="1"` + `a:prstGeom@prst="rect"` — ECMA's own
    /// convention for a dedicated text box (a rectangle whose non-visual
    /// properties explicitly flag it as text-first), the same shape every
    /// PowerPoint-authored text box already uses.
    TextBox,
    /// `a:prstGeom@prst="rect"`, no `txBox` flag — a plain rectangle
    /// autoshape. May still carry text (`NewShapeSpec::text` applies to
    /// all three kinds identically), exactly like any real autoshape can,
    /// but is not flagged as a dedicated text box.
    Rectangle,
    /// `a:prstGeom@prst="ellipse"`, no `txBox` flag.
    Ellipse,
    /// A straight line: `p:cxnSp` with `a:prstGeom@prst="line"` and a
    /// plain pen, drawn from the box's top-left corner to its bottom-right
    /// one. Carries no text ([`NewShapeSpec::text`] is not written for
    /// it -- the transaction grammar refuses the combination before it
    /// can get here). Either extent may be zero, which is how a perfectly
    /// horizontal or vertical line is authored.
    Line,
}

/// One new shape's full creation request for [`add_shape_and_reserialize`]
/// — the "what to create" counterpart of [`RunStyleEdit`](super::run_style::RunStyleEdit)/
/// [`ShapeTransformEdit`](super::transform::ShapeTransformEdit)'s own "what to change" shape, one step further
/// removed: those two structs describe a DELTA against a run/shape that
/// already exists, so an all-`None` value is a meaningful ("touch
/// nothing") starting point worth its own [`EditError::NoStyleChangeRequested`]/
/// [`EditError::NoTransformChangeRequested`] guard. This struct has no
/// prior state to describe a delta against at all — every field here is
/// the new shape's own STARTING value, not an `Option`-shaped "touch this
/// or leave it alone" signal — so there is nothing to "leave alone", no
/// all-empty state, and (deliberately) no `is_empty`/`NoChangeRequested`-
/// style guard to match: calling [`add_shape_and_reserialize`] at all is
/// itself the requested change, never a possible no-op. `off`/`ext` are
/// plain required tuples rather than `Option<(i64, i64)>` for the same
/// reason — a freshly-created shape needs SOME position/size to be
/// meaningful; there is no pre-existing `a:xfrm` a partial value could
/// inherit the rest from.
#[derive(Debug, Clone)]
pub struct NewShapeSpec {
    /// Which of the three v1 shape kinds to synthesize.
    pub kind: NewShapeKind,
    /// `a:off@x,y` in EMU — required (see this struct's own doc comment).
    /// Signed, never rejected: [`crate::tree::Xfrm::set_off`]'s own doc
    /// comment already establishes why a shape may legitimately be
    /// authored partially off-slide.
    pub off: (i64, i64),
    /// `a:ext@cx,cy` in EMU — required. Rejected with
    /// [`EditError::InvalidShapeExtent`] when either component is
    /// negative (ECMA `a:ext`'s own `ST_PositiveCoordinate`,
    /// non-negative by the format's own schema —
    /// [`crate::tree::Xfrm::set_ext`]'s own doc comment cites this in
    /// full).
    pub ext: (i64, i64),
    /// Optional initial text: at most one paragraph, at most one plain
    /// run, no bold/italic/color/size choice in v1 (this struct's own
    /// "Scope" note; [`add_shape_and_reserialize`]'s own doc comment
    /// gives the fuller reasoning). `None` omits `p:txBody` entirely
    /// (ECMA marks it optional on `CT_Shape`); `Some("")` is a legal,
    /// deliberately-empty run, not a special case (mirrors
    /// [`crate::tree::Run::text`]'s own "`""` is a legal empty run"
    /// posture). Rejected with [`EditError::InvalidShapeText`] when it
    /// contains an XML-1.0-illegal C0 control character
    /// ([`contains_illegal_xml_char`], the identical guard
    /// [`EditError::InvalidRunText`] already establishes).
    pub text: Option<String>,
    /// Optional cosmetic `p:cNvPr@name`. `None` defaults to
    /// [`default_shape_name`]'s own PowerPoint-style auto-name
    /// (`"TextBox {id}"`/`"Rectangle {id}"`/`"Oval {id}"`); `Some(s)` uses
    /// `s` verbatim, even when `s` is `""` (`p:cNvPr@name=""` is legal —
    /// [`crate::tree::Shape::name`]'s own doc comment: `""` allowed, not
    /// identity). Rejected with [`EditError::InvalidShapeName`] under the
    /// same illegal-control-character guard as `text`.
    pub name: Option<String>,
}

/// Recursively finds the maximum `p:cNvPr@id` across every [`ShapeNode`]
/// in `shapes` — INCLUDING inside nested [`ShapeNode::Group`] children at
/// any depth (ECMA `p:cNvPr@id` is unique across the WHOLE slide, not
/// merely among top-level shapes — a group's own [`crate::tree::GroupShape::cnvpr_id`]
/// and every one of its [`crate::tree::GroupShape::children`]'s own ids
/// all share the one id-numbering space with every top-level sibling) —
/// and mints one strictly greater than every id found, the "pick
/// strictly-greater-than-every-existing-id, not just count + 1" contract
/// [`add_shape_and_reserialize`]'s own doc comment promises (a real deck
/// may have non-contiguous/gappy ids after shape deletions; `count + 1`
/// would risk colliding with a surviving higher id).
///
/// When `shapes` is empty (a rare but real case — e.g. a title-only
/// layout with no `p:sp` yet, `corpus/00_smoke/minimal.pptx` and
/// `corpus/00_smoke/three-slides.pptx` both being genuine, currently-
/// tracked examples), this mints `2`, never `1` — checked directly
/// against this repo's own `corpus/00_smoke/*.pptx` fixtures before
/// writing this function (every one of `ascii-text.pptx`/`minimal.pptx`/
/// `one-title.pptx`/`three-slides.pptx` authors `<p:cNvPr id="1" .../>` on
/// the tree ROOT's own `p:nvGrpSpPr`, with every real shape numbered `2`
/// upward), not assumed. That root id is **not** itself visible to this
/// function — `p:nvGrpSpPr`/`p:grpSpPr` stay in [`ShapeTree::unknown`](crate::tree::ShapeTree::unknown)
/// wholesale, outside this crate's own P0 typed subset
/// ([`ShapeTree`](crate::tree::ShapeTree)'s own doc comment) — so this `2` fallback is a fixed,
/// convention-based floor this function cannot actually derive from the
/// typed model alone, stated honestly rather than silently assumed to be
/// safe.
pub(super) fn mint_next_cnvpr_id(shapes: &[ShapeNode]) -> u32 {
    fn max_cnvpr_id(shapes: &[ShapeNode], acc: &mut Option<u32>) {
        for node in shapes {
            let this_id = match node {
                ShapeNode::Shape(s) | ShapeNode::Connector(s) => s.cnvpr_id,
                ShapeNode::Picture(p) => p.cnvpr_id,
                ShapeNode::GraphicFrame(gf) => gf.cnvpr_id,
                ShapeNode::Group(g) => {
                    max_cnvpr_id(&g.children, acc);
                    g.cnvpr_id
                }
            };
            *acc = Some(acc.map_or(this_id, |m| m.max(this_id)));
        }
    }
    let mut max_id: Option<u32> = None;
    max_cnvpr_id(shapes, &mut max_id);
    // saturating_add: REL-REQ-5 total-not-panicking posture (debug builds
    // panic on overflow) against an already-absurd u32::MAX-shapes input
    // no real deck could ever reach.
    max_id.map_or(2, |m| m.saturating_add(1))
}

/// `p:cNvPr@name`'s PowerPoint-style auto-name for a freshly-minted shape
/// with no caller-supplied [`NewShapeSpec::name`] — `"TextBox {id}"`/
/// `"Rectangle {id}"`/`"Oval {id}"`, mirroring PowerPoint's own real
/// auto-naming convention for these three shape kinds (`"Oval"`, not
/// `"Ellipse"`, is PowerPoint's own actual name for `prstGeom
/// prst="ellipse"` — a deliberate, verified naming choice, not a typo).
fn default_shape_name(kind: NewShapeKind, cnvpr_id: u32) -> String {
    match kind {
        NewShapeKind::TextBox => format!("TextBox {cnvpr_id}"),
        NewShapeKind::Rectangle => format!("Rectangle {cnvpr_id}"),
        NewShapeKind::Ellipse => format!("Oval {cnvpr_id}"),
        // PowerPoint's own name for a line drawn with its Line tool.
        NewShapeKind::Line => format!("Straight Connector {cnvpr_id}"),
    }
}

/// **First-slice CREATE primitive** — the shape-insertion counterpart of
/// every other entry point in this module, all of which only ever MUTATE
/// something that already exists (this module's own opening sentence).
/// See this module's own doc comment for how this fits the larger
/// three-stage plan (bare shape insertion here; a title-placeholder
/// convenience and a whole-new-slide primitive are later, separate
/// slices, not attempted by this one).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same [`read_inventory`]/[`read_member_bytes`]/
/// [`RawTree::parse`]/[`lift_part`] pipeline shape every other entry point
/// in this module already uses), mints a fresh `p:cNvPr@id` strictly
/// greater than every `cNvPr@id` already present anywhere in the part's
/// shape tree ([`mint_next_cnvpr_id`] — at any `p:grpSp` nesting depth,
/// not just top-level), hand-synthesizes a brand-new `<p:sp>` element from
/// `spec` and that minted id
/// ([`crate::emit::synthesize_new_shape_xml`] — genuinely new bytes with
/// no prior source span to slice, unlike every other write path in this
/// crate), and appends it as the part's shape tree's own new LAST
/// top-level child ([`crate::emit::emit_part_with_appended_shape`] — an
/// unconditional append needing no "find the target" step at all, so
/// unlike [`emit_edited_part`](crate::emit::emit_edited_part) this path is INFALLIBLE once the part
/// itself is confirmed shape-bearing; see that function's own doc
/// comment). The whole package is reassembled exactly the same way every
/// other entry point in this module does
/// ([`reassemble_with_edited_part`]).
///
/// Returns the newly-created shape's own [`ObjectId`]
/// (`ObjectId::derive_shape(part_name, minted_id)`) ALONGSIDE the new
/// package bytes — the one entry point in this module that must, since
/// (unlike every mutate-something-existing sibling, whose caller already
/// supplies the `shape_id` it targets) the caller has no way to name the
/// thing it just asked this function to create; the returned id is what a
/// follow-up [`set_run_text_and_reserialize`](super::run_text::set_run_text_and_reserialize)/
/// [`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize)/[`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize)
/// call would target next — this is the concrete proof (exercised by this
/// module's own test suite) that the new shape is a genuinely
/// first-class, addressable member of the model, not merely bytes that
/// happen to parse.
///
/// `spec.ext`/`spec.text`/`spec.name` are each validated — see
/// [`EditError::InvalidShapeExtent`]/[`EditError::InvalidShapeText`]/
/// [`EditError::InvalidShapeName`]'s own doc comments — entirely before
/// `pptx_bytes` is even opened, the same earliest-possible "reject before
/// writing anything" point [`set_run_text_and_reserialize`](super::run_text::set_run_text_and_reserialize)'s own doc
/// comment already establishes as this module's standing discipline.
/// `spec.off` is never rejected, the same "may legitimately be authored
/// partially off-slide" reason [`crate::tree::Xfrm::set_off`]'s own doc
/// comment already gives.
///
/// # Scope, precisely (v1 boundaries — stated plainly, not silently
/// dropped, matching every other module in this crate's own "narrower
/// than the full addressable surface" posture)
///
/// - **Three shape kinds only** ([`NewShapeKind`]): `TextBox`/`Rectangle`/
///   `Ellipse`. A **line** is deliberately NOT a fourth kind — see
///   [`NewShapeKind`]'s own doc comment: ECMA models a line as `p:cxnSp`
///   (`CT_Connector`), a structurally different element from `p:sp`
///   (`CT_Shape`) entirely, not a `prstGeom` variant of the same element.
///   Connector-shape insertion is a real, separate feature for a later
///   slice.
/// - **Top-level insertion only.** The new shape always becomes a new
///   DIRECT child of the named part's own `p:spTree` — never inserted
///   into an existing `p:grpSp` group's own `children`. A caller wanting
///   a shape inside a group has no primitive for that yet in this crate.
/// - **Position and size are both required, both in EMU**
///   ([`NewShapeSpec::off`]/[`NewShapeSpec::ext`]) — see that struct's own
///   doc comment for why there is no partial/`Option` form here the way
///   [`ShapeTransformEdit`](super::transform::ShapeTransformEdit) has for an EDIT.
/// - **At most one paragraph, one run, of plain text**
///   ([`NewShapeSpec::text`]) — no bold/italic/underline/color/size
///   choice for that initial text in v1; a caller wanting styled initial
///   text calls [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize) against the returned
///   `ObjectId` afterward (`paragraph_index: 0, run_index: 0`), layering
///   that primitive on top exactly as composably as this whole module's
///   own doc comment already promises for every other combination.
/// - **No fill or line color/width.** The synthesized `p:spPr` carries
///   only `a:xfrm`/`a:prstGeom` — no `a:solidFill`/`a:ln`/`p:style` at
///   all. How any given downstream consumer paints an un-filled, unstyled
///   shape is that consumer's own concern, entirely outside this crate's
///   own layering (SPEC-02: `xenon-model` sits below `xenon-layout`/
///   `xenon-raster` and knows nothing about how either paints).
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::InvalidShapeExtent`]/
/// [`EditError::InvalidShapeText`]/[`EditError::InvalidShapeName`] for the
/// three pre-flight checks above. There is no `ShapeNotFound`-shaped
/// error here at all — this function never looks for a PRE-EXISTING
/// shape, so that whole class of failure cannot occur.
pub fn add_shape_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    spec: NewShapeSpec,
) -> Result<(Vec<u8>, ObjectId), EditError> {
    if spec.ext.0 < 0 || spec.ext.1 < 0 {
        return Err(EditError::InvalidShapeExtent {
            cx: spec.ext.0,
            cy: spec.ext.1,
        });
    }
    if spec.text.as_deref().is_some_and(contains_illegal_xml_char) {
        return Err(EditError::InvalidShapeText);
    }
    if spec.name.as_deref().is_some_and(contains_illegal_xml_char) {
        return Err(EditError::InvalidShapeName);
    }

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let minted_id = mint_next_cnvpr_id(&lifted.tree.shapes);
    let name = spec
        .name
        .clone()
        .unwrap_or_else(|| default_shape_name(spec.kind, minted_id));
    let is_text_box = matches!(spec.kind, NewShapeKind::TextBox);
    let new_shape_bytes = match spec.kind {
        // A different element altogether, with no text body to give.
        NewShapeKind::Line => synthesize_new_connector_xml(minted_id, &name, spec.off, spec.ext),
        NewShapeKind::TextBox | NewShapeKind::Rectangle | NewShapeKind::Ellipse => {
            let prst = if matches!(spec.kind, NewShapeKind::Ellipse) {
                "ellipse"
            } else {
                "rect"
            };
            synthesize_new_shape_xml(
                minted_id,
                &name,
                is_text_box,
                prst,
                spec.off,
                spec.ext,
                spec.text.as_deref(),
            )
        }
    };

    let new_part_bytes = emit_part_with_appended_shape(&tree, &lifted, new_shape_bytes);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    Ok((final_bytes, ObjectId::derive_shape(part_name, minted_id)))
}

/// [`add_shape_and_reserialize`] plus the IO-REQ-22 [`ChangeSet`]
/// declaring what it wrote — see this module's "ChangeSet recording
/// (IO-REQ-22)" section for the full scope statement.
///
/// **One content touch on the part, naming the shape that now exists.**
/// Not a [`StructureChange`]: `StructureChange`'s vocabulary is *package
/// parts* (added/removed/renamed members, rels, content types), and this
/// op adds no member — it rewrites one existing part's bytes so that the
/// part's own `p:spTree` has one more child. `ChangeSet::record_part_added`
/// here would claim a package-level addition that did not happen, which is
/// exactly the kind of overclaim the coverage checks in
/// `xenon_opc::package_loss` would then be validating against a fiction.
/// A content touch is the true record, and it is the one
/// `covers_part_content_change` needs for
/// `xenon_core::container_loss::verify_no_silent_loss` to accept the
/// rewritten member.
///
/// The touch's `node_path` names the **newly minted** [`ObjectId`] — the
/// same value this function returns, and therefore the same value a
/// follow-up edit would target. An audit reader can join the two without
/// a second lookup. `spTree/` prefixes it because
/// [`add_shape_and_reserialize`]'s own scope is top-level insertion only:
/// the path would be a lie the moment a later slice learns to insert into
/// a `p:grpSp`, and it should fail to compile-review at that point rather
/// than quietly mislead.
///
/// # Errors
/// Identical to [`add_shape_and_reserialize`]'s own — this is that
/// function's body — plus [`EditError::ChangeSet`] if recording the single
/// touch breaches [`xenon_opc::changeset::MAX_CHANGESET_RECORDS`], which
/// one record against a fresh log cannot.
pub fn add_shape_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    spec: NewShapeSpec,
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
    let (final_bytes, new_id) = add_shape_and_reserialize(pptx_bytes, part_name, spec)?;
    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(added_shape_node_path(new_id)))?;
    Ok((final_bytes, new_id, changeset))
}

/// **Shape-lifecycle primitive** — see this module's own doc comment for
/// how this fits alongside [`duplicate_shape_and_reserialize`](super::shape_copy::duplicate_shape_and_reserialize) and the
/// rest of this module's own entry points.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same [`read_inventory`]/[`read_member_bytes`]/
/// [`RawTree::parse`]/[`lift_part`] pipeline shape every other entry
/// point in this module already uses), confirms `shape_id` resolves
/// somewhere in the part's shape tree — `p:spTree` directly, or nested
/// inside a `p:grpSp` at any depth — via
/// [`crate::emit::shape_or_subtree_contains`] (the exact same containment
/// predicate [`crate::emit::emit_part_with_deleted_shape`] itself uses to
/// decide where to recurse, so the locate step and the splice can never
/// disagree about what "found" means), then re-emits the whole part with
/// that one node OMITTED from its parent's children
/// ([`crate::emit::emit_part_with_deleted_shape`] — every sibling, and
/// every ancestor not on the path to the target, reproduced byte-for-byte
/// from the original), and reassembles the whole package
/// ([`reassemble_with_edited_part`] — identical reassembly discipline to
/// every other entry point in this module).
///
/// Unlike every MUTATE-in-place entry point above this one, this function
/// never mutates [`crate::tree::LiftedPart`] in memory at all — there is
/// no field to change, only a node to leave out — so `lifted` stays an
/// immutable binding here.
///
/// # Scope, precisely (v1 boundaries — stated plainly, matching every
/// other module in this crate's own "narrower than the full addressable
/// surface" posture)
///
/// - **Every [`crate::tree::ShapeNode`] variant is a valid target**:
///   `p:sp`/`p:cxnSp`/`p:pic`/`p:grpSp`/`p:graphicFrame` alike — unlike
///   every MUTATE-in-place entry point in this module (`p:sp`/`p:cxnSp`
///   only), deletion needs no typed field to reach inside the target at
///   all, so every kind this crate's own model can name at all is
///   deletable.
/// - **Any nesting depth inside zero or more `p:grpSp` ancestors** — the
///   same reach `find_shape_mut`'s own doc comment already establishes
///   for the mutate-in-place paths, extended here to every `ShapeNode`
///   variant (not just `Shape`/`Connector`).
/// - **An emptied ancestor group is left in place, never itself
///   removed.** When the target is the ONLY child of an otherwise-now-
///   empty `p:grpSp`, the result is that (now childless) group, still
///   present in the tree — this function never recursively deletes an
///   ancestor group merely because deleting its one child left it with
///   none. A caller wanting that cleanup applies a second, separate
///   `delete_shape_and_reserialize` call against the now-empty group's
///   own id.
/// - **No "cascading reference" cleanup.** If some OTHER part's content
///   referenced this shape (e.g. an animation timing entry naming its
///   `cNvPr@id`, out of this crate's P0 typed subset entirely), this
///   function does not find or fix that reference — it only ever touches
///   `part_name`'s own `p:spTree`, the same single-part scope every other
///   entry point in this module already has.
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve anywhere in the part's shape tree under
/// this function's own (broader-than-usual) target-kind rules above —
/// see that variant's own doc comment. [`EditError::Internal`] only on a
/// detected mismatch between this function's own locate step and
/// [`crate::emit::emit_part_with_deleted_shape`]'s own independent
/// re-walk, never expected to fire in practice.
pub fn delete_shape_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Result<Vec<u8>, EditError> {
    delete_shape_and_reserialize_recording(pptx_bytes, part_name, shape_id)
        .map(|(bytes, _changeset)| bytes)
}

/// [`delete_shape_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it removed — see
/// this module's "ChangeSet recording (IO-REQ-22)" section for the full
/// scope statement.
///
/// **One content touch, for the same reason
/// [`add_shape_and_reserialize_recording`] records one**: no package
/// member is added, removed, or renamed here; one existing part's bytes
/// are rewritten with one fewer `p:spTree` descendant.
/// `ChangeSet::record_part_removed` would claim the *part* was deleted,
/// which would be a considerably worse overclaim than the add side's.
///
/// The touch's `node_path` names the shape that is **no longer there**,
/// marked `-`. That is the only moment that identity can be recorded: once
/// the bytes are written, nothing in the document can be asked about it
/// again, so a log that omitted it would leave a deletion indistinguishable
/// from an unexplained shrink in the part.
///
/// # Errors
/// Identical to [`delete_shape_and_reserialize`]'s own — this is that
/// function's body — plus [`EditError::ChangeSet`] if recording the single
/// touch breaches [`xenon_opc::changeset::MAX_CHANGESET_RECORDS`], which
/// one record against a fresh log cannot.
pub fn delete_shape_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let found = lifted
        .tree
        .shapes
        .iter()
        .any(|node| shape_or_subtree_contains(node, shape_id));
    if !found {
        return Err(EditError::ShapeNotFound { shape_id });
    }

    let new_part_bytes =
        emit_part_with_deleted_shape(&tree, &lifted, shape_id).ok_or_else(|| {
            EditError::Internal {
                detail: format!(
                    "{part_name}: shape identity resolved during locate but not during re-emit"
                ),
            }
        })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    // Recorded only after the reassembly succeeded, so a failed write can
    // never hand a caller a log declaring a deletion that did not land --
    // the same "returned only on Ok" discipline every other recording
    // primitive in this module follows.
    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(deleted_shape_node_path(shape_id)))?;
    Ok((final_bytes, changeset))
}
