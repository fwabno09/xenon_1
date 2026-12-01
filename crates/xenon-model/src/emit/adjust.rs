//! Rewriting attributes in place: adjustment handles, a shape's identity,
//! and a picture's crop.

use super::edits_shape::{AdjustWrite, IdentityWrite};
use super::fill::sp_pr_children;
use super::raw::{raw_bytes, wrap_element};
use super::shape_add::escape_attr_value;
use super::text::{original_run_props_content, push_attr, wrap_run_props};
use xenon_xml::rawtree::{RawKind, RawTree};

/// What one entry of an attribute table does to the attribute it names.
///
/// Three states, because all three are real: leave what the document
/// has, write this, or take it out. REMOVE is not a theoretical case --
/// `p:sldSz@type` names a slide-size preset, and changing the
/// dimensions to something that is not a preset makes any surviving
/// `@type` a false claim about the deck. PowerPoint itself writes no
/// `@type` for its own default widescreen size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrEdit {
    /// Copy the document's own value through, if it has one.
    Keep,
    /// Write these bytes.
    Set(Vec<u8>),
    /// Remove the attribute.
    Remove,
}

/// Rebuild one element's start tag around an attribute table, keeping
/// its name, its other attributes, their order, and whether it was
/// authored self-closing.
///
/// The many-attribute, three-state counterpart of
/// `build_start_tag_with_replaced_attr`. **Preserving the empty form
/// is the part that matters here** and is why this is not that
/// function with a loop: `p:sldSz` is authored `<p:sldSz cx=… cy=…/>`,
/// and a builder that always closed with a bare `>` would turn it into
/// an unclosed element.
pub(crate) fn build_start_tag_with_attrs(
    tree: &RawTree,
    elem_node: usize,
    table: &[(&[u8], AttrEdit)],
) -> Vec<u8> {
    let RawKind::Element {
        attrs,
        name,
        empty_form,
        ..
    } = &tree.node(elem_node).kind
    else {
        // Not an element -- unreachable on any node index this module is
        // ever handed, but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };

    let mut seen = vec![false; table.len()];
    let mut out = Vec::with_capacity(96);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        match table.iter().position(|(n, _)| *n == attr.name.as_slice()) {
            Some(idx) => {
                seen[idx] = true;
                match &table[idx].1 {
                    AttrEdit::Keep => push_attr(&mut out, &attr.name, &attr.value_raw),
                    AttrEdit::Set(value) => push_attr(&mut out, table[idx].0, value),
                    AttrEdit::Remove => {}
                }
            }
            None => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    for (idx, (attr_name, write)) in table.iter().enumerate() {
        if !seen[idx] {
            if let AttrEdit::Set(value) = write {
                push_attr(&mut out, attr_name, value);
            }
        }
    }
    if *empty_form {
        out.extend_from_slice(b"/>");
    } else {
        out.push(b'>');
    }
    out
}

/// One element's attributes rewritten, every other byte of the part
/// reproduced verbatim.
///
/// A span splice around the START TAG alone — the same technique
/// [`clone_shape_with_new_id`](super::shape_duplicate::clone_shape_with_new_id) uses around a whole `p:cNvPr`, narrowed
/// to the one region that changes. Nothing else in the document is
/// walked, re-emitted or re-indented, which is both the cheapest and
/// the most obviously loss-free way to change an attribute on an
/// element that may have an arbitrarily large subtree under it (a
/// slide's `p:sld` root, for instance).
pub(crate) fn part_with_rewritten_attrs(
    tree: &RawTree,
    elem_node: usize,
    table: &[(&[u8], AttrEdit)],
) -> Vec<u8> {
    let RawKind::Element { start_tag, .. } = &tree.node(elem_node).kind else {
        return tree.src().to_vec();
    };
    let new_tag = build_start_tag_with_attrs(tree, elem_node, table);
    let src = tree.src();
    let mut out = Vec::with_capacity(src.len() + new_tag.len());
    out.extend_from_slice(&src[..start_tag.start]);
    out.extend_from_slice(&new_tag);
    out.extend_from_slice(&src[start_tag.end..]);
    out
}

/// One element attribute's raw value, read off the tree.
fn elem_attr<'a>(tree: &'a RawTree, node: usize, want: &[u8]) -> Option<&'a [u8]> {
    match &tree.node(node).kind {
        RawKind::Element { attrs, .. } => attrs
            .iter()
            .find(|a| a.name.as_slice() == want)
            .map(|a| a.value_raw.as_slice()),
        _ => None,
    }
}

/// One element's local name, read off the tree (the node counterpart of
/// [`element_local_name`](super::fill::element_local_name), which reads serialized bytes).
pub(super) fn node_local_name<'a>(tree: &'a RawTree, node: usize) -> Option<&'a [u8]> {
    match &tree.node(node).kind {
        RawKind::Element { name, .. } => Some(match name.iter().position(|b| *b == b':') {
            Some(colon) => &name[colon + 1..],
            None => name.as_slice(),
        }),
        _ => None,
    }
}

/// `<a:gd name="…" fmla="val N"/>`.
fn render_gd_xml(name: &str, value: i32) -> Vec<u8> {
    format!(r#"<a:gd name="{name}" fmla="val {value}"/>"#).into_bytes()
}

/// One shape's `a:prstGeom@prst`, read off its `p:spPr`.
///
/// `None` when there is no `a:prstGeom` -- a custom-geometry shape or
/// one with no geometry child at all.
pub(crate) fn shape_preset_name(tree: &RawTree, sp_pr_node: usize) -> Option<String> {
    let geom = sp_pr_children(tree, sp_pr_node)
        .iter()
        .copied()
        .find(|&c| node_local_name(tree, c) == Some(b"prstGeom"))?;
    let raw = elem_attr(tree, geom, b"prst")?;
    Some(String::from_utf8_lossy(raw).into_owned())
}

/// `p:spPr/a:prstGeom/a:avLst` ([`EditKind::ShapeAdjust`](super::edit_kind::EditKind::ShapeAdjust)) — the yellow
/// handle.
///
/// Rebuilds the geometry child in place, keeping its own start tag (and
/// so its `@prst`) byte for byte, and replacing only its `a:avLst`.
/// Guides the edit does not name are carried across **verbatim**, whole
/// `a:gd` elements rather than re-rendered from a parsed `@fmla`: a
/// guide's formula is a little expression language (`val`, `pin`,
/// `*/`, …) and this op has no business re-spelling one it was not
/// asked about.
///
/// `None` when the shape has no `a:prstGeom` — a custom-geometry or
/// geometry-less shape has no adjustment handles, and the orchestrator
/// turns that into a refusal rather than inventing one.
pub(super) fn emit_sp_pr_adjust(
    tree: &RawTree,
    sp_pr_node: usize,
    edit: &AdjustWrite,
) -> Option<Vec<u8>> {
    let children = sp_pr_children(tree, sp_pr_node);
    let geom_node = children
        .iter()
        .copied()
        .find(|&c| node_local_name(tree, c) == Some(b"prstGeom"))?;

    // The existing guides, in document order, each either kept verbatim
    // or replaced by this edit's own value.
    let mut gds: Vec<Vec<u8>> = Vec::new();
    let mut replaced: Vec<&[u8]> = Vec::new();
    let av_lst = sp_pr_children(tree, geom_node)
        .iter()
        .copied()
        .find(|&c| node_local_name(tree, c) == Some(b"avLst"));
    if let Some(av_lst) = av_lst {
        for &gd in sp_pr_children(tree, av_lst) {
            if node_local_name(tree, gd) != Some(b"gd") {
                // Not a guide: `a:avLst` holds only `a:gd` in ECMA, so
                // this is something a future revision added. Verbatim.
                gds.push(raw_bytes(tree, gd));
                continue;
            }
            match elem_attr(tree, gd, b"name") {
                Some(name) => match edit.value_for(name) {
                    Some(value) => {
                        gds.push(render_gd_xml(&String::from_utf8_lossy(name), value));
                        replaced.push(name);
                    }
                    None => gds.push(raw_bytes(tree, gd)),
                },
                None => gds.push(raw_bytes(tree, gd)),
            }
        }
    }
    // Whatever this edit named and the document did not already carry.
    for (name, value) in edit.named() {
        if !replaced.iter().any(|seen| *seen == name.as_bytes()) {
            gds.push(render_gd_xml(name, value));
        }
    }

    // **A preset with several handles is written with ALL of them.**
    // PowerPoint does exactly that -- move one handle and it saves every
    // handle, the rest at their defaults -- and it needs it: a
    // `snip2SameRect` carrying `adj1` alone is a file PowerPoint refuses
    // to open. (Found when the viewer's demo deck, built entirely by this
    // engine's own ops, would not open.) So the preset's guides are
    // written in its own order, each from this edit, else the document,
    // else the preset's default, and any other child the list held
    // follows them unchanged.
    let prst = elem_attr(tree, geom_node, b"prst").map(|v| String::from_utf8_lossy(v).into_owned());
    if let Some(defaults) = prst
        .as_deref()
        .and_then(crate::edit::preset_adjust_defaults)
    {
        let mut existing: Vec<(Option<Vec<u8>>, Vec<u8>)> = Vec::new();
        if let Some(av_lst) = av_lst {
            for &child in sp_pr_children(tree, av_lst) {
                let name = (node_local_name(tree, child) == Some(b"gd"))
                    .then(|| elem_attr(tree, child, b"name").map(<[u8]>::to_vec))
                    .flatten();
                existing.push((name, raw_bytes(tree, child)));
            }
        }
        let mut full: Vec<Vec<u8>> = Vec::with_capacity(defaults.len() + existing.len());
        for (name, default) in defaults {
            full.push(match edit.value_for(name.as_bytes()) {
                Some(value) => render_gd_xml(name, value),
                None => existing
                    .iter()
                    .find(|(n, _)| n.as_deref() == Some(name.as_bytes()))
                    .map_or_else(|| render_gd_xml(name, *default), |(_, raw)| raw.clone()),
            });
        }
        for (name, raw) in &existing {
            let is_preset_guide = name
                .as_deref()
                .is_some_and(|n| defaults.iter().any(|(d, _)| d.as_bytes() == n));
            if !is_preset_guide {
                full.push(raw.clone());
            }
        }
        gds = full;
    }

    let mut av_bytes = Vec::with_capacity(48);
    if gds.is_empty() {
        av_bytes.extend_from_slice(b"<a:avLst/>");
    } else {
        av_bytes.extend_from_slice(b"<a:avLst>");
        for gd in &gds {
            av_bytes.extend_from_slice(gd);
        }
        av_bytes.extend_from_slice(b"</a:avLst>");
    }

    // The geometry's own other children (ECMA gives `CT_PresetGeometry2D`
    // only `a:avLst`, so in practice there are none) stay where they are.
    let mut geom_content = Vec::with_capacity(av_bytes.len() + 32);
    let mut placed = false;
    for &child in sp_pr_children(tree, geom_node) {
        if Some(child) == av_lst {
            geom_content.extend_from_slice(&av_bytes);
            placed = true;
            continue;
        }
        geom_content.extend_from_slice(&raw_bytes(tree, child));
    }
    if !placed {
        geom_content.extend_from_slice(&av_bytes);
    }
    let new_geom = wrap_element(tree, geom_node, &geom_content);

    let mut out = Vec::with_capacity(new_geom.len() + 128);
    for &child in children {
        if child == geom_node {
            out.extend_from_slice(&new_geom);
        } else {
            out.extend_from_slice(&raw_bytes(tree, child));
        }
    }
    Some(wrap_element(tree, sp_pr_node, &out))
}

/// `p:cNvPr`'s own start tag, rebuilt around whichever identity
/// attributes this edit writes — the many-attribute counterpart of
/// `build_start_tag_with_replaced_attr`, which handles exactly one.
///
/// Same table shape and same guard as `build_body_pr_start_tag`: the
/// table is built from the EDIT, so a `None` entry means "not this
/// edit's business" and must copy the document's own value through
/// rather than delete it. Setting a name must not erase an alt text.
fn build_cnvpr_identity_start_tag(
    tree: &RawTree,
    elem_node: usize,
    edit: &IdentityWrite,
) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        return Vec::new();
    };

    let escaped = |v: &Option<String>| v.as_deref().map(|s| escape_attr_value(s).into_bytes());
    let table: [(&[u8], Option<Vec<u8>>); 4] = [
        (b"name", escaped(&edit.name)),
        (b"descr", escaped(&edit.descr)),
        (b"title", escaped(&edit.title)),
        (
            b"hidden",
            (edit.hidden == Some(true)).then(|| b"1".to_vec()),
        ),
    ];
    // The one attribute this builder ever DELETES: showing a shape again
    // removes `@hidden` (see `IdentityWrite::hidden`).
    let drop_hidden = edit.hidden == Some(false);

    let mut seen = [false; 4];
    let mut out = Vec::with_capacity(96);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        if drop_hidden && attr.name.as_slice() == b"hidden" {
            continue;
        }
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

/// One node's `p:cNvPr`, rebuilt around whichever identity attributes
/// `edit` writes, its children (a click action, an extension list)
/// carried verbatim.
///
/// The caller splices it in place of the original element, so everything
/// else in the node -- whatever KIND of node it is -- is reproduced
/// without being walked at all, which is both the cheapest and the most
/// obviously loss-free way to change a few attributes four levels down.
/// `p:blipFill` with its `a:srcRect` set to `crop` -- the one child
/// [`crate::edit::set_picture_crop_and_reserialize_recording`] writes.
///
/// `CT_BlipFillProperties` is `a:blip?, a:srcRect?, (a:tile | a:stretch)?`,
/// so a new `a:srcRect` goes straight after `a:blip` (or first, with no
/// blip); an existing one is replaced where it stands. All four sides
/// zero removes it. Each side is written only when it is not zero --
/// ECMA's default, and what PowerPoint writes. The prefix is the one the
/// element already uses, else `a:blip`'s, else `a`. Every other byte of
/// `p:blipFill`, its own start tag included, is copied as it was.
pub(crate) fn blip_fill_with_crop(
    tree: &RawTree,
    blip_fill: usize,
    crop: crate::tree::SrcRect,
) -> Vec<u8> {
    let span = tree.node(blip_fill).span;
    let whole = tree.bytes(span).to_vec();
    let RawKind::Element {
        children,
        empty_form,
        start_tag,
        ..
    } = &tree.node(blip_fill).kind
    else {
        return whole;
    };
    let named = |local: &[u8]| {
        children.iter().copied().find(|&c| {
            matches!(&tree.node(c).kind, RawKind::Element { name, .. }
                if name.rsplit(|&b| b == b':').next() == Some(local))
        })
    };
    let prefix_of = |node: usize| match &tree.node(node).kind {
        RawKind::Element { name, .. } => name
            .iter()
            .rposition(|&b| b == b':')
            .map(|i| name[..=i].to_vec())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let existing = named(b"srcRect");
    let blip = named(b"blip");
    let prefix = existing.or(blip).map_or_else(|| b"a:".to_vec(), prefix_of);

    let sides = [
        ("l", crop.l_pct1000),
        ("t", crop.t_pct1000),
        ("r", crop.r_pct1000),
        ("b", crop.b_pct1000),
    ];
    let mut element = Vec::new();
    if sides.iter().any(|(_, v)| *v != 0) {
        element.push(b'<');
        element.extend_from_slice(&prefix);
        element.extend_from_slice(b"srcRect");
        for (name, v) in sides.iter().filter(|(_, v)| *v != 0) {
            element.extend_from_slice(format!(" {name}=\"{v}\"").as_bytes());
        }
        element.extend_from_slice(b"/>");
    }

    let base = span.start;
    let (at, end) = if let Some(old) = existing {
        let s = tree.node(old).span;
        (s.start - base, s.end - base)
    } else if element.is_empty() {
        return whole;
    } else if let Some(b) = blip {
        let e = tree.node(b).span.end - base;
        (e, e)
    } else if !*empty_form {
        let e = start_tag.end - base;
        (e, e)
    } else {
        // `<p:blipFill/>`: open it up round the one child.
        let name = match &tree.node(blip_fill).kind {
            RawKind::Element { name, .. } => name.clone(),
            _ => return whole,
        };
        let tag = tree.bytes(*start_tag);
        let open = tag
            .strip_suffix(b"/>")
            .map(<[u8]>::trim_ascii_end)
            .unwrap_or(tag);
        let mut out = open.to_vec();
        out.push(b'>');
        out.extend_from_slice(&element);
        out.extend_from_slice(b"</");
        out.extend_from_slice(&name);
        out.push(b'>');
        return out;
    };
    let mut out = Vec::with_capacity(whole.len() + element.len());
    out.extend_from_slice(&whole[..at]);
    out.extend_from_slice(&element);
    out.extend_from_slice(&whole[end..]);
    out
}

pub(crate) fn cnvpr_with_identity(
    tree: &RawTree,
    cnvpr_node: usize,
    edit: &IdentityWrite,
) -> Vec<u8> {
    let start_tag = build_cnvpr_identity_start_tag(tree, cnvpr_node, edit);
    let content = original_run_props_content(tree, cnvpr_node);
    wrap_run_props(tree, cnvpr_node, &start_tag, &content)
}
