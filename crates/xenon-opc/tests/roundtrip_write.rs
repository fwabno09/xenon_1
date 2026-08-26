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
use xenon_opc::writer::reserialize_unedited;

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
        let pass2 =
            reserialize_unedited(&pass1, &inventory2.members, &limits, &inventory2.comment)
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
        let rewritten =
            reserialize_unedited(&original, &before.members, &limits, &before.comment)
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
