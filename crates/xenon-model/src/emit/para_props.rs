//! The paragraph-alignment path: `a:pPr` attributes and children, and the
//! body properties beside them.

use super::edits_text::{AlignEdit, BodyPropsEdit, ParaPropsEdit};
use super::raw::{merged_content, raw_typed, wrap_element};
use super::shape_add::escape_attr_value;
use super::text::{original_run_props_content, push_attr, wrap_run_props};
use crate::tree::{
    AlignKind, AnchorKind, AutofitKind, BodyPr, ChildRef, ParaProps, Paragraph, PctOrPts,
    SpacingSpec, TextBody, VertKind, WrapKind,
};
use xenon_xml::emit::RawTypedChild;
use xenon_xml::rawtree::{RawKind, RawTree};

/// `@algn`'s ECMA `ST_TextAlignType` lexical space, WRITE direction — the
/// exact reverse of `xenon_model::lift`'s own (private) `align_kind`
/// read-side match arms (that function's own doc comment: 7 named values,
/// `justLow` included, the table's own "enum(l,ctr,r,just,dist,...)"
/// undercount already flagged there). Kept as its own independent
/// transcription of the same ECMA string table rather than a shared
/// helper, the same read/write-never-share posture `underline_kind_str`'s
/// own doc comment already states for `@u`.
fn align_kind_str(kind: AlignKind) -> &'static str {
    match kind {
        AlignKind::Left => "l",
        AlignKind::Center => "ctr",
        AlignKind::Right => "r",
        AlignKind::Justify => "just",
        AlignKind::JustifyLow => "justLow",
        AlignKind::Distribute => "dist",
        AlignKind::ThaiDistribute => "thaiDist",
    }
}

/// Rebuild `a:pPr`'s own START-TAG bytes around a mutated `@algn` —
/// `build_run_props_start_tag`'s own single-pass unordered-attribute
/// rebuild shape (see that function's own doc comment for the full
/// reasoning: XML attributes are unordered, so no placement care is
/// needed, and `RawAttr`'s own "no per-attribute span" limitation applies
/// identically here — a pass-through attribute is re-serialized as
/// `name="value"`, double-quoted, rather than copied byte-for-byte),
/// narrowed to `algn` alone — this cluster's own single-attribute scope
/// (module doc comment). Every other original attribute (`lvl`/`marL`/
/// `marR`/`indent`/`rtl`/`defTabSz`, or any residual/unrecognized one)
/// passes through unchanged, in its original position — this primitive
/// never reads or touches any of them. Always produces a tag ending in a
/// bare `>` (never self-closing `/>`), same posture as
/// `build_run_props_start_tag` — the caller ([`emit_para_props_align`])
/// has its own separate, correct answer for self-closing vs. expanded via
/// [`wrap_run_props`].
/// One row of an attribute-rewrite table: the attribute's name, whether
/// this edit touches it at all, and the bytes to write when it does.
///
/// Named rather than spelled inline because the three-part shape only
/// reads as a tuple once you already know what it means -- and because
/// `a:pPr`'s table is the one that needs the middle field, `@algn` having
/// a remove state the others lack.
type AttrWrite<'a> = (&'a [u8], bool, Option<Vec<u8>>);

fn build_para_align_start_tag(tree: &RawTree, elem_node: usize, edit: &ParaPropsEdit) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (same defensive posture as build_run_props_start_tag's
        // own branch), but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };

    // Same table shape as `build_run_props_start_tag`, and for the same
    // reason -- see that function's own comment. The one difference is
    // `@algn`, which has a third state (remove it), so its entry is built
    // from the three-way `AlignEdit` rather than from an `Option`:
    // `Untouched` copies whatever is there, `Clear` drops it, `Set`
    // overwrites it.
    let (algn_touched, algn_value) = match edit.align {
        AlignEdit::Untouched => (false, None),
        AlignEdit::Clear => (true, None),
        AlignEdit::Set(a) => (true, Some(align_kind_str(a).as_bytes().to_vec())),
    };
    let table: [AttrWrite; 5] = [
        (b"algn", algn_touched, algn_value),
        (
            b"lvl",
            edit.level.is_some(),
            edit.level.map(|v| v.to_string().into_bytes()),
        ),
        (
            b"marL",
            edit.margin_l.is_some(),
            edit.margin_l.map(|v| v.to_string().into_bytes()),
        ),
        (
            b"indent",
            edit.indent.is_some(),
            edit.indent.map(|v| v.to_string().into_bytes()),
        ),
        (
            b"rtl",
            edit.rtl.is_some(),
            edit.rtl
                .map(|v| if v { b"1".to_vec() } else { b"0".to_vec() }),
        ),
    ];

    let mut seen = [false; 5];
    let mut out = Vec::with_capacity(48);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        match table
            .iter()
            .position(|(n, _, _)| *n == attr.name.as_slice())
        {
            // Touched: write the new value, or -- for a cleared `@algn` --
            // write nothing at all, which is how the attribute is removed.
            Some(idx) if table[idx].1 => {
                seen[idx] = true;
                if let Some(value) = &table[idx].2 {
                    push_attr(&mut out, table[idx].0, value);
                }
            }
            // In the table but untouched by this edit, or not in the table
            // at all: verbatim, position kept.
            _ => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    for (idx, (attr_name, _, value)) in table.iter().enumerate() {
        if !seen[idx] {
            if let Some(value) = value {
                push_attr(&mut out, attr_name, value);
            }
        }
    }
    out.push(b'>');
    out
}

/// One `a:pPr` spacing child: `<a:lnSpc><a:spcPct val="…"/></a:lnSpc>`
/// and its two siblings.
///
/// `CT_TextSpacing` is a pure one-child container — a percentage or a
/// points value, never both — so the wrapper carries no attributes of
/// its own and the whole element is two tags around one leaf.
fn render_spacing_xml(tag: &str, value: PctOrPts) -> Vec<u8> {
    let (leaf, val) = match value {
        PctOrPts::Pct(v) => ("a:spcPct", v),
        PctOrPts::Pts(v) => ("a:spcPts", v),
    };
    format!(r#"<{tag}><{leaf} val="{val}"/></{tag}>"#).into_bytes()
}

/// `a:buSzPct`/`a:buSzPts` — a DIRECT leaf carrying `@val`, unlike the
/// three spacing children, which wrap theirs. See
/// [`crate::tree::BulletSize`]'s own doc comment for that distinction.
fn render_bullet_size_xml(value: PctOrPts) -> Vec<u8> {
    let (tag, val) = match value {
        PctOrPts::Pct(v) => ("a:buSzPct", v),
        PctOrPts::Pts(v) => ("a:buSzPts", v),
    };
    format!(r#"<{tag} val="{val}"/>"#).into_bytes()
}

/// `a:buClr` — a colour wrapper, the same shape as `a:solidFill`.
/// Upper-case hex, matching every other `a:srgbClr@val` this module
/// writes.
fn render_bullet_color_xml((r, g, b): (u8, u8, u8)) -> Vec<u8> {
    format!(r#"<a:buClr><a:srgbClr val="{r:02X}{g:02X}{b:02X}"/></a:buClr>"#).into_bytes()
}

/// `a:pPr`'s own children, rebuilt with whichever spacing children this
/// edit replaces or inserts.
///
/// **The order is ECMA's, not the order they are written here.**
/// `CT_TextParagraphProperties` is an `xsd:sequence`: `a:lnSpc`,
/// `a:spcBef`, `a:spcAft`, the bullet colour/size/font slots, the bullet
/// choice, `a:tabLst`, `a:defRPr`. Writing a `a:spcAft` before a
/// `a:lnSpc` produces a file PowerPoint refuses, so the push order below
/// is fixed and the sort that follows only settles children this edit
/// did not touch.
///
/// Untouched children are reproduced from their own source spans
/// ([`raw_typed`]) — this never re-serializes a child it was not asked
/// to change, the same rule `emit_para_props_with_bullet` follows one
/// op over.
fn emit_para_props_children(
    tree: &RawTree,
    props: &ParaProps,
    edit: &ParaPropsEdit,
) -> Vec<RawTypedChild> {
    // A touched slot takes the ordinal of whatever was there, so a
    // REPLACED child keeps its position; a fresh one has none and the
    // push order below places it.
    let slot =
        |existing: Option<&SpacingSpec>, new: Option<PctOrPts>, tag: &str| match (new, existing) {
            (Some(value), existing) => Some(RawTypedChild {
                ordinal: existing.map(|e| e.at.ordinal),
                bytes: render_spacing_xml(tag, value),
            }),
            (None, Some(existing)) => Some(raw_typed(tree, existing.at)),
            (None, None) => None,
        };

    let mut out: Vec<RawTypedChild> = Vec::with_capacity(8);
    out.extend(slot(
        props.line_spacing.as_ref(),
        edit.line_spacing,
        "a:lnSpc",
    ));
    out.extend(slot(
        props.space_before.as_ref(),
        edit.space_before,
        "a:spcBef",
    ));
    out.extend(slot(
        props.space_after.as_ref(),
        edit.space_after,
        "a:spcAft",
    ));
    // `a:buClr`, `a:buSzPct|Pts` and `a:buFont` are writable the same
    // way, each keeping its predecessor's ordinal when it replaces one.
    // ECMA's sequence runs colour, size, font, then the bullet choice
    // itself, then `a:tabLst`.
    let child = |existing: Option<ChildRef>, bytes: Option<Vec<u8>>| match (bytes, existing) {
        (Some(bytes), existing) => Some(RawTypedChild {
            ordinal: existing.map(|e| e.ordinal),
            bytes,
        }),
        (None, Some(existing)) => Some(raw_typed(tree, existing)),
        (None, None) => None,
    };
    out.extend(child(
        props.bullet_clr.as_ref().map(|v| v.at),
        edit.bullet_color.map(render_bullet_color_xml),
    ));
    out.extend(child(
        props.bullet_size.as_ref().map(|v| v.at),
        edit.bullet_size.map(render_bullet_size_xml),
    ));
    out.extend(child(
        props.bullet_font.as_ref().map(|v| v.at),
        edit.bullet_font
            .as_deref()
            .map(|t| format!(r#"<a:buFont typeface="{}"/>"#, escape_attr_value(t)).into_bytes()),
    ));
    for existing in [
        props.bullet.as_ref().map(|v| v.at),
        props.tab_lst.as_ref().map(|v| v.at),
    ]
    .into_iter()
    .flatten()
    {
        out.push(raw_typed(tree, existing));
    }
    out
}

/// `a:bodyPr`, attribute rewrite only: the element's START TAG is rebuilt
/// from [`build_body_pr_start_tag`] and its CONTENT (`a:normAutofit`/
/// `a:spAutoFit`/`a:noAutofit`, `a:prstTxWarp`, …) is reused 100%
/// verbatim — the same [`original_run_props_content`]/[`wrap_run_props`]
/// pair every other attribute-rewrite emitter in this module uses (see
/// [`wrap_run_props`]'s own doc comment on why those two are generic over
/// any element despite their `run_props`-flavored names).
pub(super) fn emit_body_pr(tree: &RawTree, body_pr: &BodyPr, edit: &BodyPropsEdit) -> Vec<u8> {
    let elem_node = body_pr.at.node;
    let start_tag = build_body_pr_start_tag(tree, elem_node, edit);
    // Attribute-only edits reuse the content byte for byte, exactly as
    // this function always did; only an autofit edit pays for a rebuild.
    let content = match edit.autofit {
        None => original_run_props_content(tree, elem_node),
        Some(kind) => {
            // `CT_TextBodyProperties`' sequence puts `a:prstTxWarp`
            // first, then the autofit choice, then `a:scene3d` and the
            // rest. The autofit slot is replaced in place when one is
            // already there (keeping its ordinal), and otherwise lands
            // ahead of whatever `UnknownBag` holds -- which, for a
            // `a:prstTxWarp`, is the one case this gets wrong and the
            // one case `fill_choice_is_replaceable`-style recognition
            // does not apply, so it is stated rather than hidden: a
            // body with a text warp is rare, and the merge below places
            // the autofit by its anchor among the unknown children.
            let item = RawTypedChild {
                ordinal: body_pr.autofit.as_ref().map(|a| a.at.ordinal),
                bytes: render_autofit_xml(kind),
            };
            merged_content(&[item], &body_pr.unknown)
        }
    };
    wrap_run_props(tree, elem_node, &start_tag, &content)
}

/// `a:bodyPr`'s own start tag, rebuilt. Same table shape and same
/// "touched overwrites in place, untouched copies through, absent-but-
/// touched appends" rules as `build_run_props_start_tag` — see that
/// function's own comment.
fn build_body_pr_start_tag(tree: &RawTree, elem_node: usize, edit: &BodyPropsEdit) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        return Vec::new();
    };

    let table: [(&[u8], Option<Vec<u8>>); 10] = [
        (
            b"anchor",
            edit.anchor.map(|v| anchor_kind_str(v).as_bytes().to_vec()),
        ),
        (
            b"wrap",
            edit.wrap.map(|v| wrap_kind_str(v).as_bytes().to_vec()),
        ),
        (
            b"vert",
            edit.vert.map(|v| vert_kind_str(v).as_bytes().to_vec()),
        ),
        (b"lIns", edit.inset_l.map(|v| v.to_string().into_bytes())),
        (b"tIns", edit.inset_t.map(|v| v.to_string().into_bytes())),
        (b"rIns", edit.inset_r.map(|v| v.to_string().into_bytes())),
        (b"bIns", edit.inset_b.map(|v| v.to_string().into_bytes())),
        (b"numCol", edit.num_col.map(|v| v.to_string().into_bytes())),
        (b"spcCol", edit.spc_col.map(|v| v.to_string().into_bytes())),
        // `@anchorCtr` is ECMA `xsd:boolean`. Written `1`/`0` rather
        // than `true`/`false`, the spelling every other boolean
        // attribute this module writes uses.
        (
            b"anchorCtr",
            edit.anchor_ctr
                .map(|v| if v { b"1".to_vec() } else { b"0".to_vec() }),
        ),
    ];

    let mut seen = [false; 10];
    let mut out = Vec::with_capacity(64);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        // **The guard matters.** Unlike `build_run_props_start_tag`, whose
        // table is built from the fully-lifted `RunProps` and therefore
        // already holds every attribute's current value, this table is
        // built from the EDIT -- so a `None` entry means "not this edit's
        // business", not "absent from the document". Matching on position
        // alone would mark such an attribute seen and write nothing,
        // silently deleting it: three ops in a row would each erase the
        // previous one's work and only the last would survive.
        match table.iter().position(|(n, _)| *n == attr.name.as_slice()) {
            Some(idx) if table[idx].1.is_some() => {
                seen[idx] = true;
                if let Some(value) = &table[idx].1 {
                    push_attr(&mut out, table[idx].0, value);
                }
            }
            _ => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    for (idx, (attr_name, value)) in table.iter().enumerate() {
        if !seen[idx] {
            if let Some(value) = value {
                push_attr(&mut out, attr_name, value);
            }
        }
    }
    out.push(b'>');
    out
}

/// `@anchor`'s own ECMA spellings (`ST_TextAnchoringType`).
fn anchor_kind_str(kind: AnchorKind) -> &'static str {
    match kind {
        AnchorKind::Top => "t",
        AnchorKind::Center => "ctr",
        AnchorKind::Bottom => "b",
        AnchorKind::Justify => "just",
        AnchorKind::Distribute => "dist",
    }
}

/// `@vert`'s own ECMA spellings (`ST_TextVerticalType`).
fn vert_kind_str(kind: VertKind) -> &'static str {
    match kind {
        VertKind::Horz => "horz",
        VertKind::Vert => "vert",
        VertKind::Vert270 => "vert270",
        VertKind::WordArtVert => "wordArtVert",
        VertKind::EaVert => "eaVert",
        VertKind::MongolianVert => "mongolianVert",
        VertKind::WordArtVertRtl => "wordArtVertRtl",
    }
}

/// The autofit CHILD this edit writes, as bytes.
///
/// `a:normAutofit` is written bare, with no `@fontScale` or
/// `@lnSpcReduction`: those two are a CONSUMER's cached result of
/// laying the text out, not an authoring choice, and inventing values
/// for them here would pin a scale this engine did not compute. Absent,
/// they default to 100% and 0 — "shrink as needed", which is what the
/// op means.
fn render_autofit_xml(kind: AutofitKind) -> Vec<u8> {
    match kind {
        AutofitKind::None => b"<a:noAutofit/>".to_vec(),
        AutofitKind::Shape => b"<a:spAutoFit/>".to_vec(),
        AutofitKind::Normal { .. } => b"<a:normAutofit/>".to_vec(),
    }
}

/// `@wrap`'s own ECMA spellings (`ST_TextWrappingType`).
fn wrap_kind_str(kind: WrapKind) -> &'static str {
    match kind {
        WrapKind::Square => "square",
        WrapKind::None => "none",
    }
}

/// `a:pPr`, the alignment leaf's own leaf (mirrors `emit_run_props`'s own
/// shape one level up, narrowed to the single `@algn` attribute this
/// cluster's own scope covers — module doc comment): rebuilds the
/// element's own START TAG via [`build_para_align_start_tag`] and reuses
/// its CONTENT (children, if any — `a:lnSpc`/`a:spcBef`/`a:spcAft`/bullet/
/// `a:tabLst`) 100% verbatim via [`original_run_props_content`]/
/// [`wrap_run_props`] — both despite their own `run_props`-flavored names
/// generic over any already-existing element handed a freshly-rebuilt
/// start tag (see [`wrap_run_props`]'s own doc comment: [`emit_xfrm`](super::xfrm::emit_xfrm)
/// already reuses it unchanged for `a:xfrm`'s own attribute rewrite; this
/// is the identical reuse shape, one more call site rather than a third
/// near-identical function under a new name).
fn emit_para_props_align(tree: &RawTree, props: &ParaProps, edit: &ParaPropsEdit) -> Vec<u8> {
    let elem_node = props.at.node;
    let start_tag = build_para_align_start_tag(tree, elem_node, edit);
    // An attribute-only edit reuses the content byte for byte, which is
    // what this function always did; only a spacing edit pays for a
    // rebuild. See `ParaPropsEdit::touches_spacing`.
    let content = if edit.touches_spacing() {
        let items = emit_para_props_children(tree, props, edit);
        merged_content(&items, &props.unknown)
    } else {
        original_run_props_content(tree, elem_node)
    };
    wrap_run_props(tree, elem_node, &start_tag, &content)
}

/// Hand-synthesizes one brand-new `<a:pPr algn="..."/>` element's complete
/// byte sequence from scratch, for [`emit_paragraph_align`]'s own
/// fresh-insert case ([`crate::edit::set_paragraph_alignment_and_reserialize`]
/// against a paragraph with no existing `a:pPr` at all) — the paragraph-
/// properties counterpart of [`synthesize_new_paragraph_xml`](super::paragraph_op::synthesize_new_paragraph_xml)/
/// [`synthesize_new_run_xml`](super::run_op::synthesize_new_run_xml) (this module's own top-of-file doc comment:
/// genuinely new bytes, no source span to slice). Always self-closing,
/// exactly one attribute — this cluster's own single-attribute scope
/// (module doc comment) means there is never anything else to author onto
/// a freshly-synthesized `a:pPr`.
fn synthesize_para_props_xml(edit: &ParaPropsEdit) -> Vec<u8> {
    let mut out = b"<a:pPr".to_vec();
    // Only what the edit actually asks for. A fresh element carries no
    // history to preserve, so there is nothing here to pass through --
    // and an attribute this edit does not name has no value to invent.
    if let AlignEdit::Set(a) = edit.align {
        push_attr(&mut out, b"algn", align_kind_str(a).as_bytes());
    }
    if let Some(level) = edit.level {
        push_attr(&mut out, b"lvl", level.to_string().as_bytes());
    }
    if let Some(margin_l) = edit.margin_l {
        push_attr(&mut out, b"marL", margin_l.to_string().as_bytes());
    }
    if let Some(indent) = edit.indent {
        push_attr(&mut out, b"indent", indent.to_string().as_bytes());
    }
    if let Some(rtl) = edit.rtl {
        push_attr(&mut out, b"rtl", if rtl { b"1" } else { b"0" });
    }
    // Spacing children, in ECMA's own sequence. A fresh element is
    // self-closing only when the edit writes no children at all.
    if !edit.touches_spacing() {
        out.extend_from_slice(b"/>");
        return out;
    }
    out.push(b'>');
    for (tag, value) in [
        ("a:lnSpc", edit.line_spacing),
        ("a:spcBef", edit.space_before),
        ("a:spcAft", edit.space_after),
    ] {
        if let Some(value) = value {
            out.extend_from_slice(&render_spacing_xml(tag, value));
        }
    }
    if let Some(hex) = edit.bullet_color {
        out.extend_from_slice(&render_bullet_color_xml(hex));
    }
    if let Some(value) = edit.bullet_size {
        out.extend_from_slice(&render_bullet_size_xml(value));
    }
    if let Some(face) = edit.bullet_font.as_deref() {
        out.extend_from_slice(
            format!(r#"<a:buFont typeface="{}"/>"#, escape_attr_value(face))
                .into_bytes()
                .as_slice(),
        );
    }
    out.extend_from_slice(b"</a:pPr>");
    out
}

/// `a:p`, alignment leaf (mirrors `emit_paragraph`'s own shape one level
/// down, for [`EditKind::ParagraphAlign`](super::edit_kind::EditKind::ParagraphAlign) instead of a run edit): rebuilds
/// ONLY this one paragraph's own `a:pPr` — existing, via
/// [`emit_para_props_align`] (start-tag-only rebuild, exactly
/// `emit_run_props`'s own shape one level up); absent, via a freshly
/// hand-synthesized `<a:pPr algn="..."/>` ([`synthesize_para_props_xml`]),
/// but ONLY when `align` is actually `Some` — when `align` is `None` and
/// there is no existing `a:pPr` either, the target state ("no `@algn`")
/// already holds, so nothing is inserted at all (a genuine, byte-level
/// no-op for this one paragraph, not a synthesized empty `<a:pPr/>` that
/// would change nothing semantically but add authoring noise). Every run
/// stays 100% verbatim ([`raw_typed`]) either way — this edit kind never
/// touches run content.
///
/// **Deliberately no defensive `sort_by_key` the way `emit_paragraph`'s
/// own (already-redundant, given that function's own push order — `a:pPr`
/// unconditionally first, then runs in their own stored, already-document-
/// ordered, sequence — already matches ordinal order) sort is.** Here it
/// would be actively WRONG, not merely redundant: a freshly-synthesized
/// `a:pPr` carries `ordinal: None`, which [`emit_children`](xenon_xml::emit::emit_children) never uses to
/// PLACE a typed child at all — array position alone does that (this
/// module's own top-of-file doc comment, the reorder-path paragraph) — but
/// a naive `.unwrap_or(u32::MAX)`-keyed sort would push it to the very
/// END, after every run: exactly backwards from ECMA's own
/// `CT_TextParagraph` content model (`pPr?, (br|fld|r)*, endParaRPr?`),
/// which places `a:pPr` strictly FIRST when present. Pushing it first,
/// unconditionally, and simply never sorting afterward is what actually
/// keeps it first.
fn emit_paragraph_align(tree: &RawTree, para: &Paragraph, edit: &ParaPropsEdit) -> Vec<u8> {
    let mut items = Vec::with_capacity(para.runs.len() + 1);
    match &para.props {
        Some(props) => {
            items.push(RawTypedChild {
                ordinal: Some(props.at.ordinal),
                bytes: emit_para_props_align(tree, props, edit),
            });
        }
        None => {
            if edit.needs_an_element() {
                items.push(RawTypedChild {
                    ordinal: None,
                    bytes: synthesize_para_props_xml(edit),
                });
            }
        }
    }
    for run in &para.runs {
        items.push(raw_typed(tree, run.at));
    }
    wrap_element(tree, para.at.node, &merged_content(&items, &para.unknown))
}

/// `p:txBody`, alignment leaf (mirrors [`emit_txbody`](super::text::emit_txbody)'s own shape one
/// level up, for [`EditKind::ParagraphAlign`](super::edit_kind::EditKind::ParagraphAlign) instead of a run edit):
/// `a:bodyPr` (verbatim, if present) plus every paragraph, the target
/// paragraph recursed via [`emit_paragraph_align`] and every other
/// paragraph verbatim, in original document order — same "every item's
/// own ordinal is already `Some` and already in array order, nothing to
/// sort" posture [`emit_txbody`](super::text::emit_txbody)'s own body already takes (only the ONE
/// level further down, [`emit_paragraph_align`] itself, ever has a
/// `None`-ordinal item to place).
pub(super) fn emit_txbody_paragraph_align(
    tree: &RawTree,
    body: &TextBody,
    paragraph_index: u32,
    edit: &ParaPropsEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    let mut found = false;
    for (idx, para) in body.paragraphs.iter().enumerate() {
        if !found && idx as u32 == paragraph_index {
            found = true;
            let bytes = emit_paragraph_align(tree, para, edit);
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
