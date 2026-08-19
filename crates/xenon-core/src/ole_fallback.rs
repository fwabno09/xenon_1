//! `p:graphicFrame`'s own `mc:AlternateContent/mc:Fallback/p:oleObj/
//! p:pic/a:blip@r:embed` preview image — [`crate::vml`]'s own sibling
//! mechanism for the exact same "an OLE frame's real preview picture
//! lives somewhere other than `p:oleObj` itself" problem, reached
//! through a different, newer path: real PowerPoint 2010+ wraps a
//! `p:oleObj` authored with `mc:AlternateContent` when the *Choice*
//! branch (`Requires="v"`, a `spid`-only `p:oleObj` meant to be resolved
//! through the legacy VML chain [`crate::vml`] already reads) has a
//! *Fallback* branch that instead embeds the preview directly as an
//! ordinary `p:pic`/`a:blip@r:embed` — no VML part, no `spid` matching,
//! resolved straight against the **slide's own** rels file.
//!
//! **Real fixture motivation**: `Test_Examples/pptx/poi_bug54570.pptx`
//! slide1's own `p:graphicFrame` (an embedded `Excel.Sheet.12`
//! worksheet) authors exactly this shape — `mc:Choice`'s own `p:oleObj
//! spid="_x0000_s1026"`, `mc:Fallback`'s own `p:oleObj/p:pic/a:blip
//! r:embed="rId4"` pointing at `ppt/media/image1.emf`. Before this
//! module, **neither** existing preview path reached that EMF at all:
//! [`xenon_model::lift::lift_part`]'s own `mine_ole_spid` only looks for
//! `p:oleObj` as a *direct* child of `a:graphicData` (its own doc
//! comment: `a:graphic/a:graphicData/p:oleObj@spid`), never descending
//! into an intervening `mc:AlternateContent/mc:Choice` — so
//! `GraphicFrame::ole_spid` comes back `None` for this exact shape, and
//! [`crate::image::resolve_slide_ole_preview_images`]'s own VML chain,
//! gated on that same `ole_spid`, finds nothing either. This module
//! closes that gap the same "read-only, render-support-only, raw-XML"
//! way [`crate::vml::vml_preview_relid`] closes its own — it does not
//! touch [`xenon_model::lift`] or `GraphicFrame::ole_spid` at all (a
//! smaller blast radius than teaching `mine_ole_spid` to see through
//! `mc:AlternateContent`, and correct regardless of whether a real
//! `spid` match would have succeeded anyway: this is the officially
//! sanctioned Markup-Compatibility fallback, not a heuristic).
//!
//! **Deliberately narrow, same posture as [`crate::vml`]**: only
//! `p:graphicFrame/p:nvGraphicFramePr/p:cNvPr@id` (for the
//! [`xenon_model::object_id::ObjectId::derive_shape`] key) and, anywhere
//! in that same frame's own subtree, a `blip` element inside a
//! `Fallback` element with a decodable `embed` attribute — recognized by
//! local name only, the same namespace-oblivious convention
//! [`crate::vml::vml_preview_relid`]'s own doc comment already
//! establishes. Every other real shape of this XML (`mc:Choice`'s own
//! content, the fallback `p:pic`'s own `a:srcRect`/transform/…) is
//! ignored — this is a byte lookup, not a second lift.

use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_raster::backend::ImageCrop;
use xenon_xml::rawtree::{RawAttr, RawKind, RawTree};

use crate::image::resolve_embed_bytes;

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

fn find_direct_child(tree: &RawTree, parent: usize, local: &[u8]) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(parent).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_name(name) == local)
    })
}

/// `p:graphicFrame/p:nvGraphicFramePr/p:cNvPr@id` — the exact fixed-depth
/// path ECMA-376's own `CT_GraphicalObjectFrame` schema guarantees
/// (`nvGraphicFramePr` is always the frame's first child; `cNvPr` is
/// always `nvGraphicFramePr`'s first child), read by direct-child lookup
/// rather than a subtree scan specifically so this never risks matching
/// some *other* `cNvPr` nested deeper in the frame (the fallback
/// picture's own `p:pic/p:nvPicPr/p:cNvPr`, a real sibling element this
/// exact frame shape also contains — a broad scan would need to
/// disambiguate the two; a fixed-depth lookup never has to).
fn frame_cnvpr_id(tree: &RawTree, frame_idx: usize) -> Option<u32> {
    let nv = find_direct_child(tree, frame_idx, b"nvGraphicFramePr")?;
    let cnvpr = find_direct_child(tree, nv, b"cNvPr")?;
    let RawKind::Element { attrs, .. } = &tree.node(cnvpr).kind else {
        return None;
    };
    let id_bytes = attr_value(attrs, b"id")?;
    std::str::from_utf8(id_bytes).ok()?.parse().ok()
}

/// The first `blip@embed` found anywhere in `frame_idx`'s own subtree
/// that is itself nested inside a `Fallback` element — a bounded,
/// explicit-stack depth-first walk (never real recursion, the same "a
/// hostile/deep part can never overflow a call stack this reader never
/// recurses on" posture [`crate::vml::vml_preview_relid`]'s own doc
/// comment states, and for the identical reason: [`RawTree::parse`]'s
/// own node-count ceiling already bounds this walk's total length
/// regardless of nesting depth).
fn fallback_blip_rid(tree: &RawTree, frame_idx: usize) -> Option<String> {
    let mut stack = vec![(frame_idx, false)];
    while let Some((idx, in_fallback)) = stack.pop() {
        let RawKind::Element {
            name,
            attrs,
            children,
            ..
        } = &tree.node(idx).kind
        else {
            continue;
        };
        let local = local_name(name);
        let now_in_fallback = in_fallback || local == b"Fallback";
        if now_in_fallback && local == b"blip" {
            if let Some(rid) = attr_value(attrs, b"embed") {
                if let Ok(s) = std::str::from_utf8(rid) {
                    return Some(s.to_string());
                }
            }
        }
        for &c in children {
            stack.push((c, now_in_fallback));
        }
    }
    None
}

/// Every `p:graphicFrame` in `slide_tree` whose own subtree authors an
/// `mc:Fallback/p:oleObj/p:pic/a:blip@r:embed`, resolved through the
/// **slide's own** rel graph (never a `vmlDrawing` part's — this
/// fallback picture is a plain, ordinary `p:pic` living directly inside
/// the slide part itself, resolved exactly the way any other slide-level
/// `a:blip@r:embed` is). Returned in the same `(ObjectId, Vec<u8>,
/// ImageCrop)` shape [`crate::image::resolve_slide_ole_preview_images`]
/// already returns its own VML-chain previews in, `ImageCrop::NONE`
/// always (this fallback `p:pic` authors no `a:srcRect` of its own in
/// any real fixture this reader targets) — a caller `extend`s this
/// straight into that same `images` list.
///
/// A frame this reader finds a `Fallback` blip for, but whose `r:embed`
/// doesn't resolve to a real present media part, or whose own `cNvPr@id`
/// isn't decodable, contributes no entry — never a fabricated one
/// (REL-REQ-5), same posture every other resolver in [`crate::image`]
/// already has.
#[must_use]
pub(crate) fn resolve_slide_ole_fallback_images(
    slide_tree: &RawTree,
    part_name: &str,
    package: &Package,
) -> Vec<(ObjectId, Vec<u8>, ImageCrop)> {
    let mut out = Vec::new();
    for i in 0..slide_tree.len() {
        let RawKind::Element { name, .. } = &slide_tree.node(i).kind else {
            continue;
        };
        if local_name(name) != b"graphicFrame" {
            continue;
        }
        let Some(cnvpr_id) = frame_cnvpr_id(slide_tree, i) else {
            continue;
        };
        let Some(rid) = fallback_blip_rid(slide_tree, i) else {
            continue;
        };
        if let Some(bytes) = resolve_embed_bytes(package, part_name, &rid) {
            let id = ObjectId::derive_shape(part_name, cnvpr_id);
            out.push((id, bytes, ImageCrop::NONE));
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_xml::guard::XmlLimits;

    fn parse(bytes: &[u8]) -> RawTree {
        RawTree::parse(bytes, &XmlLimits::default()).expect("well-formed fixture")
    }

    /// A trimmed but real-shaped `p:graphicFrame`, byte-for-byte the
    /// same overall structure `poi_bug54570.pptx` slide1 authors: an
    /// `mc:Choice` branch (ignored) and an `mc:Fallback` branch with a
    /// real `p:oleObj/p:pic/a:blip r:embed`.
    const REAL_FRAME: &[u8] = br#"<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Object 3"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/presentationml/2006/ole"><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:v="urn:schemas-microsoft-com:vml" Requires="v"><p:oleObj spid="_x0000_s1026" r:id="rId3"/></mc:Choice><mc:Fallback><p:oleObj r:id="rId3"><p:pic><p:nvPicPr><p:cNvPr id="0" name=""/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId4"/></p:blipFill><p:spPr/></p:pic></p:oleObj></mc:Fallback></mc:AlternateContent></a:graphicData></a:graphic></p:graphicFrame></p:spTree></p:cSld></p:sld>"#;

    #[test]
    fn frame_cnvpr_id_reads_the_outer_frames_own_id_not_the_inner_pictures() {
        let tree = parse(REAL_FRAME);
        // Find the graphicFrame node directly for this focused test.
        let frame_idx = (0..tree.len())
            .find(|&i| matches!(&tree.node(i).kind, RawKind::Element{name,..} if local_name(name) == b"graphicFrame"))
            .unwrap();
        assert_eq!(frame_cnvpr_id(&tree, frame_idx), Some(4));
    }

    #[test]
    fn fallback_blip_rid_finds_the_fallback_branchs_own_embed_id() {
        let tree = parse(REAL_FRAME);
        let frame_idx = (0..tree.len())
            .find(|&i| matches!(&tree.node(i).kind, RawKind::Element{name,..} if local_name(name) == b"graphicFrame"))
            .unwrap();
        assert_eq!(fallback_blip_rid(&tree, frame_idx), Some("rId4".to_string()));
    }
}
