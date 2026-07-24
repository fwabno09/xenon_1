//! opc-bomb + IO-A6 suite: streaming inflate under ceilings (SPEC-03
//! "IO-A6 — streaming inflate with ceilings"; IO-A2 step 2), deflate-member
//! content verification against the checked-in 00_smoke part sources, and
//! the REL-REQ-5 deterministic mutation soak (typed error or Ok — never a
//! panic, IO-REQ-15).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use miniz_oxide::deflate::compress_to_vec;
use xenon_opc::container::{read_inventory, read_member_bytes, ContainerError, OpcLimits};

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

/// Single-member ZIP whose data is a raw deflate stream; CD knobs let the
/// suite lie about declared sizes (declared sizes are untrusted, IO-A2).
fn deflate_zip(name: &str, raw: &[u8], declared_usize: Option<u32>) -> Vec<u8> {
    let compressed = compress_to_vec(raw, 6);
    build_zip_one(name, &compressed, 8, {
        declared_usize.unwrap_or(u32::try_from(raw.len()).expect("small member"))
    })
}

fn build_zip_one(name: &str, data: &[u8], method: u16, declared_usize: u32) -> Vec<u8> {
    let csize = u32::try_from(data.len()).expect("small member");
    let mut out = Vec::new();
    out.extend_from_slice(b"PK\x03\x04");
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&method.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0x0021u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // crc32 (unchecked in this slice)
    out.extend_from_slice(&csize.to_le_bytes());
    out.extend_from_slice(&declared_usize.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(data);
    let mut cd = Vec::new();
    cd.extend_from_slice(b"PK\x01\x02");
    cd.extend_from_slice(&20u16.to_le_bytes());
    cd.extend_from_slice(&20u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&method.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0x0021u16.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(&csize.to_le_bytes());
    cd.extend_from_slice(&declared_usize.to_le_bytes());
    cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
    cd.extend_from_slice(&[0u8; 12]); // extra/comment/disk/attrs
    cd.extend_from_slice(&0u32.to_le_bytes()); // external attrs
    cd.extend_from_slice(&0u32.to_le_bytes()); // local header offset
    cd.extend_from_slice(name.as_bytes());
    let cd_offset = u32::try_from(out.len()).expect("small archive");
    let cd_size = u32::try_from(cd.len()).expect("small archive");
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[test]
fn deflate_members_match_part_sources_byte_for_byte() {
    // The B.14 ticket-1 acceptance, upgraded from names to CONTENT: every
    // member of every 00_smoke fixture inflates to exactly the bytes the
    // builder zipped from tools/fixture-src (IO-A6 happy path).
    for fixture in FIXTURES {
        let zip = fixture_bytes(fixture);
        let inv = read_inventory(&zip, &OpcLimits::default())
            .unwrap_or_else(|e| panic!("{fixture}: {e}"));
        assert!(!inv.members.is_empty());
        for member in &inv.members {
            let rel = String::from_utf8(member.name_raw.clone()).expect("fixture names are UTF-8");
            let src = repo_root()
                .join("tools")
                .join("fixture-src")
                .join("00_smoke")
                .join(fixture)
                .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
            let want = fs::read(&src).unwrap_or_else(|e| panic!("read {}: {e}", src.display()));
            let got = read_member_bytes(&zip, member, &OpcLimits::default())
                .unwrap_or_else(|e| panic!("{fixture}/{rel}: {e}"));
            assert_eq!(
                got.bytes, want,
                "{fixture}/{rel}: inflated bytes vs part source"
            );
            assert!(got.notes.is_empty(), "{fixture}/{rel}: no LH/CD notes");
        }
    }
}

#[test]
fn deflate_bomb_aborted_at_ratio_ceiling() {
    // Edge-table row "1000:1 deflate bomb part: member aborted at ratio
    // ceiling". 4 MiB of zeros deflates past 1000:1, so the DEFAULT limits
    // must abort mid-stream; the declared size is honest here, making the
    // ratio ceiling the one that fires.
    let raw = vec![0u8; 4 << 20];
    let zip = deflate_zip("bomb.bin", &raw, None);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    let entry = &inv.members[0];
    assert!(
        raw.len() as u64 > entry.compressed_size * 1000,
        "fixture must actually exceed 1000:1 (got {} -> {})",
        raw.len(),
        entry.compressed_size,
    );
    assert_eq!(
        read_member_bytes(&zip, entry, &OpcLimits::default()),
        Err(ContainerError::Resource { limit: "max_ratio" }),
        "bomb must die at the ratio ceiling, not after full inflation"
    );
}

#[test]
fn inflate_beyond_declared_size_is_resource() {
    // IO-A2 step 2: the hard counter exceeding the DECLARED size aborts the
    // member — the classic bomb lies small in the central directory.
    let raw = vec![7u8; 200_000];
    let zip = deflate_zip("liar.bin", &raw, Some(10));
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    assert_eq!(
        read_member_bytes(&zip, &inv.members[0], &OpcLimits::default()),
        Err(ContainerError::Resource {
            limit: "declared_size"
        })
    );
}

#[test]
fn inflate_max_part_bytes_ceiling() {
    let raw = vec![42u8; 100_000];
    let zip = deflate_zip("big.bin", &raw, None);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    let limits = OpcLimits {
        max_part_bytes: 1024,
        ..OpcLimits::default()
    };
    assert_eq!(
        read_member_bytes(&zip, &inv.members[0], &limits),
        Err(ContainerError::Resource {
            limit: "max_part_bytes"
        })
    );
}

#[test]
fn hostile_deflate_stream_is_malformed_member() {
    // IO-A6: "hostile stream => E_MALFORMED path" — garbage that is not a
    // deflate stream must be a typed member error, never a panic or a hang.
    let zip = build_zip_one("junk.bin", &[0xFF; 64], 8, 4096);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    assert!(matches!(
        read_member_bytes(&zip, &inv.members[0], &OpcLimits::default()),
        Err(ContainerError::MemberMalformed { .. })
    ));
}

#[test]
fn truncated_deflate_stream_is_malformed_member() {
    let raw = vec![9u8; 50_000];
    let compressed = compress_to_vec(&raw, 6);
    let cut = &compressed[..compressed.len() / 2];
    // CD tells the truth about the (truncated) csize but not usize: the
    // stream just ends early.
    let zip = build_zip_one("cut.bin", cut, 8, 50_000);
    let inv = read_inventory(&zip, &OpcLimits::default()).expect("container opens");
    assert!(matches!(
        read_member_bytes(&zip, &inv.members[0], &OpcLimits::default()),
        Err(ContainerError::MemberMalformed { .. })
    ));
}

/// xorshift64* — deterministic, dependency-free PRNG for the soak.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

#[test]
fn mutation_soak_never_panics() {
    // REL-REQ-5 / SPEC-14 deterministic soak (the sanctioned stand-in until
    // libFuzzer targets are approved): seeded single-byte mutations of a
    // real fixture; every outcome must be Ok or a typed ContainerError —
    // IO-REQ-15's "never panic on any parseable container", exercised
    // through inventory AND member reads.
    let base = fixture_bytes("minimal");
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..512 {
        let mut mutated = base.clone();
        let pos = (rng.next() as usize) % mutated.len();
        let val = (rng.next() & 0xFF) as u8;
        mutated[pos] = val;
        if let Ok(inv) = read_inventory(&mutated, &OpcLimits::default()) {
            for member in &inv.members {
                let _ = read_member_bytes(&mutated, member, &OpcLimits::default());
            }
        }
    }
}
