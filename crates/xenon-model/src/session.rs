//! SPEC-03 §5 / IO-REQ-22 — **the model choke point**: the first place in
//! this workspace where a real mutation on real `.pptx` bytes actually
//! CONSTRUCTS an [`xenon_opc::changeset::ChangeSet`].
//!
//! Until this module landed, `ChangeSet` was reachable only from tests.
//! Its own module doc comment said so ("a standalone, independently
//! testable data type ... ready for that future wiring"), and so did
//! `xenon_core::container_loss`'s ("`changeset` is accepted as a
//! caller-supplied fact, not derived here ... a hand-built `ChangeSet`,
//! or in the future a real `Engine::apply_transaction` session"). Every
//! `ChangeSet` in the workspace was hand-written next to the assertion
//! that consumed it, which means the *recording* half of SPEC-03's
//! zero-silent-loss contract (IO-A4 step 4: "find a covering ChangeSet
//! record") had never once been produced by the code that does the
//! mutating. This module closes exactly that gap, for exactly three ops.
//!
//! SPEC-03's own responsibilities line for the container crate reads
//! "Consumes: byte stream (Read+Seek); **ChangeSet from the model choke
//! point**". [`EditSession`] is that choke point: it owns the document
//! bytes across a sequence of edits, and every op it exposes appends the
//! records describing what that op actually did — and only on success.
//!
//! # Scope, precisely (three of `crate::edit`'s thirty-six entry points)
//!
//! Wired, recording, and proven by test:
//!
//! | `EditSession` method | delegates to | records |
//! |---|---|---|
//! | [`EditSession::set_run_text`] | [`crate::edit::set_run_text_and_reserialize`] | one `Touch` on the edited part, node-path naming the exact run |
//! | [`EditSession::set_shape_transform`] | [`crate::edit::set_shape_transform_and_reserialize`] | one `Touch` on the edited part, node-path naming the shape's `a:xfrm` |
//! | [`EditSession::add_slide`] | [`crate::edit::add_slide_and_reserialize`] | two `PartAdded`, one `RelAdded` (real minted `rId`, read back out of the produced bytes), one `ContentTypeChanged`, and three `Touch`es |
//!
//! **NOT wired** — the other thirty-three `*_and_reserialize` entry points
//! in [`crate::edit`] (`set_run_style`, `set_run_color`, `add_shape`,
//! `insert_paragraph`, `delete_paragraph`, `reorder_shape_z_order`,
//! `set_slide_background`, `group_shapes`, `ungroup_shapes`,
//! `insert_run`, `delete_run`, `delete_shape`, `duplicate_shape`,
//! `set_shape_fill`, `set_shape_line`, `set_paragraph_alignment`,
//! `set_shape_shadow`, `add_title`, `set_paragraph_bullet`,
//! `set_run_hyperlink`, …). They still exist, still work, and are still
//! callable directly as free functions exactly as before — they simply
//! have no `EditSession` method and therefore record nothing. Calling one
//! of them directly and then handing this session's changeset to a
//! detector would (correctly) report the resulting delta as *unexplained*.
//! That is stated here rather than papered over: a session method per op
//! is mechanical to add, but each one needs its own node-path decision and
//! its own real-file proof, and this slice buys three proven ones instead
//! of thirty-six unproven ones.
//!
//! The three were chosen to span the type's whole surface rather than to
//! be easy: two are SPEC-07's own frozen transaction ops (`set_run_text`,
//! `set_shape_transform` — DM-REQ-17's frozen set, App. E's
//! `transaction.schema.json`), so they are the two that a future
//! `Engine::apply_transaction` must record anyway; the third
//! (`add_slide`) is the *only* primitive in [`crate::edit`] that adds
//! parts, relationships, and content-type overrides at all, and is
//! therefore the only one that can exercise
//! [`StructureChange`](xenon_opc::changeset::StructureChange) — without it
//! the entire structural arm of `ChangeSet` would stay as dead as it was
//! before this module.
//!
//! # Node-path convention
//!
//! `Touch::node_path` is free-form in IO-REQ-22 (the spec's own
//! data-structures table says only "(part, node-path) touches"). This
//! module pins one convention, [`run_text_node_path`] /
//! [`shape_xfrm_node_path`] / [`SLD_ID_LST_NODE_PATH`], so the strings are
//! generated in one place and are asserted against by name in tests rather
//! than being incidental format-string output. The `oid=` component is the
//! engine's own [`ObjectId`] hex (SPEC-01 §5 / App. K B.4), *not* the
//! file's `p:cNvPr@id` — the ObjectId is the identity every read path in
//! this engine already addresses shapes by, so a touch naming it can be
//! joined back to a real shape without re-deriving anything.
//!
//! Node-paths are advisory today: the only consumer that exists
//! (`xenon_opc::package_loss` via `ChangeSet::covers_part_content_change`)
//! is part-granular by construction, because a byte-level container
//! comparison cannot resolve a delta down to a node. They are recorded
//! anyway because the audit trail is the point — a coverage record that
//! says only "slide1.xml changed somehow" cannot distinguish two different
//! edits to the same part, and that distinction is precisely what the
//! ChangeSet exists to preserve.

use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

use crate::edit::{
    add_slide_and_reserialize, rels_part_name, set_run_text_and_reserialize,
    set_shape_transform_and_reserialize, EditError, ShapeTransformEdit,
};
use crate::object_id::ObjectId;
use crate::rels;

/// The `[Content_Types].xml` part in lookup form (SPEC-03 §"Part-name
/// normalization": leading `/`, case preserved). Named as a constant
/// because [`EditSession::add_slide`] both touches it and records a
/// content-type change against the new slide's own override key, and the
/// two must agree on the spelling.
const CONTENT_TYPES_PART: &str = "/[Content_Types].xml";

/// `/ppt/presentation.xml` in lookup form — [`crate::edit::
/// add_slide_and_reserialize`]'s own hard-coded target for the
/// `p:sldIdLst` splice (that function's own doc comment: "`p:sldIdLst`
/// must already exist on `presentation.xml`'s own root").
const PRESENTATION_PART: &str = "/ppt/presentation.xml";

/// The node-path recorded for [`EditSession::add_slide`]'s own
/// `presentation.xml` edit: the one element that primitive actually
/// splices a child into.
const SLD_ID_LST_NODE_PATH: &str = "p:presentation/p:sldIdLst";

/// Node-path for a run-text edit: the `a:t` whose characters changed,
/// addressed through the shape's [`ObjectId`] and the same
/// `(paragraph_index, run_index)` key space
/// [`crate::edit::set_run_text_and_reserialize`] itself takes.
fn run_text_node_path(shape_id: ObjectId, paragraph_index: u32, run_index: u32) -> String {
    format!(
        "sp[oid={}]/p:txBody/a:p[{paragraph_index}]/a:r[{run_index}]/a:t",
        shape_id.to_hex()
    )
}

/// Node-path for a shape-transform edit: the `a:xfrm` under the shape's
/// own `p:spPr`. Deliberately stops at `a:xfrm` rather than naming
/// `a:off`/`a:ext`/`@rot` individually — one
/// [`ShapeTransformEdit`] call may change any subset of the five in a
/// single re-emit ([`crate::edit::set_shape_transform_and_reserialize`]'s
/// own contract), so `a:xfrm` is the smallest node that covers every
/// combination without the record having to lie about which fields moved.
fn shape_xfrm_node_path(shape_id: ObjectId) -> String {
    format!("sp[oid={}]/p:spPr/a:xfrm", shape_id.to_hex())
}

/// An edit session over one document's bytes: the mutable byte buffer plus
/// the [`ChangeSet`] describing every recorded op applied to it, in order.
///
/// Byte-buffer-in / byte-buffer-out is inherited from [`crate::edit`]'s own
/// primitives (each one re-opens the container, splices one part, and
/// reassembles a whole new package). A session therefore costs one full
/// container round trip per op; it does not keep a live in-memory model
/// across ops. That is a real performance property, not an oversight —
/// SPEC-07's transactional writer is expected to hold a live model, and
/// this type deliberately does not pretend to be it. What a session *does*
/// add over calling the free functions directly is the thing this slice is
/// about: the ChangeSet, accumulated automatically and correctly across a
/// sequence of ops.
#[derive(Debug, Clone)]
pub struct EditSession {
    /// The bytes the session was opened on, retained so [`EditSession::
    /// reset`] can restore them and so a caller can hand
    /// (original, current, changeset) to a zero-silent-loss detector.
    original: Vec<u8>,
    /// The bytes as of the last successful op.
    current: Vec<u8>,
    changes: ChangeSet,
}

impl EditSession {
    /// Open a session over `pptx_bytes`. Nothing is parsed here: each op
    /// re-opens the container itself (see the type's own doc comment), and
    /// an unopenable buffer surfaces as that op's own typed
    /// [`EditError::Container`] rather than as a constructor failure —
    /// which keeps this constructor infallible and keeps every container
    /// error attributable to the op that actually hit it.
    #[must_use]
    pub fn new(pptx_bytes: &[u8]) -> Self {
        Self {
            original: pptx_bytes.to_vec(),
            current: pptx_bytes.to_vec(),
            changes: ChangeSet::new(),
        }
    }

    /// The bytes as of the last successful op (the as-opened bytes if no
    /// op has succeeded yet).
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.current
    }

    /// The bytes the session was opened on — the "input" side of IO-A4's
    /// own two-package comparison.
    #[must_use]
    pub fn original_bytes(&self) -> &[u8] {
        &self.original
    }

    /// IO-REQ-22's record of everything this session has touched or
    /// restructured, in the order the ops ran.
    #[must_use]
    pub fn changeset(&self) -> &ChangeSet {
        &self.changes
    }

    /// Discard every recorded op: bytes revert to the as-opened buffer and
    /// the changeset returns to empty (`ChangeSet::default()`, the spec's
    /// stated starting state). This is the semantic SPEC-07's
    /// `reset_mutations` names; the two must move together or the
    /// changeset would keep claiming coverage for deltas that no longer
    /// exist in the bytes, which is the *inverse* silent-loss bug (a
    /// detector waved through a real regression because a stale record
    /// covered it).
    pub fn reset(&mut self) {
        self.current.clear();
        self.current.extend_from_slice(&self.original);
        self.changes = ChangeSet::new();
    }

    /// SPEC-07's frozen `set_run_text` op at the model layer: replace one
    /// run's literal characters, then record a `Touch` on the edited part
    /// naming that exact run ([`run_text_node_path`]).
    ///
    /// The mutation runs first and the record is appended only on success:
    /// a rejected edit (unknown part, unresolvable shape/paragraph/run,
    /// [`EditError::InvalidRunText`]) leaves both `bytes()` and
    /// `changeset()` exactly as they were. That ordering is the whole
    /// correctness argument for the record — a ChangeSet that claimed a
    /// touch for a failed edit would make the detector explain away a
    /// delta that some *other*, genuinely unexplained, change had caused.
    ///
    /// # Errors
    /// Every error [`crate::edit::set_run_text_and_reserialize`] itself
    /// returns, unchanged and unwrapped — this method adds no error class
    /// of its own.
    pub fn set_run_text(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        new_text: impl Into<String>,
    ) -> Result<(), EditError> {
        let edited = set_run_text_and_reserialize(
            &self.current,
            part_name,
            shape_id,
            paragraph_index,
            run_index,
            new_text,
        )?;
        self.current = edited;
        self.changes.record_touch(
            part_name,
            Some(run_text_node_path(shape_id, paragraph_index, run_index)),
        );
        Ok(())
    }

    /// SPEC-07's frozen `set_shape_transform` op at the model layer: move/
    /// resize/rotate/flip one shape, then record a `Touch` on the edited
    /// part naming that shape's own `a:xfrm` ([`shape_xfrm_node_path`]).
    ///
    /// Same success-only recording discipline as [`EditSession::
    /// set_run_text`], including the degenerate
    /// [`EditError::NoTransformChangeRequested`] case (an all-`None`
    /// [`ShapeTransformEdit`]): that call changes no bytes, so it must
    /// record nothing — a touch there would be a claim about a part that
    /// is still byte-identical.
    ///
    /// # Errors
    /// Every error [`crate::edit::set_shape_transform_and_reserialize`]
    /// itself returns, unchanged.
    pub fn set_shape_transform(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        edit: ShapeTransformEdit,
    ) -> Result<(), EditError> {
        let edited = set_shape_transform_and_reserialize(&self.current, part_name, shape_id, edit)?;
        self.current = edited;
        self.changes
            .record_touch(part_name, Some(shape_xfrm_node_path(shape_id)));
        Ok(())
    }

    /// Append a new blank slide, then record the full structural story of
    /// what that did. Returns the new slide's own part name (in lookup
    /// form), exactly as [`crate::edit::add_slide_and_reserialize`]
    /// returns it.
    ///
    /// This is the only op in this session type that produces
    /// [`StructureChange`](xenon_opc::changeset::StructureChange) records
    /// at all, and every one of them is derived from what the primitive
    /// actually produced rather than from anything the caller passed in
    /// (the caller passes nothing — this op takes no arguments):
    ///
    /// - `PartAdded` for the returned slide part, and `PartAdded` for its
    ///   own `_rels` part ([`rels_part_name`] of the returned name — the
    ///   primitive creates both, its own step-6 doc comment: "the
    ///   brand-new slide's own two parts are built from scratch").
    /// - `RelAdded` on `/ppt/_rels/presentation.xml.rels` carrying the
    ///   **real minted `rId`**, read back out of the bytes the primitive
    ///   just produced ([`presentation_rel_id_for`]). The primitive does
    ///   not return the id it minted, so the alternative would have been
    ///   to re-implement its minting rule here and hope the two stayed in
    ///   agreement; reading the produced package instead means the record
    ///   is a fact about the output, and a change to the minting rule
    ///   moves the record with it automatically.
    /// - `ContentTypeChanged` keyed on the new slide part (the primitive
    ///   splices an `Override` for it into `[Content_Types].xml`).
    /// - `Touch`es on `/ppt/presentation.xml` (node-path
    ///   [`SLD_ID_LST_NODE_PATH`]), `/ppt/_rels/presentation.xml.rels`,
    ///   and `/[Content_Types].xml` — the three PRE-EXISTING parts whose
    ///   bytes this op rewrites. These are load-bearing, not decorative:
    ///   `ChangeSet::covers_part_content_change` deliberately does **not**
    ///   let a `RelAdded`/`ContentTypeChanged` record cover a raw content
    ///   delta on a part (see its own match arms), so without these three
    ///   touches a zero-silent-loss detector would report three
    ///   unexplained deltas for a perfectly legitimate slide insertion.
    ///
    /// If the `rId` cannot be read back out of the produced bytes — which
    /// would mean the primitive returned a package whose
    /// `presentation.xml.rels` has no internal relationship resolving to
    /// the slide it just claims to have added — the whole call fails with
    /// [`EditError::Internal`] and nothing is recorded or committed. It is
    /// not silently downgraded to "record the touches and skip the
    /// `RelAdded`": a session whose changeset silently omits a structural
    /// record it is supposed to make is the failure mode this entire
    /// module exists to prevent.
    ///
    /// # Errors
    /// Every error [`crate::edit::add_slide_and_reserialize`] itself
    /// returns, plus the [`EditError::Internal`] read-back case above.
    pub fn add_slide(&mut self) -> Result<String, EditError> {
        let (edited, new_slide_part) = add_slide_and_reserialize(&self.current)?;
        let rel_id = presentation_rel_id_for(&edited, &new_slide_part)?;

        let new_slide_rels_part = rels_part_name(&new_slide_part);
        let presentation_rels_part = rels_part_name(PRESENTATION_PART);

        self.current = edited;
        self.changes.record_part_added(new_slide_part.clone());
        self.changes.record_part_added(new_slide_rels_part);
        self.changes
            .record_rel_added(&presentation_rels_part, rel_id);
        self.changes
            .record_content_type_changed(new_slide_part.clone());
        self.changes
            .record_touch(PRESENTATION_PART, Some(SLD_ID_LST_NODE_PATH.to_string()));
        self.changes.record_touch(presentation_rels_part, None);
        self.changes.record_touch(CONTENT_TYPES_PART, None);
        Ok(new_slide_part)
    }
}

/// Read the `Id` of the `/ppt/presentation.xml` relationship that resolves
/// to `slide_part` out of `pptx_bytes` — i.e. recover the `rId` that
/// [`crate::edit::add_slide_and_reserialize`] minted, from the package it
/// produced, without re-implementing its minting rule.
///
/// Uses [`rels::parse_rels_tree`] + [`rels::resolve_target`] directly
/// rather than `Package::open`'s full [`rels::RelGraph`], the same choice
/// (and for the same reason) [`crate::edit`]'s own
/// `resolve_slide_layout_part_name` makes: this needs exactly one edge on
/// exactly one rels part, not the whole package's cross-part cycle and
/// duplicate-id analysis.
///
/// Internal-mode rows only: an `External` relationship's `Target` is a URI
/// that is never resolved to a part name at all
/// ([`rels::RelMode::External`]'s own "never resolved, never fetched"), so
/// one can never be the edge that points at a part this package contains.
fn presentation_rel_id_for(pptx_bytes: &[u8], slide_part: &str) -> Result<String, EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let rels_part = rels_part_name(PRESENTATION_PART);

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(rels_part.as_str()))
        .ok_or_else(|| EditError::PartNotFound {
            name: rels_part.clone(),
        })?;
    let member = read_member_bytes(pptx_bytes, entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let rows = rels::parse_rels_tree(&tree, PRESENTATION_PART, &mut diags);
    rows.iter()
        .find(|r| {
            r.mode == rels::RelMode::Internal
                && rels::resolve_target(PRESENTATION_PART, &r.target_raw).as_deref()
                    == Some(slide_part)
        })
        .map(|r| r.id.clone())
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{rels_part}: add_slide produced a package with no internal \
                 relationship resolving to the slide part it added ({slide_part})"
            ),
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use xenon_opc::changeset::StructureChange;

    const SLIDE1_PART: &str = "/ppt/slides/slide1.xml";

    fn corpus_pptx(name: &str) -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join(name);
        fs::read(&path).unwrap_or_else(|e| panic!("read corpus fixture {}: {e}", path.display()))
    }

    /// A brand-new session has recorded nothing and has not altered the
    /// bytes it was handed.
    #[test]
    fn a_fresh_session_records_nothing() {
        let bytes = corpus_pptx("one-title.pptx");
        let session = EditSession::new(&bytes);
        assert!(session.changeset().touches().is_empty());
        assert!(session.changeset().structure().is_empty());
        assert_eq!(session.bytes(), &bytes[..]);
    }

    /// The headline "it is really recording, not returning a canned value"
    /// proof at the model layer: the SAME session, the SAME fixture, two
    /// DIFFERENT ops one after the other — the changeset must show op 1's
    /// own node-path first and op 2's own node-path second, both naming
    /// their own distinct target. A canned/constant implementation cannot
    /// produce two different node-paths in the right order.
    #[test]
    fn two_different_ops_record_two_different_node_paths_in_order() {
        let bytes = corpus_pptx("ascii-text.pptx");
        // `tools/fixture-src/00_smoke/ascii-text/ppt/slides/slide1.xml`'s
        // own real `p:cNvPr id="2"` ("TextBox 1"), the same shape
        // `crates/xenon-core/tests/container_loss_e2e.rs` already
        // addresses on this fixture.
        let shape_id = ObjectId::derive_shape(SLIDE1_PART, 2);
        let mut session = EditSession::new(&bytes);

        session
            .set_run_text(SLIDE1_PART, shape_id, 0, 0, "recorded")
            .expect("run-text edit on a real fixture run must succeed");
        session
            .set_shape_transform(
                SLIDE1_PART,
                shape_id,
                ShapeTransformEdit {
                    // Genuinely different from the fixture's own
                    // `a:off x="914400" y="914400"`, so the op really does
                    // move bytes rather than re-emitting the same value.
                    off: Some((1_828_800, 2_743_200)),
                    ..Default::default()
                },
            )
            .expect("transform edit on the same real shape must succeed");

        let touches = session.changeset().touches();
        assert_eq!(touches.len(), 2, "both ops must have recorded");
        assert_eq!(touches[0].part, SLIDE1_PART);
        assert_eq!(
            touches[0].node_path.as_deref(),
            Some(run_text_node_path(shape_id, 0, 0).as_str()),
            "the first record must describe the run-text op, not the transform op"
        );
        assert_eq!(touches[1].part, SLIDE1_PART);
        assert_eq!(
            touches[1].node_path.as_deref(),
            Some(shape_xfrm_node_path(shape_id).as_str()),
            "the second record must describe the transform op"
        );
        assert_ne!(
            touches[0].node_path, touches[1].node_path,
            "two genuinely different ops must not produce the same record"
        );
    }

    /// The record must follow the ARGUMENTS, not merely the op — and the
    /// part it names must be the part that was actually edited, across two
    /// DIFFERENT parts in one session.
    ///
    /// `corpus/00_smoke/one-title.pptx` carries a real title run on
    /// `/ppt/slides/slide1.xml` and a real, non-degenerate `a:xfrm` on its
    /// LAYOUT's own title placeholder (`/ppt/slideLayouts/slideLayout1.xml`,
    /// `p:cNvPr id="2"` — confirmed against
    /// `tools/fixture-src/00_smoke/one-title/ppt/slideLayouts/slideLayout1.xml`
    /// before writing this test). Both shapes carry `p:cNvPr id="2"`, which
    /// is the sharp part: their [`ObjectId`]s still differ, because
    /// `ObjectId::derive_shape` keys on `(part_name, cnvpr_id)` — so a
    /// node-path that echoed only the file's own `id` attribute would come
    /// out identical for the two, and this test would catch it.
    #[test]
    fn edits_on_two_different_parts_record_two_different_parts_and_paths() {
        let bytes = corpus_pptx("one-title.pptx");
        let layout_part = "/ppt/slideLayouts/slideLayout1.xml";
        let slide_shape = ObjectId::derive_shape(SLIDE1_PART, 2);
        let layout_shape = ObjectId::derive_shape(layout_part, 2);
        assert_ne!(
            slide_shape, layout_shape,
            "sanity: same cNvPr id on two parts must still be two ObjectIds"
        );

        let mut session = EditSession::new(&bytes);
        session
            .set_run_text(SLIDE1_PART, slide_shape, 0, 0, "slide edit")
            .expect("slide1 run-text edit must succeed");
        session
            .set_shape_transform(
                layout_part,
                layout_shape,
                ShapeTransformEdit {
                    // The fixture's own layout title sits at
                    // `a:off x="914400" y="457200"`.
                    off: Some((2_743_200, 1_371_600)),
                    ..Default::default()
                },
            )
            .expect("layout transform edit must succeed");

        let touches = session.changeset().touches();
        assert_eq!(touches.len(), 2);
        assert_eq!(touches[0].part, SLIDE1_PART);
        assert_eq!(touches[1].part, layout_part);
        assert_ne!(
            touches[0].node_path, touches[1].node_path,
            "different shapes on different parts must not share a node-path"
        );
        assert!(
            session.changeset().covers_part_content_change(layout_part),
            "the layout part's own real byte change must be covered"
        );
        assert!(
            !session
                .changeset()
                .covers_part_content_change("/ppt/presentation.xml"),
            "a part this session never edited must not be covered"
        );
    }

    /// A FAILED op records nothing and leaves the bytes untouched — the
    /// success-only discipline [`EditSession::set_run_text`]'s own doc
    /// comment argues for.
    #[test]
    fn a_failed_op_records_nothing_and_leaves_the_bytes_alone() {
        let bytes = corpus_pptx("one-title.pptx");
        let mut session = EditSession::new(&bytes);
        let missing_shape = ObjectId::derive_shape(SLIDE1_PART, 9999);

        let err = session
            .set_run_text(SLIDE1_PART, missing_shape, 0, 0, "nope")
            .expect_err("editing a shape that does not exist must fail");
        assert!(
            matches!(err, EditError::ShapeNotFound { .. }),
            "unexpected error: {err:?}"
        );
        assert!(
            session.changeset().touches().is_empty(),
            "a failed op must not leave a coverage record behind"
        );
        assert_eq!(session.bytes(), &bytes[..]);
    }

    /// An all-`None` [`ShapeTransformEdit`] changes no bytes, so it must
    /// record nothing either.
    #[test]
    fn an_empty_transform_edit_records_nothing() {
        let bytes = corpus_pptx("ascii-text.pptx");
        let mut session = EditSession::new(&bytes);
        let shape_id = ObjectId::derive_shape(SLIDE1_PART, 2);

        let err = session
            .set_shape_transform(SLIDE1_PART, shape_id, ShapeTransformEdit::default())
            .expect_err("a no-op transform edit must be rejected");
        assert!(
            matches!(err, EditError::NoTransformChangeRequested { .. }),
            "unexpected error: {err:?}"
        );
        assert!(session.changeset().touches().is_empty());
        assert_eq!(session.bytes(), &bytes[..]);
    }

    /// `add_slide` must produce the full structural story, with the
    /// `RelAdded` carrying the REAL minted `rId` that the produced package
    /// actually contains — proven by re-reading that package's own
    /// `presentation.xml.rels` here through the independent
    /// [`rels::parse_rels_tree`] path and comparing.
    #[test]
    fn add_slide_records_real_structure_including_the_real_minted_rel_id() {
        let bytes = corpus_pptx("three-slides.pptx");
        let mut session = EditSession::new(&bytes);
        let new_part = session.add_slide().expect("add_slide must succeed");
        assert_eq!(new_part, "/ppt/slides/slide4.xml");

        let expected_rel_id = presentation_rel_id_for(session.bytes(), &new_part)
            .expect("the produced package must carry the new slide's relationship");

        let structure = session.changeset().structure();
        assert_eq!(
            structure,
            &[
                StructureChange::PartAdded {
                    part: "/ppt/slides/slide4.xml".to_string()
                },
                StructureChange::PartAdded {
                    part: "/ppt/slides/_rels/slide4.xml.rels".to_string()
                },
                StructureChange::RelAdded {
                    part: "/ppt/_rels/presentation.xml.rels".to_string(),
                    rel_id: expected_rel_id,
                },
                StructureChange::ContentTypeChanged {
                    key: "/ppt/slides/slide4.xml".to_string()
                },
            ]
        );

        let touched: Vec<&str> = session
            .changeset()
            .touches()
            .iter()
            .map(|t| t.part.as_str())
            .collect();
        assert_eq!(
            touched,
            vec![
                PRESENTATION_PART,
                "/ppt/_rels/presentation.xml.rels",
                CONTENT_TYPES_PART,
            ]
        );
    }

    /// Two `add_slide` calls in one session accumulate two independent
    /// structural stories — the second must not overwrite, collapse into,
    /// or be deduplicated against the first (the OVERWRITE bug class
    /// `ChangeSet`'s own tests already guard at the data-type level, here
    /// proven through the real recording path).
    #[test]
    fn two_add_slide_calls_accumulate_both_stories() {
        let bytes = corpus_pptx("three-slides.pptx");
        let mut session = EditSession::new(&bytes);
        let first = session.add_slide().expect("first add_slide");
        let second = session.add_slide().expect("second add_slide");
        assert_eq!(first, "/ppt/slides/slide4.xml");
        assert_eq!(second, "/ppt/slides/slide5.xml");

        assert!(session
            .changeset()
            .covers_part_added("/ppt/slides/slide4.xml"));
        assert!(session
            .changeset()
            .covers_part_added("/ppt/slides/slide5.xml"));
        assert_eq!(
            session.changeset().structure().len(),
            8,
            "four structural records per add_slide, both retained"
        );
        assert_eq!(session.changeset().touches().len(), 6);
    }

    /// `reset` restores both halves together: bytes back to as-opened, and
    /// the changeset back to empty. A reset that cleared only one of the
    /// two would leave the session claiming coverage for deltas that no
    /// longer exist (or, worse, silently keep edited bytes with no record
    /// at all).
    #[test]
    fn reset_restores_bytes_and_clears_the_changeset_together() {
        let bytes = corpus_pptx("one-title.pptx");
        let mut session = EditSession::new(&bytes);
        let shape_id = ObjectId::derive_shape(SLIDE1_PART, 2);

        session
            .set_run_text(SLIDE1_PART, shape_id, 0, 0, "changed")
            .expect("run-text edit must succeed");
        assert_ne!(session.bytes(), &bytes[..]);
        assert_eq!(session.changeset().touches().len(), 1);

        session.reset();
        assert_eq!(session.bytes(), &bytes[..]);
        assert!(session.changeset().touches().is_empty());
        assert!(session.changeset().structure().is_empty());

        // And the session is still usable afterward: a fresh op records
        // exactly one record, not "one plus whatever survived the reset".
        session
            .set_run_text(SLIDE1_PART, shape_id, 0, 0, "changed again")
            .expect("post-reset edit must succeed");
        assert_eq!(session.changeset().touches().len(), 1);
    }
}
