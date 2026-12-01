//! The op contracts: which differences each kind of edit is allowed to
//! make.

use super::diff::Delta;
use super::op_kind::EditOpKind;
use super::types::DeltaKind;

/// Per-op delta contracts, table-driven via an exhaustive `match` over
/// [`EditOpKind`] (see that enum's own doc comment for the "adding a
/// variant without a contract fails the build" property this gives). Each
/// arm checks the delta's own `path` against `target_path`-relative
/// locations this op's own real writer behavior can produce (see each
/// [`EditOpKind`] variant's own doc comment for the citation) — path
/// anchoring is what lets this module tell "the target's own color
/// changed" apart from "some UNRELATED element happens to have the same
/// tag/attribute shape", the property the adversarial test in
/// `crates/xenon-model/tests/loss.rs` exists to prove.
// Every element this function's own REPLACE/INSERT-op formulas name below is
// the ONLY occurrence of its own tag among its immediate parent's children
// under this engine's current op surface (one a:rPr per a:r, one fill-choice
// child per a:rPr, one color-choice child per a:solidFill, one a:t per
// a:r, one p:spPr per p:sp, one a:xfrm per p:spPr, one a:off/a:ext per
// a:xfrm, one p:txBody per p:sp/p:cxnSp, one bullet-choice child per
// a:pPr) — so each always carries [`child_paths`]'s own `#0`
// same-tag-sibling suffix, which these formulas must reproduce exactly to
// compare equal against a real delta's own path (`child_paths` is the ONE
// path-naming scheme this module uses; see the module doc comment's "Path
// anchoring" section — a formula here that omitted `#0` would silently
// never match anything, which is exactly the bug a red-then-green pass
// against this module's own test suite caught before this comment was
// written). The three DELETE ops' own formulas (`RunDeleted`/
// `ParagraphDeleted`/`ShapeDeleted`) are a deliberate exception to the
// same-tag-sibling-uniqueness framing above: they match a REMOVED tag by
// NAME-membership in a closed set ([`is_run_like_tag`]/[`is_shape_node_tag`]),
// not a `#0`-suffixed exact path, because [`removed_kind`] never encodes
// which SPECIFIC same-tag sibling was removed in the delta itself — see
// each of those three variants' own doc comment for the positional
// soundness boundary this implies.
pub(super) fn contract_covers(op: EditOpKind, target_path: &str, delta: &Delta) -> bool {
    let r_pr = format!("{target_path}/a:rPr#0");
    let solid_fill = format!("{r_pr}/a:solidFill#0");
    let srgb_clr = format!("{solid_fill}/a:srgbClr#0");
    let sp_pr = format!("{target_path}/p:spPr#0");
    // A graphic frame's transform is its own `p:xfrm`, not one inside a
    // `p:spPr`; everything below it is spelled the same.
    let is_frame = target_path
        .rsplit('/')
        .next()
        .is_some_and(|leaf| leaf.starts_with("p:graphicFrame#"));
    let xfrm = if is_frame {
        format!("{target_path}/p:xfrm#0")
    } else {
        format!("{sp_pr}/a:xfrm#0")
    };
    let off = format!("{xfrm}/a:off#0");
    let ext = format!("{xfrm}/a:ext#0");
    let t = format!("{target_path}/a:t#0");
    // p:spPr's own fill / line / effect slots (ECMA CT_ShapeProperties'
    // fixed sequence `xfrm?, geometry?, EG_FillProperties?, ln?,
    // EG_EffectProperties?, ...` -- crate::edit::set_shape_fill_and_reserialize's
    // own doc comment cites the schema directly). Every one of these is
    // likewise the ONLY occurrence of its own tag among its parent's
    // children under this op surface, hence the uniform `#0` suffix the
    // comment above this function explains.
    let fill_solid = format!("{sp_pr}/a:solidFill#0");
    let fill_srgb = format!("{fill_solid}/a:srgbClr#0");
    let ln = format!("{sp_pr}/a:ln#0");
    let ln_solid = format!("{ln}/a:solidFill#0");
    let ln_srgb = format!("{ln_solid}/a:srgbClr#0");
    let effect_lst = format!("{sp_pr}/a:effectLst#0");
    let outer_shdw = format!("{effect_lst}/a:outerShdw#0");
    let shdw_srgb = format!("{outer_shdw}/a:srgbClr#0");
    let shdw_alpha = format!("{shdw_srgb}/a:alpha#0");
    // Paragraph-level: anchored at EditTarget::Paragraph's own a:p path.
    let p_pr = format!("{target_path}/a:pPr#0");
    let hl = format!("{r_pr}/a:highlight#0");
    let hl_srgb = format!("{hl}/a:srgbClr#0");
    let latin = format!("{r_pr}/a:latin#0");
    // a:pPr's own bullet-choice-group slot (EG_TextBullet) --
    // EditOpKind::ParagraphBulletSet's own three reachable tags.
    let bu_char = format!("{p_pr}/a:buChar#0");
    let bu_auto_num = format!("{p_pr}/a:buAutoNum#0");
    // ParagraphDeleted: anchored at EditTarget::Shape's own p:sp/p:cxnSp
    // path; the removed a:p's own PARENT is that shape's p:txBody, one
    // fixed segment further in (EditOpKind::ParagraphDeleted's own doc
    // comment explains why `#0` is always correct here).
    let tx_body = format!("{target_path}/p:txBody#0");
    let body_pr = format!("{tx_body}/a:bodyPr#0");

    let attr_touch = |name: &str| {
        matches!(
            &delta.kind,
            DeltaKind::AttributeAdded { attr, .. }
            | DeltaKind::AttributeRemoved { attr, .. }
            | DeltaKind::AttributeChanged { attr, .. }
                if attr == name
        )
    };
    let inserted_tag =
        |expect: &str| matches!(&delta.kind, DeltaKind::ElementInserted { tag } if tag == expect);
    let removed_tag =
        |expect: &str| matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if tag == expect);
    let removed_color_choice =
        || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_color_choice_tag(tag));
    // Only the two fill choices the fill/line primitives actually accept as
    // a pre-existing value can ever be the REMOVED side of a replace -- see
    // is_replaceable_fill_choice_tag's own doc comment.
    let removed_replaceable_fill = || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_replaceable_fill_choice_tag(tag));
    // Shape fills only -- see is_replaceable_shape_fill_tag's own doc
    // comment for why the background and line ops must NOT use this one.
    let removed_replaceable_shape_fill = || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_replaceable_shape_fill_tag(tag));
    // ParagraphBulletSet's own case (c) (a kind-change replace, e.g.
    // a:buChar -> a:buNone) -- see is_bullet_choice_tag's own doc comment
    // for why a:buBlip can never legitimately appear here.
    let removed_bullet_choice =
        || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_bullet_choice_tag(tag));
    // RunDeleted's own single-row contract -- see is_run_like_tag's own doc
    // comment for the three tags this recognizes.
    let removed_run_like =
        || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_run_like_tag(tag));
    // ShapeDeleted's own single-row contract -- see is_shape_node_tag's own
    // doc comment for the five tags this recognizes.
    let removed_shape_node =
        || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_shape_node_tag(tag));
    // Shared across BOTH a:ln ops, exactly as `fresh_xfrm` is shared across
    // the five transform ops: one call inserting a brand-new a:ln bundles
    // whichever of `rgb_hex`/`width_emu` it touched into that one element
    // (crate::emit::emit_fresh_ln). Per-attribute/-child decomposition
    // (emit_inserted_subtree) is what keeps this shared clause from letting
    // either op explain the OTHER one's contribution.
    let fresh_ln = delta.path == sp_pr && inserted_tag("a:ln");
    // Shared across every shape-transform op: a freshly-created a:xfrm
    // bundles whatever subset of off/ext/rot/flipH/flipV this call touched
    // into ONE new element (crate::emit::emit_xfrm's own fresh-insert
    // branch) — see EditOpKind::ShapeOffsetSet's own doc comment.
    let fresh_xfrm = delta.path == sp_pr && inserted_tag("a:xfrm");
    // Both transparency ops: `solid` is the a:solidFill path, and the
    // colour inside it may be any colour choice -- one segment further in.
    let alpha_covers = |solid: &str| {
        let Some(rest) = delta.path.strip_prefix(&format!("{solid}/")) else {
            return false;
        };
        let mut segments = rest.split('/');
        let color_tag = segments
            .next()
            .and_then(|s| s.split('#').next())
            .unwrap_or("");
        if !is_color_choice_tag(color_tag) {
            return false;
        }
        match segments.next() {
            None => {
                inserted_tag("a:alpha")
                    || removed_tag("a:alpha")
                    || removed_tag("a:alphaMod")
                    || removed_tag("a:alphaOff")
            }
            Some("a:alpha#0") => segments.next().is_none() && attr_touch("val"),
            Some(_) => false,
        }
    };

    match op {
        EditOpKind::RunColorSet => {
            (delta.path == r_pr && inserted_tag("a:solidFill"))
                || (delta.path == srgb_clr && attr_touch("val"))
                || (delta.path == solid_fill
                    && (inserted_tag("a:srgbClr") || removed_color_choice()))
        }
        EditOpKind::RunBoldSet => delta.path == r_pr && attr_touch("b"),
        EditOpKind::RunItalicSet => delta.path == r_pr && attr_touch("i"),
        EditOpKind::RunUnderlineSet => delta.path == r_pr && attr_touch("u"),
        EditOpKind::RunSizeSet => delta.path == r_pr && attr_touch("sz"),
        EditOpKind::RunStrikeSet => delta.path == r_pr && attr_touch("strike"),
        EditOpKind::RunCapsSet => delta.path == r_pr && attr_touch("cap"),
        EditOpKind::RunTrackingSet => delta.path == r_pr && attr_touch("spc"),
        EditOpKind::RunBaselineSet => delta.path == r_pr && attr_touch("baseline"),
        EditOpKind::RunHighlightSet => {
            (delta.path == r_pr && (inserted_tag("a:highlight") || removed_tag("a:highlight")))
                || (delta.path == hl && (inserted_tag("a:srgbClr") || removed_color_choice()))
                || (delta.path == hl_srgb && attr_touch("val"))
        }
        EditOpKind::RunFontSet => {
            (delta.path == r_pr && inserted_tag("a:latin"))
                || (delta.path == latin && attr_touch("typeface"))
        }
        EditOpKind::RunTextSet => {
            (delta.path == target_path && inserted_tag("a:t"))
                || (delta.path == t && matches!(&delta.kind, DeltaKind::TextChanged { .. }))
        }
        EditOpKind::ShapeOffsetSet => {
            fresh_xfrm
                || (delta.path == xfrm && inserted_tag("a:off"))
                || (delta.path == off && (attr_touch("x") || attr_touch("y")))
        }
        EditOpKind::ShapeExtentSet => {
            fresh_xfrm
                || (delta.path == xfrm && inserted_tag("a:ext"))
                || (delta.path == ext && (attr_touch("cx") || attr_touch("cy")))
        }
        EditOpKind::ShapeRotationSet => fresh_xfrm || (delta.path == xfrm && attr_touch("rot")),
        EditOpKind::ShapeFlipHSet => fresh_xfrm || (delta.path == xfrm && attr_touch("flipH")),
        EditOpKind::ShapeFlipVSet => fresh_xfrm || (delta.path == xfrm && attr_touch("flipV")),
        EditOpKind::ShapeFillSet => {
            (delta.path == sp_pr
                && (inserted_tag("a:solidFill")
                    || inserted_tag("a:noFill")
                    || removed_replaceable_shape_fill()))
                || (delta.path == fill_solid
                    && (inserted_tag("a:srgbClr") || removed_color_choice()))
                || (delta.path == fill_srgb && attr_touch("val"))
        }
        EditOpKind::ShapeLineColorSet => {
            fresh_ln
                || (delta.path == ln && (inserted_tag("a:solidFill") || removed_replaceable_fill()))
                || (delta.path == ln_solid && (inserted_tag("a:srgbClr") || removed_color_choice()))
                || (delta.path == ln_srgb && attr_touch("val"))
        }
        EditOpKind::ShapeLineWidthSet => fresh_ln || (delta.path == ln && attr_touch("w")),
        EditOpKind::ShapeAdjustSet => {
            let prst_geom = format!("{sp_pr}/a:prstGeom#0");
            let av_lst = format!("{prst_geom}/a:avLst#0");
            (delta.path == prst_geom && (inserted_tag("a:avLst") || removed_tag("a:avLst")))
                || (delta.path == av_lst && (inserted_tag("a:gd") || removed_tag("a:gd")))
                || delta.path.starts_with(&format!("{av_lst}/a:gd"))
        }
        EditOpKind::ShapeSoftEdgeSet => {
            let soft_edge = format!("{effect_lst}/a:softEdge#0");
            (delta.path == sp_pr && (inserted_tag("a:effectLst") || removed_tag("a:effectLst")))
                || (delta.path == effect_lst
                    && (inserted_tag("a:softEdge") || removed_tag("a:softEdge")))
                || (delta.path == soft_edge && attr_touch("rad"))
        }
        EditOpKind::PictureCropSet => {
            let blip_fill = format!("{target_path}/p:blipFill#0");
            let src_rect = format!("{blip_fill}/a:srcRect#0");
            (delta.path == blip_fill && (inserted_tag("a:srcRect") || removed_tag("a:srcRect")))
                || (delta.path == src_rect
                    && (attr_touch("l") || attr_touch("t") || attr_touch("r") || attr_touch("b")))
        }
        EditOpKind::ShapeIdentitySet => {
            is_own_cnvpr(target_path, &delta.path)
                && (attr_touch("name") || attr_touch("descr") || attr_touch("title"))
        }
        EditOpKind::ShapeGeometrySet => {
            let prst_geom = format!("{sp_pr}/a:prstGeom#0");
            (delta.path == sp_pr
                && (inserted_tag("a:prstGeom")
                    || removed_tag("a:prstGeom")
                    || removed_tag("a:custGeom")))
                || delta.path == prst_geom
                || delta.path.starts_with(&format!("{prst_geom}/"))
        }
        EditOpKind::ShapeLineStyleSet => {
            let style_tags = [
                "a:prstDash",
                "a:custDash",
                "a:round",
                "a:bevel",
                "a:miter",
                "a:headEnd",
                "a:tailEnd",
            ];
            let under_style = style_tags
                .iter()
                .any(|tag| delta.path.starts_with(&format!("{ln}/{tag}#0")));
            fresh_ln
                || (delta.path == ln && attr_touch("cap"))
                || (delta.path == ln
                    && style_tags
                        .iter()
                        .any(|tag| inserted_tag(tag) || removed_tag(tag)))
                || under_style
        }
        EditOpKind::ShapeShadowSet => {
            (delta.path == sp_pr && (inserted_tag("a:effectLst") || removed_tag("a:effectLst")))
                || (delta.path == effect_lst
                    && (inserted_tag("a:outerShdw") || removed_tag("a:outerShdw")))
                || (delta.path == outer_shdw
                    && (attr_touch("blurRad")
                        || attr_touch("dist")
                        || attr_touch("dir")
                        || inserted_tag("a:srgbClr")
                        || removed_color_choice()))
                || (delta.path == shdw_srgb && (attr_touch("val") || inserted_tag("a:alpha")))
                || (delta.path == shdw_alpha && attr_touch("val"))
        }
        EditOpKind::ParagraphAlignSet => {
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr && attr_touch("algn"))
        }
        EditOpKind::ParagraphLevelSet => {
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr && attr_touch("lvl"))
        }
        EditOpKind::ParagraphIndentSet => {
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr && (attr_touch("marL") || attr_touch("indent")))
        }
        EditOpKind::ParagraphDirectionSet => {
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr && attr_touch("rtl"))
        }
        EditOpKind::ShapeGradientSet => {
            let grad_fill = format!("{sp_pr}/a:gradFill#0");
            (delta.path == sp_pr
                && (inserted_tag("a:gradFill") || removed_replaceable_shape_fill()))
                || delta.path == grad_fill
                || delta.path.starts_with(&format!("{grad_fill}/"))
        }
        EditOpKind::ShapePictureSet => {
            let blip_fill = format!("{sp_pr}/a:blipFill#0");
            (delta.path == sp_pr
                && (inserted_tag("a:blipFill") || removed_replaceable_shape_fill()))
                || delta.path == blip_fill
                || delta.path.starts_with(&format!("{blip_fill}/"))
        }
        EditOpKind::ParagraphSpacingSet => {
            let spacing_tags = ["a:lnSpc", "a:spcBef", "a:spcAft"];
            let under_spacing = spacing_tags
                .iter()
                .any(|tag| delta.path.starts_with(&format!("{p_pr}/{tag}#0")));
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr
                    && spacing_tags
                        .iter()
                        .any(|tag| inserted_tag(tag) || removed_tag(tag)))
                || under_spacing
        }
        EditOpKind::ParagraphBulletStyleSet => {
            // `a:buSzPct` and `a:buSzPts` are one ECMA slot under two
            // tags, so both are listed: changing the unit removes one
            // and inserts the other.
            let bullet_style_tags = ["a:buSzPct", "a:buSzPts", "a:buClr", "a:buFont"];
            let under_bullet_style = bullet_style_tags
                .iter()
                .any(|tag| delta.path.starts_with(&format!("{p_pr}/{tag}#0")));
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr
                    && bullet_style_tags
                        .iter()
                        .any(|tag| inserted_tag(tag) || removed_tag(tag)))
                || under_bullet_style
        }
        EditOpKind::BodyPropsSet => {
            // Every attribute `BodyPropsEdit` can write, plus the autofit
            // CHILD -- one of three tags, replacing whichever of the
            // three was there.
            let autofit_tags = ["a:noAutofit", "a:spAutoFit", "a:normAutofit"];
            (delta.path == body_pr
                && (attr_touch("anchor")
                    || attr_touch("wrap")
                    || attr_touch("vert")
                    || attr_touch("lIns")
                    || attr_touch("tIns")
                    || attr_touch("rIns")
                    || attr_touch("bIns")
                    || attr_touch("numCol")
                    || attr_touch("spcCol")
                    || attr_touch("anchorCtr")))
                || (delta.path == body_pr
                    && autofit_tags
                        .iter()
                        .any(|tag| inserted_tag(tag) || removed_tag(tag)))
        }
        EditOpKind::ParagraphBulletSet => {
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr
                    && (inserted_tag("a:buNone")
                        || inserted_tag("a:buChar")
                        || inserted_tag("a:buAutoNum")
                        || removed_bullet_choice()))
                || (delta.path == bu_char && attr_touch("char"))
                || (delta.path == bu_auto_num && attr_touch("type"))
        }
        EditOpKind::RunDeleted => delta.path == target_path && removed_run_like(),
        EditOpKind::ParagraphDeleted => delta.path == tx_body && removed_tag("a:p"),
        EditOpKind::ShapeDeleted => delta.path == parent_path(target_path) && removed_shape_node(),
        EditOpKind::ParagraphInserted { at_index } => {
            // Anchored at EditTarget::Shape's own path -- tx_body is the
            // fresh a:p's own PARENT (ParagraphDeleted's own anchor,
            // reused verbatim), new_p/new_r/new_t are the fresh a:p's own
            // #{at_index}-pinned path and its two fresh descendants' own
            // paths (EditOpKind::ParagraphInserted's own doc comment).
            let new_p = format!("{tx_body}/a:p#{at_index}");
            let new_r = format!("{new_p}/a:r#0");
            let new_t = format!("{new_r}/a:t#0");
            (delta.path == tx_body && inserted_tag("a:p"))
                || (delta.path == new_p && inserted_tag("a:r"))
                // `a:rPr` joins `a:t` here because every run this crate
                // synthesizes now carries an empty one -- see
                // `emit::synthesize_new_run_xml`'s own doc comment for why.
                // Without this clause the detector reports a legitimately
                // inserted `a:rPr` as UNEXPLAINED, which is an E_SERIALIZE
                // for any document that gained text.
                || (delta.path == new_r && (inserted_tag("a:rPr") || inserted_tag("a:t")))
                || (delta.path == new_t && matches!(&delta.kind, DeltaKind::TextChanged { .. }))
        }
        EditOpKind::RunInserted { at_run_index } => {
            // Anchored at EditTarget::Paragraph's own path (the fresh
            // a:r's own PARENT, RunDeleted's own anchor one level up,
            // reused verbatim); new_r/new_t are the fresh a:r's own
            // #{at_run_index}-pinned path and its own a:t descendant's own
            // path (EditOpKind::RunInserted's own doc comment).
            let new_r = format!("{target_path}/a:r#{at_run_index}");
            let new_t = format!("{new_r}/a:t#0");
            (delta.path == target_path && inserted_tag("a:r"))
                // `a:rPr` joins `a:t` here because every run this crate
                // synthesizes now carries an empty one -- see
                // `emit::synthesize_new_run_xml`'s own doc comment for why.
                // Without this clause the detector reports a legitimately
                // inserted `a:rPr` as UNEXPLAINED, which is an E_SERIALIZE
                // for any document that gained text.
                || (delta.path == new_r && (inserted_tag("a:rPr") || inserted_tag("a:t")))
                || (delta.path == new_t && matches!(&delta.kind, DeltaKind::TextChanged { .. }))
        }
        EditOpKind::SlideShowSet => delta.path == parent_path(target_path) && attr_touch("show"),
        EditOpKind::SlideNameSet => delta.path == target_path && attr_touch("name"),
        EditOpKind::ShapeHiddenSet => {
            is_own_cnvpr(target_path, &delta.path) && attr_touch("hidden")
        }
        EditOpKind::ShapeFillAlphaSet => alpha_covers(&fill_solid),
        EditOpKind::ShapeLineAlphaSet => alpha_covers(&ln_solid),
        EditOpKind::SlideNotesSet => {
            let sp_tree = format!("{target_path}/p:spTree#0");
            let in_shape = delta.path.strip_prefix(&format!("{sp_tree}/p:sp#"));
            (delta.path == sp_tree && inserted_tag("p:sp"))
                || in_shape.is_some_and(|rest| {
                    rest.contains("/p:txBody#0")
                        || (!rest.contains('/') && inserted_tag("p:txBody"))
                })
        }
        EditOpKind::SlideTransitionSet => {
            let root = parent_path(target_path);
            let transition = format!("{root}/p:transition#0");
            (delta.path == root
                && (inserted_tag("p:transition")
                    || removed_tag("p:transition")
                    || removed_tag("mc:AlternateContent")))
                || delta.path == transition
                || delta.path.starts_with(&format!("{transition}/"))
        }
        EditOpKind::SlideBackgroundSet => {
            // Anchored at EditTarget::Part's own p:cSld path. bg/bg_pr/
            // bg_solid/bg_srgb mirror ShapeFillSet's own sp_pr/fill_solid/
            // fill_srgb ladder two tree levels up (EditOpKind::
            // SlideBackgroundSet's own doc comment).
            let bg = format!("{target_path}/p:bg#0");
            let bg_pr = format!("{bg}/p:bgPr#0");
            let bg_solid = format!("{bg_pr}/a:solidFill#0");
            let bg_srgb = format!("{bg_solid}/a:srgbClr#0");
            (delta.path == target_path && inserted_tag("p:bg"))
                || (delta.path == bg && (inserted_tag("p:bgPr") || removed_tag("p:bgRef")))
                || (delta.path == bg_pr
                    && (inserted_tag("a:solidFill")
                        || inserted_tag("a:noFill")
                        || removed_replaceable_fill()))
                || (delta.path == bg_solid && (inserted_tag("a:srgbClr") || removed_color_choice()))
                || (delta.path == bg_srgb && attr_touch("val"))
        }
        EditOpKind::ShapeInserted { at_sp_index } => {
            // Anchored at EditTarget::Part's own p:cSld path -- sp_tree is
            // p:cSld's OTHER required-cardinality-one child (EditOpKind::
            // ShapeInserted's own doc comment); new_sp is the fresh p:sp's
            // own #{at_sp_index}-pinned path (a PER-TAG p:sp count, immune
            // to interspersed non-p:sp shape-node siblings).
            let sp_tree = format!("{target_path}/p:spTree#0");
            let new_sp = format!("{sp_tree}/p:sp#{at_sp_index}");
            let nv_sp_pr = format!("{new_sp}/p:nvSpPr#0");
            let sh_sp_pr = format!("{new_sp}/p:spPr#0");
            let sh_tx_body = format!("{new_sp}/p:txBody#0");
            let cnv_pr = format!("{nv_sp_pr}/p:cNvPr#0");
            let cnv_sp_pr = format!("{nv_sp_pr}/p:cNvSpPr#0");
            let sh_xfrm = format!("{sh_sp_pr}/a:xfrm#0");
            let sh_off = format!("{sh_xfrm}/a:off#0");
            let sh_ext = format!("{sh_xfrm}/a:ext#0");
            let prst_geom = format!("{sh_sp_pr}/a:prstGeom#0");
            let sh_p = format!("{sh_tx_body}/a:p#0");
            let sh_r = format!("{sh_p}/a:r#0");
            let sh_t = format!("{sh_r}/a:t#0");
            (delta.path == sp_tree && inserted_tag("p:sp"))
                || (delta.path == new_sp
                    && (inserted_tag("p:nvSpPr")
                        || inserted_tag("p:spPr")
                        || inserted_tag("p:txBody")))
                || (delta.path == nv_sp_pr
                    && (inserted_tag("p:cNvPr")
                        || inserted_tag("p:cNvSpPr")
                        || inserted_tag("p:nvPr")))
                || (delta.path == cnv_pr && (attr_touch("id") || attr_touch("name")))
                || (delta.path == cnv_sp_pr && attr_touch("txBox"))
                || (delta.path == sh_sp_pr
                    && (inserted_tag("a:xfrm") || inserted_tag("a:prstGeom")))
                || (delta.path == sh_xfrm && (inserted_tag("a:off") || inserted_tag("a:ext")))
                || (delta.path == sh_off && (attr_touch("x") || attr_touch("y")))
                || (delta.path == sh_ext && (attr_touch("cx") || attr_touch("cy")))
                || (delta.path == prst_geom && (attr_touch("prst") || inserted_tag("a:avLst")))
                || (delta.path == sh_tx_body && (inserted_tag("a:bodyPr") || inserted_tag("a:p")))
                || (delta.path == sh_p && inserted_tag("a:r"))
                // `a:rPr` joins `a:t` here because every run this crate
                // synthesizes now carries an empty one -- see
                // `emit::synthesize_new_run_xml`'s own doc comment for why.
                // Without this clause the detector reports a legitimately
                // inserted `a:rPr` as UNEXPLAINED, which is an E_SERIALIZE
                // for any document that gained text.
                || (delta.path == sh_r && (inserted_tag("a:rPr") || inserted_tag("a:t")))
                || (delta.path == sh_t && matches!(&delta.kind, DeltaKind::TextChanged { .. }))
        }
        EditOpKind::ConnectorInserted { at_cxn_index } => {
            // The connector twin of ShapeInserted's own ladder, element for
            // element against synthesize_new_connector_xml's output.
            let sp_tree = format!("{target_path}/p:spTree#0");
            let new_cxn = format!("{sp_tree}/p:cxnSp#{at_cxn_index}");
            let nv = format!("{new_cxn}/p:nvCxnSpPr#0");
            let cxn_sp_pr = format!("{new_cxn}/p:spPr#0");
            let cnv_pr = format!("{nv}/p:cNvPr#0");
            let cxn_xfrm = format!("{cxn_sp_pr}/a:xfrm#0");
            let cxn_off = format!("{cxn_xfrm}/a:off#0");
            let cxn_ext = format!("{cxn_xfrm}/a:ext#0");
            let prst_geom = format!("{cxn_sp_pr}/a:prstGeom#0");
            let ln = format!("{cxn_sp_pr}/a:ln#0");
            let ln_fill = format!("{ln}/a:solidFill#0");
            let ln_clr = format!("{ln_fill}/a:srgbClr#0");
            (delta.path == sp_tree && inserted_tag("p:cxnSp"))
                || (delta.path == new_cxn
                    && (inserted_tag("p:nvCxnSpPr") || inserted_tag("p:spPr")))
                || (delta.path == nv
                    && (inserted_tag("p:cNvPr")
                        || inserted_tag("p:cNvCxnSpPr")
                        || inserted_tag("p:nvPr")))
                || (delta.path == cnv_pr && (attr_touch("id") || attr_touch("name")))
                || (delta.path == cxn_sp_pr
                    && (inserted_tag("a:xfrm")
                        || inserted_tag("a:prstGeom")
                        || inserted_tag("a:ln")))
                || (delta.path == cxn_xfrm && (inserted_tag("a:off") || inserted_tag("a:ext")))
                || (delta.path == cxn_off && (attr_touch("x") || attr_touch("y")))
                || (delta.path == cxn_ext && (attr_touch("cx") || attr_touch("cy")))
                || (delta.path == prst_geom && (attr_touch("prst") || inserted_tag("a:avLst")))
                || (delta.path == ln && (attr_touch("w") || inserted_tag("a:solidFill")))
                || (delta.path == ln_fill && inserted_tag("a:srgbClr"))
                || (delta.path == ln_clr && attr_touch("val"))
        }
        EditOpKind::PictureInserted { at_pic_index } => {
            let sp_tree = format!("{target_path}/p:spTree#0");
            let new_pic = format!("{sp_tree}/p:pic#{at_pic_index}");
            (delta.path == sp_tree && inserted_tag("p:pic"))
                || delta.path == new_pic
                || delta.path.starts_with(&format!("{new_pic}/"))
        }
        EditOpKind::ShapeCopiedIn {
            connector,
            at_index,
        } => {
            // The node, and everything under it: the copy is another
            // shape's markup, so there is no fixed ladder to walk -- but
            // nothing outside the new node is explained by this op.
            let tag = if connector { "p:cxnSp" } else { "p:sp" };
            let sp_tree = format!("{target_path}/p:spTree#0");
            let new_node = format!("{sp_tree}/{tag}#{at_index}");
            (delta.path == sp_tree && inserted_tag(tag))
                || delta.path == new_node
                || delta.path.starts_with(&format!("{new_node}/"))
        }
        EditOpKind::TitlePlaceholderInserted { at_sp_index } => {
            // Anchored at EditTarget::Part's own p:cSld path, the same
            // sp_tree/new_sp scheme EditOpKind::ShapeInserted's own arm
            // uses (EditOpKind::TitlePlaceholderInserted's own doc
            // comment) -- the fresh subtree's own SHAPE differs
            // (synthesize_new_title_placeholder_xml, not
            // synthesize_new_shape_xml).
            let sp_tree = format!("{target_path}/p:spTree#0");
            let new_sp = format!("{sp_tree}/p:sp#{at_sp_index}");
            let nv_sp_pr = format!("{new_sp}/p:nvSpPr#0");
            let ttl_tx_body = format!("{new_sp}/p:txBody#0");
            let cnv_pr = format!("{nv_sp_pr}/p:cNvPr#0");
            let cnv_sp_pr = format!("{nv_sp_pr}/p:cNvSpPr#0");
            let nv_pr = format!("{nv_sp_pr}/p:nvPr#0");
            let sp_locks = format!("{cnv_sp_pr}/a:spLocks#0");
            let ph = format!("{nv_pr}/p:ph#0");
            let ttl_p = format!("{ttl_tx_body}/a:p#0");
            let ttl_r = format!("{ttl_p}/a:r#0");
            let ttl_t = format!("{ttl_r}/a:t#0");
            (delta.path == sp_tree && inserted_tag("p:sp"))
                || (delta.path == new_sp
                    && (inserted_tag("p:nvSpPr")
                        || inserted_tag("p:spPr")
                        || inserted_tag("p:txBody")))
                || (delta.path == nv_sp_pr
                    && (inserted_tag("p:cNvPr")
                        || inserted_tag("p:cNvSpPr")
                        || inserted_tag("p:nvPr")))
                || (delta.path == cnv_pr && (attr_touch("id") || attr_touch("name")))
                || (delta.path == cnv_sp_pr && inserted_tag("a:spLocks"))
                || (delta.path == sp_locks && attr_touch("noGrp"))
                || (delta.path == nv_pr && inserted_tag("p:ph"))
                || (delta.path == ph && attr_touch("type"))
                || (delta.path == ttl_tx_body && (inserted_tag("a:bodyPr") || inserted_tag("a:p")))
                || (delta.path == ttl_p && inserted_tag("a:r"))
                // `a:rPr` joins `a:t` here because every run this crate
                // synthesizes now carries an empty one -- see
                // `emit::synthesize_new_run_xml`'s own doc comment for why.
                // Without this clause the detector reports a legitimately
                // inserted `a:rPr` as UNEXPLAINED, which is an E_SERIALIZE
                // for any document that gained text.
                || (delta.path == ttl_r && (inserted_tag("a:rPr") || inserted_tag("a:t")))
                || (delta.path == ttl_t && matches!(&delta.kind, DeltaKind::TextChanged { .. }))
        }
        // EditOpKind::ShapesReordered's own contract is established
        // entirely by detect_losses's own pre-check (multiset equality of
        // the affected container's own direct children, checked BEFORE any
        // Delta row for that container is ever produced) -- never by a
        // per-delta pattern match here. Always false: the multiset-equal
        // case already leaves nothing under this op's own container for
        // this arm to see, and the multiset-UNEQUAL case (the negative
        // test's own hand-corrupted byte) must NOT be explained away by
        // broadly accepting "anything under this container" -- see this
        // variant's own doc comment for the full reasoning.
        EditOpKind::ShapesReordered { .. } => false,
        // EditOpKind::ShapesGrouped's own contract is likewise established
        // entirely by detect_losses's own pre-check (the two-level, "unwrap
        // the new group" multiset equality, checked BEFORE any Delta row
        // for p:spTree is ever produced) -- never by a per-delta pattern
        // match here. Always false, for the same reason
        // EditOpKind::ShapesReordered's own arm is: the sound case already
        // leaves nothing under p:spTree for this arm to see (the new
        // group's own freshly-synthesized wrapper content included -- it
        // is accepted by never being compared at all, not by a clause
        // here), and the unsound case must NOT be explained away by
        // broadly accepting "anything under p:spTree" -- see this
        // variant's own doc comment for the full reasoning.
        EditOpKind::ShapesGrouped { .. } => false,
        // EditOpKind::ShapesUngrouped's own contract is likewise
        // established entirely by detect_losses's own precheck (positional
        // splice-congruence, checked BEFORE any Delta row for p:spTree is
        // ever produced -- a genuinely different soundness argument from
        // ShapesReordered's/ShapesGrouped's own byte-span multiset, see
        // that variant's own doc comment) -- never by a per-delta pattern
        // match here. Always false, for the identical reason
        // EditOpKind::ShapesGrouped's own arm is: the sound case already
        // leaves nothing under p:spTree for this arm to see (every
        // per-child delta this op DOES produce is pre-explained directly by
        // detect_losses's own precheck, via ungroup_child_delta_conforms,
        // never routed through this function at all), and the unsound case
        // must NOT be explained away by broadly accepting "anything under
        // p:spTree" here either.
        EditOpKind::ShapesUngrouped { .. } => false,
        // EditOpKind::ShapeDuplicated's own contract is likewise
        // established entirely by detect_losses's own precheck (the clone
        // paired directly against the original by identity, plus a
        // byte-for-byte reconstruction check on the container's own
        // children with the clone removed -- see that variant's own doc
        // comment for the full two-part argument) -- never by a per-delta
        // pattern match here. Always false, for the identical reason every
        // other precheck-only variant's own arm is: the sound case already
        // leaves nothing under the container for this arm to see (the
        // clone's own single p:cNvPr@id delta is pre-explained directly by
        // detect_losses's own precheck, never routed through this function
        // at all), and the unsound case must NOT be explained away by
        // broadly accepting "anything under this container" here either.
        EditOpKind::ShapeDuplicated { .. } => false,
        // Precheck-only, for the reason every precheck-only arm above is:
        // the sound case leaves nothing under the paragraph for this arm to
        // see, and the unsound case must not be waved through here.
        EditOpKind::RunSplit { .. } => false,
    }
}

/// The three `EG_TextBullet` tags [`crate::edit::set_paragraph_bullet_and_reserialize`]
/// can ever write ([`crate::emit::BulletWrite`]'s own three variants) --
/// deliberately narrower than ECMA's own four-member choice group, which
/// also admits `a:buBlip`. See [`EditOpKind::ParagraphBulletSet`]'s own doc
/// comment for why a pre-existing `a:buBlip` can never legitimately be the
/// tag this op's own delta removes.
fn is_bullet_choice_tag(tag: &str) -> bool {
    matches!(tag, "a:buNone" | "a:buChar" | "a:buAutoNum")
}

/// The three run-like tags a paragraph's own runs can carry
/// (`find_run_in_shape`'s own doc comment; ECMA `CT_TextParagraph`'s own
/// `(EG_TextRun)*` sequence, `EG_TextRun` = `a:r | a:br | a:fld`) -- used
/// solely by [`EditOpKind::RunDeleted`]'s own contract to recognize which
/// removed tag [`crate::edit::delete_run_and_reserialize`] can produce.
fn is_run_like_tag(tag: &str) -> bool {
    matches!(tag, "a:r" | "a:br" | "a:fld")
}

/// Every [`crate::tree::ShapeNode`] variant's own tag
/// (`p:sp`/`p:cxnSp`/`p:pic`/`p:grpSp`/`p:graphicFrame`) --
/// [`crate::edit::delete_shape_and_reserialize`]'s own "Scope, precisely"
/// section states every one of these is a valid deletion target, unlike
/// every MUTATE-in-place op in this module (`p:sp`/`p:cxnSp` only). Used
/// solely by [`EditOpKind::ShapeDeleted`]'s own contract.
fn is_shape_node_tag(tag: &str) -> bool {
    matches!(
        tag,
        "p:sp" | "p:cxnSp" | "p:pic" | "p:grpSp" | "p:graphicFrame"
    )
}

/// The substring of `path` before its own LAST `/`-separated segment --
/// [`EditOpKind::ShapeDeleted`]'s own one-segment "step up from
/// `target_path` to its PARENT" need, since [`EditTarget::Shape`](super::types::EditTarget::Shape) resolves
/// to the shape's own path, but a deletion's own delta is anchored at that
/// shape's PARENT (`removed_kind`'s own convention, matching every other
/// [`DeltaKind::ElementRemoved`]/[`DeltaKind::ElementInserted`] row in this
/// module). Every path this module ever builds is `/`-joined
/// ([`child_paths`](super::tree_helpers::child_paths)'s own scheme), so a bare `path` with no `/` at all (only
/// possible for [`root_path`](super::tree_helpers::root_path) itself, never a resolved shape path -- a shape
/// is always at least one `p:sld#0/.../p:sp#k` deep) falls back to `""`
/// rather than panicking (REL-REQ-5), a case this function's own one real
/// caller never reaches in practice.
/// Whether `path` is the target node's own `p:cNvPr`: the first child
/// of whichever `p:nvXxPr` wrapper its kind has (`p:nvSpPr` for a shape,
/// `p:nvCxnSpPr` for a connector).
fn is_own_cnvpr(target_path: &str, path: &str) -> bool {
    let Some(rest) = path
        .strip_prefix(target_path)
        .and_then(|r| r.strip_prefix('/'))
    else {
        return false;
    };
    matches!(
        rest.split_once('/'),
        Some((wrapper, "p:cNvPr#0")) if wrapper.starts_with("p:nv") && wrapper.ends_with("Pr#0")
    )
}

fn parent_path(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// ECMA `CT_ColorChoice` group members (`a:solidFill`'s only legal
/// children) — used solely to recognize [`EditOpKind::RunColorSet`]'s own
/// "replaced a non-sRGB color" contract shape (an `ElementRemoved` of
/// whichever one of these was previously authored).
fn is_color_choice_tag(tag: &str) -> bool {
    matches!(
        tag,
        "a:srgbClr" | "a:schemeClr" | "a:sysClr" | "a:prstClr" | "a:scrgbClr" | "a:hslClr"
    )
}

/// The ONLY two `EG_FillProperties` members
/// [`crate::edit::set_shape_fill_and_reserialize`] /
/// [`crate::edit::set_shape_line_and_reserialize`] will accept as an
/// already-authored value and therefore replace — **deliberately narrower
/// than the ECMA group**, which also admits
/// `a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`.
///
/// Both primitives reject what they cannot read up front
/// (`EditError::UnsupportedExistingFill` /
/// `EditError::UnsupportedExistingLineFill`, each checked before
/// `emit_edited_part` is ever called — see the reject blocks in
/// `crate::edit`), so no run of either op can produce a delta that
/// REMOVES one of those. Listing them here anyway would hand a future
/// silently-overwriting regression a ready-made excuse: a fill vanishing
/// from a `p:spPr` would be reported `explained` instead of caught. That
/// is the whole reason this pair of ops is contractible at all — see
/// [`EditOpKind`]'s own doc comment.
///
/// **`a:gradFill` is deliberately absent HERE even though shape fills
/// can now replace one.** That exception belongs to the two shape-fill
/// ops alone, which gate it on a content-aware guard; it lives in
/// [`is_replaceable_shape_fill_tag`], and putting it in this shared list
/// instead would quietly disarm the background op's only protection.
/// `a:blipFill`/`a:pattFill`/`a:grpFill` are absent from both, because
/// no primitive can replace them at all.
fn is_replaceable_fill_choice_tag(tag: &str) -> bool {
    matches!(tag, "a:noFill" | "a:solidFill")
}

/// The same question for the two SHAPE-fill ops, which can replace one
/// more thing than the others can.
///
/// **Why this is a second predicate and not a widening of the first.**
/// The narrow list above is shared by `SlideBackgroundSet` and
/// `ShapeLineColorSet`, and those two have no content-aware guard in
/// front of them: `set_slide_background` will happily overwrite an
/// authored `a:gradFill` background, and this detector reporting that as
/// `unexplained` is the ONLY thing that catches it. Widening the shared
/// list silently removed that net — `loss.rs`'s own
/// `detects_an_unsupported_pre_existing_bg_fill_removal_as_unexplained`
/// caught the regression, which is exactly what it is for.
///
/// The two shape-fill ops are different: each checks
/// `crate::lift::fill_choice_is_replaceable` before emitting anything,
/// so a gradient they remove is by construction one whose every part
/// this crate can write. There, a removal IS explained.
fn is_replaceable_shape_fill_tag(tag: &str) -> bool {
    matches!(
        tag,
        "a:noFill" | "a:solidFill" | "a:gradFill" | "a:blipFill"
    )
}
