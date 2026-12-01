//! The title-placeholder path.

use super::group::wrap_part_root;
use super::raw::{merged_content, raw_typed, wrap_element};
use super::text::push_attr;
use crate::tree::{LiftedPart, Shape, ShapeTree};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::RawTree;
use xenon_xml::text::escape_text;

/// One freshly-synthesized `<p:txBody>...</p:txBody>`, exactly one
/// paragraph holding exactly one plain run (`CT_TextBody`: `a:bodyPr`
/// required, `a:p+` required -- the same minimal legal shape
/// [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)'s own `text: Some(_)` branch already
/// builds inline). Factored out into its own small function since
/// [`crate::edit::add_title_and_reserialize`] needs the identical bytes
/// twice over: once nested inside a freshly-synthesized `<p:sp>`
/// ([`synthesize_new_title_placeholder_xml`], below) when the slide has no
/// title placeholder of its own yet, and once standalone, replacing an
/// EXISTING shape's own `p:txBody` wholesale
/// ([`emit_shape_with_replaced_txbody`], below) when it does -- see that
/// function's own doc comment for why REPLACE, not a run/paragraph-level
/// splice. `text` is escaped via [`xenon_xml::text::escape_text`], the
/// same TEXT-CONTENT escape rules every other fresh `<a:t>` in this crate
/// already uses (`emit_run`'s own [`RunEdit::Text`](super::edits_text::RunEdit::Text) arm,
/// [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)'s own `<a:t>`) -- deliberately NOT shared
/// by calling out to [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml) itself, which this
/// slice leaves completely untouched (this crate's own "small, additive,
/// minimal-diff insertion, not a refactor of already-shipped, already-
/// tested code" discipline, [`wrap_part_root`]'s own doc comment).
pub(crate) fn synthesize_new_txbody_xml(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + text.len());
    out.extend_from_slice(b"<p:txBody><a:bodyPr/><a:p><a:r><a:rPr/><a:t>");
    out.extend_from_slice(escape_text(text).as_bytes());
    out.extend_from_slice(b"</a:t></a:r></a:p></p:txBody>");
    out
}

/// Hand-synthesizes one brand-new `<p:sp>...</p:sp>` element's complete
/// byte sequence for a fresh TITLE PLACEHOLDER --
/// [`crate::edit::add_title_and_reserialize`]'s own CREATE branch (the
/// slide has no `p:ph@type="title"` shape of its own yet). Deliberately
/// NOT [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml) with a title `p:ph` bolted on: a real
/// PowerPoint-authored placeholder with no explicit position on the slide
/// carries NO `a:xfrm`/`a:prstGeom` at all -- bare `<p:spPr/>` -- so
/// position/size come from the slide's own layout chain at RENDER time
/// (`xenon_layout::scene::resolve_scene_with_chain`'s own placeholder-
/// inheritance walk), never authored on the slide shape itself.
/// [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)'s own contract is the opposite: `off`/
/// `ext` are BOTH REQUIRED there (that function's own doc comment) --
/// genuinely incompatible shapes, not two configurations of one function.
///
/// ECMA-376 `CT_Shape`'s own child order (`p:nvSpPr`, `p:spPr`, `p:txBody`)
/// is followed exactly, `p:style` omitted (no style-matrix reference for a
/// freshly-synthesized placeholder, the same "v1 leaves this out" posture
/// [`synthesize_new_shape_xml`](super::shape_add::synthesize_new_shape_xml)'s own doc comment states for its own
/// shapes); within `p:nvSpPr`, `p:cNvPr`/`p:cNvSpPr`/`p:nvPr`, in that
/// order (`CT_ShapeNonVisual`) -- `p:cNvSpPr` carries a bare
/// `<a:spLocks noGrp="1"/>`, matching the real PowerPoint-authored
/// convention for a title placeholder's own non-visual locks (confirmed
/// against this repo's own `corpus/00_smoke/one-title.pptx` fixture before
/// writing this function, not assumed); `p:nvPr` holds exactly
/// `<p:ph type="title"/>` -- no `idx` attribute at all, matching both that
/// same fixture's own layout AND slide, and confirmed against
/// `xenon_layout::placeholder`'s own LR-REQ-23 matching code
/// (`match_placeholder_shape`: idx present is the ECMA `Some(u32)` case,
/// distinct from absent -- a title placeholder conventionally omits `idx`
/// entirely, it is not merely `idx="0"`).
///
/// `text` is spliced via [`synthesize_new_txbody_xml`] -- see that
/// function's own doc comment. `name` is always `"Title 1"` --
/// PowerPoint's own actual auto-name for a freshly-inserted title
/// placeholder (confirmed against `corpus/00_smoke/one-title.pptx`), not a
/// caller-configurable field -- [`crate::edit::add_title_and_reserialize`]
/// takes no `NewShapeSpec`-style name override (see that function's own
/// "Scope, precisely" section).
/// `ph_type` is the LAYOUT's own title spelling (`"title"` or
/// `"ctrTitle"` -- `crate::edit::TITLE_PH_TYPES`), mirrored onto the
/// slide's new placeholder.
///
/// **Mirrored rather than hardcoded, because inheritance binds by
/// type.** A slide placeholder takes its position and size from a
/// LAYOUT placeholder of the same `p:ph@type`; writing `"title"` onto a
/// slide whose layout offers only `ctrTitle` produces a placeholder
/// bound to nothing, which renders unpositioned rather than erroring.
/// Two thirds of the real decks measured for
/// `crate::edit::TITLE_PH_TYPES` have exactly that layout.
pub(crate) fn synthesize_new_title_placeholder_xml(
    cnvpr_id: u32,
    ph_type: &str,
    text: &str,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(160 + ph_type.len() + text.len());
    out.extend_from_slice(b"<p:sp><p:nvSpPr><p:cNvPr");
    push_attr(&mut out, b"id", cnvpr_id.to_string().as_bytes());
    push_attr(&mut out, b"name", b"Title 1");
    out.extend_from_slice(
        b"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"",
    );
    out.extend_from_slice(ph_type.as_bytes());
    out.extend_from_slice(b"\"/></p:nvPr></p:nvSpPr><p:spPr/>");
    out.extend_from_slice(&synthesize_new_txbody_xml(text));
    out.extend_from_slice(b"</p:sp>");
    out
}

/// One EXISTING `p:sp`'s own bytes with `p:txBody` replaced wholesale --
/// [`crate::edit::add_title_and_reserialize`]'s "slide already has its own
/// title placeholder" branch (see that function's own doc comment for why
/// REPLACE rather than a run/paragraph-level splice). `p:nvSpPr`
/// (captured in `shape.unknown`, never a typed field any entry point in
/// this module tracks -- the exact same "not itself an edit target on any
/// path in this module" reach `emit_shape_run_edit`'s own doc comment
/// already establishes) and `p:spPr` (verbatim, when present) are both
/// left completely untouched; `p:txBody` is the ONLY child this function
/// ever changes.
///
/// Unlike `emit_shape_run_edit`, this never fails: there is no run/
/// paragraph identity to resolve, only a whole-body substitution, so
/// `p:txBody`'s own ORIGINAL ordinal is reused when the shape already had
/// one (a like-for-like swap, not a new sibling -- any bag content
/// anchored to it stays correctly anchored) and `ordinal: None` when it
/// did not (`CT_Shape`'s own `txBody` is `minOccurs="0"` -- the "just
/// maybe empty" case this whole branch exists for almost always still HAS
/// a `p:txBody` wrapping an empty paragraph, but a real, schema-legal
/// `p:sp` with none at all is handled the same "new children never
/// attract anchors" way `emit_sp_tree_with_appended_shape`'s own doc
/// comment already establishes -- `p:txBody` is `CT_Shape`'s own LAST
/// child position, so appending it last via `ordinal: None` is correct
/// schema order regardless).
pub(crate) fn emit_shape_with_replaced_txbody(
    tree: &RawTree,
    shape: &Shape,
    new_txbody_bytes: Vec<u8>,
) -> Vec<u8> {
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    items.push(RawTypedChild {
        ordinal: shape.body.as_ref().map(|b| b.at.ordinal),
        bytes: new_txbody_bytes,
    });
    wrap_element(tree, shape.at.node, &merged_content(&items, &shape.unknown))
}

/// `p:spTree` (title-placeholder update-in-place path): every existing
/// top-level shape verbatim EXCEPT the one at `target_index`, whose bytes
/// are replaced wholesale by `new_shape_bytes`
/// ([`emit_shape_with_replaced_txbody`]'s own output). Same top-level-only
/// reach as `emit_sp_tree_with_appended_shape`/
/// `emit_sp_tree_with_duplicated_shape`: title placeholders are always
/// direct `p:spTree` children (ECMA `CT_GroupShape`'s own
/// `EG_ShapeGroupElements` choice carries no `p:nvPr`/`p:ph` at all --
/// confirmed against `xenon_layout::placeholder`'s own module doc comment,
/// "placeholders are direct p:spTree children ... never nested inside a
/// p:grpSp", before writing this), so no `p:grpSp` descent is needed here.
///
/// The replaced child keeps its ORIGINAL ordinal ([`raw_typed`]'s own
/// `Some(at.ordinal)`, left untouched by the `.bytes` overwrite below) --
/// a like-for-like substitution at the position the target shape already
/// occupies, not a new sibling, so any bag entry anchored to that exact
/// ordinal still re-anchors correctly ([`merged_content`]'s own anchor-
/// preserving contract). `target_index` out of range for
/// `shape_tree.shapes` is a caller-invariant violation, never expected in
/// practice (the same "already resolved before this call" contract
/// [`clone_shape_with_new_id`](super::shape_duplicate::clone_shape_with_new_id)'s own caller already keeps) -- handled as a
/// total no-op ([`Vec::get_mut`]'s own `None` case) rather than panicking
/// (REL-REQ-5), not surfaced as an `Option`/`Result` the way a caller-
/// facing identity lookup would be, since `target_index` is never itself a
/// caller-supplied value on this path (unlike every OTHER top-level entry
/// point's own `shape_id`) -- [`crate::edit::add_title_and_reserialize`]
/// derives it from ITS OWN locate step immediately before this call.
fn emit_sp_tree_with_replaced_top_level_shape(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    target_index: usize,
    new_shape_bytes: Vec<u8>,
) -> Vec<u8> {
    let mut items: Vec<RawTypedChild> = shape_tree
        .shapes
        .iter()
        .map(|node| raw_typed(tree, node.at()))
        .collect();
    if let Some(slot) = items.get_mut(target_index) {
        slot.bytes = new_shape_bytes;
    }
    wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    )
}

/// The title-placeholder update-in-place path's own top-level entry point
/// -- mirrors [`emit_part_with_new_group`](super::group::emit_part_with_new_group)/[`emit_part_with_ungrouped_group`](super::group::emit_part_with_ungrouped_group)'s
/// own identical wrap-up ([`wrap_part_root`]).
///
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, same caller invariant every other top-level entry point in
/// this module already states.
pub fn emit_part_with_replaced_top_level_shape(
    tree: &RawTree,
    lifted: &LiftedPart,
    target_index: usize,
    new_shape_bytes: Vec<u8>,
) -> Vec<u8> {
    let sp_tree_bytes = emit_sp_tree_with_replaced_top_level_shape(
        tree,
        &lifted.tree,
        target_index,
        new_shape_bytes,
    );
    wrap_part_root(tree, lifted, sp_tree_bytes)
}
