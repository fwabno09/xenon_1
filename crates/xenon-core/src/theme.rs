//! SPEC-04 LR-A1 step 3, **color property category**: theme color scheme
//! (`a:clrScheme`), the master's `p:clrMap`, and per-shape solid-fill
//! color resolution (`p:spPr/a:solidFill/{a:schemeClr,a:srgbClr}`).
//!
//! **Recorded scope note (same posture as [`crate::presentation`]):**
//! none of `a:clrScheme`, `p:clrMap`, or `a:solidFill` are in
//! `xenon-model`'s P0 typed subset — theme parts aren't lifted at all,
//! and a shape's `p:spPr` fill/line properties stay in its `UnknownBag`.
//! This module reads them directly: the theme/clrMap readers walk raw
//! XML (same pattern as [`crate::presentation::slide_size_emu`]); the
//! fill reader scans a shape's already-captured `p:spPr` `UnknownBag`
//! entries for the one whose local element name is `solidFill`, rather
//! than re-parsing the part's XML a second time — the bag already holds
//! that exact byte span verbatim (IO-REQ-25). A future `xenon-model`
//! ticket that properly types these (theme lift, `a:ln`/fill attribute-
//! lift tables) should retire this module's raw-XML half in favor of
//! typed fields; the resolution *logic* (clrMap indirection, scheme
//! lookup) stays useful regardless of where the raw values come from.
//!
//! **Also reads `p:style/a:fillRef`** (the style-matrix reference most
//! real-world shapes actually use, rather than a direct
//! `p:spPr/a:solidFill` — [`shape_style_fill_ref`] +
//! [`fill_style_slot_is_phclr_solid`] + [`resolve_shape_fill_full`]):
//! only the common "plain `phClr` solid fill" style-list-entry shape is
//! resolved; a gradient/pattern entry, or a non-`phClr` color inside the
//! entry, is deliberately left unresolved (recorded as present but
//! unsupported, not silently treated as no-fill).
//!
//! **Deliberately out of scope**: `clrMapOvr` (a slide/layout override of
//! the master's `p:clrMap` — this module always resolves through the
//! master's map); gradient/pattern/picture fills (`a:gradFill`/
//! `a:pattFill`/`a:blipFill` — only `a:solidFill` is read; `a:noFill` and
//! anything else resolve to "no fill", same as absent); `a:lnRef`
//! (line/stroke color — only `a:fillRef` is read); fill *inheritance*
//! through the placeholder chain (a shape with no own fill — direct or
//! style-referenced — resolves to no fill, even if its layout/master
//! placeholder has one).

use xenon_model::package::Package;
use xenon_model::tree::{ShapeNode, ShapeTree};
use xenon_xml::emit::UnknownBag;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

/// One resolved sRGB color, 8 bits per channel (no alpha — `a:solidFill`
/// itself carries no alpha in this slice; `a:alpha`/`a:alphaMod` child
/// modifiers are not read).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
}

/// `a:clrScheme`'s twelve named slots, in ECMA-376 order (`a:dk1`
/// through `a:folHlink`). A slot is `None` when the theme's row for it
/// is missing or unparseable — a malformed theme degrades that slot to
/// unresolvable, not a fabricated color.
const SCHEME_SLOTS: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

/// A theme's resolved color scheme.
#[derive(Debug, Clone, Default)]
pub struct ColorScheme {
    rgb: [Option<Rgb>; 12],
}

impl ColorScheme {
    /// The resolved color for a direct scheme slot name (`"dk1"`,
    /// `"accent3"`, …). `None` for an unknown name or an unparsed slot.
    #[must_use]
    pub fn slot(&self, name: &str) -> Option<Rgb> {
        SCHEME_SLOTS
            .iter()
            .position(|&s| s == name)
            .and_then(|i| self.rgb[i])
    }
}

/// `p:clrMap`'s twelve mapped-name attributes, in ECMA-376 order.
const CLR_MAP_POSITIONS: [&str; 12] = [
    "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

/// The master's `p:clrMap`: mapped-name -> the scheme slot it addresses.
#[derive(Debug, Clone, Default)]
pub struct ClrMap {
    target_slot: [Option<&'static str>; 12],
}

impl ClrMap {
    /// The scheme slot name `position` (`"bg1"`, `"tx2"`, …) maps to.
    #[must_use]
    pub fn resolve(&self, position: &str) -> Option<&'static str> {
        CLR_MAP_POSITIONS
            .iter()
            .position(|&p| p == position)
            .and_then(|i| self.target_slot[i])
    }
}

/// Resolve an `a:schemeClr@val` name (either a mapped name — `bg1`/`tx1`/
/// `bg2`/`tx2` — or a direct scheme slot name) to its color, per
/// [`ClrMap`] then [`ColorScheme`]. `"phClr"` (placeholder color — only
/// meaningful inside a `fmtScheme` style reference, never on a shape's
/// own `p:spPr`) and any other unrecognized name resolve to `None`.
#[must_use]
pub fn resolve_scheme_color_name(
    name: &str,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<Rgb> {
    if CLR_MAP_POSITIONS.contains(&name) {
        return scheme.slot(clr_map.resolve(name)?);
    }
    if SCHEME_SLOTS.contains(&name) {
        return scheme.slot(name);
    }
    None
}

/// Read `a:clrScheme`'s twelve rows from a parsed theme part
/// (`a:theme/a:themeElements/a:clrScheme`). Each row is either
/// `a:srgbClr val="RRGGBB"` (used directly) or `a:sysClr val="…"
/// lastClr="RRGGBB"` (the `lastClr` fallback — this slice has no live
/// system color source, same posture as every other headless-engine
/// reader of `sysClr`).
#[must_use]
pub fn read_color_scheme(theme_tree: &RawTree) -> Option<ColorScheme> {
    let clr_scheme = find_first_by_local_name(theme_tree, theme_tree.root_index(), b"clrScheme")?;
    let mut scheme = ColorScheme::default();
    let RawKind::Element { children, .. } = &theme_tree.node(clr_scheme).kind else {
        return Some(scheme);
    };
    for &child in children {
        let RawKind::Element {
            name,
            children: slot_children,
            ..
        } = &theme_tree.node(child).kind
        else {
            continue;
        };
        let Some(slot_idx) = SCHEME_SLOTS
            .iter()
            .position(|&s| local_tag(name) == s.as_bytes())
        else {
            continue;
        };
        scheme.rgb[slot_idx] = slot_children
            .iter()
            .find_map(|&c| color_element_rgb(theme_tree, c));
    }
    Some(scheme)
}

/// Read `p:clrMap`'s twelve attributes from a parsed slide master part's
/// root (`p:sldMaster@clrMap` is actually a `<p:clrMap .../>` child
/// element per ECMA-376, not attributes on the root — read accordingly).
#[must_use]
pub fn read_clr_map(master_tree: &RawTree) -> Option<ClrMap> {
    let clr_map_node = find_first_by_local_name(master_tree, master_tree.root_index(), b"clrMap")?;
    let RawKind::Element { attrs, .. } = &master_tree.node(clr_map_node).kind else {
        return None;
    };
    let mut map = ClrMap::default();
    for (i, position) in CLR_MAP_POSITIONS.iter().enumerate() {
        let Some(value) = attrs
            .iter()
            .find(|a| a.name.as_slice() == position.as_bytes())
        else {
            continue;
        };
        let Ok(value_str) = std::str::from_utf8(&value.value_raw) else {
            continue;
        };
        map.target_slot[i] = SCHEME_SLOTS.iter().find(|&&s| s == value_str).copied();
    }
    Some(map)
}

/// What a shape's own `p:spPr/a:solidFill` declares, unresolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FillColorRef {
    /// `a:schemeClr@val` — resolve via [`resolve_scheme_color_name`].
    Scheme(String),
    /// `a:srgbClr@val` — already a concrete color.
    Srgb(Rgb),
}

/// Scan a shape's `p:spPr` [`UnknownBag`] for its `a:solidFill` child
/// (if any) and extract the color reference it declares. Only the first
/// `a:schemeClr`/`a:srgbClr` found inside that one child's raw bytes is
/// read (ECMA allows exactly one color child per `a:solidFill`).
#[must_use]
pub fn shape_solid_fill(sp_pr_bag: &UnknownBag) -> Option<FillColorRef> {
    let solid_fill_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"solidFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(solid_fill_bytes).ok()?;
    if let Some(val) = extract_attr_value(text, "schemeClr", "val") {
        return Some(FillColorRef::Scheme(val));
    }
    if let Some(val) = extract_attr_value(text, "srgbClr", "val") {
        return parse_hex_rgb(&val).map(FillColorRef::Srgb);
    }
    None
}

/// Fully resolve a shape's own solid-fill color, if it has one (see
/// [`shape_solid_fill`] and the module docs for what "own" excludes).
#[must_use]
pub fn resolve_shape_fill(
    sp_pr_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<Rgb> {
    match shape_solid_fill(sp_pr_bag)? {
        FillColorRef::Srgb(rgb) => Some(rgb),
        FillColorRef::Scheme(name) => resolve_scheme_color_name(&name, clr_map, scheme),
    }
}

/// A shape's `p:style/a:fillRef`: the style-matrix index it points at
/// (0 = "no fill", per the matrix convention — App K/SPEC-04's style-
/// reference recipe) plus the color reference declared as its own child
/// (the value that substitutes for `phClr` in the theme's list entry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleFillRef {
    /// `a:fillRef@idx`.
    pub idx: u32,
    /// The color `a:fillRef`'s own `a:schemeClr`/`a:srgbClr` child names.
    pub color: FillColorRef,
}

/// Scan a shape's *own* [`UnknownBag`] (`p:sp`'s children, not
/// `p:spPr`'s — `p:style` is `p:spPr`'s sibling, not its child) for
/// `p:style/a:fillRef` and extract its index + color reference.
#[must_use]
pub fn shape_style_fill_ref(shape_bag: &UnknownBag) -> Option<StyleFillRef> {
    let style_bytes = shape_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"style".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(style_bytes).ok()?;
    let fill_ref_start = find_tag_start(text, "fillRef")?;
    let idx: u32 = extract_own_attr(text, fill_ref_start, "idx").and_then(|s| s.parse().ok())?;
    let fill_ref_end = find_tag_close(text, fill_ref_start, "fillRef")?;
    let fill_ref_text = &text[fill_ref_start..fill_ref_end];
    let color = if let Some(val) = extract_attr_value(fill_ref_text, "schemeClr", "val") {
        FillColorRef::Scheme(val)
    } else {
        let val = extract_attr_value(fill_ref_text, "srgbClr", "val")?;
        FillColorRef::Srgb(parse_hex_rgb(&val)?)
    };
    Some(StyleFillRef { idx, color })
}

/// Is `a:fmtScheme/a:fillStyleLst`'s `idx`-th entry (1-based, ECMA's
/// convention — `idx == 0` always means "no fill" and is never looked
/// up here) a plain solid fill whose color is `a:schemeClr val="phClr"`
/// — the only list-entry shape this slice resolves. Gradient/pattern
/// fills, or a non-`phClr` color, are recorded as present but
/// unsupported (this function returns `false` for them too, same as
/// "no such slot" — callers that need to tell "unsupported" apart from
/// "absent" would need a richer return type; this slice does not).
#[must_use]
pub fn fill_style_slot_is_phclr_solid(theme_tree: &RawTree, idx: u32) -> bool {
    if idx == 0 {
        return false;
    }
    let Some(list_node) =
        find_first_by_local_name(theme_tree, theme_tree.root_index(), b"fillStyleLst")
    else {
        return false;
    };
    let RawKind::Element { children, .. } = &theme_tree.node(list_node).kind else {
        return false;
    };
    // `children` includes whitespace text nodes between elements (and any
    // comments/PIs) — index into *element* children only, matching the
    // 1-based ECMA style-matrix position, not the raw child-node list.
    let element_children: Vec<usize> = children
        .iter()
        .copied()
        .filter(|&c| matches!(theme_tree.node(c).kind, RawKind::Element { .. }))
        .collect();
    let Some(&entry) = element_children.get((idx - 1) as usize) else {
        return false;
    };
    let RawKind::Element {
        name,
        children: entry_children,
        ..
    } = &theme_tree.node(entry).kind
    else {
        return false;
    };
    if local_tag(name) != b"solidFill" {
        return false; // gradFill/pattFill/blipFill: not resolved by this slice
    }
    entry_children.iter().any(|&c| {
        let RawKind::Element {
            name: color_name,
            attrs,
            ..
        } = &theme_tree.node(c).kind
        else {
            return false;
        };
        local_tag(color_name) == b"schemeClr"
            && attrs
                .iter()
                .any(|a| a.name.as_slice() == b"val" && a.value_raw == b"phClr")
    })
}

/// Fully resolve a shape's fill color: its own `p:spPr/a:solidFill` first
/// (direct properties always win over style references, ECMA's stated
/// precedence), falling back to `p:style/a:fillRef` when the referenced
/// style-matrix slot is a plain `phClr` solid fill ([`fill_style_slot_is_phclr_solid`]).
#[must_use]
pub fn resolve_shape_fill_full(
    shape_bag: &UnknownBag,
    sp_pr_bag: &UnknownBag,
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<Rgb> {
    if let Some(rgb) = resolve_shape_fill(sp_pr_bag, clr_map, scheme) {
        return Some(rgb);
    }
    let style_ref = shape_style_fill_ref(shape_bag)?;
    if !fill_style_slot_is_phclr_solid(theme_tree, style_ref.idx) {
        return None;
    }
    match style_ref.color {
        FillColorRef::Srgb(rgb) => Some(rgb),
        FillColorRef::Scheme(name) => resolve_scheme_color_name(&name, clr_map, scheme),
    }
}

/// Every shape's (id, resolved fill) pair in `tree` that resolves to a
/// color, own `a:solidFill` first then `p:style/a:fillRef`
/// ([`resolve_shape_fill_full`]) — descends into groups (their own fill,
/// if any, is themselves resolved the same way; nested shapes are not
/// tinted by an ancestor group's fill, ECMA has no such inheritance).
#[must_use]
pub fn resolve_slide_fills(
    tree: &ShapeTree,
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(xenon_model::object_id::ObjectId, Rgb)> {
    let mut out = Vec::new();
    collect_fills(&tree.shapes, theme_tree, clr_map, scheme, &mut out);
    out
}

fn collect_fills(
    nodes: &[ShapeNode],
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    out: &mut Vec<(xenon_model::object_id::ObjectId, Rgb)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    if let Some(rgb) = resolve_shape_fill_full(
                        &s.unknown,
                        &sp_pr.unknown,
                        theme_tree,
                        clr_map,
                        scheme,
                    ) {
                        out.push((s.id, rgb));
                    }
                }
            }
            ShapeNode::Group(g) => collect_fills(&g.children, theme_tree, clr_map, scheme, out),
            ShapeNode::Picture(_) => {}
        }
    }
}

/// Find and open the theme part reachable from `master_part_name` via
/// its own `.../relationships/theme` rels edge, then read its color
/// scheme. `None` on any missing link or parse failure (best-effort,
/// same posture as [`crate::render::render_slide_png_with_chain`]'s
/// layout/master lookups).
#[must_use]
pub fn read_theme_for_master(
    package: &Package,
    master_part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<ColorScheme> {
    let theme_name = package
        .rel_graph()
        .edges_from(master_part_name)
        .into_iter()
        .find(|e| e.type_uri.ends_with("/theme"))
        .and_then(|e| e.navigable_target())?;
    let part = package.part(theme_name)?;
    let tree = part.xml(xml_limits).ok()?;
    read_color_scheme(tree)
}

// --------------------------------------------------------------- helpers

fn find_first_by_local_name(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
    let n = tree.node(node);
    let RawKind::Element { name, children, .. } = &n.kind else {
        return None;
    };
    if local_tag(name) == local {
        return Some(node);
    }
    for &child in children {
        if let Some(found) = find_first_by_local_name(tree, child, local) {
            return Some(found);
        }
    }
    None
}

fn local_tag(name: &[u8]) -> &[u8] {
    match name.iter().position(|&b| b == b':') {
        Some(pos) => &name[pos + 1..],
        None => name,
    }
}

/// `<a:srgbClr val="RRGGBB"/>` -> its RGB; `<a:sysClr val="…"
/// lastClr="RRGGBB"/>` -> its `lastClr` RGB; anything else -> `None`.
fn color_element_rgb(tree: &RawTree, node: usize) -> Option<Rgb> {
    let RawKind::Element { name, attrs, .. } = &tree.node(node).kind else {
        return None;
    };
    let attr_name: &[u8] = match local_tag(name) {
        b"srgbClr" => b"val",
        b"sysClr" => b"lastClr",
        _ => return None,
    };
    let raw = attrs.iter().find(|a| a.name.as_slice() == attr_name)?;
    let text = std::str::from_utf8(&raw.value_raw).ok()?;
    parse_hex_rgb(text)
}

fn parse_hex_rgb(s: &str) -> Option<Rgb> {
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(Rgb { r, g, b })
}

/// The local (prefix-stripped) element name of one `<tag …>`-starting
/// byte span, or `None` if `bytes` does not start with a `<` tag open.
fn element_local_name(bytes: &[u8]) -> Option<&[u8]> {
    let rest = bytes.strip_prefix(b"<")?;
    let end = rest.iter().position(|&b| {
        b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b'/' || b == b'>'
    })?;
    Some(local_tag(&rest[..end]))
}

/// Find `<…tag … attr="value" …/>` (or `<…tag …></…tag>`) and return
/// `value` for the first occurrence of `tag` in `text`, if `attr` is
/// present on it. A minimal, single-purpose scan (no general XML
/// parsing) — sufficient for the fixed, already-guard-scanned raw spans
/// this module reads (never re-run against untrusted bytes directly;
/// the front door already vetted them at `RawTree::parse` time).
fn extract_attr_value(text: &str, tag: &str, attr: &str) -> Option<String> {
    let tag_start = find_tag_start(text, tag)?;
    let tag_end = text[tag_start..].find(['>', '/']).map(|i| tag_start + i)?;
    let tag_text = &text[tag_start..tag_end];
    let needle = format!("{attr}=\"");
    let attr_start = tag_text.find(&needle)? + needle.len();
    let rest = &tag_text[attr_start..];
    let attr_end = rest.find('"')?;
    Some(rest[..attr_end].to_string())
}

/// Byte offset just past `<` for a tag whose local name is `tag`
/// (matches any namespace prefix, e.g. `a:schemeClr` for `tag =
/// "schemeClr"`), or `None` if not found.
fn find_tag_start(text: &str, tag: &str) -> Option<usize> {
    let mut search_from = 0;
    while let Some(rel) = text[search_from..].find('<') {
        let start = search_from + rel + 1;
        let after = &text[start..];
        let name_end = after.find([' ', '\t', '\n', '\r', '/', '>'])?;
        let name = &after[..name_end];
        let local = name.rsplit(':').next().unwrap_or(name);
        if local == tag {
            return Some(start);
        }
        search_from = start;
    }
    None
}

/// The value of `attr` on the *opening* tag starting at `tag_start`
/// (as returned by [`find_tag_start`]) — an attribute on the tag itself,
/// never one belonging to a descendant (unlike [`extract_attr_value`],
/// which searches the whole subtree text for a *descendant* tag+attr).
fn extract_own_attr(text: &str, tag_start: usize, attr: &str) -> Option<String> {
    let attrs_end = text[tag_start..].find(['>', '/'])? + tag_start;
    let tag_text = &text[tag_start..attrs_end];
    let needle = format!("{attr}=\"");
    let attr_start = tag_text.find(&needle)? + needle.len();
    let rest = &tag_text[attr_start..];
    let attr_end = rest.find('"')?;
    Some(rest[..attr_end].to_string())
}

/// The byte offset just past the matching close of the tag opened at
/// `tag_start` (self-closing `<tag .../>`, or the paired `</…tag>` —
/// prefix-agnostic, same as [`find_tag_start`]). Assumes `tag` does not
/// nest inside itself (true for every leaf ref element this module
/// reads: `a:fillRef`/`a:lnRef`/etc. never contain another of the same
/// name), so a plain first-match search for the close tag is correct.
fn find_tag_close(text: &str, tag_start: usize, tag: &str) -> Option<usize> {
    let attrs_end = text[tag_start..].find(['>', '/'])? + tag_start;
    if text.as_bytes().get(attrs_end) == Some(&b'/') {
        let gt = text[attrs_end..].find('>')? + attrs_end;
        return Some(gt + 1);
    }
    let mut search_from = attrs_end;
    loop {
        let close_rel = text[search_from..].find("</")?;
        let close_start = search_from + close_rel + 2;
        let after = &text[close_start..];
        let name_end = after.find('>')?;
        let name = &after[..name_end];
        let local = name.rsplit(':').next().unwrap_or(name);
        if local == tag {
            return Some(close_start + name_end + 1);
        }
        search_from = close_start + name_end + 1;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_xml::emit::Anchor;

    #[test]
    fn parse_hex_rgb_rejects_malformed_input() {
        assert_eq!(
            parse_hex_rgb("4472C4"),
            Some(Rgb {
                r: 0x44,
                g: 0x72,
                b: 0xC4
            })
        );
        assert_eq!(parse_hex_rgb("zzzzzz"), None);
        assert_eq!(parse_hex_rgb("ABC"), None);
    }

    #[test]
    fn read_color_scheme_reads_srgb_and_syscolor_fallback() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let scheme = read_color_scheme(&tree).expect("clrScheme found");
        assert_eq!(scheme.slot("dk1"), Some(Rgb { r: 0, g: 0, b: 0 }));
        assert_eq!(
            scheme.slot("lt1"),
            Some(Rgb {
                r: 255,
                g: 255,
                b: 255
            })
        );
        assert_eq!(
            scheme.slot("accent1"),
            Some(Rgb {
                r: 0x44,
                g: 0x72,
                b: 0xC4
            })
        );
        assert_eq!(scheme.slot("nonexistent"), None);
    }

    #[test]
    fn read_clr_map_reads_the_identity_mapping() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let map = read_clr_map(&tree).expect("clrMap found");
        assert_eq!(map.resolve("bg1"), Some("lt1"));
        assert_eq!(map.resolve("tx1"), Some("dk1"));
        assert_eq!(map.resolve("accent3"), Some("accent3"));
    }

    #[test]
    fn read_clr_map_reads_a_dark_slide_style_remapping() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:clrMap bg1="dk1" tx1="lt1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let map = read_clr_map(&tree).expect("clrMap found");
        assert_eq!(map.resolve("bg1"), Some("dk1"));
        assert_eq!(map.resolve("tx1"), Some("lt1"));
    }

    fn scheme_and_map() -> (ColorScheme, ClrMap) {
        let mut scheme = ColorScheme::default();
        scheme.rgb[0] = Some(Rgb { r: 0, g: 0, b: 0 }); // dk1
        scheme.rgb[1] = Some(Rgb {
            r: 255,
            g: 255,
            b: 255,
        }); // lt1
        scheme.rgb[4] = Some(Rgb {
            r: 0x44,
            g: 0x72,
            b: 0xC4,
        }); // accent1
        let mut map = ClrMap::default();
        map.target_slot[0] = Some("lt1"); // bg1 -> lt1
        map.target_slot[1] = Some("dk1"); // tx1 -> dk1
        map.target_slot[4] = Some("accent1"); // accent1 -> accent1 (the common identity mapping)
        (scheme, map)
    }

    #[test]
    fn resolve_scheme_color_name_maps_bg_tx_through_clr_map() {
        let (scheme, map) = scheme_and_map();
        assert_eq!(
            resolve_scheme_color_name("bg1", &map, &scheme),
            Some(Rgb {
                r: 255,
                g: 255,
                b: 255
            })
        );
        assert_eq!(
            resolve_scheme_color_name("tx1", &map, &scheme),
            Some(Rgb { r: 0, g: 0, b: 0 })
        );
    }

    #[test]
    fn resolve_scheme_color_name_resolves_direct_only_slot_names_without_the_map() {
        // dk1/lt1/dk2/lt2 are NOT clrMap attribute names (only
        // bg1/tx1/bg2/tx2/accent1-6/hlink/folHlink are) -- they resolve
        // straight from the scheme, with no clrMap entry required at all.
        let scheme = {
            let mut s = ColorScheme::default();
            s.rgb[0] = Some(Rgb { r: 1, g: 2, b: 3 }); // dk1
            s
        };
        let map = ClrMap::default(); // deliberately empty -- must not be consulted
        assert_eq!(
            resolve_scheme_color_name("dk1", &map, &scheme),
            Some(Rgb { r: 1, g: 2, b: 3 })
        );
    }

    #[test]
    fn resolve_scheme_color_name_routes_accent_through_the_map_not_directly() {
        // accent1 IS a clrMap attribute name (unlike dk1/lt1/dk2/lt2), so
        // it must be resolved via the map's target slot, not treated as
        // already being a scheme slot name that bypasses the map.
        let (scheme, map) = scheme_and_map();
        assert_eq!(
            resolve_scheme_color_name("accent1", &map, &scheme),
            Some(Rgb {
                r: 0x44,
                g: 0x72,
                b: 0xC4
            })
        );
    }

    #[test]
    fn resolve_scheme_color_name_rejects_phclr_and_unknown_names() {
        let (scheme, map) = scheme_and_map();
        assert_eq!(resolve_scheme_color_name("phClr", &map, &scheme), None);
        assert_eq!(resolve_scheme_color_name("bogus", &map, &scheme), None);
    }

    fn bag_with(xml: &[u8]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    #[test]
    fn shape_solid_fill_reads_scheme_color() {
        let bag = bag_with(br#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#);
        assert_eq!(
            shape_solid_fill(&bag),
            Some(FillColorRef::Scheme("accent1".to_string()))
        );
    }

    #[test]
    fn shape_solid_fill_reads_srgb_color() {
        let bag = bag_with(br#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#);
        assert_eq!(
            shape_solid_fill(&bag),
            Some(FillColorRef::Srgb(Rgb { r: 255, g: 0, b: 0 }))
        );
    }

    #[test]
    fn shape_solid_fill_ignores_unrelated_bag_entries() {
        let mut bag = UnknownBag::new();
        bag.push(
            Anchor::AtStart,
            br#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#.to_vec(),
        );
        bag.push(
            Anchor::AfterTyped(0),
            br#"<a:ln><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#.to_vec(),
        );
        // No top-level solidFill entry -- the a:ln's own nested solidFill
        // must not be mistaken for the shape's own fill.
        assert_eq!(shape_solid_fill(&bag), None);
    }

    #[test]
    fn resolve_shape_fill_end_to_end_scheme_and_srgb() {
        let (scheme, map) = scheme_and_map();
        let scheme_bag = bag_with(br#"<a:solidFill><a:schemeClr val="bg1"/></a:solidFill>"#);
        assert_eq!(
            resolve_shape_fill(&scheme_bag, &map, &scheme),
            Some(Rgb {
                r: 255,
                g: 255,
                b: 255
            })
        );
        let srgb_bag = bag_with(br#"<a:solidFill><a:srgbClr val="123456"/></a:solidFill>"#);
        assert_eq!(
            resolve_shape_fill(&srgb_bag, &map, &scheme),
            Some(Rgb {
                r: 0x12,
                g: 0x34,
                b: 0x56
            })
        );
    }

    // ---- p:style/a:fillRef (style-matrix resolution) -------------------

    const FMT_SCHEME_THEME: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs></a:gsLst></a:gradFill>
        <a:solidFill><a:schemeClr val="accent3"/></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;

    fn fmt_scheme_theme_tree() -> RawTree {
        RawTree::parse(FMT_SCHEME_THEME, &XmlLimits::default()).expect("parses")
    }

    #[test]
    fn fill_style_slot_is_phclr_solid_true_for_a_plain_phclr_entry() {
        let tree = fmt_scheme_theme_tree();
        assert!(fill_style_slot_is_phclr_solid(&tree, 1)); // slot 1: solidFill/phClr
    }

    #[test]
    fn fill_style_slot_is_phclr_solid_false_for_gradient_and_non_phclr_entries() {
        let tree = fmt_scheme_theme_tree();
        assert!(!fill_style_slot_is_phclr_solid(&tree, 2)); // slot 2: gradFill
        assert!(!fill_style_slot_is_phclr_solid(&tree, 3)); // slot 3: solidFill/accent3 (not phClr)
    }

    #[test]
    fn fill_style_slot_is_phclr_solid_false_for_idx_zero_and_out_of_range() {
        let tree = fmt_scheme_theme_tree();
        assert!(!fill_style_slot_is_phclr_solid(&tree, 0)); // 0 = "no fill" by convention
        assert!(!fill_style_slot_is_phclr_solid(&tree, 99));
    }

    #[test]
    fn shape_style_fill_ref_reads_idx_and_scheme_color() {
        let bag = bag_with(
            br#"<p:style><a:lnRef idx="2"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#,
        );
        let style_ref = shape_style_fill_ref(&bag).expect("fillRef found");
        assert_eq!(style_ref.idx, 1);
        assert_eq!(style_ref.color, FillColorRef::Scheme("accent1".to_string()));
    }

    #[test]
    fn shape_style_fill_ref_reads_idx_zero_as_no_fill_marker() {
        let bag = bag_with(
            br#"<p:style><a:fillRef idx="0"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let style_ref = shape_style_fill_ref(&bag).expect("fillRef found");
        assert_eq!(style_ref.idx, 0);
    }

    #[test]
    fn shape_style_fill_ref_none_without_a_style_element() {
        let bag = bag_with(br#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(shape_style_fill_ref(&bag), None);
    }

    #[test]
    fn resolve_shape_fill_full_prefers_direct_solid_fill_over_style() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let sp_pr_bag = bag_with(br#"<a:solidFill><a:srgbClr val="00FF00"/></a:solidFill>"#);
        assert_eq!(
            resolve_shape_fill_full(&shape_bag, &sp_pr_bag, &theme, &map, &scheme),
            Some(Rgb { r: 0, g: 255, b: 0 }),
            "direct spPr solidFill must win over the style reference"
        );
    }

    #[test]
    fn resolve_shape_fill_full_falls_back_to_style_fill_ref_via_phclr_slot() {
        let scheme = {
            let mut s = ColorScheme::default();
            s.rgb[4] = Some(Rgb {
                r: 0x44,
                g: 0x72,
                b: 0xC4,
            }); // accent1
            s
        };
        let mut map = ClrMap::default();
        map.target_slot[4] = Some("accent1");
        let theme = fmt_scheme_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let empty_sp_pr = UnknownBag::new();
        assert_eq!(
            resolve_shape_fill_full(&shape_bag, &empty_sp_pr, &theme, &map, &scheme),
            Some(Rgb {
                r: 0x44,
                g: 0x72,
                b: 0xC4
            })
        );
    }

    #[test]
    fn resolve_shape_fill_full_none_when_style_slot_is_unsupported_or_no_fill() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let empty_sp_pr = UnknownBag::new();

        // idx=2 is a gradFill slot -- present but unsupported.
        let gradient_bag = bag_with(
            br#"<p:style><a:fillRef idx="2"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        assert_eq!(
            resolve_shape_fill_full(&gradient_bag, &empty_sp_pr, &theme, &map, &scheme),
            None
        );

        // idx=0 is the "no fill" marker.
        let no_fill_bag = bag_with(
            br#"<p:style><a:fillRef idx="0"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        assert_eq!(
            resolve_shape_fill_full(&no_fill_bag, &empty_sp_pr, &theme, &map, &scheme),
            None
        );
    }
}
