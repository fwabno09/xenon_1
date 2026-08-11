//! Per-shape image-bytes resolution (SPEC-17 MEDIA-REQ-1's raster-image
//! row, promoted from "not decoded" to "decoded" for PNG, then JPEG,
//! across two rounds — `docs/decisions/media-intake-001-png-raster-decode.md`
//! and `docs/decisions/media-intake-002-jpeg-raster-decode.md`): for
//! every `p:pic` shape, resolve its own `a:blip@r:embed` relationship id
//! to the target media part's raw, **still-encoded** bytes. Decode/paint
//! is entirely `xenon-raster`'s own job (`xenon_raster::image::
//! decode_png` tried first, `xenon_raster::image::decode_jpeg` as
//! fallback on PNG failure, both called at paint time inside
//! `xenon_raster::render`'s own images-aware entry point) — the same
//! "resolve bytes here, decode/paint at the raster layer" split
//! `xenon_core::text`/`xenon_layout::shape` already establish for glyph
//! outlines (a shaped run's own EMU-space advances are resolved in
//! `xenon-core`; the actual font-outline-to-path extraction happens in
//! `xenon-raster::glyph`, called from `xenon-raster::render`).
//!
//! **Deliberately narrow first slice**: only `p:pic` shapes with a
//! resolvable (internal, navigable) `a:blip@r:embed` are resolved —
//! `a:blip@r:link` (externally-linked media) is never fetched
//! (MEDIA-REQ-6, [`xenon_model::tree::Picture::image_link`]'s own doc
//! comment), and no image *format* is validated or dispatched on here
//! at all: every `p:pic`'s raw bytes are resolved identically regardless
//! of whether the target is actually a PNG, a JPEG, or something else —
//! the raster layer now attempts PNG then JPEG, still failing closed on
//! anything neither format recognizes (see that module's own doc
//! comment).

use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
#[cfg(test)]
use xenon_model::tree::SrcRect;
use xenon_model::tree::{Picture, ShapeNode, ShapeTree};

/// Resolve every `p:pic` shape's own raw (still-encoded) image bytes,
/// recursing into groups (same convention as
/// [`crate::shape_kind::slide_unpaintable_ids`]). A shape with no
/// `image_rel`, an unresolvable/dangling/external-mode rel, or a target
/// part that isn't actually present in the package contributes no
/// entry — never fabricated placeholder bytes.
#[must_use]
pub fn resolve_slide_images(
    tree: &ShapeTree,
    package: &Package,
    part_name: &str,
) -> Vec<(ObjectId, Vec<u8>)> {
    let mut out = Vec::new();
    collect_images(&tree.shapes, package, part_name, &mut out);
    out
}

fn collect_images(
    nodes: &[ShapeNode],
    package: &Package,
    part_name: &str,
    out: &mut Vec<(ObjectId, Vec<u8>)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Picture(pic) => {
                if let Some(bytes) = resolve_picture_bytes(pic, package, part_name) {
                    out.push((pic.id, bytes));
                }
            }
            ShapeNode::Group(g) => collect_images(&g.children, package, part_name, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// `pic`'s own `a:blip@r:embed` -> the target media part's raw bytes,
/// via the same `(source part, rel id)` rel-graph lookup
/// `xenon-model`'s own IO-A1 navigation already provides
/// ([`Package::rel_graph`]'s `edge`/`navigable_target`) — `None` on no
/// `image_rel` at all, a dangling/self-loop/external-mode edge
/// (`navigable_target` itself already excludes those), or a resolved
/// target part name the package doesn't actually contain.
fn resolve_picture_bytes(pic: &Picture, package: &Package, part_name: &str) -> Option<Vec<u8>> {
    let rid = pic.image_rel.as_deref()?;
    let target = package
        .rel_graph()
        .edge(part_name, rid)?
        .navigable_target()?;
    let media_part = package.part(target)?;
    Some(media_part.bytes().to_vec())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_model::tree::{ChildRef, GroupShape, SpPr};
    use xenon_xml::emit::UnknownBag;

    fn at() -> ChildRef {
        ChildRef {
            ordinal: 0,
            node: 0,
        }
    }

    fn picture_node(id_key: &str, image_rel: Option<&str>) -> ShapeNode {
        ShapeNode::Picture(Picture {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            image_rel: image_rel.map(str::to_string),
            image_link: None,
            src_rect: SrcRect::default(),
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }),
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    /// Deterministic stored-only single-disk ZIP -- copied verbatim from
    /// `xenon-model/tests/package_read.rs`'s own `build_zip` (the
    /// established, already-proven pattern every OPC-building test in
    /// this workspace uses; there is no shared `tests/common` module to
    /// import it from, since integration test files are separate
    /// crates -- Rust's own limitation, not a decision to duplicate).
    fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in members {
            let lho = u32::try_from(out.len()).expect("small archive");
            let size = u32::try_from(data.len()).expect("small member");
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Stored
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0x0021u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0x0021u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&lho.to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let cd_offset = u32::try_from(out.len()).expect("small archive");
        let cd_size = u32::try_from(cd.len()).expect("small archive");
        out.extend_from_slice(&cd);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    /// A real, minimal, in-memory `.pptx`-shaped OPC package (the exact
    /// three parts `package_read.rs`'s own `tiny_pkg` documents as "the
    /// smallest package the fatal gates accept", plus a slide part, the
    /// slide's own rels part linking `rId1` to a media part, and the
    /// media part itself) — opened through the real
    /// `xenon_opc`/`xenon_model` machinery this crate's own `render.rs`
    /// already opens real decks with, not a hand-rolled in-memory
    /// `ShapeTree`-only fixture (this module's own job is resolving
    /// *real rel-graph edges*, which needs a real openable package to
    /// exercise honestly).
    fn package_with_one_image(media_bytes: &[u8]) -> (Package, &'static str) {
        let slide_rels: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/>
</Relationships>"#;
        let members: Vec<(&str, &[u8])> = vec![
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", b"<x/>"),
            ("ppt/slides/slide1.xml", b"<x/>"),
            ("ppt/slides/_rels/slide1.xml.rels", slide_rels),
            ("ppt/media/image1.png", media_bytes),
        ];
        let bytes = build_zip(&members);
        let package = Package::open(
            &bytes,
            &xenon_opc::container::OpcLimits::default(),
            &xenon_xml::guard::XmlLimits::default(),
        )
        .expect("a minimal, well-formed package must open");
        (package, "/ppt/slides/slide1.xml")
    }

    #[test]
    fn resolve_slide_images_finds_the_rel_linked_media_parts_raw_bytes() {
        let media_bytes = b"not really a png, just raw bytes to round-trip".to_vec();
        let (package, part_name) = package_with_one_image(&media_bytes);
        let tree = ShapeTree {
            shapes: vec![picture_node("a#1", Some("rId1"))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let images = resolve_slide_images(&tree, &package, part_name);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0, ObjectId::from_key("a#1"));
        assert_eq!(
            images[0].1, media_bytes,
            "the resolved bytes must be the media part's own raw content, \
             byte-for-byte, not re-encoded or otherwise altered"
        );
    }

    #[test]
    fn resolve_slide_images_skips_a_picture_with_no_image_rel() {
        let (package, part_name) = package_with_one_image(b"unused");
        let tree = ShapeTree {
            shapes: vec![picture_node("a#1", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert!(resolve_slide_images(&tree, &package, part_name).is_empty());
    }

    #[test]
    fn resolve_slide_images_skips_a_dangling_rel_id() {
        let (package, part_name) = package_with_one_image(b"unused");
        let tree = ShapeTree {
            shapes: vec![picture_node("a#1", Some("rIdDoesNotExist"))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert!(
            resolve_slide_images(&tree, &package, part_name).is_empty(),
            "a rel id with no matching edge must be skipped, not panic or \
             fabricate bytes"
        );
    }

    #[test]
    fn resolve_slide_images_descends_into_groups() {
        let media_bytes = b"grouped picture bytes".to_vec();
        let (package, part_name) = package_with_one_image(&media_bytes);
        let group = ShapeNode::Group(GroupShape {
            id: ObjectId::from_key("g#1"),
            cnvpr_id: 1,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![picture_node("a#1", Some("rId1"))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        });
        let tree = ShapeTree {
            shapes: vec![group],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let images = resolve_slide_images(&tree, &package, part_name);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0, ObjectId::from_key("a#1"));
        assert_eq!(images[0].1, media_bytes);
    }
}
