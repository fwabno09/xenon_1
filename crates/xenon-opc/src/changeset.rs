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

    /// Record a touch. Appends unconditionally — a second touch on a part
    /// already touched (even with the same `node_path`) is kept alongside
    /// the first, never replacing it.
    pub fn record_touch(&mut self, part: impl Into<String>, node_path: Option<String>) {
        self.touches.push(Touch {
            part: part.into(),
            node_path,
        });
    }

    pub fn record_part_added(&mut self, part: impl Into<String>) {
        self.structure
            .push(StructureChange::PartAdded { part: part.into() });
    }

    pub fn record_part_removed(&mut self, part: impl Into<String>) {
        self.structure
            .push(StructureChange::PartRemoved { part: part.into() });
    }

    pub fn record_part_renamed(&mut self, from: impl Into<String>, to: impl Into<String>) {
        self.structure.push(StructureChange::PartRenamed {
            from: from.into(),
            to: to.into(),
        });
    }

    pub fn record_rel_added(&mut self, part: impl Into<String>, rel_id: impl Into<String>) {
        self.structure.push(StructureChange::RelAdded {
            part: part.into(),
            rel_id: rel_id.into(),
        });
    }

    pub fn record_rel_removed(&mut self, part: impl Into<String>, rel_id: impl Into<String>) {
        self.structure.push(StructureChange::RelRemoved {
            part: part.into(),
            rel_id: rel_id.into(),
        });
    }

    pub fn record_content_type_changed(&mut self, key: impl Into<String>) {
        self.structure
            .push(StructureChange::ContentTypeChanged { key: key.into() });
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
    pub fn append(&mut self, mut other: ChangeSet) {
        self.touches.append(&mut other.touches);
        self.structure.append(&mut other.structure);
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
        cs.record_touch("/ppt/slides/slide2.xml", Some("p[0]/r[0]/t".into()));
        cs.record_touch("/ppt/slides/slide1.xml", Some("p[1]/r[0]/t".into()));
        cs.record_touch("/ppt/slides/slide2.xml", None);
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
        cs.record_touch("/ppt/slides/slide1.xml", Some("p[0]/r[0]/t".into()));
        cs.record_touch("/ppt/slides/slide1.xml", Some("p[1]/r[2]/t".into()));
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
        cs.record_part_renamed("/ppt/media/image1.png", "/ppt/media/image9.png");
        cs.record_part_renamed("/ppt/media/image2.png", "/ppt/media/image10.png");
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
        session.record_touch("/ppt/slides/slide1.xml", Some("first".into()));
        session.record_touch("/ppt/presentation.xml", Some("second".into()));

        let mut unit = ChangeSet::new();
        unit.record_touch("/ppt/slides/slide1.xml", Some("third".into()));
        unit.record_part_added("/ppt/slides/slide2.xml");

        session.append(unit);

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
        session.record_part_added("/ppt/slides/slide2.xml");

        let mut unit = ChangeSet::new();
        unit.record_part_added("/ppt/slides/slide3.xml");
        unit.record_content_type_changed("/ppt/slides/slide3.xml");

        session.append(unit);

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
        session.record_touch("/ppt/slides/slide1.xml", None);
        let before = session.clone();
        session.append(ChangeSet::new());
        assert_eq!(session, before);
    }

    #[test]
    fn covers_part_content_change_via_touch() {
        let mut cs = ChangeSet::new();
        cs.record_touch("/ppt/slides/slide1.xml", Some("p[0]/r[0]/t".into()));
        assert!(cs.covers_part_content_change("/ppt/slides/slide1.xml"));
        assert!(!cs.covers_part_content_change("/ppt/slides/slide2.xml"));
    }

    #[test]
    fn covers_part_added_and_removed() {
        let mut cs = ChangeSet::new();
        cs.record_part_added("/ppt/media/image1.png");
        cs.record_part_removed("/ppt/media/image0.png");
        assert!(cs.covers_part_added("/ppt/media/image1.png"));
        assert!(!cs.covers_part_added("/ppt/media/image0.png"));
        assert!(cs.covers_part_removed("/ppt/media/image0.png"));
        assert!(!cs.covers_part_removed("/ppt/media/image1.png"));
    }

    #[test]
    fn rename_covers_both_endpoints_as_content_change_but_not_as_unrelated_part() {
        let mut cs = ChangeSet::new();
        cs.record_part_renamed("/ppt/media/image1.png", "/ppt/media/image2.png");
        assert!(cs.covers_part_content_change("/ppt/media/image1.png"));
        assert!(cs.covers_part_content_change("/ppt/media/image2.png"));
        assert!(cs.covers_part_added("/ppt/media/image2.png"));
        assert!(cs.covers_part_removed("/ppt/media/image1.png"));
        assert!(!cs.covers_part_content_change("/ppt/media/image3.png"));
    }

    #[test]
    fn rel_and_content_type_records_do_not_cover_unrelated_part_content_changes() {
        let mut cs = ChangeSet::new();
        cs.record_rel_added("/ppt/slides/_rels/slide1.xml.rels", "rId9");
        cs.record_content_type_changed("/ppt/slides/slide1.xml");
        // Neither record is a Part{Added,Removed,Renamed} or a Touch, so
        // neither covers a raw content-byte delta on any part by itself.
        assert!(!cs.covers_part_content_change("/ppt/slides/slide1.xml"));
        assert!(!cs.covers_part_content_change("/ppt/slides/_rels/slide1.xml.rels"));
    }
}
