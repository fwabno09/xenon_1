//! opc-* container suite (SPEC-02 CI touch map) for the W2 read-path slice:
//! IO-A3 encrypted detection, the SPEC-03 EOCD scan, the IO-A5 CD walk and
//! quarantine, against the corpus/00_smoke fixtures and hand-built hostile
//! containers.
//!
//! Fixture expectations derive from the checked-in part sources under
//! tools/fixture-src/00_smoke (the bytes the builder zips verbatim) plus the
//! builder's pinned entry order: [Content_Types].xml, _rels/.rels, then
//! ordinal path sort (tools/build_smoke_fixtures.ps1, mirroring the SPEC-03
//! writer-pin table where a zip tool can).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

use xenon_opc::container::{read_inventory, ContainerError, OpcLimits, QuarantineReason};

const FIXTURES: [&str; 4] = ["ascii-text", "minimal", "one-title", "three-slides"];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn fixture_bytes(name: &str) -> Vec<u8> {
    let path = repo_root()
        .join("corpus")
        .join("00_smoke")
        .join(format!("{name}.pptx"));
    fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn walk_rel_files(root: &Path, dir: &Path, out: &mut Vec<(String, u64)>) {
    for entry in fs::read_dir(dir).expect("read fixture-src dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            walk_rel_files(root, &path, out);
        } else {
            let rel = path
                .strip_prefix(root)
                .expect("under root")
                .to_str()
                .expect("UTF-8 fixture path")
                .replace('\\', "/");
            let len = fs::metadata(&path).expect("metadata").len();
            out.push((rel, len));
        }
    }
}

/// The builder's entry order: [Content_Types].xml, _rels/.rels, then
/// ordinal sort of the remaining paths.
fn expected_members(fixture: &str) -> Vec<(String, u64)> {
    let root = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join(fixture);
    let mut files = Vec::new();
    walk_rel_files(&root, &root, &mut files);
    files.sort_by_key(|(rel, _)| {
        let key = match rel.as_str() {
            "[Content_Types].xml" => "0".to_string(),
            "_rels/.rels" => "1".to_string(),
            other => format!("2{other}"),
        };
        key.into_bytes()
    });
    files
}

#[test]
fn inventory_matches_fixture_part_sources() {
    for fixture in FIXTURES {
        let bytes = fixture_bytes(fixture);
        let inv = read_inventory(&bytes, &OpcLimits::default())
            .unwrap_or_else(|e| panic!("{fixture}: {e}"));
        let expected = expected_members(fixture);
        assert!(!expected.is_empty(), "{fixture}: no part sources found");

        let got: Vec<String> = inv
            .members
            .iter()
            .map(|m| String::from_utf8(m.name_raw.clone()).expect("fixture member names are UTF-8"))
            .collect();
        let want: Vec<String> = expected.iter().map(|(rel, _)| rel.clone()).collect();
        assert_eq!(got, want, "{fixture}: member names/order vs part sources");

        for (member, (rel, len)) in inv.members.iter().zip(&expected) {
            assert_eq!(
                member.uncompressed_size, *len,
                "{fixture}/{rel}: declared uncompressed size vs source bytes"
            );
            assert_eq!(
                member.method, 8,
                "{fixture}/{rel}: builder writes Deflate members"
            );
            assert_eq!(
                member.quarantine, None,
                "{fixture}/{rel}: clean names must not be quarantined"
            );
            assert_eq!(
                member.part_name().as_deref(),
                Some(format!("/{rel}").as_str()),
                "{fixture}/{rel}: part-name lookup form"
            );
        }
        assert!(
            inv.contains_member("[Content_Types].xml"),
            "{fixture}: content-types stream present"
        );
    }
}

#[test]
fn not_opc_on_non_zip_input() {
    for (bytes, label) in [
        (Vec::new(), "empty input"),
        (b"hello, world".to_vec(), "short text"),
        (
            vec![b'A'; 70_000],
            "70 KB of junk (bigger than the scan window)",
        ),
    ] {
        match read_inventory(&bytes, &OpcLimits::default()) {
            Err(ContainerError::NotOpc {
                scanned_tail_bytes, ..
            }) => {
                let want = usize::min(bytes.len(), 66_560);
                assert_eq!(scanned_tail_bytes, want, "{label}: scanned-bytes detail");
            }
            other => panic!("{label}: expected E_NOT_OPC, got {other:?}"),
        }
    }
}

#[test]
fn encrypted_on_cfb_envelope() {
    let mut cfb = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    cfb.extend_from_slice(&[0u8; 504]);
    assert_eq!(
        read_inventory(&cfb, &OpcLimits::default()),
        Err(ContainerError::Encrypted),
        "CFB signature must fail closed as E_ENCRYPTED, never 'not a ZIP'"
    );
}

#[test]
fn not_opc_on_truncated_tail() {
    let bytes = fixture_bytes("minimal");
    let truncated = &bytes[..bytes.len() - 30];
    assert!(
        matches!(
            read_inventory(truncated, &OpcLimits::default()),
            Err(ContainerError::NotOpc { .. })
        ),
        "download-died tail must be E_NOT_OPC"
    );
}

/// Append an EOCD comment of `comment` bytes to a comment-less archive,
/// patching the comment-length field (last two bytes of the EOCD record).
fn with_comment(mut bytes: Vec<u8>, comment: &[u8]) -> Vec<u8> {
    let n = bytes.len();
    assert_eq!(
        &bytes[n - 22..n - 18],
        b"PK\x05\x06",
        "fixture must end with a comment-less EOCD"
    );
    let len = u16::try_from(comment.len()).expect("comment fits u16");
    bytes[n - 2..].copy_from_slice(&len.to_le_bytes());
    bytes.extend_from_slice(comment);
    bytes
}

#[test]
fn eocd_found_behind_comment() {
    let plain = fixture_bytes("minimal");
    let baseline = read_inventory(&plain, &OpcLimits::default()).expect("baseline opens");
    let commented = with_comment(plain, &[b'x'; 512]);
    let inv = read_inventory(&commented, &OpcLimits::default())
        .expect("comment-tolerant EOCD scan (SPEC-03)");
    assert_eq!(inv.members.len(), baseline.members.len());
}

/// SPEC-03 "ZIP writer settings (pinned table)", archive-comment row:
/// "original comment preserved on round-trip" — the read half of that
/// contract. `PartInventory::comment` must carry the EOCD comment's bytes
/// verbatim, and a comment-less archive (the baseline fixture, matching
/// every checked-in 00_smoke `.pptx`) must capture an empty one, never
/// `None`-shaped confusion or a stray byte.
#[test]
fn read_inventory_captures_the_eocd_comment_verbatim() {
    let plain = fixture_bytes("minimal");
    let baseline = read_inventory(&plain, &OpcLimits::default()).expect("baseline opens");
    assert_eq!(
        baseline.comment,
        Vec::<u8>::new(),
        "a comment-less fixture must capture an empty comment"
    );

    let comment_bytes = b"exported by a real tool, preserved for fidelity";
    let commented = with_comment(plain, comment_bytes);
    let inv =
        read_inventory(&commented, &OpcLimits::default()).expect("comment-tolerant EOCD scan");
    assert_eq!(
        inv.comment, comment_bytes,
        "the declared-length comment field must be captured byte-for-byte"
    );
}

#[test]
fn eocd_scan_skips_fake_candidate_in_comment() {
    // A fake EOCD whose CD offset/size point far outside the file: the scan
    // must reject it on self-consistency and prefer the last VALID candidate
    // (SPEC-03 §"EOCD scan": the wild fixture with an embedded fake EOCD in
    // a comment pins the choice).
    let mut fake = Vec::new();
    fake.extend_from_slice(b"PK\x05\x06");
    fake.extend_from_slice(&[0u8; 6]); // disk fields
    fake.extend_from_slice(&9999u16.to_le_bytes()); // entries on disk
    fake.extend_from_slice(&9999u16.to_le_bytes()); // entries total
    fake.extend_from_slice(&0xFEFE_FEFEu32.to_le_bytes()); // cd size
    fake.extend_from_slice(&0xFDFD_FDFDu32.to_le_bytes()); // cd offset
    fake.extend_from_slice(&0u16.to_le_bytes()); // comment len
    let plain = fixture_bytes("minimal");
    let baseline = read_inventory(&plain, &OpcLimits::default()).expect("baseline opens");
    let commented = with_comment(plain, &fake);
    let inv = read_inventory(&commented, &OpcLimits::default())
        .expect("fake EOCD in comment must not shadow the real record");
    assert_eq!(inv.members.len(), baseline.members.len());
    // The comment capture is keyed off the REAL EOCD's position (the one
    // the self-consistency check accepted), so the genuine archive's own
    // comment is exactly the bytes trailing it -- here, the whole `fake`
    // blob, verbatim, since that is genuinely what follows the real record
    // in this hand-built file.
    assert_eq!(inv.comment, fake);
}

#[test]
fn max_parts_ceiling_pre_inflate() {
    let bytes = fixture_bytes("three-slides");
    let limits = OpcLimits {
        max_parts: 2,
        ..OpcLimits::default()
    };
    assert_eq!(
        read_inventory(&bytes, &limits),
        Err(ContainerError::Resource { limit: "max_parts" })
    );
}

/// Minimal stored-method ZIP with the given member names (empty contents):
/// enough container to exercise the CD walk and quarantine rules.
fn tiny_zip(names: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for name in names {
        let lho = u32::try_from(out.len()).expect("small archive");
        // local header
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: Stored
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0x0021u16.to_le_bytes()); // mod date 1980-01-01
        out.extend_from_slice(&0u32.to_le_bytes()); // crc32 (empty)
        out.extend_from_slice(&0u32.to_le_bytes()); // csize
        out.extend_from_slice(&0u32.to_le_bytes()); // usize
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name.as_bytes());
        // central directory row
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20u16.to_le_bytes()); // version made by
        cd.extend_from_slice(&20u16.to_le_bytes()); // version needed
        cd.extend_from_slice(&0u16.to_le_bytes()); // flags
        cd.extend_from_slice(&0u16.to_le_bytes()); // method: Stored
        cd.extend_from_slice(&0u16.to_le_bytes()); // mod time
        cd.extend_from_slice(&0x0021u16.to_le_bytes()); // mod date
        cd.extend_from_slice(&0u32.to_le_bytes()); // crc32
        cd.extend_from_slice(&0u32.to_le_bytes()); // csize
        cd.extend_from_slice(&0u32.to_le_bytes()); // usize
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes()); // extra len
        cd.extend_from_slice(&0u16.to_le_bytes()); // comment len
        cd.extend_from_slice(&0u16.to_le_bytes()); // disk start
        cd.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        cd.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        cd.extend_from_slice(&lho.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).expect("small archive");
    let cd_size = u32::try_from(cd.len()).expect("small archive");
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // cd disk
    out.extend_from_slice(&(names.len() as u16).to_le_bytes());
    out.extend_from_slice(&(names.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out
}

#[test]
fn traversal_names_are_quarantined_not_dropped() {
    let zip = tiny_zip(&[
        "ok.xml",
        "../evil",
        "a\\b",
        "/abs",
        "d/./x",
        "d//x",
        "C:/Windows/win.ini",
        "C:secret.txt",
    ]);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container itself is valid");
    let got: Vec<(Option<QuarantineReason>, Option<String>)> = inv
        .members
        .iter()
        .map(|m| (m.quarantine, m.part_name()))
        .collect();
    assert_eq!(
        got,
        vec![
            (None, Some("/ok.xml".to_string())),
            (Some(QuarantineReason::DotSegment), None),
            (Some(QuarantineReason::Backslash), None),
            (Some(QuarantineReason::AbsolutePath), None),
            (Some(QuarantineReason::DotSegment), None),
            (Some(QuarantineReason::EmptySegment), None),
            // SEC-REQ-3 "no drive/UNC forms": a leading ASCII-letter + `:`
            // is the Windows drive-letter form, whether followed by a `/`
            // (absolute-on-that-drive, "C:/Windows/win.ini") or not
            // (drive-relative, "C:secret.txt"). Neither has a backslash,
            // a leading `/`, or a dot-segment, so only a dedicated check
            // catches them (docs/Gaps.md §7 "A3 ... only three-quarters
            // guarded").
            (Some(QuarantineReason::DriveLetter), None),
            (Some(QuarantineReason::DriveLetter), None),
        ],
        "quarantine flags per SPEC-03 part-name normalization; \
         entries preserved in slot order"
    );
    assert_eq!(
        inv.members.len(),
        8,
        "quarantined entries stay in the inventory"
    );
}

#[test]
fn member_name_ceiling_is_enforced() {
    let long = "a".repeat(2000);
    let zip = tiny_zip(&[long.as_str()]);
    assert_eq!(
        read_inventory(&zip, &OpcLimits::default()),
        Err(ContainerError::Resource {
            limit: "max_member_name_len"
        }),
        "IO-A5 name ceiling (1 KiB) pre-inflate"
    );
}
