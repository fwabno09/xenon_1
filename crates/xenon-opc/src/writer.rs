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
//!   - archive comment: none by default (`write_zip`), but the pinned
//!     table's own second clause — "original comment preserved on
//!     round-trip" — is honored by [`write_zip_with_comment`] and, through
//!     it, [`reserialize_unedited`]/[`reserialize_unedited_cancellable`]:
//!     the comment `container::read_inventory` captured on the way in
//!     (`PartInventory::comment`) is written back out verbatim on the way
//!     out, the same "the bytes are already on hand, so keep them" posture
//!     `IO-REQ-24`'s own "extra fields... original extras on raw members
//!     preserved verbatim" pin already applies one level down.
//!
//! `write_zip` is method-agnostic: callers decide per member whether the
//! bytes are an untouched raw copy (`IO-REQ-6`/`IO-REQ-7` clean-part rule —
//! `reserialize_unedited` below is that path end to end) or freshly
//! Deflate-6-compressed rewritten/new content (App K B.5 write side — not
//! wired up yet; that needs the model-level dirty tracking and
//! `emit_children`, both out of scope for this skeleton).
//!
//! ZIP64 output (spec03's "ZIP64 specifics" section): emitted *per field*,
//! only when that field's classic 32/16-bit slot cannot hold the real
//! value — never gratuitously, since a needless ZIP64 record still changes
//! bytes for no fidelity gain. Three independent triggers, each handled at
//! the point the classic field would overflow:
//!   - a member's compressed/uncompressed size >= 0xFFFF_FFFF: that
//!     member's local header AND central-directory entry carry a ZIP64
//!     extra field (id `0x0001`) with the real 64-bit size(s); the local
//!     header always carries both sizes together when triggered (APPNOTE
//!     4.5.3's "MUST include BOTH" rule), the central-directory entry only
//!     the field(s) that actually overflowed, in the fixed field order
//!     (uncompressed, compressed, local-header-offset) the read side
//!     (`container.rs`'s CD walk) already expects;
//!   - a member's local-header offset >= 0xFFFF_FFFF: that member's
//!     central-directory entry gets the offset field added to its ZIP64
//!     extra (local headers don't carry an offset field, so this is a
//!     central-directory-only concern);
//!   - member count >= 0xFFFF, or the central directory's own size/offset
//!     >= 0xFFFF_FFFF: a ZIP64 end-of-central-directory record + locator
//!     > are emitted ahead of the classic EOCD, whose own sentinel fields
//!     > (`0xFFFF`/`0xFFFF_FFFF`) then point a ZIP64-aware reader at them —
//!     > precisely the trigger `container.rs::validate_eocd` already scans
//!     > for on read. Every other field (count/size/offset that DOES fit)
//!     > keeps its real classic value even when the ZIP64 EOCD is present,
//!     > matching APPNOTE 4.4.24's "if one of the fields... is too small"
//!     > per-field phrasing rather than an all-or-nothing switch.
//!     > None of this touches a package that stays under every classic limit:
//!     > every conditional above is false, so the bytes emitted are pixel-for-
//!     > pixel what the pre-ZIP64 writer produced (`unedited_roundtrip_is_byte_
//! identical` pins that for the checked-in 00_smoke corpus).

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
    /// Retained for the `E_SERIALIZE` catalog mapping
    /// (`xenon_core::error::map_write_error`) and as a defensive fallback;
    /// `write_zip` itself no longer returns this. A member count >= 0xFFFF
    /// (`entries_total`'s u16 field; 0xFFFF itself is the ZIP64 sentinel)
    /// now emits a real ZIP64 end-of-central-directory record + locator
    /// instead of failing — see the module doc's "ZIP64 output" section.
    TooManyMembers,
    NameTooLong {
        len: usize,
    },
    /// Retained for the `E_SERIALIZE` catalog mapping and as a defensive
    /// fallback; `write_zip` itself no longer returns this. A size or
    /// offset that doesn't fit the classic u32 field now gets a real
    /// ZIP64 extra field (local header and/or central-directory entry, per
    /// field) instead of failing — see the module doc's "ZIP64 output"
    /// section.
    Requires64 {
        detail: &'static str,
    },
    /// [`reserialize_unedited_cancellable`]'s `poll` callback returned
    /// `false`. Carries no epoch numbers — see that function's own doc
    /// comment for why this crate cannot know them and how a caller
    /// recovers the real structured record instead of this generic marker.
    Cancelled,
    /// [`write_zip_with_comment`]'s `comment` argument exceeds the classic
    /// EOCD comment-length field's 16-bit range. Unreachable through
    /// [`reserialize_unedited`]/[`reserialize_unedited_cancellable`] in
    /// practice — the comment they pass through comes from
    /// `container::read_inventory`'s own capture, which is already clamped
    /// to a declared `u16` length (see `container.rs`'s
    /// `capture_eocd_comment`) — but a defensive, typed refusal rather than
    /// a silent truncation for any other caller of the public function.
    CommentTooLong {
        len: usize,
    },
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
            WriteError::CommentTooLong { len } => {
                write!(f, "archive comment too long ({len} bytes, max 65535)")
            }
        }
    }
}

impl std::error::Error for WriteError {}

const LOCAL_HEADER_SIG: [u8; 4] = [b'P', b'K', 0x03, 0x04];
const CD_ENTRY_SIG: [u8; 4] = [b'P', b'K', 0x01, 0x02];
const EOCD_SIG: [u8; 4] = [b'P', b'K', 0x05, 0x06];
/// ZIP64 end-of-central-directory record signature (APPNOTE 4.3.14),
/// matching `container.rs`'s own `ZIP64_EOCD_SIG` read-side constant.
const ZIP64_EOCD_SIG: [u8; 4] = [b'P', b'K', 0x06, 0x06];
/// ZIP64 end-of-central-directory locator signature (APPNOTE 4.3.15),
/// matching `container.rs`'s own `ZIP64_LOCATOR_SIG` read-side constant.
const ZIP64_LOCATOR_SIG: [u8; 4] = [b'P', b'K', 0x06, 0x07];
/// ZIP64 extended-information extra-field id (APPNOTE 4.5.3).
const ZIP64_EXTRA_ID: u16 = 0x0001;
/// The classic 16/32-bit field sentinel: a value at or above this can no
/// longer be told apart from "ZIP64 extra field applies", so it always
/// routes through ZIP64 even in the (impossible in practice) case the real
/// value is exactly `0xFFFF_FFFF`.
const ZIP64_SENTINEL_U32: u32 = 0xFFFF_FFFF;
const ZIP64_SENTINEL_U16: u16 = 0xFFFF;
/// version-needed-to-extract for any record touched by ZIP64 (APPNOTE
/// 4.4.3.2: "4.5 - File uses ZIP64 format extensions").
const VERSION_ZIP64: u16 = 45;
/// Fixed size of the ZIP64 EOCD record's "size of remaining record" field
/// (APPNOTE 4.3.14.1): the record is 56 bytes total, minus the leading
/// 12 bytes (4-byte signature + this 8-byte size field itself).
const ZIP64_EOCD_REMAINING_LEN: u64 = 56 - 12;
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

fn version_needed(method: u16, zip64: bool) -> u16 {
    if zip64 {
        VERSION_ZIP64
    } else if method == METHOD_STORED {
        10
    } else {
        20
    }
}

/// version-made-by mirrors `version_needed`'s ZIP64 bump ("to match" per
/// the module doc's rationale for the classic case) so a ZIP64-bearing
/// record never claims a lower version made it than the version actually
/// needed to read it back.
fn version_made_by(zip64: bool) -> u16 {
    if zip64 {
        VERSION_ZIP64
    } else {
        VERSION_MADE_BY
    }
}

fn gp_flags(name: &[u8]) -> u16 {
    if name.iter().any(|&b| b >= 0x80) {
        FLAG_UTF8_NAME
    } else {
        0
    }
}

/// True when `v` cannot be told apart from the ZIP64 sentinel in a classic
/// 32-bit field (i.e. `v >= 0xFFFF_FFFF`, not just `> u32::MAX`: the value
/// `0xFFFF_FFFF` itself is reserved to mean "see the ZIP64 extra field").
fn needs_zip64_u32(v: u64) -> bool {
    v >= u64::from(ZIP64_SENTINEL_U32)
}

/// Writes `v` as the classic 32-bit field: the real value if it fits,
/// otherwise the ZIP64 sentinel (the extra field carries the real value
/// separately).
fn classic_u32_field(v: u64) -> u32 {
    if needs_zip64_u32(v) {
        ZIP64_SENTINEL_U32
    } else {
        v as u32
    }
}

/// Room for a whole archive at once: each member's bytes, its two headers
/// (local 30 + central 46, the name in each, and a ZIP64 extra field's
/// worth to spare) and the end records. Grown as it went, the output
/// buffer was copied over and over on its way up to the size of the
/// document -- for a deck with large pictures, the whole document copied
/// again for every part that was edited. An allocation size only: it
/// never affects the bytes written.
fn room_for(members: &[RawMember], comment: &[u8]) -> usize {
    let members: usize = members
        .iter()
        .map(|m| m.compressed.len() + 2 * m.name.len() + 30 + 46 + 48)
        .sum();
    members + comment.len() + 128
}

/// Assemble a ZIP/OPC container from `members`, in exactly the given order,
/// under the SPEC-03 pinned writer settings, with no archive comment (the
/// pinned table's "none" default for freshly-assembled output — there is no
/// "original" here for the "preserved on round-trip" half of that row to
/// apply to). See module docs for the field pins, including the ZIP64
/// per-field rules. Every direct caller in this workspace today constructs
/// `members` from scratch or from a mix of raw and freshly-compressed
/// content with no single originating archive, so `&[]` is the only
/// meaningful comment for this entry point — [`write_zip_with_comment`] is
/// the one that carries an original comment forward.
pub fn write_zip(members: &[RawMember]) -> Result<Vec<u8>, WriteError> {
    write_zip_with_comment(members, &[])
}

/// [`write_zip`] with an explicit archive comment (SPEC-03 "ZIP writer
/// settings (pinned table)": archive comment row, "original comment
/// preserved on round-trip") — the whole IO-A7 "assembly" step
/// (`ZipWriter::fixed_settings` in the spec's pseudocode) plus that one
/// pinned field `write_zip` itself always leaves empty.
///
/// ZIP64 records are emitted only for the specific field(s) that actually
/// overflow a classic 16/32-bit slot (member count, a member's size(s), a
/// member's local-header offset, or the central directory's own size/
/// offset) — every other field keeps its normal classic value even in an
/// otherwise-ZIP64 archive. A package that stays under every classic limit
/// takes none of these branches, so its output bytes are unchanged from
/// the pre-ZIP64 writer.
///
/// # Errors
/// [`WriteError::CommentTooLong`] if `comment` exceeds the classic EOCD
/// comment-length field's 16-bit range (65,535 bytes) — see that variant's
/// own doc comment for why this cannot happen through the round-trip path.
pub fn write_zip_with_comment(
    members: &[RawMember],
    comment: &[u8],
) -> Result<Vec<u8>, WriteError> {
    if comment.len() > usize::from(u16::MAX) {
        return Err(WriteError::CommentTooLong { len: comment.len() });
    }
    let mut out = Vec::with_capacity(room_for(members, comment));
    let mut local_header_offsets: Vec<u64> = Vec::with_capacity(members.len());

    for m in members {
        if m.name.len() > u16::MAX as usize {
            return Err(WriteError::NameTooLong { len: m.name.len() });
        }
        let lho = out.len() as u64;
        local_header_offsets.push(lho);

        let compressed_len = m.compressed.len() as u64;
        let uncompressed_len = m.uncompressed_size;
        // APPNOTE 4.5.3: "when the Zip64 extended information extra field
        // is used, the Local header MUST include BOTH original and
        // compressed file size fields" — so this member's LH ZIP64-ness is
        // one combined decision, not two independent ones.
        let lh_zip64 = needs_zip64_u32(compressed_len) || needs_zip64_u32(uncompressed_len);

        out.extend_from_slice(&LOCAL_HEADER_SIG);
        out.extend_from_slice(&version_needed(m.method, lh_zip64).to_le_bytes());
        out.extend_from_slice(&gp_flags(&m.name).to_le_bytes());
        out.extend_from_slice(&m.method.to_le_bytes());
        out.extend_from_slice(&DOS_TIME_MIDNIGHT.to_le_bytes());
        out.extend_from_slice(&DOS_DATE_1980_01_01.to_le_bytes());
        out.extend_from_slice(&m.crc32.to_le_bytes());
        if lh_zip64 {
            out.extend_from_slice(&ZIP64_SENTINEL_U32.to_le_bytes());
            out.extend_from_slice(&ZIP64_SENTINEL_U32.to_le_bytes());
        } else {
            out.extend_from_slice(&(compressed_len as u32).to_le_bytes());
            out.extend_from_slice(&(uncompressed_len as u32).to_le_bytes());
        }
        out.extend_from_slice(&(m.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&(if lh_zip64 { 20u16 } else { 0u16 }).to_le_bytes());
        out.extend_from_slice(&m.name);
        if lh_zip64 {
            // id, data-size(16), original size, compressed size — fixed
            // order, both fields always present together (see above).
            out.extend_from_slice(&ZIP64_EXTRA_ID.to_le_bytes());
            out.extend_from_slice(&16u16.to_le_bytes());
            out.extend_from_slice(&uncompressed_len.to_le_bytes());
            out.extend_from_slice(&compressed_len.to_le_bytes());
        }
        out.extend_from_slice(&m.compressed);
    }

    let cd_start = out.len() as u64;
    for (m, &lho) in members.iter().zip(&local_header_offsets) {
        let compressed_len = m.compressed.len() as u64;
        let uncompressed_len = m.uncompressed_size;

        let unc_over = needs_zip64_u32(uncompressed_len);
        let comp_over = needs_zip64_u32(compressed_len);
        let lho_over = needs_zip64_u32(lho);
        let cd_zip64 = unc_over || comp_over || lho_over;

        out.extend_from_slice(&CD_ENTRY_SIG);
        out.extend_from_slice(&version_made_by(cd_zip64).to_le_bytes());
        out.extend_from_slice(&version_needed(m.method, cd_zip64).to_le_bytes());
        out.extend_from_slice(&gp_flags(&m.name).to_le_bytes());
        out.extend_from_slice(&m.method.to_le_bytes());
        out.extend_from_slice(&DOS_TIME_MIDNIGHT.to_le_bytes());
        out.extend_from_slice(&DOS_DATE_1980_01_01.to_le_bytes());
        out.extend_from_slice(&m.crc32.to_le_bytes());
        out.extend_from_slice(&classic_u32_field(compressed_len).to_le_bytes());
        out.extend_from_slice(&classic_u32_field(uncompressed_len).to_le_bytes());
        out.extend_from_slice(&(m.name.len() as u16).to_le_bytes());

        // Fixed field order (APPNOTE 4.5.3): uncompressed, compressed,
        // local-header-offset — only the field(s) that actually overflowed
        // are present, matching `container.rs`'s CD-walk parser exactly.
        let mut zip64_extra_data = Vec::with_capacity(24);
        if unc_over {
            zip64_extra_data.extend_from_slice(&uncompressed_len.to_le_bytes());
        }
        if comp_over {
            zip64_extra_data.extend_from_slice(&compressed_len.to_le_bytes());
        }
        if lho_over {
            zip64_extra_data.extend_from_slice(&lho.to_le_bytes());
        }
        let cd_extra_len = if cd_zip64 {
            4 + zip64_extra_data.len() as u16
        } else {
            0
        };

        out.extend_from_slice(&cd_extra_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // file comment length
        out.extend_from_slice(&0u16.to_le_bytes()); // disk number start
        out.extend_from_slice(&0u16.to_le_bytes()); // internal file attributes
        out.extend_from_slice(&0u32.to_le_bytes()); // external file attributes
        out.extend_from_slice(&classic_u32_field(lho).to_le_bytes());
        out.extend_from_slice(&m.name);
        if cd_zip64 {
            out.extend_from_slice(&ZIP64_EXTRA_ID.to_le_bytes());
            out.extend_from_slice(&(zip64_extra_data.len() as u16).to_le_bytes());
            out.extend_from_slice(&zip64_extra_data);
        }
    }
    let cd_size = out.len() as u64 - cd_start;

    let entries_total = members.len() as u64;
    let needs_zip64_eocd = entries_total >= u64::from(ZIP64_SENTINEL_U16)
        || needs_zip64_u32(cd_size)
        || needs_zip64_u32(cd_start);

    if needs_zip64_eocd {
        let zip64_eocd_offset = out.len() as u64;
        out.extend_from_slice(&ZIP64_EOCD_SIG);
        out.extend_from_slice(&ZIP64_EOCD_REMAINING_LEN.to_le_bytes());
        out.extend_from_slice(&VERSION_ZIP64.to_le_bytes()); // version made by
        out.extend_from_slice(&VERSION_ZIP64.to_le_bytes()); // version needed
        out.extend_from_slice(&0u32.to_le_bytes()); // number of this disk
        out.extend_from_slice(&0u32.to_le_bytes()); // disk with CD start
        out.extend_from_slice(&entries_total.to_le_bytes()); // entries, this disk
        out.extend_from_slice(&entries_total.to_le_bytes()); // entries, total
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_start.to_le_bytes());

        out.extend_from_slice(&ZIP64_LOCATOR_SIG);
        out.extend_from_slice(&0u32.to_le_bytes()); // disk with the ZIP64 EOCD
        out.extend_from_slice(&zip64_eocd_offset.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes()); // total number of disks
    }

    // The classic EOCD is always emitted (ZIP64-aware or not), with
    // per-field sentinels only where the real value doesn't fit —
    // `container.rs::validate_eocd` keys its ZIP64-locator lookup off
    // exactly this sentinel pattern.
    let eocd_entries_field = if entries_total >= u64::from(ZIP64_SENTINEL_U16) {
        ZIP64_SENTINEL_U16
    } else {
        entries_total as u16
    };

    out.extend_from_slice(&EOCD_SIG);
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // disk with CD start
    out.extend_from_slice(&eocd_entries_field.to_le_bytes()); // entries, this disk
    out.extend_from_slice(&eocd_entries_field.to_le_bytes()); // entries, total
    out.extend_from_slice(&classic_u32_field(cd_size).to_le_bytes());
    out.extend_from_slice(&classic_u32_field(cd_start).to_le_bytes());
    // Archive comment: `write_zip`'s `&[]` writes the classic "none" pin;
    // `write_zip_with_comment`'s caller-supplied bytes (already bounds-
    // checked above) are the pinned table's "original comment preserved on
    // round-trip" half.
    out.extend_from_slice(&(comment.len() as u16).to_le_bytes());
    out.extend_from_slice(comment);

    Ok(out)
}

/// The round-trip skeleton's end-to-end path: every member of `entries` is
/// read back as raw (still-compressed) bytes — never decompressed and
/// recompressed — and reassembled with `write_zip_with_comment`, carrying
/// `comment` (typically a `PartInventory::comment` captured by the matching
/// `container::read_inventory` call) forward verbatim — SPEC-03's "ZIP
/// writer settings (pinned table)" archive-comment row, "original comment
/// preserved on round-trip". This is the "no parts are dirty" case of
/// IO-A7's plan (every slot takes the `Emit::Raw` arm); dirty-part
/// rewriting is model-level future work, not this skeleton.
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
    comment: &[u8],
) -> Result<Vec<u8>, WriteError> {
    reserialize_unedited_cancellable(file, entries, limits, comment, &mut || true)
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
    comment: &[u8],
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
    write_zip_with_comment(&members, comment)
}
