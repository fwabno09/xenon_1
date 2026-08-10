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
use xenon_model::object_id::ObjectId;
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

/// SPEC-01 Algorithm DM-A2 step 1 (post-lift object-graph validation):
/// "Verify `Presentation.slide_ids` entries are unique and each resolves
/// to a `Slide` (else `broken-reference` error-severity; entry
/// retained)." This crate has no typed `Slide` object-graph entity yet
/// (see this module's own top-of-file scope note, and
/// `xenon_model::lift::check_duplicate_placeholder_idx`'s own doc
/// comment on why steps 1-2 of this same algorithm need a graph this
/// crate doesn't model) — so "resolves to a Slide" here means exactly
/// what [`slide_order`] already checks (`r:id` -> a real, openable slide
/// part through the officeDocument part's own rels), and "unique" means
/// no two `p:sldId` entries resolve to the *same* slide part.
///
/// Unlike [`slide_order`], which silently skips whatever it cannot
/// resolve to stay a practical, ready-to-open render list ("entry
/// retained" in the model sense, per the spec text, is not this crate's
/// job to enforce structurally — there is no typed list to retain an
/// entry *in* yet), this function's whole purpose is to surface every
/// anomaly DM-A2 step 1 names, one [`Diagnostic`] per bad entry, in
/// document order. Calling this does not change what
/// [`slide_order`]/`crate::render` actually renders.
///
/// Returns an empty `Vec` when `p:sldIdLst` is structurally absent (the
/// same "nothing to check" case [`slide_order`] signals with `None`) or
/// the officeDocument part/rels cannot be resolved at all — those are
/// IO-level anomalies with their own diagnostics elsewhere (`xenon_model
/// ::rels`), not this pass's concern.
#[must_use]
pub fn validate_slide_ids(package: &Package, limits: &XmlLimits) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let Some((office_doc_name, tree)) = office_document_tree(package, limits) else {
        return diags;
    };
    if !has_direct_child_named(tree, tree.root_index(), b"sldIdLst") {
        return diags;
    }
    let mut lift_diags: Vec<Diagnostic> = Vec::new();
    let Some(lifted) = lift_presentation(tree, &office_doc_name, &mut lift_diags) else {
        return diags;
    };

    let mut seen_parts: Vec<String> = Vec::new();
    for entry in &lifted.slide_ids {
        let Some(rid) = entry.r_id.as_deref() else {
            // No `r:id` at all -- an authoring anomaly ECMA forbids, and
            // there is no relationship id to name in either diagnostic
            // shape above, so this is its own, plainly-worded structural
            // complaint rather than a forced fit into one of them.
            diags.push(Diagnostic::InvalidStructure {
                detail: format!("{office_doc_name}: p:sldId missing r:id (DM-A2 step 1)"),
            });
            continue;
        };
        let target = package
            .rel_graph()
            .edge(&office_doc_name, rid)
            .and_then(|edge| edge.navigable_target());
        match target {
            None => {
                diags.push(Diagnostic::BrokenReference {
                    source: office_doc_name.clone(),
                    id: rid.to_string(),
                    target: package
                        .rel_graph()
                        .edge(&office_doc_name, rid)
                        .map(|edge| edge.target_raw.clone())
                        .unwrap_or_default(),
                });
            }
            Some(part_name) => {
                if seen_parts.iter().any(|p| p == part_name) {
                    diags.push(Diagnostic::DuplicateSlideReference {
                        office_document: office_doc_name.clone(),
                        part: part_name.to_string(),
                    });
                } else {
                    seen_parts.push(part_name.to_string());
                }
            }
        }
    }
    diags
}

/// Relationship-type URI suffixes IO-A1's edges use to find a slide's
/// layout and a layout's master — the exact same strings
/// `crate::render::{SLIDE_LAYOUT_REL_SUFFIX,SLIDE_MASTER_REL_SUFFIX}` use,
/// duplicated here (both `const`s are private to that module, and this
/// crate's own established pattern — see this module's `build_zip` test
/// helper vs. `xenon-model`'s identical one — already accepts small,
/// genuinely-shared-in-spirit-only helpers being duplicated per call site
/// rather than threading a new shared-utility module through for two
/// string literals) rather than made `pub(crate)` and imported, since
/// `render.rs` was a live, actively-growing concurrent instance's own file
/// at the time this function was written (see `docs/PROGRESS.md`'s own
/// concurrency note) and this function deliberately touches nothing in it.
const SLIDE_LAYOUT_REL_SUFFIX: &str = "/slideLayout";
const SLIDE_MASTER_REL_SUFFIX: &str = "/slideMaster";

/// First edge from `source` whose relationship type ends in `suffix`
/// (Transitional/Strict URI bases share this leaf segment) — the same
/// "first matching edge, not necessarily the only one" recipe
/// `crate::render::find_rel_target` already uses, kept here instead of
/// imported (that function is private and returns only the resolved
/// target *name*, discarding the edge's own `id`/`target_raw` — this
/// module's diagnostics need those two fields too, to name exactly which
/// relationship id and which authored target string a `BrokenReference`
/// is about).
fn find_rel_edge<'p>(
    package: &'p Package,
    source: &str,
    suffix: &str,
) -> Option<&'p xenon_model::rels::RelEdge> {
    package
        .rel_graph()
        .edges_from(source)
        .into_iter()
        .find(|e| e.type_uri.ends_with(suffix))
}

/// SPEC-01 Algorithm DM-A2 step 2: "For each slide: verify `layout_ref`
/// and layout's `master_ref` resolvability (diagnose, retain)." Same scope
/// posture [`validate_slide_ids`] already documents for step 1 (this crate
/// has no typed `Slide`/`SlideLayout` object-graph entity yet — "resolves"
/// here means the same rel-graph edge resolution [`crate::render`]'s own
/// placeholder-chain lookup already performs at render time, not a typed
/// `Ref<SlideLayout>` field read).
///
/// Two rel-graph lookups per slide, chained: `source` = the slide part's
/// own name for the layout check; `source` = the *resolved* layout part's
/// own name for the master check. Each of the two lookups can fail two
/// distinct ways, deliberately given two distinct diagnostic shapes (a
/// judgment call, not asserted as the only defensible reading, following
/// the same "pick the closest field-shape fit" precedent
/// [`Diagnostic::DuplicateSlideReference`]'s own doc comment already
/// states for a different DM-A2 anomaly):
///
/// - **no edge of the required relationship type exists at all** on the
///   source part's own rels — there is no relationship id or authored
///   target string to name, so this reuses [`validate_slide_ids`]'s own
///   "nothing to point at" precedent ([`Diagnostic::InvalidStructure`],
///   the same variant that case's own missing-`r:id` anomaly uses);
/// - **the edge exists but its target does not resolve** (dangling,
///   self-loop, or external) — [`Diagnostic::BrokenReference`]'s own
///   documented meaning exactly ("internal target absent or
///   unresolvable... the edge is retained and round-trips"), naming the
///   real relationship id and authored target string.
///
/// A layout referenced by more than one slide has its own master-edge
/// checked only once (deduplicated by resolved layout part name) — the
/// master edge lives on the layout part, not the slide, so re-checking it
/// per slide would only ever repeat the identical verdict; the layout
/// *edge* itself (which does live on each slide's own rels) is still
/// checked once per slide, never deduplicated, since two slides could
/// each author their own, independently broken or healthy, layout edge
/// even when both happen to name the same target.
///
/// Returns an empty `Vec` when [`slide_order`] itself returns `None`
/// (nothing to check — the same "IO-level anomaly, not this pass's
/// concern" posture [`validate_slide_ids`] already takes).
#[must_use]
pub fn validate_slide_layout_master_refs(package: &Package, limits: &XmlLimits) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let Some(slides) = slide_order(package, limits) else {
        return diags;
    };

    let mut checked_layouts: Vec<String> = Vec::new();
    for slide in &slides {
        let layout_name = match find_rel_edge(package, slide, SLIDE_LAYOUT_REL_SUFFIX) {
            None => {
                diags.push(Diagnostic::InvalidStructure {
                    detail: format!("{slide}: no p:sldLayout relationship found (DM-A2 step 2)"),
                });
                continue;
            }
            Some(edge) => match edge.navigable_target() {
                Some(name) => name.to_string(),
                None => {
                    diags.push(Diagnostic::BrokenReference {
                        source: slide.clone(),
                        id: edge.id.clone(),
                        target: edge.target_raw.clone(),
                    });
                    continue;
                }
            },
        };

        if checked_layouts.contains(&layout_name) {
            continue;
        }
        checked_layouts.push(layout_name.clone());

        match find_rel_edge(package, &layout_name, SLIDE_MASTER_REL_SUFFIX) {
            None => {
                diags.push(Diagnostic::InvalidStructure {
                    detail: format!(
                        "{layout_name}: no p:sldMaster relationship found (DM-A2 step 2)"
                    ),
                });
            }
            Some(edge) => {
                if edge.navigable_target().is_none() {
                    diags.push(Diagnostic::BrokenReference {
                        source: layout_name.clone(),
                        id: edge.id.clone(),
                        target: edge.target_raw.clone(),
                    });
                }
            }
        }
    }
    diags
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

// -------------------------------------------------------- typed object-graph entities
//
// The first slice of the "no ObjectIds, no Slide/Master/NotesMaster
// object-graph entities" gap `docs/PROGRESS.md`'s own Next list has named
// since early in this project's history (see `xenon_model::lift`'s own
// module doc comment and `check_duplicate_placeholder_idx`'s doc comment
// for the established "DM-A2 steps 1-2 need a graph this crate doesn't
// model yet" scope language this continues). Deliberately narrow: each
// entity below is exactly an [`ObjectId`] plus the part name
// `slide_order`/`master_order`/`notes_master_part` already resolve —
// nothing else. No shapes, no full DM-A2 validation wired to these types.
// Those remain the still-open, larger remainder of this same ticket.
//
// **Round 3 adds [`NotesSlide`] and wires [`Slide::notes_ref`]** (the
// "no notes link" gap this section's own doc comment used to name —
// confirmed absent by grepping the whole workspace for `notesSlide` before
// starting: the only hits outside this run's own diff are
// `xenon_model::lift`'s own `p:notesMasterIdLst` mining, which is a
// presentation-level master list, not the per-slide `p:notesSlide`
// relationship SPEC-01's `Slide.notes: Option<NotesSlideId>` field names).
// `NotesSlide` follows the identical narrow shape `SlideLayout`/
// `SlideMaster`/`NotesMaster`/`Theme` already established (`id` +
// `part_name`, nothing else), resolved via the same [`find_rel_edge`]
// recipe [`typed_layout_ref_for_slide`]/[`typed_theme_for_master`] already
// use, applied to a slide's own `p:notesSlide` edge instead — see
// [`typed_notes_ref_for_slide`] below.
//
// **Round 2 adds [`Theme`] and wires [`typed_theme_by_master`]** (the
// `theme_by_master` gap this section's own doc comment used to name —
// confirmed absent by grepping the whole workspace for `theme_by_master`
// before starting: the one hit outside this run's own diff is
// `xenon_model::tree`'s own doc comment naming it as future work, not a
// definition). SPEC-01's "Core model types" pseudocode sketches
// `theme_by_master: Map<MasterId, ThemeId>` as an `indexmap`; this crate
// has no `indexmap` dependency (an unapproved intake per `docs/PROGRESS.md`'s
// own "each need their own intake round" note) and doesn't need one —
// `Vec<(SlideMaster, Option<Theme>)>` in master document order already
// satisfies DM-REQ-14's actual requirement ("must be `Vec` or an ordered
// map keyed by `ObjectId` byte order"; a `Vec` trivially qualifies) without
// a new third-party dependency. `Theme` follows the identical narrow shape
// `SlideLayout`/`SlideMaster`/`NotesMaster` already established (`id` +
// `part_name`, nothing else), resolved via the same [`find_rel_edge`]
// recipe as [`typed_layout_ref_for_slide`], applied to each master's own
// `p:theme` relationship edge instead of a slide's `p:sldLayout` edge — see
// [`typed_theme_for_master`]/[`typed_theme_by_master`] below.
//
// **This run adds [`SlideLayout`] and wires [`Slide::layout_ref`]** (the
// exact two items this section's own doc comment used to name first in
// its "still open" list: "no `layout_ref`" / no `SlideLayout` type
// anywhere in the codebase at all, confirmed by grepping every crate for
// `SlideLayout` before starting — zero hits outside this run's own diff).
// `SlideLayout` follows the identical narrow shape `SlideMaster`/
// `NotesMaster` already established (`id` + `part_name`, nothing else —
// no `master_ref`, no shapes): resolving a layout's *own* `p:sldMaster`
// edge is [`validate_slide_layout_master_refs`]'s job already (DM-A2 step
// 2), not this type's; folding that into `SlideLayout` itself is future
// work, same "narrow slice, not the whole ticket" discipline this section
// has followed every time before. `Slide::layout_ref` is resolved via the
// exact same rel-graph technique [`validate_slide_layout_master_refs`]
// already uses per slide (`find_rel_edge(package, slide_part_name,
// SLIDE_LAYOUT_REL_SUFFIX)`), reused rather than duplicated — see
// [`typed_layout_ref_for_slide`] below.
//
// **Bare `ObjectId`, not a per-kind newtype**: `specs/spec01.tex`'s own
// "Core model types" pseudocode sketches `Slide`/`MasterId`/
// `NotesMasterId` as distinct type *names*, but that sketch is pseudocode
// only — it never defines any of them as a concrete Rust struct, and is
// explicitly non-normative on this exact point (confirmed by grepping
// every `specNN.tex` file in this repo for a real struct definition of
// any of those names: zero hits). This codebase's own real, consistent
// precedent — shape ids, run ids, and paragraph ids are all bare
// [`ObjectId`] everywhere else, distinguished by field name/context, never
// by a per-kind wrapper type (see `xenon_model::object_id`) — is the one
// followed here instead: `Slide`/`SlideMaster`/`NotesMaster` each carry a
// plain `id: ObjectId` field, not a `SlideId`/`MasterId`/`NotesMasterId`
// wrapper type. A deliberate divergence from the spec's own pseudocode
// naming, stated plainly rather than silently.

/// One entry of a presentation's own slide list, now identity-bearing
/// (closes the "no ObjectIds ... no Slide ... object-graph entities" gap
/// `docs/PROGRESS.md`'s own Next list has named since early in this
/// project — see this module's own doc comment for the full account), and
/// now also carrying a real, resolved [`layout_ref`](Slide::layout_ref)
/// (SPEC-01 `Slide.layout_ref`, a prior round's own addition) **and now a
/// real, resolved [`notes_ref`](Slide::notes_ref)** (SPEC-01 `Slide.notes:
/// Option<NotesSlideId>`, this round's own addition — see the
/// section-level doc comment above). Still deliberately narrow beyond
/// that: id + part name + layout_ref + notes_ref, nothing else — no
/// shapes. Those remain the still-open, larger part of this same ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slide {
    pub id: ObjectId,
    pub part_name: String,
    /// The slide's own resolved slide-layout entity (SPEC-01
    /// `Slide.layout_ref: Ref<SlideLayout>`), or `None` when it cannot be
    /// resolved. SPEC-01's field table calls this field "required; may
    /// dangle" — three real, distinct reasons collapse to the same `None`
    /// here rather than each getting its own variant (no `p:sldLayout`
    /// relationship edge at all on the slide's own rels; an edge that
    /// exists but whose target is dangling/a self-loop/external; the
    /// officeDocument/slide rels failing to resolve at all) — the same
    /// "don't fabricate, don't distinguish absence reasons a caller has no
    /// use for" posture [`notes_master_part`]'s own doc comment already
    /// establishes for this module's other `Option`-typed resolutions. A
    /// caller that needs to tell those apart still has
    /// [`validate_slide_layout_master_refs`] (DM-A2 step 2), which reports
    /// each anomaly shape with its own [`Diagnostic`] variant.
    pub layout_ref: Option<SlideLayout>,
    /// The slide's own resolved notes-slide entity (SPEC-01 `Slide.notes:
    /// Option<NotesSlideId>`), or `None` when the slide authors no
    /// `p:notesSlide` relationship at all (the overwhelming common case —
    /// most real slides carry no speaker notes) or the edge exists but its
    /// target does not resolve (dangling/self-loop/external). Unlike
    /// `layout_ref`, SPEC-01's own field table gives this field no
    /// "required; may dangle" language — a slide legitimately has zero
    /// notes slides, so `None` here is not itself an anomaly the way a
    /// dangling `layout_ref` is; see [`typed_notes_ref_for_slide`]'s own
    /// doc comment for the exact resolution recipe.
    pub notes_ref: Option<NotesSlide>,
}

/// One entry of a presentation's own slide-master list, now
/// identity-bearing (closes the "no ObjectIds ... no ... Master ...
/// object-graph entities" gap `docs/PROGRESS.md`'s own Next list has named
/// since early in this project — see this module's own doc comment for the
/// full account). Deliberately narrow: id + the part name [`master_order`]
/// already resolves, nothing else — no shapes. Its own resolved [`Theme`]
/// (SPEC-01 `theme_by_master`) is looked up separately by
/// [`typed_theme_by_master`] rather than stored inline on this struct, to
/// keep [`typed_master_order`] (used wherever only the master identity is
/// needed) from paying for a rel-graph lookup its callers may not want.
/// Those remain the still-open, larger part of this same ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideMaster {
    pub id: ObjectId,
    pub part_name: String,
}

/// The presentation's own single optional notes-master entry, now
/// identity-bearing (closes the "no ObjectIds ... no ... NotesMaster ...
/// object-graph entities" gap `docs/PROGRESS.md`'s own Next list has named
/// since early in this project — see this module's own doc comment for the
/// full account). Deliberately narrow: id + the part name
/// [`notes_master_part`] already resolves, nothing else. Those remain the
/// still-open, larger part of this same ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesMaster {
    pub id: ObjectId,
    pub part_name: String,
}

/// One slide's own resolved slide-layout entity (SPEC-01 `SlideLayout`,
/// this run's new type — see the section-level doc comment above for why
/// no `SlideLayout` type existed anywhere in this codebase before this
/// run). Deliberately narrow, the identical shape [`SlideMaster`]/
/// [`NotesMaster`] already established: id + the part name a slide's own
/// `p:sldLayout` relationship edge resolves to, nothing else — no
/// `master_ref` of its own (that resolvability check is
/// [`validate_slide_layout_master_refs`]'s job, DM-A2 step 2), no shapes.
/// Those remain the still-open, larger part of this same ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideLayout {
    pub id: ObjectId,
    pub part_name: String,
}

/// Resolve `slide_part_name`'s own `p:sldLayout` relationship edge to a
/// typed [`SlideLayout`] — the real resolution step behind
/// [`Slide::layout_ref`]. Reuses [`find_rel_edge`] (already shared with
/// [`validate_slide_layout_master_refs`]'s own per-slide layout-edge
/// lookup) rather than re-walking the rel graph a third way; `None` when
/// the slide has no `p:sldLayout`-typed edge at all, or the edge exists
/// but its target does not resolve (dangling/self-loop/external) — see
/// [`Slide::layout_ref`]'s own doc comment for why those two distinct
/// reasons are not told apart at this type's level.
fn typed_layout_ref_for_slide(package: &Package, slide_part_name: &str) -> Option<SlideLayout> {
    let edge = find_rel_edge(package, slide_part_name, SLIDE_LAYOUT_REL_SUFFIX)?;
    let target = edge.navigable_target()?;
    Some(SlideLayout {
        id: ObjectId::derive_part(target),
        part_name: target.to_string(),
    })
}

// ---------------------------------------------------------------- notes_ref

/// Relationship-type URI suffix IO-A1's edges use to find a slide's own
/// notes-slide part — same "shared literal, duplicated per call site
/// rather than threading a new shared-utility module through" posture
/// [`SLIDE_LAYOUT_REL_SUFFIX`]/[`SLIDE_MASTER_REL_SUFFIX`]/
/// [`THEME_REL_SUFFIX`]'s own doc comments already state. Distinct from
/// `p:notesMasterIdLst`'s own presentation-level `p:notesMaster`
/// relationship ([`notes_master_part`]/[`NotesMaster`] above, resolved from
/// the officeDocument part's own rels): this is the *per-slide*
/// `p:notesSlide` edge (SPEC-01's `Slide.notes: Option<NotesSlideId>`),
/// authored on the SLIDE part's own rels instead.
const NOTES_SLIDE_REL_SUFFIX: &str = "/notesSlide";

/// One slide's own optional notes-slide entry (SPEC-01 `Slide.notes:
/// Option<NotesSlideId>` — this round's new type; see the section-level doc
/// comment above for why no such link existed anywhere in this codebase
/// before this round, confirmed by grepping the whole workspace for
/// `notesSlide` before starting: zero hits outside `xenon_model::lift`'s own
/// raw-XML `p:notesMasterIdLst` mining, which is presentation-level, not
/// per-slide). Deliberately narrow, the identical shape [`SlideLayout`]/
/// [`SlideMaster`]/[`NotesMaster`]/[`Theme`] already established: id + the
/// part name a slide's own `p:notesSlide` relationship edge resolves to,
/// nothing else — no `TextBody`, no cross-link to the presentation's own
/// [`NotesMaster`] (SPEC-01's own field table names no such field on this
/// type; a notes slide's own notes-master ancestry, if ever modeled, is a
/// distinct, larger ticket than this narrow slice).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesSlide {
    pub id: ObjectId,
    pub part_name: String,
}

/// Resolve `slide_part_name`'s own `p:notesSlide` relationship edge to a
/// typed [`NotesSlide`] — the real resolution step behind
/// [`Slide::notes_ref`]. Reuses [`find_rel_edge`] (already shared by
/// [`typed_layout_ref_for_slide`], [`typed_theme_for_master`], and
/// [`validate_slide_layout_master_refs`]) rather than re-walking the rel
/// graph a fifth way; `None` when the slide has no `p:notesSlide`-typed edge
/// at all (the overwhelming common case — most real slides carry no speaker
/// notes), or the edge exists but its target does not resolve
/// (dangling/self-loop/external) — see [`Slide::notes_ref`]'s own doc
/// comment for why those two distinct reasons are not told apart at this
/// type's level, the same posture already established for `layout_ref`.
fn typed_notes_ref_for_slide(package: &Package, slide_part_name: &str) -> Option<NotesSlide> {
    let edge = find_rel_edge(package, slide_part_name, NOTES_SLIDE_REL_SUFFIX)?;
    let target = edge.navigable_target()?;
    Some(NotesSlide {
        id: ObjectId::derive_part(target),
        part_name: target.to_string(),
    })
}

/// Typed counterpart of [`slide_order`]: the same resolved part-name list,
/// each entry now carrying its own [`ObjectId`] (via
/// [`ObjectId::derive_part`] — see that method's own doc comment for why
/// this is a new, reasoned key-namespace extension rather than SPEC-01
/// §5.1's own cNvPr-scoped formula), its own resolved
/// [`layout_ref`](Slide::layout_ref) via [`typed_layout_ref_for_slide`],
/// **and now its own resolved [`notes_ref`](Slide::notes_ref)** via
/// [`typed_notes_ref_for_slide`] — each a real, independent rel-graph
/// lookup *per slide*, not a value copied from one slide onto the rest (a
/// real, plausible bug class for a `.map()` over a shared `package` —
/// this module's own sabotage-then-revert tests in `#[cfg(test)]` prove
/// exactly that for both fields: hard-coding every slide's `layout_ref`/
/// `notes_ref` to the *first* slide's own resolved value makes the
/// corresponding multi-slide "distinct per slide" test below fail for the
/// documented reason). Otherwise a thin wrapper, not a reimplementation —
/// [`slide_order`]'s own rel-graph walk and `None`-vs-`Some(vec![])`
/// semantics are reused as-is, unchanged.
#[must_use]
pub fn typed_slide_order(package: &Package, limits: &XmlLimits) -> Option<Vec<Slide>> {
    Some(
        slide_order(package, limits)?
            .into_iter()
            .map(|part_name| Slide {
                id: ObjectId::derive_part(&part_name),
                layout_ref: typed_layout_ref_for_slide(package, &part_name),
                notes_ref: typed_notes_ref_for_slide(package, &part_name),
                part_name,
            })
            .collect(),
    )
}

/// Typed counterpart of [`master_order`]: the same resolved part-name
/// list, each entry now carrying its own [`ObjectId`] (via
/// [`ObjectId::derive_part`]). A thin wrapper, not a reimplementation —
/// [`master_order`]'s own rel-graph walk and `None`-vs-`Some(vec![])`
/// semantics are reused as-is, unchanged.
#[must_use]
pub fn typed_master_order(package: &Package, limits: &XmlLimits) -> Option<Vec<SlideMaster>> {
    Some(
        master_order(package, limits)?
            .into_iter()
            .map(|part_name| SlideMaster {
                id: ObjectId::derive_part(&part_name),
                part_name,
            })
            .collect(),
    )
}

// ---------------------------------------------------------------- theme_by_master

/// Relationship-type URI suffix IO-A1's edges use to find a slide master's
/// own theme part — same "shared literal, duplicated per call site rather
/// than threading a new shared-utility module through" posture
/// [`SLIDE_LAYOUT_REL_SUFFIX`]/[`SLIDE_MASTER_REL_SUFFIX`]'s own doc comment
/// already states.
const THEME_REL_SUFFIX: &str = "/theme";

/// A slide master's own resolved theme entity (SPEC-01
/// `Presentation.theme_by_master: Map<MasterId, ThemeId>`, this run's new
/// type — see the section-level doc comment above for why no `Theme` type
/// existed anywhere in this codebase before this run, confirmed by
/// grepping every crate for `struct Theme` before starting: zero hits).
/// Deliberately narrow, the identical shape [`SlideLayout`]/[`SlideMaster`]/
/// [`NotesMaster`] already established: id + the part name a master's own
/// `p:theme` relationship edge resolves to, nothing else — no color scheme,
/// no font scheme (`xenon_core::theme::read_color_scheme` already owns
/// resolving a theme part's *contents*; this type only carries which theme
/// part a master points at, the identity-resolution half `theme_by_master`
/// actually asks for).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub id: ObjectId,
    pub part_name: String,
}

/// Resolve `master_part_name`'s own `p:theme` relationship edge to a typed
/// [`Theme`] — the real resolution step behind [`typed_theme_by_master`].
/// Reuses [`find_rel_edge`] (already shared by [`typed_layout_ref_for_slide`]
/// and [`validate_slide_layout_master_refs`]) rather than re-walking the rel
/// graph a fourth way; `None` when the master has no `p:theme`-typed edge at
/// all, or the edge exists but its target does not resolve
/// (dangling/self-loop/external) — every real ECMA-authored slide master
/// carries exactly one required `p:theme` edge, so a `None` here signals a
/// malformed or synthetic file, not a normal absence.
fn typed_theme_for_master(package: &Package, master_part_name: &str) -> Option<Theme> {
    let edge = find_rel_edge(package, master_part_name, THEME_REL_SUFFIX)?;
    let target = edge.navigable_target()?;
    Some(Theme {
        id: ObjectId::derive_part(target),
        part_name: target.to_string(),
    })
}

/// SPEC-01 `Presentation.theme_by_master`: every resolved [`SlideMaster`]
/// paired with its own resolved [`Theme`] (or `None` when that master's own
/// `p:theme` edge doesn't resolve — see [`typed_theme_for_master`]'s own
/// doc comment), in the same master document order [`typed_master_order`]
/// already returns.
///
/// **A `Vec`, not an `indexmap`-backed map**: SPEC-01's own "Core model
/// types" pseudocode sketches this field as `Map<MasterId, ThemeId> //
/// deterministic map (indexmap)`, but `indexmap` is not a dependency this
/// workspace has intake-approved yet (see `docs/decisions/dep-intake-*.md`
/// — no entry names it), and DM-REQ-14's own normative text only requires
/// "`Vec` or an ordered map keyed by `ObjectId` byte order" for any
/// output-affecting container — a `Vec` in the masters' own document order
/// satisfies that without a new third-party dependency. A caller that wants
/// "theme for master X" does an `O(n)` scan (masters number in the low
/// single digits in every real deck this project has scanned; see
/// [`master_order`]'s own doc comment), the same complexity trade-off
/// [`slide_order`]'s callers already accept for "part for slide N" lookups.
///
/// Each master's own theme edge is resolved **independently, per master**
/// (`typed_theme_for_master(package, &master.part_name)`), not copied from
/// one master onto the rest — a real, plausible bug class for a `.map()`
/// over a shared `package` (the exact same class [`typed_slide_order`]'s
/// own doc comment already names for `layout_ref`); this run's own
/// sabotage-then-revert test in this module's `#[cfg(test)]` proves exactly
/// that: hard-coding every master's theme to the *first* master's own
/// resolved theme makes the multi-master/multi-theme test below fail for
/// the documented reason.
///
/// Returns `None` under the same conditions [`typed_master_order`] does:
/// the officeDocument part/rels can't be resolved, or `p:sldMasterIdLst` is
/// structurally absent.
#[must_use]
pub fn typed_theme_by_master(
    package: &Package,
    limits: &XmlLimits,
) -> Option<Vec<(SlideMaster, Option<Theme>)>> {
    Some(
        typed_master_order(package, limits)?
            .into_iter()
            .map(|master| {
                let theme = typed_theme_for_master(package, &master.part_name);
                (master, theme)
            })
            .collect(),
    )
}

/// Typed counterpart of [`notes_master_part`]: the same resolved,
/// single-optional part name, now carrying its own [`ObjectId`] (via
/// [`ObjectId::derive_part`]). A thin wrapper, not a reimplementation —
/// [`notes_master_part`]'s own rel-graph walk and `None` semantics
/// (officeDocument/rels unresolvable, `p:notesMasterIdLst` absent/empty,
/// or its one child's `r:id` missing/unresolvable — all collapse to `None`
/// exactly as before) are reused as-is, unchanged.
#[must_use]
pub fn typed_notes_master(package: &Package, limits: &XmlLimits) -> Option<NotesMaster> {
    notes_master_part(package, limits).map(|part_name| NotesMaster {
        id: ObjectId::derive_part(&part_name),
        part_name,
    })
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

    // ------------------------------------------------- typed object-graph entities

    #[test]
    fn typed_slide_order_resolves_same_part_names_as_slide_order_with_correct_ids() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let limits = XmlLimits::default();

        let untyped = slide_order(&package, &limits).expect("sldIdLst resolves");
        let typed = typed_slide_order(&package, &limits).expect("sldIdLst resolves");

        assert_eq!(
            typed.len(),
            untyped.len(),
            "typed_slide_order must resolve the same count as slide_order"
        );
        for (slide, part_name) in typed.iter().zip(untyped.iter()) {
            assert_eq!(
                &slide.part_name, part_name,
                "typed_slide_order's own part_name must match slide_order's exactly"
            );
            // Independently recompute the expected id -- proves the
            // derivation is actually being applied, not just that some id
            // is present.
            assert_eq!(
                slide.id,
                ObjectId::derive_part(part_name),
                "Slide.id must be exactly ObjectId::derive_part(part_name)"
            );
        }

        // Two different slides in this multi-slide fixture must get two
        // different ids -- not all collapsing to the same value.
        let ids: Vec<ObjectId> = typed.iter().map(|s| s.id).collect();
        for i in 0..ids.len() {
            for j in (i + 1)..ids.len() {
                assert_ne!(
                    ids[i], ids[j],
                    "typed_slide_order entries {i} and {j} must have distinct ids"
                );
            }
        }
    }

    // ---------------------------------------------- SlideLayout / Slide.layout_ref

    #[test]
    fn typed_slide_order_resolves_layout_ref_on_real_three_slides_fixture() {
        // Real found file: all three slides author the same single
        // `ppt/slideLayouts/slideLayout1.xml` (confirmed by `unzip -l`
        // before writing this test -- this fixture has exactly one
        // slideLayout part). Proves layout_ref resolves to the real,
        // package-present layout on genuine file bytes, not just on a
        // synthetic fixture built for this test.
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let limits = XmlLimits::default();

        let typed = typed_slide_order(&package, &limits).expect("sldIdLst resolves");
        assert_eq!(typed.len(), 3);
        for slide in &typed {
            let layout = slide
                .layout_ref
                .as_ref()
                .unwrap_or_else(|| panic!("{}: layout_ref must resolve", slide.part_name));
            assert!(
                layout.part_name.ends_with("slideLayout1.xml"),
                "layout.part_name = {}",
                layout.part_name
            );
            assert!(
                package.part(&layout.part_name).is_some(),
                "resolved layout part {} must actually exist in the package",
                layout.part_name
            );
            assert_eq!(
                layout.id,
                ObjectId::derive_part(&layout.part_name),
                "SlideLayout.id must be exactly ObjectId::derive_part(part_name)"
            );
        }
    }

    #[test]
    fn typed_slide_order_resolves_layout_ref_on_real_minimal_fixture() {
        // A second, independent real fixture (one slide, not three) --
        // same "don't trust a single fixture's own numbering" discipline
        // this module's other real-fixture test pairs already follow.
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let limits = XmlLimits::default();

        let typed = typed_slide_order(&package, &limits).expect("sldIdLst resolves");
        assert_eq!(typed.len(), 1);
        let layout = typed[0]
            .layout_ref
            .as_ref()
            .expect("minimal.pptx's one slide must resolve a layout_ref");
        assert!(layout.part_name.ends_with("slideLayout1.xml"));
        assert!(package.part(&layout.part_name).is_some());
    }

    /// Two slides, each pointing at a **different**, real, resolvable
    /// `slideLayout` part -- the order/structure + anti-aliasing case
    /// none of the single-layout real fixtures above can exercise (every
    /// `corpus/00_smoke` fixture on disk today authors exactly one
    /// slideLayout part). This is the test that would catch a
    /// `.map()`-over-`package` bug that resolves every slide's
    /// `layout_ref` from the *first* slide's own edge instead of each
    /// slide's own -- confirmed for real below (not just asserted) by
    /// this run's own sabotage-then-revert pass.
    #[test]
    fn typed_slide_order_resolves_distinct_layout_ref_per_slide_not_aliased_to_the_first() {
        let zip = build_zip(&[
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", PRESENTATION_XML_2_SLIDES),
            (
                "ppt/_rels/presentation.xml.rels",
                PRESENTATION_RELS_2_SLIDES,
            ),
            ("ppt/slides/slide1.xml", BARE_SLIDE_XML),
            ("ppt/slides/_rels/slide1.xml.rels", SLIDE1_RELS_CLEAN),
            ("ppt/slides/slide2.xml", BARE_SLIDE_XML),
            ("ppt/slides/_rels/slide2.xml.rels", SLIDE4_RELS_CLEAN),
            ("ppt/slideLayouts/slideLayout1.xml", BARE_LAYOUT_XML),
            ("ppt/slideLayouts/slideLayout2.xml", BARE_LAYOUT_XML),
        ]);
        let package = Package::open(&zip, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let limits = XmlLimits::default();

        let typed = typed_slide_order(&package, &limits).expect("sldIdLst resolves");
        assert_eq!(typed.len(), 2);

        let layout0 = typed[0]
            .layout_ref
            .as_ref()
            .expect("slide1's own clean slideLayout edge must resolve");
        let layout1 = typed[1]
            .layout_ref
            .as_ref()
            .expect("slide2's own clean slideLayout edge must resolve");

        assert!(
            layout0.part_name.ends_with("slideLayout1.xml"),
            "typed[0].layout_ref.part_name = {}",
            layout0.part_name
        );
        assert!(
            layout1.part_name.ends_with("slideLayout2.xml"),
            "typed[1].layout_ref.part_name = {}",
            layout1.part_name
        );
        assert_ne!(
            layout0.part_name, layout1.part_name,
            "each slide must resolve its OWN authored layout, not both collapsing \
             onto the same (e.g. the first slide's) target"
        );
        assert_ne!(
            layout0.id, layout1.id,
            "distinct layout parts must get distinct ObjectIds"
        );
    }

    /// A `p:sldLayout` edge whose target is never a package member
    /// (dangling) -- `layout_ref` must be `None`, not fabricated.
    #[test]
    fn typed_slide_order_layout_ref_is_none_for_a_dangling_layout_edge() {
        let zip = build_zip(&[
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", PRESENTATION_XML_2_SLIDES),
            (
                "ppt/_rels/presentation.xml.rels",
                PRESENTATION_RELS_2_SLIDES,
            ),
            ("ppt/slides/slide1.xml", BARE_SLIDE_XML),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                SLIDE2_RELS_DANGLING_LAYOUT,
            ),
            ("ppt/slides/slide2.xml", BARE_SLIDE_XML),
            ("ppt/slides/_rels/slide2.xml.rels", SLIDE3_RELS_NO_LAYOUT),
        ]);
        let package = Package::open(&zip, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let limits = XmlLimits::default();

        let typed = typed_slide_order(&package, &limits).expect("sldIdLst resolves");
        assert_eq!(typed.len(), 2);
        assert_eq!(
            typed[0].layout_ref, None,
            "slide1's own slideLayout edge is dangling -- layout_ref must be None"
        );
        assert_eq!(
            typed[1].layout_ref, None,
            "slide2 has no slideLayout-typed relationship at all -- layout_ref must be None"
        );
    }

    // -------------------------------------------------- Slide.notes_ref

    const BARE_NOTES_SLIDE_XML: &[u8] =
        br#"<p:notes xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;

    /// slide1: a clean `slideLayout` edge plus a clean `notesSlide` edge to
    /// `notesSlide1.xml`.
    const SLIDE1_RELS_WITH_NOTES1: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide1.xml"/>
</Relationships>"#;

    /// slide2: a clean `slideLayout` edge (same target as slide1's own)
    /// plus a clean `notesSlide` edge to a **different** target,
    /// `notesSlide2.xml`.
    const SLIDE2_RELS_WITH_NOTES2: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide2.xml"/>
</Relationships>"#;

    /// slide1 (reused for the dangling case): a clean `slideLayout` edge
    /// plus a `notesSlide` edge whose target is never a package member.
    const SLIDE1_RELS_DANGLING_NOTES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlideMissing.xml"/>
</Relationships>"#;

    /// None of this repo's own `corpus/00_smoke` fixtures author a
    /// `p:notesSlide` relationship on any slide (confirmed by inspecting
    /// each fixture's own `ppt/slides/_rels/*.rels` before writing this
    /// test) -- `notes_ref` must be `None`, not fabricated, on every slide
    /// of every fixture. The real presence case is proven separately, on a
    /// real found file, by `crates/xenon-core/tests/presentation_e2e.rs`
    /// (same file-disjoint-from-Test_Examples-dependent-hermetic-skip-tests
    /// posture that file's own doc comment already establishes).
    #[test]
    fn typed_slide_order_notes_ref_is_none_on_real_fixtures_without_notesslide() {
        for fixture in ["three-slides.pptx", "minimal.pptx", "one-title.pptx"] {
            let bytes = fs::read(corpus_path(fixture)).expect("read fixture");
            let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
                .expect("package opens");
            let limits = XmlLimits::default();
            let typed = typed_slide_order(&package, &limits).expect("sldIdLst resolves");
            assert!(
                !typed.is_empty(),
                "{fixture}: must resolve at least one slide"
            );
            for slide in &typed {
                assert_eq!(
                    slide.notes_ref, None,
                    "{fixture}: {} authors no p:notesSlide relationship -- \
                     notes_ref must be None",
                    slide.part_name
                );
            }
        }
    }

    /// Two slides, each pointing at a **different**, real, resolvable
    /// `notesSlide` part -- the order/structure + anti-aliasing case none
    /// of the real-fixture test above (all `None`) can exercise. Mirrors
    /// `typed_slide_order_resolves_distinct_layout_ref_per_slide_not_aliased_to_the_first`'s
    /// own structure/aliasing discipline, for `notes_ref` instead of
    /// `layout_ref`. This is the test a `.map()`-over-`package` bug that
    /// resolves every slide's `notes_ref` from the *first* slide's own
    /// edge would fail -- confirmed for real by this run's own
    /// sabotage-then-revert pass.
    #[test]
    fn typed_slide_order_resolves_distinct_notes_ref_per_slide_not_aliased_to_the_first() {
        let zip = build_zip(&[
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", PRESENTATION_XML_2_SLIDES),
            (
                "ppt/_rels/presentation.xml.rels",
                PRESENTATION_RELS_2_SLIDES,
            ),
            ("ppt/slides/slide1.xml", BARE_SLIDE_XML),
            ("ppt/slides/_rels/slide1.xml.rels", SLIDE1_RELS_WITH_NOTES1),
            ("ppt/slides/slide2.xml", BARE_SLIDE_XML),
            ("ppt/slides/_rels/slide2.xml.rels", SLIDE2_RELS_WITH_NOTES2),
            ("ppt/slideLayouts/slideLayout1.xml", BARE_LAYOUT_XML),
            ("ppt/notesSlides/notesSlide1.xml", BARE_NOTES_SLIDE_XML),
            ("ppt/notesSlides/notesSlide2.xml", BARE_NOTES_SLIDE_XML),
        ]);
        let package = Package::open(&zip, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let limits = XmlLimits::default();

        let typed = typed_slide_order(&package, &limits).expect("sldIdLst resolves");
        assert_eq!(typed.len(), 2);

        let notes0 = typed[0]
            .notes_ref
            .as_ref()
            .expect("slide1's own clean notesSlide edge must resolve");
        let notes1 = typed[1]
            .notes_ref
            .as_ref()
            .expect("slide2's own clean notesSlide edge must resolve");

        assert!(
            notes0.part_name.ends_with("notesSlide1.xml"),
            "typed[0].notes_ref.part_name = {}",
            notes0.part_name
        );
        assert!(
            notes1.part_name.ends_with("notesSlide2.xml"),
            "typed[1].notes_ref.part_name = {}",
            notes1.part_name
        );
        assert_ne!(
            notes0.part_name, notes1.part_name,
            "each slide must resolve its OWN authored notes slide, not both \
             collapsing onto the same (e.g. the first slide's) target"
        );
        assert_ne!(
            notes0.id, notes1.id,
            "distinct notes-slide parts must get distinct ObjectIds"
        );

        // Both slides also still resolve the SAME shared layout correctly
        // -- proves notes_ref's own resolution doesn't clobber layout_ref,
        // wired independently in the same typed_slide_order pass.
        assert!(typed[0]
            .layout_ref
            .as_ref()
            .expect("slide1's own layout edge must also resolve")
            .part_name
            .ends_with("slideLayout1.xml"));
        assert!(typed[1]
            .layout_ref
            .as_ref()
            .expect("slide2's own layout edge must also resolve")
            .part_name
            .ends_with("slideLayout1.xml"));
    }

    /// A `p:notesSlide` edge whose target is never a package member
    /// (dangling), and a second slide with no `notesSlide`-typed
    /// relationship at all -- `notes_ref` must be `None` in both cases,
    /// not fabricated. Mirrors
    /// `typed_slide_order_layout_ref_is_none_for_a_dangling_layout_edge`'s
    /// own two-anomaly-shapes-in-one-package style.
    #[test]
    fn typed_slide_order_notes_ref_is_none_for_a_dangling_or_absent_notes_edge() {
        let zip = build_zip(&[
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", PRESENTATION_XML_2_SLIDES),
            (
                "ppt/_rels/presentation.xml.rels",
                PRESENTATION_RELS_2_SLIDES,
            ),
            ("ppt/slides/slide1.xml", BARE_SLIDE_XML),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                SLIDE1_RELS_DANGLING_NOTES,
            ),
            ("ppt/slides/slide2.xml", BARE_SLIDE_XML),
            ("ppt/slides/_rels/slide2.xml.rels", SLIDE1_RELS_CLEAN),
        ]);
        let package = Package::open(&zip, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let limits = XmlLimits::default();

        let typed = typed_slide_order(&package, &limits).expect("sldIdLst resolves");
        assert_eq!(typed.len(), 2);
        assert_eq!(
            typed[0].notes_ref, None,
            "slide1's own notesSlide edge is dangling -- notes_ref must be None"
        );
        assert_eq!(
            typed[1].notes_ref, None,
            "slide2 has no notesSlide-typed relationship at all -- notes_ref must be None"
        );
    }

    #[test]
    fn typed_master_order_resolves_same_part_names_as_master_order_with_correct_ids() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let limits = XmlLimits::default();

        let untyped = master_order(&package, &limits).expect("sldMasterIdLst resolves");
        let typed = typed_master_order(&package, &limits).expect("sldMasterIdLst resolves");

        assert_eq!(typed.len(), untyped.len());
        for (master, part_name) in typed.iter().zip(untyped.iter()) {
            assert_eq!(&master.part_name, part_name);
            assert_eq!(master.id, ObjectId::derive_part(part_name));
        }
    }

    // --------------------------------------------------------- theme_by_master

    /// Real found files: every `corpus/00_smoke` fixture's own single
    /// `slideMaster1.xml` carries a real, resolving `p:theme` edge to
    /// `theme1.xml` (confirmed by inspecting each fixture's own
    /// `ppt/slideMasters/_rels/slideMaster1.xml.rels` before writing this
    /// test — all four author exactly that edge). Two independent real
    /// fixtures, the same "don't trust a single fixture's own numbering"
    /// discipline this file's other real-fixture test pairs already
    /// follow.
    #[test]
    fn typed_theme_by_master_resolves_real_theme_on_three_slides_and_minimal_fixtures() {
        for fixture in ["three-slides.pptx", "minimal.pptx"] {
            let bytes = fs::read(corpus_path(fixture)).expect("read fixture");
            let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
                .expect("package opens");
            let limits = XmlLimits::default();

            let pairs = typed_theme_by_master(&package, &limits).expect("sldMasterIdLst resolves");
            assert_eq!(pairs.len(), 1, "{fixture} has exactly one slide master");
            let (master, theme) = &pairs[0];
            assert!(
                master.part_name.ends_with("slideMaster1.xml"),
                "{fixture}: master.part_name = {}",
                master.part_name
            );
            let theme = theme
                .as_ref()
                .unwrap_or_else(|| panic!("{fixture}: master's own theme edge must resolve"));
            assert!(
                theme.part_name.ends_with("theme1.xml"),
                "{fixture}: theme.part_name = {}",
                theme.part_name
            );
            assert!(
                package.part(&theme.part_name).is_some(),
                "{fixture}: resolved theme part {} must actually exist in the package",
                theme.part_name
            );
            assert_eq!(
                theme.id,
                ObjectId::derive_part(&theme.part_name),
                "{fixture}: Theme.id must be exactly ObjectId::derive_part(part_name)"
            );
        }
    }

    const BARE_THEME_XML: &[u8] =
        br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t"/>"#;

    /// slideMaster1's own clean, fully-resolving `theme` edge.
    const MASTER1_RELS_THEME1: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

    /// slideMaster2's own clean, fully-resolving `theme` edge, pointing at
    /// a **different** theme part than [`MASTER1_RELS_THEME1`].
    const MASTER2_RELS_THEME2: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme2.xml"/>
</Relationships>"#;

    /// slideMaster3: rels part present, but with no `theme`-typed
    /// relationship at all.
    const MASTER3_RELS_NO_THEME: &[u8] =
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"#;

    /// slideMaster4's own `theme` edge, dangling (never a package member).
    const MASTER4_RELS_DANGLING_THEME: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/themeMissing.xml"/>
</Relationships>"#;

    const PRESENTATION_XML_4_MASTERS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldMasterIdLst>
    <p:sldMasterId id="2147483648" r:id="rId2"/>
    <p:sldMasterId id="2147483649" r:id="rId3"/>
    <p:sldMasterId id="2147483650" r:id="rId4"/>
    <p:sldMasterId id="2147483651" r:id="rId5"/>
  </p:sldMasterIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
</p:presentation>"#;

    const PRESENTATION_RELS_4_MASTERS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster2.xml"/>
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster3.xml"/>
  <Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster4.xml"/>
</Relationships>"#;

    /// Four masters in one synthetic package, each exercising a distinct
    /// `theme_by_master` anomaly shape (mirroring
    /// `validate_slide_layout_master_refs_reports_all_four_anomaly_shapes`'s
    /// own "one package, every case, independently attributable" style):
    /// master1 -> theme1 (clean); master2 -> theme2 (clean, *different*
    /// target than master1's own); master3 has no theme edge at all;
    /// master4's own theme edge is dangling.
    #[test]
    fn typed_theme_by_master_resolves_order_structure_and_anomaly_shapes() {
        let zip = build_zip(&[
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", PRESENTATION_XML_4_MASTERS),
            (
                "ppt/_rels/presentation.xml.rels",
                PRESENTATION_RELS_4_MASTERS,
            ),
            ("ppt/slideMasters/slideMaster1.xml", BARE_MASTER_XML),
            (
                "ppt/slideMasters/_rels/slideMaster1.xml.rels",
                MASTER1_RELS_THEME1,
            ),
            ("ppt/slideMasters/slideMaster2.xml", BARE_MASTER_XML),
            (
                "ppt/slideMasters/_rels/slideMaster2.xml.rels",
                MASTER2_RELS_THEME2,
            ),
            ("ppt/slideMasters/slideMaster3.xml", BARE_MASTER_XML),
            (
                "ppt/slideMasters/_rels/slideMaster3.xml.rels",
                MASTER3_RELS_NO_THEME,
            ),
            ("ppt/slideMasters/slideMaster4.xml", BARE_MASTER_XML),
            (
                "ppt/slideMasters/_rels/slideMaster4.xml.rels",
                MASTER4_RELS_DANGLING_THEME,
            ),
            ("ppt/theme/theme1.xml", BARE_THEME_XML),
            ("ppt/theme/theme2.xml", BARE_THEME_XML),
        ]);
        let package = Package::open(&zip, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let limits = XmlLimits::default();

        let pairs = typed_theme_by_master(&package, &limits).expect("sldMasterIdLst resolves");
        assert_eq!(pairs.len(), 4, "all four masters must appear, none dropped");

        // ---- order/structure: entries come back in document order, not
        // some incidental (e.g. hash) order.
        assert!(pairs[0].0.part_name.ends_with("slideMaster1.xml"));
        assert!(pairs[1].0.part_name.ends_with("slideMaster2.xml"));
        assert!(pairs[2].0.part_name.ends_with("slideMaster3.xml"));
        assert!(pairs[3].0.part_name.ends_with("slideMaster4.xml"));

        // ---- master1/master2: each resolves its OWN distinct theme, not
        // both aliased onto the same (e.g. the first master's) target.
        let theme1 = pairs[0]
            .1
            .as_ref()
            .expect("master1's own clean theme edge must resolve");
        let theme2 = pairs[1]
            .1
            .as_ref()
            .expect("master2's own clean theme edge must resolve");
        assert!(
            theme1.part_name.ends_with("theme1.xml"),
            "{}",
            theme1.part_name
        );
        assert!(
            theme2.part_name.ends_with("theme2.xml"),
            "{}",
            theme2.part_name
        );
        assert_ne!(
            theme1.part_name, theme2.part_name,
            "each master must resolve its OWN authored theme, not both collapsing \
             onto the same (e.g. the first master's) target"
        );
        assert_ne!(
            theme1.id, theme2.id,
            "distinct theme parts must get distinct ObjectIds"
        );

        // ---- master3: no theme-typed relationship at all -> None, not
        // fabricated.
        assert_eq!(
            pairs[2].1, None,
            "master3 has no theme relationship at all -- theme must be None"
        );
        // ---- master4: theme edge exists but is dangling -> None, not
        // fabricated.
        assert_eq!(
            pairs[3].1, None,
            "master4's own theme edge is dangling -- theme must be None"
        );
    }

    #[test]
    fn typed_notes_master_is_none_when_notesmasteridlst_is_structurally_absent() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        assert_eq!(typed_notes_master(&package, &XmlLimits::default()), None);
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

    // ---------------------------------------- DM-A2 step 1 (validate_slide_ids)

    #[test]
    fn validate_slide_ids_is_empty_on_clean_three_slides_fixture() {
        // Three unique, all-resolvable p:sldId entries -- DM-A2 step 1 has
        // nothing to report.
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        assert_eq!(validate_slide_ids(&package, &XmlLimits::default()), vec![]);
    }

    #[test]
    fn validate_slide_ids_is_empty_on_minimal_single_slide_fixture() {
        // A second, independent clean fixture (one entry, not three) --
        // same "don't trust a single fixture's own numbering" discipline
        // `slide_order`'s own two tests already follow.
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        assert_eq!(validate_slide_ids(&package, &XmlLimits::default()), vec![]);
    }

    /// Stored-only ZIP builder — same shape as `xenon-model`'s own
    /// `tests/rel_graph.rs::build_zip` (duplicated rather than shared: a
    /// private per-crate test helper, not a library type, and the two
    /// crates' test binaries can't share source without a `tests/common`
    /// refactor neither needs for anything else).
    fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in members {
            let lho = u32::try_from(out.len()).expect("small archive");
            let size = u32::try_from(data.len()).expect("small member");
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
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
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
</Types>"#;

    const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    /// One real, resolvable slide (`rId2`); one duplicate of it (`rId3`,
    /// same target); one dangling entry whose rel row exists but whose
    /// target part is never a package member at all (`rId4`); one entry
    /// whose own `r:id` has no matching relationship row whatsoever
    /// (`rIdGhost`) -- the four DM-A2-step-1-relevant cases this test
    /// exercises together, each independently attributable in the
    /// resulting diagnostic list.
    const PRESENTATION_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId2"/>
    <p:sldId id="257" r:id="rId3"/>
    <p:sldId id="258" r:id="rId4"/>
    <p:sldId id="259" r:id="rIdGhost"/>
  </p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
</p:presentation>"#;

    const PRESENTATION_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slideMissing.xml"/>
</Relationships>"#;

    const SLIDE1_XML: &[u8] =
        br#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;

    #[test]
    fn validate_slide_ids_reports_duplicate_dangling_and_no_edge_entries() {
        let zip = build_zip(&[
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", PRESENTATION_XML),
            ("ppt/_rels/presentation.xml.rels", PRESENTATION_RELS),
            ("ppt/slides/slide1.xml", SLIDE1_XML),
        ]);
        let package = Package::open(&zip, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let diags = validate_slide_ids(&package, &XmlLimits::default());

        assert!(
            diags.iter().any(|d| matches!(
                d,
                Diagnostic::DuplicateSlideReference { part, .. }
                    if part.ends_with("slides/slide1.xml")
            )),
            "rId3 duplicates rId2's own slide1.xml target: {diags:?}"
        );
        assert!(
            diags.iter().any(|d| matches!(
                d,
                Diagnostic::BrokenReference { id, .. } if id == "rId4"
            )),
            "rId4's own rel row points at a part that is never a package member \
             (dangling): {diags:?}"
        );
        assert!(
            diags.iter().any(|d| matches!(
                d,
                Diagnostic::BrokenReference { id, .. } if id == "rIdGhost"
            )),
            "rIdGhost has no matching relationship row at all: {diags:?}"
        );
        // rId2 itself (the first, winning occurrence) must NOT be
        // reported as broken or duplicate -- only the anomalies are
        // diagnosed, never the one entry that resolved cleanly first.
        assert!(
            !diags.iter().any(|d| matches!(
                d,
                Diagnostic::BrokenReference { id, .. } if id == "rId2"
            )),
            "rId2 is the first, clean occurrence and must not be flagged: {diags:?}"
        );
        assert_eq!(
            diags.len(),
            3,
            "exactly the three anomalous entries: {diags:?}"
        );
    }

    // ------------------------- DM-A2 step 2 (validate_slide_layout_master_refs)

    #[test]
    fn validate_slide_layout_master_refs_is_empty_on_clean_three_slides_fixture() {
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        assert_eq!(
            validate_slide_layout_master_refs(&package, &XmlLimits::default()),
            vec![]
        );
    }

    #[test]
    fn validate_slide_layout_master_refs_is_empty_on_minimal_single_slide_fixture() {
        // Second, independent clean fixture -- same "don't trust a single
        // fixture's own numbering" discipline this file's other pairs of
        // real-fixture tests already follow.
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let package = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        assert_eq!(
            validate_slide_layout_master_refs(&package, &XmlLimits::default()),
            vec![]
        );
    }

    const PRESENTATION_XML_4_SLIDES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId2"/>
    <p:sldId id="257" r:id="rId3"/>
    <p:sldId id="258" r:id="rId4"/>
    <p:sldId id="259" r:id="rId5"/>
  </p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
</p:presentation>"#;

    const PRESENTATION_RELS_4_SLIDES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/>
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide3.xml"/>
  <Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide4.xml"/>
</Relationships>"#;

    const BARE_SLIDE_XML: &[u8] =
        br#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;
    const BARE_LAYOUT_XML: &[u8] =
        br#"<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;
    const BARE_MASTER_XML: &[u8] =
        br#"<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;

    /// slide1: a clean, fully-resolving `slideLayout` edge.
    const SLIDE1_RELS_CLEAN: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

    /// slide2: a `slideLayout` edge whose target is never a package member
    /// (dangling).
    const SLIDE2_RELS_DANGLING_LAYOUT: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayoutMissing.xml"/>
</Relationships>"#;

    /// slide3: rels part present, but with no `slideLayout`-typed
    /// relationship at all.
    const SLIDE3_RELS_NO_LAYOUT: &[u8] =
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"#;

    /// slide4: a clean `slideLayout` edge pointing at `slideLayout2.xml`
    /// (whose own `slideMaster` edge is the one under test below).
    const SLIDE4_RELS_CLEAN: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout2.xml"/>
</Relationships>"#;

    /// layout1: a clean, fully-resolving `slideMaster` edge.
    const LAYOUT1_RELS_CLEAN: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

    /// layout2: a `slideMaster` edge whose target is never a package member
    /// (dangling).
    const LAYOUT2_RELS_DANGLING_MASTER: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMasterMissing.xml"/>
</Relationships>"#;

    /// One synthetic package exercising all four anomaly shapes at once
    /// (mirroring `validate_slide_ids_reports_duplicate_dangling_and_no_edge_entries`'s
    /// own "one package, every case, independently attributable" style):
    /// slide1 (clean) -> layout1 (clean) -> master1 (exists); slide2's own
    /// layout edge is dangling; slide3 has no layout edge at all; slide4's
    /// own layout edge resolves cleanly to layout2, whose own master edge
    /// is dangling.
    #[test]
    fn validate_slide_layout_master_refs_reports_all_four_anomaly_shapes() {
        let zip = build_zip(&[
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", PRESENTATION_XML_4_SLIDES),
            (
                "ppt/_rels/presentation.xml.rels",
                PRESENTATION_RELS_4_SLIDES,
            ),
            ("ppt/slides/slide1.xml", BARE_SLIDE_XML),
            ("ppt/slides/_rels/slide1.xml.rels", SLIDE1_RELS_CLEAN),
            ("ppt/slides/slide2.xml", BARE_SLIDE_XML),
            (
                "ppt/slides/_rels/slide2.xml.rels",
                SLIDE2_RELS_DANGLING_LAYOUT,
            ),
            ("ppt/slides/slide3.xml", BARE_SLIDE_XML),
            ("ppt/slides/_rels/slide3.xml.rels", SLIDE3_RELS_NO_LAYOUT),
            ("ppt/slides/slide4.xml", BARE_SLIDE_XML),
            ("ppt/slides/_rels/slide4.xml.rels", SLIDE4_RELS_CLEAN),
            ("ppt/slideLayouts/slideLayout1.xml", BARE_LAYOUT_XML),
            (
                "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
                LAYOUT1_RELS_CLEAN,
            ),
            ("ppt/slideLayouts/slideLayout2.xml", BARE_LAYOUT_XML),
            (
                "ppt/slideLayouts/_rels/slideLayout2.xml.rels",
                LAYOUT2_RELS_DANGLING_MASTER,
            ),
            ("ppt/slideMasters/slideMaster1.xml", BARE_MASTER_XML),
        ]);
        let package = Package::open(&zip, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let diags = validate_slide_layout_master_refs(&package, &XmlLimits::default());

        assert!(
            diags.iter().any(|d| matches!(
                d,
                Diagnostic::BrokenReference { source, id, target }
                    if source.ends_with("slides/slide2.xml")
                        && id == "rId1"
                        && target == "../slideLayouts/slideLayoutMissing.xml"
            )),
            "slide2's own dangling slideLayout edge must be reported: {diags:?}"
        );
        assert!(
            diags.iter().any(|d| matches!(
                d,
                Diagnostic::InvalidStructure { detail }
                    if detail.contains("slide3.xml") && detail.contains("sldLayout")
            )),
            "slide3 has no slideLayout relationship at all: {diags:?}"
        );
        assert!(
            diags.iter().any(|d| matches!(
                d,
                Diagnostic::BrokenReference { source, id, target }
                    if source.ends_with("slideLayouts/slideLayout2.xml")
                        && id == "rId1"
                        && target == "../slideMasters/slideMasterMissing.xml"
            )),
            "slideLayout2's own dangling slideMaster edge must be reported: {diags:?}"
        );
        // slide1 (clean layout1/master1) and slide4's own clean layout
        // edge contribute nothing -- only the three anomalies above.
        assert_eq!(
            diags.len(),
            3,
            "exactly the three anomalous entries: {diags:?}"
        );
    }

    const PRESENTATION_XML_2_SLIDES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId2"/>
    <p:sldId id="257" r:id="rId3"/>
  </p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
</p:presentation>"#;

    const PRESENTATION_RELS_2_SLIDES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/>
</Relationships>"#;

    /// Both slides point at the *same* `slideLayout2.xml`, whose own
    /// `slideMaster` edge is dangling ([`LAYOUT2_RELS_DANGLING_MASTER`]) --
    /// the layout-dedup case: that one broken master edge must be
    /// reported exactly once, not once per referencing slide.
    #[test]
    fn validate_slide_layout_master_refs_dedupes_master_check_across_slides_sharing_one_layout() {
        let zip = build_zip(&[
            ("[Content_Types].xml", CT_XML),
            ("_rels/.rels", PKG_RELS),
            ("ppt/presentation.xml", PRESENTATION_XML_2_SLIDES),
            (
                "ppt/_rels/presentation.xml.rels",
                PRESENTATION_RELS_2_SLIDES,
            ),
            ("ppt/slides/slide1.xml", BARE_SLIDE_XML),
            ("ppt/slides/_rels/slide1.xml.rels", SLIDE4_RELS_CLEAN),
            ("ppt/slides/slide2.xml", BARE_SLIDE_XML),
            ("ppt/slides/_rels/slide2.xml.rels", SLIDE4_RELS_CLEAN),
            ("ppt/slideLayouts/slideLayout2.xml", BARE_LAYOUT_XML),
            (
                "ppt/slideLayouts/_rels/slideLayout2.xml.rels",
                LAYOUT2_RELS_DANGLING_MASTER,
            ),
        ]);
        let package = Package::open(&zip, &OpcLimits::default(), &XmlLimits::default())
            .expect("package opens");
        let diags = validate_slide_layout_master_refs(&package, &XmlLimits::default());

        assert_eq!(
            diags.len(),
            1,
            "the shared layout's own dangling master edge must be reported once, \
             not once per referencing slide: {diags:?}"
        );
        assert!(matches!(
            &diags[0],
            Diagnostic::BrokenReference { source, id, target }
                if source.ends_with("slideLayouts/slideLayout2.xml")
                    && id == "rId1"
                    && target == "../slideMasters/slideMasterMissing.xml"
        ));
    }
}
