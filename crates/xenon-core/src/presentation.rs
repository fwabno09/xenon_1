//! Slide-dimension + slide-order lookup for `ppt/presentation.xml`
//! (usually found at that path, but always resolved via the rel graph's
//! officeDocument edge, never hardcoded).
//!
//! **Now a thin imperative-resolution wrapper around
//! [`xenon_model::lift::lift_presentation`]** rather than an independent
//! raw-XML walk: the "future Presentation-lift ticket" this module's own
//! prior doc comment named to properly discharge `p:sldSz`/`p:sldIdLst`
//! mining is this run — `xenon-model` gained a typed, single-part lift of
//! `ppt/presentation.xml` (`LiftedPresentation::{slide_size,slide_ids}`)
//! in a prior iteration, and this module's own hand-rolled attribute/
//! child-walk logic (parsing `cx`/`cy`, matching `p:sldId`'s namespaced
//! `r:id` vs. its bare `id`) duplicated exactly what that lift now does,
//! more precisely (namespace-family-aware `r:id` matching via `NsIndex`,
//! not a "any prefix before `:id`" heuristic).
//!
//! `xenon-model` itself deliberately never resolves an `r:id` to a real
//! part (INV-5, "references, not values; the model never resolves") — so
//! the actual `p:sldId@r:id` -> slide-part-name resolution over the rel
//! graph, and the `p:sldSz`-absent 16:9 default, both still live here in
//! `xenon-core` exactly as before this refactor; only the raw-XML mining
//! step itself is now shared with `xenon-model`'s own typed lift instead
//! of duplicated. ARCH-REQ-1's edge set already allows `xenon-core` to see
//! `xenon-model` directly (this module has always used
//! `xenon_model::package::Package`), so this is not a new dependency edge.
//!
//! **One deliberate residual duplication, for behavior parity**: the old
//! `slide_order` returned `None` (not `Some(vec![])`) whenever `p:sldIdLst`
//! was structurally *absent* — the documented signal callers use to fall
//! back to [`crate::render::slide_part_names`]'s lexicographic stopgap —
//! while returning `Some` (possibly empty) whenever `p:sldIdLst` was
//! *present*, even with zero or all-unresolvable entries.
//! `LiftedPresentation::slide_ids` alone can't distinguish "absent" from
//! "present but empty" (both mine to an empty `Vec`), and collapsing that
//! distinction would silently change `ordered_slide_part_names`'s fallback
//! trigger for any real-but-malformed file with slide parts on disk but no
//! `p:sldIdLst` (an edge case with zero examples in this repo's 235-file
//! corpus, per the before/after regression run backing this refactor, but
//! not provably impossible). [`has_direct_child_named`] below is therefore
//! kept as a small, presence-only check (no attribute parsing, no
//! recursion) — everything it does NOT need to duplicate (value mining)
//! has moved to the shared lift.

use xenon_model::diag::Diagnostic;
use xenon_model::lift::lift_presentation;
use xenon_model::package::Package;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

/// The App K "Typographic constants" table's default 16:9 slide size —
/// used only as a fallback when `p:sldSz` cannot be found/parsed (a
/// defensive default, not a claim about what any given file declares).
pub const DEFAULT_SLIDE_W_EMU: i64 = 12_192_000;
/// See [`DEFAULT_SLIDE_W_EMU`].
pub const DEFAULT_SLIDE_H_EMU: i64 = 6_858_000;

/// Resolve the officeDocument part's own parsed tree, keyed by its real
/// part name (never hardcoded to `/ppt/presentation.xml`). Shared by both
/// public functions below so the rel-graph/part-lookup/parse steps live in
/// exactly one place.
fn office_document_tree<'p>(
    package: &'p Package,
    limits: &XmlLimits,
) -> Option<(String, &'p RawTree)> {
    let office_doc = package.rel_graph().office_document()?;
    let name = office_doc.navigable_target()?.to_string();
    let part = package.part(&name)?;
    let tree = part.xml(limits).ok()?;
    Some((name, tree))
}

/// Read `(cx, cy)` from the officeDocument part's `p:sldSz`, or `None` if
/// the officeDocument rel is missing, the part fails to parse, or
/// `p:sldSz` / its `cx`/`cy` attributes are absent or unparseable.
#[must_use]
pub fn slide_size_emu(package: &Package, limits: &XmlLimits) -> Option<(i64, i64)> {
    let (name, tree) = office_document_tree(package, limits)?;
    let mut diags: Vec<Diagnostic> = Vec::new();
    let lifted = lift_presentation(tree, &name, &mut diags)?;
    let size = lifted.slide_size?;
    Some((size.cx, size.cy))
}

/// Does `node` have a *direct* child element whose local name (after any
/// `prefix:`) is exactly `local`? Presence-only — no attribute parsing, no
/// recursion into descendants — kept solely so [`slide_order`] can
/// distinguish "`p:sldIdLst` structurally absent" (→ `None`, the fallback
/// trigger) from "present but empty/unresolvable" (→ `Some(vec![])`), a
/// distinction [`xenon_model::tree::LiftedPresentation::slide_ids`] alone
/// can't make (both mine to an empty `Vec` — see this module's own
/// top-of-file doc comment for why that residual duplication is kept
/// rather than folded into the shared lift).
fn has_direct_child_named(tree: &RawTree, node: usize, local: &[u8]) -> bool {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return false;
    };
    children.iter().any(|&child| {
        matches!(
            &tree.node(child).kind,
            RawKind::Element { name, .. } if local_tag(name) == local
        )
    })
}

fn local_tag(name: &[u8]) -> &[u8] {
    match name.iter().position(|&b| b == b':') {
        Some(pos) => &name[pos + 1..],
        None => name,
    }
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
/// slide size). **Also `None` when `p:sldIdLst` itself is structurally
/// absent** (see this module's own top-of-file doc comment for why that
/// distinction from "present but empty" is deliberately preserved via
/// [`has_direct_child_named`], not collapsed now that value-mining
/// delegates to [`lift_presentation`]). An individual `p:sldId` entry
/// whose `r:id` doesn't resolve to a real part (SPEC-01's own "slide
/// listed in `sldIdLst` but part missing" edge case: `broken-reference`,
/// entry *retained*) is skipped in the returned list here rather than
/// fabricated as a placeholder — this function returns a practical,
/// ready-to-open part-name list, not the full typed `Presentation`/`Slide`
/// object graph (`ObjectId`s, `Slide.layout_ref`, the DM-A2 validation
/// pass) that `xenon-model` still does not model at all; that remains a
/// separate, larger ticket (see this module's own top-of-file scope
/// note) than the ordering fix this function narrowly makes. **Wired into
/// the render entry points** since the forty-seventh run
/// (`crate::render::ordered_slide_part_names`, called from both
/// `render_slide_by_index` and `render_all_slides`).
#[must_use]
pub fn slide_order(package: &Package, limits: &XmlLimits) -> Option<Vec<String>> {
    let (office_doc_name, tree) = office_document_tree(package, limits)?;
    if !has_direct_child_named(tree, tree.root_index(), b"sldIdLst") {
        return None;
    }
    let mut diags: Vec<Diagnostic> = Vec::new();
    let lifted = lift_presentation(tree, &office_doc_name, &mut diags)?;
    let mut names = Vec::new();
    for entry in &lifted.slide_ids {
        // `p:sldId` carries *two* `id`-named attributes: the bare `id`
        // (the numeric slide id, irrelevant here) and the namespaced
        // `r:id` (the relationship reference we need) — `lift_presentation`
        // already resolved this by attribute *namespace family*, not a
        // literal-prefix heuristic, so `SlideIdRef::r_id` here is always
        // the right one when present at all.
        if let Some(name) = entry
            .r_id
            .as_deref()
            .and_then(|rid| resolve_rid_to_part_name(package, &office_doc_name, rid))
        {
            names.push(name);
        }
    }
    Some(names)
}

/// `r:id` -> real part name, over `office_doc_name`'s own relationship
/// edges — the one resolution step [`slide_order`]/[`master_order`]/
/// [`notes_master_part`] all share (INV-5: `xenon-model` mines the bare
/// `r:id` reference and stops there; this is the imperative resolution
/// step that lives in `xenon-core` instead, per this module's own
/// top-of-file doc comment). `None` for an unresolvable, dangling,
/// self-loop, or external edge — [`xenon_model::rels::RelEdge::
/// navigable_target`]'s own doc comment names exactly which classes those
/// are — as well as for an `r:id` with no matching edge at all.
fn resolve_rid_to_part_name(package: &Package, office_doc_name: &str, rid: &str) -> Option<String> {
    package
        .rel_graph()
        .edge(office_doc_name, rid)
        .and_then(|edge| edge.navigable_target())
        .map(str::to_string)
}

/// Slide **master** part names in `p:sldMasterIdLst` document order, each
/// resolved to a real part name through the officeDocument part's own
/// relationship edges — the exact [`slide_order`] recipe, applied to the
/// master-id list instead of the slide-id list (SPEC-01
/// `Presentation.masters`; `LiftedPresentation::master_ids` is the
/// mined-copy precursor this function's own doc comment already named as
/// "not yet wired to either" — this is that wiring, for masters).
///
/// Returns `None` under the same conditions [`slide_order`] does: the
/// officeDocument part/rels can't be resolved, or `p:sldMasterIdLst` is
/// structurally absent. An individual `p:sldMasterId` whose `r:id`
/// doesn't resolve to a real part is skipped, not fabricated as a
/// placeholder — same posture as [`slide_order`]'s own unresolvable-entry
/// handling. Real ECMA decks author exactly one entry here in the
/// overwhelming common case, but `p:sldMasterIdLst` structurally allows
/// more than one (multi-master decks), so this returns every resolved
/// entry in document order rather than assuming a singleton the way
/// [`notes_master_part`] correctly does for its own, structurally
/// single-entry list.
#[must_use]
pub fn master_order(package: &Package, limits: &XmlLimits) -> Option<Vec<String>> {
    let (office_doc_name, tree) = office_document_tree(package, limits)?;
    if !has_direct_child_named(tree, tree.root_index(), b"sldMasterIdLst") {
        return None;
    }
    let mut diags: Vec<Diagnostic> = Vec::new();
    let lifted = lift_presentation(tree, &office_doc_name, &mut diags)?;
    let mut names = Vec::new();
    for entry in &lifted.master_ids {
        if let Some(name) = entry
            .r_id
            .as_deref()
            .and_then(|rid| resolve_rid_to_part_name(package, &office_doc_name, rid))
        {
            names.push(name);
        }
    }
    Some(names)
}

/// The presentation's single optional notes-master part name, resolved
/// through the officeDocument part's own rels — the same [`slide_order`]/
/// [`master_order`] recipe, singular: ECMA's `CT_NotesMasterIdList` allows
/// at most one `p:notesMasterId` child, which is exactly why
/// [`xenon_model::tree::LiftedPresentation::notes_master_id`] is an
/// `Option<NotesMasterIdRef>` rather than a `Vec`, unlike `slide_ids`/
/// `master_ids`.
///
/// `None` when the officeDocument part/rels can't be resolved,
/// `p:notesMasterIdLst` is structurally absent, the list is present but
/// empty (ECMA allows zero children), or the one child's `r:id` is
/// missing/unresolvable — all four collapse to the same "no notes master"
/// answer here, the same "don't fabricate, don't distinguish absence
/// reasons a caller has no use for" posture [`slide_order`]'s own
/// unresolvable-entry handling already takes.
#[must_use]
pub fn notes_master_part(package: &Package, limits: &XmlLimits) -> Option<String> {
    let (office_doc_name, tree) = office_document_tree(package, limits)?;
    if !has_direct_child_named(tree, tree.root_index(), b"notesMasterIdLst") {
        return None;
    }
    let mut diags: Vec<Diagnostic> = Vec::new();
    let lifted = lift_presentation(tree, &office_doc_name, &mut diags)?;
    let rid = lifted.notes_master_id?.r_id?;
    resolve_rid_to_part_name(package, &office_doc_name, &rid)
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

    #[test]
    fn master_order_resolves_the_single_sldmasterid_on_three_slides_fixture() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let masters =
            master_order(&package, &XmlLimits::default()).expect("sldMasterIdLst resolves");
        assert_eq!(
            masters.len(),
            1,
            "three-slides.pptx has exactly one p:sldMasterId entry"
        );
        assert!(
            masters[0].ends_with("slideMaster1.xml"),
            "masters[0] = {}",
            masters[0]
        );
        assert!(
            package.part(&masters[0]).is_some(),
            "resolved master part {} must actually exist in the package",
            masters[0]
        );
    }

    #[test]
    fn master_order_resolves_on_a_second_independent_fixture_too() {
        // Same "don't trust a single fixture's own numbering" discipline
        // `slide_order`'s own two tests already follow.
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let masters =
            master_order(&package, &XmlLimits::default()).expect("sldMasterIdLst resolves");
        assert_eq!(masters.len(), 1);
        assert!(
            masters[0].ends_with("slideMaster1.xml"),
            "masters[0] = {}",
            masters[0]
        );
    }

    #[test]
    fn notes_master_part_is_none_when_notesmasteridlst_is_structurally_absent() {
        // None of this repo's own `corpus/00_smoke` fixtures author a
        // `p:notesMasterIdLst` at all (confirmed by inspecting each
        // fixture's own `ppt/presentation.xml` while building this) --
        // the real presence case is proven separately, on a real found
        // file, by `crates/xenon-core/tests/presentation_e2e.rs` (kept in
        // its own integration-test file, deliberately not appended to the
        // pre-existing `render_e2e.rs`, to stay file-disjoint from a live
        // concurrent instance's own in-flight edits to that file at the
        // time this test was written -- see `docs/PROGRESS.md`'s own
        // concurrency note).
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        assert_eq!(notes_master_part(&package, &XmlLimits::default()), None);
    }
}
