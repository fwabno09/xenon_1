//! SPEC-17 MEDIA-REQ-2 ("Preservation-vs-render separation... media/
//! object parts round-trip byte-identically under the zero-silent-loss
//! gate regardless of render support") for the specific asset class this
//! run adds explicit placeholder-rendering for: EMF metafiles.
//! `unedited_roundtrip_is_byte_identical` (`roundtrip_write.rs`, this
//! same crate) already proves this property generically, for whichever
//! bytes the 00_smoke fixtures happen to carry — none of them contain an
//! EMF/WMF media part, so that existing coverage has never actually
//! exercised this asset class. This file closes that gap with its own
//! fixture, real enough to open/re-serialize through the actual `xenon-
//! opc` read + write path (not merely "these bytes are equal," which
//! would prove nothing about the pipeline).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_opc::writer::reserialize_unedited;

/// Minimal stored-only (uncompressed) ZIP writer — the same helper this
/// workspace's own `xenon_core::image` test module and the sibling
/// `crates/xenon-cli/tests/media_emf_placeholder_cli.rs` both carry their
/// own copy of (see either's own doc comment for why: separate
/// compilation units, no shared `tests/common` module).
fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in members {
        let lho = u32::try_from(out.len()).expect("small archive");
        let size = u32::try_from(data.len()).expect("small member");
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x0021u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0x0021u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&lho.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).expect("small archive");
    let cd_size = u32::try_from(cd.len()).expect("small archive");
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// A real, structurally self-consistent minimal EMF (`ENHMETAHEADER` +
/// `EMR_EOF`) — the identical construction `xenon_raster::placeholder`,
/// `xenon_raster::render`, and the sibling CLI test's own unit tests use.
fn build_minimal_emf() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&1u32.to_le_bytes()); // iType = EMR_HEADER
    out.extend_from_slice(&88u32.to_le_bytes()); // nSize
    out.extend_from_slice(&[0u8; 16]); // rclBounds
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&2540i32.to_le_bytes());
    out.extend_from_slice(&2540i32.to_le_bytes()); // rclFrame
    out.extend_from_slice(b" EMF"); // dSignature
    out.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // nVersion
    out.extend_from_slice(&108u32.to_le_bytes()); // nBytes
    out.extend_from_slice(&2u32.to_le_bytes()); // nRecords
    out.extend_from_slice(&[0u8; 4]); // nHandles + sReserved
    out.extend_from_slice(&[0u8; 12]); // nDescription/offDescription/nPalEntries
    out.extend_from_slice(&[0u8; 16]); // szlDevice + szlMillimeters
    out.extend_from_slice(&14u32.to_le_bytes()); // iType = EMR_EOF
    out.extend_from_slice(&20u32.to_le_bytes()); // nSize
    out.extend_from_slice(&0u32.to_le_bytes()); // nPalEntries
    out.extend_from_slice(&16u32.to_le_bytes()); // offPalEntries
    out.extend_from_slice(&20u32.to_le_bytes()); // nSizeLast
    assert_eq!(out.len(), 108);
    out
}

const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="emf" ContentType="image/x-emf"/>
</Types>"#;

const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/imageEmf.emf"/>
</Relationships>"#;

const EMF_MEMBER_NAME: &str = "ppt/media/imageEmf.emf";

/// A package-shaped (not spec-complete — this file's own job is the OPC
/// read/write layer, which never looks past `[Content_Types].xml`/rels/
/// member bytes) fixture carrying one real EMF media part.
fn build_fixture_with_emf(emf_bytes: &[u8]) -> Vec<u8> {
    let members: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", b"<x/>"),
        ("ppt/slides/slide1.xml", b"<x/>"),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        (EMF_MEMBER_NAME, emf_bytes),
    ];
    build_zip(&members)
}

fn find_emf_bytes(file: &[u8], limits: &OpcLimits) -> Vec<u8> {
    let inventory = read_inventory(file, limits).expect("read_inventory must succeed");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw == EMF_MEMBER_NAME.as_bytes())
        .unwrap_or_else(|| panic!("{EMF_MEMBER_NAME} must be present in the inventory"));
    read_member_bytes(file, entry, limits)
        .expect("read_member_bytes must succeed")
        .bytes
}

/// The direct read: opening the fixture must surface the EMF part's own
/// bytes completely unchanged (never re-encoded, truncated, or
/// substituted) — the baseline half of MEDIA-REQ-2, checked before the
/// write-path half below.
#[test]
fn opening_the_fixture_surfaces_the_emf_parts_bytes_verbatim() {
    let emf_bytes = build_minimal_emf();
    let fixture = build_fixture_with_emf(&emf_bytes);
    let limits = OpcLimits::default();
    let read_back = find_emf_bytes(&fixture, &limits);
    assert_eq!(
        read_back, emf_bytes,
        "the EMF media part's bytes must come back byte-for-byte identical \
         to what was embedded, whether or not anything ever renders them"
    );
}

/// The real write-path proof: reading the fixture into a
/// [`xenon_opc::container::PartInventory`] and running it through the
/// actual [`reserialize_unedited`] writer (the same function
/// `roundtrip_write.rs`'s own `unedited_roundtrip_is_byte_identical`
/// exercises for the 00_smoke corpus, none of which carry an EMF/WMF
/// media part) must still carry the EMF part's own bytes through
/// completely unchanged in the *rewritten* archive — MEDIA-REQ-2's own
/// "media/object parts round-trip byte-identically... regardless of
/// render support" claim, checked against a real write, not merely a
/// read.
#[test]
fn the_actual_opc_writer_round_trips_the_emf_parts_bytes_byte_for_byte() {
    let emf_bytes = build_minimal_emf();
    let fixture = build_fixture_with_emf(&emf_bytes);
    let limits = OpcLimits::default();

    let inventory = read_inventory(&fixture, &limits).expect("read_inventory must succeed");
    assert!(
        inventory
            .members
            .iter()
            .any(|m| m.name_raw == EMF_MEMBER_NAME.as_bytes()),
        "sanity: the EMF member must actually be in the inventory before \
         the real preservation claim below means anything"
    );

    let rewritten = reserialize_unedited(&fixture, &inventory.members, &limits, &inventory.comment)
        .expect("reserialize_unedited must succeed on a well-formed fixture");
    let round_tripped_emf_bytes = find_emf_bytes(&rewritten, &limits);

    assert_eq!(
        round_tripped_emf_bytes, emf_bytes,
        "the EMF media part must survive a full read + rewrite cycle \
         through the real xenon-opc writer byte-for-byte -- never \
         silently dropped, truncated, or re-encoded, even though this \
         asset class is never decoded or fully parsed by any tier-1 code \
         path (MEDIA-REQ-1/MEDIA-REQ-2)"
    );

    // Idempotence, the same property `roundtrip_write.rs`'s own
    // `reserialize_is_idempotent` pins generically: rewriting the
    // already-rewritten bytes a second time must reproduce the EMF
    // part's bytes identically again, not merely once.
    let inventory2 =
        read_inventory(&rewritten, &limits).expect("read_inventory on the rewritten bytes");
    let rewritten2 = reserialize_unedited(
        &rewritten,
        &inventory2.members,
        &limits,
        &inventory2.comment,
    )
    .expect("reserialize_unedited must succeed a second time");
    let twice_round_tripped_emf_bytes = find_emf_bytes(&rewritten2, &limits);
    assert_eq!(twice_round_tripped_emf_bytes, emf_bytes);
}
