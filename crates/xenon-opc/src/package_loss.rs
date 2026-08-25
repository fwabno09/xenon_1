//! IO-A4 (container-level slice) — `detect_package_losses`: SPEC-03's
//! zero-silent-loss detector, steps 1-4, run over two whole OPC byte
//! streams and a [`crate::changeset::ChangeSet`].
//!
//! **Relationship to the zero-silent-loss detector already in this
//! workspace** (`crates/xenon-model/src/loss.rs`, avoided by this change
//! — live concurrent work this round). That module implements the SAME
//! named algorithm (IO-A4) but narrowed to this engine's current
//! write-primitive architecture: exactly one part touched per call,
//! checked via a closed `EditOpKind` per-op contract table, with every
//! *other* part required byte-identical. This module makes no such
//! one-part assumption and consumes no `EditOpKind` — it takes a generic,
//! caller-supplied [`crate::changeset::ChangeSet`] (arbitrary touches,
//! arbitrary part/rel/content-type add/remove/rename records) and joins
//! two whole part inventories against it. It is a different, lower
//! (container/ZIP byte) layer than the model's XML-structural one, not a
//! replacement for it, and the two are not wired together — see
//! `changeset.rs`'s own module doc for the full scope statement.
//!
//! **Step 5 — "Compare content-type map and relationship edge sets; deltas
//! classified likewise" (SPEC-03 §"Algorithm IO-A4").** For any common
//! `[Content_Types].xml`/`*.rels` part whose bytes differ, both sides are
//! parsed with [`crate::content_rel_model`] (a second, `xenon-opc`-only
//! model — see that module's own doc comment for why this crate cannot
//! reuse `xenon_model::content_types::ContentTypeMap`/`xenon_model::rels`
//! under ARCH-REQ-1) and the row sets diffed added/removed/renamed, the
//! same three-way shape steps 2-3 already give whole parts. When either
//! side fails to parse, or the row diff comes back empty despite the bytes
//! differing (a delta this narrower model cannot explain), the plain
//! [`PackageLossFinding::PartContentChanged`] byte-level finding is
//! reported instead — falling back to the old behavior rather than ever
//! silently reporting nothing (see `semantic_content_type_diff`/
//! `semantic_rel_diff`'s own doc comments). Every *other* part kind keeps
//! the byte-comparison this module always gave it.
//!
//! **What this slice does NOT do:** step 6's `E_SERIALIZE` API-level
//! wiring (no bytes emitted, engine state unchanged) is SPEC-07/
//! engine-choke-point work, not this container module's.

use crate::changeset::ChangeSet;
use crate::container::{
    read_inventory, read_member_bytes, ContainerError, MemberEntry, OpcLimits, PartInventory,
};
use crate::content_rel_model;

/// One classified delta between an input and output package (IO-A4 steps
/// 2-3). `PartRenamed` is reported *in addition to* the underlying
/// `PartAdded`/`PartDropped` pair it was derived from — SPEC-03's own
/// wording: "rename = dropped+added with identical bytes; heuristic
/// recorded, both raw classifications retained".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageLossFinding {
    PartAdded {
        part: String,
    },
    PartDropped {
        part: String,
    },
    PartRenamed {
        from: String,
        to: String,
    },
    /// "For common parts: byte-compare content; on difference, record
    /// (part, first-diff offset, lengths)" (IO-A4 step 3). Lengths are the
    /// *decompressed* content lengths (`Part.bytes`'s own definition:
    /// "original decompressed content"). Also the step-5 fallback: emitted
    /// for a `[Content_Types].xml`/`*.rels` byte delta the semantic row
    /// diff below could not explain (see module docs).
    PartContentChanged {
        part: String,
        first_diff_offset: usize,
        input_len: u64,
        output_len: u64,
    },
    // ------------------------------------------------------------------
    // IO-A4 step 5: "Compare content-type map ... deltas classified
    // likewise" — the same added/removed/renamed shape as the whole-part
    // findings above, one level down, over `[Content_Types].xml`'s own
    // `Default`/`Override` rows. A renamed row is reported IN ADDITION TO
    // the raw removed/added pair it was derived from, mirroring
    // `PartRenamed`'s own "both raw classifications retained" rule.
    // ------------------------------------------------------------------
    ContentTypeDefaultAdded {
        extension: String,
        content_type: String,
    },
    ContentTypeDefaultRemoved {
        extension: String,
        content_type: String,
    },
    ContentTypeDefaultRenamed {
        from_extension: String,
        to_extension: String,
        content_type: String,
    },
    ContentTypeOverrideAdded {
        part_name: String,
        content_type: String,
    },
    ContentTypeOverrideRemoved {
        part_name: String,
        content_type: String,
    },
    ContentTypeOverrideRenamed {
        from_part_name: String,
        to_part_name: String,
        content_type: String,
    },
    // ------------------------------------------------------------------
    // IO-A4 step 5, the relationship-edge-set half: one `*.rels` part's
    // own `Relationship` rows, same added/removed/renamed shape.
    // `rels_part` is the `.rels` part's own name (e.g.
    // "/ppt/_rels/presentation.xml.rels"), the same convention
    // `ChangeSet::record_rel_added`'s own `part` parameter already uses —
    // not a resolved "owning part" name (SPEC-03's `RelEdge.source`),
    // which this container-layer detector has no graph-resolution logic
    // to compute (that is xenon-model's IO-A1, a distinct algorithm).
    // ------------------------------------------------------------------
    RelEdgeAdded {
        rels_part: String,
        id: String,
        type_uri: String,
        target: String,
        target_mode: Option<String>,
    },
    RelEdgeRemoved {
        rels_part: String,
        id: String,
        type_uri: String,
        target: String,
        target_mode: Option<String>,
    },
    RelEdgeRenamed {
        rels_part: String,
        from_id: String,
        to_id: String,
        type_uri: String,
        target: String,
        target_mode: Option<String>,
    },
}

/// IO-A4 step 6's report shape: `LossReport{explained[], unexplained[]}`.
/// Named `Package...` (not `LossReport`) throughout this module to keep
/// it unambiguous against `xenon_model::loss::LossReport`, a distinct type
/// at a distinct layer (see module docs).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackageLossReport {
    pub explained: Vec<PackageLossFinding>,
    pub unexplained: Vec<PackageLossFinding>,
}

impl PackageLossReport {
    /// "`unexplained.len()>0` = zero-silent-loss failure (Hard, §II.4)".
    pub fn is_zero_silent_loss(&self) -> bool {
        self.unexplained.is_empty()
    }
}

/// Failures `detect_package_losses` itself can report. Distinct from
/// `ContainerError` because these are *this function's own* named
/// preconditions (IO-A4 step 1's `InvalidOutput`), not a container parser
/// failure in general.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectPackageLossesError {
    /// IO-A4 step 1: "Parse output bytes as OPC (must succeed --- else
    /// InvalidOutput, release blocker)."
    InvalidOutput(ContainerError),
    /// A part named in a join (input or output side) could not have its
    /// bytes read back (e.g. its own local header/data is malformed). Not
    /// one of IO-A4's six named steps, but a real failure mode a byte
    /// comparison must surface rather than silently skip or panic
    /// (IO-REQ-15).
    PartUnreadable {
        part: String,
        source: ContainerError,
    },
}

impl core::fmt::Display for DetectPackageLossesError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            DetectPackageLossesError::InvalidOutput(e) => write!(f, "InvalidOutput: {e}"),
            DetectPackageLossesError::PartUnreadable { part, source } => {
                write!(f, "part unreadable ({part}): {source}")
            }
        }
    }
}

impl std::error::Error for DetectPackageLossesError {}

/// Named (non-quarantined) parts of an inventory, in the inventory's own
/// member order (IO-INV-5). Quarantined entries have no OPC part-name
/// lookup form (SPEC-03 "Part-name normalization": "part inaccessible by
/// name") and so are out of scope for a part-level join; their bytes are
/// still preserved by the container layer for round-trip, just not
/// compared here by name.
fn named_parts(inventory: &PartInventory) -> Vec<(String, &MemberEntry)> {
    inventory
        .members
        .iter()
        .filter_map(|m| m.part_name().map(|n| (n, m)))
        .collect()
}

fn find_by_name<'a>(parts: &'a [(String, &'a MemberEntry)], name: &str) -> Option<&'a MemberEntry> {
    parts.iter().find(|(n, _)| n == name).map(|(_, m)| *m)
}

/// First byte offset at which `a` and `b` differ; if one is a prefix of
/// the other, the offset is the shorter length (SPEC-03's "first-diff
/// offset" for a truncation-shaped delta).
fn first_difference(a: &[u8], b: &[u8]) -> usize {
    let min_len = a.len().min(b.len());
    (0..min_len).find(|&i| a[i] != b[i]).unwrap_or(min_len)
}

/// `[Content_Types].xml`'s own OPC part-name lookup form (leading `/`,
/// verbatim byte-exact bracket-name — `MemberEntry::part_name`'s own
/// format), the step-5 dispatch key in the loop below.
const CONTENT_TYPES_PART: &str = "/[Content_Types].xml";

/// Is `part` a relationships part (package-level `/_rels/.rels` or any
/// per-part `.../_rels/whatever.rels`)? OPC names every rels part with
/// this suffix; no other part kind ever carries it.
fn is_rels_part(part: &str) -> bool {
    part.ends_with(".rels")
}

/// IO-A4 step 5, `[Content_Types].xml` arm: parse both sides with
/// [`content_rel_model`] and diff the `Default`/`Override` row sets.
/// `None` — meaning "fall back to the plain byte finding" — when either
/// side fails to parse (see `content_rel_model::parse_content_types`'s own
/// doc comment for exactly when that is), or when the row-level diff
/// comes back completely empty despite the caller already having
/// established the bytes differ: a delta this narrower model cannot
/// explain (attribute reordering, whitespace, a duplicate-row edge this
/// module's multiset diff genuinely resolves to "no net change" yet the
/// bytes still moved, anything unanticipated) must never silently vanish
/// instead of being reported at all.
fn semantic_content_type_diff(input: &[u8], output: &[u8]) -> Option<Vec<PackageLossFinding>> {
    let in_rows = content_rel_model::parse_content_types(input)?;
    let out_rows = content_rel_model::parse_content_types(output)?;

    let defaults = content_rel_model::diff_defaults(&in_rows.defaults, &out_rows.defaults);
    let overrides = content_rel_model::diff_overrides(&in_rows.overrides, &out_rows.overrides);

    let mut findings = Vec::new();
    findings.extend(defaults.removed.into_iter().map(|r| {
        PackageLossFinding::ContentTypeDefaultRemoved {
            extension: r.extension,
            content_type: r.content_type,
        }
    }));
    findings.extend(defaults.added.into_iter().map(|a| {
        PackageLossFinding::ContentTypeDefaultAdded {
            extension: a.extension,
            content_type: a.content_type,
        }
    }));
    findings.extend(defaults.renamed.into_iter().map(|(from, to)| {
        PackageLossFinding::ContentTypeDefaultRenamed {
            from_extension: from.extension,
            to_extension: to.extension,
            content_type: to.content_type,
        }
    }));
    findings.extend(overrides.removed.into_iter().map(|r| {
        PackageLossFinding::ContentTypeOverrideRemoved {
            part_name: r.part_name,
            content_type: r.content_type,
        }
    }));
    findings.extend(overrides.added.into_iter().map(|a| {
        PackageLossFinding::ContentTypeOverrideAdded {
            part_name: a.part_name,
            content_type: a.content_type,
        }
    }));
    findings.extend(overrides.renamed.into_iter().map(|(from, to)| {
        PackageLossFinding::ContentTypeOverrideRenamed {
            from_part_name: from.part_name,
            to_part_name: to.part_name,
            content_type: to.content_type,
        }
    }));

    if findings.is_empty() {
        None
    } else {
        Some(findings)
    }
}

/// IO-A4 step 5, relationship-edge arm: same shape as
/// `semantic_content_type_diff`, one `.rels` part's own `Relationship`
/// rows. Same `None` = "explains nothing, fall back" rule.
fn semantic_rel_diff(
    rels_part: &str,
    input: &[u8],
    output: &[u8],
) -> Option<Vec<PackageLossFinding>> {
    let in_rows = content_rel_model::parse_relationships(input)?;
    let out_rows = content_rel_model::parse_relationships(output)?;
    let diff = content_rel_model::diff_relationships(&in_rows, &out_rows);

    let mut findings = Vec::new();
    findings.extend(
        diff.removed
            .into_iter()
            .map(|r| PackageLossFinding::RelEdgeRemoved {
                rels_part: rels_part.to_string(),
                id: r.id,
                type_uri: r.type_uri,
                target: r.target,
                target_mode: r.target_mode,
            }),
    );
    findings.extend(
        diff.added
            .into_iter()
            .map(|a| PackageLossFinding::RelEdgeAdded {
                rels_part: rels_part.to_string(),
                id: a.id,
                type_uri: a.type_uri,
                target: a.target,
                target_mode: a.target_mode,
            }),
    );
    findings.extend(diff.renamed.into_iter().map(|(from, to)| {
        PackageLossFinding::RelEdgeRenamed {
            rels_part: rels_part.to_string(),
            from_id: from.id,
            to_id: to.id,
            type_uri: to.type_uri,
            target: to.target,
            target_mode: to.target_mode,
        }
    }));

    if findings.is_empty() {
        None
    } else {
        Some(findings)
    }
}

/// IO-A4, steps 1-4, at the container/byte layer: does `output_bytes`
/// (freshly re-parsed here, step 1) explain every delta against
/// `input_bytes`/`input_inventory` through `changeset`'s touch and
/// structure records?
///
/// `input_inventory` is taken pre-parsed (the caller already opened the
/// input package to get this far); `output_bytes` is parsed fresh inside
/// this call because IO-A4 step 1 makes that specific parse's success a
/// named precondition (`InvalidOutput` on failure), not something a
/// caller should be trusted to have already checked.
pub fn detect_package_losses(
    input_bytes: &[u8],
    input_inventory: &PartInventory,
    output_bytes: &[u8],
    changeset: &ChangeSet,
    limits: &OpcLimits,
) -> Result<PackageLossReport, DetectPackageLossesError> {
    let output_inventory =
        read_inventory(output_bytes, limits).map_err(DetectPackageLossesError::InvalidOutput)?;

    let input_parts = named_parts(input_inventory);
    let output_parts = named_parts(&output_inventory);

    let read = |bytes: &[u8], part: &str, entry: &MemberEntry| {
        read_member_bytes(bytes, entry, limits).map_err(|e| {
            DetectPackageLossesError::PartUnreadable {
                part: part.to_string(),
                source: e,
            }
        })
    };

    // Steps 2-3, walked in INPUT member order: every input part is either
    // dropped (absent from output) or common (byte-compared).
    let mut dropped_names: Vec<String> = Vec::new();
    let mut dropped_bytes: Vec<(String, Vec<u8>)> = Vec::new();
    let mut content_changes: Vec<PackageLossFinding> = Vec::new();
    for (name, in_entry) in &input_parts {
        match find_by_name(&output_parts, name) {
            None => {
                let bytes = read(input_bytes, name, in_entry)?;
                dropped_bytes.push((name.clone(), bytes.bytes));
                dropped_names.push(name.clone());
            }
            Some(out_entry) => {
                let in_bytes = read(input_bytes, name, in_entry)?;
                let out_bytes = read(output_bytes, name, out_entry)?;
                if in_bytes.bytes != out_bytes.bytes {
                    // Step 5: try the semantic row diff for the two part
                    // kinds it covers; anything else (or a semantic diff
                    // that could not explain the delta) keeps the plain
                    // byte-level finding every other part gets.
                    let semantic = if name == CONTENT_TYPES_PART {
                        semantic_content_type_diff(&in_bytes.bytes, &out_bytes.bytes)
                    } else if is_rels_part(name) {
                        semantic_rel_diff(name, &in_bytes.bytes, &out_bytes.bytes)
                    } else {
                        None
                    };
                    match semantic {
                        Some(mut findings) => content_changes.append(&mut findings),
                        None => content_changes.push(PackageLossFinding::PartContentChanged {
                            part: name.clone(),
                            first_diff_offset: first_difference(&in_bytes.bytes, &out_bytes.bytes),
                            input_len: in_bytes.bytes.len() as u64,
                            output_len: out_bytes.bytes.len() as u64,
                        }),
                    }
                }
            }
        }
    }

    // Step 2, walked in OUTPUT member order: parts absent from input.
    let mut added_names: Vec<String> = Vec::new();
    let mut added_bytes: Vec<(String, Vec<u8>)> = Vec::new();
    for (name, out_entry) in &output_parts {
        if find_by_name(&input_parts, name).is_none() {
            let bytes = read(output_bytes, name, out_entry)?;
            added_bytes.push((name.clone(), bytes.bytes));
            added_names.push(name.clone());
        }
    }

    // Step 2's rename heuristic: a dropped/added pair with byte-identical
    // decompressed content. "Both raw classifications retained" -> the
    // Dropped/Added findings above are NOT removed when a rename is
    // detected; PartRenamed is additional corroborating evidence.
    let mut renames: Vec<(String, String)> = Vec::new();
    for (dropped_name, dropped_content) in &dropped_bytes {
        for (added_name, added_content) in &added_bytes {
            if dropped_content == added_content {
                renames.push((dropped_name.clone(), added_name.clone()));
            }
        }
    }

    // Deterministic assembly order: dropped (input order), added (output
    // order), renamed (dropped-order x added-order), content-changed
    // (input order). Fixed by construction, never by hash-map iteration.
    let mut findings: Vec<PackageLossFinding> = Vec::new();
    findings.extend(
        dropped_names
            .into_iter()
            .map(|part| PackageLossFinding::PartDropped { part }),
    );
    findings.extend(
        added_names
            .into_iter()
            .map(|part| PackageLossFinding::PartAdded { part }),
    );
    findings.extend(
        renames
            .into_iter()
            .map(|(from, to)| PackageLossFinding::PartRenamed { from, to }),
    );
    findings.extend(content_changes);

    let mut report = PackageLossReport::default();
    for finding in findings {
        if is_covered(changeset, &finding) {
            report.explained.push(finding);
        } else {
            report.unexplained.push(finding);
        }
    }
    Ok(report)
}

/// IO-A4 step 4: "find a covering ChangeSet record (touch on that part, or
/// structure record). Covered => explained; else unexplained."
fn is_covered(changeset: &ChangeSet, finding: &PackageLossFinding) -> bool {
    match finding {
        PackageLossFinding::PartAdded { part } => changeset.covers_part_added(part),
        PackageLossFinding::PartDropped { part } => changeset.covers_part_removed(part),
        PackageLossFinding::PartRenamed { from, to } => {
            changeset.records_rename(from, to)
                || (changeset.covers_part_removed(from) && changeset.covers_part_added(to))
        }
        PackageLossFinding::PartContentChanged { part, .. } => {
            changeset.covers_part_content_change(part)
        }
        // Step 5's own coverage lookup, keyed the same way
        // `ChangeSet::record_content_type_changed`/`record_rel_added`/
        // `record_rel_removed` already are (see those methods' own doc
        // comments and call sites) — a rename needs BOTH endpoints
        // declared, mirroring `PartRenamed`'s
        // `covers_part_removed(from) && covers_part_added(to)` fallback
        // arm one level up.
        PackageLossFinding::ContentTypeDefaultAdded { extension, .. }
        | PackageLossFinding::ContentTypeDefaultRemoved { extension, .. } => {
            changeset.covers_content_type_changed(extension)
        }
        PackageLossFinding::ContentTypeDefaultRenamed {
            from_extension,
            to_extension,
            ..
        } => {
            changeset.covers_content_type_changed(from_extension)
                && changeset.covers_content_type_changed(to_extension)
        }
        PackageLossFinding::ContentTypeOverrideAdded { part_name, .. }
        | PackageLossFinding::ContentTypeOverrideRemoved { part_name, .. } => {
            changeset.covers_content_type_changed(part_name)
        }
        PackageLossFinding::ContentTypeOverrideRenamed {
            from_part_name,
            to_part_name,
            ..
        } => {
            changeset.covers_content_type_changed(from_part_name)
                && changeset.covers_content_type_changed(to_part_name)
        }
        PackageLossFinding::RelEdgeAdded { rels_part, id, .. } => {
            changeset.covers_rel_added(rels_part, id)
        }
        PackageLossFinding::RelEdgeRemoved { rels_part, id, .. } => {
            changeset.covers_rel_removed(rels_part, id)
        }
        PackageLossFinding::RelEdgeRenamed {
            rels_part,
            from_id,
            to_id,
            ..
        } => {
            changeset.covers_rel_removed(rels_part, from_id)
                && changeset.covers_rel_added(rels_part, to_id)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::writer::{compress_member, write_zip};

    fn limits() -> OpcLimits {
        OpcLimits::default()
    }

    fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let members: Vec<_> = entries
            .iter()
            .map(|(name, bytes)| compress_member(name.as_bytes().to_vec(), bytes))
            .collect();
        write_zip(&members).expect("write_zip")
    }

    #[test]
    fn unchanged_package_is_zero_silent_loss_with_empty_changeset() {
        let input = build_zip(&[
            ("[Content_Types].xml", b"<Types/>"),
            ("ppt/presentation.xml", b"<presentation/>"),
        ]);
        let inv = read_inventory(&input, &limits()).expect("read_inventory");
        let changeset = ChangeSet::new();
        let report = detect_package_losses(&input, &inv, &input, &changeset, &limits())
            .expect("detect_package_losses");
        assert!(report.explained.is_empty());
        assert!(report.unexplained.is_empty());
        assert!(report.is_zero_silent_loss());
    }

    /// The load-bearing case: a real content change with NO covering
    /// touch must be reported unexplained (this is the "silent loss" the
    /// whole detector exists to catch).
    #[test]
    fn content_change_without_covering_touch_is_unexplained() {
        let input = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>hello</t></sld>")]);
        let output = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>bye</t></sld>")]);
        let inv = read_inventory(&input, &limits()).expect("read_inventory");
        let changeset = ChangeSet::new();
        let report = detect_package_losses(&input, &inv, &output, &changeset, &limits())
            .expect("detect_package_losses");
        assert_eq!(report.explained, vec![]);
        assert_eq!(
            report.unexplained,
            vec![PackageLossFinding::PartContentChanged {
                part: "/ppt/slides/slide1.xml".to_string(),
                first_diff_offset: 8,
                input_len: 23,
                output_len: 21,
            }]
        );
        assert!(!report.is_zero_silent_loss());
    }

    /// The same content change, this time WITH a covering touch, must be
    /// explained instead.
    #[test]
    fn content_change_with_covering_touch_is_explained() {
        let input = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>hello</t></sld>")]);
        let output = build_zip(&[("ppt/slides/slide1.xml", b"<sld><t>bye</t></sld>")]);
        let inv = read_inventory(&input, &limits()).expect("read_inventory");
        let mut changeset = ChangeSet::new();
        changeset
            .record_touch("/ppt/slides/slide1.xml", Some("sld/t".into()))
            .unwrap();
        let report = detect_package_losses(&input, &inv, &output, &changeset, &limits())
            .expect("detect_package_losses");
        assert_eq!(report.unexplained, vec![]);
        assert_eq!(report.explained.len(), 1);
        assert!(report.is_zero_silent_loss());
    }

    #[test]
    fn part_added_without_record_is_unexplained_but_with_record_is_explained() {
        let input = build_zip(&[("ppt/presentation.xml", b"<presentation/>")]);
        let output = build_zip(&[
            ("ppt/presentation.xml", b"<presentation/>"),
            ("ppt/media/image1.png", b"\x89PNGfakebytes"),
        ]);
        let inv = read_inventory(&input, &limits()).expect("read_inventory");

        let report_uncovered =
            detect_package_losses(&input, &inv, &output, &ChangeSet::new(), &limits())
                .expect("detect_package_losses");
        assert_eq!(
            report_uncovered.unexplained,
            vec![PackageLossFinding::PartAdded {
                part: "/ppt/media/image1.png".to_string()
            }]
        );

        let mut changeset = ChangeSet::new();
        changeset
            .record_part_added("/ppt/media/image1.png")
            .unwrap();
        let report_covered = detect_package_losses(&input, &inv, &output, &changeset, &limits())
            .expect("detect_package_losses");
        assert_eq!(report_covered.unexplained, vec![]);
        assert_eq!(report_covered.explained.len(), 1);
    }

    #[test]
    fn part_dropped_without_record_is_unexplained_but_with_record_is_explained() {
        let input = build_zip(&[
            ("ppt/presentation.xml", b"<presentation/>"),
            ("ppt/media/image1.png", b"\x89PNGfakebytes"),
        ]);
        let output = build_zip(&[("ppt/presentation.xml", b"<presentation/>")]);
        let inv = read_inventory(&input, &limits()).expect("read_inventory");

        let report_uncovered =
            detect_package_losses(&input, &inv, &output, &ChangeSet::new(), &limits())
                .expect("detect_package_losses");
        assert_eq!(
            report_uncovered.unexplained,
            vec![PackageLossFinding::PartDropped {
                part: "/ppt/media/image1.png".to_string()
            }]
        );

        let mut changeset = ChangeSet::new();
        changeset
            .record_part_removed("/ppt/media/image1.png")
            .unwrap();
        let report_covered = detect_package_losses(&input, &inv, &output, &changeset, &limits())
            .expect("detect_package_losses");
        assert_eq!(report_covered.unexplained, vec![]);
    }

    /// Rename heuristic: a dropped part and an added part with identical
    /// decompressed bytes produce a `PartRenamed` finding IN ADDITION TO
    /// the raw `PartDropped`/`PartAdded` findings (spec: "both raw
    /// classifications retained").
    #[test]
    fn identical_content_dropped_and_added_is_reported_as_rename_plus_raw_pair() {
        let input = build_zip(&[("ppt/media/image1.png", b"same-bytes-here")]);
        let output = build_zip(&[("ppt/media/image9.png", b"same-bytes-here")]);
        let inv = read_inventory(&input, &limits()).expect("read_inventory");

        let report = detect_package_losses(&input, &inv, &output, &ChangeSet::new(), &limits())
            .expect("detect_package_losses");
        // All three raw findings present (order: dropped, added, renamed).
        assert_eq!(
            report.unexplained,
            vec![
                PackageLossFinding::PartDropped {
                    part: "/ppt/media/image1.png".to_string()
                },
                PackageLossFinding::PartAdded {
                    part: "/ppt/media/image9.png".to_string()
                },
                PackageLossFinding::PartRenamed {
                    from: "/ppt/media/image1.png".to_string(),
                    to: "/ppt/media/image9.png".to_string(),
                },
            ]
        );

        let mut changeset = ChangeSet::new();
        changeset
            .record_part_renamed("/ppt/media/image1.png", "/ppt/media/image9.png")
            .unwrap();
        let covered = detect_package_losses(&input, &inv, &output, &changeset, &limits())
            .expect("detect_package_losses");
        // A rename record covers all three derived findings: `records_rename`
        // covers the PartRenamed finding directly, and the from/to endpoints
        // individually satisfy `covers_part_removed`/`covers_part_added` for
        // the raw Dropped/Added pair.
        assert_eq!(covered.unexplained, vec![]);
        assert_eq!(covered.explained.len(), 3);
    }

    /// ORDER: findings for multiple dropped/added parts follow each
    /// inventory's own member order, not alphabetical or reversed.
    #[test]
    fn multiple_findings_preserve_member_order() {
        let input = build_zip(&[
            ("ppt/media/imageZ.png", b"z-content"),
            ("ppt/media/imageA.png", b"a-content"),
        ]);
        let output = build_zip(&[]);
        let inv = read_inventory(&input, &limits()).expect("read_inventory");
        let report = detect_package_losses(&input, &inv, &output, &ChangeSet::new(), &limits())
            .expect("detect_package_losses");
        assert_eq!(
            report.unexplained,
            vec![
                PackageLossFinding::PartDropped {
                    part: "/ppt/media/imageZ.png".to_string()
                },
                PackageLossFinding::PartDropped {
                    part: "/ppt/media/imageA.png".to_string()
                },
            ],
            "dropped findings must follow input member order (Z before A), not sort order"
        );
    }

    /// SEC-REQ-1 (SPEC-14 "Ceiling quick-reference": `max_rels`, 65,536):
    /// a `.rels` part that breaches [`content_rel_model::MAX_RELS_PER_PART`]
    /// must still be reported as a change -- `semantic_rel_diff` degrades to
    /// `None` (see that function's own doc comment), and step 5's `None`
    /// arm falls back to the plain byte-level `PartContentChanged` finding
    /// used for every other part kind. This is the zero-silent-loss proof
    /// for the ceiling: a hostile `.rels` part must never make a real
    /// change on that part invisible to the detector.
    #[test]
    fn rels_part_past_max_rels_ceiling_falls_back_to_byte_level_finding() {
        fn rels_xml(n: usize, last_target: &str) -> Vec<u8> {
            let mut xml = String::from(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
            );
            for i in 0..n {
                let target = if i + 1 == n {
                    last_target.to_string()
                } else {
                    format!("part{i}.xml")
                };
                xml.push_str(&format!(
                    r#"<Relationship Id="rId{i}" Type="t" Target="{target}"/>"#
                ));
            }
            xml.push_str("</Relationships>");
            xml.into_bytes()
        }

        let n = content_rel_model::MAX_RELS_PER_PART + 1;
        let in_rels = rels_xml(n, "original-target.xml");
        let out_rels = rels_xml(n, "changed-target.xml");
        assert_ne!(in_rels, out_rels, "the fixture must actually differ");
        // Confirm the ceiling really is what makes this part opaque to the
        // semantic model, not some unrelated parse failure.
        assert!(content_rel_model::parse_relationships(&in_rels).is_none());

        let input = build_zip(&[
            ("ppt/presentation.xml", b"<presentation/>"),
            ("ppt/_rels/presentation.xml.rels", &in_rels),
        ]);
        let output = build_zip(&[
            ("ppt/presentation.xml", b"<presentation/>"),
            ("ppt/_rels/presentation.xml.rels", &out_rels),
        ]);
        let inv = read_inventory(&input, &limits()).expect("read_inventory");

        let report = detect_package_losses(&input, &inv, &output, &ChangeSet::new(), &limits())
            .expect("detect_package_losses");

        // Not silently dropped, and not a semantic RelEdge* finding either
        // (the ceiling means the model never got that far) -- exactly one
        // plain byte-level finding on the oversized rels part.
        assert_eq!(report.unexplained.len(), 1);
        assert!(matches!(
            &report.unexplained[0],
            PackageLossFinding::PartContentChanged { part, .. }
                if part == "/ppt/_rels/presentation.xml.rels"
        ));
        assert!(!report.is_zero_silent_loss());

        // And a covering touch explains it exactly like any other
        // byte-level content change -- the ceiling changes *which* finding
        // shape is produced, never whether the change is coverable.
        let mut changeset = ChangeSet::new();
        changeset
            .record_touch("/ppt/_rels/presentation.xml.rels", None)
            .unwrap();
        let covered = detect_package_losses(&input, &inv, &output, &changeset, &limits())
            .expect("detect_package_losses");
        assert_eq!(covered.unexplained, vec![]);
        assert_eq!(covered.explained.len(), 1);
    }

    /// Step 1 precondition: unparseable output bytes are `InvalidOutput`,
    /// not a panic and not silently treated as "everything dropped".
    #[test]
    fn unparseable_output_is_invalid_output_error() {
        let input = build_zip(&[("ppt/presentation.xml", b"<presentation/>")]);
        let inv = read_inventory(&input, &limits()).expect("read_inventory");
        let garbage = b"not a zip file at all".to_vec();
        let err = detect_package_losses(&input, &inv, &garbage, &ChangeSet::new(), &limits())
            .expect_err("garbage output must fail, not succeed");
        assert!(matches!(err, DetectPackageLossesError::InvalidOutput(_)));
    }
}
