//! Slide-dimension lookup (`p:presentation/p:sldSz@cx/@cy`) via a direct
//! raw-XML walk of the officeDocument part (usually `/ppt/presentation.xml`,
//! found via the rel graph, never hardcoded).
//!
//! **Recorded scope note:** `xenon-model` does not yet model
//! `p:presentation` (a `Presentation` struct with `slide_size_emu`, App K
//! B.3's row) — that is real `xenon-model` scope and this iteration's
//! authorized surface was dependency intake + `xenon-layout` +
//! `xenon-raster` only, not new `xenon-model` typed-tree coverage. This
//! narrow, single-purpose reader lives here (xenon-core, which the
//! ARCH-REQ-1 edge set already allows to see xenon-opc/xenon-xml/
//! xenon-model directly) rather than in `xenon-layout` (which must stay a
//! pure function of already-lifted model types, LR-INV-1) — flagged in
//! `docs/PROGRESS.md` as a gap for the future Presentation-lift ticket to
//! properly discharge with a typed, capture-preserving read.

use xenon_model::package::Package;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

/// The App K "Typographic constants" table's default 16:9 slide size —
/// used only as a fallback when `p:sldSz` cannot be found/parsed (a
/// defensive default, not a claim about what any given file declares).
pub const DEFAULT_SLIDE_W_EMU: i64 = 12_192_000;
/// See [`DEFAULT_SLIDE_W_EMU`].
pub const DEFAULT_SLIDE_H_EMU: i64 = 6_858_000;

/// Read `(cx, cy)` from the officeDocument part's `p:sldSz`, or `None` if
/// the officeDocument rel is missing, the part fails to parse, or
/// `p:sldSz` / its `cx`/`cy` attributes are absent or unparseable.
#[must_use]
pub fn slide_size_emu(package: &Package, limits: &XmlLimits) -> Option<(i64, i64)> {
    let office_doc = package.rel_graph().office_document()?;
    let name = office_doc.navigable_target()?;
    let part = package.part(name)?;
    let tree = part.xml(limits).ok()?;
    let sld_sz = find_first_by_local_name(tree, tree.root_index(), b"sldSz")?;
    let cx = attr_i64(tree, sld_sz, b"cx")?;
    let cy = attr_i64(tree, sld_sz, b"cy")?;
    Some((cx, cy))
}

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

fn attr_i64(tree: &RawTree, node: usize, attr_name: &[u8]) -> Option<i64> {
    let RawKind::Element { attrs, .. } = &tree.node(node).kind else {
        return None;
    };
    let raw = attrs.iter().find(|a| a.name.as_slice() == attr_name)?;
    std::str::from_utf8(&raw.value_raw)
        .ok()?
        .parse::<i64>()
        .ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::fs;
    use xenon_opc::container::OpcLimits;

    fn corpus_path(name: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join(name)
    }

    #[test]
    fn reads_16_9_slide_size_from_minimal_fixture() {
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let (cx, cy) = slide_size_emu(&package, &XmlLimits::default()).expect("sldSz found");
        assert_eq!((cx, cy), (DEFAULT_SLIDE_W_EMU, DEFAULT_SLIDE_H_EMU));
    }
}
