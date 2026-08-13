//! IO-A7 writer skeleton (SPEC-03 "ZIP writer settings (pinned table)").
//!
//! This is the round-trip skeleton, not the full model-level writer: it
//! assembles a ZIP/OPC container from already-decided member bytes (name,
//! method, CRC, compressed payload, declared uncompressed size) under the
//! pinned settings —
//!
//!   - timestamps: 1980-01-01 00:00 DOS epoch, every member (no fidelity
//!     claim; determinism, per the pinned table's rationale);
//!   - general-purpose flags: data-descriptor bit always off (single-pass
//!     in-memory assembly always knows sizes up front) plus the UTF-8 name
//!     bit iff the name has non-ASCII bytes (IO-REQ-24 amended v1.7);
//!   - version-needed: the minimum for the method used (10 Stored, 20
//!     Deflate); version-made-by fixed at 20 (host 0 = MS-DOS/FAT, spec
//!     version 2.0) to match;
//!   - extra fields: none emitted;
//!   - member order: exactly the order given (IO-REQ-9 / IO-INV-5 —
//!     original slots, then any new parts in document order; this module
//!     does not reorder);
//!   - archive comment: none.
//!
//! `write_zip` is method-agnostic: callers decide per member whether the
//! bytes are an untouched raw copy (`IO-REQ-6`/`IO-REQ-7` clean-part rule —
//! `reserialize_unedited` below is that path end to end) or freshly
//! Deflate-6-compressed rewritten/new content (App K B.5 write side — not
//! wired up yet; that needs the model-level dirty tracking and
//! `emit_children`, both out of scope for this skeleton). ZIP64 output is
//! NOT implemented: sizes/offsets must fit u32, which the 00_smoke corpus
//! satisfies; a real 4-GiB+ deck would need a follow-up ticket.

use crate::container::{read_member_raw_bytes, ContainerError, MemberEntry, OpcLimits};

/// One member ready to write: bytes and method already decided by the
/// caller (raw copy or fresh compression — this module doesn't care which).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMember {
    /// ZIP member name bytes exactly as they should be stored (no leading
    /// `/`; that's the OPC part-name lookup form, not the archive form).
    pub name: Vec<u8>,
    /// Compression method (0 Stored, 8 Deflate — the only two this
    /// skeleton emits; anything else is a caller bug, not a runtime error
    /// path, since only this crate constructs `RawMember` today).
    pub method: u16,
    pub crc32: u32,
    /// The member's on-disk payload: for Stored, the literal bytes; for
    /// Deflate, an already-compressed stream. Never touched further.
    pub compressed: Vec<u8>,
    pub uncompressed_size: u64,
}

/// Writer-side failures. Distinct from `ContainerError` (the read side)
/// because these are format-limit / caller-input problems, not container
/// parse failures — `Read` wraps a raw-bytes read failure when using
/// `reserialize_unedited`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    Read(ContainerError),
    /// More members than a non-ZIP64 EOCD can record (`entries_total` is a
    /// u16 field; 0xFFFF itself is the ZIP64 sentinel).
    TooManyMembers,
    NameTooLong {
        len: usize,
    },
    /// A size or offset does not fit the u32 fields this skeleton emits;
    /// ZIP64 output is not implemented.
    Requires64 {
        detail: &'static str,
    },
    /// [`reserialize_unedited_cancellable`]'s `poll` callback returned
    /// `false`. Carries no epoch numbers — see that function's own doc
    /// comment for why this crate cannot know them and how a caller
    /// recovers the real structured record instead of this generic marker.
    Cancelled,
}

impl From<ContainerError> for WriteError {
    fn from(e: ContainerError) -> Self {
        WriteError::Read(e)
    }
}

impl core::fmt::Display for WriteError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            WriteError::Read(e) => write!(f, "{e}"),
            WriteError::TooManyMembers => write!(f, "too many members for non-ZIP64 EOCD"),
            WriteError::NameTooLong { len } => write!(f, "member name too long ({len} bytes)"),
            WriteError::Requires64 { detail } => {
                write!(f, "ZIP64 required but not supported: {detail}")
            }
            WriteError::Cancelled => write!(f, "cancelled: poll callback returned false"),
        }
    }
}

impl std::error::Error for WriteError {}

const LOCAL_HEADER_SIG: [u8; 4] = [b'P', b'K', 0x03, 0x04];
const CD_ENTRY_SIG: [u8; 4] = [b'P', b'K', 0x01, 0x02];
const EOCD_SIG: [u8; 4] = [b'P', b'K', 0x05, 0x06];
const METHOD_STORED: u16 = 0;
const METHOD_DEFLATE: u16 = 8;
/// IO-REQ-24 "deflate level fixed at 6" convention, already used for
/// read-side verification elsewhere in this workspace.
const DEFLATE_LEVEL: u8 = 6;

/// The standard CRC-32/IEEE-802.3 (zlib/PNG/ZIP) checksum, bit-by-bit.
/// Independently reimplemented here rather than reused across the
/// xenon-raster crate boundary (`xenon-opc` cannot depend on
/// `xenon-raster` — wrong layer, ARCH-REQ-1) even though a test-only copy
/// of the identical well-known algorithm already lives there
/// (`xenon_raster::image` test module). Verified below against the same
/// textbook `"123456789"` -> `0xCBF43926` vector that copy already pins,
/// rather than trusted on sight for being "the same small algorithm".
fn crc32_ieee(data: &[u8]) -> u32 {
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

/// Deflate-compress (level 6, IO-REQ-24) and CRC32 `bytes`, producing a
/// ready-to-write [`RawMember`] with `method: 8` (Deflate). The dirty-part
/// write path (App K B.5): `bytes` is freshly re-emitted content (e.g.
/// [`crate`]'s own re-emit primitives, or `xenon-model`'s `emit_children`
/// merge one layer up), never a raw member copy — callers with an
/// untouched part keep using its original compressed bytes/method
/// directly ([`reserialize_unedited`]'s own raw-copy path), never route
/// clean parts through this function (IO-REQ-6/7: never decompress then
/// recompress an unedited part).
pub fn compress_member(name: Vec<u8>, bytes: &[u8]) -> RawMember {
    let compressed = miniz_oxide::deflate::compress_to_vec(bytes, DEFLATE_LEVEL);
    RawMember {
        name,
        method: METHOD_DEFLATE,
        crc32: crc32_ieee(bytes),
        compressed,
        uncompressed_size: bytes.len() as u64,
    }
}

/// DOS date for 1980-01-01: year-since-1980=0, month=1, day=1, packed
/// `(year << 9) | (month << 5) | day`.
const DOS_DATE_1980_01_01: u16 = 0x0021;
const DOS_TIME_MIDNIGHT: u16 = 0;
/// Version made by: low byte 20 (spec 2.0), high byte 0 (host = MS-DOS/FAT)
/// — the value every 00_smoke fixture carries (verified against the
/// checked-in corpus before writing this module).
const VERSION_MADE_BY: u16 = 20;
/// UTF-8 filename flag bit (general-purpose bit 11), IO-REQ-24 amended.
const FLAG_UTF8_NAME: u16 = 0x0800;

fn version_needed(method: u16) -> u16 {
    if method == METHOD_STORED {
        10
    } else {
        20
    }
}

fn gp_flags(name: &[u8]) -> u16 {
    if name.iter().any(|&b| b >= 0x80) {
        FLAG_UTF8_NAME
    } else {
        0
    }
}

fn u32_field(v: u64, detail: &'static str) -> Result<u32, WriteError> {
    u32::try_from(v).map_err(|_| WriteError::Requires64 { detail })
}

/// Assemble a ZIP/OPC container from `members`, in exactly the given order,
/// under the SPEC-03 pinned writer settings. See module docs for the field
/// pins; this is the whole IO-A7 "assembly" step (`ZipWriter::fixed_settings`
/// in the spec's pseudocode) for the non-ZIP64 case.
pub fn write_zip(members: &[RawMember]) -> Result<Vec<u8>, WriteError> {
    if members.len() >= 0xFFFF {
        return Err(WriteError::TooManyMembers);
    }

    let mut out = Vec::new();
    let mut local_header_offsets = Vec::with_capacity(members.len());

    for m in members {
        if m.name.len() > u16::MAX as usize {
            return Err(WriteError::NameTooLong { len: m.name.len() });
        }
        local_header_offsets.push(u32_field(out.len() as u64, "local header offset > 4 GiB")?);

        let compressed_len =
            u32_field(m.compressed.len() as u64, "member compressed size > 4 GiB")?;
        let uncompressed_len = u32_field(m.uncompressed_size, "member uncompressed size > 4 GiB")?;

        out.extend_from_slice(&LOCAL_HEADER_SIG);
        out.extend_from_slice(&version_needed(m.method).to_le_bytes());
        out.extend_from_slice(&gp_flags(&m.name).to_le_bytes());
        out.extend_from_slice(&m.method.to_le_bytes());
        out.extend_from_slice(&DOS_TIME_MIDNIGHT.to_le_bytes());
        out.extend_from_slice(&DOS_DATE_1980_01_01.to_le_bytes());
        out.extend_from_slice(&m.crc32.to_le_bytes());
        out.extend_from_slice(&compressed_len.to_le_bytes());
        out.extend_from_slice(&uncompressed_len.to_le_bytes());
        out.extend_from_slice(&(m.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra field length: none emitted
        out.extend_from_slice(&m.name);
        out.extend_from_slice(&m.compressed);
    }

    let cd_start = u32_field(out.len() as u64, "central directory offset > 4 GiB")?;
    for (m, &lho) in members.iter().zip(&local_header_offsets) {
        let compressed_len =
            u32_field(m.compressed.len() as u64, "member compressed size > 4 GiB")?;
        let uncompressed_len = u32_field(m.uncompressed_size, "member uncompressed size > 4 GiB")?;

        out.extend_from_slice(&CD_ENTRY_SIG);
        out.extend_from_slice(&VERSION_MADE_BY.to_le_bytes());
        out.extend_from_slice(&version_needed(m.method).to_le_bytes());
        out.extend_from_slice(&gp_flags(&m.name).to_le_bytes());
        out.extend_from_slice(&m.method.to_le_bytes());
        out.extend_from_slice(&DOS_TIME_MIDNIGHT.to_le_bytes());
        out.extend_from_slice(&DOS_DATE_1980_01_01.to_le_bytes());
        out.extend_from_slice(&m.crc32.to_le_bytes());
        out.extend_from_slice(&compressed_len.to_le_bytes());
        out.extend_from_slice(&uncompressed_len.to_le_bytes());
        out.extend_from_slice(&(m.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra field length
        out.extend_from_slice(&0u16.to_le_bytes()); // file comment length
        out.extend_from_slice(&0u16.to_le_bytes()); // disk number start
        out.extend_from_slice(&0u16.to_le_bytes()); // internal file attributes
        out.extend_from_slice(&0u32.to_le_bytes()); // external file attributes
        out.extend_from_slice(&lho.to_le_bytes());
        out.extend_from_slice(&m.name);
    }
    let cd_size = u32_field(
        out.len() as u64 - cd_start as u64,
        "central directory size > 4 GiB",
    )?;

    out.extend_from_slice(&EOCD_SIG);
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // disk with CD start
    out.extend_from_slice(&(members.len() as u16).to_le_bytes()); // entries, this disk
    out.extend_from_slice(&(members.len() as u16).to_le_bytes()); // entries, total
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // archive comment length: none

    Ok(out)
}

/// The round-trip skeleton's end-to-end path: every member of `entries` is
/// read back as raw (still-compressed) bytes — never decompressed and
/// recompressed — and reassembled with `write_zip`. This is the "no parts
/// are dirty" case of IO-A7's plan (every slot takes the `Emit::Raw` arm);
/// dirty-part rewriting is model-level future work, not this skeleton.
///
/// A thin, infallible-w.r.t.-cancellation wrapper over
/// [`reserialize_unedited_cancellable`] with a poll callback that always
/// says "keep going" — the same `plain`/`_cancellable` split
/// `xenon_core::render::render_all_slides` already established over
/// `render_all_slides_cancellable` one crate up.
pub fn reserialize_unedited(
    file: &[u8],
    entries: &[MemberEntry],
    limits: &OpcLimits,
) -> Result<Vec<u8>, WriteError> {
    reserialize_unedited_cancellable(file, entries, limits, &mut || true)
}

/// [`reserialize_unedited`]'s cancellable form: identical member-by-member
/// behavior, plus a poll point checked once per entry, before that entry's
/// raw bytes are read off `file` — the same "before the unit of work
/// starts" placement `xenon_core::render::render_all_slides_cancellable`
/// uses for its own per-slide poll one crate up.
///
/// `poll` returns `true` to keep going and `false` to stop; on `false` this
/// function returns [`WriteError::Cancelled`] without reading or writing
/// anything further. The `bool` contract (rather than threading
/// `xenon_core::cancel::CancelToken` through directly) is deliberate:
/// `xenon-opc` sits below `xenon-core` in ARCH-REQ-1's layer ordering and
/// must not depend on it, so this crate knows nothing about epochs, only
/// "should I continue". [`WriteError::Cancelled`] therefore carries no
/// epoch numbers of its own — a caller that wants the real structured
/// `E_CANCELLED` record (API-REQ-27's `details: {start_epoch,
/// observed_epoch}`) captures it from inside its own `poll` closure before
/// returning `false`, exactly as `xenon_core::engine::Engine::serialize`
/// does.
pub fn reserialize_unedited_cancellable(
    file: &[u8],
    entries: &[MemberEntry],
    limits: &OpcLimits,
    poll: &mut dyn FnMut() -> bool,
) -> Result<Vec<u8>, WriteError> {
    let mut members = Vec::with_capacity(entries.len());
    for entry in entries {
        if !poll() {
            return Err(WriteError::Cancelled);
        }
        let raw = read_member_raw_bytes(file, entry, limits)?;
        members.push(RawMember {
            name: entry.name_raw.clone(),
            method: entry.method,
            crc32: entry.crc32,
            compressed: raw.bytes,
            uncompressed_size: entry.uncompressed_size,
        });
    }
    write_zip(&members)
}
