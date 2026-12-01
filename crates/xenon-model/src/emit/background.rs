//! The background path: a slide's `p:bg`.

use super::raw::{merged_content, raw_bytes, wrap_element};
use crate::tree::LiftedPart;
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::{RawTree, Span};

/// Synthesize `p:bgPr`'s own complete bytes (ECMA-376 `CT_BackgroundProperties`)
/// for [`crate::edit::set_slide_background_and_reserialize`] -- the
/// slide-background counterpart of [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)'s own
/// "hand-synthesize fresh bytes, no source span to slice" posture (this
/// module's own top-of-file doc comment: every OTHER emit function here
/// re-slices an EXISTING `tree.node()` span; a slide background's own
/// fill choice, like a freshly-created shape, has no typed sub-model this
/// crate lifts to mutate through, so its replacement bytes are built
/// fresh instead).
///
/// The v1 write surface ([`crate::edit::SlideBackgroundEdit`]) only ever
/// produces one of TWO minimal, complete `EG_FillProperties` choices:
/// `rgb_hex: Some(hex)` writes `<a:solidFill><a:srgbClr val="{hex}"/></a:solidFill>`
/// -- the identical `a:solidFill`/`a:srgbClr` byte shape `emit_run_props`
/// already writes for a run's own color, one tree level up (`hex` is
/// assumed already validated/normalized to six uppercase hex digits by
/// the caller, `crate::edit::parse_rgb_hex`'s own contract, so this
/// function does no validation of its own); `rgb_hex: None` writes a bare
/// `<a:noFill/>` (ECMA `CT_NoFillProperties`, itself empty). Never
/// `a:gradFill`/`a:blipFill`/`a:pattFill`, and never `p:bgPr`'s own
/// optional `a:effectLst`/`a:effectDag` children or `@shadeToTitle`
/// attribute (all omitted entirely -- ECMA marks every one of them
/// `minOccurs="0"`/optional, so omitting them is valid, not lossy,
/// against a freshly-written background) -- the same "no fill or line
/// color/width" v1 simplicity precedent
/// [`crate::edit::add_shape_and_reserialize`]'s own "Scope, precisely"
/// section already sets for a freshly-created shape's own `p:spPr`.
pub(crate) fn synthesize_bg_pr_xml(rgb_hex: Option<&str>) -> Vec<u8> {
    match rgb_hex {
        Some(hex) => {
            format!(r#"<p:bgPr><a:solidFill><a:srgbClr val="{hex}"/></a:solidFill></p:bgPr>"#)
                .into_bytes()
        }
        None => b"<p:bgPr><a:noFill/></p:bgPr>".to_vec(),
    }
}

/// The slide-background write path's own top-level entry point --
/// [`crate::edit::set_slide_background_and_reserialize`]'s own doc
/// comment promises a `p:cSld`-level sibling of [`emit_edited_part`](super::part::emit_edited_part)/
/// [`emit_part_with_appended_shape`](super::shape_add::emit_part_with_appended_shape)/[`emit_part_with_reordered_shape`](super::reorder::emit_part_with_reordered_shape):
/// unlike every other entry point in this module (which all reach INTO
/// `p:spTree`, this crate's every other write primitive's own shared
/// target), this is the first to touch `p:cSld`'s OWN direct children
/// instead -- `p:bg` (ECMA `CT_Background`), a SIBLING of `p:spTree`, not
/// a descendant of it (see [`crate::tree::LiftedPart::bg`]'s own doc
/// comment).
///
/// **Infallible**, the same "no `Option`-failure case" reasoning
/// [`emit_part_with_appended_shape`](super::shape_add::emit_part_with_appended_shape)'s own doc comment already gives, for
/// a related but distinct reason: `p:bg`'s presence and identity are
/// already fully known from `lifted.bg` (captured once, at LIFT time, by
/// [`crate::lift::lift_part`] itself, per that field's own doc comment)
/// -- unlike a shape/run edit, which must re-resolve `shape_id` through a
/// fresh recursive walk at EMIT time and can therefore (in an
/// unreachable-in-practice, caller-invariant-violation case) fail to
/// re-find what mutation time already found, this path never re-searches
/// `tree` for anything at all: `lifted.bg`'s own `Some`/`None` state IS
/// the complete answer to "does `p:bg` already exist", carried forward
/// unchanged from lift time to this call, with nothing in between that
/// could invalidate it.
///
/// Two cases, mirroring [`emit_sp_pr`](super::xfrm::emit_sp_pr)'s own pre-existing-vs-fresh-`a:xfrm`
/// split one level down:
///
/// **`lifted.bg` is `Some` (a `p:bg` already exists)**: [`wrap_element`]
/// reuses `p:bg`'s own original start/end tag bytes verbatim -- so
/// `@showMasterBg`, if authored, round-trips untouched, the same "no
/// ancestor's own attributes are ever touched by this module" principle
/// [`wrap_element`]'s own doc comment already states, applied here to the
/// element whose CONTENT (not attributes) this call replaces -- with its
/// ENTIRE content (whichever of `p:bgPr`/`p:bgRef` was there before, plus
/// anything else, though ECMA's own `CT_Background` choice group allows
/// nothing else) replaced wholesale by `new_bg_pr_bytes`. Deliberately a
/// wholesale content replacement, not a merge: ECMA's own
/// `EG_BackgroundProperties`/`CT_Background` choice group means "the
/// slide has a solid/no-fill background now" is never expressible as a
/// partial edit of whatever fill (or `p:bgRef`) was there before -- see
/// [`crate::edit::SlideBackgroundEdit::None`]'s own doc comment for the
/// `p:bgRef`-removal case this covers.
///
/// **`lifted.bg` is `None` (no `p:bg` at all yet)**: mirrors
/// [`emit_sp_pr`](super::xfrm::emit_sp_pr)'s own fresh-`a:xfrm`-insert bypass exactly, one level up
/// the tree -- the generic [`merged_content`]/[`xenon_xml::emit::emit_children`]
/// anchor merge cannot place a freshly-inserted (`ordinal: None`) typed
/// child BEFORE `p:spTree`'s own `AtStart`-anchored bag content (every
/// real `p:cSld` bag entry that predates this call was captured against a
/// world where `p:spTree` was the ONLY typed child at ordinal 0 -- see
/// [`crate::lift::lift_part`]'s own doc comment on this), so this
/// function bypasses that merge for exactly this one case: a fresh
/// `<p:bg><p:bgPr>...</p:bgPr></p:bg>` (ECMA requires `p:bg`, when
/// present, to be `p:cSld`'s own FIRST child, before `p:spTree` --
/// `CT_CommonSlideData`'s fixed sequence `bg?, spTree, custDataLst?,
/// controls?, extLst?`) is prepended directly, ahead of `p:spTree` and
/// `p:cSld`'s own original untyped content replayed verbatim in its own
/// original order via [`merged_content`] called with `p:spTree` as the
/// merge's only typed item -- there is nothing else to merge it against,
/// since (with no `p:bg` present) `p:spTree` was, and remains, `p:cSld`'s
/// only OTHER typed child, at the same ordinal 0 it always had.
pub fn emit_part_with_bg(tree: &RawTree, lifted: &LiftedPart, new_bg_pr_bytes: Vec<u8>) -> Vec<u8> {
    let sp_tree_item = RawTypedChild {
        ordinal: Some(lifted.tree.at.ordinal),
        bytes: raw_bytes(tree, lifted.tree.at.node),
    };

    let csld_bytes = match lifted.bg {
        Some(bg_ref) => {
            let bg_bytes = wrap_element(tree, bg_ref.node, &new_bg_pr_bytes);
            let mut items = vec![
                RawTypedChild {
                    ordinal: Some(bg_ref.ordinal),
                    bytes: bg_bytes,
                },
                sp_tree_item,
            ];
            items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
            wrap_element(
                tree,
                lifted.csld.node,
                &merged_content(&items, &lifted.csld_unknown),
            )
        }
        None => {
            let mut content =
                Vec::with_capacity(new_bg_pr_bytes.len() + "<p:bg></p:bg>".len() + 64);
            content.extend_from_slice(b"<p:bg>");
            content.extend_from_slice(&new_bg_pr_bytes);
            content.extend_from_slice(b"</p:bg>");
            let sp_tree_only = [sp_tree_item];
            content.extend_from_slice(&merged_content(&sp_tree_only, &lifted.csld_unknown));
            wrap_element(tree, lifted.csld.node, &content)
        }
    };

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Same prolog/epilog XML-declaration preservation as
    // emit_edited_part's own tail -- see that function's own doc comment
    // for the full SPEC-03 IO-REQ-7 citation; applied identically here,
    // not re-derived.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    out
}
