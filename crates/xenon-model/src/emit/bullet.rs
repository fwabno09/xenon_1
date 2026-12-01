//! The paragraph-bullet path.

use super::group::wrap_part_root;
use super::part::shape_or_subtree_contains;
use super::raw::{merged_content, raw_typed, wrap_element};
use crate::object_id::ObjectId;
use crate::tree::{GroupShape, LiftedPart, ParaProps, Paragraph, ShapeNode, ShapeTree, TextBody};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::RawTree;

/// New value for `a:pPr`'s own bullet-choice-group slot (ECMA
/// `EG_TextBullet`: `a:buNone` / `a:buAutoNum` / `a:buChar` / `a:buBlip` --
/// [`crate::edit::ParagraphBulletEdit`]'s own doc comment states why
/// `a:buBlip` is never written by this v1 primitive) -- the resolved,
/// already-validated payload
/// [`crate::edit::set_paragraph_bullet_and_reserialize`] threads through to
/// [`render_bullet_xml`], mirroring [`FillWrite`](super::edits_shape::FillWrite)'s own doc comment: this
/// module's own consistent "validation happens in `edit.rs`; this module
/// only ever renders an already-legal payload, never re-validates" split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BulletWrite {
    /// `<a:buNone/>`.
    None,
    /// `<a:buChar char="..."/>`; written attribute-escaped by
    /// [`render_bullet_xml`] -- see that function's own doc comment for why
    /// a bullet glyph, unlike every other caller-supplied value this crate
    /// ever writes, needs its own attribute-value escaper.
    Char(char),
    /// `<a:buAutoNum type="..."/>`; `scheme` is already confirmed to be one
    /// of ECMA `ST_TextAutonumberScheme`'s 41 named values
    /// (`crate::edit::AUTONUM_SCHEMES`) by the time this variant is
    /// constructed -- written byte-for-byte, no further validation or
    /// escaping needed (every legal value is a plain ASCII identifier, no
    /// XML-special character among any of the 41).
    AutoNum(String),
}

/// Append one already-XML-legal-C0 Unicode scalar
/// (`crate::edit::EditError::InvalidBulletChar`'s own pre-flight check, run
/// before this function is ever reached) to `out` as a legal, round-trip-
/// safe double-quoted XML ATTRIBUTE-value byte sequence -- the attribute-
/// value counterpart of [`xenon_xml::text::escape_text`]'s own element-
/// CONTENT-only rules (that function's own doc comment: exactly `<`/`>`/
/// `&`, nothing else, "should only be used for escaping text content").
/// This crate has no direct `quick_xml` dependency of its own (only
/// `xenon-opc`/`xenon-xml`/`sha2` -- this crate's own `Cargo.toml`) and
/// `xenon_xml::text` exposes no attribute-value escaper at all, so this is
/// a small, local, hand-rolled equivalent rather than a new dependency
/// (CLAUDE.md: "never invent a new dependency") -- this primitive is the
/// first write path in this crate to splice a caller-supplied,
/// unconstrained Unicode value into an XML ATTRIBUTE rather than element
/// content, so no existing helper covers this need.
///
/// Escapes `&`/`<`/`>`/`'`/`"` -- the same five characters
/// `quick_xml::escape::escape` itself escapes for attribute values
/// (`escape_text`'s own doc comment names that upstream sibling function
/// without using it: `partial_escape` "should only be used for escaping
/// text content", unlike `escape`, which "also escapes the two quote
/// characters, a requirement specific to attribute values"). Also escapes
/// tab/LF/CR (`\u{9}`/`\u{A}`/`\u{D}`) as numeric character references: XML
/// 1.0 section 3.3.3's own attribute-value normalization rule replaces a
/// LITERAL occurrence of any of these three with a plain space when a
/// conformant processor re-reads the file, silently corrupting a bullet
/// character that happened to be one of them, UNLESS it is written as a
/// character reference instead (normalization explicitly exempts
/// references, appending the referenced character as-is) -- element TEXT
/// content has no such rule, which is why `escape_text` never needed this.
fn push_escaped_attr_char(out: &mut Vec<u8>, ch: char) {
    match ch {
        '&' => out.extend_from_slice(b"&amp;"),
        '<' => out.extend_from_slice(b"&lt;"),
        '>' => out.extend_from_slice(b"&gt;"),
        '\'' => out.extend_from_slice(b"&apos;"),
        '"' => out.extend_from_slice(b"&quot;"),
        '\t' => out.extend_from_slice(b"&#9;"),
        '\n' => out.extend_from_slice(b"&#10;"),
        '\r' => out.extend_from_slice(b"&#13;"),
        _ => {
            let mut buf = [0u8; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
        }
    }
}

/// `<a:buNone/>` / `<a:buChar char="..."/>` / `<a:buAutoNum type="..."/>`
/// -- this primitive's own complete `EG_TextBullet` write surface.
/// `pub(crate)`: called from
/// `crate::edit::set_paragraph_bullet_and_reserialize` to render
/// `bullet_bytes` once, up front, before any file is opened -- the same
/// "render once, thread the finished bytes down" division of labor
/// [`synthesize_bg_pr_xml`](super::background::synthesize_bg_pr_xml)/`render_fill_bytes` already establish.
pub(crate) fn render_bullet_xml(write: &BulletWrite) -> Vec<u8> {
    match write {
        BulletWrite::None => b"<a:buNone/>".to_vec(),
        BulletWrite::Char(ch) => {
            let mut out = Vec::with_capacity(24);
            out.extend_from_slice(br#"<a:buChar char=""#);
            push_escaped_attr_char(&mut out, *ch);
            out.extend_from_slice(br#""/>"#);
            out
        }
        BulletWrite::AutoNum(scheme) => format!(r#"<a:buAutoNum type="{scheme}"/>"#).into_bytes(),
    }
}

/// One paragraph's own `a:pPr` bullet-choice-group edit for
/// [`crate::edit::set_paragraph_bullet_and_reserialize`] -- mirrors
/// [`ParagraphOp`](super::paragraph_op::ParagraphOp)'s own shape (a small, `Copy`, lifetime-parameterized
/// struct threaded BY VALUE through its own small parallel descent, rather
/// than one more [`EditKind`](super::edit_kind::EditKind) variant) for the identical reason that type's
/// own doc comment states, one schema level further down: `bullet_bytes`
/// is a genuinely fresh, already-rendered byte buffer with no
/// [`crate::tree::Bullet`] object behind it in the general case (unlike
/// [`ColorEdit`](super::edits_text::ColorEdit)'s own "mutate the model field, thread only the ordinal
/// signal" shape) -- and giving [`EditKind`](super::edit_kind::EditKind) itself a lifetime parameter
/// purely to carry a borrowed slice through one new variant would touch
/// every other existing [`EditKind`](super::edit_kind::EditKind)-typed signature in this module, a far
/// more invasive change than one small, independent sibling type.
///
/// Unlike [`ParagraphOp`](super::paragraph_op::ParagraphOp)/[`RunOp`](super::run_op::RunOp), this carries no "pre-existing vs.
/// fresh" signal for `a:pPr`/its own bullet child at all -- the identical
/// "no threaded existing-state signal, re-derive it on the spot" posture
/// [`EditKind::ShapeFill`](super::edit_kind::EditKind::ShapeFill)/[`EditKind::ShapeLine`](super::edit_kind::EditKind::ShapeLine)'s own doc comments
/// already establish one struct over, and this exact tree level's own
/// `EditKind::ParagraphAlign`/`emit_paragraph_align` pair just
/// established too: [`emit_paragraph_with_bullet_op`] reads
/// [`crate::tree::Paragraph::props`]/[`crate::tree::ParaProps::bullet`]
/// directly, since this primitive never mutates the lifted model at all
/// (unlike [`crate::edit::set_run_style_and_reserialize`]'s own
/// mutate-then-thread-the-ordinal pattern) -- the model this function
/// reads IS the same immutable snapshot
/// [`crate::edit::set_paragraph_bullet_and_reserialize`] itself already
/// validated against, so a second, independent read here can never
/// disagree with it.
#[derive(Debug, Clone, Copy)]
pub struct ParagraphBulletOp<'a> {
    /// The target paragraph's index within the shape's `p:txBody`.
    pub paragraph_index: u32,
    /// The new bullet child's own already-rendered, already-escaped bytes
    /// (`<a:buNone/>`/`<a:buChar char="..."/>`/`<a:buAutoNum type="..."/>`
    /// -- [`render_bullet_xml`]), no `a:pPr` wrapper.
    pub bullet_bytes: &'a [u8],
}

/// Rebuilds an ALREADY-EXISTING `a:pPr`'s own content, replacing or
/// inserting its bullet-choice-group child (`a:buNone`/`a:buChar`/
/// `a:buAutoNum`) while preserving every other typed child verbatim at its
/// own original position, and `a:pPr`'s own start/end tag (attributes
/// included) completely untouched -- this primitive never touches `a:pPr`'s
/// own attributes (`@marL`/`@lvl`/`@algn`/...) at all.
///
/// ECMA `CT_TextParagraphProperties`'s own fixed sequence (verified against
/// the real schema, `dml-textParagraph.xsd`/`dml-textBullet.xsd`, not
/// assumed) places the bullet-choice group AFTER `lnSpc?/spcBef?/spcAft?`
/// and the bullet-color/size/typeface choice groups (`buClr(Tx)?`,
/// `buSz*(Tx)?`, `buFont(Tx)?`), but BEFORE `tabLst?/defRPr?/extLst?` -- so
/// a freshly-inserted bullet child (`bullet_ordinal: None`, no prior one of
/// the three existed) cannot simply be pushed to the front or back of
/// `a:pPr`'s other typed children the way `emit_run_props`'s own
/// solidFill insertion does (schema-first among ITS OWN typed subset --
/// this module's own top-of-file doc comment). Instead, this function
/// splits `a:pPr`'s own typed siblings into a "before" group
/// (`line_spacing`/`space_before`/`space_after`/`bullet_clr`/`bullet_size`/
/// `bullet_font`, each individually optional, sorted back into their own
/// original relative order -- defensive, REL-REQ-5-motivated, the same
/// posture `emit_run_props`'s own `others.sort_by_key` already takes for
/// well-formed input that is already expected to be in this order) and an
/// "after" slot (`tab_lst`, at most one item so no sort is needed), and
/// always places the bullet slot strictly between the two -- correct
/// regardless of which of the six "before" fields and the one "after"
/// field are actually present, and whether the bullet child itself is a
/// REPLACE (`bullet_ordinal: Some`, reusing that captured ordinal so any
/// trailing bag content anchored to it keeps resolving correctly) or a
/// fresh INSERT (`bullet_ordinal: None`).
///
/// **Known limitation, stated honestly (this module's own established
/// posture -- top-of-file doc comment -- not new to this primitive)**: a
/// freshly-inserted bullet child is not guaranteed correctly ordered
/// against `a:pPr`'s own UNTYPED children recorded only in the bag
/// (`a:buClrTx`/`a:buSzTx`/`a:buFontTx` -- the "follow text"/inherit
/// alternative at each of those three choice slots, not itself typed here
/// -- or `a:defRPr`/`a:extLst`) whenever such a bag entry's own anchor
/// happens to resolve to [`Anchor::AtStart`](xenon_xml::emit::Anchor::AtStart) (no typed sibling precedes it
/// at all) while its TRUE schema position is after the freshly-inserted
/// bullet slot -- the exact same [`xenon_xml::emit::emit_children`]
/// merge-algorithm gap this module's own top-of-file doc comment already
/// documents for `emit_run_props`'s own solidFill insertion. Every test
/// this primitive ships avoids exercising that combination; a general
/// writer would need to close it.
fn emit_para_props_with_bullet(
    tree: &RawTree,
    props: &ParaProps,
    bullet_ordinal: Option<u32>,
    bullet_bytes: &[u8],
) -> Vec<u8> {
    let mut before: Vec<RawTypedChild> = Vec::with_capacity(6);
    if let Some(v) = &props.line_spacing {
        before.push(raw_typed(tree, v.at));
    }
    if let Some(v) = &props.space_before {
        before.push(raw_typed(tree, v.at));
    }
    if let Some(v) = &props.space_after {
        before.push(raw_typed(tree, v.at));
    }
    if let Some(v) = &props.bullet_clr {
        before.push(raw_typed(tree, v.at));
    }
    if let Some(v) = &props.bullet_size {
        before.push(raw_typed(tree, v.at));
    }
    if let Some(v) = &props.bullet_font {
        before.push(raw_typed(tree, v.at));
    }
    before.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));

    let mut items = Vec::with_capacity(before.len() + 2);
    items.extend(before);
    items.push(RawTypedChild {
        ordinal: bullet_ordinal,
        bytes: bullet_bytes.to_vec(),
    });
    if let Some(v) = &props.tab_lst {
        items.push(raw_typed(tree, v.at));
    }

    wrap_element(tree, props.at.node, &merged_content(&items, &props.unknown))
}

/// Hand-synthesizes a whole new `<a:pPr>...</a:pPr>` element containing
/// ONLY the bullet-choice child, for a target paragraph whose own
/// [`crate::tree::Paragraph::props`] was `None` before this edit -- the
/// `a:pPr`-level counterpart of [`synthesize_new_paragraph_xml`](super::paragraph_op::synthesize_new_paragraph_xml)'s own
/// "genuinely new bytes, no source span to slice" shape one level up. A
/// freshly-inserted `a:pPr` carries no OTHER content (no lnSpc/spcBef/
/// spcAft/bullet-color/size/font/tabLst/defRPr/extLst -- there was no
/// `a:pPr` at all for any of those to have been captured against), so
/// `bullet_bytes` alone is its complete content -- schema-valid, since
/// ECMA `CT_TextParagraphProperties` makes every one of its ten sequence
/// slots `minOccurs="0"`.
fn synthesize_fresh_p_pr_xml(bullet_bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bullet_bytes.len() + "<a:pPr></a:pPr>".len());
    out.extend_from_slice(b"<a:pPr>");
    out.extend_from_slice(bullet_bytes);
    out.extend_from_slice(b"</a:pPr>");
    out
}

/// `a:p`, bullet-choice leaf (mirrors `emit_paragraph_align`'s own shape
/// at this exact tree level -- same "match on `para.props`, decide
/// existing-rebuild vs. fresh-synthesize" split -- but rebuilding a CHILD
/// ELEMENT within `a:pPr`, not just its start tag, so it delegates to
/// [`emit_para_props_with_bullet`]/[`synthesize_fresh_p_pr_xml`] instead of
/// `emit_para_props_align`/`synthesize_para_props_xml`). Unlike
/// `emit_paragraph_align`, this primitive has no "genuine no-op" branch:
/// every [`crate::edit::ParagraphBulletEdit`] variant, `None` included,
/// writes something into `a:pPr` ([`crate::edit::ParagraphBulletEdit::None`]'s
/// own doc comment: an explicit `<a:buNone/>` marker, not "leave `a:pPr`
/// alone") -- so `bullet_bytes` is unconditionally spliced in, either into
/// an already-existing `a:pPr` (replacing/inserting its own bullet-choice
/// child, [`emit_para_props_with_bullet`]) or as a freshly-synthesized
/// `a:pPr`'s own sole content ([`synthesize_fresh_p_pr_xml`]).
///
/// Every run stays 100% verbatim ([`raw_typed`]) either way -- this edit
/// kind never touches run content, the same posture every sibling
/// paragraph-level leaf in this module already takes.
///
/// **Deliberately no defensive `sort_by_key` across this function's own
/// top-level `items` array** (only [`emit_para_props_with_bullet`]'s own
/// narrower internal "before" group gets one) -- see
/// `emit_paragraph_align`'s own doc comment for why a top-level sort here
/// would be actively wrong: the freshly-synthesized `a:pPr` case carries
/// `ordinal: None`, and [`xenon_xml::emit::emit_children`] never uses
/// `ordinal` to PLACE a typed child at all -- array position alone does
/// that. Pushing `a:pPr` first, unconditionally, and never sorting
/// afterward is what actually keeps it first, matching ECMA
/// `CT_TextParagraph`'s own `pPr?, (br|fld|r)*, endParaRPr?` sequence.
fn emit_paragraph_with_bullet_op(tree: &RawTree, para: &Paragraph, bullet_bytes: &[u8]) -> Vec<u8> {
    let p_pr_bytes = match &para.props {
        Some(props) => {
            let bullet_ordinal = props.bullet.as_ref().map(|b| b.at.ordinal);
            emit_para_props_with_bullet(tree, props, bullet_ordinal, bullet_bytes)
        }
        None => synthesize_fresh_p_pr_xml(bullet_bytes),
    };
    let mut items = Vec::with_capacity(para.runs.len() + 1);
    items.push(RawTypedChild {
        ordinal: para.props.as_ref().map(|p| p.at.ordinal),
        bytes: p_pr_bytes,
    });
    for run in &para.runs {
        items.push(raw_typed(tree, run.at));
    }
    wrap_element(tree, para.at.node, &merged_content(&items, &para.unknown))
}

/// `p:txBody`, bullet-choice leaf's own parent (mirrors
/// [`emit_txbody_paragraph_align`](super::para_props::emit_txbody_paragraph_align)'s own shape at this exact tree level):
/// `a:bodyPr` (verbatim, if present) plus every paragraph, the target
/// paragraph recursed via [`emit_paragraph_with_bullet_op`] and every other
/// paragraph verbatim. `None` when `op.paragraph_index` is out of range for
/// `body.paragraphs` -- a caller-invariant safety net in practice
/// ([`crate::edit::set_paragraph_bullet_and_reserialize`] already confirms
/// this same index in range during its own pre-flight check, before `op`
/// is ever constructed), the same REL-REQ-5 "total, not panicking" posture
/// every other leaf in this module already takes.
fn emit_txbody_with_bullet_op(
    tree: &RawTree,
    body: &TextBody,
    op: ParagraphBulletOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    let mut found = false;
    for (idx, para) in body.paragraphs.iter().enumerate() {
        if !found && idx as u32 == op.paragraph_index {
            found = true;
            let bytes = emit_paragraph_with_bullet_op(tree, para, op.bullet_bytes);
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

/// `p:sp`/`p:cxnSp`, bullet-choice path (mirrors `paragraph_op_shape`'s
/// own shape one primitive over): `p:spPr` verbatim, `p:txBody` recursed
/// via [`emit_txbody_with_bullet_op`]. `None` for every other [`ShapeNode`]
/// variant, or a shape with no `p:txBody` at all -- the same scope every
/// paragraph/run-level entry point in this module already states.
fn paragraph_bullet_op_shape(
    tree: &RawTree,
    node: &ShapeNode,
    op: ParagraphBulletOp<'_>,
) -> Option<Vec<u8>> {
    let shape = match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s,
        ShapeNode::Picture(_) | ShapeNode::Group(_) | ShapeNode::GraphicFrame(_) => return None,
    };
    let body = shape.body.as_ref()?;
    let body_bytes = emit_txbody_with_bullet_op(tree, body, op)?;
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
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

/// `p:grpSp`, bullet-choice path (mirrors `paragraph_op_group`'s own
/// group-aware descent, reusing [`shape_or_subtree_contains`] unchanged).
fn paragraph_bullet_op_group(
    tree: &RawTree,
    group: &GroupShape,
    shape_id: ObjectId,
    op: ParagraphBulletOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len() + 1);
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        items.push(raw_typed(tree, grp_sp_pr.at));
    }
    let mut found = false;
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            let bytes = match child {
                ShapeNode::Group(nested) => paragraph_bullet_op_group(tree, nested, shape_id, op)?,
                _ => paragraph_bullet_op_shape(tree, child, op)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(child.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, child.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        group.at.node,
        &merged_content(&items, &group.unknown),
    ))
}

/// `p:spTree`, bullet-choice path (mirrors `paragraph_op_sp_tree`'s own
/// top-level group-aware descent).
fn paragraph_bullet_op_sp_tree(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    op: ParagraphBulletOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            let bytes = match node {
                ShapeNode::Group(group) => paragraph_bullet_op_group(tree, group, shape_id, op)?,
                _ => paragraph_bullet_op_shape(tree, node, op)?,
            };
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

/// The paragraph-bullet path's own top-level entry point -- the same
/// `p:spTree` -> `p:cSld` -> root `p:sld` wrap-up every sibling top-level
/// entry point in this module already establishes, via [`wrap_part_root`]
/// (this primitive is new enough to use that shared tail directly rather
/// than its own inline copy -- [`wrap_part_root`]'s own doc comment).
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, same caller contract every sibling top-level entry point in
/// this module already states.
///
/// Returns `None` when `shape_id` does not resolve inside `lifted.tree`
/// (not found anywhere, at any `p:grpSp` nesting depth; not a
/// `Shape`/`Connector` node; has no `p:txBody`; or `op.paragraph_index` is
/// out of range for that `p:txBody`'s own paragraphs) -- the same total,
/// no-panic contract every sibling top-level entry point in this module
/// already states; callers that already validated this same identity
/// during their own pre-flight check should treat a `None` here as an
/// internal-invariant failure.
pub fn emit_part_with_paragraph_bullet_op(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    op: ParagraphBulletOp<'_>,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = paragraph_bullet_op_sp_tree(tree, &lifted.tree, shape_id, op)?;
    Some(wrap_part_root(tree, lifted, sp_tree_bytes))
}
