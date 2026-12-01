//! The duplicate-shape path: a copy of a shape, picture or graphic frame
//! under a new id.

use super::part::csld_typed_items;
use super::raw::{merged_content, raw_typed, wrap_element};
use super::text::{original_run_props_content, push_attr, wrap_run_props};
use crate::object_id::ObjectId;
use crate::tree::{GraphicFrame, LiftedPart, Picture, Shape, ShapeNode, ShapeTree};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::{RawKind, RawTree, Span};

/// The first ELEMENT child of `node`'s own document-order `children` list
/// -- skips whitespace-only text, comments, PIs, etc. that may sit before
/// the first real element child (this repo's own `corpus/00_smoke`
/// fixtures are pretty-printed with exactly this kind of insignificant
/// inter-element whitespace, confirmed by inspection before writing this
/// function, not assumed -- a blind `children[0]` would be wrong against
/// them).
///
/// Relies on ECMA-376's own FIXED content model rather than a namespace-
/// aware name match: `CT_Shape`/`CT_Connector`'s own `p:nvSpPr`/
/// `p:nvCxnSpPr`, and `CT_ShapeNonVisual`/`CT_ConnectorNonVisual`'s own
/// `p:cNvPr`, are each unconditionally the very FIRST child in their
/// respective parent's fixed sequence (no preceding choice group, no
/// optionality) -- so "first element child" already IS "the `p:nvSpPr`/
/// `p:nvCxnSpPr`, then `p:cNvPr`" for any schema-conformant `p:sp`/
/// `p:cxnSp`, without duplicating or exposing `xenon_model::lift`'s own
/// private `NsIndex`/`find_child` namespace-resolution machinery (module-
/// private to that file; reusing it here would mean either building a
/// second, standalone `NsIndex` just for this one lookup, or widening
/// that file's own visibility purely to serve this module).
///
/// **Honest limitation**, matching this crate's own established posture
/// for comparable defensive edge cases: an adversarially malformed
/// `p:sp`/`p:cxnSp` that violates this fixed ordering (e.g. an
/// out-of-schema element placed before `p:nvSpPr`) could make this
/// function locate the wrong node entirely. This is never expected
/// against a shape the model already successfully typed as
/// [`ShapeNode::Shape`]/[`ShapeNode::Connector`] in the first place --
/// `xenon_model::lift`'s own `mine_cnvpr` already proved a real,
/// name-matched `p:cNvPr` exists somewhere inside this exact element, by
/// namespace-aware search, or the shape would never have lifted as typed
/// at all -- but that guarantee does not, by itself, prove this
/// function's own weaker POSITIONAL re-finding of it lands on the same
/// node for a document violating ECMA's own fixed order. See
/// [`clone_shape_with_new_id`]'s own doc comment for how this function's
/// `None` case surfaces.
fn first_element_child(tree: &RawTree, node: usize) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children
        .iter()
        .copied()
        .find(|&c| matches!(tree.node(c).kind, RawKind::Element { .. }))
}

/// Rebuild one element's own START-TAG bytes around a single substituted
/// attribute (`attr_name` -> `new_value`) -- the generalized form of what
/// used to be `build_cnvpr_start_tag`'s own hardcoded-to-`id` body, pulled
/// out once a second caller ([`clone_picture_with_new_id`]'s own
/// `a:blip@r:embed` rewrite, the shape-lifecycle duplicate path's own
/// p:pic slice) needed the IDENTICAL "walk the ORIGINAL element's own
/// attrs in document order, substitute the one being changed, pass every
/// other attribute through unchanged in its original position; a touched
/// attribute not found among the original attrs at all is appended at the
/// end" mechanism against a DIFFERENT attribute name -- the same posture
/// `build_run_props_start_tag`/`build_xfrm_start_tag` already
/// establish for their own, differently-shaped attribute sets. `name` is
/// read straight back out of the ORIGINAL element's own tag-name bytes
/// (`RawKind::Element::name`), never hardcoded -- correct even under a
/// non-default namespace-prefix binding, not just the conventional `p:`/
/// `r:`. See `build_run_props_start_tag`'s own doc comment for the
/// shared double-quoting/no-per-attribute-span caveats, which apply here
/// unchanged.
///
/// Every attribute OTHER than `attr_name` is passed through byte-for-byte
/// untouched -- for [`build_cnvpr_start_tag`]'s own `p:cNvPr@id` rewrite
/// this is what keeps `@name` verbatim (see
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own doc comment for
/// why the clone keeps its original `p:cNvPr@name`, unlike `@id`); for
/// [`clone_picture_with_new_id`]'s own `a:blip@r:embed` rewrite this is
/// what keeps `@cstate`/any other authored `a:blip` attribute untouched
/// too.
///
/// Always produces a tag ending in a bare `>` (never self-closing `/>`)
/// -- same contract as `build_run_props_start_tag`/
/// `build_xfrm_start_tag`, for the same reason ([`wrap_run_props`]'s
/// own caller has its own separate, correct answer for the closing
/// convention).
fn build_start_tag_with_replaced_attr(
    tree: &RawTree,
    elem_node: usize,
    attr_name: &[u8],
    new_value: &[u8],
) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (same defensive posture as wrap_element's own
        // branch), but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };
    let mut seen = false;
    let mut out = Vec::with_capacity(64);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        if attr.name == attr_name {
            seen = true;
            push_attr(&mut out, attr_name, new_value);
        } else {
            push_attr(&mut out, &attr.name, &attr.value_raw);
        }
    }
    if !seen {
        push_attr(&mut out, attr_name, new_value);
    }
    out.push(b'>');
    out
}

/// Rebuild `p:cNvPr`'s own START-TAG bytes around a substituted `id`
/// attribute -- [`crate::edit::duplicate_shape_and_reserialize`]'s own
/// attribute-rewrite. Thin, `id`-specific wrapper over
/// [`build_start_tag_with_replaced_attr`] -- see that function's own doc
/// comment for the shared mechanism this and [`clone_picture_with_new_id`]'s
/// own `a:blip@r:embed` rewrite both build on.
fn build_cnvpr_start_tag(tree: &RawTree, elem_node: usize, new_id: u32) -> Vec<u8> {
    build_start_tag_with_replaced_attr(tree, elem_node, b"id", new_id.to_string().as_bytes())
}

/// Clones one `p:sp`/`p:cxnSp`'s own complete byte span verbatim,
/// substituting only its `p:cNvPr@id` attribute for `new_cnvpr_id` --
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own byte-for-byte-
/// except-the-id copy (see that function's own doc comment for the full
/// "why @id alone, not @name too" reasoning). `shape` may be either
/// [`ShapeNode`] variant that wraps a [`Shape`] (`Shape` itself or
/// `Connector`) -- both share the identical "`p:cNvPr` is the first
/// element child of the first element child" structural shape ECMA gives
/// `CT_ShapeNonVisual`/`CT_ConnectorNonVisual` alike, see
/// [`first_element_child`]'s own doc comment -- so this function needs no
/// branch on which of the two `shape` actually came from.
///
/// Splices directly at the SOURCE SPAN level (`p:cNvPr`'s own original
/// span, substituted for its freshly-rebuilt bytes, everything else in
/// `shape`'s own span reproduced byte-for-byte from `tree.bytes`) rather
/// than through [`emit_children`](xenon_xml::emit::emit_children)'s typed-child anchor merge every other
/// splice in this module uses: `p:cNvPr` is not itself a typed child at
/// any level this crate's own model captures with a [`ChildRef`](crate::tree::ChildRef)/ordinal
/// (it sits inside `p:nvSpPr`/`p:nvCxnSpPr`, wholesale bag-preserved
/// content -- [`Shape::cnvpr_id`]/[`Shape::name`] are MINED COPIES of its
/// two attributes, not a captured position -- see [`Shape`]'s own doc
/// comment). A direct span splice needs no typed/anchor bookkeeping at
/// all for the untouched remainder of `shape`'s own subtree, and is
/// exactly as precise: [`xenon_xml::rawtree::RawTree`]'s own span-tiling
/// invariant (that module's own doc comment: "start tag + children + end
/// tag reproduce the element byte-for-byte") guarantees `p:cNvPr`'s own
/// span sits entirely within `shape`'s own span, so slicing `shape`'s
/// span around it and splicing in the rebuilt bytes reproduces every
/// other byte of `shape` (all of `p:spPr`, `p:txBody`, `p:style`, every
/// other `p:nvSpPr` child, …) exactly as authored, whatever it contains,
/// typed or not.
///
/// `None` only when [`first_element_child`] fails to reach a real
/// `p:cNvPr` start tag at all -- see that function's own doc comment for
/// the honest, adversarial-input-only limitation this carries; never
/// expected against a shape the model already typed successfully.
pub(crate) fn clone_shape_with_new_id(
    tree: &RawTree,
    shape: &Shape,
    new_cnvpr_id: u32,
) -> Option<Vec<u8>> {
    let nv_node = first_element_child(tree, shape.at.node)?;
    let cnvpr_node = first_element_child(tree, nv_node)?;

    let start_tag = build_cnvpr_start_tag(tree, cnvpr_node, new_cnvpr_id);
    let content = original_run_props_content(tree, cnvpr_node);
    let new_cnvpr_bytes = wrap_run_props(tree, cnvpr_node, &start_tag, &content);

    let shape_span = tree.node(shape.at.node).span;
    let cnvpr_span = tree.node(cnvpr_node).span;
    let before = tree.bytes(Span {
        start: shape_span.start,
        end: cnvpr_span.start,
    });
    let after = tree.bytes(Span {
        start: cnvpr_span.end,
        end: shape_span.end,
    });

    let mut out = Vec::with_capacity(before.len() + new_cnvpr_bytes.len() + after.len());
    out.extend_from_slice(before);
    out.extend_from_slice(&new_cnvpr_bytes);
    out.extend_from_slice(after);
    Some(out)
}

/// The SECOND element child of `node` -- [`first_element_child`]'s own
/// "skip whitespace-only text/comments/PIs" reasoning, one position
/// further. [`clone_picture_with_new_id`]'s own sole caller: ECMA's fixed
/// `CT_Picture` sequence (`p:nvPicPr, p:blipFill, p:spPr, p:style?,
/// p:extLst?` -- `p:nvPicPr` unconditionally first, no preceding choice
/// group, same shape [`first_element_child`]'s own doc comment already
/// leans on for `p:cNvPr`) makes `p:blipFill` unconditionally the second
/// element child of a schema-conformant `p:pic`, without needing a
/// namespace-aware search any more than `first_element_child` itself does.
fn second_element_child(tree: &RawTree, node: usize) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children
        .iter()
        .copied()
        .filter(|&c| matches!(tree.node(c).kind, RawKind::Element { .. }))
        .nth(1)
}

/// Clones one `p:pic`'s own complete byte span verbatim, substituting its
/// `p:cNvPr@id` for `new_cnvpr_id` (the identical mechanism
/// [`clone_shape_with_new_id`] already established one function above --
/// `p:nvPicPr`/`p:cNvPr` sit in the same "first element child of the
/// first element child" position `CT_PictureNonVisual`/
/// `CT_ShapeNonVisual` alike both fix) and, when `new_embed_rid` is
/// `Some`, ALSO substituting `p:blipFill/a:blip@r:embed` for that freshly
/// minted relationship id -- see
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own doc comment for
/// exactly when a caller passes `Some` (a real, resolvable prior
/// relationship row this crate can clone) vs. `None` (no `a:blip@r:embed`
/// at all, or one that does not resolve in the part's own `.rels` file --
/// nothing real to mint from, so the clone keeps the ORIGINAL, unchanged
/// id, exactly like every other untouched byte in its own span).
///
/// **Every other byte of the picture -- `p:cNvPicPr`/`p:nvPr`,
/// `p:blipFill`'s own `@cstate`/`a:grayscl`/`a:srcRect`/fill-mode
/// children, `p:spPr`, `p:style`, everything -- is reproduced byte-for-
/// byte from the original, whether or not `new_embed_rid` is `Some`.**
/// The `r:embed` rewrite reuses [`build_start_tag_with_replaced_attr`]
/// against `a:blip`'s own attribute list directly, so `a:blip`'s other
/// attributes (`cstate`, …) and children (`a:grayscl`, …) survive
/// untouched, the same "substitute exactly one attribute, keep everything
/// else" contract [`build_cnvpr_start_tag`] already keeps for `p:cNvPr`.
///
/// **Honest limitation, stated plainly**: the `r:embed` lookup matches the
/// literal attribute name bytes `r:embed` -- the conventional
/// `xmlns:r="…/relationships"` prefix binding every real `corpus/
/// 00_smoke/*.pptx` fixture and this crate's own `build_hlink_click_bytes`
/// already assume elsewhere in this exact module, not a full namespace-
/// aware resolution the way [`crate::lift::mine_blip_rels`]'s own READ-side
/// lookup performs. A `p:pic` whose `a:blip` binds the relationships
/// namespace to some OTHER prefix would have its `r:embed`-shaped
/// attribute reproduced untouched (not rewritten) rather than mis-rewritten
/// -- inert on the rare adversarial input this could ever matter for, not
/// silently wrong, but real enough to name rather than silently assume
/// away.
///
/// `None` only when [`first_element_child`] fails to reach a real
/// `p:cNvPr` start tag, or (only when `new_embed_rid` is `Some`)
/// [`second_element_child`]/[`first_element_child`] fail to reach a real
/// `a:blip` start tag under `p:blipFill` -- the same honest,
/// adversarial-input-only limitation [`clone_shape_with_new_id`]'s own
/// doc comment already states for `p:cNvPr`; never expected against a
/// picture the model already typed as [`ShapeNode::Picture`] with a
/// mined `image_rel` in the first place.
pub(crate) fn clone_picture_with_new_id(
    tree: &RawTree,
    picture: &Picture,
    new_cnvpr_id: u32,
    new_embed_rid: Option<&str>,
) -> Option<Vec<u8>> {
    let nv_node = first_element_child(tree, picture.at.node)?;
    let cnvpr_node = first_element_child(tree, nv_node)?;

    let cnvpr_start_tag = build_cnvpr_start_tag(tree, cnvpr_node, new_cnvpr_id);
    let cnvpr_content = original_run_props_content(tree, cnvpr_node);
    let new_cnvpr_bytes = wrap_run_props(tree, cnvpr_node, &cnvpr_start_tag, &cnvpr_content);

    let pic_span = tree.node(picture.at.node).span;
    let cnvpr_span = tree.node(cnvpr_node).span;

    let Some(fresh_rid) = new_embed_rid else {
        // Single splice -- p:cNvPr@id alone, exactly clone_shape_with_new_id's
        // own one-splice shape.
        let before = tree.bytes(Span {
            start: pic_span.start,
            end: cnvpr_span.start,
        });
        let after = tree.bytes(Span {
            start: cnvpr_span.end,
            end: pic_span.end,
        });
        let mut out = Vec::with_capacity(before.len() + new_cnvpr_bytes.len() + after.len());
        out.extend_from_slice(before);
        out.extend_from_slice(&new_cnvpr_bytes);
        out.extend_from_slice(after);
        return Some(out);
    };

    // Two independent splices this round -- p:cNvPr@id (under p:nvPicPr,
    // p:pic's own FIRST child) and a:blip@r:embed (under p:blipFill,
    // p:pic's own SECOND child) -- p:cNvPr always precedes a:blip in
    // document order, so the final byte layout is a fixed five-way
    // concatenation: before-cnvpr / new-cnvpr / between / new-blip /
    // after-blip.
    let blip_fill_node = second_element_child(tree, picture.at.node)?;
    let blip_node = first_element_child(tree, blip_fill_node)?;

    let blip_start_tag =
        build_start_tag_with_replaced_attr(tree, blip_node, b"r:embed", fresh_rid.as_bytes());
    let blip_content = original_run_props_content(tree, blip_node);
    let new_blip_bytes = wrap_run_props(tree, blip_node, &blip_start_tag, &blip_content);

    let blip_span = tree.node(blip_node).span;

    let before_cnvpr = tree.bytes(Span {
        start: pic_span.start,
        end: cnvpr_span.start,
    });
    let between = tree.bytes(Span {
        start: cnvpr_span.end,
        end: blip_span.start,
    });
    let after_blip = tree.bytes(Span {
        start: blip_span.end,
        end: pic_span.end,
    });

    let mut out = Vec::with_capacity(
        before_cnvpr.len()
            + new_cnvpr_bytes.len()
            + between.len()
            + new_blip_bytes.len()
            + after_blip.len(),
    );
    out.extend_from_slice(before_cnvpr);
    out.extend_from_slice(&new_cnvpr_bytes);
    out.extend_from_slice(between);
    out.extend_from_slice(&new_blip_bytes);
    out.extend_from_slice(after_blip);
    Some(out)
}

/// Clones one `p:graphicFrame`'s own complete byte span verbatim,
/// substituting only its `p:cNvPr@id` attribute for `new_cnvpr_id` --
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own `p:graphicFrame`
/// arm, this slice's own addition alongside the pre-existing `p:sp`/
/// `p:cxnSp`/`p:pic` targets. `p:nvGraphicFramePr`/`p:cNvPr` sit in the
/// identical "first element child of the first element child" position
/// `CT_GraphicalObjectFrame`'s own fixed sequence gives
/// (`p:nvGraphicFramePr` unconditionally first; `p:cNvPr`
/// unconditionally `CT_GraphicalObjectFrameNonVisual`'s own first child,
/// ahead of `p:cNvGraphicFramePr`/`p:nvPr`) -- the same shape
/// [`first_element_child`]'s own doc comment already leans on for
/// `p:cNvPr` under `p:sp`/`p:pic` alike -- so this reuses the exact SAME
/// single-splice mechanism [`clone_shape_with_new_id`] already
/// established two functions above, just against a [`GraphicFrame`]
/// rather than a [`Shape`]. A dedicated function rather than
/// generalizing [`clone_shape_with_new_id`] itself over a bare node
/// index: this module's own established precedent is one small clone fn
/// per shape KIND ([`clone_shape_with_new_id`] for `p:sp`/`p:cxnSp`,
/// [`clone_picture_with_new_id`] for `p:pic`), each typed to its own
/// caller's actual [`ShapeNode`] variant rather than one generalized
/// helper every caller threads a raw index through.
///
/// **No second splice, unlike [`clone_picture_with_new_id`].** A
/// `p:graphicFrame` mints no relationship of its own here -- its
/// internals (`a:graphic/a:graphicData`, including whatever `r:id`s a
/// chart/SmartArt/OLE payload nests inside it) stay entirely
/// bag-preserved and untouched, reproduced byte-for-byte exactly like
/// `p:pic`'s own `p:blipFill` is when `new_embed_rid` is `None` -- see
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own doc comment for
/// why a `p:graphicFrame` target never touches a `.rels` file at all
/// (unlike `p:pic`'s own single, well-precedented `a:blip@r:embed` case,
/// a graphic frame's relationship shape varies per kind with no single
/// well-defined extraction this crate's own P0 subset types -- so this
/// primitive does not attempt one, the same "clone verbatim, mint
/// nothing you cannot name" posture as every other unaddressed child).
///
/// `None` only when [`first_element_child`] fails to reach a real
/// `p:cNvPr` start tag at all -- the same honest, adversarial-input-only
/// limitation [`clone_shape_with_new_id`]'s own doc comment states; never
/// expected against a frame the model already typed as
/// [`ShapeNode::GraphicFrame`].
pub(crate) fn clone_graphic_frame_with_new_id(
    tree: &RawTree,
    frame: &GraphicFrame,
    new_cnvpr_id: u32,
) -> Option<Vec<u8>> {
    let nv_node = first_element_child(tree, frame.at.node)?;
    let cnvpr_node = first_element_child(tree, nv_node)?;

    let start_tag = build_cnvpr_start_tag(tree, cnvpr_node, new_cnvpr_id);
    let content = original_run_props_content(tree, cnvpr_node);
    let new_cnvpr_bytes = wrap_run_props(tree, cnvpr_node, &start_tag, &content);

    let frame_span = tree.node(frame.at.node).span;
    let cnvpr_span = tree.node(cnvpr_node).span;
    let before = tree.bytes(Span {
        start: frame_span.start,
        end: cnvpr_span.start,
    });
    let after = tree.bytes(Span {
        start: cnvpr_span.end,
        end: frame_span.end,
    });

    let mut out = Vec::with_capacity(before.len() + new_cnvpr_bytes.len() + after.len());
    out.extend_from_slice(before);
    out.extend_from_slice(&new_cnvpr_bytes);
    out.extend_from_slice(after);
    Some(out)
}

/// `p:spTree` (duplicate-insert path): every existing top-level shape,
/// wrapped verbatim in original document order, plus `new_shape_bytes`
/// (the already-cloned sibling, one of [`clone_shape_with_new_id`]'s/
/// [`clone_picture_with_new_id`]'s/[`clone_graphic_frame_with_new_id`]'s
/// own output, matching whichever kind `shape_id` resolved to) inserted
/// immediately after the ORIGINAL element identified by `shape_id` --
/// `ordinal: None` on the inserted [`RawTypedChild`] ("new children never
/// attract anchors", the same shape
/// `emit_sp_tree_with_appended_shape`'s own single `items.push` already
/// uses); the difference here is ARRAY POSITION, not the ordinal value
/// itself -- [`emit_children`](xenon_xml::emit::emit_children) emits typed children in exactly the array
/// order it is handed (its own doc comment: "typed children in model
/// order"), so inserting the clone right after the original's own array
/// entry, rather than always at the very end, is what actually makes it
/// land as the original's own next sibling in the output bytes.
///
/// **v1 scope boundary** (see
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own doc comment):
/// TOP-LEVEL `p:sp`/`p:cxnSp`/`p:pic`/`p:graphicFrame` only, as of the
/// slice that added `p:graphicFrame` alongside the pre-existing three --
/// this function never looks inside any `p:grpSp` at all, so a `shape_id`
/// that only resolves nested inside a group (or to a `p:grpSp` itself,
/// top-level or not -- still open, see that function's own doc comment)
/// is `None` here, exactly like "not found".
///
/// `None` when `shape_id` does not resolve to a top-level `Shape`/
/// `Connector`/`Picture`/`GraphicFrame` node.
fn emit_sp_tree_with_duplicated_shape(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    new_shape_bytes: Vec<u8>,
) -> Option<Vec<u8>> {
    let after = shape_tree.shapes.iter().position(|node| {
        matches!(node, ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id)
            || matches!(node, ShapeNode::Picture(p) if p.id == shape_id)
            || matches!(node, ShapeNode::GraphicFrame(gf) if gf.id == shape_id)
    })?;
    let mut items: Vec<RawTypedChild> = shape_tree
        .shapes
        .iter()
        .map(|node| raw_typed(tree, node.at()))
        .collect();
    items.insert(
        after + 1,
        RawTypedChild {
            ordinal: None,
            bytes: new_shape_bytes,
        },
    );
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// The duplicate path's own top-level entry point -- the sibling of
/// [`emit_edited_part`](super::part::emit_edited_part)/[`emit_part_with_appended_shape`](super::shape_add::emit_part_with_appended_shape)/
/// [`emit_part_with_deleted_shape`](super::shape_delete::emit_part_with_deleted_shape) this module's own top-of-file doc
/// comment and [`crate::edit::duplicate_shape_and_reserialize`]'s own doc
/// comment both promise: the SAME 3-level wrap-up (`p:spTree` ->
/// `p:cSld` -> the root `p:sld` element) every other top-level entry
/// point in this module already performs, calling
/// [`emit_sp_tree_with_duplicated_shape`] at the bottom.
///
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, same caller invariant every other top-level entry point in
/// this module already states. `None` exactly when
/// [`emit_sp_tree_with_duplicated_shape`] itself returns `None`.
pub fn emit_part_with_duplicated_shape(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    new_shape_bytes: Vec<u8>,
) -> Option<Vec<u8>> {
    let sp_tree_bytes =
        emit_sp_tree_with_duplicated_shape(tree, &lifted.tree, shape_id, new_shape_bytes)?;
    let csld_items = csld_typed_items(tree, lifted, sp_tree_bytes);
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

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
    Some(out)
}
