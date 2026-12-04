//! `apply_transaction`: a batch of ops, applied whole or not at all.

use super::changes::transaction_result_json;
use super::history::BeforeTheme;
use super::{find_shape_by_hex, Engine};
use crate::error::{XnCode, XnError};
use crate::transaction::TxnOp;
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// App. L C.2's `apply_transaction` result payload: "lists applied ops and
/// the parts marked dirty".
///
/// Hand-built, like every other JSON this crate emits (no `serde_json`
/// exists in this workspace — [`crate::json`]'s own doc comment carries the
/// reasoning), through [`json_string`](crate::error::json_string) so a target or part name carrying a
/// quote or a backslash cannot break the envelope. Field order is fixed
/// and pinned by this module's own tests, the same posture
/// [`crate::error::XnError::record`]'s field-order test established.
///
/// `reset_all` contributes an entry with no `target` field at all rather
/// than a `"target":null` placeholder: it addresses the session, not an
/// object, and a null would invite a consumer to treat "no target" and
/// "target unknown" as the same thing.
/// What `apply_transaction`'s pre-pass resolved one op's target to.
///
/// **An enum rather than parallel vectors**, which is what this used to be
/// (`Vec<Option<(String, ObjectId)>>`) until `group_shapes` arrived with a
/// LIST of targets. A second parallel vector for multi-target ops would
/// have left `apply_one_op` free to read the wrong one for an op, with
/// nothing but convention stopping it; one enum per op makes the shape of
/// the resolution part of the type.
enum Resolved {
    /// No shape target: session-level, slide-addressed, or targetless ops.
    Nothing,
    /// One shape, on one part.
    Shape(String, ObjectId),
    /// Several shapes, all on the SAME part — the pre-pass refuses the op
    /// otherwise, so holding one part name here is a checked fact, not an
    /// assumption.
    Shapes(String, Vec<ObjectId>),
}

/// What one applied op created, if anything, for the result's `created`
/// field.
///
/// `Slide` carries the new slide's presentation index as well as its id,
/// because every op that addresses a slide does so by index: handing back
/// only the id would leave a caller to look the index up before it could
/// put anything on the slide it just made.
pub(super) enum Created {
    Shape(ObjectId),
    Slide { id: ObjectId, index: u32 },
}

impl Engine {
    /// SPEC-07's `apply_transaction` (App. L C.2 / SPEC-01 DM-REQ-17/18):
    /// the one mutation entry point every binding shares. `txn_json` is
    /// `{"ops":[...]}` over the frozen v0.1 op set; the return value is the
    /// result JSON described below.
    ///
    /// **What this adds is reach, not capability.** The ops dispatch to
    /// [`Engine::set_run_text`], [`Engine::set_shape_transform`],
    /// [`Engine::reset_mutations`], [`Engine::add_shape`] and
    /// [`Engine::delete_shape`], each of which wraps a write primitive that
    /// existed and was tested before it had an op name. Their value is that
    /// they were unreachable from
    /// `xenon-ffi`/`xenon-wasm`: `crates/xenon-core/tests/layer_check.rs`'s
    /// ARCH-REQ-1 edge set forbids those crates from calling
    /// `xenon_model::edit` directly, and the typed Rust signatures
    /// (`ObjectId`, `ShapeTransformEdit`) do not cross a C ABI anyway.
    /// DM-REQ-17's whole design — "mutation crosses every boundary as one
    /// `apply_transaction(txn_json)` call" — is what this method
    /// implements. The grammar itself lives in [`crate::transaction`];
    /// read that module's doc comment for the op set, the `E_INVALID_ARG`
    /// vs. `E_MUTATION_REJECTED` split, and the one target form it
    /// recognizes but cannot resolve.
    ///
    /// **Atomicity (DM-REQ-18), and how it is actually achieved.** The
    /// spec's implementation sketch is "validate *all* ops first ... on
    /// any failure, undo in reverse". This method does the first half only
    /// as far as it honestly can — the grammar and DM-REQ-17's value
    /// ranges are checked before anything is applied, and so is every op's
    /// *target resolution* ([`Engine::resolve_shape_target`], the
    /// "targets resolve" clause) — and then achieves the rest with a
    /// **snapshot/rollback** around the whole op list rather than per-op
    /// undo entries: the remaining refusals (a paragraph/run ordinal past
    /// the end of a real shape, text carrying a character XML 1.0 forbids,
    /// a shape with no `p:spPr` to write an `a:xfrm` into) are the write
    /// primitive's own to detect and it detects them mid-apply. What
    /// DM-REQ-18 actually requires is observable — "no partial state is
    /// observable from any read accessor" — and that is what the snapshot
    /// delivers: on any failure `current`, `package` and the API-REQ-17
    /// ChangeSet all revert to exactly their pre-call values. The cost,
    /// stated rather than hidden, is one clone of the document bytes per
    /// transaction (and one re-open on the failure path only); the
    /// per-op undo journal the spec sketches would avoid that copy and is
    /// a `xenon-model` change, not something this method can synthesize.
    ///
    /// **Result JSON**, App. L C.2's "lists applied ops and the parts
    /// marked dirty":
    /// `{"result_version":"0.1","applied":[{"op":...,"target":...}],
    /// "dirty_parts":[...]}`. `dirty_parts` is *derived*, not declared —
    /// it is the set of parts named by the ChangeSet records this very
    /// transaction appended, first-appearance order, deduplicated with a
    /// `Vec` (ARCH-REQ-18/DM-REQ-14 ban hashed containers on
    /// output-affecting paths). Only touch records contribute, because the
    /// two mutating ops in the frozen set produce touches and nothing
    /// structural — pinned by this module's own
    /// `set_run_text_records_that_mutation_instead_not_the_add_slide_one`
    /// and `set_shape_transform_records_one_touch_per_applied_field` tests,
    /// both of which assert `structure().is_empty()`. An op that changes
    /// the part *set* (only `add_slide` does, and it is not in the frozen
    /// whitelist) would need that arm added here.
    ///
    /// A `reset_all` transaction reports `dirty_parts:[]`: it empties the
    /// log rather than adding to it, so there is no record to derive a
    /// part name from. That is honest — after a reset no part is dirty
    /// relative to the as-opened document, which is precisely what
    /// `reset_all` means.
    ///
    /// **Not implemented, and not faked:** App. E's `transactions[]`
    /// ChangeSet projection (`{txn_id, seq, op, target, old, new}`). This
    /// method appends to the same typed [`ChangeSet`]
    /// [`Engine::last_changeset`] already returns, so a caller sees the
    /// mutation recorded; but no `txn_id` generation counter and no `seq`
    /// exist anywhere in this workspace, and `last_changeset` still
    /// returns `&ChangeSet` rather than App. E's envelope for the reasons
    /// this module's own doc comment records. Inventing a `txn_id` here
    /// would put a fabricated field into the one log a supervision UI is
    /// meant to trust.
    ///
    /// # Errors
    /// - `E_INVALID_ARG` for any envelope, type, op-name or target-shape
    ///   problem (nothing has been applied: parsing precedes everything).
    /// - `E_MUTATION_REJECTED` (catalog code 8) for a DM-REQ-17 value
    ///   violation, for `reset_all` sharing a transaction, and for a target
    ///   that parses but resolves to no shape on any slide of this deck.
    /// - Whatever [`crate::error::map_edit_error`] classifies a write
    ///   primitive's own mid-apply refusal as — `E_RANGE` for an
    ///   out-of-range paragraph/run ordinal, `E_MUTATION_REJECTED` for
    ///   text XML 1.0 forbids, and so on. Those errors carry the
    ///   primitive's own stage (`set_run_text`, not `apply_transaction`),
    ///   deliberately: the stage names where the failure was detected.
    pub fn apply_transaction(&mut self, txn_json: &str) -> Result<String, XnError> {
        use crate::transaction::TxnOp;

        let ops = crate::transaction::parse_transaction(txn_json)?;
        match ops.as_slice() {
            [TxnOp::Undo] => return self.step_history(true, &ops),
            [TxnOp::Redo] => return self.step_history(false, &ops),
            _ => {}
        }
        let group = crate::transaction::parse_undo_group(txn_json)?;
        // A transaction in the same group as the one before it joins that
        // step: the version to go back to is the one from before the group.
        let joins =
            group.is_some() && group == self.history.open_group && !self.history.back.is_empty();
        let before = (!joins).then(|| self.snapshot());
        let result = self.apply_parsed(ops)?;
        if let Some(step) = before {
            self.history.push_back(step);
        }
        self.history.forward.clear();
        self.history.open_group = group;
        Ok(result)
    }

    /// A parsed transaction other than `undo`/`redo`, all of it or none.
    fn apply_parsed(&mut self, ops: Vec<crate::transaction::TxnOp>) -> Result<String, XnError> {
        use crate::transaction::{rejected, TxnOp, ORIGINAL_LOOK};

        let back = ops
            .iter()
            .position(|op| matches!(op, TxnOp::SetTheme { id } if id == ORIGINAL_LOOK));
        if let Some(index) = back {
            if ops.len() != 1 {
                return Err(rejected(
                    index,
                    "set_theme",
                    None,
                    "going back to the original look is sent alone",
                ));
            }
            self.restore_look()?;
            // Every picture of the document is out of date.
            let mut parts = self.ordered_slide_part_names();
            parts.push("/ppt/presentation.xml".to_string());
            return Ok(transaction_result_json(&ops, &[None], parts));
        }

        let themes = ops.iter().any(|op| matches!(op, TxnOp::SetTheme { .. }));
        let first_theme = (themes && self.before_theme.is_none()).then(|| BeforeTheme {
            bytes: self.current.clone().into(),
            log: self.changeset.clone(),
            since: Vec::new(),
        });
        let result = self.apply_ops(&ops)?;
        if first_theme.is_some() {
            self.before_theme = first_theme;
        }
        if let Some(before) = self.before_theme.as_mut() {
            let edits: Vec<TxnOp> = ops
                .into_iter()
                .filter(|op| !matches!(op, TxnOp::SetTheme { .. }))
                .collect();
            if !edits.is_empty() {
                before.since.push(edits);
            }
        }
        Ok(result)
    }

    /// One parsed transaction, all of it or none.
    pub(super) fn apply_ops(
        &mut self,
        ops: &[crate::transaction::TxnOp],
    ) -> Result<String, XnError> {
        // DM-REQ-17's "targets resolve" pre-validation, before any op runs:
        // one lookup per op, answered from the document as it is *now*.
        //
        // **Two target spaces, both checked here.** Every op but one
        // addresses a shape by ObjectId; `add_shape` addresses a slide by
        // 0-based index, because the shape it names does not exist yet.
        // Checking only the first would have let a transaction with a
        // nonexistent `slide` pass validation, apply its earlier ops, and
        // then fail mid-list -- exactly the partial application DM-REQ-17's
        // "nothing applied" clause forbids. (The snapshot below would still
        // have rolled it back, so this is about reporting the caller's
        // mistake as the *pre-validation* failure it is, rather than as a
        // mid-apply internal error.)
        let mut targets: Vec<Resolved> = Vec::with_capacity(ops.len());
        for (index, op) in ops.iter().enumerate() {
            for slide in [op.slide_index(), op.destination_slide_index()]
                .into_iter()
                .flatten()
            {
                if self.slide_part_name(slide).is_none() {
                    return Err(crate::transaction::rejected(
                        index,
                        op.name(),
                        op.target(),
                        &format!(
                            "slide {slide} is outside this document's {} slide(s)",
                            self.slide_count()
                        ),
                    ));
                }
            }
            let resolved = if let Some(list) = op.shape_hexes() {
                // **Multi-target: every entry must resolve, and all to ONE
                // part.** The write primitive takes a single part name, so
                // a group spanning two slides is not merely unsupported --
                // it has no meaning, and applying it would group only the
                // members that happened to share the first one's slide.
                let mut part: Option<String> = None;
                let mut ids: Vec<ObjectId> = Vec::with_capacity(list.len());
                for hex in list {
                    let (found_part, id) = self.resolve_shape_target(hex).ok_or_else(|| {
                        crate::transaction::rejected(
                            index,
                            op.name(),
                            Some(hex),
                            "target resolves to no shape on any slide of this document",
                        )
                    })?;
                    match &part {
                        None => part = Some(found_part),
                        Some(first) if *first != found_part => {
                            return Err(crate::transaction::rejected(
                                index,
                                op.name(),
                                Some(hex),
                                &format!(
                                    "is on {found_part}, but an earlier target is on {first}; \
                                     every member of one group must be on the same slide"
                                ),
                            ));
                        }
                        Some(_) => {}
                    }
                    ids.push(id);
                }
                match part {
                    Some(part) => Resolved::Shapes(part, ids),
                    // Unreachable: the grammar refuses a list shorter than
                    // two. Answered as nothing-resolved rather than a panic,
                    // and `apply_one_op` turns that into E_INTERNAL.
                    None => Resolved::Nothing,
                }
            } else if let Some(hex) = op.shape_hex() {
                let (part, id) = self.resolve_shape_target(hex).ok_or_else(|| {
                    crate::transaction::rejected(
                        index,
                        op.name(),
                        op.target(),
                        "target resolves to no shape on any slide of this document",
                    )
                })?;
                Resolved::Shape(part, id)
            } else {
                Resolved::Nothing
            };
            targets.push(resolved);
        }

        let snapshot_bytes = self.current.clone();
        let snapshot_log = self.changeset.clone();
        let touches_before = self.changeset.touches().len();
        let structure_before = self.changeset.structure().len();

        // Parallel to `ops`: what each op created, if anything. Built during
        // apply, so a rolled-back transaction never produces one -- the
        // early `return` below leaves this vector dropped.
        let mut created: Vec<Option<Created>> = Vec::with_capacity(ops.len());
        for (index, op) in ops.iter().enumerate() {
            let target = targets.get(index).unwrap_or(&Resolved::Nothing);
            match self.apply_one_op(op, target) {
                Ok(new) => created.push(new),
                Err(e) => {
                    self.restore(snapshot_bytes, snapshot_log);
                    return Err(e);
                }
            }
        }

        Ok(transaction_result_json(
            ops,
            &created,
            self.dirty_parts_since(touches_before, structure_before),
        ))
    }

    /// Dispatch one already-validated op. `target` is the
    /// [`Engine::resolve_shape_target`] answer for ops that address a
    /// shape, and `None` for `reset_all` — an op whose target failed to
    /// resolve never reaches here, so a missing target for a shape op is a
    /// detected-impossible and is reported as such rather than silently
    /// skipped.
    /// Returns what this op created, if anything — `add_shape`,
    /// `duplicate_shape`, `group_shapes` and `add_title` create a shape,
    /// and `add_slide` a slide (see [`Created`]). Deliberately a return
    /// value rather than a field on `Engine`: session state would have to be restored by
    /// [`Engine::apply_transaction`]'s own snapshot/rollback, one more
    /// thing to remember on precisely the path DM-REQ-18 requires to leave
    /// no observable partial state behind. A rolled-back transaction never
    /// reaches the line that collects this.
    fn apply_one_op(&mut self, op: &TxnOp, target: &Resolved) -> Result<Option<Created>, XnError> {
        /// The pre-pass resolved every shape target before any op ran, so a
        /// mismatch here means this method and `apply_transaction` disagree
        /// about which ops carry one — a bug in this file, not a caller
        /// mistake, hence `E_INTERNAL`. One helper for every single-target
        /// arm rather than a copy per arm, because a copy per arm is a
        /// place per arm for the message to drift.
        fn one<'a>(target: &'a Resolved, op: &str) -> Result<(&'a str, ObjectId), XnError> {
            match target {
                Resolved::Shape(part, shape_id) => Ok((part.as_str(), *shape_id)),
                _ => Err(XnError::new(
                    XnCode::Internal,
                    "apply_transaction",
                    format!("E_INTERNAL: a {op} op reached apply with no resolved target"),
                )),
            }
        }

        /// The same guarantee for the one op resolved to a LIST.
        fn many<'a>(target: &'a Resolved, op: &str) -> Result<(&'a str, &'a [ObjectId]), XnError> {
            match target {
                Resolved::Shapes(part, ids) => Ok((part.as_str(), ids.as_slice())),
                _ => Err(XnError::new(
                    XnCode::Internal,
                    "apply_transaction",
                    format!("E_INTERNAL: a {op} op reached apply with no resolved target list"),
                )),
            }
        }

        /// A slide index the pre-pass already confirmed exists. Written as
        /// a real error rather than an `expect` because "cannot fail" is a
        /// claim about two pieces of code agreeing, and this crate denies
        /// `expect` for exactly that class of claim.
        fn slide_part(engine: &Engine, slide: u32, op: &str) -> Result<String, XnError> {
            engine.slide_part_name(slide).ok_or_else(|| {
                XnError::new(
                    XnCode::Internal,
                    "apply_transaction",
                    format!("E_INTERNAL: a {op} op reached apply with an unresolvable slide"),
                )
            })
        }

        match op {
            TxnOp::SetRunText {
                paragraph,
                run,
                text,
                ..
            } => {
                let (part, shape_id) = one(target, "set_run_text")?;
                self.set_run_text(part, shape_id, *paragraph, *run, text)?;
                Ok(None)
            }
            TxnOp::SetShapeTransform { edit, .. } => {
                let (part, shape_id) = one(target, "set_shape_transform")?;
                self.set_shape_transform(part, shape_id, *edit)?;
                Ok(None)
            }
            TxnOp::ResetAll => {
                self.reset_mutations();
                Ok(None)
            }
            // Taken in `apply_transaction`, never dispatched: each is the
            // sole op of its transaction and moves the whole document.
            TxnOp::Undo | TxnOp::Redo => Err(crate::transaction::rejected(
                0,
                op.name(),
                None,
                "undo and redo are sent alone",
            )),
            TxnOp::AddPicture {
                slide,
                spec,
                image,
                format,
            } => {
                let part = slide_part(self, *slide, "add_picture")?;
                let id = self.add_picture(&part, spec, image, *format)?;
                Ok(Some(Created::Shape(id)))
            }
            TxnOp::AddShape { slide, spec } => {
                let part = slide_part(self, *slide, "add_shape")?;
                // Handed back so the result can report it: the caller has
                // no other way to learn the id of the thing it just made.
                let id = self.add_shape(&part, spec.clone())?;
                Ok(Some(Created::Shape(id)))
            }
            TxnOp::DeleteShape { .. } => {
                let (part, shape_id) = one(target, "delete_shape")?;
                self.delete_shape(part, shape_id)?;
                Ok(None)
            }
            TxnOp::SetRunStyle {
                paragraph,
                run,
                edit,
                ..
            } => {
                let (part, shape_id) = one(target, "set_run_style")?;
                self.set_run_style(part, shape_id, *paragraph, *run, edit.clone())?;
                Ok(None)
            }
            // The four `a:rPr` attribute ops land on the same engine
            // method as `set_run_style`, because they ARE that method --
            // one `RunStyleEdit` field each. The op name is carried
            // through `op.name()` so a refusal still says which op the
            // caller actually wrote.
            TxnOp::SetRunAttr {
                op,
                paragraph,
                run,
                edit,
                ..
            } => {
                let (part, shape_id) = one(target, op.name())?;
                self.set_run_style(part, shape_id, *paragraph, *run, edit.clone())?;
                Ok(None)
            }
            // The three `a:pPr` attribute ops, same shape as the four
            // `a:rPr` ones above: one engine method, one field each, the
            // op name carried through so a refusal names the right op.
            TxnOp::SetParaAttr {
                op,
                paragraph,
                edit,
                ..
            } => {
                let (part, shape_id) = one(target, op.name())?;
                self.set_paragraph_props(part, shape_id, *paragraph, edit.clone())?;
                Ok(None)
            }
            // The three `a:bodyPr` ops, same one-variant-many-names shape
            // as the run and paragraph attribute families above.
            TxnOp::SetBodyAttr { op, edit, .. } => {
                let (part, shape_id) = one(target, op.name())?;
                self.set_body_props(part, shape_id, *edit)?;
                Ok(None)
            }
            // The four `a:ln` style ops, same one-variant-many-names
            // shape: each is one `ShapeLineEdit` field, and the method
            // they land on is the one `set_shape_line` itself uses.
            TxnOp::SetLineAttr { op, line, .. } => {
                let (part, shape_id) = one(target, op.name())?;
                self.set_shape_line(part, shape_id, line.clone())?;
                Ok(None)
            }
            TxnOp::SetPictureCrop { crop, .. } => {
                let (part, shape_id) = one(target, "set_picture_crop")?;
                self.set_picture_crop(part, shape_id, *crop)?;
                Ok(None)
            }
            TxnOp::SetShapeSoftEdge { radius_emu, .. } => {
                let (part, shape_id) = one(target, "set_shape_soft_edge")?;
                self.set_shape_soft_edge(part, shape_id, *radius_emu)?;
                Ok(None)
            }
            TxnOp::SetShapeAdjust { edit, .. } => {
                let (part, shape_id) = one(target, "set_shape_adjust")?;
                self.set_shape_adjust(part, shape_id, *edit)?;
                Ok(None)
            }
            TxnOp::SetShapeIdentity { op, edit, .. } => {
                let (part, shape_id) = one(target, op.name())?;
                self.set_shape_identity(op.name(), part, shape_id, edit.clone())?;
                Ok(None)
            }
            TxnOp::SetShapeGeometry { preset, .. } => {
                let (part, shape_id) = one(target, "set_shape_geometry")?;
                self.set_shape_geometry(part, shape_id, preset.clone())?;
                Ok(None)
            }
            TxnOp::SetParagraphAlign {
                paragraph, align, ..
            } => {
                let (part, shape_id) = one(target, "set_paragraph_align")?;
                self.set_paragraph_align(part, shape_id, *paragraph, *align)?;
                Ok(None)
            }
            TxnOp::SetShapeFill { fill, .. } => {
                let (part, shape_id) = one(target, "set_shape_fill")?;
                self.set_shape_fill(part, shape_id, fill.clone())?;
                Ok(None)
            }
            TxnOp::ReorderShapeZ { direction, .. } => {
                let (part, shape_id) = one(target, "reorder_shape_z")?;
                self.reorder_shape_z(part, shape_id, *direction)?;
                Ok(None)
            }
            TxnOp::DuplicateShape { to_slide, .. } => {
                let (part, shape_id) = one(target, "duplicate_shape")?;
                let id = match to_slide {
                    Some(slide) => {
                        let dest = slide_part(self, *slide, "duplicate_shape")?;
                        self.copy_shape_to_slide(part, shape_id, &dest)?
                    }
                    None => self.duplicate_shape(part, shape_id)?,
                };
                Ok(Some(Created::Shape(id)))
            }
            TxnOp::SetShapeLine { line, .. } => {
                let (part, shape_id) = one(target, "set_shape_line")?;
                self.set_shape_line(part, shape_id, line.clone())?;
                Ok(None)
            }
            TxnOp::InsertParagraph { at, text, .. } => {
                let (part, shape_id) = one(target, "insert_paragraph")?;
                self.insert_paragraph(part, shape_id, *at, text.clone())?;
                Ok(None)
            }
            TxnOp::DeleteParagraph { paragraph, .. } => {
                let (part, shape_id) = one(target, "delete_paragraph")?;
                self.delete_paragraph(part, shape_id, *paragraph)?;
                Ok(None)
            }
            TxnOp::InsertRun {
                paragraph,
                at,
                text,
                ..
            } => {
                let (part, shape_id) = one(target, "insert_run")?;
                self.insert_run(part, shape_id, *paragraph, *at, text.clone())?;
                Ok(None)
            }
            TxnOp::DeleteRun { paragraph, run, .. } => {
                let (part, shape_id) = one(target, "delete_run")?;
                self.delete_run(part, shape_id, *paragraph, *run)?;
                Ok(None)
            }
            TxnOp::SplitRun {
                paragraph, run, at, ..
            } => {
                let (part, shape_id) = one(target, "split_run")?;
                self.split_run(part, shape_id, *paragraph, *run, *at)?;
                Ok(None)
            }
            TxnOp::SetRunHyperlink {
                paragraph,
                run,
                url,
                ..
            } => {
                let (part, shape_id) = one(target, "set_run_hyperlink")?;
                self.set_run_hyperlink(part, shape_id, *paragraph, *run, url.clone())?;
                Ok(None)
            }
            TxnOp::SetParagraphBullet {
                paragraph, bullet, ..
            } => {
                let (part, shape_id) = one(target, "set_paragraph_bullet")?;
                self.set_paragraph_bullet(part, shape_id, *paragraph, bullet.clone())?;
                Ok(None)
            }
            TxnOp::SetShapeShadow { shadow, .. } => {
                let (part, shape_id) = one(target, "set_shape_shadow")?;
                self.set_shape_shadow(part, shape_id, shadow.clone())?;
                Ok(None)
            }
            TxnOp::GroupShapes { .. } => {
                let (part, ids) = many(target, "group_shapes")?;
                let part = part.to_string();
                let ids = ids.to_vec();
                let id = self.group_shapes(&part, &ids)?;
                Ok(Some(Created::Shape(id)))
            }
            TxnOp::UngroupShapes { .. } => {
                let (part, group_id) = one(target, "ungroup_shapes")?;
                self.ungroup_shapes(part, group_id)?;
                Ok(None)
            }
            TxnOp::SetSlideSize {
                cx_emu,
                cy_emu,
                size_type,
            } => {
                self.set_slide_size(*cx_emu, *cy_emu, size_type.as_deref())?;
                Ok(None)
            }
            TxnOp::SetSlideHidden { slide, hidden } => {
                let part = slide_part(self, *slide, "set_slide_hidden")?;
                self.set_slide_show(&part, !*hidden)?;
                Ok(None)
            }
            TxnOp::SetSlideName { slide, name } => {
                let part = slide_part(self, *slide, "set_slide_name")?;
                self.set_slide_name(&part, name)?;
                Ok(None)
            }
            TxnOp::SetSlideNotes { slide, text } => {
                self.set_slide_notes(*slide, text)?;
                Ok(None)
            }
            TxnOp::ArrangeShapes { op, to_slide, .. } => {
                let (part, ids) = many(target, op.name())?;
                let part = part.to_string();
                let ids = ids.to_vec();
                self.arrange_shapes(&part, &ids, *op, *to_slide)?;
                Ok(None)
            }
            TxnOp::SetSlideTransition { op, slide, edit } => {
                let part = slide_part(self, *slide, op.name())?;
                self.set_slide_transition(op.name(), &part, *edit)?;
                Ok(None)
            }
            TxnOp::SetShapeAlpha {
                which,
                alpha_pct1000,
                ..
            } => {
                let (part, shape_id) = one(target, crate::transaction::alpha_op_name(*which))?;
                self.set_shape_alpha(part, shape_id, *which, *alpha_pct1000)?;
                Ok(None)
            }
            TxnOp::SetTheme { id } => {
                self.set_theme(id)?;
                Ok(None)
            }
            TxnOp::SetSlideBackground { slide, fill } => {
                let part = slide_part(self, *slide, "set_slide_background")?;
                self.set_slide_background(&part, fill.clone())?;
                Ok(None)
            }
            TxnOp::AddTitle { slide, text } => {
                let part = slide_part(self, *slide, "add_title")?;
                let id = self.add_title(&part, text.clone())?;
                Ok(Some(Created::Shape(id)))
            }
            TxnOp::SetShapePictureFill { image, format, .. } => {
                let (part, shape_id) = one(target, "set_shape_picture_fill")?;
                self.set_shape_picture_fill(part, shape_id, image, *format)?;
                Ok(None)
            }
            TxnOp::SetShapeGradient { edit, .. } => {
                let (part, shape_id) = one(target, "set_shape_gradient")?;
                self.set_shape_gradient(part, shape_id, edit)?;
                Ok(None)
            }
            TxnOp::DeleteSlide { .. }
            | TxnOp::ReorderSlide { .. }
            | TxnOp::DuplicateSlide { .. }
            | TxnOp::AddSlide(_) => self.apply_slide_lifecycle_op(op),
            TxnOp::AddTable { slide, spec } => {
                let part = slide_part(self, *slide, "add_table")?;
                Ok(Some(Created::Shape(self.add_table(&part, *spec)?)))
            }
            TxnOp::TableOp { edit, .. } => {
                let (part, shape_id) = one(target, edit.op_name())?;
                self.edit_table(part, shape_id, edit)?;
                Ok(None)
            }
        }
    }

    /// The four ops that add, remove or move a whole slide. They take no
    /// resolved target: a slide is named by its place in the deck.
    fn apply_slide_lifecycle_op(&mut self, op: &TxnOp) -> Result<Option<Created>, XnError> {
        match op {
            TxnOp::DeleteSlide { slide } => {
                self.delete_slide(*slide)?;
                Ok(None)
            }
            TxnOp::ReorderSlide { slide, to } => {
                self.reorder_slide(*slide, *to)?;
                Ok(None)
            }
            TxnOp::DuplicateSlide { slide } => {
                let new_part = self.duplicate_slide(*slide)?;
                self.created_slide(&new_part, "duplicate_slide").map(Some)
            }
            TxnOp::AddSlide(new) => {
                let new_part = match new.layout {
                    Some(kind) => self.add_layout_slide(kind, new.near)?,
                    None => self.add_slide()?,
                };
                self.created_slide(&new_part, "add_slide").map(Some)
            }
            // `apply_one_op` sends only those four here.
            other => Err(XnError::new(
                XnCode::Internal,
                "apply_transaction",
                format!("E_INTERNAL: {} is not a slide lifecycle op", other.name()),
            )),
        }
    }

    /// What `op` reports for the slide part it just made: its id, and
    /// where it now stands.
    ///
    /// The index is looked up in presentation order rather than assumed
    /// (`slide_count() - 1` for a new slide, `slide + 1` for a copy):
    /// whether a primitive appends to `p:sldIdLst` or inserts is its
    /// business, and a caller told the wrong index would put its next
    /// shape on the wrong slide.
    fn created_slide(&self, new_part: &str, op: &str) -> Result<Created, XnError> {
        let index = self
            .ordered_slide_part_names()
            .iter()
            .position(|p| p == new_part)
            .and_then(|i| u32::try_from(i).ok())
            .ok_or_else(|| {
                XnError::new(
                    XnCode::Internal,
                    "apply_transaction",
                    format!(
                        "E_INTERNAL: {op} minted {new_part} but it is not in presentation order"
                    ),
                )
            })?;
        Ok(Created::Slide {
            id: ObjectId::derive_part(new_part),
            index,
        })
    }

    /// Put the session back exactly as `apply_transaction` found it. Same
    /// posture as [`Engine::reset_mutations`]'s own re-open: the bytes
    /// being restored parsed successfully moments ago, so the re-open
    /// cannot fail for a reason `open` did not already reject; if it
    /// somehow did, the previously-parsed `package` is retained rather
    /// than the engine being left holding a document that disagrees with
    /// its own bytes.
    pub(super) fn restore(&mut self, bytes: Vec<u8>, log: ChangeSet) {
        if let Ok(package) = Package::open(&bytes, &OpcLimits::default(), &XmlLimits::default()) {
            self.package = package;
        }
        self.current = bytes;
        self.changeset = log;
    }

    pub(super) fn slide_part_name(&self, slide: u32) -> Option<String> {
        let index = usize::try_from(slide).ok()?;
        self.ordered_slide_part_names().into_iter().nth(index)
    }

    fn resolve_shape_target(&self, hex: &str) -> Option<(String, ObjectId)> {
        for name in self.ordered_slide_part_names() {
            let Some(part) = self.package.part(&name) else {
                continue;
            };
            let Ok(tree) = part.xml(&self.xml_limits) else {
                continue;
            };
            let mut diags = Vec::new();
            let Ok(Some(lifted)) = lift_part(tree, &name, &mut diags) else {
                continue;
            };
            if let Some(id) = find_shape_by_hex(&lifted.tree.shapes, hex) {
                return Some((name, id));
            }
        }
        None
    }
}
