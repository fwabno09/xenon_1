//! The title-placeholder path: giving a slide a title.

use super::error::EditError;
use super::package::reassemble_with_edited_part;
use super::recording::added_shape_node_path;
use super::run_text::contains_illegal_xml_char;
use super::shape_lifecycle::mint_next_cnvpr_id;
use crate::emit::{
    emit_part_with_appended_shape, emit_part_with_replaced_top_level_shape,
    emit_shape_with_replaced_txbody, synthesize_new_title_placeholder_xml,
    synthesize_new_txbody_xml,
};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use crate::rels;
use crate::tree::ShapeNode;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits, PartInventory};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// OPC convention (ECMA-376 Part 2 / ISO-29500-2, "Relationships Markup"):
/// a part's own relationships live at `{part's own directory}/_rels/
/// {part's own file name}.rels` -- e.g. `/ppt/slides/slide1.xml` ->
/// `/ppt/slides/_rels/slide1.xml.rels`. No existing helper in this crate
/// computes this FORWARD direction (owner name -> rels-part name);
/// `xenon_model::package`'s own private `rels_owner` goes the opposite way
/// (rels-part name -> owner) and is not `pub(crate)` besides -- confirmed
/// by reading it before writing this, not assumed reusable.
pub(super) fn rels_part_name(part_name: &str) -> String {
    match part_name.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part_name}.rels"),
    }
}

/// Relationship-type URI leaf [`resolve_slide_layout_part_name`] matches
/// on -- both the Transitional and Strict URI bases share this leaf
/// segment (ISO/IEC-29500 Strict changes only the host+path prefix, never
/// the leaf name -- the identical fact [`rels::OFFICE_DOCUMENT_TYPE`]/
/// [`rels::OFFICE_DOCUMENT_TYPE_STRICT`]'s own doc comments already state
/// for the officeDocument relationship). A suffix match rather than two
/// full URI constants for the same reason `xenon_core::render`'s own
/// `SLIDE_LAYOUT_REL_SUFFIX` already does the identical slide-to-layout
/// lookup one layer up -- that constant cannot be reused directly from
/// this crate (SPEC-02's layering: `xenon-core` sits ABOVE `xenon-model`,
/// never the reverse), so this is a deliberate, minimal, same-value local
/// copy, not a rediscovery of a different fact.
const SLIDE_LAYOUT_REL_SUFFIX: &str = "/slideLayout";

/// Resolve `slide_part_name`'s own `slideLayout` relationship to a real
/// part name present in `inventory` -- step 1 of
/// [`add_title_and_reserialize`]'s own precondition (its own doc comment).
/// Reads `slide_part_name`'s own `.rels` part ([`rels_part_name`]) and,
/// from it, the first relationship row whose `Type` ends in
/// [`SLIDE_LAYOUT_REL_SUFFIX`] ([`rels::parse_rels_tree`] -- the same
/// low-level, single-rels-part parse [`rels::RelGraph`]'s own
/// `build_graph` is itself built from, used directly here rather than
/// through that full graph: this call needs exactly one edge on exactly
/// one rels part, not the whole package's own cross-part cycle/duplicate-
/// id analysis `build_graph` additionally performs), then
/// [`rels::resolve_target`] to turn its `Target` into a normalized part
/// name. Every sub-step that can fail collapses to
/// [`EditError::SlideLayoutNotFound`] -- see that variant's own doc
/// comment for exactly which sub-failures it covers, and why a real
/// container/XML-parse failure reading the `.rels` part instead surfaces
/// as [`EditError::Container`]/[`EditError::Xml`] (via `?`, unchanged,
/// generic meaning).
fn resolve_slide_layout_part_name(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    xml_limits: &XmlLimits,
    slide_part_name: &str,
) -> Result<String, EditError> {
    let not_found = || EditError::SlideLayoutNotFound {
        part_name: slide_part_name.to_string(),
    };

    let rels_name = rels_part_name(slide_part_name);
    let rels_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(rels_name.as_str()))
        .ok_or_else(not_found)?;
    let rels_member = read_member_bytes(pptx_bytes, rels_entry, opc_limits)?;
    let rels_tree = RawTree::parse(&rels_member.bytes, xml_limits)?;

    let mut diags = Vec::new();
    let rows = rels::parse_rels_tree(&rels_tree, slide_part_name, &mut diags);
    let target_raw = rows
        .iter()
        .find(|r| {
            r.mode == rels::RelMode::Internal && r.type_uri.ends_with(SLIDE_LAYOUT_REL_SUFFIX)
        })
        .map(|r| r.target_raw.as_str())
        .ok_or_else(not_found)?;
    rels::resolve_target(slide_part_name, target_raw).ok_or_else(not_found)
}

/// Step 2 of [`add_title_and_reserialize`]'s own precondition (its own doc
/// comment): resolve `slide_part_name`'s own layout
/// ([`resolve_slide_layout_part_name`]), read/parse/lift it, and confirm
/// its top-level `p:spTree` has at least one shape carrying
/// `p:nvSpPr/p:nvPr/p:ph[@type="title"]` (exact-string match -- see
/// [`add_title_and_reserialize`]'s own "Scope, precisely" section for why
/// `ctrTitle` -- LR-REQ-23's own type-equivalence PEER of `title`,
/// `xenon_layout::placeholder::types_equivalent`'s own doc comment -- is a
/// deliberately separate, out-of-v1-scope case, not folded in here).
/// Read-only: every part this function opens is only ever consulted, never
/// written back -- [`add_title_and_reserialize`]'s own reassembly step
/// only ever substitutes `slide_part_name`'s own bytes, so a successful
/// call here has zero effect on the bytes that whole primitive returns,
/// only on whether it proceeds at all.
/// The two `p:ph@type` spellings a title placeholder can carry, in the
/// order [`ensure_layout_has_title_placeholder`] prefers them.
///
/// **`ctrTitle` is not an exotic variant.** ECMA's `ST_PlaceholderType`
/// lists `title` and `ctrTitle` (the "Title Slide" layout's centred title)
/// as separate values, and LR-REQ-23 treats `{title, ctrTitle}` as one
/// type-equivalence class for inheritance. Measured across the 185 decks in
/// `Test_Examples/pptx`, `slideLayout1.xml` carries a plain `title` in 20
/// and ONLY `ctrTitle` in 120 -- so matching `title` alone refused about
/// two thirds of real first layouts, and (because a new slide inherits
/// slide 1's layout) usually refused a freshly added slide too.
///
/// This is deliberately NOT a re-derivation of LR-REQ-23's full
/// idx-first-then-type-equivalence matcher, which `xenon-layout` owns and
/// SPEC-02's layering puts out of reach from this crate. It is two literals
/// and an order of preference, which is all this primitive needs.
pub(crate) const TITLE_PH_TYPES: [&str; 2] = ["title", "ctrTitle"];

/// Whether a shape is a title placeholder of either accepted spelling.
fn is_title_placeholder(node: &ShapeNode) -> Option<&'static str> {
    let ShapeNode::Shape(s) = node else {
        return None;
    };
    let ph_type = s.ph.as_ref()?.ph_type.as_deref()?;
    TITLE_PH_TYPES.into_iter().find(|t| *t == ph_type)
}

fn ensure_layout_has_title_placeholder(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    xml_limits: &XmlLimits,
    slide_part_name: &str,
) -> Result<&'static str, EditError> {
    let layout_part_name = resolve_slide_layout_part_name(
        pptx_bytes,
        inventory,
        opc_limits,
        xml_limits,
        slide_part_name,
    )?;

    let not_found = || EditError::SlideLayoutNotFound {
        part_name: slide_part_name.to_string(),
    };
    let layout_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(layout_part_name.as_str()))
        .ok_or_else(not_found)?;
    let layout_member = read_member_bytes(pptx_bytes, layout_entry, opc_limits)?;
    let layout_tree = RawTree::parse(&layout_member.bytes, xml_limits)?;
    let mut diags = Vec::new();
    let layout_lifted =
        lift_part(&layout_tree, &layout_part_name, &mut diags)?.ok_or_else(not_found)?;

    // The layout's OWN spelling is returned, not just a yes/no, because the
    // slide's new placeholder has to carry the same one for inheritance to
    // bind: a `ctrTitle` layout placeholder positions a `ctrTitle` slide
    // placeholder, and a mismatched pair inherits nothing.
    let found = layout_lifted
        .tree
        .shapes
        .iter()
        .find_map(is_title_placeholder);

    if let Some(ph_type) = found {
        Ok(ph_type)
    } else {
        Err(EditError::LayoutHasNoTitlePlaceholder {
            part_name: slide_part_name.to_string(),
            layout_part_name,
        })
    }
}

/// Another CREATE-family entry point in this module, alongside
/// [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize) -- the "title-placeholder convenience"
/// stage of that function's own "three-stage plan" doc comment (bare
/// shape insertion, a title-placeholder convenience, a whole-new-slide
/// primitive). Unlike [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize), the shape this
/// function inserts is not caller-positioned at all: a TITLE PLACEHOLDER
/// (`<p:ph type="title"/>`) authored with NO `a:xfrm` -- the real,
/// structural distinction a real PowerPoint-authored title carries against
/// a plain text box, and the whole reason this is its own primitive rather
/// than a call to [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize) with different text:
/// position/size come from the slide's own `slideLayout`/`slideMaster`
/// chain at RENDER time (`xenon_layout::scene::resolve_scene_with_chain`'s
/// own placeholder-inheritance walk), never authored on the slide shape
/// itself.
///
/// Reads (never writes) up to THREE parts to decide what to write to the
/// ONE part it ever actually changes (`part_name` itself, unchanged
/// meaning from every other entry point in this module) -- a genuinely new
/// shape for this module (every earlier entry point reads/writes exactly
/// one part):
///
/// 1. `part_name` itself -- opened, decompressed, and lifted the same way
///    every other entry point in this module already does.
/// 2. `part_name`'s own `.rels` part, to find its `slideLayout`
///    relationship ([`resolve_slide_layout_part_name`]).
/// 3. The resolved layout part, to confirm it actually HAS a title
///    placeholder to inherit from ([`ensure_layout_has_title_placeholder`])
///    -- checked and enforced BEFORE this function ever synthesizes a
///    placeholder with nothing in the chain to inherit from;
///    [`EditError::LayoutHasNoTitlePlaceholder`] otherwise, never a
///    silently-mispositioned placeholder (REL-REQ-5: reject a nonsensical
///    request cleanly, never fabricate a substitute position -- the same
///    posture [`EditError::InvalidExtent`]'s own doc comment already takes
///    for its own out-of-range value, applied here to an absent
///    INHERITANCE target instead of an invalid literal one).
///
/// This precondition is checked UNCONDITIONALLY -- even on the "slide
/// already has its own title" branch below, whose own text-only edit
/// creates no NEW inheritance dependency. A conditional check (layout
/// required only on the create branch) was considered and rejected: it
/// would make this primitive's own contract branch-dependent and harder to
/// state plainly, and a slide whose own title placeholder's layout has no
/// title concept at all is already in an unusual state this primitive
/// would rather refuse outright than touch further -- the same
/// conservative "reject rather than proceed against a structurally
/// doubtful state" posture [`EditError::ShapeHasNoSpPr`]/
/// [`EditError::UngroupGroupHasNoXfrm`]'s own doc comments already take.
///
/// **"Already has a title" -- update in place, not a duplicate (decision,
/// documented as asked for):** if `part_name`'s own TOP-LEVEL `p:spTree`
/// already has a shape carrying `p:ph[@type="title"]` (found by the same
/// exact-string match [`ensure_layout_has_title_placeholder`] uses one
/// level up -- see this function's own "Scope, precisely" section for why
/// this is narrower than `xenon_layout::placeholder`'s own idx-first-then-
/// type-equivalence LR-REQ-23 matching), this call REPLACES that shape's
/// own `p:txBody` wholesale with `text`
/// ([`crate::emit::emit_shape_with_replaced_txbody`]) rather than
/// inserting a second, duplicate title. Rejected alternative, stated
/// honestly: erroring out (an `AlreadyHasTitle`-style variant) instead.
/// Update-in-place was chosen because (a) ECMA-376 places no cardinality
/// limit on `p:ph@type="title"` shapes the way it does on, say, `a:p`
/// within `p:txBody` (`minOccurs="1"`), but real PowerPoint itself
/// enforces "exactly one title" as an AUTHORING-TOOL convention, not a
/// schema rule -- silently letting a second title placeholder accumulate
/// on repeated calls would produce a technically-valid but never-real-
/// world-seen document shape; (b) the natural caller of a convenience
/// primitive named "add title" calling it twice almost always means "set/
/// change the title", the identical intent
/// [`set_slide_background_and_reserialize`](super::background::set_slide_background_and_reserialize)'s own "every call replaces
/// `p:bg`'s entire content wholesale" convention already commits to one
/// schema sibling over; erroring on the second call would make this
/// primitive strictly less convenient than composing
/// [`set_run_text_and_reserialize`](super::run_text::set_run_text_and_reserialize) by hand, defeating its own purpose.
/// The replaced shape's own EXISTING [`ObjectId`] is returned (unchanged
/// identity -- no new shape was created), not a freshly-minted one.
///
/// Otherwise (no existing title placeholder), this function hand-
/// synthesizes a fresh `<p:sp>`
/// ([`crate::emit::synthesize_new_title_placeholder_xml`]) carrying a
/// freshly-minted `p:cNvPr@id` ([`mint_next_cnvpr_id`], the same minting
/// rule [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize) already uses) and appends it as
/// `part_name`'s own `p:spTree`'s new LAST top-level child
/// ([`crate::emit::emit_part_with_appended_shape`] -- reused directly,
/// unchanged, the same append mechanism [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)
/// itself uses), returning the newly-minted shape's own [`ObjectId`]
/// alongside the new package bytes, the same "caller has nothing to
/// address until this call returns" shape [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s
/// own doc comment already establishes for its own CREATE primitive.
///
/// # Scope, precisely (v1 boundaries, stated plainly)
///
/// - **Both title spellings, `title` and `ctrTitle`** ([`TITLE_PH_TYPES`]),
///   matched by exact string on the layout's own placeholder and on the
///   slide's. The layout's spelling is what the synthesized slide
///   placeholder carries, because inheritance binds by type: a `ctrTitle`
///   layout placeholder positions a `ctrTitle` slide placeholder and
///   nothing else.
///
///   This is still NOT `xenon_layout::placeholder`'s own LR-REQ-23
///   idx-first-then-type-equivalence matcher, which SPEC-02's layering
///   puts out of reach from this crate (`xenon-layout` depends on
///   `xenon-model`, never the reverse). It is two literals and an order of
///   preference, which is what this primitive actually needs.
///
///   **Why the second literal was worth adding, measured.** Across the 185
///   real decks in `Test_Examples/pptx`, `slideLayout1.xml` carries a plain
///   `title` in 20 and ONLY `ctrTitle` in 120. Matching `title` alone
///   refused about two thirds of real first layouts -- and since
///   `add_slide_and_reserialize` gives a new slide slide 1's layout, a
///   freshly added slide usually could not take a title either. With both
///   spellings the count of decks whose first layout can take a title goes
///   from 20 to 140.
/// - **No `idx`-based matching at all.** A title placeholder conventionally
///   carries no `idx` (confirmed against `corpus/00_smoke/one-title.pptx`'s
///   own layout AND slide, and against
///   `xenon_layout::placeholder::match_placeholder_shape`'s own idx-vs-
///   absent distinction, before writing this); an authored deck that
///   unusually puts an `idx` on a title-typed placeholder still matches
///   here (this function never inspects `idx` either direction), a
///   deliberately looser rule than LR-REQ-23's own idx-first primacy.
/// - **Top-level insertion/lookup only**, the identical reach every
///   top-level-scoped entry point in this module already states (e.g.
///   [`duplicate_shape_and_reserialize`](super::shape_copy::duplicate_shape_and_reserialize)'s own doc comment) -- ECMA-376
///   places placeholders as direct `p:spTree` children only, never nested
///   in a `p:grpSp`, so this is the FULL reach the format itself allows,
///   not an arbitrary narrowing.
/// - **No style/fill/line/geometry on a freshly-created placeholder** --
///   narrower even than [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s own "bare
///   `p:spPr`, nothing else" boundary: here `p:spPr` itself is completely
///   empty, not even `a:prstGeom` -- a real PowerPoint-authored title
///   placeholder with no direct position override carries no `p:spPr`
///   content at all.
/// - **At most one paragraph, one run, of plain text**, unstyled -- same
///   "layer [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize) on top afterward" posture
///   [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s own doc comment already states.
///
/// # Errors
///
/// [`EditError::InvalidTitleText`] when `text` contains an XML-illegal
/// character, checked before `pptx_bytes` is even opened (this module's
/// standing earliest-possible-rejection discipline).
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module). [`EditError::SlideLayoutNotFound`]/
/// [`EditError::LayoutHasNoTitlePlaceholder`] per this function's own
/// precondition, above.
pub fn add_title_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    text: String,
) -> Result<(Vec<u8>, ObjectId), EditError> {
    add_title_and_reserialize_recording(pptx_bytes, part_name, text)
        .map(|(bytes, title_id, _changeset)| (bytes, title_id))
}

/// [`add_title_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// One content touch naming the created title shape — the same record
/// [`add_shape_and_reserialize_recording`](super::shape_lifecycle::add_shape_and_reserialize_recording) makes, because this is the same
/// kind of change: one new `p:spTree` child, one part rewritten, no package
/// member added.
///
/// # Errors
/// Identical to [`add_title_and_reserialize`]'s own.
pub fn add_title_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    text: String,
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
    if contains_illegal_xml_char(&text) {
        return Err(EditError::InvalidTitleText);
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

    let layout_ph_type = ensure_layout_has_title_placeholder(
        pptx_bytes,
        &inventory,
        &opc_limits,
        &xml_limits,
        part_name,
    )?;

    let existing = lifted
        .tree
        .shapes
        .iter()
        .enumerate()
        .find_map(|(idx, node)| match node {
            // Either spelling: a slide whose title placeholder is
            // `ctrTitle` already HAS a title, and appending a second one
            // would leave two overlapping placeholders bound to the same
            // layout slot.
            ShapeNode::Shape(s) if is_title_placeholder(node).is_some() => Some((idx, s)),
            _ => None,
        });

    let (new_part_bytes, shape_id) = match existing {
        Some((idx, shape)) => {
            let shape_id = shape.id;
            let new_txbody_bytes = synthesize_new_txbody_xml(&text);
            let new_shape_bytes = emit_shape_with_replaced_txbody(&tree, shape, new_txbody_bytes);
            let new_part_bytes =
                emit_part_with_replaced_top_level_shape(&tree, &lifted, idx, new_shape_bytes);
            (new_part_bytes, shape_id)
        }
        None => {
            let minted_id = mint_next_cnvpr_id(&lifted.tree.shapes);
            let new_shape_bytes =
                synthesize_new_title_placeholder_xml(minted_id, layout_ph_type, &text);
            let new_part_bytes = emit_part_with_appended_shape(&tree, &lifted, new_shape_bytes);
            (new_part_bytes, ObjectId::derive_shape(part_name, minted_id))
        }
    };

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let created = shape_id;
    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(added_shape_node_path(created)))?;
    Ok((final_bytes, created, changeset))
}
