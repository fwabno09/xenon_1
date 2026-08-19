//! `p:cSld/p:controls` (`CT_ControlList`, ECMA-376 §19.3.1.31) — ActiveX
//! form controls, entirely unmodeled before this module
//! ([`xenon_model::lift::LiftedPart::csld_unknown`]'s own doc comment
//! names `p:controls` explicitly as one of the children that stays in
//! that bag). `p:controls` is `p:cSld`'s own third child, a **sibling**
//! of `p:spTree`, never a descendant of it — a slide whose only visible
//! content is ActiveX controls (real fixture:
//! `Test_Examples/pptx/lo_sd_activex_picture.pptx` slide1, whose own
//! `p:spTree` contains *no shapes at all*, `p:nvGrpSpPr`/`p:grpSpPr`
//! only) therefore renders **completely blank** without reading this
//! element at all — not merely with an unsupported-control placeholder,
//! nothing whatsoever, since [`xenon_model::tree::ShapeTree::shapes`]
//! (the only thing [`xenon_layout::scene::resolve_scene_with_chain`]
//! ever walks) has nothing in it either.
//!
//! **The fallback picture, not the VML shape, is this module's own
//! source** — per ECMA's `CT_Control`, each real control is authored as
//! `mc:AlternateContent { mc:Choice[Requires="v"]: <p:control spid="…"
//! r:id="…"/>, mc:Fallback: <p:control …><p:pic>…</p:pic></p:control> }`.
//! The *Choice* branch is VML-only (a bare `spid`, meaningless without a
//! `vmlDrawing` part this module never reads); the *Fallback* branch
//! embeds an ordinary, already fully-positioned `p:pic` — real fixture
//! confirmation (`lo_sd_control_background_color.pptx`,
//! `lo_sd_activex_picture.pptx`, `lo_sd_activex_fontproperties.pptx`,
//! all three): every real control's own fallback `p:pic` carries a
//! direct `a:blip@r:embed` pointing at a real WMF preview LibreOffice
//! itself rendered (a checkbox's own gray background + its authored
//! caption text, a command button's own icon, …) — exactly the picture
//! real PowerPoint shows for a non-VML-capable consumer, and, since
//! `xenon_raster::metafile` now actually rasterizes WMF content, no
//! longer a placeholder hatch either. This module never reads the
//! `mc:Choice` branch, the `ax:ocx` properties part the control's own
//! `r:id` (on `<p:control>` itself, one level up from the fallback
//! picture) points at, or the compiled `.ocx`/`.bin` binary at all — the
//! task's own explicit "do NOT attempt to parse/execute the compiled OCX"
//! boundary, satisfied by simply never reading that relationship.
//!
//! **Recognition, precisely**: any element locally named `control`
//! (namespace-oblivious, [`crate::vml::vml_preview_relid`]'s own
//! established convention) that has a direct `pic` child. A bare
//! `mc:Choice`-only `<p:control spid="…" r:id="…"/>` (no fallback
//! picture at all — the schema does allow a control author no fallback,
//! though no real fixture in this corpus does that) has no `pic` child
//! and is silently skipped, never fabricating a picture for a control
//! this reader has no visual source for at all.

use xenon_model::object_id::ObjectId;
use xenon_xml::rawtree::{RawAttr, RawKind, RawTree};

fn local_name(name: &[u8]) -> &[u8] {
    match name.iter().rposition(|&b| b == b':') {
        Some(colon) => name.get(colon + 1..).unwrap_or(b""),
        None => name,
    }
}

fn attr_value<'a>(attrs: &'a [RawAttr], local: &[u8]) -> Option<&'a [u8]> {
    attrs
        .iter()
        .find(|a| local_name(&a.name) == local)
        .map(|a| a.value_raw.as_slice())
}

fn attr_decoded(attrs: &[RawAttr], local: &[u8]) -> Option<String> {
    attr_value(attrs, local)
        .and_then(|v| std::str::from_utf8(v).ok())
        .map(str::to_string)
}

fn find_direct_child(tree: &RawTree, parent: usize, local: &[u8]) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(parent).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_name(name) == local)
    })
}

fn attr_i64(attrs: &[RawAttr], local: &[u8]) -> Option<i64> {
    attr_decoded(attrs, local)?.parse().ok()
}

/// One `p:control`'s own fallback `p:pic`, mined down to exactly what
/// painting it needs — the same narrow field set
/// [`xenon_model::tree::Picture`] carries, reproduced by hand here since
/// this reader deliberately stays outside [`xenon_model::lift`] (this
/// module's own doc comment: smaller blast radius, no interaction with
/// the writer's clean/dirty part-granularity round-trip machinery for
/// content this project has no editing story for at all yet).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ActiveXControlPicture {
    pub id: ObjectId,
    /// `a:off`, EMU.
    pub off: (i64, i64),
    /// `a:ext`, EMU.
    pub ext: (i64, i64),
    /// `a:blip@r:embed`, when present and decodable.
    pub image_rel: Option<String>,
}

/// Every ActiveX control on this slide with a usable fallback picture —
/// see this module's own doc comment for the full recognition + scope
/// account. A control whose fallback `p:pic` has no decodable `a:xfrm`
/// (`a:off`+`a:ext` both required — a picture with no resolved position/
/// size cannot be painted at all, the same requirement
/// [`xenon_model::lift`]'s own `p:pic` lift has) is skipped; one with an
/// `a:xfrm` but no `a:blip@r:embed` still contributes an entry with
/// `image_rel: None` (positioned but un-imaged — the caller's own
/// `images` resolution step naturally contributes nothing paintable for
/// it, the same "no image_rel = no images entry" contract
/// [`crate::image::resolve_slide_images`] already has for an ordinary
/// `p:pic`).
#[must_use]
pub(crate) fn slide_activex_control_pictures(part_name: &str, slide_tree: &RawTree) -> Vec<ActiveXControlPicture> {
    let mut out = Vec::new();
    for i in 0..slide_tree.len() {
        let RawKind::Element { name, .. } = &slide_tree.node(i).kind else {
            continue;
        };
        if local_name(name) != b"control" {
            continue;
        }
        let Some(pic) = find_direct_child(slide_tree, i, b"pic") else {
            continue; // mc:Choice-only control, no fallback picture -- see module doc comment.
        };
        let Some(nv) = find_direct_child(slide_tree, pic, b"nvPicPr") else {
            continue;
        };
        let Some(cnvpr) = find_direct_child(slide_tree, nv, b"cNvPr") else {
            continue;
        };
        let RawKind::Element { attrs: cnvpr_attrs, .. } = &slide_tree.node(cnvpr).kind else {
            continue;
        };
        let Some(cnvpr_id) = attr_decoded(cnvpr_attrs, b"id").and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let Some(sp_pr) = find_direct_child(slide_tree, pic, b"spPr") else {
            continue;
        };
        let Some(xfrm) = find_direct_child(slide_tree, sp_pr, b"xfrm") else {
            continue;
        };
        let Some((off, ext)) = read_off_ext(slide_tree, xfrm) else {
            continue;
        };
        let image_rel = find_direct_child(slide_tree, pic, b"blipFill")
            .and_then(|bf| find_direct_child(slide_tree, bf, b"blip"))
            .and_then(|blip| {
                let RawKind::Element { attrs, .. } = &slide_tree.node(blip).kind else {
                    return None;
                };
                attr_decoded(attrs, b"embed")
            });
        out.push(ActiveXControlPicture {
            id: ObjectId::derive_shape(part_name, cnvpr_id),
            off,
            ext,
            image_rel,
        });
    }
    out
}

fn read_off_ext(tree: &RawTree, xfrm: usize) -> Option<((i64, i64), (i64, i64))> {
    let off_idx = find_direct_child(tree, xfrm, b"off")?;
    let ext_idx = find_direct_child(tree, xfrm, b"ext")?;
    let RawKind::Element { attrs: off_attrs, .. } = &tree.node(off_idx).kind else {
        return None;
    };
    let off = (attr_i64(off_attrs, b"x")?, attr_i64(off_attrs, b"y")?);
    let RawKind::Element { attrs: ext_attrs, .. } = &tree.node(ext_idx).kind else {
        return None;
    };
    let ext = (attr_i64(ext_attrs, b"cx")?, attr_i64(ext_attrs, b"cy")?);
    Some((off, ext))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_xml::guard::XmlLimits;

    fn parse(bytes: &[u8]) -> RawTree {
        RawTree::parse(bytes, &XmlLimits::default()).expect("well-formed fixture")
    }

    /// A trimmed but real-shaped single control, byte-for-byte the same
    /// overall structure `lo_sd_control_background_color.pptx` slide1
    /// authors for its own `CheckBox1`.
    const REAL_CONTROLS: &[u8] = br#"<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree><p:controls><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:v="urn:schemas-microsoft-com:vml" Requires="v"><p:control spid="1137" name="CheckBox1" r:id="rId2" imgW="1933560" imgH="514440"/></mc:Choice><mc:Fallback><p:control name="CheckBox1" r:id="rId2" imgW="1933560" imgH="514440"><p:pic><p:nvPicPr><p:cNvPr id="4" name="CheckBox1"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId29"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="1033464" y="1192213"/><a:ext cx="1935024" cy="517317"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic></p:control></mc:Fallback></mc:AlternateContent></p:controls></p:cSld></p:sld>"#;

    #[test]
    fn slide_activex_control_pictures_finds_the_fallback_pictures_own_position_and_blip() {
        let tree = parse(REAL_CONTROLS);
        let pics = slide_activex_control_pictures("ppt/slides/slide1.xml", &tree);
        assert_eq!(pics.len(), 1);
        let p = &pics[0];
        assert_eq!(p.off, (1_033_464, 1_192_213));
        assert_eq!(p.ext, (1_935_024, 517_317));
        assert_eq!(p.image_rel.as_deref(), Some("rId29"));
        assert_eq!(p.id, ObjectId::derive_shape("ppt/slides/slide1.xml", 4));
    }

    #[test]
    fn slide_activex_control_pictures_is_empty_for_a_slide_with_no_controls_at_all() {
        let tree = parse(
            br#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree/></p:cSld></p:sld>"#,
        );
        assert!(slide_activex_control_pictures("ppt/slides/slide1.xml", &tree).is_empty());
    }

    #[test]
    fn slide_activex_control_pictures_skips_a_choice_only_control_with_no_fallback_picture() {
        let tree = parse(
            br#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree/><p:controls><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:v="urn:schemas-microsoft-com:vml" Requires="v"><p:control spid="1" name="X" r:id="rId2"/></mc:Choice></mc:AlternateContent></p:controls></p:cSld></p:sld>"#,
        );
        assert!(slide_activex_control_pictures("ppt/slides/slide1.xml", &tree).is_empty());
    }
}
