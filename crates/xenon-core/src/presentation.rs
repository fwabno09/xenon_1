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

/// Slide part names in **true presentation order**: `p:presentation/
/// p:sldIdLst`'s ordered `p:sldId@r:id` sequence, each resolved to a real
/// part name through the officeDocument part's own relationship edges
/// (SPEC-01 `Presentation.slide_ids`, INV-6 "document order").
///
/// This is the correct-order counterpart to
/// [`crate::render::slide_part_names`]'s lexicographic-string-sort
/// stopgap, which that function's own doc comment already flags as wrong
/// for slide counts >= 10 (string `"slide10.xml"` sorts before
/// `"slide2.xml"`) and, more generally, for any deck whose *display*
/// order has ever been changed by dragging slides around in an editor: a
/// slide part's *file name* reflects when it was first created, never its
/// current position — `p:sldIdLst` is the only field in the format that
/// records the latter. (Confirmed while building this: a 235-file scan of
/// `Test_Examples/{pptx,google_slides}` — 135 + 100; `Test_Examples/
/// legacy_ppt` holds one `.ppt` binary-format file, out of this engine's
/// OPC-only scope, contributing nothing to either count despite an earlier
/// run's own doc comment here naming that directory too — found every
/// sampled file's `sldIdLst` order already agreeing with plain ascending
/// slide-number order — no actual *reordering* case turned up in this
/// corpus.
///
/// **Corrected count, independently re-run**: an earlier run of this same
/// scan reported "15 of those same 235 files have >=10 slides" — that
/// number was wrong and was never re-verified before landing in both this
/// doc comment and `docs/PROGRESS.md`. Recounted from scratch two
/// independent ways (a `bash`/`unzip -l` pipeline counting unique
/// `ppt/slides/slideN.xml` entries per file; a from-scratch PowerShell
/// script over `System.IO.Compression.ZipFile`), both agreeing: **89**
/// of the 235 files have >=10 `ppt/slides/slideN.xml` parts, not 15 — the
/// lexicographic-string-sort bug this module exists to fix is directly
/// observable and currently live on over a third of this corpus, not the
/// roughly 6% the old number implied. (One file, `pptx/
/// poi_Divino_Revelado.pptx`, fails to open as a standard ZIP archive at
/// all under either tool — "End-of-central-directory signature not
/// found" / .NET's identical complaint — and is counted in the 235 but
/// contributes to neither bucket by either method; a real, if unrelated,
/// corpus anomaly worth a human's eventual attention, not silently
/// swallowed here.)
///
/// Returns `None` if the officeDocument part, `p:sldIdLst`, or the part's
/// own rels can't be found/parsed at all — callers should fall back to
/// [`crate::render::slide_part_names`] in that case, the same defensive
/// posture [`slide_size_emu`] already uses (fall back to the default
/// slide size). An individual `p:sldId` entry whose `r:id` doesn't
/// resolve to a real part (SPEC-01's own "slide listed in `sldIdLst` but
/// part missing" edge case: `broken-reference`, entry *retained*) is
/// skipped in the returned list here rather than fabricated as a
/// placeholder — this function returns a practical, ready-to-open
/// part-name list, not the full typed `Presentation`/`Slide` object graph
/// (`ObjectId`s, `Slide.layout_ref`, the DM-A2 validation pass) that
/// `xenon-model` still does not model at all; that remains a separate,
/// larger ticket (see this module's own top-of-file scope note) than the
/// ordering fix this function narrowly makes. **Not yet wired into any
/// render entry point** (`crate::render::{slide_part_names,
/// render_all_slides}` still use the lexicographic stopgap) — those live
/// in `crate::render`, this iteration's own collision-avoidance target,
/// so the wiring is left for the next iteration to do as a small,
/// low-risk follow-up once that file is confirmed idle.
#[must_use]
pub fn slide_order(package: &Package, limits: &XmlLimits) -> Option<Vec<String>> {
    let office_doc = package.rel_graph().office_document()?;
    let office_doc_name = office_doc.navigable_target()?.to_string();
    let part = package.part(&office_doc_name)?;
    let tree = part.xml(limits).ok()?;
    let sld_id_lst = find_first_by_local_name(tree, tree.root_index(), b"sldIdLst")?;
    let RawKind::Element { children, .. } = &tree.node(sld_id_lst).kind else {
        return None;
    };
    let mut names = Vec::new();
    for &child in children {
        let is_sld_id = matches!(
            &tree.node(child).kind,
            RawKind::Element { name, .. } if local_tag(name) == b"sldId"
        );
        if !is_sld_id {
            continue;
        }
        // `p:sldId` carries *two* `id`-named attributes: the bare `id`
        // (the numeric slide id, irrelevant here) and the namespaced
        // `r:id` (the relationship reference we need) — matching on local
        // name alone without requiring a prefix would silently pick up
        // the wrong one, so `attr_utf8_prefixed_local` requires a `:` in
        // the raw attribute name.
        let Some(rid) = attr_utf8_prefixed_local(tree, child, b"id") else {
            continue;
        };
        if let Some(edge) = package.rel_graph().edge(&office_doc_name, &rid) {
            if let Some(target) = edge.navigable_target() {
                names.push(target.to_string());
            }
        }
    }
    Some(names)
}

/// Like [`attr_i64`]'s attribute lookup, but only matches a *prefixed*
/// attribute name (contains `:`) whose local part (after the prefix)
/// equals `local`, decoded as UTF-8 text (not parsed as a number) — the
/// `r:id` case, where the element also carries an unprefixed `id` that
/// must not be confused with it. Not a real namespace resolution (this
/// module's own established, documented simplification — see the
/// top-of-file scope note); matching *any* prefix is safe in practice
/// because ECMA-376 always spells this attribute `r:id`.
fn attr_utf8_prefixed_local(tree: &RawTree, node: usize, local: &[u8]) -> Option<String> {
    let RawKind::Element { attrs, .. } = &tree.node(node).kind else {
        return None;
    };
    let raw = attrs
        .iter()
        .find(|a| match a.name.iter().position(|&b| b == b':') {
            Some(pos) => &a.name[pos + 1..] == local,
            None => false,
        })?;
    std::str::from_utf8(&raw.value_raw).ok().map(str::to_string)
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

    #[test]
    fn slide_order_resolves_sldidlst_sequence_on_three_slides_fixture() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let order = slide_order(&package, &XmlLimits::default()).expect("sldIdLst resolves");
        assert_eq!(
            order.len(),
            3,
            "three-slides.pptx has three p:sldId entries"
        );
        for name in &order {
            assert!(
                package.part(name).is_some(),
                "resolved part {name} must actually exist in the package"
            );
        }
        // this fixture's own sldIdLst (rId2/rId3/rId4) maps, via its own
        // rels, to slide1/2/3.xml in that exact sequence -- assert the
        // real resolved order, not just the count.
        assert!(order[0].ends_with("slide1.xml"), "order[0] = {}", order[0]);
        assert!(order[1].ends_with("slide2.xml"), "order[1] = {}", order[1]);
        assert!(order[2].ends_with("slide3.xml"), "order[2] = {}", order[2]);
    }

    #[test]
    fn slide_order_resolves_the_single_entry_sldidlst_on_one_title_fixture() {
        // A second, independent real fixture (one `p:sldId` entry, not
        // three) -- catches any coincidence specific to the three-slide
        // fixture's own numbering that the test above alone couldn't rule
        // out (e.g. an accidental off-by-one that only cancels out at
        // exactly three entries).
        let bytes = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let order = slide_order(&package, &XmlLimits::default()).expect("sldIdLst resolves");
        assert_eq!(order.len(), 1);
        assert!(order[0].ends_with("slide1.xml"), "order[0] = {}", order[0]);
    }
}
