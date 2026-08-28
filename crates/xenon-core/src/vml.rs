//! Legacy VML (`urn:schemas-microsoft-com:vml`) preview-image lookup for
//! `p:oleObj` graphic frames — SPEC-17 MEDIA-REQ-3's "poster honesty"
//! placeholder's own real-world escape hatch.
//!
//! ECMA-376's `p:oleObj` never embeds a renderable picture itself: its
//! `p:embed`/`p:link` child names only the opaque OLE payload (`r:id` ->
//! `ppt/embeddings/oleObjectN.bin`, a binary blob this engine has no
//! reason to ever decode — SPEC-17's own "framed placeholder, never parse
//! the payload" posture). The picture real PowerPoint actually paints in
//! that frame's place is reached only through the pre-OOXML VML
//! compatibility layer PowerPoint still writes alongside it: a slide's
//! own rels part links a `vmlDrawing` relationship
//! ([`xenon_model::rels::VML_DRAWING_RELATIONSHIP_TYPE`]) to a
//! `ppt/drawings/vmlDrawingN.vml` part, which authors one `<v:shape>`
//! per legacy preview, carrying the `p:oleObj`'s own `@spid`
//! ([`xenon_model::tree::GraphicFrame::ole_spid`]) verbatim — in its
//! `o:spid` attribute when PowerPoint wrote it, and in its plain `id`
//! attribute on older files that carry no `o:spid` at all — wrapping a
//! `<v:imagedata o:relid="…">` child. That `o:relid` resolves through the
//! VML PART's OWN separate `.rels` file (`ppt/drawings/_rels/
//! vmlDrawingN.vml.rels`), never the slide's, landing on the real preview
//! image's media part.
//!
//! Confirmed end-to-end against `Test_Examples/pptx/
//! poi_45541_Footer.pptx` slide1: its `p:oleObj spid="_x0000_s584709"`
//! frame's own preview is unreachable by any other means in this engine
//! today, and PowerPoint's own rendering of this exact file shows the
//! IADB globe emblem `ppt/media/image1.png` this chain resolves to.
//!
//! **Deliberately narrow**: [`vml_preview_relid`], this module's one
//! function, recognizes exactly three things — a `<v:shape>` element's
//! own `o:spid` and `id` attributes, and, when present, its
//! `<v:imagedata o:relid="…">` child's own `o:relid` attribute — nothing else about
//! VML (`v:shapetype`, `v:path`/`v:formulas` geometry, `v:group`
//! nesting, `style` position/size, `fillcolor`/`strokecolor`, …) is
//! parsed or interpreted at all, the identical "recognize, don't decode"
//! scoping `xenon_raster::placeholder`'s own EMF/WMF signature-sniffing
//! already established for a different opaque legacy format.

use xenon_xml::rawtree::{RawKind, RawTree};

/// Bytes after the last `:` in a raw element/attribute name — the same
/// namespace-oblivious local-name convention `xenon_model::rels`'s own
/// `local_name` and `xenon_core::theme`'s own `local_tag` already use for
/// this exact "raw, unvalidated tag/attr name" shape. VML's own real
/// prefixes (`v:`, `o:`, `p:office`-compat, `oa:`) are never resolved
/// against their `xmlns:*` declarations here, matching those two
/// precedents — independently duplicated rather than making either an
/// unrelated module's private helper `pub(crate)` for one more one-line
/// caller.
fn local_name(name: &[u8]) -> &[u8] {
    match name.iter().rposition(|&b| b == b':') {
        Some(colon) => name.get(colon + 1..).unwrap_or(b""),
        None => name,
    }
}

/// The `o:relid` of the `<v:imagedata>` child of the `<v:shape>` element
/// in `tree` (an already-parsed VML part) that `spid` names, when both
/// exist.
///
/// **Two attributes can name that shape, and `o:spid` is the
/// authoritative one.** PowerPoint writes both: `<v:shape
/// id="Object_x0020_2" o:spid="_x0000_s1026">`, where the slide's own
/// `p:oleObj spid="_x0000_s1026"` matches the `o:spid` and the `id` is a
/// display name this lookup must not be misled by. Older writers emit no
/// `o:spid` and put the same `_x0000_s…` token in `id` instead —
/// `Test_Examples/pptx/poi_45541_Footer.pptx`'s own `vmlDrawing1.vml` is
/// exactly that shape. Both spellings are therefore matched, `o:spid`
/// first, as two ordered passes rather than one pass accepting either
/// attribute: a part that authors both spellings across different shapes
/// then resolves to the authoritative one regardless of which shape
/// happens to appear earlier.
///
/// Measured on `Test_Examples/pptx/
/// poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`
/// slide 21, whose `p:oleObj spid="_x0000_s1026"` reached no preview at
/// all while only `id` was consulted, and whose real preview
/// (`ppt/media/image18.emf`, an MSGraph bar chart) PowerPoint paints.
///
/// A flat scan over every node in `tree`, not a recursive document-order
/// walk from the root: [`RawTree`]'s own arena is already a flat,
/// DM-REQ-19-ceiling-bounded `Vec` ([`RawTree::len`]/[`RawTree::node`]),
/// so this needs no assumption about how deep a `<v:shape>` sits (every
/// real fixture this reader is confirmed against authors it as a direct
/// child of the root `<xml>` element, alongside `<v:shapetype>`/
/// `<o:shapelayout>`, but nothing here depends on that) and no
/// recursion of its own (a hostile/deeply-nested VML part cannot
/// overflow a call stack this reader never recurses on — [`RawTree::
/// parse`]'s own node-count ceiling already bounds the scan's length
/// regardless).
///
/// `None` on every "no match" case alike: `spid` names no `<v:shape>` in
/// this part at all (an OLE frame some other authoring tool never gave a
/// legacy preview — the overwhelmingly common non-Office-vintage case),
/// a matching `<v:shape>` has no `<v:imagedata>` child, or that child has
/// no decodable `o:relid` — never a diagnostic of its own (this is a
/// best-effort lookup one layer below anything that collects
/// diagnostics, the same posture `xenon_core::theme`'s own raw-XML
/// readers already have).
#[must_use]
pub(crate) fn vml_preview_relid(tree: &RawTree, spid: &str) -> Option<String> {
    shape_imagedata_relid(tree, spid, b"spid")
        .or_else(|| shape_imagedata_relid(tree, spid, b"id"))
}

/// [`vml_preview_relid`]'s single pass, over one attribute local name.
///
/// `attr` is a LOCAL name, which is what keeps the two passes disjoint:
/// `b"spid"` matches VML's own `o:spid` and never a plain `id`, and
/// `b"id"` never matches `o:spid` — their local names differ.
fn shape_imagedata_relid(tree: &RawTree, spid: &str, attr: &[u8]) -> Option<String> {
    for i in 0..tree.len() {
        let RawKind::Element {
            name,
            attrs,
            children,
            ..
        } = &tree.node(i).kind
        else {
            continue;
        };
        if local_name(name) != b"shape" {
            continue;
        }
        let id_matches = attrs
            .iter()
            .any(|a| local_name(&a.name) == attr && a.value_raw == spid.as_bytes());
        if !id_matches {
            continue;
        }
        for &child in children {
            let RawKind::Element {
                name: child_name,
                attrs: child_attrs,
                ..
            } = &tree.node(child).kind
            else {
                continue;
            };
            if local_name(child_name) != b"imagedata" {
                continue;
            }
            let relid = child_attrs
                .iter()
                .find(|a| local_name(&a.name) == b"relid")
                .and_then(|a| String::from_utf8(a.value_raw.clone()).ok());
            if relid.is_some() {
                return relid;
            }
        }
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_xml::guard::XmlLimits;

    /// A trimmed but real shape (byte-for-byte the one real fixture,
    /// `Test_Examples/pptx/poi_45541_Footer.pptx`'s own `ppt/drawings/
    /// vmlDrawing1.vml`, authors for its own `_x0000_s584709` OLE
    /// preview) plus its own `v:shapetype` sibling — proving the reader
    /// skips the shapetype (same local name family, different actual tag)
    /// rather than misreading it.
    // `##`-delimited: the content itself authors a `"#` sequence
    // (`type="#_x0000_t75"`, a real VML fragment-URI attribute value)
    // that would otherwise prematurely close a single-`#`-delimited raw
    // string.
    const REAL_VML: &[u8] = br##"<xml xmlns:v="urn:schemas-microsoft-com:vml"
 xmlns:o="urn:schemas-microsoft-com:office:office"
 xmlns:p="urn:schemas-microsoft-com:office:powerpoint">
 <o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="571"/></o:shapelayout>
 <v:shapetype id="_x0000_t75" coordsize="21600,21600" o:spt="75"/>
 <v:shape id="_x0000_s584709" type="#_x0000_t75" style='position:absolute;
  left:318pt;top:294pt;width:84pt;height:102pt' fillcolor="yellow [1]">
  <v:imagedata o:relid="rId1" o:title=""/>
  <v:shadow color="black [2]"/>
 </v:shape>
</xml>"##;

    fn parse(bytes: &[u8]) -> RawTree {
        RawTree::parse(bytes, &XmlLimits::default()).expect("well-formed fixture")
    }

    #[test]
    fn vml_preview_relid_finds_the_matching_shapes_own_imagedata_relid() {
        let tree = parse(REAL_VML);
        assert_eq!(
            vml_preview_relid(&tree, "_x0000_s584709"),
            Some("rId1".to_string()),
            "must read the exact o:relid of the <v:imagedata> nested inside \
             the <v:shape> whose own id matches the requested spid"
        );
    }

    /// The other real spelling, byte-for-byte `Test_Examples/pptx/
    /// poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`'s
    /// own `ppt/drawings/vmlDrawing1.vml`: the shape `p:oleObj
    /// spid="_x0000_s1026"` names carries that token in `o:spid`, and its
    /// `id` is the unrelated display name `Object_x0020_2`.
    const OSPID_VML: &[u8] = br##"<xml xmlns:v="urn:schemas-microsoft-com:vml"
 xmlns:o="urn:schemas-microsoft-com:office:office">
 <v:shapetype id="_x0000_t75" coordsize="21600,21600" o:spt="75"/>
 <v:shape id="Object_x0020_2" o:spid="_x0000_s1026" type="#_x0000_t75"
  style='position:absolute;left:45pt;top:129.375pt' stroked="t">
  <v:imagedata o:relid="rId1" o:title=""/>
 </v:shape>
</xml>"##;

    #[test]
    fn vml_preview_relid_matches_the_shapes_o_spid_not_only_its_id() {
        let tree = parse(OSPID_VML);
        assert_eq!(
            vml_preview_relid(&tree, "_x0000_s1026"),
            Some("rId1".to_string()),
            "PowerPoint puts the p:oleObj@spid in o:spid and an unrelated \
             display name in id; matching only id misses every such preview"
        );
    }

    #[test]
    fn vml_preview_relid_prefers_o_spid_over_a_different_shapes_id() {
        // Two shapes: the FIRST in document order carries the requested
        // token as a plain `id`, the second as the authoritative
        // `o:spid`. A single pass accepting either attribute would return
        // the first shape's `rId9`; the ordered passes return `rId1`.
        let bytes = br##"<xml xmlns:v="urn:schemas-microsoft-com:vml"
 xmlns:o="urn:schemas-microsoft-com:office:office">
 <v:shape id="_x0000_s1026"><v:imagedata o:relid="rId9"/></v:shape>
 <v:shape id="Object_x0020_2" o:spid="_x0000_s1026">
  <v:imagedata o:relid="rId1"/>
 </v:shape>
</xml>"##;
        let tree = parse(bytes);
        assert_eq!(
            vml_preview_relid(&tree, "_x0000_s1026"),
            Some("rId1".to_string()),
            "o:spid is the attribute p:oleObj@spid actually refers to, so it \
             must win over another shape's like-valued id"
        );
    }

    #[test]
    fn vml_preview_relid_is_none_for_an_unmatched_spid() {
        let tree = parse(REAL_VML);
        assert_eq!(
            vml_preview_relid(&tree, "_x0000_s999999"),
            None,
            "a spid this VML part authors no <v:shape> for must resolve to \
             None, never a fabricated or mismatched relid"
        );
    }

    #[test]
    fn vml_preview_relid_is_none_for_a_shape_with_no_imagedata_child() {
        let bytes = br#"<xml xmlns:v="urn:schemas-microsoft-com:vml">
 <v:shape id="_x0000_s1" style="position:absolute"><v:fill/></v:shape>
</xml>"#;
        let tree = parse(bytes);
        assert_eq!(
            vml_preview_relid(&tree, "_x0000_s1"),
            None,
            "a real <v:shape> match with no <v:imagedata> child at all must \
             resolve to None, never panic"
        );
    }

    #[test]
    fn vml_preview_relid_is_none_on_malformed_bytes() {
        // Guard-rejected/unparseable bytes never reach this function in
        // production (its own caller already holds a `&RawTree` from
        // `Part::xml`'s own `Result`), but this reader's own contract is
        // "never panic on any RawTree its caller hands it" -- proven here
        // against the one RawTree a malformed-but-guard-accepted input
        // could still produce: an empty root with no matching shape at
        // all, the same shape a real "no vmlDrawing content" part would
        // parse to.
        let tree = parse(b"<xml/>");
        assert_eq!(vml_preview_relid(&tree, "_x0000_s1"), None);
    }
}
