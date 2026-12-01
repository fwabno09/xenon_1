//! The shape-fill edit paths: solid and gradient fills, transparency and
//! soft edges.

use super::background::parse_rgb_hex;
use super::error::EditError;
use super::locate::{find_shape, first_child_element, splice_node};
use super::notes::open_part_tree;
use super::package::reassemble_with_edited_part;
use super::recording::shape_pr_node_path;
use super::slide_add::{find_child_by_local_name, local_name};
use crate::emit::{
    emit_edited_part, EditKind, FillWrite, GradientKindWrite, GradientStopWrite, GradientWrite,
    ShadowEdit, SoftEdgeEdit,
};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

/// Convert an already-[`parse_rgb_hex`]-validated (and normalized to
/// uppercase) string to its fixed, `Copy`-friendly ASCII byte form --
/// [`crate::emit::FillWrite`]/[`crate::emit::LnWrite`] carry `[u8; 6]`
/// rather than `String` specifically so [`crate::emit::EditKind`] can keep
/// its own established `Copy` derive, which [`crate::emit::emit_sp_tree`]/
/// [`crate::emit::emit_group`]'s own loop-based recursive descent already
/// depends on (`edit_kind: EditKind` is passed by value, potentially more
/// than once per loop, across sibling shapes).
///
/// # Panics
///
/// Never -- but only *correct* when `s.len() == 6` and every byte is an
/// ASCII hex digit ([`parse_rgb_hex`]'s own postcondition); every call
/// site in this module calls this only after that check already passed.
/// Not `unsafe` (this crate forbids it workspace-wide): a malformed `s`
/// degrades to a partially-zero-filled array rather than panicking
/// (REL-REQ-5), a defensive fallback for a case this module's own callers
/// never actually produce.
pub(super) fn rgb_hex_bytes(s: &str) -> [u8; 6] {
    let mut out = [b'0'; 6];
    for (i, b) in s.bytes().take(6).enumerate() {
        out[i] = b;
    }
    out
}

/// One shape's fill-choice edit request for
/// [`set_shape_fill_and_reserialize`] -- the same plain two-variant shape
/// [`SlideBackgroundEdit`](super::background::SlideBackgroundEdit) already establishes one level up (`p:cSld/
/// p:bg` instead of `p:spPr`): there is no partial fill edit to combine
/// ("set the color AND clear the fill" is incoherent for a single ECMA
/// `EG_FillProperties` choice slot), so unlike [`RunStyleEdit`](super::run_style::RunStyleEdit)/
/// [`ShapeTransformEdit`](super::transform::ShapeTransformEdit) there is no all-`None`/`is_empty` state and no
/// matching [`EditError`] variant for "nothing was requested" -- calling
/// this function at all is itself the requested change, the same posture
/// [`SlideBackgroundEdit`](super::background::SlideBackgroundEdit)'s own doc comment already states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapeFillEdit {
    /// `p:spPr/a:solidFill/a:srgbClr@val` -- a flat RGB fill, ECMA
    /// `CT_SolidColorFillProperties` wrapping `CT_SRgbColor`. `rgb_hex`
    /// must be exactly six hex digits ([`parse_rgb_hex`] -- this
    /// primitive converges on the identical validation rule
    /// [`SlideBackgroundEdit::Solid`](super::background::SlideBackgroundEdit::Solid) already committed to, per that
    /// type's own doc comment); anything else fails the whole call with
    /// [`EditError::InvalidFillColor`], checked before `pptx_bytes` is
    /// even opened.
    Solid {
        /// Six-hex-digit RGB, case-insensitive on input (see
        /// [`parse_rgb_hex`]'s own doc comment for the exact accepted
        /// lexical space and its output normalization).
        rgb_hex: String,
    },
    /// `p:spPr/a:noFill` -- ECMA `CT_NoFillProperties`, an explicit,
    /// empty "paint nothing here" state. **Not** the same thing as
    /// leaving `p:spPr` with no fill child at all: this variant always
    /// WRITES an explicit `<a:noFill/>`, the same "an explicit override,
    /// not merely absence" distinction [`SlideBackgroundEdit::None`](super::background::SlideBackgroundEdit::None)'s
    /// own doc comment already draws for `p:bgPr`.
    None,
}

/// One shape's gradient-fill request for
/// [`set_shape_gradient_and_reserialize_recording`].
///
/// **Deliberately narrower than ECMA.**
/// `CT_GradientFillProperties` admits any `EG_ColorChoice` per stop, a
/// `@flip`, a `a:tileRect`, and a `a:lin`/`a:path` choice with its own
/// `a:fillToRect`. This describes sRGB stops and one of two shapes --
/// the subset a caller can express, and the same subset
/// [`crate::lift::fill_choice_is_replaceable`] can read back. Those two
/// have to agree: a gradient this type can write but that recognizer
/// cannot read would be a gradient nothing could ever replace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeGradientEdit {
    /// Two or more stops. Order is the caller's; ECMA does not require
    /// `@pos` to ascend and neither does this, because a deck authored
    /// with descending stops is legal and re-sorting one would change
    /// what it renders.
    pub stops: Vec<(i32, String)>,
    /// Linear at this angle in 60000ths of a degree, or radial when
    /// `None`.
    pub angle_60kdeg: Option<i32>,
}

/// The widest stop list this primitive will write.
///
/// ECMA sets no upper bound. This one exists so a malformed or hostile
/// request cannot turn a few bytes of JSON into an unbounded element --
/// the same bounded-input posture every other limit in this crate takes.
/// Sixteen is comfortably past what any authoring tool offers (PowerPoint
/// stops at ten).
pub const MAX_GRADIENT_STOPS: usize = 16;

/// Write an `a:gradFill` into one shape's `p:spPr` fill slot.
///
/// The gradient counterpart of [`set_shape_fill_and_reserialize`], and it
/// shares that primitive's whole discipline: the same fill slot, the same
/// schema position, the same refusal to overwrite a fill it cannot read,
/// and the same byte-level reassembly.
///
/// # Errors
/// [`EditError::InvalidFillColor`] for a stop colour that is not six hex
/// digits; [`EditError::InvalidGradient`] for fewer than two stops, more
/// than [`MAX_GRADIENT_STOPS`], or a stop position outside ECMA's
/// `ST_PositiveFixedPercentage` (0..=100000); plus every identity and
/// existing-fill error [`set_shape_fill_and_reserialize`] documents.
pub fn set_shape_gradient_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: &ShapeGradientEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    // Validated before the package is opened, the same order
    // `set_shape_fill_and_reserialize` checks its own colour in: a
    // request that cannot be written should not cost a parse.
    if edit.stops.len() < 2 || edit.stops.len() > MAX_GRADIENT_STOPS {
        return Err(EditError::InvalidGradient {
            shape_id,
            detail: format!(
                "a gradient needs 2 to {MAX_GRADIENT_STOPS} stops, not {}",
                edit.stops.len()
            ),
        });
    }
    let mut stops = Vec::with_capacity(edit.stops.len());
    for (pos, rgb_hex) in &edit.stops {
        if !(0..=100_000).contains(pos) {
            return Err(EditError::InvalidGradient {
                shape_id,
                detail: format!("stop position {pos} is outside 0..=100000"),
            });
        }
        let normalized = parse_rgb_hex(rgb_hex).ok_or_else(|| EditError::InvalidFillColor {
            shape_id,
            rgb_hex: rgb_hex.clone(),
        })?;
        stops.push(GradientStopWrite {
            pos_pct1000: *pos,
            rgb_hex: rgb_hex_bytes(&normalized),
        });
    }
    let write = FillWrite::Gradient(GradientWrite {
        stops,
        kind: match edit.angle_60kdeg {
            Some(angle_60kdeg) => GradientKindWrite::Linear { angle_60kdeg },
            None => GradientKindWrite::Radial,
        },
    });

    write_shape_fill(pptx_bytes, part_name, shape_id, write)
}

/// **First-slice proof-of-primitive** -- see this module's own doc
/// comment for the general "mutate a value, then re-save" posture every
/// entry point in this module shares. Targets `p:spPr`'s own DIRECT
/// fill-choice slot (ECMA-376 §20.1.2.2.35 `CT_ShapeProperties`'s
/// `EG_FillProperties` group) -- schema-positioned strictly after
/// `a:xfrm`/`a:prstGeom`/`a:custGeom` and strictly before `a:ln`
/// (verified directly against the schema's own fixed `xsd:sequence`, not
/// assumed): `xfrm?, (custGeom|prstGeom)?, EG_FillProperties?, ln?,
/// EG_EffectProperties?, scene3d?, sp3d?, extLst?`.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same [`read_inventory`]/[`read_member_bytes`]/
/// [`RawTree::parse`]/[`lift_part`] pipeline every other entry point in
/// this module already uses), then calls
/// [`crate::lift::scan_sp_pr_fill_and_ln`] against the target shape's own
/// `p:spPr` node purely to REJECT an already-recognized-as-unsupported
/// existing fill choice up front -- see that function's own doc comment
/// for why this is a throwaway, on-demand scan rather than a permanent
/// [`crate::tree::SpPr`] field the way `a:xfrm` is: typing the fill choice
/// permanently would silently blind `xenon_core::theme`'s own already-
/// shipped direct-fill resolver, which independently scans `p:spPr`'s own
/// bag for it, to every shape's own real, already-authored fill --
/// discovered by this crate's own real-file render verification, not a
/// compiler error. `write` (the new value) then re-emits via
/// [`crate::emit::emit_edited_part`] with [`crate::emit::EditKind::ShapeFill`]
/// -- see [`crate::emit::emit_sp_pr_fill`]'s own doc comment for the exact
/// splice mechanics (which independently re-runs the identical scan to
/// decide placement -- safe, since both calls see the same immutable
/// `tree`), including its own honestly-stated "unmodeled content
/// schema-following the fill slot" limitation.
///
/// **Deliberate difference from [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize)'s own
/// "mutate the model, then let emit read the mutated value back" posture**
/// ([`crate::tree::RunProps::set_solid_fill_rgb`], read back by
/// [`crate::emit::emit_run_props`] via `props.color`): this function never
/// mutates the lifted model at all -- there is no model-level fill setter
/// to call in the first place, precisely because the fill choice is never
/// lifted as a permanent, mutable field (this function's own paragraph
/// above). `write` is threaded straight from this function's own
/// already-validated `fill` parameter, through
/// [`crate::emit::EditKind::ShapeFill`], down to
/// [`crate::emit::emit_sp_pr_fill`].
///
/// # Errors
///
/// [`EditError::InvalidFillColor`] when `fill` is [`ShapeFillEdit::Solid`]
/// with an `rgb_hex` that is not exactly six hex digits, checked *before*
/// `pptx_bytes` is even opened -- the same earliest-possible "reject
/// before writing anything" point [`set_slide_background_and_reserialize`](super::background::set_slide_background_and_reserialize)'s
/// own doc comment already establishes. [`EditError::PartNotFound`]/
/// [`EditError::PartNotShapeBearing`]/[`EditError::ShapeNotFound`]/
/// [`EditError::ShapeHasNoSpPr`] for the usual identity-resolution
/// failures (unchanged meaning from every other entry point in this
/// module -- [`EditError::ShapeHasNoSpPr`]'s own doc comment: this
/// function never synthesizes `p:spPr` itself from nothing).
/// [`EditError::UnsupportedExistingFill`] when the target shape's
/// `p:spPr` already carries a fill choice this primitive does not
/// recognize in v1 (`a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`) --
/// rejected rather than silently overwritten (REL-REQ-5).
pub fn set_shape_fill_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    fill: ShapeFillEdit,
) -> Result<Vec<u8>, EditError> {
    set_shape_fill_and_reserialize_recording(pptx_bytes, part_name, shape_id, fill)
        .map(|(bytes, _changeset)| bytes)
}

/// [`set_shape_fill_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it touched.
///
/// **One touch on the shape's `p:spPr` fill slot, for either variant.**
/// [`ShapeFillEdit::None`] writes an explicit `<a:noFill/>` rather than
/// removing the fill child, so both variants write to the same slot and
/// both are equally a change — the distinction that type's own doc comment
/// draws between "paint nothing" and "say nothing" is exactly why the
/// `None` case must record too.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`set_shape_fill_and_reserialize`]'s own — this is that
/// function's body.
pub fn set_shape_fill_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    fill: ShapeFillEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let write = match &fill {
        ShapeFillEdit::Solid { rgb_hex } => match parse_rgb_hex(rgb_hex) {
            Some(normalized) => FillWrite::Solid(rgb_hex_bytes(&normalized)),
            None => {
                return Err(EditError::InvalidFillColor {
                    shape_id,
                    rgb_hex: rgb_hex.clone(),
                });
            }
        },
        ShapeFillEdit::None => FillWrite::NoFill,
    };

    write_shape_fill(pptx_bytes, part_name, shape_id, write)
}

/// Everything a fill write does after deciding WHAT to write: open the
/// package, resolve the shape, check the existing fill is one we may
/// replace, re-emit that one part and reassemble.
///
/// Factored out when `a:gradFill` became writable and a second entry
/// point needed the identical tail. Keeping one copy is what makes the
/// replaceability rule, the ChangeSet record and the schema placement
/// provably the same for every fill kind rather than similar.
fn write_shape_fill(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    write: FillWrite,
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

    {
        let shape = find_shape(&lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        let sp_pr = shape
            .sp_pr
            .as_ref()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        // Read-only, on-demand scan (crate::lift::scan_sp_pr_fill_and_ln's
        // own doc comment: p:spPr's typed/bag split stays exactly what it
        // always was -- this is purely for THIS call's own reject-check,
        // never mutates or caches anything). emit_edited_part's own
        // EditKind::ShapeFill handler independently re-runs this same
        // scan against this same tree to decide placement -- see that
        // function's own doc comment for why calling it twice is safe
        // (deterministic over the same immutable tree) and deliberate
        // (keeps EditKind free of a threaded scan result).
        let (existing_fill, _existing_ln) =
            crate::lift::scan_sp_pr_fill_and_ln(&tree, sp_pr.at.node);
        // **"Could we have written this?", not "which tag is it?"**
        // The rule has always been that this primitive refuses to
        // overwrite a fill it cannot read. That used to mean exactly
        // `a:noFill`/`a:solidFill`, because nothing else was writable.
        // Now that an `a:gradFill` can be written, one whose every part
        // is this crate's own vocabulary holds nothing a rewrite would
        // lose -- and refusing it anyway would make a gradient permanent
        // once applied. See `crate::lift::fill_choice_is_replaceable`.
        if let Some(existing) = existing_fill {
            if !crate::lift::fill_choice_is_replaceable(&tree, existing.at.node, existing.kind) {
                return Err(EditError::UnsupportedExistingFill {
                    shape_id,
                    kind: existing.kind,
                });
            }
        }
    };

    let new_part_bytes = emit_edited_part(&tree, &lifted, shape_id, &EditKind::ShapeFill { write })
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: shape identity resolved during lookup but not during re-emit"
            ),
        })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/fill")))?;
    Ok((final_bytes, changeset))
}

/// **Write one shape's soft edge** — `p:spPr/a:effectLst/a:softEdge`,
/// the effect that feathers a shape's outline into its background.
///
/// **This engine has always PAINTED it** (`xenon_core::theme`'s own
/// `resolve_slide_soft_edges`, `xenon_raster::backend::SoftEdgePaint`)
/// and nothing could ever write one. `a:softEdge` has exactly one
/// attribute, `rad` in EMU, and no colour tier — unlike every other
/// effect in `CT_EffectList`, which is why this primitive takes a bare
/// radius rather than an edit struct.
///
/// `radius_emu: None` REMOVES the soft edge, the same shape
/// [`set_shape_shadow_and_reserialize_recording`](super::shadow::set_shape_shadow_and_reserialize_recording) takes for its own
/// `None`. Every other effect on the shape is carried across untouched
/// — see [`crate::emit::render_effect_lst_bytes`] for why that is worth
/// saying out loud.
///
/// # Errors
///
/// [`EditError::InvalidSoftEdgeRadius`] for a negative radius (ECMA
/// makes `@rad` a `ST_PositiveCoordinate`);
/// [`EditError::UnsupportedExistingEffect`] for a shape carrying an
/// `a:effectDag`, the same refusal the shadow primitive makes and for
/// the same reason; plus the usual lookup, package and XML errors.
pub fn set_shape_soft_edge_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    radius_emu: Option<i64>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if let Some(radius_emu) = radius_emu {
        if radius_emu < 0 {
            return Err(EditError::InvalidSoftEdgeRadius {
                shape_id,
                radius_emu,
            });
        }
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

    {
        let shape = find_shape(&lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        let sp_pr = shape
            .sp_pr
            .as_ref()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        let (_, existing_effect_dag) = crate::lift::scan_sp_pr_effect(&tree, sp_pr.at.node);
        if existing_effect_dag.is_some() {
            return Err(EditError::UnsupportedExistingEffect { shape_id });
        }
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ShapeEffects {
            shadow: ShadowEdit::Untouched,
            soft_edge: match radius_emu {
                Some(radius_emu) => SoftEdgeEdit::Set { radius_emu },
                None => SoftEdgeEdit::Clear,
            },
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during lookup but not during re-emit"
        ),
    })?;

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
        Some(shape_pr_node_path(shape_id, "/effectLst/softEdge")),
    )?;
    Ok((final_bytes, changeset))
}

/// Which solid colour [`set_shape_alpha_and_reserialize_recording`]
/// makes transparent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlphaTarget {
    /// The shape's own fill: `p:spPr/a:solidFill`.
    Fill,
    /// Its outline: `p:spPr/a:ln/a:solidFill`.
    Line,
}

/// **Make one shape's solid fill or outline see-through** -- `a:alpha`
/// on the colour inside `a:solidFill`.
///
/// Written where PowerPoint writes it (asked of PowerPoint: set
/// `Fill.Transparency` and `Line.Transparency`, save, read the XML back):
/// as the LAST child of the colour element, whichever colour element it
/// is, and after any luminance modifiers a theme colour carries --
/// `<a:srgbClr val="CC6633"><a:alpha val="70000"/></a:srgbClr>`,
/// `<a:schemeClr val="accent1"><a:lumMod val="75000"/><a:alpha val="60000"/></a:schemeClr>`.
/// `alpha_pct1000` is OPACITY in thousandths of a percent, so `100_000`
/// is opaque, and that value removes `a:alpha` rather than writing an
/// explicit "fully opaque" (a colour with no `a:alpha` is opaque).
///
/// The value REPLACES the colour's coverage: an existing `a:alpha`,
/// `a:alphaMod` or `a:alphaOff` is removed first, so a caller asking for
/// 40% transparency gets 40% rather than 40% of whatever was there. The
/// colour and every other modifier stay byte-for-byte.
///
/// # Errors
///
/// [`EditError::InvalidAlpha`] outside `0..=100_000`;
/// [`EditError::ShapeHasNoSolidColor`] for a shape with no solid colour
/// of its own in that slot; plus the usual lookup, package and XML
/// errors.
pub fn set_shape_alpha_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    target: AlphaTarget,
    alpha_pct1000: i64,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if !(0..=100_000).contains(&alpha_pct1000) {
        return Err(EditError::InvalidAlpha {
            shape_id,
            alpha_pct1000,
        });
    }
    let (tree, inventory, opc_limits) = open_part_tree(pptx_bytes, part_name)?;
    let mut diags = Vec::new();
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;
    let shape =
        find_shape(&lifted.tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;

    let no_color = || EditError::ShapeHasNoSolidColor {
        shape_id,
        line: target == AlphaTarget::Line,
    };
    let sp_pr = find_child_by_local_name(&tree, shape.at.node, b"spPr").ok_or_else(no_color)?;
    let holder = match target {
        AlphaTarget::Fill => sp_pr,
        AlphaTarget::Line => find_child_by_local_name(&tree, sp_pr, b"ln").ok_or_else(no_color)?,
    };
    let solid = find_child_by_local_name(&tree, holder, b"solidFill").ok_or_else(no_color)?;
    let color = first_child_element(&tree, solid).ok_or_else(no_color)?;

    let new_color = color_with_alpha(&tree, color, alpha_pct1000);
    let new_part_bytes = splice_node(&tree, color, &new_color);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    let leaf = match target {
        AlphaTarget::Fill => "/fill/alpha",
        AlphaTarget::Line => "/line/alpha",
    };
    changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, leaf)))?;
    Ok((final_bytes, changeset))
}

/// One colour element rebuilt with its coverage replaced: the start tag
/// verbatim, every child except `alpha`/`alphaMod`/`alphaOff` verbatim and
/// in order, then `alpha` last -- or nothing at `100_000`, in which case a
/// colour left with no children goes back to the self-closing form
/// PowerPoint itself writes for a plain colour.
fn color_with_alpha(tree: &RawTree, color: usize, alpha_pct1000: i64) -> Vec<u8> {
    let node = tree.node(color);
    let RawKind::Element {
        name,
        empty_form,
        start_tag,
        children,
        ..
    } = &node.kind
    else {
        return tree.bytes(node.span).to_vec();
    };
    let prefix = match name.iter().rposition(|&b| b == b':') {
        Some(colon) => &name[..=colon],
        None => &name[..0],
    };

    let mut inner = Vec::new();
    for &child in children {
        let c = tree.node(child);
        let coverage = matches!(
            &c.kind,
            RawKind::Element { name, .. }
                if matches!(local_name(name), b"alpha" | b"alphaMod" | b"alphaOff")
        );
        if !coverage {
            inner.extend_from_slice(tree.bytes(c.span));
        }
    }
    if alpha_pct1000 < 100_000 {
        inner.push(b'<');
        inner.extend_from_slice(prefix);
        inner.extend_from_slice(format!("alpha val=\"{alpha_pct1000}\"/>").as_bytes());
    }

    // The start tag without its closing `>` or `/>`, so either form can
    // be produced from either source form.
    let tag = tree.bytes(*start_tag);
    let open = if *empty_form {
        tag.strip_suffix(b"/>").unwrap_or(tag).trim_ascii_end()
    } else {
        tag.strip_suffix(b">").unwrap_or(tag)
    };
    let mut out = Vec::with_capacity(tag.len() + inner.len() + name.len() + 4);
    out.extend_from_slice(open);
    if inner.trim_ascii().is_empty() {
        out.extend_from_slice(b"/>");
    } else {
        out.push(b'>');
        out.extend_from_slice(&inner);
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
    }
    out
}
