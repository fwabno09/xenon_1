//! The shape-shadow splice: `a:effectLst`, shadow and soft edge.

use super::adjust::node_local_name;
use super::edits_shape::{ShadowEdit, ShadowWrite, SoftEdgeEdit};
use super::fill::sp_pr_children;
use super::raw::{raw_bytes, wrap_element};
use super::text::push_attr;
use xenon_xml::rawtree::RawTree;

/// `<a:outerShdw blurRad="…" dist="…" dir="…"><a:srgbClr val="…"><a:alpha
/// val="…"/></a:srgbClr></a:outerShdw>` — ECMA-376 `CT_OuterShadowEffect`'s
/// own attribute order (`blurRad`, `dist`, `dir`), one `EG_ColorChoice`
/// child (always `a:srgbClr` here — this primitive's only writable color
/// choice, the same "one flat color, no theme/scheme/system choice" scope
/// [`render_solid_fill_bytes`](super::fill::render_solid_fill_bytes)'s own doc comment already states one schema
/// level over) wrapping an unconditional `a:alpha` — see
/// [`ShadowWrite::alpha_pct1000`]'s own doc comment for why this is never
/// omitted the way `render_fill_bytes`'s sibling fields sometimes are:
/// `alpha_pct1000` is a required field on
/// [`crate::edit::ShapeShadowEdit`], not an independently optional one, so
/// there is no "caller never asked for this" case to distinguish from "the
/// caller asked for the ECMA default" — every call writes the child.
fn render_outer_shdw_bytes(write: ShadowWrite) -> Vec<u8> {
    let mut out = Vec::with_capacity(112);
    out.extend_from_slice(b"<a:outerShdw");
    push_attr(&mut out, b"blurRad", write.blur_emu.to_string().as_bytes());
    push_attr(&mut out, b"dist", write.dist_emu.to_string().as_bytes());
    push_attr(
        &mut out,
        b"dir",
        write.direction_60kdeg.to_string().as_bytes(),
    );
    out.push(b'>');
    out.extend_from_slice(br#"<a:srgbClr val=""#);
    out.extend_from_slice(&write.rgb_hex);
    out.extend_from_slice(br#""><a:alpha val=""#);
    out.extend_from_slice(write.alpha_pct1000.to_string().as_bytes());
    out.extend_from_slice(br#""/></a:srgbClr></a:outerShdw>"#);
    out
}

/// `<a:effectLst>` wrapping [`render_outer_shdw_bytes`], or nothing at all
/// — [`crate::edit::set_shape_shadow_and_reserialize`]'s own `Option`
/// dichotomy ([`crate::edit::ShapeShadowEdit`]'s own doc comment: `None`
/// means the `EG_EffectProperties` slot's own ABSENCE, not a written
/// value) realized as bytes: `None` in, empty `Vec` out. [`emit_sp_pr_effect`]
/// relies on this emptiness directly — splicing zero bytes at a "replace"
/// position deletes that child from the output, and splicing zero bytes at
/// an "insert" position is a true no-op, so one splice walk handles every
/// one of "replace with a shadow", "remove an existing one", "insert a
/// fresh one", and "nothing to do" without a separate branch per case (see
/// that function's own doc comment).
/// `CT_EffectList`'s own `xsd:sequence`, which is what decides where a
/// freshly-written effect goes among the ones already there.
const EFFECT_ORDER: &[&[u8]] = &[
    b"blur",
    b"fillOverlay",
    b"glow",
    b"innerShdw",
    b"outerShdw",
    b"prstShdw",
    b"reflection",
    b"softEdge",
];

/// Where one effect element sits in [`EFFECT_ORDER`]; anything
/// unrecognized sorts after all of them, which is where `a:extLst`-ish
/// future content belongs anyway.
fn effect_rank(local: Option<&[u8]>) -> usize {
    local
        .and_then(|name| EFFECT_ORDER.iter().position(|e| *e == name))
        .unwrap_or(EFFECT_ORDER.len())
}

/// `<a:softEdge rad="…"/>`.
fn render_soft_edge_bytes(radius_emu: i64) -> Vec<u8> {
    format!(r#"<a:softEdge rad="{radius_emu}"/>"#).into_bytes()
}

/// `a:effectLst`'s own content, rebuilt around whichever slots this
/// edit writes.
///
/// **This used to be shadow-only, and that was a quiet data loss.** The
/// previous version rendered the whole element from one `ShadowWrite`,
/// so setting a shadow on a shape that already carried an `a:softEdge`,
/// an `a:glow` or a `a:reflection` DELETED it. No op could write those,
/// so nothing in this engine could reach the bug -- but authored decks
/// carry them all the time, and `set_shape_shadow` on such a shape threw
/// them away. (The loss detector did report it, which is the system
/// working; the edit was still wrong.) Now every effect this edit does
/// not name is carried across verbatim.
///
/// Existing children keep their document ORDER rather than being
/// re-sorted: a conformant document already has them in sequence, and
/// re-emitting a non-conformant one in a different order would be a
/// change this op was not asked to make and the loss contract would
/// rightly flag. A freshly-written effect, having no position of its
/// own, lands at its [`EFFECT_ORDER`] rank among the others.
///
/// Empty output means "no `a:effectLst` at all" -- clearing the last
/// effect removes the element rather than leaving `<a:effectLst/>`,
/// which is what the shadow primitive's own `None` has always done.
fn render_effect_lst_bytes(
    tree: &RawTree,
    existing: Option<usize>,
    shadow: ShadowEdit,
    soft_edge: SoftEdgeEdit,
) -> Vec<u8> {
    // (rank, bytes) in the order they will be emitted.
    let mut kept: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut saw_shadow = false;
    let mut saw_soft_edge = false;

    if let Some(effect_lst) = existing {
        for &child in sp_pr_children(tree, effect_lst) {
            let local = node_local_name(tree, child);
            let rank = effect_rank(local);
            match local {
                Some(b"outerShdw") => {
                    saw_shadow = true;
                    match shadow {
                        ShadowEdit::Untouched => kept.push((rank, raw_bytes(tree, child))),
                        ShadowEdit::Clear => {}
                        ShadowEdit::Set(w) => kept.push((rank, render_outer_shdw_bytes(w))),
                    }
                }
                Some(b"softEdge") => {
                    saw_soft_edge = true;
                    match soft_edge {
                        SoftEdgeEdit::Untouched => kept.push((rank, raw_bytes(tree, child))),
                        SoftEdgeEdit::Clear => {}
                        SoftEdgeEdit::Set { radius_emu } => {
                            kept.push((rank, render_soft_edge_bytes(radius_emu)));
                        }
                    }
                }
                _ => kept.push((rank, raw_bytes(tree, child))),
            }
        }
    }

    // Anything this edit SETS that was not already there goes in at its
    // own rank, before the first sibling that schema-follows it.
    let mut insert = |rank: usize, bytes: Vec<u8>| {
        let at = kept
            .iter()
            .position(|(r, _)| *r > rank)
            .unwrap_or(kept.len());
        kept.insert(at, (rank, bytes));
    };
    if let ShadowEdit::Set(w) = shadow {
        if !saw_shadow {
            insert(effect_rank(Some(b"outerShdw")), render_outer_shdw_bytes(w));
        }
    }
    if let SoftEdgeEdit::Set { radius_emu } = soft_edge {
        if !saw_soft_edge {
            insert(
                effect_rank(Some(b"softEdge")),
                render_soft_edge_bytes(radius_emu),
            );
        }
    }

    if kept.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(b"<a:effectLst>");
    for (_, bytes) in &kept {
        out.extend_from_slice(bytes);
    }
    out.extend_from_slice(b"</a:effectLst>");
    out
}

/// `p:spPr`'s own `EG_EffectProperties` slot ([`EditKind::ShapeShadow`](super::edit_kind::EditKind::ShapeShadow)) —
/// the effect-level counterpart of [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill)/[`emit_sp_pr_ln`](super::line::emit_sp_pr_ln)'s
/// own splices, the schema slot immediately after `a:ln` (ECMA's own fixed
/// sequence, [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill)'s own doc comment: `xfrm?, geometry?,
/// fill?, ln?, EG_EffectProperties?, …`). **Bypasses `p:spPr`'s own
/// typed/bag partition entirely**, walking [`sp_pr_children`] directly, the
/// identical reason [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill)/[`emit_sp_pr_ln`](super::line::emit_sp_pr_ln)'s own doc
/// comments each give in full: typing `a:effectLst` permanently on
/// [`crate::tree::SpPr`] would remove it from [`crate::tree::SpPr::unknown`]
/// for every part this crate ever lifts, not just the ones this primitive
/// touches.
///
/// [`crate::lift::scan_sp_pr_effect`] locates the existing `a:effectLst`
/// (if any) among `sp_pr_node`'s own raw children; this function substitutes
/// [`render_effect_lst_bytes`]'s own output for that one child's original
/// span when found, or splices it in immediately after `a:ln`'s own child —
/// or, when `a:ln` itself is absent, immediately after the fill choice's own
/// child (both located via the same [`crate::lift::scan_sp_pr_fill_and_ln`]
/// scan [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill) already uses one slot over) — when not found.
/// `write: None` against an absent `a:effectLst` degrades to splicing in
/// zero bytes at that same computed position: a true byte-for-byte no-op,
/// not a special case ([`render_effect_lst_bytes`]'s own doc comment).
///
/// **Known limitation, stated honestly (the same class of gap
/// [`emit_sp_pr_fill`](super::fill::emit_sp_pr_fill)/[`emit_sp_pr_ln`](super::line::emit_sp_pr_ln)'s own doc comments already flag one
/// slot each up the sequence):** when a fresh `a:effectLst` is being
/// inserted, `a:ln` AND the fill choice are BOTH absent, and `p:spPr`
/// nonetheless carries unmodeled trailing content that schema-follows
/// `EG_EffectProperties` (`a:scene3d`/`a:sp3d`/`a:extLst`), this function
/// has no marker to splice ahead of and falls back to appending at the very
/// end of `p:spPr`'s own children — schema-backwards exactly when that
/// specific trailing content exists. Out of scope to close in this slice
/// for the identical reason already given one level up; every test this
/// function ships avoids exercising that specific combination.
///
/// A pre-existing `a:effectDag` in this same slot is never reached here at
/// all — [`crate::edit::set_shape_shadow_and_reserialize`] rejects that
/// case with [`crate::edit::EditError::UnsupportedExistingEffect`] before
/// ever calling [`emit_edited_part`](super::part::emit_edited_part), for both `Some`/`None` requests alike
/// (that function's own doc comment). This function stays total rather than
/// re-deriving that guard (REL-REQ-5): were it somehow reached anyway
/// (a caller-invariant violation, never expected in practice), an
/// `a:effectDag` child is simply replayed verbatim like any other untouched
/// sibling — [`crate::lift::scan_sp_pr_effect`]'s own second return value is
/// deliberately not even threaded into this function's own signature, since
/// nothing here needs to branch on it.
pub(super) fn emit_sp_pr_effect(
    tree: &RawTree,
    sp_pr_node: usize,
    shadow: ShadowEdit,
    soft_edge: SoftEdgeEdit,
) -> Option<Vec<u8>> {
    let (existing_effect_lst, _existing_effect_dag) =
        crate::lift::scan_sp_pr_effect(tree, sp_pr_node);
    let replace_node = existing_effect_lst.map(|e| e.node);
    let new_bytes = render_effect_lst_bytes(tree, replace_node, shadow, soft_edge);

    let (existing_fill, existing_ln) = crate::lift::scan_sp_pr_fill_and_ln(tree, sp_pr_node);
    let insert_after_node = existing_ln
        .as_ref()
        .map(|l| l.at.node)
        .or_else(|| existing_fill.as_ref().map(|f| f.at.node));

    let mut out = Vec::with_capacity(new_bytes.len() + 128);
    let mut placed = false;
    for &child in sp_pr_children(tree, sp_pr_node) {
        if Some(child) == replace_node {
            out.extend_from_slice(&new_bytes);
            placed = true;
            continue;
        }
        out.extend_from_slice(&raw_bytes(tree, child));
        if !placed && replace_node.is_none() && Some(child) == insert_after_node {
            out.extend_from_slice(&new_bytes);
            placed = true;
        }
    }
    if !placed {
        out.extend_from_slice(&new_bytes);
    }
    Some(wrap_element(tree, sp_pr_node, &out))
}
