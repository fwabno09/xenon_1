//! `compress_member` (IO-A7 write side, dep-intake-001 miniz_oxide's
//! `deflate` module): Deflate-6 compression + CRC32 for freshly re-emitted
//! part content — the dirty-part half `reserialize_unedited`'s own
//! `roundtrip_write.rs` suite doesn't exercise (that suite is entirely the
//! "nothing is dirty" raw-copy path).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_opc::writer::compress_member;

/// Independent re-implementation of the same textbook CRC-32/IEEE-802.3
/// bit-loop `compress_member`'s own (private) `crc32_ieee` uses
/// internally — verified against the same `"123456789"` -> `0xCBF43926`
/// vector before being trusted to cross-check `compress_member`'s own
/// output below (two independent implementations of a small, well-known
/// algorithm agreeing is stronger evidence than testing one of them in
/// isolation).
fn crc32_ieee_reference(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[test]
fn crc32_ieee_reference_matches_textbook_vector() {
    assert_eq!(crc32_ieee_reference(b"123456789"), 0xCBF4_3926);
}

#[test]
fn compress_member_reports_deflate_method_and_declared_size() {
    let data = br#"<a:rPr><a:solidFill><a:srgbClr val="2595DD"/></a:solidFill></a:rPr>"#;
    let member = compress_member(b"ppt/slides/slide1.xml".to_vec(), data);
    assert_eq!(member.method, 8, "method must be Deflate (8)");
    assert_eq!(member.uncompressed_size, data.len() as u64);
    assert_eq!(member.name, b"ppt/slides/slide1.xml");
}

#[test]
fn compress_member_crc32_matches_independent_reimplementation() {
    let cases: [&[u8]; 4] = [
        b"",
        b"a",
        b"123456789",
        br#"<a:rPr><a:solidFill><a:srgbClr val="2595DD"/></a:solidFill></a:rPr>"#,
    ];
    for data in cases {
        let member = compress_member(b"test/part.xml".to_vec(), data);
        assert_eq!(
            member.crc32,
            crc32_ieee_reference(data),
            "crc32 mismatch for {data:?}"
        );
    }
}

/// The actual round-trip property: what `compress_member` produces must
/// decompress (raw deflate, no zlib/gzip wrapper — the same format
/// `xenon_opc::container`'s own read-side `inflate_member` assumes) back
/// to exactly the original bytes.
#[test]
fn compress_member_output_inflates_back_to_the_original_bytes() {
    let original = br#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld/></p:sld>"#.repeat(20);
    let member = compress_member(b"ppt/slides/slide1.xml".to_vec(), &original);

    let inflated = miniz_oxide::inflate::decompress_to_vec(&member.compressed)
        .expect("compress_member output must be a valid raw deflate stream");
    assert_eq!(inflated, original);
}

#[test]
fn compress_member_of_empty_bytes_round_trips() {
    let member = compress_member(b"empty.xml".to_vec(), b"");
    assert_eq!(member.uncompressed_size, 0);
    let inflated = miniz_oxide::inflate::decompress_to_vec(&member.compressed)
        .expect("empty-input deflate stream must still be valid");
    assert!(inflated.is_empty());
}
