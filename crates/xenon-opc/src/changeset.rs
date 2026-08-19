//! IO-REQ-22 — `ChangeSet`: the model choke point's declaration of what it
//! added, removed, renamed, or touched, in the shape SPEC-03's own
//! data-structures table defines it verbatim: "ChangeSet | touch +
//! structure records | empty | (part, node-path) touches; part/rel/
//! content-type add/remove/rename (IO-REQ-22)".
//!
//! **Relationship to the zero-silent-loss detector already in this
//! workspace** (`crates/xenon-model/src/loss.rs`, IO-A4 — avoided by this
//! change; that file has live, actively-changing concurrent work this
//! round). That module's own doc comment states its scope precisely: it
//! narrows IO-A4's generic "join part sets, classify added/dropped/
//! renamed" steps (2-3) to this engine's *current* write-primitive
//! architecture, where every op is part-granularity clean/dirty and
//! *exactly one* part is ever touched per call, checked via a closed
//! `EditOpKind` per-op contract table — no op that adds, removes, or
//! renames a part/rel/content-type exists yet anywhere in the engine
//! (that module's own words: "no op ... ever touches either one",
//! speaking of content types/rels).
//!
//! This module is the complementary, more generic piece IO-REQ-22 itself
//! names: an open-ended, multi-part change *log* (arbitrary node-path
//! touches, plus part/rel/content-type add/remove/rename records) that
//! does not assume "exactly one part changed" — the shape a future
//! part-adding op (inserting a new slide, a new media part, a new
//! relationship) will need to declare against, at the container layer
//! `xenon-opc` owns per SPEC-03 §5 ("Consumes: byte stream (Read+Seek);
//! ChangeSet from the model choke point"). It is *not* wired into
//! `xenon-model`'s write primitives or its own `detect_losses` (both live
//! in the avoided file) — this is a standalone, independently testable
//! data type plus a companion container-level detector
//! ([`crate::package_loss`]) that consumes it, proven against real
//! fixture bytes, ready for that future wiring.
//!
//! A `ChangeSet` is a log, not a current-state snapshot: `record_*` only
//! ever appends (mirrors the rId high-water-mark philosophy elsewhere in
//! this spec — "the session tracks a per-part high-water mark so audit
//! trails never see an id mean two things"). Two touches on the same part
//! (e.g. two runs edited on one slide) are both retained, not collapsed
//! to the last one — collapsing would silently drop the coverage evidence
//! for the first edit's delta.
//!
//! **Because it only ever grows, it needs a ceiling.** Appendix H abuse
//! case A17 — "ChangeSet flooding via massive transactions (T1-adjacent
//! integrator)" — names the mitigation this module owes: "op-count ceiling
//! per transaction (`E_INVALID_ARG`, limit named); ChangeSet memory bounded
//! by op count". Without one, a caller driving a long mutation session (or
//! a hostile one deliberately driving a pathological number of tiny edits)
//! grows this log without bound inside engine memory, and nothing in the
//! type refuses. That ceiling is [`MAX_CHANGESET_RECORDS`], enforced on
//! *every* growth path this type has — the singular `record_*` methods and
//! [`ChangeSet::append`] alike. Both matter: a flood assembled out of
//! individually-legal sub-logs and merged in one `append` call is the same
//! attack with one extra step, so `append` checks the *post-merge total*
//! rather than either operand alone.

/// Appendix H A17's "op-count ceiling": the maximum number of records
/// (touches plus structure records, counted together) any one [`ChangeSet`]
/// may hold. Growth past it is refused with a typed error, never truncated
/// silently — a log that quietly stopped recording would break exactly the
/// zero-silent-loss property [`crate::package_loss`] consumes it for, since
/// an unrecorded touch reads there as an *unexplained* delta.
///
/// **Why 65,536, and why records rather than bytes.** The number is
/// deliberately the same as [`crate::container::OpcLimits`]'s `max_parts`
/// (IO-A2's member-count ceiling, default 65,536): the widest thing a
/// package can *be about* is its member set, so a log describing edits to
/// one package is held to the same order of magnitude as the inventory that
/// describes it. Counting records rather than bytes is what A17 itself asks
/// for ("ChangeSet memory bounded by op count"), and it is a genuine memory
/// bound here only because each record's own memory is already individually
/// bounded: the dominant term in a record is an owned part name, and part
/// names reaching this type come from `MemberEntry::part_name`, itself
/// bounded by `OpcLimits::max_member_name_len` (1 KiB). Bounded record
/// count times bounded per-record cost is therefore a real ceiling on the
/// engine memory this type can occupy, in the tens of megabytes, rather
/// than the unbounded growth an append-only log otherwise permits.
///
/// **Why a ceiling this high is not a functional limit in practice.** The
/// write primitives in `xenon_model::edit` record between one and seven
/// records per mutation, so a session must run tens of thousands of
/// mutations without ever draining its log to approach this. Draining is a
/// first-class part of the API rather than a workaround: SPEC-07
/// API-REQ-17's `reset_mutations` exists precisely so a long-running
/// integrator can bank and clear a session log, and a caller that reaches
/// this ceiling is being told to use it.
pub const MAX_CHANGESET_RECORDS: usize = 65_536;

/// The one way a [`ChangeSet`] refuses work (Appendix H A17).
///
/// Shaped after [`crate::container::ContainerError`]'s `Resource` variant
/// deliberately rather than inventing a second convention for the same
/// job: the breached limit's NAME travels in its own `&'static str` field
/// instead of being buried inside a formatted message, so a caller can
/// branch on *which* ceiling it was without string-matching a human
/// sentence, and support can read it out of a serialized error record.
/// `max` and `attempted` ride along for the same reason that enum's
/// `NotOpc` carries `scanned_tail_bytes` — the number that makes a refusal
/// diagnosable rather than merely reported.
///
/// **Error-catalog mapping.** At the xenon-core boundary this maps to
/// SPEC-07/Appendix D code 1 `E_INVALID_ARG`, *not* code 4 `E_RESOURCE`,
/// because A17's mitigation column names `E_INVALID_ARG` for this specific
/// ceiling. The distinction the catalog is drawing: the container ceilings
/// bound what a hostile *document* can make the engine allocate, whereas
/// this one bounds what a caller's own API traffic can, and A17's attacker
/// column says exactly that — "T1-adjacent integrator". That mapping site
/// lives in xenon-core (`xenon_core::error::map_edit_error`'s
/// `EditError::ChangeSet` arm) and is wired up there (see this type's own
/// tests for what is proven at this crate's boundary, and
/// `xenon-core/src/error.rs`'s own tests for the cross-boundary mapping).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeSetError {
    /// [`MAX_CHANGESET_RECORDS`] would have been exceeded. Nothing was
    /// recorded: the log is left exactly as it was before the refused call,
    /// so a caller that handles the error still holds a coherent log.
    LimitExceeded {
        /// The breached ceiling's name (`"max_changeset_records"`).
        limit: &'static str,
        /// The ceiling's value, so the message needs no external lookup.
        max: usize,
        /// The record count the refused call would have produced — the
        /// caller learns how far over it went, not merely that it went
        /// over, which is what distinguishes "one op too many" from "a
        /// merge of a log that was itself already enormous".
        attempted: usize,
    },
}

impl core::fmt::Display for ChangeSetError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ChangeSetError::LimitExceeded {
                limit,
                max,
                attempted,
            } => write!(
                f,
                "E_INVALID_ARG: {limit} exceeded (max={max}, attempted={attempted})"
            ),
        }
    }
}

impl std::error::Error for ChangeSetError {}

/// A `(part, node-path)` touch: the model recorded that it mutated content
/// under `node_path` inside `part` (IO-REQ-22's "touch" records — see the
/// ChangeSet mapping-detail table's per-op contracts, e.g. `set_run_text`
/// explaining a change under the targeted run's `a:t`). `node_path` is
/// `None` for a whole-part touch (e.g. an opaque/binary part rewritten
/// wholesale, where no finer-grained path exists to name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Touch {
    pub part: String,
    pub node_path: Option<String>,
}

/// A structural change: part/relationship/content-type add, remove, or
/// rename (IO-REQ-22). Rename is recorded as its own variant, distinct
/// from a drop+add pair, so the detector's rename *heuristic* (IO-A4 step
/// 2: "rename = dropped+added with identical bytes; heuristic recorded,
/// both raw classifications retained") has an authoritative record to
/// corroborate against instead of only a content-equality guess.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StructureChange {
    PartAdded {
        part: String,
    },
    PartRemoved {
        part: String,
    },
    PartRenamed {
        from: String,
        to: String,
    },
    RelAdded {
        part: String,
        rel_id: String,
    },
    RelRemoved {
        part: String,
        rel_id: String,
    },
    /// Covers both a content-type override/default addition and a value
    /// change; IO-REQ-22 groups content-type add/remove/rename together
    /// without finer subdivision, and `[Content_Types].xml` is, per
    /// SPEC-03's own "Content-types worked example", "a part, not
    /// metadata" — so the *part-level* delta on that one XML part is what
    /// actually needs explaining; this variant names which key changed.
    ContentTypeChanged {
        key: String,
    },
}

/// IO-REQ-22: the model choke point's record of everything it touched or
/// restructured during an edit session, consumed by the container-level
/// detector in [`crate::package_loss`] to separate explained deltas from
/// unexplained ones. Starts empty (the spec's stated default) and only
/// ever grows via the `record_*` methods.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeSet {
    touches: Vec<Touch>,
    structure: Vec<StructureChange>,
}

impl ChangeSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// How many records this log holds: touches plus structure records,
    /// counted together, because [`MAX_CHANGESET_RECORDS`] bounds the two
    /// jointly (a flood is a flood whichever vector carries it — capping
    /// each half separately would let a caller hold twice the ceiling).
    pub fn record_count(&self) -> usize {
        self.touches.len().saturating_add(self.structure.len())
    }

    /// A17's single enforcement choke point: may this log grow by
    /// `additional` records?
    ///
    /// Every growth path routes through here rather than repeating the
    /// comparison, so there is exactly one place a future record kind can
    /// forget to check — the same reason the fields are private and
    /// `record_*` is the only way in. The check is on the *post-growth
    /// total*, which is what makes [`ChangeSet::append`] enforceable at
    /// all: a merge of two individually-legal sub-logs is only detectable
    /// as a breach once you look at what the result would be.
    ///
    /// `saturating_add` rather than `+`: on a breach path the operands are
    /// by definition attacker-influenced, and a `usize` overflow here would
    /// wrap to a small number and *admit* the very flood being refused
    /// (release builds do not panic on overflow). Saturation fails safe —
    /// a saturated total is still `> MAX_CHANGESET_RECORDS`.
    fn admit(&self, additional: usize) -> Result<(), ChangeSetError> {
        let attempted = self.record_count().saturating_add(additional);
        if attempted > MAX_CHANGESET_RECORDS {
            return Err(ChangeSetError::LimitExceeded {
                limit: "max_changeset_records",
                max: MAX_CHANGESET_RECORDS,
                attempted,
            });
        }
        Ok(())
    }

    /// Record a touch. Appends unconditionally — a second touch on a part
    /// already touched (even with the same `node_path`) is kept alongside
    /// the first, never replacing it — unless doing so would breach
    /// [`MAX_CHANGESET_RECORDS`] (A17), in which case nothing is recorded
    /// and the log is left untouched.
    pub fn record_touch(
        &mut self,
        part: impl Into<String>,
        node_path: Option<String>,
    ) -> Result<(), ChangeSetError> {
        self.admit(1)?;
        self.touches.push(Touch {
            part: part.into(),
            node_path,
        });
        Ok(())
    }

    pub fn record_part_added(&mut self, part: impl Into<String>) -> Result<(), ChangeSetError> {
        self.admit(1)?;
        self.structure
            .push(StructureChange::PartAdded { part: part.into() });
        Ok(())
    }

    pub fn record_part_removed(&mut self, part: impl Into<String>) -> Result<(), ChangeSetError> {
        self.admit(1)?;
        self.structure
            .push(StructureChange::PartRemoved { part: part.into() });
        Ok(())
    }

    pub fn record_part_renamed(
        &mut self,
        from: impl Into<String>,
        to: impl Into<String>,
    ) -> Result<(), ChangeSetError> {
        self.admit(1)?;
        self.structure.push(StructureChange::PartRenamed {
            from: from.into(),
            to: to.into(),
        });
        Ok(())
    }

    pub fn record_rel_added(
        &mut self,
        part: impl Into<String>,
        rel_id: impl Into<String>,
    ) -> Result<(), ChangeSetError> {
        self.admit(1)?;
        self.structure.push(StructureChange::RelAdded {
            part: part.into(),
            rel_id: rel_id.into(),
        });
        Ok(())
    }

    pub fn record_rel_removed(
        &mut self,
        part: impl Into<String>,
        rel_id: impl Into<String>,
    ) -> Result<(), ChangeSetError> {
        self.admit(1)?;
        self.structure.push(StructureChange::RelRemoved {
            part: part.into(),
            rel_id: rel_id.into(),
        });
        Ok(())
    }

    pub fn record_content_type_changed(
        &mut self,
        key: impl Into<String>,
    ) -> Result<(), ChangeSetError> {
        self.admit(1)?;
        self.structure
            .push(StructureChange::ContentTypeChanged { key: key.into() });
        Ok(())
    }

    /// Concatenate `other`'s records onto this log, preserving both logs'
    /// own internal order and putting every one of `other`'s records after
    /// every one of this log's — the append-only discipline this type's
    /// own module doc comment states, extended from "one record at a time"
    /// to "one whole sub-log at a time".
    ///
    /// **Why this exists** (SPEC-07 API-REQ-17, amended v1.7:
    /// `last_changeset` "returns *all* transactions since open (or since
    /// `reset_mutations`) in order"): a session-level log is the
    /// concatenation of each individual mutation's own log. Each write
    /// primitive in `xenon_model::edit` that records
    /// (`*_and_reserialize_recording`) builds a fresh, self-contained
    /// `ChangeSet` describing only its own call and returns it *only* on
    /// success, so a failed mutation can never leave half its records
    /// behind in a session log; the session (`xenon_core::engine::Engine`)
    /// then appends that whole unit here. Taking `other` by value rather
    /// than by reference is what makes that all-or-nothing handoff
    /// type-level rather than conventional — the caller cannot keep using
    /// a sub-log it has already merged.
    ///
    /// Nothing is deduplicated or collapsed: two mutations touching the
    /// same part keep both touches, for the same coverage-evidence reason
    /// [`ChangeSet::record_touch`] never collapses two touches on one part.
    ///
    /// **A17 ceiling.** This is the path a flood actually travels — the
    /// session log in `xenon_core::engine::Engine` grows here, one merged
    /// mutation at a time, not through `record_*` — so it enforces
    /// [`MAX_CHANGESET_RECORDS`] too, and on the *combined* total. Checking
    /// only `other` would be no check at all: every sub-log a write
    /// primitive produces is 1-7 records and individually legal, so a
    /// ceiling that inspected operands in isolation would admit an
    /// unbounded session assembled entirely out of legal pieces. The
    /// refusal is all-or-nothing and checked before any records move, so a
    /// breach leaves `self` byte-for-byte as it was rather than
    /// half-merged; `other` is consumed either way, which is the same
    /// all-or-nothing handoff described above — a refused transaction is
    /// refused whole.
    pub fn append(&mut self, mut other: ChangeSet) -> Result<(), ChangeSetError> {
        self.admit(other.record_count())?;
        self.touches.append(&mut other.touches);
        self.structure.append(&mut other.structure);
        Ok(())
    }

    /// All touches, in the order they were recorded.
    pub fn touches(&self) -> &[Touch] {
        &self.touches
    }

    /// All structural records, in the order they were recorded.
    pub fn structure(&self) -> &[StructureChange] {
        &self.structure
    }

    /// IO-A4 step 4 ("find a covering ChangeSet record: a touch on that
    /// part, or a structure record"), the content-delta arm: is there a
    /// touch on `part` (any node-path — a byte-level content comparison
    /// cannot itself resolve to a specific node-path, so any touch on the
    /// part covers it), or a structural record naming `part` as added,
    /// removed, or as either end of a rename?
    pub fn covers_part_content_change(&self, part: &str) -> bool {
        self.touches.iter().any(|t| t.part == part)
            || self.structure.iter().any(|s| match s {
                StructureChange::PartAdded { part: p }
                | StructureChange::PartRemoved { part: p } => p == part,
                StructureChange::PartRenamed { from, to } => from == part || to == part,
                StructureChange::RelAdded { .. }
                | StructureChange::RelRemoved { .. }
                | StructureChange::ContentTypeChanged { .. } => false,
            })
    }

    /// Is `part`'s appearance (in the output only) covered by an
    /// authoritative add record, or as the destination side of a rename?
    pub fn covers_part_added(&self, part: &str) -> bool {
        self.structure.iter().any(|s| {
            matches!(s, StructureChange::PartAdded { part: p } if p == part)
                || matches!(s, StructureChange::PartRenamed { to, .. } if to == part)
        })
    }

    /// Is `part`'s disappearance (from the input only) covered by an
    /// authoritative remove record, or as the source side of a rename?
    pub fn covers_part_removed(&self, part: &str) -> bool {
        self.structure.iter().any(|s| {
            matches!(s, StructureChange::PartRemoved { part: p } if p == part)
                || matches!(s, StructureChange::PartRenamed { from, .. } if from == part)
        })
    }

    /// IO-A4 step 2's rename record lookup: does this ChangeSet
    /// authoritatively declare `from -> to` as one rename (as opposed to
    /// the detector's own independent identical-bytes heuristic, which
    /// this method does not consult)?
    pub fn records_rename(&self, from: &str, to: &str) -> bool {
        self.structure.iter().any(|s| {
            matches!(s, StructureChange::PartRenamed { from: f, to: t } if f == from && t == to)
        })
    }

    /// IO-A4 step 5's coverage lookup, relationship-edge-added half: is
    /// there a `RelAdded` record naming this exact `(part, rel_id)` pair?
    /// `part` is the `.rels` part's own name (see
    /// [`ChangeSet::record_rel_added`]'s own doc comment for that
    /// convention), not a resolved owning part.
    pub fn covers_rel_added(&self, part: &str, rel_id: &str) -> bool {
        self.structure.iter().any(|s| {
            matches!(s, StructureChange::RelAdded { part: p, rel_id: r } if p == part && r == rel_id)
        })
    }

    /// IO-A4 step 5's coverage lookup, relationship-edge-removed half:
    /// the `RelRemoved` counterpart to [`ChangeSet::covers_rel_added`].
    pub fn covers_rel_removed(&self, part: &str, rel_id: &str) -> bool {
        self.structure.iter().any(|s| {
            matches!(s, StructureChange::RelRemoved { part: p, rel_id: r } if p == part && r == rel_id)
        })
    }

    /// IO-A4 step 5's coverage lookup, content-type-map half: is there a
    /// `ContentTypeChanged` record naming this `key` (a `Default` row's
    /// `extension`, or an `Override` row's `part_name` — whichever
    /// [`crate::package_loss`]'s own content-type finding is about)?
    pub fn covers_content_type_changed(&self, key: &str) -> bool {
        self.structure
            .iter()
            .any(|s| matches!(s, StructureChange::ContentTypeChanged { key: k } if k == key))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn new_changeset_is_empty() {
        let cs = ChangeSet::new();
        assert!(cs.touches().is_empty());
        assert!(cs.structure().is_empty());
        assert!(!cs.covers_part_content_change("/ppt/slides/slide1.xml"));
    }

    /// ORDER: touches are returned in the exact order recorded, not
    /// reordered (e.g. alphabetically, or last-recorded-first).
    #[test]
    fn touches_preserve_insertion_order() {
        let mut cs = ChangeSet::new();
        cs.record_touch("/ppt/slides/slide2.xml", Some("p[0]/r[0]/t".into()))
            .unwrap();
        cs.record_touch("/ppt/slides/slide1.xml", Some("p[1]/r[0]/t".into()))
            .unwrap();
        cs.record_touch("/ppt/slides/slide2.xml", None).unwrap();
        let names: Vec<&str> = cs.touches().iter().map(|t| t.part.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "/ppt/slides/slide2.xml",
                "/ppt/slides/slide1.xml",
                "/ppt/slides/slide2.xml",
            ]
        );
    }

    /// OVERWRITING: a second touch recorded against a part that already
    /// has one must not replace or erase the first (a map-keyed-by-part
    /// implementation, `touches: BTreeMap<String, Touch>`, would silently
    /// lose the earlier touch here — the exact "overwriting an
    /// already-populated value" bug class this project's standing rules
    /// call out).
    #[test]
    fn a_second_touch_on_the_same_part_does_not_replace_the_first() {
        let mut cs = ChangeSet::new();
        cs.record_touch("/ppt/slides/slide1.xml", Some("p[0]/r[0]/t".into()))
            .unwrap();
        cs.record_touch("/ppt/slides/slide1.xml", Some("p[1]/r[2]/t".into()))
            .unwrap();
        assert_eq!(cs.touches().len(), 2, "first touch was overwritten");
        assert_eq!(
            cs.touches()[0].node_path.as_deref(),
            Some("p[0]/r[0]/t"),
            "first touch's own node_path was lost/overwritten"
        );
        assert_eq!(cs.touches()[1].node_path.as_deref(), Some("p[1]/r[2]/t"));
    }

    /// OVERWRITING at the structural-record level: two `PartRenamed`
    /// records for genuinely different parts both survive; the second
    /// must not clobber the first.
    #[test]
    fn multiple_structure_records_all_survive() {
        let mut cs = ChangeSet::new();
        cs.record_part_renamed("/ppt/media/image1.png", "/ppt/media/image9.png")
            .unwrap();
        cs.record_part_renamed("/ppt/media/image2.png", "/ppt/media/image10.png")
            .unwrap();
        assert_eq!(cs.structure().len(), 2);
        assert!(cs.records_rename("/ppt/media/image1.png", "/ppt/media/image9.png"));
        assert!(cs.records_rename("/ppt/media/image2.png", "/ppt/media/image10.png"));
        // Overwriting bug class, sharper form: if the second `record_*`
        // call had replaced the first (e.g. a single `Option<StructureChange>`
        // field instead of a `Vec`), this first record would be gone by now.
        assert!(!cs.records_rename("/ppt/media/image1.png", "/ppt/media/image10.png"));
    }

    /// ORDER across an [`ChangeSet::append`] boundary: the receiver's own
    /// records stay first and keep their relative order, `other`'s follow
    /// and keep theirs — i.e. `append` concatenates, it does not merge,
    /// interleave, or sort. Both halves deliberately touch the SAME part
    /// with DIFFERENT node paths, so an implementation that keyed by part
    /// (or that reversed either half) fails visibly here.
    #[test]
    fn append_concatenates_both_logs_in_order() {
        let mut session = ChangeSet::new();
        session
            .record_touch("/ppt/slides/slide1.xml", Some("first".into()))
            .unwrap();
        session
            .record_touch("/ppt/presentation.xml", Some("second".into()))
            .unwrap();

        let mut unit = ChangeSet::new();
        unit.record_touch("/ppt/slides/slide1.xml", Some("third".into()))
            .unwrap();
        unit.record_part_added("/ppt/slides/slide2.xml").unwrap();

        session.append(unit).unwrap();

        let paths: Vec<Option<&str>> = session
            .touches()
            .iter()
            .map(|t| t.node_path.as_deref())
            .collect();
        assert_eq!(paths, vec![Some("first"), Some("second"), Some("third")]);
        assert_eq!(
            session.structure(),
            &[StructureChange::PartAdded {
                part: "/ppt/slides/slide2.xml".to_string()
            }]
        );
    }

    /// Appending onto a log that already carries structure records must not
    /// drop either side's structural half (the overwriting bug class, one
    /// level up from [`multiple_structure_records_all_survive`]: here it is
    /// a whole sub-log, not a single record, that could be clobbered).
    #[test]
    fn append_preserves_structure_records_from_both_sides() {
        let mut session = ChangeSet::new();
        session.record_part_added("/ppt/slides/slide2.xml").unwrap();

        let mut unit = ChangeSet::new();
        unit.record_part_added("/ppt/slides/slide3.xml").unwrap();
        unit.record_content_type_changed("/ppt/slides/slide3.xml")
            .unwrap();

        session.append(unit).unwrap();

        assert_eq!(session.structure().len(), 3);
        assert!(session.covers_part_added("/ppt/slides/slide2.xml"));
        assert!(session.covers_part_added("/ppt/slides/slide3.xml"));
    }

    /// Appending an empty log is a genuine no-op (neither a panic nor a
    /// spurious record) — the `Engine::reset_mutations`-adjacent case where
    /// a session log is merged with nothing.
    #[test]
    fn appending_an_empty_changeset_changes_nothing() {
        let mut session = ChangeSet::new();
        session
            .record_touch("/ppt/slides/slide1.xml", None)
            .unwrap();
        let before = session.clone();
        session.append(ChangeSet::new()).unwrap();
        assert_eq!(session, before);
    }

    #[test]
    fn covers_part_content_change_via_touch() {
        let mut cs = ChangeSet::new();
        cs.record_touch("/ppt/slides/slide1.xml", Some("p[0]/r[0]/t".into()))
            .unwrap();
        assert!(cs.covers_part_content_change("/ppt/slides/slide1.xml"));
        assert!(!cs.covers_part_content_change("/ppt/slides/slide2.xml"));
    }

    #[test]
    fn covers_part_added_and_removed() {
        let mut cs = ChangeSet::new();
        cs.record_part_added("/ppt/media/image1.png").unwrap();
        cs.record_part_removed("/ppt/media/image0.png").unwrap();
        assert!(cs.covers_part_added("/ppt/media/image1.png"));
        assert!(!cs.covers_part_added("/ppt/media/image0.png"));
        assert!(cs.covers_part_removed("/ppt/media/image0.png"));
        assert!(!cs.covers_part_removed("/ppt/media/image1.png"));
    }

    #[test]
    fn rename_covers_both_endpoints_as_content_change_but_not_as_unrelated_part() {
        let mut cs = ChangeSet::new();
        cs.record_part_renamed("/ppt/media/image1.png", "/ppt/media/image2.png")
            .unwrap();
        assert!(cs.covers_part_content_change("/ppt/media/image1.png"));
        assert!(cs.covers_part_content_change("/ppt/media/image2.png"));
        assert!(cs.covers_part_added("/ppt/media/image2.png"));
        assert!(cs.covers_part_removed("/ppt/media/image1.png"));
        assert!(!cs.covers_part_content_change("/ppt/media/image3.png"));
    }

    // ------------------------------------------------------------------
    // Appendix H A17: "ChangeSet flooding via massive transactions".
    // ------------------------------------------------------------------

    /// Build a log holding exactly `n` records via the singular path, with
    /// distinct node paths so a test can tell any one record from another.
    fn log_of(n: usize) -> ChangeSet {
        let mut cs = ChangeSet::new();
        for i in 0..n {
            cs.record_touch("/ppt/slides/slide1.xml", Some(format!("p[{i}]")))
                .expect("every record up to the ceiling must be admitted");
        }
        assert_eq!(cs.record_count(), n);
        cs
    }

    /// A17, singular path: the log admits records right up to
    /// [`MAX_CHANGESET_RECORDS`] and refuses the one past it — with the
    /// breached limit's NAME in the error, and without disturbing what it
    /// had already recorded.
    #[test]
    fn singular_record_path_refuses_the_record_past_the_ceiling() {
        let mut cs = log_of(MAX_CHANGESET_RECORDS);

        let err = cs
            .record_touch("/ppt/slides/slide1.xml", Some("one-too-many".into()))
            .expect_err("the record past the ceiling must be refused, not admitted");
        assert_eq!(
            err,
            ChangeSetError::LimitExceeded {
                limit: "max_changeset_records",
                max: MAX_CHANGESET_RECORDS,
                attempted: MAX_CHANGESET_RECORDS + 1,
            }
        );

        // The refusal is clean: nothing recorded, nothing dropped.
        assert_eq!(cs.record_count(), MAX_CHANGESET_RECORDS);
        assert!(
            !cs.touches()
                .iter()
                .any(|t| t.node_path.as_deref() == Some("one-too-many")),
            "a refused record must not appear in the log anyway"
        );

        // The ceiling counts touches and structure records JOINTLY: a full
        // log refuses a *structural* record too, rather than each vector
        // getting its own private ceiling (which would let a caller hold
        // twice MAX_CHANGESET_RECORDS).
        let struct_err = cs
            .record_part_added("/ppt/slides/slide2.xml")
            .expect_err("a full log must refuse structure records too");
        assert!(matches!(
            struct_err,
            ChangeSetError::LimitExceeded {
                limit: "max_changeset_records",
                ..
            }
        ));
        assert!(cs.structure().is_empty());
    }

    /// A17, the path that actually matters: a flood assembled out of
    /// individually-legal sub-logs and merged with [`ChangeSet::append`].
    ///
    /// Both operands here are UNDER the ceiling on their own, so a cap that
    /// checked only the receiver, or only `other`, admits this merge and
    /// the flood lands. Only a check on the post-merge total refuses it —
    /// which is precisely the hole this test exists to keep shut.
    #[test]
    fn a_flood_assembled_through_append_cannot_slip_past_the_ceiling() {
        let half = MAX_CHANGESET_RECORDS / 2 + 1;
        let mut session = log_of(half);
        let unit = log_of(half);

        // Neither side is individually a breach — the whole point.
        assert!(session.record_count() <= MAX_CHANGESET_RECORDS);
        assert!(unit.record_count() <= MAX_CHANGESET_RECORDS);
        // But together they are.
        assert!(session.record_count() + unit.record_count() > MAX_CHANGESET_RECORDS);

        let err = session
            .append(unit)
            .expect_err("a merge whose TOTAL breaches the ceiling must be refused");
        assert_eq!(
            err,
            ChangeSetError::LimitExceeded {
                limit: "max_changeset_records",
                max: MAX_CHANGESET_RECORDS,
                attempted: half * 2,
            }
        );

        // All-or-nothing: the receiver is exactly as it was, not
        // half-merged up to the ceiling.
        assert_eq!(session.record_count(), half);
    }

    /// A17's other half: the ceiling must be invisible to honest callers.
    /// A realistic session — 500 mutations, each contributing a fresh
    /// seven-record sub-log (the widest any `xenon_model::edit` primitive
    /// produces per call) merged in through `append` — is completely
    /// unaffected: every record admitted, every record retained, and still
    /// queryable afterwards.
    #[test]
    fn a_normal_sized_session_is_completely_unaffected_by_the_ceiling() {
        const MUTATIONS: usize = 500;
        const RECORDS_PER_MUTATION: usize = 7;

        let mut session = ChangeSet::new();
        for m in 0..MUTATIONS {
            let slide = format!("/ppt/slides/slide{m}.xml");
            let mut unit = ChangeSet::new();
            unit.record_part_added(slide.as_str()).unwrap();
            unit.record_content_type_changed(slide.as_str()).unwrap();
            unit.record_rel_added("/ppt/_rels/presentation.xml.rels", format!("rId{m}"))
                .unwrap();
            unit.record_touch(slide.as_str(), Some("sldIdLst".into()))
                .unwrap();
            unit.record_touch("/ppt/presentation.xml", Some(format!("sldId({m})")))
                .unwrap();
            unit.record_touch("/[Content_Types].xml", Some(format!("Override({m})")))
                .unwrap();
            unit.record_touch("/ppt/_rels/presentation.xml.rels", None)
                .unwrap();
            assert_eq!(unit.record_count(), RECORDS_PER_MUTATION);

            session
                .append(unit)
                .expect("a normal-sized session must never be refused");
        }

        assert_eq!(
            session.record_count(),
            MUTATIONS * RECORDS_PER_MUTATION,
            "the ceiling must not have silently dropped any record"
        );
        assert!(session.record_count() < MAX_CHANGESET_RECORDS);
        // Still a working log, not merely a correctly-sized one.
        assert!(session.covers_part_added("/ppt/slides/slide499.xml"));
        assert!(session.covers_part_content_change("/ppt/slides/slide0.xml"));
    }

    #[test]
    fn rel_and_content_type_records_do_not_cover_unrelated_part_content_changes() {
        let mut cs = ChangeSet::new();
        cs.record_rel_added("/ppt/slides/_rels/slide1.xml.rels", "rId9")
            .unwrap();
        cs.record_content_type_changed("/ppt/slides/slide1.xml")
            .unwrap();
        // Neither record is a Part{Added,Removed,Renamed} or a Touch, so
        // neither covers a raw content-byte delta on any part by itself.
        assert!(!cs.covers_part_content_change("/ppt/slides/slide1.xml"));
        assert!(!cs.covers_part_content_change("/ppt/slides/_rels/slide1.xml.rels"));
    }
}
