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
//! **What this slice does NOT do (steps 5-6 read literally, honestly
//! scoped out):** step 5 (content-type map and relationship edge-set
//! comparison as their own semantic graphs) needs a `ContentTypeMap`/
//! `RelEdge` model that does not exist anywhere in `xenon-opc` today (see
//! `crate` root docs); `[Content_Types].xml` and every `*.rels` file are
//! still covered here, but only as ordinary ZIP members subject to the
//! same byte-comparison this module gives every other part (SPEC-03's own
//! "even `[Content_Types].xml` obeys the dirty-part rule — it is a part,
//! not metadata" backs treating it this way, though a real edge-set diff
//! is strictly more precise and remains future work). Step 6's
//! `E_SERIALIZE` API-level wiring (no bytes emitted, engine state
//! unchanged) is SPEC-07/engine-choke-point work, not this container
//! module's.

use crate::changeset::ChangeSet;
use crate::container::{
    read_inventory, read_member_bytes, ContainerError, MemberEntry, OpcLimits, PartInventory,
};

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
    /// "original decompressed content").
    PartContentChanged {
        part: String,
        first_diff_offset: usize,
        input_len: u64,
        output_len: u64,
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
                    content_changes.push(PackageLossFinding::PartContentChanged {
                        part: name.clone(),
                        first_diff_offset: first_difference(&in_bytes.bytes, &out_bytes.bytes),
                        input_len: in_bytes.bytes.len() as u64,
                        output_len: out_bytes.bytes.len() as u64,
                    });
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
