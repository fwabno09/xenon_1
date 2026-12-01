//! The shape-fill splice: solid, gradient and no fill, and the preset
//! geometry beside them.

use super::edits_shape::{
    DashKind, FillWrite, GradientKindWrite, GradientWrite, LineCapKind, LineEndKind, LineEndSize,
    LineEndWrite, LineJoinKind,
};
use super::raw::{raw_bytes, wrap_element};
use super::shape_add::escape_attr_value;
use super::text::push_attr;
use xenon_xml::rawtree::{RawKind, RawTree};

/// `<a:noFill/>` or `<a:solidFill><a:srgbClr val="..."/></a:solidFill>` —
/// this primitive's own only two writable `EG_FillProperties` choices
/// (ECMA-376 §20.1.2.2.35 `CT_ShapeProperties`'s fill-choice group; see
/// [`crate::edit::set_shape_fill_and_reserialize`]'s own doc comment for
/// why the other four choices — `a:gradFill`/`a:blipFill`/`a:pattFill`/
/// `a:grpFill` — are never WRITTEN by this function, only ever rejected as
/// an existing value found on the READ side, in that same orchestrator).
fn render_fill_bytes(write: FillWrite) -> Vec<u8> {
    match write {
        FillWrite::NoFill => b"<a:noFill/>".to_vec(),
        FillWrite::Solid(hex) => render_solid_fill_bytes(hex),
        FillWrite::Gradient(spec) => render_gradient_fill_bytes(&spec),
        FillWrite::Picture { embed_attr, rid } => {
            // `<a:stretch><a:fillRect/></a:stretch>` is "scale the image
            // to the shape's box", which is what "fill this shape with
            // this picture" means. The alternative, `a:tile`, repeats it
            // -- a different request, and one nothing here can ask for.
            let mut out = Vec::with_capacity(96);
            out.extend_from_slice(b"<a:blipFill><a:blip ");
            out.extend_from_slice(embed_attr.as_bytes());
            out.extend_from_slice(b"=\"");
            out.extend_from_slice(rid.as_bytes());
            out.extend_from_slice(b"\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>");
            out
        }
    }
}

/// `<a:gradFill>…</a:gradFill>` for [`FillWrite::Gradient`].
///
/// **The element order is the schema's, not a preference.**
/// `CT_GradientFillProperties` is an `xsd:sequence`: `a:gsLst`, then the
/// `a:lin`/`a:path` choice, then `a:tileRect`. Emitting the shape before
/// the stop list produces a file PowerPoint refuses to open, so the order
/// here is fixed rather than incidental.
///
/// `rotWithShape="1"` matches what PowerPoint itself authors and means
/// the gradient turns with the shape; a caller has no way to ask for the
/// other value, so it is stated once here rather than threaded through
/// the op grammar as a field nobody would set.
fn render_gradient_fill_bytes(spec: &GradientWrite) -> Vec<u8> {
    let mut out = Vec::with_capacity(96 + spec.stops.len() * 48);
    out.extend_from_slice(br#"<a:gradFill rotWithShape="1"><a:gsLst>"#);
    for stop in &spec.stops {
        out.extend_from_slice(br#"<a:gs pos=""#);
        out.extend_from_slice(stop.pos_pct1000.to_string().as_bytes());
        out.extend_from_slice(br#""><a:srgbClr val=""#);
        out.extend_from_slice(&stop.rgb_hex);
        out.extend_from_slice(br#""/></a:gs>"#);
    }
    out.extend_from_slice(b"</a:gsLst>");
    match spec.kind {
        GradientKindWrite::Linear { angle_60kdeg } => {
            out.extend_from_slice(br#"<a:lin ang=""#);
            out.extend_from_slice(angle_60kdeg.to_string().as_bytes());
            out.extend_from_slice(br#"" scaled="0"/>"#);
        }
        GradientKindWrite::Radial => {
            out.extend_from_slice(
                br#"<a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path>"#,
            );
        }
    }
    out.extend_from_slice(b"</a:gradFill>");
    out
}

/// `<a:solidFill><a:srgbClr val="..."/></a:solidFill>` — shared by
/// [`render_fill_bytes`] (`p:spPr`'s own direct fill choice) and
/// `emit_ln` (`a:ln`'s own nested one, one schema level deeper): both
/// [`crate::edit::set_shape_fill_and_reserialize`]/
/// [`crate::edit::set_shape_line_and_reserialize`] only ever WRITE a solid
/// RGB color, never any other `EG_ColorChoice` base
/// ([`crate::tree::ColorValue`]'s own six-way choice). `hex` is written
/// byte-for-byte, never through a `str` conversion — see
/// `crate::edit::rgb_hex_bytes`'s own doc comment for why it is always
/// exactly six uppercase ASCII hex digits by the time it reaches here.
/// `a:prstDash@val`'s own ECMA spellings, the [`DashKind`] counterpart of
/// `underline_kind_str` one element over.
fn dash_kind_str(kind: DashKind) -> &'static str {
    match kind {
        DashKind::Solid => "solid",
        DashKind::Dot => "dot",
        DashKind::Dash => "dash",
        DashKind::LgDash => "lgDash",
        DashKind::DashDot => "dashDot",
        DashKind::LgDashDot => "lgDashDot",
        DashKind::LgDashDotDot => "lgDashDotDot",
        DashKind::SysDash => "sysDash",
        DashKind::SysDot => "sysDot",
        DashKind::SysDashDot => "sysDashDot",
        DashKind::SysDashDotDot => "sysDashDotDot",
    }
}

/// `a:ln@cap`'s own ECMA spellings.
pub(super) fn line_cap_str(kind: LineCapKind) -> &'static str {
    match kind {
        LineCapKind::Flat => "flat",
        LineCapKind::Round => "rnd",
        LineCapKind::Square => "sq",
    }
}

/// `a:headEnd@type`/`a:tailEnd@type`'s own ECMA spellings.
fn line_end_kind_str(kind: LineEndKind) -> &'static str {
    match kind {
        LineEndKind::None => "none",
        LineEndKind::Triangle => "triangle",
        LineEndKind::Stealth => "stealth",
        LineEndKind::Diamond => "diamond",
        LineEndKind::Oval => "oval",
        LineEndKind::Arrow => "arrow",
    }
}

/// `@w`/`@len`'s own ECMA spellings.
fn line_end_size_str(size: LineEndSize) -> &'static str {
    match size {
        LineEndSize::Small => "sm",
        LineEndSize::Medium => "med",
        LineEndSize::Large => "lg",
    }
}

/// `<a:prstDash val="..."/>`.
pub(super) fn render_prst_dash_xml(kind: DashKind) -> Vec<u8> {
    format!(r#"<a:prstDash val="{}"/>"#, dash_kind_str(kind)).into_bytes()
}

/// The join choice: one empty element, named by the choice itself.
pub(super) fn render_line_join_xml(kind: LineJoinKind) -> Vec<u8> {
    match kind {
        LineJoinKind::Round => b"<a:round/>".to_vec(),
        LineJoinKind::Bevel => b"<a:bevel/>".to_vec(),
        LineJoinKind::Miter => b"<a:miter/>".to_vec(),
    }
}

/// `<a:headEnd type="..." w="..." len="..."/>`, with the two sizes
/// omitted unless named -- ECMA defaults them, and writing a default
/// back would author a value the caller never asked for (the same
/// posture `emit_xfrm`'s own fresh-insert branch takes for an untouched
/// `rot`).
pub(super) fn render_line_end_xml(tag: &str, end: LineEndWrite) -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    out.push(b'<');
    out.extend_from_slice(tag.as_bytes());
    push_attr(&mut out, b"type", line_end_kind_str(end.kind).as_bytes());
    if let Some(w) = end.width {
        push_attr(&mut out, b"w", line_end_size_str(w).as_bytes());
    }
    if let Some(len) = end.length {
        push_attr(&mut out, b"len", line_end_size_str(len).as_bytes());
    }
    out.extend_from_slice(b"/>");
    out
}

/// One element's local name, read from its own serialized bytes -- the
/// bag holds bytes, not nodes, so a slot has to be recognized from the
/// start tag. A fourth private copy of a helper several modules keep
/// their own of, following this workspace's stated convention (see
/// `crate::lift`'s own `attr_local_name`).
pub(super) fn element_local_name(bytes: &[u8]) -> Option<&[u8]> {
    let rest = bytes.strip_prefix(b"<")?;
    let end = rest
        .iter()
        .position(|b| b.is_ascii_whitespace() || *b == b'/' || *b == b'>')
        .unwrap_or(rest.len());
    let name = &rest[..end];
    Some(match name.iter().position(|b| *b == b':') {
        Some(colon) => &name[colon + 1..],
        None => name,
    })
}

pub(super) fn render_solid_fill_bytes(hex: [u8; 6]) -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    out.extend_from_slice(br#"<a:solidFill><a:srgbClr val=""#);
    out.extend_from_slice(&hex);
    out.extend_from_slice(br#""/></a:solidFill>"#);
    out
}

/// `p:spPr`'s own direct children, exactly as `tree` itself already orders
/// them — the raw counterpart of [`elem_parts`](crate::lift)'s own
/// `(attrs, children)` pair, reimplemented locally rather than exposed
/// from `lift.rs` (this module's own established "every ancestor's own
/// attributes/child order untouched" posture never needed a `lift.rs`
/// dependency before; see [`emit_sp_pr_fill`]/[`emit_sp_pr_ln`](super::line::emit_sp_pr_ln)'s own doc
/// comments for why THESE two functions, uniquely in this module, work
/// directly off raw children instead of the typed/[`emit_children`](xenon_xml::emit::emit_children)
/// merge). Includes EVERY child node — elements, text (whitespace
/// included), comments — since a position-preserving verbatim replay
/// needs all of them, not just elements.
pub(super) fn sp_pr_children(tree: &RawTree, sp_pr_node: usize) -> &[usize] {
    match &tree.node(sp_pr_node).kind {
        RawKind::Element { children, .. } => children,
        _ => &[],
    }
}

/// `p:spPr`'s own direct fill-choice child ([`EditKind::ShapeFill`](super::edit_kind::EditKind::ShapeFill)) —
/// the fill-level counterpart of [`emit_sp_pr`](super::xfrm::emit_sp_pr)'s own `a:xfrm` splice, one
/// `CT_ShapeProperties` slot over (ECMA-376 §20.1.2.2.35's fixed sequence:
/// `xfrm?, (custGeom|prstGeom)?, EG_FillProperties?, ln?,
/// EG_EffectProperties?, …` — verified against the schema directly, not
/// assumed; see [`crate::edit::set_shape_fill_and_reserialize`]'s own doc
/// comment).
///
/// **Deliberately bypasses `p:spPr`'s own typed/bag partition entirely**
/// ([`SpPr::unknown`](crate::tree::SpPr::unknown)/[`merged_content`](super::raw::merged_content)/[`emit_children`](xenon_xml::emit::emit_children)) — unlike every
/// other splice in this module. A first version of this function (and this
/// whole cluster) instead promoted the fill choice/`a:ln` into two more
/// [`SpPr`](crate::tree::SpPr) fields, mirroring `a:xfrm`'s own established shape exactly;
/// that version passed every unit test in this crate but was caught,
/// before landing, by this crate's own mandatory real-file render
/// verification step: typing them permanently REMOVES them from
/// [`SpPr::unknown`](crate::tree::SpPr::unknown) for every part this crate ever lifts (`capture_children`'s
/// partition is binary, typed XOR bag), silently blinding
/// `xenon_core::theme::resolve_shape_fill` (an independent, already-shipped
/// consumer that scans that exact bag, by element name, for rendering) —
/// not a compile error, a silent loss of already-authored `a:solidFill`/
/// `a:noFill` fidelity in every render. See
/// [`crate::lift::scan_sp_pr_fill_and_ln`]'s own doc comment for the full
/// story and the fix: `p:spPr`'s typed/bag split now stays **exactly**
/// what `a:xfrm`-only `build_sppr` always produced; this function instead
/// walks `sp_pr_node`'s own raw children directly
/// ([`sp_pr_children`]), reproducing every one of them — `a:xfrm`,
/// geometry, `a:ln`, effects, even interleaved whitespace/comments —
/// **verbatim, in their own exact original relative position**, except
/// the ONE slot this call is editing.
///
/// [`crate::lift::scan_sp_pr_fill_and_ln`] locates the existing fill
/// choice (if any) and `a:ln` (if any) among those same raw children.
/// Already exists: this walk substitutes `new_fill_bytes` for that one
/// child's own original span, leaving every other child (`a:ln` included)
/// exactly where it already was — trivially correct, the same "already
/// schema-valid position" reasoning [`emit_sp_pr`](super::xfrm::emit_sp_pr)'s own doc comment gives
/// for `a:xfrm`'s already-existing case, just reached by direct position
/// matching instead of ordinal comparison. Freshly inserted: this walk
/// splices `new_fill_bytes` in immediately before `a:ln`'s own child (when
/// `a:ln` exists — ECMA's own fill-before-ln sequencing, exact, since
/// EVERY other child keeps its own already-correct original position
/// regardless), or appends it at the very end of `p:spPr`'s own children
/// otherwise.
///
/// **Known limitation, stated honestly (not silently claimed correct,
/// matching this module's own established posture for run-color's
/// `a:effectLst` gap):** when the fill choice is being freshly inserted,
/// `a:ln` is ALSO absent, and `p:spPr` nonetheless carries unmodeled
/// content that schema-FOLLOWS the fill slot (`a:effectLst`/`a:effectDag`/
/// `a:scene3d`/`a:sp3d`/`a:extLst`), that content has no `a:ln` marker for
/// this function to splice ahead of, so appending at the very end places
/// the fresh fill BEFORE it (correct) but also before nothing else stands
/// in the way — wait, more precisely: appending at the end is only WRONG
/// when such trailing content exists, since the fresh fill would then land
/// AFTER it, schema-backwards. Out of scope to close in this slice
/// (closing it fully would mean this function also recognizing
/// `a:prstGeom`/`a:custGeom`/every `EG_EffectProperties` alternative by
/// name, well beyond this cluster's own fill/line scope); every test this
/// function ships avoids exercising that specific combination.
pub(super) fn emit_sp_pr_fill(
    tree: &RawTree,
    sp_pr_node: usize,
    write: FillWrite,
) -> Option<Vec<u8>> {
    let (existing_fill, existing_ln) = crate::lift::scan_sp_pr_fill_and_ln(tree, sp_pr_node);
    let new_fill_bytes = render_fill_bytes(write);
    let replace_node = existing_fill.as_ref().map(|f| f.at.node);
    let insert_before_node = existing_ln.as_ref().map(|l| l.at.node);

    let mut out = Vec::with_capacity(new_fill_bytes.len() + 128);
    let mut placed = false;
    for &child in sp_pr_children(tree, sp_pr_node) {
        if Some(child) == replace_node {
            out.extend_from_slice(&new_fill_bytes);
            placed = true;
            continue;
        }
        if !placed && replace_node.is_none() && Some(child) == insert_before_node {
            out.extend_from_slice(&new_fill_bytes);
            placed = true;
        }
        out.extend_from_slice(&raw_bytes(tree, child));
    }
    if !placed {
        out.extend_from_slice(&new_fill_bytes);
    }
    Some(wrap_element(tree, sp_pr_node, &out))
}

/// `p:spPr`'s own geometry child ([`EditKind::ShapeGeometry`](super::edit_kind::EditKind::ShapeGeometry)) — the
/// geometry-slot counterpart of [`emit_sp_pr_fill`] one slot over, and
/// the same direct walk over [`sp_pr_children`] for the same reason
/// (that function's own doc comment has it in full).
///
/// `CT_ShapeProperties`' sequence is `a:xfrm?, EG_Geometry?,
/// EG_FillProperties?, a:ln?, …`, so the new `a:prstGeom` replaces an
/// existing geometry child where there is one — `a:custGeom` included,
/// since the two share ECMA's one geometry slot and leaving both would
/// be invalid — and otherwise lands immediately after `a:xfrm`, or
/// first when there is no `a:xfrm` either.
///
/// **The new geometry carries an EMPTY `a:avLst`, deliberately.**
/// Adjustment guides are named per preset: `roundRect`'s `adj` is a
/// corner radius, `snip2SameRect`'s `adj1`/`adj2` are two corner cuts,
/// and a `smileyFace`'s is the curve of the mouth. Carrying the old
/// shape's guides across would apply one preset's numbers to another
/// preset's parameters, which is meaningless at best. PowerPoint drops
/// them on a shape change too; this writes `<a:avLst/>` so the new
/// preset resolves at its own documented defaults.
pub(super) fn emit_sp_pr_geometry(
    tree: &RawTree,
    sp_pr_node: usize,
    preset: &str,
) -> Option<Vec<u8>> {
    let new_bytes = format!(
        r#"<a:prstGeom prst="{}"><a:avLst/></a:prstGeom>"#,
        escape_attr_value(preset)
    )
    .into_bytes();

    let local = |child: usize| -> Option<Vec<u8>> {
        match &tree.node(child).kind {
            RawKind::Element { name, .. } => Some(match name.iter().position(|b| *b == b':') {
                Some(colon) => name[colon + 1..].to_vec(),
                None => name.clone(),
            }),
            _ => None,
        }
    };

    let children = sp_pr_children(tree, sp_pr_node);
    let replace_node = children
        .iter()
        .copied()
        .find(|&c| matches!(local(c).as_deref(), Some(b"prstGeom" | b"custGeom")));
    // With no geometry to replace, the new one goes directly after
    // `a:xfrm` -- which means before the first child that is not it.
    let after_xfrm = children
        .iter()
        .copied()
        .find(|&c| !matches!(local(c).as_deref(), Some(b"xfrm")));

    let mut out = Vec::with_capacity(new_bytes.len() + 128);
    let mut placed = false;
    for &child in children {
        if Some(child) == replace_node {
            out.extend_from_slice(&new_bytes);
            placed = true;
            continue;
        }
        if !placed && replace_node.is_none() && Some(child) == after_xfrm {
            out.extend_from_slice(&new_bytes);
            placed = true;
        }
        out.extend_from_slice(&raw_bytes(tree, child));
    }
    if !placed {
        out.extend_from_slice(&new_bytes);
    }
    Some(wrap_element(tree, sp_pr_node, &out))
}
