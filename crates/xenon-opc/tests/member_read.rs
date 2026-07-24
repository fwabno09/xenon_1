//! opc-* member-access suite (W2 continuation): local-header consultation
//! (SPEC-03 "ZIP local-header vs central-directory discrepancies"),
//! stored-member byte access (method 0 needs no inflate), and the
//! pre-inflate rows of the SPEC-03 edge table (IO-A2 step 1 declared-sum
//! gate; LH-name smuggling risk note).
//!
//! Everything here runs before any inflate exists: hostile containers are
//! built in-code (deterministic byte assembly, same pattern as
//! container_read.rs's tiny_zip).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_opc::container::{
    read_inventory, read_member_bytes, ContainerError, ContainerNote, OpcLimits,
};

/// One member for the hostile-container builder. Defaults describe an
/// honest stored member; every field the suite lies about is a knob.
struct M {
    name: &'static str,
    data: &'static [u8],
    /// Local-header name override (CD keeps `name`) — the smuggling knob.
    lh_name: Option<&'static [u8]>,
    /// Local-header (csize, usize) override; `None` mirrors the CD.
    lh_sizes: Option<(u32, u32)>,
    /// CD uncompressed-size override; `None` = data.len().
    cd_usize: Option<u32>,
    /// General-purpose flags in the local header (bit 3 = data descriptor).
    lh_flags: u16,
    /// Compression method (both LH and CD); 0 = Stored.
    method: u16,
}

impl Default for M {
    fn default() -> Self {
        M {
            name: "part.xml",
            data: b"",
            lh_name: None,
            lh_sizes: None,
            cd_usize: None,
            lh_flags: 0,
            method: 0,
        }
    }
}

/// Deterministic single-disk ZIP: local headers + data, central directory,
/// EOCD. No data descriptors are ever written (bit 3 only flips the flag
/// bits so the reader's tolerance can be tested).
fn build_zip(members: &[M]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for m in members {
        let lho = u32::try_from(out.len()).expect("small archive");
        let lh_name: &[u8] = m.lh_name.unwrap_or(m.name.as_bytes());
        let csize = u32::try_from(m.data.len()).expect("small member");
        let usize_cd = m.cd_usize.unwrap_or(csize);
        let (lh_csize, lh_usize) = m.lh_sizes.unwrap_or((csize, usize_cd));
        // local header
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&m.lh_flags.to_le_bytes());
        out.extend_from_slice(&m.method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0x0021u16.to_le_bytes()); // mod date 1980-01-01
        out.extend_from_slice(&0u32.to_le_bytes()); // crc32 (unchecked here)
        out.extend_from_slice(&lh_csize.to_le_bytes());
        out.extend_from_slice(&lh_usize.to_le_bytes());
        out.extend_from_slice(&(lh_name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(lh_name);
        out.extend_from_slice(m.data);
        // central-directory row (authoritative: name, sizes, offset)
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20u16.to_le_bytes()); // version made by
        cd.extend_from_slice(&20u16.to_le_bytes()); // version needed
        cd.extend_from_slice(&m.lh_flags.to_le_bytes());
        cd.extend_from_slice(&m.method.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes()); // mod time
        cd.extend_from_slice(&0x0021u16.to_le_bytes()); // mod date
        cd.extend_from_slice(&0u32.to_le_bytes()); // crc32
        cd.extend_from_slice(&csize.to_le_bytes());
        cd.extend_from_slice(&usize_cd.to_le_bytes());
        cd.extend_from_slice(&(m.name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes()); // extra len
        cd.extend_from_slice(&0u16.to_le_bytes()); // comment len
        cd.extend_from_slice(&0u16.to_le_bytes()); // disk start
        cd.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        cd.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        cd.extend_from_slice(&lho.to_le_bytes());
        cd.extend_from_slice(m.name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).expect("small archive");
    let cd_size = u32::try_from(cd.len()).expect("small archive");
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // cd disk
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out
}

#[test]
fn stored_member_bytes_round_trip() {
    let zip = build_zip(&[
        M {
            name: "a.xml",
            data: b"<a/>",
            ..M::default()
        },
        M {
            name: "b/c.bin",
            data: b"\x00\x01\x02\xff",
            ..M::default()
        },
    ]);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    for (i, want) in [&b"<a/>"[..], &b"\x00\x01\x02\xff"[..]].iter().enumerate() {
        let got = read_member_bytes(&zip, &inv.members[i], &OpcLimits::default())
            .unwrap_or_else(|e| panic!("member {i}: {e}"));
        assert_eq!(got.bytes, *want, "member {i}: stored bytes verbatim");
        assert!(got.notes.is_empty(), "member {i}: honest LH earns no notes");
    }
}

#[test]
fn lh_name_mismatch_follows_cd_and_notes_risk() {
    // SPEC-03 §"ZIP local-header vs central-directory discrepancies":
    // mismatched names follow CD with a diagnostic (a known smuggling
    // pattern — the note lands in risk_notes).
    let zip = build_zip(&[M {
        name: "good.xml",
        data: b"payload",
        lh_name: Some(b"evil.xml"),
        ..M::default()
    }]);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    assert_eq!(
        inv.members[0].name_raw, b"good.xml",
        "CD name authoritative"
    );
    let got = read_member_bytes(&zip, &inv.members[0], &OpcLimits::default())
        .expect("mismatch is tolerated, not fatal");
    assert_eq!(got.bytes, b"payload");
    assert_eq!(
        got.notes,
        vec![ContainerNote::LhCdNameMismatch {
            lh_name: b"evil.xml".to_vec(),
        }],
        "smuggling pattern must land in risk notes"
    );
}

#[test]
fn lh_size_mismatch_is_noted_not_fatal() {
    // Mismatched sizes between LH and CD are tolerated during read (the
    // inflate ceilings are the real guard) but recorded as a container note.
    let zip = build_zip(&[M {
        name: "p.xml",
        data: b"eight by",
        lh_sizes: Some((7, 9)),
        ..M::default()
    }]);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    let got = read_member_bytes(&zip, &inv.members[0], &OpcLimits::default())
        .expect("size mismatch tolerated per SPEC-03");
    assert_eq!(got.bytes, b"eight by", "CD sizes govern the read");
    assert_eq!(
        got.notes,
        vec![ContainerNote::LhCdSizeMismatch {
            lh_compressed: 7,
            lh_uncompressed: 9,
        }]
    );
}

#[test]
fn data_descriptor_zero_lh_sizes_earn_no_note() {
    // Data descriptors honored when the LH flags them: bit 3 set + zero LH
    // sizes is the format's own convention, not a discrepancy.
    let zip = build_zip(&[M {
        name: "p.xml",
        data: b"content",
        lh_sizes: Some((0, 0)),
        lh_flags: 1 << 3,
        ..M::default()
    }]);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    let got = read_member_bytes(&zip, &inv.members[0], &OpcLimits::default())
        .expect("descriptor-flagged member reads via CD sizes");
    assert_eq!(got.bytes, b"content");
    assert!(got.notes.is_empty(), "bit-3 zero sizes are not a mismatch");
}

#[test]
fn bad_local_header_signature_is_malformed_member() {
    let mut zip = build_zip(&[M {
        name: "p.xml",
        data: b"content",
        ..M::default()
    }]);
    // Corrupt the LH signature in place (offset 0 is the first member's LH).
    zip[0..4].copy_from_slice(b"XXXX");
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("CD itself still valid");
    assert!(
        matches!(
            read_member_bytes(&zip, &inv.members[0], &OpcLimits::default()),
            Err(ContainerError::MemberMalformed { .. })
        ),
        "bad LH signature is the member's problem (recoverable class), \
         never a panic or a silent read"
    );
}

#[test]
fn member_data_overrunning_file_is_malformed_member() {
    let zip = build_zip(&[M {
        name: "p.xml",
        data: b"content",
        ..M::default()
    }]);
    // Slice the file so the member's data range runs off the end while the
    // CD/EOCD stay intact: rebuild with a CD whose csize lies bigger.
    let mut inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    inv.members[0].compressed_size = 4096; // CD lied; file is tiny
    assert!(
        matches!(
            read_member_bytes(&zip, &inv.members[0], &OpcLimits::default()),
            Err(ContainerError::MemberMalformed { .. })
        ),
        "data range outside the file must fail closed"
    );
}

#[test]
fn declared_sum_bomb_rejected_pre_inflate() {
    // Edge-table row "ZIP64 archive, 5 GB deck": opens if ceilings permit;
    // else E_RESOURCE *pre-inflate* (IO-A2 step 1 — sum of declared
    // uncompressed sizes). Three members declaring 2 GiB each: 6 GiB
    // declared > the 4 GiB default, with only a handful of real bytes.
    let two_gib = 0x8000_0000u32;
    let m = |name| M {
        name,
        data: b"tiny",
        cd_usize: Some(two_gib),
        ..M::default()
    };
    let zip = build_zip(&[m("a.bin"), m("b.bin"), m("c.bin")]);
    assert_eq!(
        read_inventory(&zip, &OpcLimits::default()),
        Err(ContainerError::Resource {
            limit: "max_total_inflated"
        }),
        "declared-sum bomb must die before any member is touched"
    );
}

#[test]
fn declared_sum_under_ceiling_still_opens() {
    let zip = build_zip(&[M {
        name: "a.bin",
        data: b"tiny",
        cd_usize: Some(0x4000_0000), // 1 GiB declared, under the 4 GiB gate
        ..M::default()
    }]);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("under-ceiling deck opens");
    assert_eq!(inv.members.len(), 1);
}

#[test]
fn stored_member_beyond_declared_size_is_resource() {
    // IO-A2 step 2: the counter exceeding declared size aborts the member —
    // declared sizes are untrusted in both directions, stored included.
    let zip = build_zip(&[M {
        name: "p.bin",
        data: b"ten bytes!",
        cd_usize: Some(2),
        ..M::default()
    }]);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    assert_eq!(
        read_member_bytes(&zip, &inv.members[0], &OpcLimits::default()),
        Err(ContainerError::Resource {
            limit: "declared_size"
        })
    );
}

#[test]
fn stored_member_max_part_bytes_ceiling() {
    let zip = build_zip(&[M {
        name: "p.bin",
        data: b"ten bytes!",
        ..M::default()
    }]);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    let limits = OpcLimits {
        max_part_bytes: 4,
        ..OpcLimits::default()
    };
    assert_eq!(
        read_member_bytes(&zip, &inv.members[0], &limits),
        Err(ContainerError::Resource {
            limit: "max_part_bytes"
        }),
        "IO-A6 per-part hard ceiling applies to stored members too"
    );
}

#[test]
fn quarantined_member_bytes_stay_readable() {
    // SPEC-03 edge table: "../evil" is quarantined (never a filesystem path,
    // no part name) but its BYTES are preserved for round-trip — byte access
    // by entry must still work.
    let zip = build_zip(&[M {
        name: "../evil",
        data: b"kept verbatim",
        ..M::default()
    }]);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    assert!(inv.members[0].quarantine.is_some(), "traversal quarantined");
    assert_eq!(inv.members[0].part_name(), None, "no part-name lookup form");
    let got = read_member_bytes(&zip, &inv.members[0], &OpcLimits::default())
        .expect("round-trip preservation needs the bytes");
    assert_eq!(got.bytes, b"kept verbatim");
}
