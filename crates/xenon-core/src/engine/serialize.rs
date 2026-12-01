//! Writing the document back out, and what is said about loss.

use super::Engine;
use crate::error::{map_container_error, map_write_error, XnCode, XnError};
use xenon_opc::container::{read_inventory, OpcLimits};
use xenon_opc::writer::{reserialize_unedited_cancellable, WriteError};

/// The exact string [`Engine::serialize`] returns as its loss summary
/// today. It is shaped to Appendix E's `xenon-lossreport-0.1.json`
/// (`required: ["explained","unexplained"]`) so a consumer written against
/// the published schema does not choke, and then carries two extra fields
/// that say plainly what produced it.
///
/// **Why the two arrays are empty is a structural fact, not a detector
/// result, and the payload says so.** `reserialize_unedited` copies every
/// member's still-compressed bytes, name, method, CRC and declared size
/// straight out of the input stream, in input order — there is no code
/// path by which a part could be added, dropped, renamed or altered, so
/// IO-A4's steps 2-3 have nothing to classify and steps 4-6 have nothing
/// to explain. `"detector":"not-run"` is there so no caller mistakes this
/// for `xenon_opc::package_loss::detect_package_losses` having actually
/// executed and returned clean: it did not run, and wiring it in would
/// require a `ChangeSet` this crate cannot produce (see
/// [`Engine::serialize`]'s doc comment). The moment a real dirty-part
/// write path lands, this constant must be deleted, not extended — a
/// computed report is the only honest thing to return once edits are
/// possible.
///
/// Field order is pinned by this module's own tests (no JSON library
/// exists in this workspace, the same posture `crate::error::XnError::
/// record`'s field-order test already established).
const UNEDITED_LOSS_SUMMARY: &str = concat!(
    r#"{"explained":[],"unexplained":[],"#,
    r#""detector":"not-run","mode":"unedited-verbatim"}"#
);

/// The loss summary [`Engine::serialize`] returns once this session HAS
/// recorded a mutation.
///
/// **Why a second constant rather than the one above.** The mode name in
/// [`UNEDITED_LOSS_SUMMARY`] is a factual claim about the document, not a
/// label for this method's algorithm: a consumer reading
/// `"mode":"unedited-verbatim"` is being told this package came out of the
/// engine exactly as it went in. After `set_run_text` /
/// `set_shape_transform` / `apply_transaction` that is simply untrue — the
/// bytes on the way out carry the edit (proven by this module's own
/// `serialize_after_an_edit_returns_the_edited_bytes` test) — and a viewer
/// or CLI showing the summary beside a visibly edited slide would be
/// relaying a contradiction the engine handed it.
///
/// **What the new mode name does and does not claim.**
/// `"edited-reserialized"` says the document was mutated and then written
/// through `reserialize_unedited`'s copy-every-member path. It makes no
/// loss claim whatsoever: `"detector":"not-run"` is carried unchanged and
/// the two arrays stay empty for the same reason they are empty above —
/// `xenon_opc::package_loss::detect_package_losses` still has not run, and
/// dressing "we did not look" as "we found nothing" is precisely what the
/// `detector` field exists to prevent. The empty arrays here are therefore
/// *weaker* evidence than the empty arrays in the unedited case, and
/// `mode` is now the field that lets a consumer tell those two situations
/// apart — which it could not do before.
///
/// This is the deletion [`UNEDITED_LOSS_SUMMARY`]'s own doc comment
/// demanded ("the moment a real dirty-part write path lands, this constant
/// must be deleted, not extended") carried out as far as it honestly can
/// be: the unedited constant survives because the unedited case it
/// describes is still real and still correct, and the edited case now gets
/// a summary that does not lie about which case it is. Computing the
/// arrays for real remains future work and remains disclosed as such.
const EDITED_LOSS_SUMMARY: &str = concat!(
    r#"{"explained":[],"unexplained":[],"#,
    r#""detector":"not-run","mode":"edited-reserialized"}"#
);

impl Engine {
    /// SPEC-07's `serialize` (Rust surface listing:
    /// `serialize(&mut self) -> Result<(Vec<u8>, String), XnError>`) —
    /// **the zero-edit verbatim round trip, and nothing else**.
    ///
    /// What this actually does: re-read the retained input stream's
    /// central directory ([`read_inventory`]), then hand every member to
    /// `xenon_opc::writer::reserialize_unedited_cancellable`, which copies
    /// each one's still-compressed bytes/name/method/CRC/declared size out
    /// of that same stream, in the same order, and reassembles the archive
    /// under SPEC-03's pinned ZIP writer settings. This is IO-A7's plan with
    /// every slot taking the `Emit::Raw` arm — the whole "no parts are
    /// dirty" case, which on the checked-in `corpus/00_smoke` fixtures
    /// reproduces the original file **byte for byte** (proven below
    /// through this method, and independently at the layer beneath by
    /// `crates/xenon-opc/tests/roundtrip_write.rs`, whose own module doc
    /// explains why byte identity — as opposed to mere semantic
    /// equivalence — is a property of how those fixtures were built).
    ///
    /// # What is NOT implemented, stated plainly
    ///
    /// 1. **Dirty-part *merge* rewriting.** There is no App K B.5-shaped
    ///    re-emit path here: this method never asks "which parts changed,
    ///    merge only those deltas into the container." It always takes the
    ///    raw-copy-every-member arm over whatever `self.current` already
    ///    is. That is not the same as "cannot lose an edit because there
    ///    are no edits" (true before this run) — [`Engine::set_run_text`],
    ///    [`Engine::set_shape_transform`], and [`Engine::add_slide`] now
    ///    exist, and each one's own `*_and_reserialize_recording` primitive
    ///    already returns a complete, valid, freshly-reserialized `.pptx`
    ///    byte blob, which becomes the new `self.current`. So a `serialize`
    ///    call after a mutation *does* return the edited bytes — but only
    ///    because the mutation primitive did its own full re-save, not
    ///    because this method merges anything. `xenon_model`'s
    ///    `emit_children` merge (a true incremental, only-touch-what-changed
    ///    write path) remains unwired here.
    /// 2. **Loss-summary computation.** No detector runs. The returned
    ///    `String` is the fixed [`UNEDITED_LOSS_SUMMARY`] constant, which
    ///    labels itself `"detector":"not-run"` for exactly this reason.
    ///    `xenon_opc::package_loss::detect_package_losses` (IO-A4 steps
    ///    1-4 at the container layer) does exist one crate down, but it
    ///    takes a `ChangeSet` describing which deltas are *authorized*,
    ///    and with no mutation surface the only `ChangeSet` this crate
    ///    could construct is the empty one — against a byte-identical
    ///    output that reduces to a tautology, and calling it would dress
    ///    up "we made no edits" as "we verified no loss". The two are not
    ///    the same claim, and this method makes only the first.
    /// 3. **The `E_SERIALIZE` zero-silent-loss gate** (SPEC-03 step 6 /
    ///    App D row 9: unexplained findings mean the error is returned and
    ///    *no bytes* are emitted) therefore cannot fire, because (2) never
    ///    produces a finding. `E_SERIALIZE` is reachable from here only
    ///    through the writer's own format ceilings — see
    ///    [`crate::error::map_write_error`].
    /// 4. **Per-operation limits/options.** `OpcLimits::default()` is used,
    ///    matching [`Engine::open`]; API-REQ-19's "engine-wide limits fixed
    ///    at open" is honored only in the sense that both calls use the
    ///    same defaults — `open` does not yet store a limits profile for
    ///    `serialize` to inherit, because `opts_json` is still unparsed.
    ///
    /// `&mut self` matches the spec signature exactly. This method's own
    /// body does not itself mutate anything (it only reads `self.current`),
    /// but SPEC-03's "repeated serialization of an unchanged engine is
    /// byte-identical; `serialize` never rebases the as-opened baseline" is
    /// a statement about a method that *may* touch engine state, and a real
    /// dirty-part merge path will. Taking `&mut` now means that lands
    /// without an API break — and the repeat-call byte-identity property is
    /// pinned by a test below regardless. "Never rebases the as-opened
    /// baseline" is honored structurally: `self.opened` (the
    /// `reset_mutations` restore point) is a field this method never
    /// touches at all.
    ///
    /// # Errors
    /// Container-class errors if the retained bytes' central directory
    /// cannot be re-read (in practice unreachable: [`Engine::open`]
    /// already parsed the same bytes successfully, and they are immutable
    /// afterwards — but it is mapped rather than unwrapped, because
    /// "cannot happen" is not a licence to panic under this crate's
    /// `clippy::unwrap_used` deny), and `E_SERIALIZE` / `E_RESOURCE` /
    /// `E_NOT_OPC` from the writer per [`crate::error::map_write_error`].
    /// Both stages report as `serialize.zip` (SPEC-19 OBS-REQ-5's stage
    /// vocabulary: `serialize.emit` / `serialize.zip` / `serialize.loss`;
    /// this method only ever reaches the middle one, since it emits
    /// nothing and detects nothing). Also `E_CANCELLED` (code 5): the
    /// writer's per-member poll point (once per still-clean member, before
    /// its raw bytes are read — see
    /// `xenon_opc::writer::reserialize_unedited_cancellable`) is driven by
    /// this `Engine`'s own [`Engine::cancel_handle`] token, snapshotted
    /// fresh at entry; a cancel observed there stops the copy loop and this
    /// method returns the real record (`details:
    /// {start_epoch, observed_epoch}`) captured at the moment the poll
    /// closure saw it, staged `serialize.zip` like every other failure
    /// here.
    pub fn serialize(&mut self) -> Result<(Vec<u8>, String), XnError> {
        let opc_limits = OpcLimits::default();
        let inventory = read_inventory(&self.current, &opc_limits)
            .map_err(|e| map_container_error("serialize.zip", &e))?;
        let token = self.cancel_handle().token();
        let mut cancel_error: Option<XnError> = None;
        let bytes = reserialize_unedited_cancellable(
            &self.current,
            &inventory.members,
            &opc_limits,
            &inventory.comment,
            &mut || match token.check("serialize.zip") {
                Ok(()) => true,
                Err(err) => {
                    cancel_error = Some(err);
                    false
                }
            },
        )
        .map_err(|e| match e {
            // The exact record the poll closure captured above, with the
            // real epoch pair — not re-derived, so it cannot race a second
            // cancel that lands between the poll and this line. `unwrap_or`
            // is unreachable in practice (`Cancelled` is returned only right
            // after the closure sets `cancel_error`) but degrades to a
            // generic-but-correctly-coded record rather than panicking if
            // that invariant is ever violated.
            WriteError::Cancelled => cancel_error
                .take()
                .unwrap_or_else(|| XnError::new(XnCode::Cancelled, "serialize.zip", "E_CANCELLED")),
            other => map_write_error("serialize.zip", &other),
        })?;
        // Which summary is a fact about the document, not about this
        // method: an empty ChangeSet means nothing was mutated since
        // `open`/`reset_mutations`, so the verbatim claim holds; a
        // non-empty one means it does not. See [`EDITED_LOSS_SUMMARY`].
        let summary =
            if self.changeset.touches().is_empty() && self.changeset.structure().is_empty() {
                UNEDITED_LOSS_SUMMARY
            } else {
                EDITED_LOSS_SUMMARY
            };
        Ok((bytes, String::from(summary)))
    }

    /// The session's current document bytes — every mutation applied so
    /// far, in `.pptx` form.
    ///
    /// **Not** SPEC-07's `serialize`, which is `-> Result<(Vec<u8>,
    /// String), XnError>` and additionally runs IO-A4 step 6 (the
    /// zero-silent-loss check, `E_SERIALIZE` on any unexplained delta) and
    /// returns a loss-report JSON alongside the bytes. This accessor makes
    /// no such claim: it hands back exactly what the last successful
    /// mutation produced. It exists so a caller — including this crate's
    /// own tests — can feed the session's real bytes and its real
    /// [`Engine::last_changeset`] to
    /// [`crate::container_loss::verify_no_silent_loss`], which is the
    /// container half of what `serialize` will one day do internally.
    #[must_use]
    pub fn document_bytes(&self) -> &[u8] {
        &self.current
    }
}
