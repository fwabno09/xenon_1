//! What a mutation changed: adopting an edited document, the ChangeSet
//! it declares, and putting the opened document back.

use super::apply::Created;
use super::Engine;
use crate::error::{json_string, map_changeset_error, map_package_error, XnError};
use crate::transaction::TxnOp;
use xenon_model::package::Package;
use xenon_opc::changeset::{ChangeSet, StructureChange};
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

pub(super) fn transaction_result_json(
    ops: &[TxnOp],
    created: &[Option<Created>],
    dirty_parts: Vec<String>,
) -> String {
    let applied: Vec<String> = ops
        .iter()
        .enumerate()
        .map(|(index, op)| {
            // `created` is the ONLY field added to this envelope by the
            // op-set growth, and it appears only on the one op that can
            // produce it. A caller written against the original three never
            // sends `add_shape`, so it never sees a field it does not know
            // -- which is what makes the growth additive in practice and
            // not merely in intent (`crate::transaction::OP_SET_VERSION`).
            let created = match created.get(index).and_then(Option::as_ref) {
                None => String::new(),
                Some(Created::Shape(id)) => {
                    format!(",\"created\":{}", json_string(&id.to_hex()))
                }
                // `slide` appears only on an `add_slide` entry -- an op no
                // earlier caller sends -- so, like `created` itself, it is
                // an addition no existing consumer can trip over.
                Some(Created::Slide { id, index }) => format!(
                    ",\"created\":{},\"slide\":{index}",
                    json_string(&id.to_hex())
                ),
            };
            // `group_shapes` is the one op whose targets are a list; echo
            // them as the caller sent them, under a plural name, rather
            // than inventing a single `target` that names only one member.
            let targets = op
                .shape_hexes()
                .map(|list| {
                    let items: Vec<String> = list.iter().map(|t| json_string(t)).collect();
                    format!(",\"targets\":[{}]", items.join(","))
                })
                .unwrap_or_default();
            match op.target() {
                Some(target) => format!(
                    "{{\"op\":{},\"target\":{}{targets}{created}}}",
                    json_string(op.name()),
                    json_string(target)
                ),
                None => format!("{{\"op\":{}{targets}{created}}}", json_string(op.name())),
            }
        })
        .collect();
    let parts: Vec<String> = dirty_parts.iter().map(|p| json_string(p)).collect();
    format!(
        "{{\"result_version\":\"0.1\",\"applied\":[{}],\"dirty_parts\":[{}]}}",
        applied.join(","),
        parts.join(",")
    )
}

/// The `changeset_version` field [`changeset_json`] emits: one constant,
/// mirroring [`crate::model_view::MODELVIEW_VERSION`] and [`crate::
/// timeline::IR_VERSION`]'s own "define once, interpolate everywhere"
/// posture, and the exact value SPEC-18's REL-REQ-8 (`specs/spec18.tex`
/// line 16) means by "changeset" in "schema versions (report/ModelView/IR/
/// changeset) ... are printed by `xenon version`". Bump alongside any
/// change to the `touches`/`structure`/`record_count` shape
/// [`changeset_json`] builds.
pub(crate) const CHANGESET_VERSION: &str = "0.1";

/// [`Engine::last_changeset_json`]'s JSON body: a direct, hand-rolled
/// projection of [`ChangeSet`]'s own public accessors ([`ChangeSet::touches`],
/// [`ChangeSet::structure`], [`ChangeSet::record_count`]) — every string
/// field routed through [`json_string`] so a part name, rel id, or
/// content-type key carrying a quote or backslash cannot break the
/// envelope, the same discipline [`transaction_result_json`] above already
/// follows. Field order is fixed and pinned by this module's own tests.
///
/// **What this deliberately is NOT: App. E's `changeset` envelope**
/// (`{transactions, serialized, loss_summary}`). [`Engine::last_changeset`]'s
/// own doc comment (and this module's top-of-file doc comment) already
/// explain why the typed accessor returns `&ChangeSet` rather than that
/// shape, and nothing has changed since — the same gap surfaces again here
/// because a JSON projection is exactly the thing an App. E-shaped reader
/// would expect to be that envelope:
///
/// * `serialized`/`loss_summary` are defined *relative to
///   [`Engine::serialize`]* ("`loss_summary` is null until the first
///   `serialize`"). This function has no serialize-call correlation to
///   report one from — computing it here would mean a *read* method
///   deciding whether "the current changeset" and "whatever `serialize`
///   last ran against" are the same log, which this crate does not track
///   anywhere. Fabricating either field would be worse than omitting them.
/// * `transactions[]` is `{txn_id, seq, op, target, old, new}` per record.
///   Nothing in this crate mints a `txn_id` or a `seq` counter —
///   [`Engine::apply_transaction`]'s own doc comment states the identical
///   gap ("no `txn_id` generation counter and no `seq` exist anywhere in
///   this workspace"). `old`/`new` values are not retained by [`ChangeSet`]
///   at all; it is a *log of what changed*, not a *diff of the values*.
///
/// What IS honestly available, and what this emits instead: `touches[]`
/// (`{part, node_path}`, `node_path` JSON `null` for a whole-part touch —
/// [`Touch::node_path`]'s own `None` case) and `structure[]` (one object
/// per [`StructureChange`] variant, a `"kind"` field naming which one in
/// this crate's own snake_case JSON-key convention: `part_added`,
/// `part_removed`, `part_renamed`, `rel_added`, `rel_removed`,
/// `content_type_changed`), plus `record_count`
/// ([`ChangeSet::record_count`]) so a caller can tell "the log is genuinely
/// short" from "my reader truncated it" without counting array entries by
/// hand. `changeset_version` mirrors [`Engine::model_view_meta`]'s
/// `modelview_version` field's own "so a later field addition is
/// self-describing" role.
///
/// [`Touch::node_path`]: xenon_opc::changeset::Touch::node_path
fn changeset_json(cs: &ChangeSet) -> String {
    let touches: Vec<String> = cs
        .touches()
        .iter()
        .map(|touch| {
            let node_path = match &touch.node_path {
                Some(path) => json_string(path),
                None => "null".to_string(),
            };
            format!(
                "{{\"part\":{},\"node_path\":{}}}",
                json_string(&touch.part),
                node_path
            )
        })
        .collect();
    let structure: Vec<String> = cs
        .structure()
        .iter()
        .map(|change| match change {
            StructureChange::PartAdded { part } => {
                format!("{{\"kind\":\"part_added\",\"part\":{}}}", json_string(part))
            }
            StructureChange::PartRemoved { part } => format!(
                "{{\"kind\":\"part_removed\",\"part\":{}}}",
                json_string(part)
            ),
            StructureChange::PartRenamed { from, to } => format!(
                "{{\"kind\":\"part_renamed\",\"from\":{},\"to\":{}}}",
                json_string(from),
                json_string(to)
            ),
            StructureChange::RelAdded { part, rel_id } => format!(
                "{{\"kind\":\"rel_added\",\"part\":{},\"rel_id\":{}}}",
                json_string(part),
                json_string(rel_id)
            ),
            StructureChange::RelRemoved { part, rel_id } => format!(
                "{{\"kind\":\"rel_removed\",\"part\":{},\"rel_id\":{}}}",
                json_string(part),
                json_string(rel_id)
            ),
            StructureChange::ContentTypeChanged { key } => format!(
                "{{\"kind\":\"content_type_changed\",\"key\":{}}}",
                json_string(key)
            ),
        })
        .collect();
    format!(
        "{{\"changeset_version\":\"{CHANGESET_VERSION}\",\"touches\":[{}],\"structure\":[{}],\"record_count\":{}}}",
        touches.join(","),
        structure.join(","),
        cs.record_count()
    )
}

impl Engine {
    /// The one place every mutation method lands: adopt `new_bytes` as the
    /// session's current document, re-open the model from them, and append
    /// `unit` — the mutation's own self-contained declaration — to the
    /// API-REQ-17 session log.
    ///
    /// **Order matters and is deliberate.** The re-open happens FIRST and
    /// its failure is propagated *before* `self` is touched at all: a
    /// package this engine cannot re-read is not a document this engine
    /// will claim to be holding, and a log entry for bytes that were then
    /// thrown away would be a false declaration. On success the three
    /// fields move together, so `current`, `package`, and `changeset` can
    /// never describe different documents.
    ///
    /// A re-open failure here would mean a write primitive emitted bytes
    /// its own container layer cannot parse — genuinely a
    /// detected-impossible, hence the `map_package_error` classification is
    /// left to do its normal job rather than being special-cased: the
    /// caller gets the real reason, staged as `<method>.reopen`.
    pub(super) fn adopt_mutation(
        &mut self,
        stage: &str,
        new_bytes: Vec<u8>,
        unit: ChangeSet,
    ) -> Result<(), XnError> {
        // The package `Package::open` would build from the new bytes,
        // without reading again what this mutation did not change: on a
        // deck with large pictures a full open is most of what an op
        // costs, and a transaction pays it once per op.
        let package = Package::reopen(
            &self.package,
            &self.current,
            &new_bytes,
            &OpcLimits::default(),
            &XmlLimits::default(),
        )
        .map_err(|e| map_package_error(&format!("{stage}.reopen"), &e))?;

        // **The log is admitted BEFORE the bytes are, and that ordering is
        // the whole point.** `ChangeSet::append` enforces the A17 ceiling
        // (`MAX_CHANGESET_RECORDS`) on the combined total and refuses
        // all-or-nothing. Dropping that `Result` -- as this line did until
        // now, with the compiler's own `unused_must_use` pointing at it --
        // meant a session that hit the ceiling adopted the mutated bytes
        // and silently discarded their declaration: the document changed
        // and `last_changeset` did not know, which is precisely the
        // "undeclared bytes" state `xenon_model::edit`'s own module doc
        // comment says nothing reachable through `Engine` can produce.
        // Appending first means a refusal leaves `self.current` and
        // `self.package` untouched, so the mutation is rejected whole
        // rather than half-recorded.
        self.changeset
            .append(unit)
            .map_err(|e| map_changeset_error(&format!("{stage}.changeset"), &e))?;
        self.package = package;
        self.current = new_bytes;
        Ok(())
    }

    /// The parts this transaction actually dirtied: every part named by a
    /// ChangeSet touch appended since `touches_before`, first-appearance
    /// order, deduplicated. `Vec::contains` rather than a `HashSet`
    /// because ARCH-REQ-18/DM-REQ-14 ban hashed containers on
    /// output-affecting paths and this list *is* output.
    ///
    /// **Added parts count as dirty too**, and that is the arm this method's
    /// own earlier doc comment said `add_slide` would need: "An op that
    /// changes the part *set* ... would need that arm added here." A part
    /// that did not exist before the transaction is as changed as a part
    /// can be, yet `add_slide_and_reserialize_recording` declares it with
    /// `PartAdded`, not with a touch -- so reading touches alone reported
    /// the slide deck's `presentation.xml` as dirty and silently omitted the
    /// new slide itself. Touch-derived parts come first, then added ones,
    /// each in first-appearance order.
    pub(super) fn dirty_parts_since(
        &self,
        touches_before: usize,
        structure_before: usize,
    ) -> Vec<String> {
        use xenon_opc::changeset::StructureChange;
        let mut parts: Vec<String> = Vec::new();
        let mut note = |part: &str| {
            if !parts.iter().any(|p| p == part) {
                parts.push(part.to_string());
            }
        };
        for touch in self
            .changeset
            .touches()
            .get(touches_before..)
            .unwrap_or_default()
        {
            note(&touch.part);
        }
        for change in self
            .changeset
            .structure()
            .get(structure_before..)
            .unwrap_or_default()
        {
            if let StructureChange::PartAdded { part } = change {
                note(part);
            }
        }
        parts
    }

    /// SPEC-07 API-REQ-17: everything this session has recorded since
    /// [`Engine::open`], or since the last [`Engine::reset_mutations`], in
    /// order — the IO-REQ-22 log itself.
    ///
    /// See this module's own doc comment for why this returns
    /// `&ChangeSet` and not App. F/L's `-> String` envelope. Two
    /// consequences worth stating at the call site: an empty log means
    /// "nothing was recorded", which is the same thing as "no recording
    /// mutation succeeded" **only because** `Engine` exposes exclusively
    /// recording primitives (`xenon_model::edit` has 33 further mutation
    /// entry points that do not record, and none of them is reachable from
    /// here); and the log is append-only, so a later mutation never erases
    /// an earlier one's evidence.
    #[must_use]
    pub fn last_changeset(&self) -> &ChangeSet {
        &self.changeset
    }

    /// App L C.7's `xn_last_changeset` needs a JSON body — a `&ChangeSet`
    /// Rust reference cannot itself cross the C ABI — and this is it:
    /// [`changeset_json`] applied to [`Engine::last_changeset`]'s own typed
    /// log. See that free function's doc comment for the exact field shape
    /// and for why it is a direct projection of [`ChangeSet`]'s own public
    /// accessors rather than App. E's `{transactions, serialized,
    /// loss_summary}` envelope — the same honesty gap
    /// [`Engine::last_changeset`]'s own doc comment already discloses for
    /// the typed accessor, restated here because this is the method an FFI
    /// binding actually calls.
    #[must_use]
    pub fn last_changeset_json(&self) -> String {
        changeset_json(self.last_changeset())
    }

    /// SPEC-07's `reset_mutations`: discard every mutation, returning the
    /// session to exactly the document [`Engine::open`] was handed, and
    /// empty the API-REQ-17 log (which is what makes "since open **or
    /// since `reset_mutations`**" true).
    ///
    /// Infallible, per SPEC-07 §"Rust surface listing"'s own `-> ()` form
    /// (App. F/L show `-> Result<(), XnError>`; see this module's doc
    /// comment). The re-open cannot fail here for a reason `open` did not
    /// already reject, because it re-reads the *identical bytes* `open`
    /// itself successfully parsed — `opened` is never written after
    /// construction. If it somehow did fail, the previously-parsed
    /// `package` is retained rather than the engine being left holding a
    /// document that disagrees with its own bytes; `current` and the log
    /// are reset either way, so the restore point is honoured.
    pub fn reset_mutations(&mut self) {
        if let Ok(package) =
            Package::open(&self.opened, &OpcLimits::default(), &XmlLimits::default())
        {
            self.package = package;
        }
        self.current.clone_from(&self.opened);
        self.changeset = ChangeSet::new();
        self.before_theme = None;
    }
}
