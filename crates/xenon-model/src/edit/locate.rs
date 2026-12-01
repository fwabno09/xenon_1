//! Finding the thing an edit is aimed at -- a shape, a run, a paragraph,
//! a node -- in a lifted part.

use super::error::EditError;
use super::slide_add::local_name;
use crate::object_id::ObjectId;
use crate::tree::{Paragraph, Run, RunProps, Shape, ShapeNode, ShapeTree, SpPr, Xfrm};
use xenon_xml::rawtree::{RawKind, RawTree};

/// Recursive shape lookup: `p:sp`/`p:cxnSp` at any nesting depth inside
/// zero or more `p:grpSp` ancestors. An earlier slice restricted this to
/// top-level shapes only ("nested inside a `p:grpSp` is out of scope");
/// this task closes that limitation.
///
/// Single pre-order, document-order pass over `shapes`: for each node in
/// turn, a direct `Shape`/`Connector` match returns immediately; a
/// [`ShapeNode::Group`] recurses into its own `children` (in the same
/// document order) before moving to the next sibling — the exact traversal
/// shape [`crate::index::ModelIndex::build`]'s own `walk` helper and
/// `xenon_layout::scene`'s own group-walking code already use elsewhere in
/// this codebase, matched here rather than inventing a different order.
/// [`ShapeNode`] ids are unique within a lifted part
/// (`lift::Ctx::alloc_id`'s own `seen` check), so there is never more than
/// one node this function could match — the traversal order only affects
/// how many comparisons finding it costs, never which one is found.
/// The transform-bearing property bag of whichever node carries
/// `shape_id`, for the ops that edit `a:xfrm` — a `Shape`/`Connector`'s own
/// `p:spPr`, or a `Group`'s own `p:grpSpPr`.
///
/// **Why this exists separately from [`find_shape_mut`].** `find_shape_mut`
/// returns `&mut Shape`, so it structurally cannot address a `p:grpSp`: it
/// recurses THROUGH a group to reach a `Shape` inside one, but never
/// matches the group node itself. That made a group's own ObjectId
/// *diagnosable but not mutable* — `xenon_layout::geometry::
/// resolve_shape_rects` emits a rect for the group itself (`id: g.id`), so
/// `detect_off_slide` could report an off-slide diagnostic against a group,
/// and `xenon_core`'s own `find_shape_by_hex` resolved that id fine, but
/// the edit underneath then failed [`EditError::ShapeNotFound`]. The
/// engine was emitting a `move_shape` hint that its own public mutation API
/// could not act on.
///
/// Both node kinds hold the same [`SpPr`] type (`Shape::sp_pr` and
/// `GroupShape::grp_sp_pr` are both `Option<SpPr>`), and
/// [`crate::lift::lift_part`]'s `build_xfrm` does not distinguish the two
/// contexts, so one `&mut Option<SpPr>` serves both callers with no
/// per-kind branching above this point.
///
/// **`a:chOff`/`a:chExt` are safe across this widening**, which is the one
/// thing that could have gone silently wrong: a group's xfrm is
/// `CT_GroupTransform2D` and carries the child-coordinate-space pair that a
/// shape's `CT_Transform2D` never has. `emit::emit_xfrm` already preserves
/// them verbatim and unconditionally (it was written defensively for
/// adversarial `p:spPr` input, and that same path is the *expected* case
/// here), so moving a group rewrites only `a:off` and leaves the
/// child-space mapping untouched — which is exactly the semantics a move
/// needs, since children are positioned relative to `chOff`/`chExt`.
pub(super) fn find_transform_container_mut(
    shapes: &mut [ShapeNode],
    shape_id: ObjectId,
) -> Option<&mut Option<SpPr>> {
    for node in shapes.iter_mut() {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => {
                return Some(&mut s.sp_pr);
            }
            // A picture's `p:spPr` is the same `SpPr` a shape's is, with
            // the same `a:xfrm` in it, so it is moved, resized, turned and
            // flipped by the same code. It was left out here, which made
            // every picture in a deck immovable: the ops that delete, copy
            // and reorder one already worked, and the one that puts it
            // somewhere else answered "no shape with id ...".
            ShapeNode::Picture(p) if p.id == shape_id => {
                return Some(&mut p.sp_pr);
            }
            ShapeNode::Group(g) => {
                if g.id == shape_id {
                    return Some(&mut g.grp_sp_pr);
                }
                if let Some(found) = find_transform_container_mut(&mut g.children, shape_id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// The `p:xfrm` slot of the `p:graphicFrame` whose id is `shape_id`, at
/// any nesting depth inside groups -- the transform container a frame has
/// instead of a `p:spPr` ([`find_transform_container_mut`] covers the
/// rest). A frame is a table, a chart or a diagram; without this it could
/// be deleted or copied but never moved.
pub(super) fn find_frame_xfrm_mut(
    shapes: &mut [ShapeNode],
    shape_id: ObjectId,
) -> Option<&mut Option<Xfrm>> {
    for node in shapes.iter_mut() {
        match node {
            ShapeNode::GraphicFrame(gf) if gf.id == shape_id => return Some(&mut gf.xfrm),
            ShapeNode::Group(group) => {
                if let Some(found) = find_frame_xfrm_mut(&mut group.children, shape_id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_shape_mut(shapes: &mut [ShapeNode], shape_id: ObjectId) -> Option<&mut Shape> {
    for node in shapes.iter_mut() {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => {
                return Some(s);
            }
            ShapeNode::Group(group) => {
                if let Some(found) = find_shape_mut(&mut group.children, shape_id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// Recursive shape lookup, the read-only counterpart of [`find_shape_mut`]
/// — identical traversal (see that function's own doc comment), needed by
/// [`insert_paragraph_and_reserialize`](super::paragraph::insert_paragraph_and_reserialize)/[`delete_paragraph_and_reserialize`](super::paragraph::delete_paragraph_and_reserialize),
/// neither of which mutates any EXISTING model field the way every earlier
/// entry point in this module does: the paragraph
/// [`insert_paragraph_and_reserialize`](super::paragraph::insert_paragraph_and_reserialize) splices in is genuinely fresh
/// bytes with no corresponding model struct at all (the module doc
/// comment's own "straddles both families" paragraph — the same shape
/// [`crate::emit::synthesize_new_shape_xml`] already established for a
/// freshly-created SHAPE, one level up), and
/// [`delete_paragraph_and_reserialize`](super::paragraph::delete_paragraph_and_reserialize) simply omits an existing
/// paragraph's own [`crate::emit::RawTypedChild`] at emit time rather than
/// mutating any field of it — so both only ever need to READ `shape.body`'s
/// structure (its paragraph count, to range-check `at_index`/
/// `paragraph_index`), never a `&mut Shape`.
pub(super) fn find_shape(shapes: &[ShapeNode], shape_id: ObjectId) -> Option<&Shape> {
    for node in shapes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => {
                return Some(s);
            }
            ShapeNode::Group(group) => {
                if let Some(found) = find_shape(&group.children, shape_id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// Walk to the target run itself, validating every step (module doc's
/// error catalog) but — unlike [`locate_run_props_mut`] — **without**
/// requiring `a:rPr` to be present: the sibling locator
/// [`set_run_text_and_reserialize`](super::run_text::set_run_text_and_reserialize) needs, since a text edit is legal on a
/// run with no `a:rPr` at all (module doc comment). [`locate_run_props_mut`]
/// itself is a thin wrapper over this walk, adding only its own extra
/// `run.r_pr.as_mut().ok_or(RunHasNoProperties)` step at the end — so the
/// walk down to the run exists in exactly one place, and
/// [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize)'s own existing behavior/error
/// conditions stay byte-for-byte identical to before this function
/// existed.
pub(super) fn find_run_mut(
    tree: &mut ShapeTree,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
) -> Result<&mut Run, EditError> {
    let shape =
        find_shape_mut(&mut tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;
    let body = shape
        .body
        .as_mut()
        .ok_or(EditError::ShapeHasNoTextBody { shape_id })?;
    let para = body.paragraphs.get_mut(paragraph_index as usize).ok_or(
        EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index,
        },
    )?;
    para.runs
        .get_mut(run_index as usize)
        .ok_or(EditError::RunIndexOutOfRange {
            shape_id,
            paragraph_index,
            run_index,
        })
}

/// Walk to the target run's `a:rPr`, validating every step (module doc's
/// error catalog) — [`find_run_mut`]'s own walk, plus this function's own
/// additional requirement that `a:rPr` actually be present
/// ([`EditError::RunHasNoProperties`], module doc comment: a run-style
/// edit is out of scope for a run with no properties at all, unlike a
/// run-text edit).
pub(super) fn locate_run_props_mut(
    tree: &mut ShapeTree,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
) -> Result<&mut RunProps, EditError> {
    let run = find_run_mut(tree, shape_id, paragraph_index, run_index)?;
    run.r_pr.as_mut().ok_or(EditError::RunHasNoProperties {
        shape_id,
        paragraph_index,
        run_index,
    })
}

/// Walk to the target paragraph itself -- the shared shape/body/paragraph
/// prefix of [`find_run_mut`]'s own walk, stopping one level higher:
/// unlike [`find_run_mut`], this validates no `run_index`/`at_run_index`
/// at all, since [`insert_run_and_reserialize`](super::run_text::insert_run_and_reserialize)'s own splice position may
/// legally equal `paragraph.runs.len()` (append past the last run,
/// `0..=len()` splice semantics) -- a value [`find_run_mut`]'s own
/// [`EditError::RunIndexOutOfRange`] check would incorrectly reject.
/// [`delete_run_and_reserialize`](super::run_text::delete_run_and_reserialize) does not need this helper at all --
/// deleting an EXISTING run's own index is exactly what [`find_run_mut`]'s
/// own stricter walk already validates, so that function reuses it
/// unchanged instead (see [`delete_run_and_reserialize`](super::run_text::delete_run_and_reserialize)'s own doc
/// comment).
pub(super) fn find_paragraph_mut(
    tree: &mut ShapeTree,
    shape_id: ObjectId,
    paragraph_index: u32,
) -> Result<&mut Paragraph, EditError> {
    let shape =
        find_shape_mut(&mut tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;
    let body = shape
        .body
        .as_mut()
        .ok_or(EditError::ShapeHasNoTextBody { shape_id })?;
    body.paragraphs
        .get_mut(paragraph_index as usize)
        .ok_or(EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index,
        })
}

/// The first element child of `node` whose LOCAL name is `local`.
pub(super) fn child_element_named(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_name(name) == local)
    })
}

/// The part's bytes with one node's whole span replaced (an empty
/// `replacement` deletes it).
pub(super) fn splice_node(tree: &RawTree, node: usize, replacement: &[u8]) -> Vec<u8> {
    let span = tree.node(node).span;
    splice_at(tree.src(), span.start, span.end, replacement)
}

/// `src` with `start..end` replaced -- `start == end` inserts.
pub(super) fn splice_at(src: &[u8], start: usize, end: usize, replacement: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len() + replacement.len());
    out.extend_from_slice(&src[..start]);
    out.extend_from_slice(replacement);
    out.extend_from_slice(&src[end..]);
    out
}

/// Any shape-tree node by id -- shape, connector, picture, group or
/// graphic frame -- at any depth, a group being a target in its own right
/// as well as a container to search.
pub(super) fn find_any_node(nodes: &[ShapeNode], id: ObjectId) -> Option<&ShapeNode> {
    for node in nodes {
        if node.id() == id {
            return Some(node);
        }
        if let ShapeNode::Group(group) = node {
            if let Some(found) = find_any_node(&group.children, id) {
                return Some(found);
            }
        }
    }
    None
}

/// The first element child of `node` (text and comments skipped).
pub(super) fn first_child_element(tree: &RawTree, node: usize) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children
        .iter()
        .copied()
        .find(|&c| matches!(tree.node(c).kind, RawKind::Element { .. }))
}
