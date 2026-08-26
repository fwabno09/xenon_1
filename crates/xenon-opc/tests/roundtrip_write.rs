//! opc-* round-trip suite (PROGRESS Next item 1): the IO-A7 writer skeleton
//! against untouched 00_smoke packages — open, re-serialize with zero
//! edits (every member takes the `Emit::Raw` arm — SPEC-03's IO-A7
//! pseudocode), compare against the original fixture bytes.
//!
//! Property actually proven here: **byte-for-byte identity** against the
//! checked-in corpus files, not merely semantic equivalence or idempotence.
//! This holds because `tools/build_smoke_fixtures.ps1` already produces
//! archives matching SPEC-03's "ZIP writer settings (pinned table)" exactly
//! (verified by hand against all four fixtures before writing this suite:
//! version-made-by/needed 20, flags 0, method 8 Deflate throughout, 1980-
//! 01-01 00:00 timestamps, zero-length extra fields, zero-length comments,
//! single disk, no gaps between members) — so reassembling the same bytes
//! under the same pins reproduces the originals exactly. This is a property
//! of these specific fixtures, not a general guarantee: a fixture built by
//! a different tool with different timestamps/extras/version fields would
//! only get semantic-equivalence + idempotence from this writer, since the
//! writer always normalizes those fields per the pinned table (it does not
//! preserve arbitrary original header quirks on the raw-copy path — only
//! the compressed payload bytes and compression method are copied
//! verbatim).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_opc::container::{read_inventory, OpcLimits};
use xenon_opc::writer::{reserialize_unedited, write_zip_with_comment, RawMember, WriteError};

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

/// Append an EOCD comment to a comment-less archive, patching the
/// comment-length field (last two bytes of the EOCD record) to match —
/// this file's own copy of `container_read.rs`'s identically-named helper
/// (separate compilation units, no shared `tests/common` module, this
/// crate's established convention per `media_ole_class_preservation.rs`'s
/// own doc comment).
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

/// The headline pin: open -> reserialize with no edits -> byte-identical to
/// the original file, for every 00_smoke fixture.
#[test]
fn unedited_roundtrip_is_byte_identical() {
    let limits = OpcLimits::default();
    for name in FIXTURES {
        let original = fixture_bytes(name);
        let inventory = read_inventory(&original, &limits)
            .unwrap_or_else(|e| panic!("{name}: read_inventory: {e}"));
        let rewritten =
            reserialize_unedited(&original, &inventory.members, &limits, &inventory.comment)
                .unwrap_or_else(|e| panic!("{name}: reserialize_unedited: {e}"));
        assert_eq!(
            rewritten,
            original,
            "{name}: unedited round-trip is not byte-identical (len {} vs {})",
            rewritten.len(),
            original.len()
        );
    }
}

/// Idempotence, checked independently of the byte-identity property above:
/// re-serializing the *rewritten* bytes a second time must reproduce the
/// same bytes again. (Trivial once byte-identity holds against the
/// original, since round two then starts from bytes equal to round one's
/// input — but pinned explicitly since it's the property the honesty rule
/// requires when literal byte-identity is *not* achievable, and it must
/// hold here too.)
#[test]
fn reserialize_is_idempotent() {
    let limits = OpcLimits::default();
    for name in FIXTURES {
        let original = fixture_bytes(name);
        let inventory1 = read_inventory(&original, &limits)
            .unwrap_or_else(|e| panic!("{name}: read_inventory (pass 1): {e}"));
        let pass1 =
            reserialize_unedited(&original, &inventory1.members, &limits, &inventory1.comment)
                .unwrap_or_else(|e| panic!("{name}: reserialize (pass 1): {e}"));

        let inventory2 = read_inventory(&pass1, &limits)
            .unwrap_or_else(|e| panic!("{name}: read_inventory (pass 2): {e}"));
        let pass2 = reserialize_unedited(&pass1, &inventory2.members, &limits, &inventory2.comment)
            .unwrap_or_else(|e| panic!("{name}: reserialize (pass 2): {e}"));

        assert_eq!(pass2, pass1, "{name}: second round-trip is not idempotent");
    }
}

/// Member order, names, methods, and CRCs are preserved exactly (IO-REQ-9 /
/// IO-INV-5) — checked at the structural level independent of the raw byte
/// comparison above, so a future change to member content still has this
/// invariant pinned.
#[test]
fn member_identity_preserved_in_order() {
    let limits = OpcLimits::default();
    for name in FIXTURES {
        let original = fixture_bytes(name);
        let before = read_inventory(&original, &limits).expect("read_inventory before");
        let rewritten = reserialize_unedited(&original, &before.members, &limits, &before.comment)
            .expect("reserialize");
        let after = read_inventory(&rewritten, &limits).expect("read_inventory after");

        assert_eq!(
            before.members.len(),
            after.members.len(),
            "{name}: member count changed"
        );
        for (b, a) in before.members.iter().zip(after.members.iter()) {
            assert_eq!(
                b.name_raw, a.name_raw,
                "{name}: member name reordered/changed"
            );
            assert_eq!(b.method, a.method, "{name}: member method changed");
            assert_eq!(b.crc32, a.crc32, "{name}: member crc changed");
            assert_eq!(
                b.uncompressed_size, a.uncompressed_size,
                "{name}: member declared size changed"
            );
        }
    }
}

/// SPEC-03 "ZIP writer settings (pinned table)", archive-comment row:
/// "none; original comment preserved on round-trip". A real fixture with a
/// non-empty EOCD comment stapled on must come back byte-identical,
/// comment included — not just the members, which the tests above already
/// cover for the comment-less fixtures as checked in.
#[test]
fn archive_comment_survives_unedited_roundtrip() {
    let limits = OpcLimits::default();
    let original = with_comment(
        fixture_bytes("minimal"),
        b"built by a real PowerPoint export",
    );

    let inventory = read_inventory(&original, &limits).expect("read_inventory");
    assert_eq!(
        inventory.comment, b"built by a real PowerPoint export",
        "read_inventory must capture the EOCD comment verbatim"
    );

    let rewritten =
        reserialize_unedited(&original, &inventory.members, &limits, &inventory.comment)
            .expect("reserialize_unedited");
    assert_eq!(
        rewritten, original,
        "the commented archive must round-trip byte-identically, comment included"
    );
}

/// The same property survives a second pass (idempotence with a comment
/// present, not just the comment-less fixtures `reserialize_is_idempotent`
/// already covers).
#[test]
fn archive_comment_survives_two_roundtrips() {
    let limits = OpcLimits::default();
    let original = with_comment(fixture_bytes("three-slides"), &[b'c'; 300]);

    let inventory1 = read_inventory(&original, &limits).expect("read_inventory (pass 1)");
    let pass1 = reserialize_unedited(&original, &inventory1.members, &limits, &inventory1.comment)
        .expect("reserialize (pass 1)");
    assert_eq!(pass1, original, "pass 1 must be byte-identical");

    let inventory2 = read_inventory(&pass1, &limits).expect("read_inventory (pass 2)");
    assert_eq!(inventory2.comment, inventory1.comment);
    let pass2 = reserialize_unedited(&pass1, &inventory2.members, &limits, &inventory2.comment)
        .expect("reserialize (pass 2)");
    assert_eq!(pass2, pass1, "pass 2 must still be byte-identical");
}

/// An archive with no EOCD comment (every checked-in 00_smoke fixture, as
/// this file's own module doc records) captures an empty comment and
/// round-trips one, matching `write_zip`'s own "none" default exactly —
/// not a special case, just the empty end of the same code path.
#[test]
fn absent_comment_round_trips_as_empty() {
    let limits = OpcLimits::default();
    for name in FIXTURES {
        let original = fixture_bytes(name);
        let inventory = read_inventory(&original, &limits).expect("read_inventory");
        assert_eq!(
            inventory.comment,
            Vec::<u8>::new(),
            "{name}: checked-in fixtures carry no archive comment"
        );
    }
}

/// [`write_zip_with_comment`]'s own bounds check: a comment past the
/// classic EOCD comment-length field's 16-bit range is refused with a
/// typed error, never truncated silently or allowed to corrupt the record
/// that follows it.
#[test]
fn comment_over_u16_max_is_rejected() {
    let member = RawMember {
        name: b"x.xml".to_vec(),
        method: 0,
        crc32: 0,
        compressed: Vec::new(),
        uncompressed_size: 0,
    };
    let oversized_comment = vec![b'z'; usize::from(u16::MAX) + 1];
    let err = write_zip_with_comment(std::slice::from_ref(&member), &oversized_comment)
        .expect_err("a comment past u16::MAX must be refused, not truncated");
    assert_eq!(
        err,
        WriteError::CommentTooLong {
            len: usize::from(u16::MAX) + 1
        }
    );
}
