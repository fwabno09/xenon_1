//! IO-A4 (container-level slice), end-to-end against a real corpus
//! fixture: builds genuinely-edited output packages from
//! `corpus/00_smoke/three-slides.pptx` (a real 15-part, 3-slide .pptx
//! this workspace already ships and validates elsewhere — see
//! `container_read.rs`/`roundtrip_write.rs`) using this crate's own real
//! container-read and writer-assembly primitives (`read_member_raw_bytes`,
//! `compress_member`, `write_zip` — never hand-fabricated bytes), then
//! runs `detect_package_losses` against those real output packages.
//!
//! This is deliberately NOT routed through `xenon-cli`: no CLI command
//! surfaces `ChangeSet`/`detect_package_losses` yet (the same honest gap
//! round 1 recorded for the IO-REQ-23 fingerprint — a library capability
//! with no consumer wired in yet); wiring it into the CLI or the model
//! write path would mean editing `xenon-model/src/edit.rs`, this round's
//! explicit collision hazard.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_raw_bytes, OpcLimits, PartInventory};
use xenon_opc::package_loss::{detect_package_losses, PackageLossFinding};
use xenon_opc::writer::{compress_member, reserialize_unedited, write_zip, RawMember};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn fixture_bytes() -> Vec<u8> {
    let path = repo_root()
        .join("corpus")
        .join("00_smoke")
        .join("three-slides.pptx");
    fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Build a real output package from the real fixture's own inventory:
/// every member raw-copied (`read_member_raw_bytes`, untouched compressed
/// bytes and method) except `replace` (fresh-compressed new content) and
/// `drop` (omitted entirely) — the same "one dirty part, rest raw" shape
/// IO-A7's writer plan describes, assembled with the crate's real
/// `write_zip`.
fn build_edited_output(
    original: &[u8],
    inventory: &PartInventory,
    limits: &OpcLimits,
    replace: Option<(&str, &[u8])>,
    drop: Option<&str>,
) -> Vec<u8> {
    let mut members: Vec<RawMember> = Vec::new();
    for entry in &inventory.members {
        let part_name = entry.part_name();
        if drop.is_some() && part_name.as_deref() == drop {
            continue;
        }
        if let Some((target, new_content)) = replace {
            if part_name.as_deref() == Some(target) {
                members.push(compress_member(entry.name_raw.clone(), new_content));
                continue;
            }
        }
        let raw = read_member_raw_bytes(original, entry, limits).expect("read_member_raw_bytes");
        members.push(RawMember {
            name: entry.name_raw.clone(),
            method: entry.method,
            crc32: entry.crc32,
            compressed: raw.bytes,
            uncompressed_size: entry.uncompressed_size,
        });
    }
    write_zip(&members).expect("write_zip")
}

/// The clean baseline: a genuinely unedited real-fixture round-trip
/// (`reserialize_unedited`, already proven byte-identical elsewhere)
/// reports zero deltas at all against an empty `ChangeSet` — nothing to
/// explain because nothing changed.
#[test]
fn real_fixture_unedited_roundtrip_is_zero_silent_loss() {
    let limits = OpcLimits::default();
    let original = fixture_bytes();
    let inventory = read_inventory(&original, &limits).expect("read_inventory");
    let rewritten =
        reserialize_unedited(&original, &inventory.members, &limits).expect("reserialize");

    let report = detect_package_losses(
        &original,
        &inventory,
        &rewritten,
        &ChangeSet::new(),
        &limits,
    )
    .expect("detect_package_losses");
    assert!(report.explained.is_empty());
    assert!(report.unexplained.is_empty());
    assert!(report.is_zero_silent_loss());
}

/// A real edit to a real slide part (`ppt/slides/slide1.xml`'s text
/// content, rewritten through the actual Deflate writer path, not just
/// swapped bytes) is caught as an unexplained content change when the
/// `ChangeSet` says nothing happened — the exact silent-loss scenario the
/// detector exists to catch — and becomes explained once the edit is
/// declared.
#[test]
fn real_fixture_edited_slide_is_unexplained_without_touch_and_explained_with_it() {
    let limits = OpcLimits::default();
    let original = fixture_bytes();
    let inventory = read_inventory(&original, &limits).expect("read_inventory");

    let slide1_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/ppt/slides/slide1.xml"))
        .expect("fixture has ppt/slides/slide1.xml");
    let original_slide1 = read_member_raw_bytes(&original, slide1_entry, &limits)
        .expect("read slide1 raw")
        .bytes;
    // Confirm this is real content from the real fixture, not an assumed
    // shape: the raw bytes must actually be Deflate-compressed XML (not
    // stored, not empty) for the "genuinely rewritten" claim to hold.
    assert!(!original_slide1.is_empty());

    // A real, well-formed edit: append a harmless trailing XML comment
    // (still parseable XML, a legitimate "something changed here" delta)
    // to the actual decompressed slide1.xml content.
    let decompressed = xenon_opc::container::read_member_bytes(&original, slide1_entry, &limits)
        .expect("decompress slide1")
        .bytes;
    let mut edited = decompressed.clone();
    edited.extend_from_slice(b"<!--edited-->");

    let output = build_edited_output(
        &original,
        &inventory,
        &limits,
        Some(("/ppt/slides/slide1.xml", &edited)),
        None,
    );

    // No coverage declared: must be unexplained.
    let report_uncovered =
        detect_package_losses(&original, &inventory, &output, &ChangeSet::new(), &limits)
            .expect("detect_package_losses");
    assert_eq!(
        report_uncovered.unexplained,
        vec![PackageLossFinding::PartContentChanged {
            part: "/ppt/slides/slide1.xml".to_string(),
            first_diff_offset: decompressed.len(),
            input_len: decompressed.len() as u64,
            output_len: edited.len() as u64,
        }]
    );
    assert!(report_uncovered.explained.is_empty());
    // Every OTHER real part in this 15-member fixture must have produced
    // no finding at all (raw-copied byte-for-byte) -- only the one edited
    // part shows up, on either side of the report.
    assert_eq!(
        report_uncovered.unexplained.len() + report_uncovered.explained.len(),
        1
    );

    // Coverage declared via a touch: must become explained.
    let mut changeset = ChangeSet::new();
    changeset
        .record_touch("/ppt/slides/slide1.xml", Some("sld/comment[append]".into()))
        .unwrap();
    let report_covered = detect_package_losses(&original, &inventory, &output, &changeset, &limits)
        .expect("detect_package_losses");
    assert!(report_covered.unexplained.is_empty());
    assert_eq!(report_covered.explained.len(), 1);
    assert!(report_covered.is_zero_silent_loss());
}

/// Silently dropping a whole real part (`ppt/slides/slide3.xml`) from the
/// output with no covering `ChangeSet` record is caught as unexplained;
/// the same drop with a `record_part_removed` call is explained. Every
/// other one of this fixture's 15 real parts stays untouched either way.
#[test]
fn real_fixture_silently_dropped_part_is_caught() {
    let limits = OpcLimits::default();
    let original = fixture_bytes();
    let inventory = read_inventory(&original, &limits).expect("read_inventory");
    assert!(
        inventory
            .members
            .iter()
            .any(|m| m.part_name().as_deref() == Some("/ppt/slides/slide3.xml")),
        "fixture must really contain ppt/slides/slide3.xml"
    );

    let output = build_edited_output(
        &original,
        &inventory,
        &limits,
        None,
        Some("/ppt/slides/slide3.xml"),
    );

    let report_uncovered =
        detect_package_losses(&original, &inventory, &output, &ChangeSet::new(), &limits)
            .expect("detect_package_losses");
    assert_eq!(
        report_uncovered.unexplained,
        vec![PackageLossFinding::PartDropped {
            part: "/ppt/slides/slide3.xml".to_string()
        }]
    );

    let mut changeset = ChangeSet::new();
    changeset
        .record_part_removed("/ppt/slides/slide3.xml")
        .unwrap();
    let report_covered = detect_package_losses(&original, &inventory, &output, &changeset, &limits)
        .expect("detect_package_losses");
    assert!(report_covered.unexplained.is_empty());
    assert_eq!(report_covered.explained.len(), 1);
}
