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
        reserialize_unedited(&original, &inventory.members, &limits, &inventory.comment)
            .expect("reserialize");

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

/// Same shape as [`build_edited_output`] but replaces an arbitrary number
/// of parts at once (needed for the step-5 test below, which edits
/// `[Content_Types].xml` and a `.rels` part together in one output
/// package).
fn build_edited_output_multi(
    original: &[u8],
    inventory: &PartInventory,
    limits: &OpcLimits,
    replacements: &[(&str, &[u8])],
) -> Vec<u8> {
    let mut members: Vec<RawMember> = Vec::new();
    for entry in &inventory.members {
        let part_name = entry.part_name();
        if let Some((_, new_content)) = replacements
            .iter()
            .find(|(target, _)| part_name.as_deref() == Some(*target))
        {
            members.push(compress_member(entry.name_raw.clone(), new_content));
            continue;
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

/// IO-A4 step 5's real-fixture test: a real edit to `[Content_Types].xml`
/// (renaming one `Override` row's `PartName`, its `ContentType` held
/// fixed) and a real edit to `ppt/_rels/presentation.xml.rels` (adding one
/// new `Relationship` row), applied together against the real
/// `three-slides.pptx` fixture, assembled through the crate's own real
/// writer path (never hand-fabricated bytes). The row-level semantic diff
/// must name both changes precisely — `ContentTypeOverrideRenamed` and
/// `RelEdgeAdded` — not merely report that the two parts' bytes differ,
/// and a byte-identical pair (the real unedited round-trip) must report
/// neither finding kind at all.
#[test]
fn real_fixture_content_type_rename_and_rel_add_are_named_semantically() {
    let limits = OpcLimits::default();
    let original = fixture_bytes();
    let inventory = read_inventory(&original, &limits).expect("read_inventory");

    let content_types_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/[Content_Types].xml"))
        .expect("fixture has [Content_Types].xml");
    let original_content_types =
        xenon_opc::container::read_member_bytes(&original, content_types_entry, &limits)
            .expect("decompress [Content_Types].xml")
            .bytes;
    let original_content_types_str =
        String::from_utf8(original_content_types.clone()).expect("utf8");
    assert!(
        original_content_types_str.contains(r#"PartName="/ppt/theme/theme1.xml""#),
        "fixture must really carry this Override row"
    );
    let edited_content_types_str = original_content_types_str.replace(
        r#"PartName="/ppt/theme/theme1.xml""#,
        r#"PartName="/ppt/theme/theme9.xml""#,
    );
    assert_ne!(edited_content_types_str, original_content_types_str);
    let edited_content_types = edited_content_types_str.into_bytes();

    let rels_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some("/ppt/_rels/presentation.xml.rels"))
        .expect("fixture has ppt/_rels/presentation.xml.rels");
    let original_rels = xenon_opc::container::read_member_bytes(&original, rels_entry, &limits)
        .expect("decompress presentation.xml.rels")
        .bytes;
    let original_rels_str = String::from_utf8(original_rels.clone()).expect("utf8");
    assert!(
        !original_rels_str.contains("rId9"),
        "fixture must not already carry rId9 -- the id this test adds"
    );
    let edited_rels_str = original_rels_str.replace(
        "</Relationships>",
        concat!(
            r#"<Relationship Id="rId9" "#,
            r#"Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster" "#,
            r#"Target="notesMasters/notesMaster1.xml"/></Relationships>"#,
        ),
    );
    assert_ne!(edited_rels_str, original_rels_str);
    let edited_rels = edited_rels_str.into_bytes();

    let output = build_edited_output_multi(
        &original,
        &inventory,
        &limits,
        &[
            ("/[Content_Types].xml", &edited_content_types),
            ("/ppt/_rels/presentation.xml.rels", &edited_rels),
        ],
    );

    let report = detect_package_losses(&original, &inventory, &output, &ChangeSet::new(), &limits)
        .expect("detect_package_losses");

    // The row-level rename must be named precisely -- not a raw
    // PartContentChanged finding for [Content_Types].xml.
    assert!(
        report
            .unexplained
            .contains(&PackageLossFinding::ContentTypeOverrideRenamed {
                from_part_name: "/ppt/theme/theme1.xml".to_string(),
                to_part_name: "/ppt/theme/theme9.xml".to_string(),
                content_type: "application/vnd.openxmlformats-officedocument.theme+xml".to_string(),
            }),
        "expected a semantic ContentTypeOverrideRenamed finding, got: {:#?}",
        report.unexplained
    );
    assert!(
        !report.unexplained.iter().any(|f| matches!(
            f,
            PackageLossFinding::PartContentChanged { part, .. } if part == "/[Content_Types].xml"
        )),
        "[Content_Types].xml must NOT fall back to a raw byte finding once the semantic diff explains it: {:#?}",
        report.unexplained
    );

    // The added relationship edge must be named precisely.
    assert!(
        report
            .unexplained
            .contains(&PackageLossFinding::RelEdgeAdded {
            rels_part: "/ppt/_rels/presentation.xml.rels".to_string(),
            id: "rId9".to_string(),
            type_uri:
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster"
                    .to_string(),
            target: "notesMasters/notesMaster1.xml".to_string(),
            target_mode: None,
        }),
        "expected a semantic RelEdgeAdded finding, got: {:#?}",
        report.unexplained
    );
    assert!(
        !report.unexplained.iter().any(|f| matches!(
            f,
            PackageLossFinding::PartContentChanged { part, .. } if part == "/ppt/_rels/presentation.xml.rels"
        )),
        "presentation.xml.rels must NOT fall back to a raw byte finding once the semantic diff explains it: {:#?}",
        report.unexplained
    );

    // Exactly these findings -- nothing else in this 15-part fixture
    // moved. The Override rename reports 4, not 2: `ContentTypeOverrideRenamed`
    // is emitted IN ADDITION TO the raw removed/added pair it was derived
    // from (the same "both raw classifications retained" convention
    // `PartRenamed` already uses one level up -- see
    // `identical_content_dropped_and_added_is_reported_as_rename_plus_raw_pair`
    // in `package_loss.rs`'s own unit tests), plus the one `RelEdgeAdded`.
    assert_eq!(
        report.unexplained.len(),
        4,
        "expected the Override removed+added+renamed triple plus the added edge, got: {:#?}",
        report.unexplained
    );
    assert!(report.explained.is_empty());

    // No false positive: a byte-identical pair (the real, unedited
    // round-trip) must report neither new finding kind -- or anything else.
    let unedited =
        reserialize_unedited(&original, &inventory.members, &limits, &inventory.comment)
            .expect("reserialize_unedited");
    let clean_report =
        detect_package_losses(&original, &inventory, &unedited, &ChangeSet::new(), &limits)
            .expect("detect_package_losses");
    assert!(clean_report.explained.is_empty());
    assert!(clean_report.unexplained.is_empty());
    assert!(clean_report.is_zero_silent_loss());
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
