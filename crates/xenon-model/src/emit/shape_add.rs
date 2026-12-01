//! The add-shape path: a new shape, connector or picture appended to the
//! shape tree.

use super::part::csld_typed_items;
use super::raw::{merged_content, raw_typed, wrap_element};
use super::text::push_attr;
use crate::tree::{LiftedPart, ShapeTree};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::{RawTree, Span};
use xenon_xml::text::escape_text;

/// Escapes `&`/`<`/`>`/`"` for safe placement inside a double-quoted XML
/// attribute value -- this crate's only spot that ever writes a FRESH,
/// caller-supplied string into an attribute, rather than either
/// re-serializing an already-valid source byte span verbatim ([`push_attr`]'s
/// every other call site: numeric strings, closed enum spellings like
/// `"1"`/`"0"`/`"sng"`, or bytes already copied straight from the
/// original source's own already-valid attribute value -- never open,
/// arbitrary text) or escaping TEXT CONTENT via
/// [`xenon_xml::text::escape_text`] (a deliberately different, narrower
/// escape set -- that function's own doc comment: no `"` escaping at all,
/// since text content never sits inside quotes, so it is not reusable
/// here as-is). No existing helper in this crate covers this exact case
/// (confirmed by grep before writing this function), so this is a small,
/// new, narrowly-scoped one rather than a reuse --
/// [`synthesize_new_shape_xml`]'s own fresh `p:cNvPr@name` value is the
/// one place this crate ever splices a genuinely open, caller-supplied
/// string into an attribute.
pub(crate) fn escape_attr_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Hand-synthesizes one brand-new `<p:sp>...</p:sp>` element's complete
/// byte sequence from scratch for [`crate::edit::add_shape_and_reserialize`]
/// -- the genuinely new capability nothing else in this crate has ever
/// needed before it (this module's own top-of-file doc comment: every
/// OTHER emit function here re-slices an EXISTING `tree.node()` span; this
/// one has no source span to slice at all, since the shape it builds
/// never existed in any `RawTree` in the first place).
///
/// ECMA-376 `CT_Shape`'s own child order (`p:nvSpPr`, `p:spPr`, `p:style`?,
/// `p:txBody`?) is followed exactly, minus `p:style` (deliberately absent
/// in v1 -- [`crate::edit::add_shape_and_reserialize`]'s own "Scope,
/// precisely" section states this boundary plainly): within `p:nvSpPr`,
/// `p:cNvPr`/`p:cNvSpPr`/`p:nvPr`, in that order (`CT_ShapeNonVisual`);
/// within `p:spPr`, `a:xfrm`/`a:prstGeom`, in that order
/// (`CT_ShapeProperties`'s own schema order -- the transform always
/// precedes the geometry/fill/line choice groups), with no fill/line
/// choice at all (also a stated v1 boundary). `p:txBody`, when `text` is
/// `Some`, is exactly one paragraph holding exactly one plain run
/// (`CT_TextBody`: `a:bodyPr` required, `a:p+` required -- the minimal
/// legal shape, matching the self-closing `<a:bodyPr/>` convention this
/// crate's own synthetic test fixtures already use elsewhere);
/// `is_text_box` sets `p:cNvSpPr@txBox="1"` (ECMA
/// `CT_NonVisualDrawingShapeProps`'s own boolean flag distinguishing a
/// dedicated text box from a plain autoshape that merely happens to hold
/// text) and is otherwise omitted entirely (ECMA default `false`),
/// mirroring how a real, non-text-box autoshape is actually authored in
/// practice (never an explicit `txBox="0"`). `a:prstGeom` carries a bare
/// `<a:avLst/>` (ECMA marks it optional, `minOccurs="0", but every real
/// PowerPoint-authored preset geometry includes it, and doing the same
/// here costs nothing and reduces the odds of tripping up some other,
/// stricter downstream consumer).
///
/// `name` is escaped via [`escape_attr_value`] (a fresh, open, caller-
/// supplied attribute value -- unlike every OTHER attribute this function
/// writes, which are all either closed-vocabulary literals (`"rect"`/
/// `"ellipse"`/`"1"`) or plain decimal integers, neither of which can ever
/// contain a character needing escaping); `text`, when present, is
/// escaped via [`xenon_xml::text::escape_text`] -- the exact TEXT-CONTENT
/// escape rules `emit_run`'s own [`RunEdit::Text`](super::edits_text::RunEdit::Text) arm already uses for
/// the identical concern one level down (a fresh `<a:t>` built from a
/// caller-supplied `String`). Neither `name` nor `text` is checked here
/// for XML-illegal control characters -- [`crate::edit::add_shape_and_reserialize`]'s
/// own pre-flight validation (mirroring
/// `crate::edit::contains_illegal_xml_char`) already rejects those
/// before this function is ever reached, the same "reject before writing
/// anything" division of labor [`crate::edit::set_run_text_and_reserialize`]
/// already establishes between its own up-front check and `emit_run`'s
/// escape-only leaf.
#[allow(clippy::too_many_arguments)]
pub(crate) fn synthesize_new_shape_xml(
    cnvpr_id: u32,
    name: &str,
    is_text_box: bool,
    prst: &str,
    off: (i64, i64),
    ext: (i64, i64),
    text: Option<&str>,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(192 + name.len() + text.map_or(0, str::len));

    out.extend_from_slice(b"<p:sp><p:nvSpPr><p:cNvPr");
    push_attr(&mut out, b"id", cnvpr_id.to_string().as_bytes());
    push_attr(&mut out, b"name", escape_attr_value(name).as_bytes());
    out.extend_from_slice(b"/><p:cNvSpPr");
    if is_text_box {
        push_attr(&mut out, b"txBox", b"1");
    }
    out.extend_from_slice(b"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off");
    push_attr(&mut out, b"x", off.0.to_string().as_bytes());
    push_attr(&mut out, b"y", off.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:ext");
    push_attr(&mut out, b"cx", ext.0.to_string().as_bytes());
    push_attr(&mut out, b"cy", ext.1.to_string().as_bytes());
    out.extend_from_slice(b"/></a:xfrm><a:prstGeom");
    push_attr(&mut out, b"prst", prst.as_bytes());
    out.extend_from_slice(b"><a:avLst/></a:prstGeom></p:spPr>");

    if let Some(text) = text {
        out.extend_from_slice(b"<p:txBody><a:bodyPr/><a:p><a:r><a:rPr/><a:t>");
        out.extend_from_slice(escape_text(text).as_bytes());
        out.extend_from_slice(b"</a:t></a:r></a:p></p:txBody>");
    }

    out.extend_from_slice(b"</p:sp>");
    out
}

/// Hand-synthesizes one brand-new straight line, `<p:cxnSp>...</p:cxnSp>`,
/// for [`crate::edit::add_shape_and_reserialize`]'s `Line` kind -- the
/// connector counterpart of [`synthesize_new_shape_xml`].
///
/// A line is ECMA's `CT_Connector`, not a `p:sp` with another preset: a
/// different element with its own non-visual wrapper (`p:nvCxnSpPr` /
/// `p:cNvCxnSpPr`) and no `p:txBody` at all. Always exactly
///
/// ```text
/// <p:cxnSp><p:nvCxnSpPr><p:cNvPr id name/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr>
///   <p:spPr><a:xfrm><a:off x y/><a:ext cx cy/></a:xfrm>
///     <a:prstGeom prst="line"><a:avLst/></a:prstGeom>
///     <a:ln w="19050"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln>
///   </p:spPr></p:cxnSp>
/// ```
///
/// **Why this one carries an `a:ln` when a new `p:sp` carries no fill and
/// no outline.** A shape with neither is still a place to put text; a line
/// with no pen is nothing at all -- PowerPoint's own new line gets its pen
/// from a `p:style` reference into the theme, which this writer does not
/// fabricate. So the line is given the plainest explicit pen there is
/// (1.5 pt, black), every part of which `set_shape_line` can then change.
/// The path runs from the box's top-left to its bottom-right; the other
/// diagonal is the same line flipped (`set_shape_transform`'s `flip_v`).
pub(crate) fn synthesize_new_connector_xml(
    cnvpr_id: u32,
    name: &str,
    off: (i64, i64),
    ext: (i64, i64),
) -> Vec<u8> {
    let mut out = Vec::with_capacity(320 + name.len());
    out.extend_from_slice(b"<p:cxnSp><p:nvCxnSpPr><p:cNvPr");
    push_attr(&mut out, b"id", cnvpr_id.to_string().as_bytes());
    push_attr(&mut out, b"name", escape_attr_value(name).as_bytes());
    out.extend_from_slice(b"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm><a:off");
    push_attr(&mut out, b"x", off.0.to_string().as_bytes());
    push_attr(&mut out, b"y", off.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:ext");
    push_attr(&mut out, b"cx", ext.0.to_string().as_bytes());
    push_attr(&mut out, b"cy", ext.1.to_string().as_bytes());
    out.extend_from_slice(
        b"/></a:xfrm><a:prstGeom prst=\"line\"><a:avLst/></a:prstGeom>\
          <a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill></a:ln>\
          </p:spPr></p:cxnSp>",
    );
    out
}

/// A fresh `p:pic` showing the image at relationship `rid`, stretched over
/// its frame -- what PowerPoint writes for Insert > Picture, aspect lock
/// included (`a:picLocks@noChangeAspect`, which PowerPoint's own resize
/// handles honour). `embed_attr` is the `r:embed` attribute spelled with
/// the prefix the owning part binds to the relationships namespace.
pub(crate) fn synthesize_new_picture_xml(
    cnvpr_id: u32,
    name: &str,
    embed_attr: &str,
    rid: &str,
    frame: &crate::edit::NewPictureSpec,
) -> Vec<u8> {
    let (off, ext) = (frame.off, frame.ext);
    let mut out = Vec::with_capacity(480 + name.len());
    out.extend_from_slice(b"<p:pic><p:nvPicPr><p:cNvPr");
    push_attr(&mut out, b"id", cnvpr_id.to_string().as_bytes());
    push_attr(&mut out, b"name", escape_attr_value(name).as_bytes());
    out.extend_from_slice(
        b"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>\
          <p:blipFill><a:blip",
    );
    push_attr(
        &mut out,
        embed_attr.as_bytes(),
        escape_attr_value(rid).as_bytes(),
    );
    out.extend_from_slice(b"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm");
    // PowerPoint's order and its habit: only what is not the default.
    let rot = frame.rot_60kdeg.rem_euclid(21_600_000);
    if rot != 0 {
        push_attr(&mut out, b"rot", rot.to_string().as_bytes());
    }
    if frame.flip_h {
        push_attr(&mut out, b"flipH", b"1");
    }
    if frame.flip_v {
        push_attr(&mut out, b"flipV", b"1");
    }
    out.extend_from_slice(b"><a:off");
    push_attr(&mut out, b"x", off.0.to_string().as_bytes());
    push_attr(&mut out, b"y", off.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:ext");
    push_attr(&mut out, b"cx", ext.0.to_string().as_bytes());
    push_attr(&mut out, b"cy", ext.1.to_string().as_bytes());
    out.extend_from_slice(
        b"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
    );
    out
}

/// `p:spTree` (append path): every existing top-level shape, wrapped
/// verbatim in original document order, PLUS `new_shape_bytes` appended
/// as one more [`RawTypedChild`] at the very end with `ordinal: None`
/// ("new children never attract anchors" -- [`xenon_xml::emit::TypedChild::ordinal`]'s
/// own doc comment), so [`emit_children`](xenon_xml::emit::emit_children)'s own anchor merge places it
/// strictly after every existing typed child AND every `AtEnd`/tail-bucket
/// unknown bag entry ([`emit_children`](xenon_xml::emit::emit_children)'s own doc comment, flush order
/// rule 3) -- the new shape becomes the tree's new LAST child, full stop.
///
/// **Infallible**, unlike `emit_sp_tree`: appending never needs to
/// "find" an existing target, so there is no `Option`-failure case here at
/// all (this module's own top-of-file doc comment already establishes the
/// fuller reasoning for the whole append path).
fn emit_sp_tree_with_appended_shape(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    new_shape_bytes: Vec<u8>,
) -> Vec<u8> {
    let mut items: Vec<RawTypedChild> = shape_tree
        .shapes
        .iter()
        .map(|node| raw_typed(tree, node.at()))
        .collect();
    items.push(RawTypedChild {
        ordinal: None,
        bytes: new_shape_bytes,
    });
    wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    )
}

/// The append path's own top-level entry point -- the sibling of
/// [`emit_edited_part`](super::part::emit_edited_part) this module's own top-of-file doc comment and
/// [`crate::edit::add_shape_and_reserialize`]'s own doc comment both
/// promise: the SAME 3-level wrap-up (`p:spTree` -> `p:cSld` -> the root
/// `p:sld` element) [`emit_edited_part`](super::part::emit_edited_part) already performs, calling
/// [`emit_sp_tree_with_appended_shape`] at the bottom instead of
/// `emit_sp_tree` -- see that function's own doc comment for why
/// appending needs no `shape_id`/`Option`-failure case at any level.
///
/// **Infallible**: every level of this wrap-up is now a plain
/// [`wrap_element`]/[`merged_content`] call over data
/// [`crate::lift::lift_part`] already produced successfully (the caller
/// only ever reaches this function after `lift_part` returned `Some`) --
/// there is nothing left that could fail to resolve, unlike a splice into
/// an ALREADY-EXISTING target somewhere inside the tree
/// ([`emit_edited_part`](super::part::emit_edited_part)'s own `Option` return, by contrast, is there
/// purely to cover exactly that "target didn't resolve" case, which
/// cannot arise here).
///
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, same as [`emit_edited_part`](super::part::emit_edited_part)'s own contract -- a mismatched
/// pair would produce bytes that don't actually correspond to `tree`'s
/// spans, exactly the same caller invariant [`emit_edited_part`](super::part::emit_edited_part)'s own
/// doc comment already states.
pub fn emit_part_with_appended_shape(
    tree: &RawTree,
    lifted: &LiftedPart,
    new_shape_bytes: Vec<u8>,
) -> Vec<u8> {
    let sp_tree_bytes = emit_sp_tree_with_appended_shape(tree, &lifted.tree, new_shape_bytes);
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
    out
}
