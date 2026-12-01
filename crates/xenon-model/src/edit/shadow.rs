//! The shape-shadow edit path.

use crate::emit::{EditKind, ShadowEdit, ShadowWrite, SoftEdgeEdit, emit_edited_part};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{OpcLimits, read_inventory, read_member_bytes};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;
use super::background::parse_rgb_hex;
use super::error::EditError;
use super::fill::rgb_hex_bytes;
use super::group::FULL_CIRCLE_60K_LOCAL;
use super::locate::find_shape;
use super::package::reassemble_with_edited_part;
use super::recording::shape_pr_node_path;

/// One shape's outer-shadow edit request for
/// [`set_shape_shadow_and_reserialize`] -- unlike [`ShapeFillEdit`](super::fill::ShapeFillEdit)'s own
/// two-variant "value vs. explicit none-marker" shape, this type is always
/// wrapped in an `Option` at the call site (`shadow: Option<ShapeShadowEdit>`,
/// not a third `ShapeShadowEdit::None` variant): `a:outerShdw` is `p:spPr`'s
/// own `EG_EffectProperties` slot's only writable content
/// ([`set_shape_shadow_and_reserialize`]'s own "Scope, precisely" section),
/// and unlike `a:noFill` (an explicit, still-WRITTEN ECMA choice), "no
/// shadow" has no ECMA element to write at all -- the slot's own ABSENCE
/// *is* "no shadow", so `None` here means "remove the slot entirely", not
/// "write an explicit empty marker". Every field is required (no `Option`s,
/// no partial-edit combining the way [`ShapeLineEdit`](super::line::ShapeLineEdit)'s two independently-
/// optional fields work) -- like [`SlideBackgroundEdit`](super::background::SlideBackgroundEdit), every `Some` call
/// replaces the ENTIRE `EG_EffectProperties` slot's content wholesale, so
/// there is no meaningful "touch only the color, leave blur alone" partial
/// shape to support, and (matching [`SlideBackgroundEdit`](super::background::SlideBackgroundEdit)'s own doc
/// comment) no `is_empty`/`NoChangeRequested` guard either -- calling this
/// function with `Some(_)` OR `None` is itself always the requested change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeShadowEdit {
    /// `a:outerShdw`'s own color choice, `a:srgbClr@val` -- six-hex-digit
    /// RGB, case-insensitive on input ([`parse_rgb_hex`], the identical
    /// validation rule [`ShapeFillEdit::Solid`](super::fill::ShapeFillEdit::Solid)/[`ShapeLineEdit::rgb_hex`](super::line::ShapeLineEdit::rgb_hex)
    /// already commit to). Invalid hex fails the whole call with
    /// [`EditError::InvalidShadowColor`].
    pub rgb_hex: String,
    /// `a:srgbClr/a:alpha@val` -- thousandths of a percent (ECMA
    /// `ST_PositiveFixedPercentage`), `0..=100_000` (`100_000` = fully
    /// opaque). Always written (this struct's own doc comment: there is no
    /// independently-optional "leave alpha untouched" case the way
    /// [`ShapeLineEdit::rgb_hex`](super::line::ShapeLineEdit::rgb_hex)/`width_emu` each have). `> 100_000` fails
    /// the whole call with [`EditError::InvalidShadowAlpha`].
    pub alpha_pct1000: u32,
    /// `a:outerShdw@blurRad`, EMU (ECMA `ST_PositiveCoordinate`). Negative
    /// fails the whole call with [`EditError::InvalidShadowBlur`] -- no
    /// narrower upper bound is enforced, matching
    /// [`EditError::InvalidExtent`]/[`EditError::InvalidLineWidth`]'s own
    /// established precedent (each variant's own doc comment carries the
    /// full reasoning).
    pub blur_emu: i64,
    /// `a:outerShdw@dist`, EMU (ECMA `ST_PositiveCoordinate`). Negative
    /// fails the whole call with [`EditError::InvalidShadowDistance`], same
    /// reasoning as [`ShapeShadowEdit::blur_emu`].
    pub dist_emu: i64,
    /// `a:outerShdw@dir`, 60,000ths of a degree (ECMA
    /// `ST_PositiveFixedAngle`, `0..21_600_000`) -- see
    /// [`EditError::InvalidShadowDirection`]'s own doc comment for why this
    /// primitive validates this bound honestly rather than mirroring
    /// [`crate::tree::Xfrm::set_rotation`]'s own unbounded `rot` posture
    /// despite the shared unit. Out-of-range fails the whole call with that
    /// variant.
    pub direction_60kdeg: u32,
}

/// **Shape-shadow write primitive.** See this module's own doc comment for
/// the general "mutate a value, then re-save a valid .pptx" posture every
/// entry point in this module shares. Targets `p:spPr`'s own
/// `EG_EffectProperties` slot (ECMA-376 `CT_ShapeProperties`'s fixed
/// sequence: `xfrm?, (custGeom|prstGeom)?, EG_FillProperties?, ln?,
/// EG_EffectProperties?, scene3d?, sp3d?, extLst?` -- see
/// [`set_shape_fill_and_reserialize`](super::fill::set_shape_fill_and_reserialize)'s own doc comment for the fuller
/// sequence this is a part of, one slot further along), writing or removing
/// exactly one `a:outerShdw` (`CT_OuterShadowEffect`) wrapped in a fresh
/// `a:effectLst` (`CT_EffectList`) -- the common "drop shadow" case, and the
/// only `EG_EffectProperties` content this primitive ever produces.
///
/// Scope, precisely: one part, one shape, identified by `shape_id` alone
/// (no `paragraph_index`/`run_index` -- a shadow edit never descends into
/// `p:txBody`, the same "shape-level only" reach
/// [`set_shape_fill_and_reserialize`](super::fill::set_shape_fill_and_reserialize)/[`set_shape_line_and_reserialize`](super::line::set_shape_line_and_reserialize)
/// already establish); the target shape must be a `p:sp`/`p:cxnSp` on the
/// named part's own `p:spTree`, at any nesting depth inside zero or more
/// `p:grpSp` ancestors, the same reach every MUTATE-in-place entry point in
/// this module already has ([`find_shape`]'s own recursive walk). Every
/// `Some(shadow)` call REPLACES the entire `EG_EffectProperties` slot's
/// content wholesale -- any OTHER effect that happened to already be present
/// inside an existing `a:effectLst` (`a:glow`/`a:reflection`/`a:softEdge`/…
/// -- `CT_EffectList`'s own seven other optional children, none of which
/// this crate parses or types at all) is discarded, not merged with; a
/// `None` call removes the slot entirely, including any such content.
/// Stated plainly rather than silently assumed safe (this module's own
/// established honesty posture): a caller wanting to combine this
/// primitive's own shadow with a hand-authored glow/reflection already on
/// the shape should apply this edit FIRST, against a shape with no
/// pre-existing `a:effectLst` at all, if preserving those other effects
/// matters -- once any `a:effectLst` exists, this primitive's own next call
/// against the same shape replaces it wholesale like every other call.
///
/// An existing `a:effectDag` (ECMA's OTHER `EG_EffectProperties` choice, a
/// general effect-composition tree this crate does not parse) is rejected
/// with [`EditError::UnsupportedExistingEffect`] -- checked for both
/// `Some`/`None` requests alike, unlike
/// [`set_shape_line_and_reserialize`](super::line::set_shape_line_and_reserialize)'s own analogous
/// [`EditError::UnsupportedExistingLineFill`] guard (only checked when a
/// color is actually being written): there is no "this specific request
/// never touches that content anyway" case here the way a width-only line
/// edit has, since `Some`/`None` BOTH resolve to a whole-slot write/removal
/// that would destroy an `a:effectDag` this crate cannot understand well
/// enough to judge safe.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, then calls [`crate::lift::scan_sp_pr_effect`] against the
/// target shape's own `p:spPr` node purely to run the `a:effectDag` reject
/// check above (see [`set_shape_fill_and_reserialize`](super::fill::set_shape_fill_and_reserialize)'s own doc comment for
/// why this is a throwaway, on-demand scan, never a permanent model field);
/// re-emits via [`emit_edited_part`] with
/// [`crate::emit::EditKind::ShapeShadow`] -- see
/// [`crate::emit::emit_sp_pr_effect`]'s own doc comment for the exact
/// fresh-vs-replace-vs-remove splice mechanics (re-running the identical
/// scan against the same immutable `tree`, safe and deterministic, the same
/// "call it twice" posture every fill/line entry point in this module
/// already establishes).
///
/// # Errors
///
/// [`EditError::InvalidShadowColor`]/[`EditError::InvalidShadowAlpha`]/
/// [`EditError::InvalidShadowBlur`]/[`EditError::InvalidShadowDistance`]/
/// [`EditError::InvalidShadowDirection`] when `shadow` is `Some` and any one
/// field fails its own stated validation ([`ShapeShadowEdit`]'s own doc
/// comment) -- ALL five checked before `pptx_bytes` is even opened, the
/// earliest possible "reject before writing anything" point
/// [`EditError::InvalidRunText`]'s own doc comment already establishes as
/// this module's standing discipline (a stricter, more uniform positioning
/// than [`set_shape_line_and_reserialize`](super::line::set_shape_line_and_reserialize)'s own `width_emu` check, which
/// waits until after the shape is found only because it happens to fall out
/// of that function's own control flow, not by design -- this function has
/// no such constraint, since it never mutates an in-memory typed field
/// step-by-step the way [`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize) does).
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`]/
/// [`EditError::ShapeNotFound`]/[`EditError::ShapeHasNoSpPr`] for the usual
/// identity-resolution failures (unchanged meaning from every other entry
/// point in this module). [`EditError::UnsupportedExistingEffect`] per this
/// function's own doc comment above.
pub fn set_shape_shadow_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    shadow: Option<ShapeShadowEdit>,
) -> Result<Vec<u8>, EditError> {
    set_shape_shadow_and_reserialize_recording(pptx_bytes, part_name, shape_id, shadow)
        .map(|(bytes, _changeset)| bytes)
}

/// [`set_shape_shadow_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it touched.
///
/// **One touch whether the shadow is written or removed** — `None` removes
/// the outer shadow, which changes the document exactly as much as adding
/// one does.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`set_shape_shadow_and_reserialize`]'s own.
pub fn set_shape_shadow_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    shadow: Option<ShapeShadowEdit>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let write = match &shadow {
        None => None,
        Some(edit) => {
            let rgb_hex = match parse_rgb_hex(&edit.rgb_hex) {
                Some(normalized) => rgb_hex_bytes(&normalized),
                None => {
                    return Err(EditError::InvalidShadowColor {
                        shape_id,
                        rgb_hex: edit.rgb_hex.clone(),
                    });
                }
            };
            if edit.alpha_pct1000 > 100_000 {
                return Err(EditError::InvalidShadowAlpha {
                    shape_id,
                    alpha_pct1000: edit.alpha_pct1000,
                });
            }
            if edit.blur_emu < 0 {
                return Err(EditError::InvalidShadowBlur {
                    shape_id,
                    blur_emu: edit.blur_emu,
                });
            }
            if edit.dist_emu < 0 {
                return Err(EditError::InvalidShadowDistance {
                    shape_id,
                    dist_emu: edit.dist_emu,
                });
            }
            if i64::from(edit.direction_60kdeg) >= FULL_CIRCLE_60K_LOCAL {
                return Err(EditError::InvalidShadowDirection {
                    shape_id,
                    direction_60kdeg: edit.direction_60kdeg,
                });
            }
            Some(ShadowWrite {
                rgb_hex,
                alpha_pct1000: edit.alpha_pct1000,
                blur_emu: edit.blur_emu,
                dist_emu: edit.dist_emu,
                direction_60kdeg: edit.direction_60kdeg,
            })
        }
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

    {
        let shape = find_shape(&lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        let sp_pr = shape
            .sp_pr
            .as_ref()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        // Read-only, on-demand scan -- see set_shape_fill_and_reserialize's
        // own identical comment for why calling this here AND again inside
        // emit_edited_part's own EditKind::ShapeShadow handler is safe and
        // deliberate.
        let (_, existing_effect_dag) = crate::lift::scan_sp_pr_effect(&tree, sp_pr.at.node);
        if existing_effect_dag.is_some() {
            return Err(EditError::UnsupportedExistingEffect { shape_id });
        }
    };

    let new_part_bytes =
        emit_edited_part(
            &tree,
            &lifted,
            shape_id,
            &EditKind::ShapeEffects {
                shadow: match write {
                    Some(w) => ShadowEdit::Set(w),
                    None => ShadowEdit::Clear,
                },
                // This op speaks only to the shadow. It used to rebuild
                // `a:effectLst` from scratch, which silently dropped any
                // other effect the shape carried; `Untouched` is what
                // stops that.
                soft_edge: SoftEdgeEdit::Untouched,
            },
        )
        .ok_or_else(
            || EditError::Internal {
                detail: format!(
                    "{part_name}: shape identity resolved during lookup but not during re-emit"
                ),
            },
        )?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(
        part_name,
        Some(shape_pr_node_path(shape_id, "/effectLst/outerShdw")),
    )?;
    Ok((final_bytes, changeset))
}
