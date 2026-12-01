//! SPEC-03 Algorithm IO-A4 (the zero-silent-loss detector), container/
//! ZIP-byte layer, wired into a real (non-test) `xenon-core` call site for
//! the first time in this workspace.
//!
//! `xenon_opc::changeset::ChangeSet` (IO-REQ-22) and `xenon_opc::
//! package_loss::detect_package_losses` (IO-A4's container-layer slice)
//! landed as "a standalone, independently testable data type plus a
//! companion container-level detector ... ready for that future wiring" —
//! both modules' own doc comments say so explicitly, and neither one has
//! any production caller anywhere in this workspace as of this module's
//! own first commit. [`verify_no_silent_loss`] is that caller: SPEC-03's
//! own §"Detailed responsibilities" line for this crate's role names
//! exactly this shape — "Consumes: byte stream (Read+Seek); ChangeSet from
//! the model choke point" — a real function (composed here at the
//! `xenon-core` layer, the one layer `crates/xenon-core/tests/
//! layer_check.rs`'s ARCH-REQ-1 edge set allows to see `xenon-opc`
//! directly) that takes a `ChangeSet` and turns SPEC-03's own IO-A4 step 6
//! contract — "`unexplained.len()>0` = zero-silent-loss failure (Hard,
//! §II.4). At the API this is `E_SERIALIZE`: `serialize` returns the
//! error, emits no bytes ... records the finding in the error detail" —
//! into a real [`XnError`].
//!
//! **Scope, stated plainly.** This is the `E_SERIALIZE` *mapping* IO-A4
//! step 6 names, built as a standalone, independently callable function —
//! not `Engine::serialize` itself, which does not exist yet: `Engine` has
//! no `apply_transaction`/mutation surface to serialize the *result* of
//! (see `crate::engine`'s own module doc comment for the full list of
//! not-yet-implemented Rust-surface-listing methods). The day a real
//! `Engine::serialize` lands, it is expected to call a function with
//! exactly this contract as its own last step before emitting bytes; this
//! slice proves the container-level half of that contract against real
//! edited bytes today, ahead of the full transactional API existing to
//! call it automatically.
//!
//! `changeset` is accepted as a caller-supplied fact, not derived here:
//! this module does not know how any given caller produced its edited
//! bytes (a `xenon_model::edit::*_and_reserialize` call, a hand-built
//! `ChangeSet`, or in the future a real `Engine::apply_transaction`
//! session) — it only ever checks the `ChangeSet`'s own claims against the
//! real byte-level deltas between the two packages, exactly IO-A4's own
//! step 4 contract ("find a covering ChangeSet record ... covered =>
//! explained; else unexplained").
//!
//! IO-A4 step 5 (content-type map / relationship edge-set comparison as
//! their own semantic graphs) is handled by `xenon_opc::package_loss`
//! itself now (`xenon_opc::content_rel_model`'s row-level diff — see that
//! crate's own module doc comments for the model and the fallback rule);
//! [`describe_finding`] below just needs its own match arm for each of the
//! nine additional [`PackageLossFinding`] variants that diff can report, on
//! top of the four whole-part ones this module already described.

use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, OpcLimits};
use xenon_opc::package_loss::{detect_package_losses, PackageLossFinding};

use crate::error::{map_container_error, map_detect_package_losses_error, XnCode, XnError};

/// One deterministic, human-readable line per unexplained
/// [`PackageLossFinding`] — feeds [`verify_no_silent_loss`]'s own
/// `E_SERIALIZE` message. Rows are described in whatever order the caller
/// hands them (never re-sorted here) — `xenon_opc::package_loss::
/// detect_package_losses`'s own doc comment pins that order as "dropped
/// (input order), added (output order), renamed (dropped-order x
/// added-order), content-changed (input order)".
fn describe_finding(finding: &PackageLossFinding) -> String {
    match finding {
        PackageLossFinding::PartAdded { part } => format!("part added: {part}"),
        PackageLossFinding::PartDropped { part } => format!("part dropped: {part}"),
        PackageLossFinding::PartRenamed { from, to } => {
            format!("part renamed: {from} -> {to}")
        }
        PackageLossFinding::PartContentChanged {
            part,
            first_diff_offset,
            input_len,
            output_len,
        } => format!(
            "part content changed: {part} (first byte differs at offset \
             {first_diff_offset}, {input_len} -> {output_len} bytes)"
        ),
        // IO-A4 step 5: [Content_Types].xml's own Default/Override row
        // deltas, and one .rels part's own Relationship row deltas — see
        // `xenon_opc::package_loss`'s own module doc comment for why these
        // nine variants exist alongside the four whole-part ones above.
        PackageLossFinding::ContentTypeDefaultAdded {
            extension,
            content_type,
        } => format!("content-type default added: .{extension} -> {content_type}"),
        PackageLossFinding::ContentTypeDefaultRemoved {
            extension,
            content_type,
        } => format!("content-type default removed: .{extension} -> {content_type}"),
        PackageLossFinding::ContentTypeDefaultRenamed {
            from_extension,
            to_extension,
            content_type,
        } => format!(
            "content-type default renamed: .{from_extension} -> .{to_extension} \
             ({content_type})"
        ),
        PackageLossFinding::ContentTypeOverrideAdded {
            part_name,
            content_type,
        } => format!("content-type override added: {part_name} -> {content_type}"),
        PackageLossFinding::ContentTypeOverrideRemoved {
            part_name,
            content_type,
        } => format!("content-type override removed: {part_name} -> {content_type}"),
        PackageLossFinding::ContentTypeOverrideRenamed {
            from_part_name,
            to_part_name,
            content_type,
        } => format!(
            "content-type override renamed: {from_part_name} -> {to_part_name} \
             ({content_type})"
        ),
        PackageLossFinding::RelEdgeAdded {
            rels_part,
            id,
            type_uri,
            target,
            target_mode,
        } => format!(
            "relationship edge added in {rels_part}: {id} ({type_uri} -> {target}{})",
            target_mode
                .as_deref()
                .map(|m| format!(", TargetMode={m}"))
                .unwrap_or_default()
        ),
        PackageLossFinding::RelEdgeRemoved {
            rels_part,
            id,
            type_uri,
            target,
            target_mode,
        } => format!(
            "relationship edge removed from {rels_part}: {id} ({type_uri} -> {target}{})",
            target_mode
                .as_deref()
                .map(|m| format!(", TargetMode={m}"))
                .unwrap_or_default()
        ),
        PackageLossFinding::RelEdgeRenamed {
            rels_part,
            from_id,
            to_id,
            type_uri,
            target,
            target_mode,
        } => format!(
            "relationship edge id renamed in {rels_part}: {from_id} -> {to_id} \
             ({type_uri} -> {target}{})",
            target_mode
                .as_deref()
                .map(|m| format!(", TargetMode={m}"))
                .unwrap_or_default()
        ),
    }
}

/// SPEC-03 IO-A4, run at the container/ZIP-byte layer: does every real
/// byte-level delta between `original_pptx_bytes` and `edited_pptx_bytes`
/// have a covering record in `changeset`?
///
/// `original_pptx_bytes` is re-opened here (not assumed already-parsed by
/// the caller) since this function's own contract must hold for any two
/// byte buffers, not only ones a caller has already validated elsewhere.
/// `edited_pptx_bytes` is parsed by [`detect_package_losses`] itself
/// (IO-A4 step 1's own named precondition).
///
/// # Errors
/// Any `ContainerError` class (`E_NOT_OPC`/`E_RESOURCE`/`E_ENCRYPTED`/…) if
/// `original_pptx_bytes` itself does not open as a container, or if
/// `edited_pptx_bytes` does not re-parse as one — mapped through
/// [`map_container_error`]/[`map_detect_package_losses_error`], the same
/// single cross-boundary catalog site every other container-facing error
/// in this crate funnels through (`crate::error`'s own module doc
/// comment). `E_SERIALIZE` (IO-A4 step 6's own named code) if the detector
/// finds one or more unexplained deltas — the message lists every one, in
/// the detector's own deterministic order (see [`describe_finding`]).
pub fn verify_no_silent_loss(
    original_pptx_bytes: &[u8],
    edited_pptx_bytes: &[u8],
    changeset: &ChangeSet,
) -> Result<(), XnError> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(original_pptx_bytes, &limits)
        .map_err(|e| map_container_error("verify_no_silent_loss.parse_original", &e))?;
    let report = detect_package_losses(
        original_pptx_bytes,
        &inventory,
        edited_pptx_bytes,
        changeset,
        &limits,
    )
    .map_err(|e| map_detect_package_losses_error("verify_no_silent_loss", &e))?;

    if report.unexplained.is_empty() {
        return Ok(());
    }

    let lines: Vec<String> = report.unexplained.iter().map(describe_finding).collect();
    Err(XnError::new(
        XnCode::Serialize,
        "verify_no_silent_loss",
        format!(
            "E_SERIALIZE: {} unexplained delta(s) not covered by the supplied \
             ChangeSet: {}",
            lines.len(),
            lines.join("; ")
        ),
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_opc::writer::{compress_member, write_zip};

    fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let members: Vec<_> = entries
            .iter()
            .map(|(name, bytes)| compress_member(name.as_bytes().to_vec(), bytes))
            .collect();
        write_zip(&members).expect("write_zip")
    }

    #[test]
    fn identical_bytes_with_empty_changeset_is_ok() {
        let bytes = build_zip(&[("ppt/presentation.xml", b"<presentation/>")]);
        assert!(verify_no_silent_loss(&bytes, &bytes, &ChangeSet::new()).is_ok());
    }

    /// The load-bearing case: a real, uncovered content change must be
    /// caught, not silently accepted.
    #[test]
    fn a_real_content_change_without_a_covering_touch_is_e_serialize() {
        let original = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>hello</t></sld>")]);
        let edited = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>bye</t></sld>")]);
        let err = verify_no_silent_loss(&original, &edited, &ChangeSet::new())
            .expect_err("an uncovered content change must fail");
        assert_eq!(err.code(), 9);
        assert_eq!(err.name(), "E_SERIALIZE");
        assert!(err.message().contains("/ppt/slides/slide1.xml"));
        assert!(err.message().contains("1 unexplained delta"));
    }

    #[test]
    fn the_same_content_change_with_a_covering_touch_is_ok() {
        let original = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>hello</t></sld>")]);
        let edited = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>bye</t></sld>")]);
        let mut changeset = ChangeSet::new();
        changeset
            .record_touch("/ppt/slides/slide1.xml", Some("sld/t".into()))
            .expect("within the record limit");
        assert!(verify_no_silent_loss(&original, &edited, &changeset).is_ok());
    }

    /// A touch recorded against an unrelated part must NOT cover a real
    /// change on a different part — proves this function checks
    /// PART-SPECIFIC coverage, not merely "the changeset is non-empty".
    #[test]
    fn a_touch_on_an_unrelated_part_does_not_cover_the_real_change() {
        let original = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>hello</t></sld>")]);
        let edited = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>bye</t></sld>")]);
        let mut changeset = ChangeSet::new();
        changeset
            .record_touch("/ppt/presentation.xml", None)
            .expect("within the record limit");
        let err = verify_no_silent_loss(&original, &edited, &changeset)
            .expect_err("an unrelated touch must not cover the real change");
        assert_eq!(err.name(), "E_SERIALIZE");
    }

    /// STRUCTURE: two distinct unexplained findings (a dropped part AND a
    /// content-changed part) both appear in the message, in the
    /// detector's own documented order (dropped before content-changed).
    #[test]
    fn multiple_unexplained_findings_all_appear_in_documented_order() {
        let original = build_zip(&[
            ("ppt/slides/slide1.xml", b"<sld><t>hello</t></sld>"),
            ("ppt/media/image1.png", b"same-bytes"),
        ]);
        let edited = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>bye</t></sld>")]);
        let err = verify_no_silent_loss(&original, &edited, &ChangeSet::new())
            .expect_err("two real uncovered changes must both surface");
        assert!(err.message().contains("2 unexplained delta"));
        let dropped_pos = err
            .message()
            .find("part dropped")
            .expect("dropped finding present");
        let changed_pos = err
            .message()
            .find("part content changed")
            .expect("content-changed finding present");
        assert!(
            dropped_pos < changed_pos,
            "dropped must be listed before content-changed, per the detector's own order"
        );
    }

    /// OVERWRITE-class proof: calling this function twice against the SAME
    /// original/edited byte pair with two DIFFERENT changesets must not
    /// share or leak state between calls — each call's own result must
    /// reflect only its own changeset argument, never a cached/stale
    /// result from a previous call (this function holds no state at all,
    /// but a future refactor that accidentally introduced any would break
    /// this test first).
    #[test]
    fn two_calls_with_different_changesets_do_not_leak_state_between_each_other() {
        let original = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>hello</t></sld>")]);
        let edited = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>bye</t></sld>")]);

        let uncovered = verify_no_silent_loss(&original, &edited, &ChangeSet::new());
        assert!(uncovered.is_err());

        let mut covered_changeset = ChangeSet::new();
        covered_changeset
            .record_touch("/ppt/slides/slide1.xml", None)
            .expect("within the record limit");
        let covered = verify_no_silent_loss(&original, &edited, &covered_changeset);
        assert!(
            covered.is_ok(),
            "a second call with a covering changeset must succeed, not \
             inherit the first call's failure"
        );

        // A third call, back to an empty changeset, must fail again -- not
        // silently stay "ok" from the previous call's covering changeset.
        let uncovered_again = verify_no_silent_loss(&original, &edited, &ChangeSet::new());
        assert!(
            uncovered_again.is_err(),
            "reusing an empty changeset after a covering one succeeded must \
             still fail -- no cached/stale success carried over"
        );
    }

    #[test]
    fn garbage_original_bytes_map_to_not_opc() {
        let garbage = b"not a zip file at all".to_vec();
        let err = verify_no_silent_loss(&garbage, &garbage, &ChangeSet::new())
            .expect_err("garbage bytes must fail to open at all");
        assert_eq!(err.name(), "E_NOT_OPC");
    }

    /// IO-A4 step 1's own named precondition: if `edited_pptx_bytes` does
    /// not even re-parse as OPC, that is reported through the container
    /// catalog (here `E_NOT_OPC`), not silently treated as "everything
    /// dropped" and not a panic.
    #[test]
    fn garbage_edited_bytes_map_to_not_opc_not_a_panic() {
        let original = build_zip(&[("ppt/presentation.xml", b"<presentation/>")]);
        let garbage = b"not a zip file at all".to_vec();
        let err = verify_no_silent_loss(&original, &garbage, &ChangeSet::new())
            .expect_err("garbage edited bytes must fail to parse, not panic");
        assert_eq!(err.name(), "E_NOT_OPC");
    }
}
