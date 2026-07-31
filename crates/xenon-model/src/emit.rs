//! First-slice path-splice re-emit: given one already-lifted, already-
//! mutated [`LiftedPart`] (produced by [`crate::lift::lift_part`] against
//! some original [`RawTree`], then mutated in place via
//! [`crate::tree::RunProps::set_solid_fill_rgb`]), rebuild that part's
//! **complete** bytes — root start tag through root end tag — with every
//! byte outside the one edited run's `a:rPr` unchanged from the original.
//!
//! This is the write-side counterpart of [`crate::capture::capture_children`]
//! (the read-time half of the App K B.5/B.47 contract), but it does **not**
//! call `capture_children` again: every typed struct [`crate::lift::lift_part`]
//! already produced carries the exact [`ChildRef`] (parse-time ordinal +
//! source node index) and [`UnknownBag`] that a second `capture_children`
//! call with the same predicate would recompute — they *are* that
//! function's own output, stored on the model. Re-deriving them a second
//! time from raw predicates would risk drifting from `lift.rs`'s real
//! predicates and would need several of its private `NsIndex`/`Family`
//! helpers exposed just to duplicate logic that already ran once, correctly,
//! during the lift this module is always handed the result of. So instead:
//! every sibling **not** on the edit path is wrapped as a
//! [`RawTypedChild`] straight from its own original span (`tree.bytes`,
//! verbatim); the **one** child continuing down the path recurses one
//! level deeper; [`emit_children`] merges the assembled typed slice against
//! the level's own already-captured [`UnknownBag`]; the result is wrapped
//! between that level's own original start/end tag bytes
//! ([`wrap_element`]) and handed back up.
//!
//! **Known limitation, stated honestly (not silently claimed correct):**
//! when the target run had *no* prior color at all (`RunProps::color` was
//! `None`), the freshly-inserted `a:solidFill` is placed correctly
//! relative to `a:rPr`'s *other typed* children (`a:latin`/`a:ea`/`a:cs`/
//! `a:highlight` — schema-first among that subset, so it always sorts to
//! the front of them). It is **not** guaranteed correctly ordered against
//! *untyped* `a:rPr` children recorded only in the bag (`a:ln`,
//! `a:effectLst`, `a:uLn`/`a:uFill`, …) that happened to sit before every
//! typed sibling at capture time (anchored [`Anchor::AtStart`]) but whose
//! true ECMA schema position is *after* the fill-choice slot (`a:effectLst`
//! in particular). [`emit_children`]'s anchor model has no notion of "a
//! typed child inserted between two anchor points" for a child that did
//! not exist at capture time — a structural gap in the merge algorithm
//! itself, not specific to this slice, and out of scope to fix here. Every
//! test this slice ships avoids exercising that combination; a general
//! writer would need to close it.

use xenon_xml::emit::{emit_children, RawTypedChild, UnknownBag};
use xenon_xml::rawtree::{RawKind, RawTree, Span};

use crate::object_id::ObjectId;
use crate::tree::{
    ChildRef, ColorValue, LiftedPart, Paragraph, Run, RunProps, ShapeNode, ShapeTree, TextBody,
};

/// One original child's exact source bytes, materialized (the same
/// `tree.bytes(tree.node(node).span)` recipe [`crate::capture::capture_children`]
/// uses for `UnknownBag` entries — applied here to *typed* siblings we are
/// not touching).
fn raw_bytes(tree: &RawTree, node: usize) -> Vec<u8> {
    tree.bytes(tree.node(node).span).to_vec()
}

/// An untouched typed sibling, wrapped verbatim at its recorded ordinal.
fn raw_typed(tree: &RawTree, at: ChildRef) -> RawTypedChild {
    RawTypedChild {
        ordinal: Some(at.ordinal),
        bytes: raw_bytes(tree, at.node),
    }
}

/// Wrap freshly-merged content bytes between one element's own original
/// start/end tag bytes, verbatim (IO-REQ-25/IO-REQ-7: no ancestor's own
/// attributes are ever touched by this module).
///
/// Every call site in this module always hands non-empty `content` (the
/// edit path always continues through every element it wraps), so the one
/// real case this function must handle is the source element having been
/// authored in **self-closing form** (`<a:rPr sz="1800"/>`, `empty_form`)
/// with nothing to hold new content between — this is exactly the
/// "run had no `a:rPr` children at all" shape of the "color: None, insert
/// fresh" case. XML well-formedness guarantees a self-closing tag's own
/// span ends literally `/>`; converting to expanded form is stripping
/// those two bytes, appending `>`, the new content, then a synthesized
/// `</name>` using the element's own original name bytes (prefix
/// included, so a non-default namespace prefix round-trips exactly).
fn wrap_element(tree: &RawTree, elem_node: usize, content: &[u8]) -> Vec<u8> {
    let RawKind::Element {
        start_tag,
        end_tag,
        empty_form,
        name,
        ..
    } = &tree.node(elem_node).kind
    else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (every caller passes a `ChildRef.node`/`LiftedPart`
        // field that lift_part only ever populates with element indices),
        // but total rather than panicking either way (REL-REQ-5).
        return content.to_vec();
    };
    let mut out = Vec::with_capacity(content.len() + 32);
    if *empty_form {
        let open = tree.bytes(*start_tag);
        let cut = open.len().saturating_sub(2);
        out.extend_from_slice(&open[..cut]);
        out.push(b'>');
        out.extend_from_slice(content);
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
    } else {
        out.extend_from_slice(tree.bytes(*start_tag));
        out.extend_from_slice(content);
        out.extend_from_slice(tree.bytes((*end_tag).unwrap_or(*start_tag)));
    }
    out
}

/// Build one element's content-region bytes: the assembled typed slice
/// merged against its already-captured bag (App K B.47 anchor merge).
fn merged_content(items: &[RawTypedChild], bag: &UnknownBag) -> Vec<u8> {
    let mut out = Vec::new();
    emit_children(&mut out, items, bag);
    out
}

/// `a:rPr` (the leaf): rebuild its content from the run's own (already
/// mutated) [`RunProps`], reusing every other typed child's original bytes
/// verbatim and re-emitting only the `a:solidFill`.
///
/// `existing_color_ordinal` is `None` when the run had no color before
/// this edit (a fresh `a:solidFill` insert, placed first among `a:rPr`'s
/// typed subset per this module's own doc comment) or `Some(k)` to reuse
/// the original position (`k`) the prior `a:solidFill` occupied.
fn emit_run_props(
    tree: &RawTree,
    props: &RunProps,
    existing_color_ordinal: Option<u32>,
) -> Option<Vec<u8>> {
    let ColorValue::Srgb(hex) = &props.color.as_ref()?.value else {
        // set_solid_fill_rgb only ever produces ColorValue::Srgb; anything
        // else here means this was called against an unmutated RunProps --
        // a caller bug, degraded rather than panicked (REL-REQ-5).
        return None;
    };
    let solid_fill_bytes =
        format!(r#"<a:solidFill><a:srgbClr val="{hex}"/></a:solidFill>"#).into_bytes();

    // The run's other rPr-typed children (latin/ea/cs/highlight), each
    // still verbatim, sorted by their own original ordinal (schema/
    // document order).
    let mut others: Vec<RawTypedChild> = Vec::with_capacity(4);
    if let Some(highlight) = &props.highlight {
        others.push(raw_typed(tree, highlight.at));
    }
    if let Some(latin) = &props.latin {
        others.push(raw_typed(tree, latin.at));
    }
    if let Some(ea) = &props.ea {
        others.push(raw_typed(tree, ea.at));
    }
    if let Some(cs) = &props.cs {
        others.push(raw_typed(tree, cs.at));
    }
    others.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));

    let mut items = Vec::with_capacity(others.len() + 1);
    match existing_color_ordinal {
        Some(k) => {
            items.push(RawTypedChild {
                ordinal: Some(k),
                bytes: solid_fill_bytes,
            });
            items.extend(others);
            items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
        }
        None => {
            // Fresh insert: schema-first among latin/ea/cs/highlight (ECMA
            // CT_TextCharacterProperties orders the fill-choice group
            // before effectLst/highlight/uLn/uFill/latin/ea/cs), so this
            // always belongs at the front of this level's typed array.
            items.push(RawTypedChild {
                ordinal: None,
                bytes: solid_fill_bytes,
            });
            items.extend(others);
        }
    }

    Some(wrap_element(
        tree,
        props.at.node,
        &merged_content(&items, &props.unknown),
    ))
}

/// `a:r` / `a:br` / `a:fld`: `a:rPr` (recursed) plus `a:t` (verbatim, if
/// present), in original document order.
fn emit_run(tree: &RawTree, run: &Run, existing_color_ordinal: Option<u32>) -> Option<Vec<u8>> {
    let props = run.r_pr.as_ref()?;
    let rpr_bytes = emit_run_props(tree, props, existing_color_ordinal)?;
    let mut items = vec![RawTypedChild {
        ordinal: Some(props.at.ordinal),
        bytes: rpr_bytes,
    }];
    if let Some(t) = run.t {
        items.push(raw_typed(tree, t));
    }
    items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
    Some(wrap_element(
        tree,
        run.at.node,
        &merged_content(&items, &run.unknown),
    ))
}

/// `a:p`: `a:pPr` (verbatim, if present) plus every run, the target run
/// recursed and every other run verbatim, in original document order.
fn emit_paragraph(
    tree: &RawTree,
    para: &Paragraph,
    run_index: u32,
    existing_color_ordinal: Option<u32>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(para.runs.len() + 1);
    if let Some(props) = &para.props {
        items.push(raw_typed(tree, props.at));
    }
    let mut found = false;
    for (idx, run) in para.runs.iter().enumerate() {
        if !found && idx as u32 == run_index {
            found = true;
            let bytes = emit_run(tree, run, existing_color_ordinal)?;
            items.push(RawTypedChild {
                ordinal: Some(run.at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, run.at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        para.at.node,
        &merged_content(&items, &para.unknown),
    ))
}

/// `p:txBody`: `a:bodyPr` (verbatim, if present) plus every paragraph, the
/// target paragraph recursed and every other paragraph verbatim.
fn emit_txbody(
    tree: &RawTree,
    body: &TextBody,
    paragraph_index: u32,
    run_index: u32,
    existing_color_ordinal: Option<u32>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    let mut found = false;
    for (idx, para) in body.paragraphs.iter().enumerate() {
        if !found && idx as u32 == paragraph_index {
            found = true;
            let bytes = emit_paragraph(tree, para, run_index, existing_color_ordinal)?;
            items.push(RawTypedChild {
                ordinal: Some(para.at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, para.at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        body.at.node,
        &merged_content(&items, &body.unknown),
    ))
}

/// `p:sp` / `p:cxnSp` (both [`ShapeNode`] variants wrap [`crate::tree::Shape`]):
/// `p:spPr` (verbatim, if present) plus `p:txBody` (recursed). `None` when
/// `node` is not a `Shape`/`Connector` variant at all (a `p:pic`/`p:grpSp`/
/// `p:graphicFrame` has no `p:txBody`, so no run identity can resolve
/// inside one — see this module's own doc comment: nested-group shapes are
/// out of this first slice's scope, same posture) or has no `p:txBody`.
fn emit_shape(
    tree: &RawTree,
    node: &ShapeNode,
    paragraph_index: u32,
    run_index: u32,
    existing_color_ordinal: Option<u32>,
) -> Option<Vec<u8>> {
    let shape = match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s,
        ShapeNode::Picture(_) | ShapeNode::Group(_) | ShapeNode::GraphicFrame(_) => return None,
    };
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    let body = shape.body.as_ref()?;
    let body_bytes = emit_txbody(
        tree,
        body,
        paragraph_index,
        run_index,
        existing_color_ordinal,
    )?;
    items.push(RawTypedChild {
        ordinal: Some(body.at.ordinal),
        bytes: body_bytes,
    });
    Some(wrap_element(
        tree,
        shape.at.node,
        &merged_content(&items, &shape.unknown),
    ))
}

/// `p:spTree`: every top-level shape, the target shape recursed and every
/// other shape verbatim. **Top-level shapes only** — a target nested
/// inside a `p:grpSp` is not found here (this module's own doc comment;
/// `None`).
fn emit_sp_tree(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    existing_color_ordinal: Option<u32>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && node.id() == shape_id {
            let bytes = emit_shape(
                tree,
                node,
                paragraph_index,
                run_index,
                existing_color_ordinal,
            )?;
            found = true;
            items.push(RawTypedChild {
                ordinal: Some(at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// Rebuild a whole part's bytes (root start tag through root end tag)
/// around one already-mutated run's `a:rPr`, per this module's own doc
/// comment. `lifted` must be the [`LiftedPart`] `lift_part` produced from
/// `tree` itself (same `RawTree`, mutated in place afterward) — a
/// mismatched pair degrades to `None` rather than emitting bytes that
/// don't actually correspond to `tree`'s spans.
///
/// `existing_color_ordinal`: `None` if the target run had no color before
/// the mutation that produced `lifted`'s current state, `Some(ordinal)` to
/// reuse that prior `a:solidFill`'s own captured position — see
/// [`emit_run_props`]'s own doc comment. Callers get this fact from
/// inspecting the *pre-mutation* `RunProps::color`, not from anything this
/// module recomputes (it only ever sees the already-mutated tree).
///
/// Returns `None` when `shape_id`/`paragraph_index`/`run_index` does not
/// resolve inside `lifted.tree` (not found, out of range, not a
/// `Shape`/`Connector` node, top-level only) — a total, no-panic contract
/// (REL-REQ-5); callers that already validated this same identity during
/// mutation should treat a `None` here as an internal-invariant failure.
pub fn emit_edited_part(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    existing_color_ordinal: Option<u32>,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = emit_sp_tree(
        tree,
        &lifted.tree,
        shape_id,
        paragraph_index,
        run_index,
        existing_color_ordinal,
    )?;
    let csld_items = vec![RawTypedChild {
        ordinal: Some(lifted.tree.at.ordinal),
        bytes: sp_tree_bytes,
    }];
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

    // Everything document-level around the root element -- the XML
    // declaration (`<?xml version="1.0" encoding="UTF-8" standalone="yes"?>`),
    // any PIs/comments/whitespace before it, and (rarely, for a real
    // .pptx part) anything after the root's own end tag -- is tracked by
    // `RawTree::top_level` as siblings of the root, never captured into
    // `LiftedPart` (capture only walks the root ELEMENT's own children,
    // per this module's own doc comment), and so was silently dropped by
    // every earlier version of this function. SPEC-03 IO-REQ-7 (amended
    // v1.7, App K B.5) requires "declaration as read" as part of a dirty
    // part's own canonical form -- this is not an optional nicety.
    // `tree.src()` is the one authority for these bytes; slicing around
    // the root element's own span (not walking `top_level` node-by-node)
    // is simpler and cannot drift from whatever the guard/parser actually
    // accepted, including insignificant top-level whitespace between
    // prolog items that `top_level` itself does not separately track.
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
