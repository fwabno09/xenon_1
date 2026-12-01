//! The slide-background edit path.

use crate::emit::{emit_part_with_bg, synthesize_bg_pr_xml};
use crate::lift::lift_part;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{OpcLimits, read_inventory, read_member_bytes};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;
use super::error::EditError;
use super::package::reassemble_with_edited_part;
use super::recording::slide_node_path;

/// ECMA `ST_HexColorRGB`'s own lexical space -- exactly six ASCII hex
/// digits (`[0-9A-Fa-f]{6}`), no `#` prefix (unlike CSS) -- the same
/// canonical shape [`crate::tree::RunProps::set_solid_fill_rgb`]'s own
/// `{r:02X}{g:02X}{b:02X}` formatting already commits every `a:srgbClr@val`
/// this crate ever WRITES to. Case-insensitive on input (`"ff0000"` and
/// `"FF0000"` both accepted), always normalized to uppercase for output --
/// matching that same existing convention exactly, so a caller mixing this
/// primitive with [`set_run_color_and_reserialize`](super::run_style::set_run_color_and_reserialize)/
/// [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize) sees one consistent hex spelling
/// across every color this crate ever emits, never two different
/// conventions for what is, underneath, the exact same `a:srgbClr@val`
/// ECMA construct at two different tree levels. `None` when `s` is not
/// exactly six hex digits (no `#` prefix, no 3-digit CSS shorthand, no
/// 8-digit alpha form).
pub(super) fn parse_rgb_hex(s: &str) -> Option<String> {
    if s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(s.to_ascii_uppercase())
    } else {
        None
    }
}

/// One slide's background-fill edit request for
/// [`set_slide_background_and_reserialize`] -- mirrors the shape-fill
/// cluster's own `Solid { rgb_hex: String }` / `None` shape (checked
/// against this module for a landed `ShapeFillEdit`-shaped type before
/// designing this one; none existed yet as of this slice, so this is this
/// crate's own FIRST fill-edit-shaped type -- a future `ShapeFillEdit`
/// should converge on the identical `rgb_hex` validation rule this type
/// already commits to, [`parse_rgb_hex`]'s own doc comment).
///
/// Deliberately a plain two-variant enum, not an all-`Option` struct like
/// [`RunStyleEdit`](super::run_style::RunStyleEdit)/[`ShapeTransformEdit`](super::transform::ShapeTransformEdit) -- there is no partial
/// background edit to combine ("set the color AND clear the fill" is
/// incoherent for a single ECMA `EG_FillProperties` choice slot), so
/// unlike those two types there is no all-`None`/`is_empty` state and no
/// matching [`EditError`] variant for "nothing was requested" -- the same
/// "calling this function at all is itself the requested change, never a
/// possible no-op" posture [`NewShapeSpec`](super::shape_lifecycle::NewShapeSpec)'s own doc comment already
/// states for a CREATE call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlideBackgroundEdit {
    /// `p:bgPr/a:solidFill/a:srgbClr@val` -- a flat RGB fill, ECMA
    /// `CT_SolidColorFillProperties` wrapping `CT_SRgbColor`. `rgb_hex`
    /// must be exactly six hex digits ([`parse_rgb_hex`]); anything else
    /// fails the whole call with [`EditError::InvalidBackgroundHex`],
    /// checked before `pptx_bytes` is even opened.
    Solid {
        /// Six-hex-digit RGB, case-insensitive on input (see
        /// [`parse_rgb_hex`]'s own doc comment for the exact accepted
        /// lexical space and its output normalization).
        rgb_hex: String,
    },
    /// `p:bgPr/a:noFill` -- ECMA `CT_NoFillProperties`, an explicit,
    /// empty "no direct fill on this level" state. **Not** the same thing
    /// as deleting `p:bg` outright: this primitive never removes `p:bg`,
    /// only ever replaces or inserts its content, so a slide that never
    /// had a `p:bg` at all and one whose `p:bg/p:bgPr` is explicitly
    /// `a:noFill` are two different authored states, both legal -- this
    /// variant only ever produces the second (a caller wanting "no
    /// explicit override at all, fall back to the layout/master chain"
    /// has no primitive for REMOVING `p:bg` entirely yet in this crate).
    ///
    /// Also the v1 answer for "remove an existing `p:bgRef`": ECMA's own
    /// `CT_Background` choice group permits exactly one of `p:bgPr`/
    /// `p:bgRef`, so there is no way to "clear" a style-matrix reference
    /// other than replacing it with a `p:bgPr` -- `None` is the one v1
    /// write shape that does not also assert a color, so it is what this
    /// crate offers for that case; see
    /// [`set_slide_background_and_reserialize`]'s own doc comment for the
    /// exact "a pre-existing `p:bgRef` is silently replaced" statement.
    None,
}

/// **First-slice proof-of-primitive** -- see this module's own doc
/// comment for the general "mutate a value, then re-save" posture every
/// entry point in this module shares. The first entry point in this
/// module to touch `p:cSld`'s OWN direct children rather than reaching
/// into `p:spTree` -- every prior entry point in this module (run-level
/// or shape-level, including [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s own
/// brand-new element) addresses something inside the slide's shape tree;
/// `p:cSld/p:bg` (ECMA `CT_Background`) is a SIBLING of `p:spTree`, not a
/// descendant of it (`CT_CommonSlideData`'s own fixed sequence: `bg?,
/// spTree, custDataLst?, controls?, extLst?`) -- so this function takes
/// no `shape_id` at all, the first entry point in this module for which
/// that is true.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same [`read_inventory`]/[`read_member_bytes`]/
/// [`RawTree::parse`]/[`lift_part`] pipeline every other entry point in
/// this module already uses), and either REPLACES an already-existing
/// `p:bg`'s entire content ([`crate::tree::LiftedPart::bg`] is `Some`) or
/// INSERTS a freshly-synthesized `p:bg` as `p:cSld`'s new first child
/// ([`crate::tree::LiftedPart::bg`] is `None`) -- see
/// [`crate::emit::emit_part_with_bg`]'s own doc comment for the exact
/// splice mechanics of both cases. `fill` is rendered to `p:bgPr`'s own
/// bytes by [`crate::emit::synthesize_bg_pr_xml`] before either case
/// runs -- the SAME bytes feed both the replace and the insert path, so
/// there is exactly one place that decides what a `Solid`/`None` edit
/// actually writes.
///
/// **A pre-existing `p:bgRef` is silently replaced, not merged or
/// preserved** -- see [`SlideBackgroundEdit::None`]'s own doc comment for
/// why: ECMA's own `CT_Background` choice group (`p:bgPr` XOR `p:bgRef`)
/// makes "keep the theme reference AND also set a direct color"
/// incoherent, so every call through this function, on a slide that had
/// a `p:bgRef`, unconditionally removes it in favor of a freshly-written
/// `p:bgPr` -- stated plainly here since it is a real, semantics-changing
/// side effect of an otherwise ordinary-looking color/no-fill edit, not
/// merely an implementation detail.
///
/// Unlike every shape/run-level entry point in this module, this path is
/// **infallible past its own up-front validation**: `p:bg`'s presence and
/// identity are already fully known from `lifted.bg` at lift time (see
/// [`crate::emit::emit_part_with_bg`]'s own doc comment) -- there is no
/// recursive-descent target to re-resolve at emit time and possibly fail
/// to re-find, so this function has no [`EditError::Internal`] case at
/// all, unlike [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize)/
/// [`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize)/
/// [`reorder_shape_z_order_and_reserialize`](super::z_order::reorder_shape_z_order_and_reserialize).
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::InvalidBackgroundHex`]
/// when `fill` is [`SlideBackgroundEdit::Solid`] with an `rgb_hex` that
/// is not exactly six hex digits, checked *before* `pptx_bytes` is even
/// opened -- the same earliest-possible "reject before writing anything"
/// point [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s own pre-flight checks already
/// establish. There is no `ShapeNotFound`-shaped error here at all --
/// this function addresses no shape, so that whole class of failure
/// cannot occur (the same reasoning [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize)'s own
/// doc comment already gives for its own, differently-shaped, absence of
/// that error).
pub fn set_slide_background_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    fill: SlideBackgroundEdit,
) -> Result<Vec<u8>, EditError> {
    set_slide_background_and_reserialize_recording(pptx_bytes, part_name, fill)
        .map(|(bytes, _changeset)| bytes)
}

/// [`set_slide_background_and_reserialize`]'s own implementation,
/// additionally returning the IO-REQ-22 [`ChangeSet`] declaring what it
/// touched.
///
/// **The one recording primitive whose record names no shape.** A slide's
/// background is `p:cSld/p:bg` — a property of the slide itself — so the
/// node path is slide-relative ([`slide_node_path`]) rather than routed
/// through a `shape(...)` segment that would have nothing to name.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`set_slide_background_and_reserialize`]'s own.
pub fn set_slide_background_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    fill: SlideBackgroundEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let rgb_hex = match &fill {
        SlideBackgroundEdit::Solid { rgb_hex } => match parse_rgb_hex(rgb_hex) {
            Some(normalized) => Some(normalized),
            None => {
                return Err(EditError::InvalidBackgroundHex {
                    rgb_hex: rgb_hex.clone(),
                });
            }
        },
        SlideBackgroundEdit::None => None,
    };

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

    let bg_pr_bytes = synthesize_bg_pr_xml(rgb_hex.as_deref());
    let new_part_bytes = emit_part_with_bg(&tree, &lifted, bg_pr_bytes);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(slide_node_path("/bg")))?;
    Ok((final_bytes, changeset))
}
