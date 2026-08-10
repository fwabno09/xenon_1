//! SPEC-17 MEDIA-REQ-2 ("Preservation-vs-render separation... media/
//! object parts round-trip byte-identically under the zero-silent-loss
//! gate regardless of render support") for the "Video" asset class this
//! run adds explicit placeholder-rendering for (see `crates/xenon-raster/
//! src/placeholder.rs`'s own `video_placeholder` and its doc comment for
//! the render-side half of this same policy) — a genuinely *different*
//! asset class than `media_class_preservation.rs`'s own EMF/WMF metafile
//! fixture and `media_ole_class_preservation.rs`'s own OLE fixture (this
//! crate's own siblings): a video stream part is never even a candidate
//! for any decode dispatch at all (unlike a `p:pic`'s poster-frame blip,
//! which *is* real, decodable image bytes this engine now deliberately
//! declines to paint once the picture is classified video — SPEC-17's own
//! "never the posterFrame pixels -- that would require decode" wording).
//! `unedited_roundtrip_is_byte_identical` (`roundtrip_write.rs`, this same
//! crate) already proves the underlying byte-preservation property
//! generically, for whichever bytes the 00_smoke fixtures happen to
//! carry — none of them contain a video media part, so that existing
//! coverage has never actually exercised this asset class either. This
//! file closes that gap with its own fixture, real enough to open/re-
//! serialize through the actual `xenon-opc` read + write path (not merely
//! "these bytes are equal," which would prove nothing about the
//! pipeline) — the identical structure and rationale both sibling files
//! already establish, reused here rather than reinvented.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_opc::writer::reserialize_unedited;

/// Minimal stored-only (uncompressed) ZIP writer — the same helper this
/// workspace's own `xenon_core::image` test module and both sibling
/// `media_class_preservation.rs`/`media_ole_class_preservation.rs` files
/// carry their own copy of (see any of their own doc comments for why:
/// separate compilation units, no shared `tests/common` module across
/// integration-test crates).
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

/// A real ISO/IEC 14496-12 (MP4) `ftyp` box header — box size (u32be,
/// equal to this box's own total length) + `ftyp` (box type) + `isom`
/// (major brand) + a u32be minor version + one compatible-brand entry —
/// the fixed, well-known prefix every real `.mp4` file begins with,
/// byte-for-byte, not an invented placeholder pattern (this crate never
/// parses past the raw member bytes regardless — same "package-shaped,
/// not spec-complete" posture both sibling files' own minimal-payload
/// builders already state for their own asset classes).
fn build_minimal_mp4_prefix() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&20u32.to_be_bytes()); // box size (this box's own length)
    out.extend_from_slice(b"ftyp"); // box type
    out.extend_from_slice(b"isom"); // major brand
    out.extend_from_slice(&512u32.to_be_bytes()); // minor version
    out.extend_from_slice(b"isom"); // compatible brand
    assert_eq!(out.len(), 20, "sanity: a real ftyp box header is 20 bytes");
    out
}

const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="mp4" ContentType="video/mp4"/>
</Types>"#;

const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

const SLIDE_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/video" Target="../media/media1.mp4"/>
</Relationships>"#;

const VIDEO_MEMBER_NAME: &str = "ppt/media/media1.mp4";

/// A package-shaped (not spec-complete — this file's own job is the OPC
/// read/write layer, which never looks past `[Content_Types].xml`/rels/
/// member bytes) fixture carrying one real video stream part.
fn build_fixture_with_video(video_bytes: &[u8]) -> Vec<u8> {
    let members: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", b"<x/>"),
        ("ppt/slides/slide1.xml", b"<x/>"),
        ("ppt/slides/_rels/slide1.xml.rels", SLIDE_RELS),
        (VIDEO_MEMBER_NAME, video_bytes),
    ];
    build_zip(&members)
}

fn find_video_bytes(file: &[u8], limits: &OpcLimits) -> Vec<u8> {
    let inventory = read_inventory(file, limits).expect("read_inventory must succeed");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw == VIDEO_MEMBER_NAME.as_bytes())
        .unwrap_or_else(|| panic!("{VIDEO_MEMBER_NAME} must be present in the inventory"));
    read_member_bytes(file, entry, limits)
        .expect("read_member_bytes must succeed")
        .bytes
}

/// The direct read: opening the fixture must surface the video part's own
/// bytes completely unchanged (never re-encoded, truncated, or
/// substituted, and in particular never parsed as an MP4 box tree —
/// MEDIA-REQ-1's "no asset-class bytes other than fonts are parsed/
/// decoded") — the baseline half of MEDIA-REQ-2, checked before the
/// write-path half below.
#[test]
fn opening_the_fixture_surfaces_the_video_parts_bytes_verbatim() {
    let video_bytes = build_minimal_mp4_prefix();
    let fixture = build_fixture_with_video(&video_bytes);
    let limits = OpcLimits::default();
    let read_back = find_video_bytes(&fixture, &limits);
    assert_eq!(
        read_back, video_bytes,
        "the video stream part's bytes must come back byte-for-byte \
         identical to what was embedded, whether or not anything ever \
         renders them"
    );
}

/// The real write-path proof: reading the fixture into a
/// [`xenon_opc::container::PartInventory`] and running it through the
/// actual [`reserialize_unedited`] writer (the same function
/// `roundtrip_write.rs`'s own `unedited_roundtrip_is_byte_identical`
/// exercises for the 00_smoke corpus, none of which carry a video media
/// part) must still carry the video part's own bytes through completely
/// unchanged in the *rewritten* archive — MEDIA-REQ-2's own "media/object
/// parts round-trip byte-identically... regardless of render support"
/// claim, checked against a real write, not merely a read.
#[test]
fn the_actual_opc_writer_round_trips_the_video_parts_bytes_byte_for_byte() {
    let video_bytes = build_minimal_mp4_prefix();
    let fixture = build_fixture_with_video(&video_bytes);
    let limits = OpcLimits::default();

    let inventory = read_inventory(&fixture, &limits).expect("read_inventory must succeed");
    assert!(
        inventory
            .members
            .iter()
            .any(|m| m.name_raw == VIDEO_MEMBER_NAME.as_bytes()),
        "sanity: the video member must actually be in the inventory before \
         the real preservation claim below means anything"
    );

    let rewritten = reserialize_unedited(&fixture, &inventory.members, &limits)
        .expect("reserialize_unedited must succeed on a well-formed fixture");
    let round_tripped_video_bytes = find_video_bytes(&rewritten, &limits);

    assert_eq!(
        round_tripped_video_bytes, video_bytes,
        "the video stream part must survive a full read + rewrite cycle \
         through the real xenon-opc writer byte-for-byte -- never \
         silently dropped, truncated, or re-encoded, even though this \
         asset class is never decoded or parsed by any tier-1 code path \
         (MEDIA-REQ-1/MEDIA-REQ-2), unlike a p:pic's own poster-frame blip \
         which at least reaches a decode *attempt* at paint time when not \
         classified video"
    );

    // Idempotence, the same property `roundtrip_write.rs`'s own
    // `reserialize_is_idempotent` pins generically, and both sibling
    // files' own EMF/OLE tests pin for their own asset classes: rewriting
    // the already-rewritten bytes a second time must reproduce the video
    // part's bytes identically again, not merely once.
    let inventory2 =
        read_inventory(&rewritten, &limits).expect("read_inventory on the rewritten bytes");
    let rewritten2 = reserialize_unedited(&rewritten, &inventory2.members, &limits)
        .expect("reserialize_unedited must succeed a second time");
    let twice_round_tripped_video_bytes = find_video_bytes(&rewritten2, &limits);
    assert_eq!(twice_round_tripped_video_bytes, video_bytes);
}

/// Overwriting, not just filling an absent value: a fixture where the
/// video member's bytes are *not* just the fixed 24-byte `ftyp` header
/// but a mix that would visibly corrupt if any byte-swapping, re-
/// compression, or partial-length bug touched them — this project's own
/// standing rule that coverage must catch overwriting-an-already-
/// populated-value bugs, not just presence/absence ones, applied to the
/// byte-preservation property itself (a bug that preserved only the
/// fixed-size header correctly, or that truncated at some naive "this
/// looks like the end of a real header" boundary, would still pass the
/// header-only test above).
#[test]
fn the_actual_opc_writer_round_trips_a_full_video_payload_including_a_large_non_repeating_tail() {
    let mut video_bytes = build_minimal_mp4_prefix();
    let tail: Vec<u8> = (0u32..4096)
        .map(|i| (i.wrapping_mul(37) % 251) as u8)
        .collect();
    video_bytes.extend_from_slice(&tail);

    let fixture = build_fixture_with_video(&video_bytes);
    let limits = OpcLimits::default();
    let inventory = read_inventory(&fixture, &limits).expect("read_inventory must succeed");
    let rewritten = reserialize_unedited(&fixture, &inventory.members, &limits)
        .expect("reserialize_unedited must succeed");
    let round_tripped = find_video_bytes(&rewritten, &limits);
    assert_eq!(
        round_tripped, video_bytes,
        "the full payload -- ftyp header plus a large, non-repeating tail \
         -- must round-trip byte-for-byte, not just the fixed-size header \
         a narrower fixture might accidentally get right"
    );
}
