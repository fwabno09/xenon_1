//! SPEC-17 MEDIA-REQ-2 ("Preservation-vs-render separation... media/
//! object parts round-trip byte-identically under the zero-silent-loss
//! gate regardless of render support") for the OLE/embedded-object asset
//! class this run adds explicit placeholder-rendering for (see
//! `crates/xenon-raster/src/placeholder.rs`'s own `ole_object_placeholder`
//! and its doc comment for the render-side half of this same policy) — a
//! genuinely *different* asset class than `media_class_preservation.rs`'s
//! own EMF/WMF metafile fixture (this crate's sibling file, round 1's own
//! addition): an OLE object is never even a candidate for the raw-image
//! decode dispatch chain a `p:pic`'s blip bytes go through (there is no
//! blip at all — a `p:graphicFrame`'s `a:graphicData` names the payload
//! part indirectly, per SPEC-17's own "OLE & chart part inventories"
//! section), and its own CFB/open-format payload is preserved-opaque by
//! policy, never sniffed even at the bounded-header level PNG/JPEG/GIF
//! get (SPEC-17's own "Image sniffer byte layouts" section names those
//! three by name and no others).
//!
//! `unedited_roundtrip_is_byte_identical` (`roundtrip_write.rs`, this same
//! crate) already proves the underlying byte-preservation property
//! generically, for whichever bytes the 00_smoke fixtures happen to
//! carry — none of them contain an OLE/embedded-object media part, so
//! that existing coverage has never actually exercised this asset class
//! either. This file closes that gap with its own fixture, real enough to
//! open/re-serialize through the actual `xenon-opc` read + write path
//! (not merely "these bytes are equal," which would prove nothing about
//! the pipeline) — the identical structure and rationale
//! `media_class_preservation.rs` already established for its own asset
//! class, reused here rather than reinvented.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_opc::writer::reserialize_unedited;

/// Minimal stored-only (uncompressed) ZIP writer — the same helper this
/// workspace's own `xenon_core::image` test module, the sibling
/// `media_class_preservation.rs`, and `crates/xenon-cli/tests/
/// media_emf_placeholder_cli.rs` all carry their own copy of (see any of
/// their own doc comments for why: separate compilation units, no shared
/// `tests/common` module across integration-test crates).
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

/// A real Compound File Binary (CFB, MS-CFB) header prefix — `D0 CF 11 E0
/// A1 B1 1A E1` is `CFBF_SIGNATURE` (MS-CFB §2.2), the fixed 8-byte magic
/// every legacy OLE2 compound-file container (`.doc`/`.xls`/an embedded
/// `p:oleObj` payload alike) begins with, byte-for-byte — not an invented
/// placeholder pattern. The remaining bytes are a plausible (if
/// content-free) CFB header tail: version fields, sector shift, and
/// zero-filled reserved/FAT-pointer regions a real writer would populate
/// — this file's own job is the OPC read/write layer, which never parses
/// past the raw member bytes, so a fully valid FAT/directory structure
/// buys nothing here (same "package-shaped, not spec-complete" posture
/// `media_class_preservation.rs`'s own `build_minimal_emf` doc comment
/// already states for its asset class).
fn build_minimal_ole_payload() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]); // CFB signature
    out.extend_from_slice(&[0u8; 16]); // CLSID (unused, zeroed)
    out.extend_from_slice(&0x003Eu16.to_le_bytes()); // minor version
    out.extend_from_slice(&0x0003u16.to_le_bytes()); // major version (512-byte sectors)
    out.extend_from_slice(&0xFFFEu16.to_le_bytes()); // byte order (little-endian)
    out.extend_from_slice(&9u16.to_le_bytes()); // sector shift (2^9 = 512)
    out.extend_from_slice(&6u16.to_le_bytes()); // mini sector shift (2^6 = 64)
    out.extend_from_slice(&[0u8; 6]); // reserved
    out.extend_from_slice(&[0u8; 4]); // number of directory sectors (v3: 0)
    out.extend_from_slice(&[0u8; 4]); // number of FAT sectors
    out.extend_from_slice(&[0u8; 4]); // first directory sector location
    out.extend_from_slice(&[0u8; 4]); // transaction signature
    out.extend_from_slice(&[0u8; 4]); // mini stream cutoff size (unused here)
    out.extend_from_slice(&0xFFFF_FFFEu32.to_le_bytes()); // first mini FAT sector (none)
    out.extend_from_slice(&[0u8; 4]); // number of mini FAT sectors
    out.extend_from_slice(&0xFFFF_FFFEu32.to_le_bytes()); // first DIFAT sector (none)
    out.extend_from_slice(&[0u8; 4]); // number of DIFAT sectors
    out.extend_from_slice(&[0xFFu8; 4 * 109]); // 109 DIFAT entries, all "free"
    assert_eq!(
        out.len(),
        512,
        "sanity: a real CFB header is exactly one 512-byte sector"
    );
    out
}

const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="bin" ContentType="application/vnd.openxmlformats-officedocument.oleObject"/>
</Types>"#;

const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject" Target="../embeddings/oleObject1.bin"/>
</Relationships>"#;

const OLE_MEMBER_NAME: &str = "ppt/embeddings/oleObject1.bin";

/// A package-shaped (not spec-complete — this file's own job is the OPC
/// read/write layer, which never looks past `[Content_Types].xml`/rels/
/// member bytes) fixture carrying one real OLE-object embedding part.
fn build_fixture_with_ole(ole_bytes: &[u8]) -> Vec<u8> {
    let members: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", b"<x/>"),
        ("ppt/slides/slide1.xml", b"<x/>"),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        (OLE_MEMBER_NAME, ole_bytes),
    ];
    build_zip(&members)
}

fn find_ole_bytes(file: &[u8], limits: &OpcLimits) -> Vec<u8> {
    let inventory = read_inventory(file, limits).expect("read_inventory must succeed");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw == OLE_MEMBER_NAME.as_bytes())
        .unwrap_or_else(|| panic!("{OLE_MEMBER_NAME} must be present in the inventory"));
    read_member_bytes(file, entry, limits)
        .expect("read_member_bytes must succeed")
        .bytes
}

/// The direct read: opening the fixture must surface the OLE object
/// part's own bytes completely unchanged (never re-encoded, truncated, or
/// substituted, and in particular never parsed as a CFB directory tree —
/// MEDIA-REQ-1's "no asset-class bytes other than fonts are parsed/
/// decoded") — the baseline half of MEDIA-REQ-2, checked before the
/// write-path half below.
#[test]
fn opening_the_fixture_surfaces_the_ole_parts_bytes_verbatim() {
    let ole_bytes = build_minimal_ole_payload();
    let fixture = build_fixture_with_ole(&ole_bytes);
    let limits = OpcLimits::default();
    let read_back = find_ole_bytes(&fixture, &limits);
    assert_eq!(
        read_back, ole_bytes,
        "the OLE object part's bytes must come back byte-for-byte identical \
         to what was embedded, whether or not anything ever renders them"
    );
}

/// The real write-path proof: reading the fixture into a
/// [`xenon_opc::container::PartInventory`] and running it through the
/// actual [`reserialize_unedited`] writer (the same function
/// `roundtrip_write.rs`'s own `unedited_roundtrip_is_byte_identical`
/// exercises for the 00_smoke corpus, none of which carry an OLE-object
/// embedding part) must still carry the OLE part's own bytes through
/// completely unchanged in the *rewritten* archive — MEDIA-REQ-2's own
/// "media/object parts round-trip byte-identically... regardless of
/// render support" claim, checked against a real write, not merely a
/// read.
#[test]
fn the_actual_opc_writer_round_trips_the_ole_parts_bytes_byte_for_byte() {
    let ole_bytes = build_minimal_ole_payload();
    let fixture = build_fixture_with_ole(&ole_bytes);
    let limits = OpcLimits::default();

    let inventory = read_inventory(&fixture, &limits).expect("read_inventory must succeed");
    assert!(
        inventory
            .members
            .iter()
            .any(|m| m.name_raw == OLE_MEMBER_NAME.as_bytes()),
        "sanity: the OLE member must actually be in the inventory before \
         the real preservation claim below means anything"
    );

    let rewritten =
        reserialize_unedited(&fixture, &inventory.members, &limits, &inventory.comment)
            .expect("reserialize_unedited must succeed on a well-formed fixture");
    let round_tripped_ole_bytes = find_ole_bytes(&rewritten, &limits);

    assert_eq!(
        round_tripped_ole_bytes, ole_bytes,
        "the OLE object part must survive a full read + rewrite cycle \
         through the real xenon-opc writer byte-for-byte -- never \
         silently dropped, truncated, or re-encoded, even though this \
         asset class is never decoded or parsed by any tier-1 code path \
         (MEDIA-REQ-1/MEDIA-REQ-2), unlike a p:pic's raw image bytes which \
         at least reach a decode *attempt* at paint time"
    );

    // Idempotence, the same property `roundtrip_write.rs`'s own
    // `reserialize_is_idempotent` pins generically, and
    // `media_class_preservation.rs`'s own EMF test pins for its own asset
    // class: rewriting the already-rewritten bytes a second time must
    // reproduce the OLE part's bytes identically again, not merely once.
    let inventory2 =
        read_inventory(&rewritten, &limits).expect("read_inventory on the rewritten bytes");
    let rewritten2 =
        reserialize_unedited(&rewritten, &inventory2.members, &limits, &inventory2.comment)
            .expect("reserialize_unedited must succeed a second time");
    let twice_round_tripped_ole_bytes = find_ole_bytes(&rewritten2, &limits);
    assert_eq!(twice_round_tripped_ole_bytes, ole_bytes);
}

/// Overwriting, not just filling an absent value: a fixture where the OLE
/// member's bytes are *not* all-zero padding but a mix that would visibly
/// corrupt if any byte-swapping, re-compression, or partial-length bug
/// touched them — this project's own standing rule that coverage must
/// catch overwriting-an-already-populated-value bugs, not just
/// presence/absence ones, applied to the byte-preservation property
/// itself (a bug that preserved only the *first* N bytes correctly, or
/// that zeroed a "reserved" region on the mistaken belief it was safe to
/// normalize, would still pass the all-realistic-header test above if
/// that test's own reserved bytes happened to already be zero — this one
/// does not give a bug that room).
#[test]
fn the_actual_opc_writer_round_trips_non_trivial_ole_bytes_including_a_full_payload_tail() {
    let mut ole_bytes = build_minimal_ole_payload();
    // Append a "payload" tail (past the 512-byte header sector) with a
    // deliberately non-repeating, non-zero byte pattern -- a bug that
    // only preserved the fixed-size header correctly, or that truncated
    // at some naive "this looks like the end of a CFB header" boundary,
    // would corrupt this tail while leaving the earlier assertions
    // (which only ever exercised `build_minimal_ole_payload`'s own exact
    // 512 bytes) green.
    let tail: Vec<u8> = (0u32..2048)
        .map(|i| (i.wrapping_mul(31) % 251) as u8)
        .collect();
    ole_bytes.extend_from_slice(&tail);

    let fixture = build_fixture_with_ole(&ole_bytes);
    let limits = OpcLimits::default();
    let inventory = read_inventory(&fixture, &limits).expect("read_inventory must succeed");
    let rewritten =
        reserialize_unedited(&fixture, &inventory.members, &limits, &inventory.comment)
            .expect("reserialize_unedited must succeed");
    let round_tripped = find_ole_bytes(&rewritten, &limits);
    assert_eq!(
        round_tripped, ole_bytes,
        "the full payload -- header sector plus a large, non-repeating \
         tail -- must round-trip byte-for-byte, not just the fixed-size \
         header a narrower fixture might accidentally get right"
    );
}
