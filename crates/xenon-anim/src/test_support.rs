//! Shared test-only fixture builder.
//!
//! Wraps caller-supplied `p:spTree` shape XML (and optional extra content
//! at the `p:sld` root level, e.g. `p:timing`) in a minimal namespaced
//! slide, then runs it through the real `xenon-model` lift — the same
//! "wrap a snippet in a minimal `p:sld`" pattern
//! `crates/xenon-model/tests/lift_p0.rs::slide_xml` already uses,
//! duplicated here (a private per-crate test helper, not a library type,
//! and `xenon-anim`'s own tests cannot import another crate's `tests/`
//! binary) so every module's own unit tests exercise a *real* lift
//! (`UnknownBag` entries populated by the real B.5 capture path, real
//! `ObjectId`-bearing shapes) rather than hand-built structs that could
//! drift from what the real lift actually produces.
#![cfg(test)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_model::lift::lift_part;
use xenon_model::tree::{LiftedPart, RawTree, XmlLimits};

/// The part name every fixture built here is lifted under — real callers
/// resolve this from `Package`/rels; tests only need one fixed, real-
/// shaped string to derive/compare `ObjectId`s against.
pub const PART_NAME: &str = "/ppt/slides/slideTest.xml";

/// Build a minimal, validly-namespaced `p:sld` wrapping `sp_tree_children`
/// inside `p:spTree` and `root_level_extra` (e.g. `<p:timing>…</p:timing>`)
/// as a sibling of `p:cSld` — exactly where a real deck's own `p:timing`
/// lives (root-level, captured into `LiftedPart::root_unknown`).
pub fn slide_xml(sp_tree_children: &str, root_level_extra: &str) -> Vec<u8> {
    format!(
        concat!(
            "<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
            "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" ",
            "xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">",
            "<p:cSld><p:spTree>{}</p:spTree></p:cSld>{}</p:sld>"
        ),
        sp_tree_children, root_level_extra
    )
    .into_bytes()
}

/// Parse + lift `xml` (built by [`slide_xml`], or any equivalent) under
/// [`PART_NAME`]. Panics (via `expect`) on lift failure — acceptable in a
/// test-only helper whose whole job is to hand back a real, successfully
/// lifted fixture.
pub fn lift(xml: &[u8]) -> LiftedPart {
    let tree = RawTree::parse(xml, &XmlLimits::default()).expect("test XML parses");
    let mut diags = Vec::new();
    lift_part(&tree, PART_NAME, &mut diags)
        .expect("no internal lift error")
        .expect("part is shape-bearing (has p:cSld/p:spTree)")
}
