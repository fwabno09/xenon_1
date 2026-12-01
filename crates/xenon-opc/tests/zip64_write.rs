//! Real ZIP64 write-path coverage (spec03's "ZIP64 specifics" section):
//! `write_zip` now emits real ZIP64 records instead of returning
//! `WriteError::TooManyMembers` / `WriteError::Requires64`, per field, only
//! when the classic 16/32-bit slot actually overflows.
//!
//! Verification strategy per member-count and per-size trigger: (1) decode
//! the produced bytes with this crate's own reader (`container::read_
//! inventory`), which already parses the ZIP64 EOCD locator/record and the
//! CD entry's ZIP64 extra field (`0x0001`) on the read side — proving the
//! writer's output is a real, round-trippable ZIP64 archive, not just
//! "doesn't panic"; and (2) assert the exact signature/record bytes at
//! their spec-mandated offsets directly, so the test does not merely trust
//! the reader to agree with the writer's own conventions.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_opc::writer::{write_zip, RawMember};

const EOCD_SIG: [u8; 4] = [b'P', b'K', 0x05, 0x06];
const ZIP64_EOCD_SIG: [u8; 4] = [b'P', b'K', 0x06, 0x06];
const ZIP64_LOCATOR_SIG: [u8; 4] = [b'P', b'K', 0x06, 0x07];
const LOCAL_HEADER_SIG: [u8; 4] = [b'P', b'K', 0x03, 0x04];

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    let mut v = [0u8; 8];
    v.copy_from_slice(&b[i..i + 8]);
    u64::from_le_bytes(v)
}

fn tiny_stored_member(name: &str) -> RawMember {
    RawMember {
        name: name.as_bytes().to_vec(),
        method: 0, // Stored
        crc32: 0,
        compressed: Vec::new(),
        uncompressed_size: 0,
    }
}

/// **Member-count trigger** — the exact boundary the pre-existing
/// `WriteError::TooManyMembers` used to fire at (`members.len() >= 0xFFFF`,
/// since `0xFFFF` itself is the classic EOCD's reserved sentinel). 65,535
/// tiny members: previously a hard write failure; now a real ZIP64 archive.
#[test]
fn member_count_at_classic_ceiling_emits_real_zip64_eocd() {
    let members: Vec<RawMember> = (0..65_535u32)
        .map(|i| tiny_stored_member(&format!("m{i}")))
        .collect();

    let bytes = write_zip(&members).expect("write_zip must now succeed, not TooManyMembers");
    let n = bytes.len();

    // --- direct byte-layout assertions (don't just trust the reader) ---
    // Classic EOCD: last 22 bytes (archive comment length 0).
    let eocd = &bytes[n - 22..];
    assert_eq!(&eocd[0..4], &EOCD_SIG, "classic EOCD signature");
    assert_eq!(u16_at(eocd, 8), 0xFFFF, "EOCD entries-this-disk sentinel");
    assert_eq!(u16_at(eocd, 10), 0xFFFF, "EOCD entries-total sentinel");

    // ZIP64 locator: 20 bytes immediately before the classic EOCD.
    let loc_start = n - 22 - 20;
    let loc = &bytes[loc_start..loc_start + 20];
    assert_eq!(&loc[0..4], &ZIP64_LOCATOR_SIG, "ZIP64 locator signature");
    let zip64_eocd_offset = u64_at(loc, 8);

    // ZIP64 EOCD record: 56 bytes immediately before the locator, and its
    // offset field must point exactly at itself.
    assert_eq!(
        zip64_eocd_offset,
        (loc_start - 56) as u64,
        "locator's recorded ZIP64 EOCD offset must match its real position"
    );
    let rec = &bytes[loc_start - 56..loc_start];
    assert_eq!(&rec[0..4], &ZIP64_EOCD_SIG, "ZIP64 EOCD record signature");
    assert_eq!(
        u64_at(rec, 32),
        65_535,
        "ZIP64 EOCD entries-total (real count)"
    );

    // --- round-trip through the crate's own reader ---
    let limits = OpcLimits::default();
    let inventory =
        read_inventory(&bytes, &limits).expect("read_inventory on our own ZIP64 output");
    assert_eq!(inventory.members.len(), 65_535);
    assert_eq!(inventory.members[0].name_raw, b"m0");
    assert_eq!(inventory.members[65_534].name_raw, b"m65534");
}

/// One under the ZIP64 member-count trigger: the classic EOCD alone must
/// still describe the archive (no ZIP64 locator/record bytes anywhere),
/// pinning the boundary from the other side.
#[test]
fn member_count_just_under_ceiling_stays_classic() {
    let members: Vec<RawMember> = (0..65_534u32)
        .map(|i| tiny_stored_member(&format!("m{i}")))
        .collect();

    let bytes = write_zip(&members).expect("write_zip");
    let n = bytes.len();
    let eocd = &bytes[n - 22..];
    assert_eq!(&eocd[0..4], &EOCD_SIG);
    assert_eq!(u16_at(eocd, 10), 65_534, "real (non-sentinel) entry count");

    // No ZIP64 record/locator signature anywhere in the output.
    assert!(
        !bytes
            .windows(4)
            .any(|w| w == ZIP64_EOCD_SIG || w == ZIP64_LOCATOR_SIG),
        "classic-only archive must carry no ZIP64 signatures"
    );

    let limits = OpcLimits::default();
    let inventory = read_inventory(&bytes, &limits).expect("read_inventory");
    assert_eq!(inventory.members.len(), 65_534);
}

/// **Per-entry size trigger** — a single member whose *declared*
/// uncompressed size sits at the classic-field sentinel boundary
/// (`0xFFFF_FFFF`, i.e. `u32::MAX`), while its actual compressed bytes stay
/// a handful of bytes. `RawMember.uncompressed_size` is caller-declared
/// metadata independent of `compressed.len()` (true for real Deflate
/// members too), so this exercises the real per-field ZIP64 extra-field
/// path without needing multi-gigabyte test fixtures.
#[test]
fn oversized_declared_uncompressed_size_emits_zip64_extra_field() {
    let huge = u64::from(u32::MAX); // 4_294_967_295: the sentinel value itself
    let member = RawMember {
        name: b"big.bin".to_vec(),
        method: 0, // Stored
        crc32: 0xDEAD_BEEF,
        compressed: vec![1, 2, 3, 4],
        uncompressed_size: huge,
    };

    let bytes = write_zip(std::slice::from_ref(&member)).expect("write_zip");

    // --- direct byte-layout assertions on the local header ---
    assert_eq!(&bytes[0..4], &LOCAL_HEADER_SIG);
    assert_eq!(
        u16_at(&bytes, 4),
        45,
        "version-needed bumped to ZIP64 (4.5)"
    );
    assert_eq!(
        u32_at(&bytes, 18),
        0xFFFF_FFFF,
        "LH compressed-size sentinel"
    );
    assert_eq!(
        u32_at(&bytes, 22),
        0xFFFF_FFFF,
        "LH uncompressed-size sentinel"
    );
    let name_len = u16_at(&bytes, 26) as usize;
    assert_eq!(name_len, member.name.len());
    let extra_len = u16_at(&bytes, 28) as usize;
    assert_eq!(
        extra_len, 20,
        "LH ZIP64 extra: 4-byte header + 16 bytes (both sizes)"
    );
    let extra_start = 30 + name_len;
    let extra = &bytes[extra_start..extra_start + extra_len];
    assert_eq!(u16_at(extra, 0), 0x0001, "ZIP64 extra-field id");
    assert_eq!(u16_at(extra, 2), 16, "ZIP64 extra-field data size");
    assert_eq!(
        u64_at(extra, 4),
        huge,
        "real original size in the extra field"
    );
    assert_eq!(
        u64_at(extra, 12),
        4,
        "real compressed size in the extra field"
    );

    // --- round-trip through the crate's own reader ---
    let limits = OpcLimits::default();
    let inventory =
        read_inventory(&bytes, &limits).expect("read_inventory on our own ZIP64 output");
    assert_eq!(inventory.members.len(), 1);
    let entry = &inventory.members[0];
    assert_eq!(entry.name_raw, b"big.bin");
    assert_eq!(
        entry.uncompressed_size, huge,
        "reader must recover the real 64-bit size from the ZIP64 extra field, not the sentinel"
    );
    assert_eq!(entry.compressed_size, 4);
    assert_eq!(entry.local_header_offset, 0);

    // This single-member archive never needed a ZIP64 EOCD (member count,
    // CD size, and CD offset all stay tiny) — only the entry's own extra
    // field is ZIP64. Confirms the per-field decision, not an all-or-
    // nothing archive-level switch.
    assert!(
        !bytes
            .windows(4)
            .any(|w| w == ZIP64_EOCD_SIG || w == ZIP64_LOCATOR_SIG),
        "a single oversized member must not force a ZIP64 EOCD"
    );

    // --- the per-member byte-access path, not just the inventory walk ---
    // `read_inventory` above only resolves the CENTRAL DIRECTORY's own
    // ZIP64 extra field. `read_member_bytes` additionally consults the
    // LOCAL HEADER, whose ZIP64 extra this same writer emits (both size
    // fields, per APPNOTE 4.5.3 — asserted on the raw bytes above). A real
    // writer round-trip must resolve that LH extra to the true values and
    // find them agreeing with the CD, earning no `LhCdSizeMismatch` note —
    // proving the reader's LH-side ZIP64 resolution actually engages on
    // this crate's own real ZIP64 output, not only on hand-built fixtures.
    let got = read_member_bytes(&bytes, entry, &limits)
        .expect("this crate's own ZIP64 output must read back");
    assert_eq!(got.bytes, member.compressed);
    assert!(
        got.notes.is_empty(),
        "the writer's own LH and CD ZIP64 extras genuinely agree; the reader's real \
         resolution must not manufacture a mismatch note: {:?}",
        got.notes
    );
}

/// A value one below the sentinel must NOT trigger ZIP64 — the boundary
/// from the other side, at member-field granularity.
#[test]
fn declared_uncompressed_size_just_under_sentinel_stays_classic() {
    let member = RawMember {
        name: b"ok.bin".to_vec(),
        method: 0,
        crc32: 0,
        compressed: vec![9, 9],
        uncompressed_size: u64::from(u32::MAX) - 1,
    };
    let bytes = write_zip(std::slice::from_ref(&member)).expect("write_zip");
    assert_eq!(u16_at(&bytes, 28), 0, "no LH extra field emitted");
    assert_eq!(
        u16_at(&bytes, 4),
        10,
        "version-needed stays the classic Stored value (10)"
    );
}
