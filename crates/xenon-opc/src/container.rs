//! IO-A3 + IO-A5: the container's first read, precisely (SPEC-03 §"EOCD
//! scan" and §"Container algorithms").
//!
//! Scope of this W2 slice: `read_inventory` produces the `PartInventory`
//! (member names, methods, sizes, CRCs, offsets, quarantine flags, and the
//! archive's own EOCD comment — SPEC-03 "ZIP writer settings (pinned
//! table)": "original comment preserved on round-trip") in central-
//! directory order, gated by the IO-A2 step-1 declared-sum ceiling;
//! `read_member_bytes` consults the local header per entry (data offset
//! only — the CD stays authoritative for names/sizes, SPEC-03 §"ZIP
//! local-header vs central-directory discrepancies", with LH/CD
//! discrepancies recorded as notes) and returns member bytes — stored
//! members copied, Deflate members inflated streaming under the IO-A6
//! ceilings via the intake-pinned miniz_oxide (declared sizes are
//! untrusted throughout).

/// Container-level ceilings (IO-A2 / IO-A5 subset relevant before inflate).
#[derive(Debug, Clone)]
pub struct OpcLimits {
    /// Member-count ceiling (IO-A2 default 65,536).
    pub max_parts: u64,
    /// Member-name length ceiling (IO-A5: "ceilings: name<=1KiB").
    pub max_member_name_len: usize,
    /// EOCD backward-scan bound (SPEC-03: 64 KiB max comment + 22-byte
    /// record + margin = 66,560; deeper EOCD = not a ZIP by this reader's
    /// definition).
    pub max_eocd_scan: usize,
    /// IO-A2 step 1: ceiling on the sum of declared uncompressed sizes
    /// (default 4 GiB; hosted overrides tighter per HV-REQ-2). Breach is
    /// `E_RESOURCE` before any member is inflated.
    pub max_total_inflated: u64,
    /// IO-A6 per-member output ceiling (`max_part_bytes`). SPEC-03 states
    /// no separate per-part default, so it inherits the total ceiling until
    /// a spec'd value exists (documented inheritance, not an invention).
    pub max_part_bytes: u64,
    /// IO-A2/IO-A6 inflation-ratio ceiling (default 1000:1, `max_ratio`);
    /// enforced by the streaming inflate arm.
    pub max_part_ratio: u64,
}

impl Default for OpcLimits {
    fn default() -> Self {
        OpcLimits {
            max_parts: 65_536,
            max_member_name_len: 1024,
            max_eocd_scan: 66_560,
            max_total_inflated: 4 << 30,
            max_part_bytes: 4 << 30,
            max_part_ratio: 1000,
        }
    }
}

/// Fatal container-open failures. Maps onto the frozen SPEC-07/App D error
/// catalog at the xenon-core boundary: `NotOpc` -> code 2 `E_NOT_OPC`,
/// `Encrypted` -> code 13 `E_ENCRYPTED`, `Resource` -> code 4 `E_RESOURCE`.
/// (The catalog mapping site lives in xenon-core, SPEC-02 error-type
/// conventions; this enum is the crate-internal rich form.)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContainerError {
    /// Not a ZIP/OPC container. `scanned_tail_bytes` is the SPEC-03-mandated
    /// detail telling support whether the tail is missing or the file was
    /// never a ZIP.
    NotOpc {
        detail: &'static str,
        scanned_tail_bytes: usize,
    },
    /// CFB signature: OOXML password encryption envelope (IO-A3/IO-REQ-20)
    /// — never the confusing "not a ZIP".
    Encrypted,
    /// A container ceiling was breached (IO-A2/IO-A5/IO-A6).
    Resource { limit: &'static str },
    /// One member's structure is broken (bad local header, data range
    /// outside the file, hostile stream). SPEC-03 error classes make this
    /// recoverable at package level: retain what is readable, diagnose,
    /// continue — the caller decides; this reader only refuses the member.
    MemberMalformed { detail: &'static str },
}

impl core::fmt::Display for ContainerError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ContainerError::NotOpc {
                detail,
                scanned_tail_bytes,
            } => write!(
                f,
                "E_NOT_OPC: {detail} (scanned_tail_bytes={scanned_tail_bytes})"
            ),
            ContainerError::Encrypted => {
                write!(f, "E_ENCRYPTED: OOXML password encryption (CFB envelope)")
            }
            ContainerError::Resource { limit } => write!(f, "E_RESOURCE: {limit}"),
            ContainerError::MemberMalformed { detail } => {
                write!(f, "malformed member: {detail}")
            }
        }
    }
}

impl std::error::Error for ContainerError {}

/// Why a member name is quarantined (SPEC-03 edge table: "entry quarantined
/// (never a filesystem path anywhere); part inaccessible by name; bytes
/// preserved for round-trip", SEC-REQ-3; §"Part-name normalization").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuarantineReason {
    /// Backslash separator (backslash members quarantined).
    Backslash,
    /// A `.` or `..` path segment (traversal).
    DotSegment,
    /// Leading `/` (ZIP member names are package-relative; absolute forms
    /// never become part names).
    AbsolutePath,
    /// Empty name or empty segment (`a//b`, trailing `/` directory rows).
    EmptySegment,
    /// Not valid UTF-8, so no part-name lookup form exists.
    NotUtf8,
    /// Leading Windows drive-letter form (`C:...`, e.g. `C:/Windows/win.ini`
    /// or the drive-relative `C:secret.txt`) — SEC-REQ-3's "no drive/UNC
    /// forms" clause; a bare ASCII letter + `:` at the start of the name
    /// never legitimately appears in an OPC part name (no fixture, no
    /// ECMA-376 part-name grammar use, ever relies on a colon there), so
    /// any name shaped like one is quarantined rather than risking a host
    /// filesystem API reinterpreting it as an absolute path on Windows.
    DriveLetter,
}

/// One central-directory row, preserved in CD order. Bytes-level facts only;
/// nothing here is decompressed or parsed further.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberEntry {
    /// Name bytes exactly as stored (preserved verbatim regardless of
    /// quarantine — round-trip fidelity).
    pub name_raw: Vec<u8>,
    /// Compression method from the CD (8 = Deflate, 0 = Stored, ...).
    pub method: u16,
    pub crc32: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub local_header_offset: u64,
    /// `Some` = the name never becomes a part name / filesystem path;
    /// the entry stays in the inventory for round-trip.
    pub quarantine: Option<QuarantineReason>,
}

impl MemberEntry {
    /// OPC part-name lookup form: leading `/`, only for clean names
    /// (SPEC-03 §"Part-name normalization": bytes preserved regardless;
    /// this is the *lookup* form; %-sequences are never decoded).
    pub fn part_name(&self) -> Option<String> {
        if self.quarantine.is_some() {
            return None;
        }
        let name = core::str::from_utf8(&self.name_raw).ok()?;
        Some(format!("/{name}"))
    }
}

/// The IO-A5 result: members in central-directory order, which is member
/// order for the writer (IO-REQ-9 / IO-INV-5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartInventory {
    pub members: Vec<MemberEntry>,
    /// The archive's own EOCD comment, captured verbatim (SPEC-03 "ZIP
    /// writer settings (pinned table)": archive comment row, "original
    /// comment preserved on round-trip"). Not a "part" — it has no OPC name
    /// and IO-INV-4 does not promise container identity at all — but the
    /// unedited round-trip writer already holds every other original byte
    /// on hand, so dropping this one deliberately-pinned field would be
    /// fidelity left on the table for free. Empty when the input had none.
    pub comment: Vec<u8>,
}

impl PartInventory {
    /// Byte-exact member lookup by stored name (no normalization — callers
    /// wanting part semantics go through `MemberEntry::part_name`).
    pub fn contains_member(&self, name: &str) -> bool {
        self.members.iter().any(|m| m.name_raw == name.as_bytes())
    }
}

/// A non-fatal LH/CD discrepancy observed while reading one member
/// (SPEC-03 §"ZIP local-header vs central-directory discrepancies"). These
/// are the container notes / `risk_notes` feed: tolerated, never silent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContainerNote {
    /// Local-header name differs from the CD name — a known smuggling
    /// pattern; the read follows the CD, the note lands in `risk_notes`.
    LhCdNameMismatch { lh_name: Vec<u8> },
    /// Local-header sizes differ from the CD's (and are not the bit-3
    /// data-descriptor zero convention); tolerated — the inflate ceilings
    /// are the real guard — but recorded.
    LhCdSizeMismatch {
        lh_compressed: u64,
        lh_uncompressed: u64,
    },
}

/// One member's decompressed (or stored) bytes plus the notes the read
/// produced. Nothing here is parsed further.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberBytes {
    pub bytes: Vec<u8>,
    pub notes: Vec<ContainerNote>,
}

const CFB_SIG: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const EOCD_SIG: [u8; 4] = [b'P', b'K', 0x05, 0x06];
const EOCD_LEN: usize = 22;
const CD_ENTRY_SIG: [u8; 4] = [b'P', b'K', 0x01, 0x02];
const CD_ENTRY_LEN: usize = 46;
const LOCAL_HEADER_SIG: [u8; 4] = [b'P', b'K', 0x03, 0x04];
const LOCAL_HEADER_LEN: usize = 30;
/// LH general-purpose flag bit 3: sizes live in a trailing data descriptor;
/// zero LH sizes are then the format's own convention, not a discrepancy.
const FLAG_DATA_DESCRIPTOR: u16 = 1 << 3;
/// ZIP compression method 0: the member's bytes as they are.
pub const METHOD_STORED: u16 = 0;
/// ZIP compression method 8: Deflate.
pub const METHOD_DEFLATE: u16 = 8;
const ZIP64_LOCATOR_SIG: [u8; 4] = [b'P', b'K', 0x06, 0x07];
const ZIP64_LOCATOR_LEN: usize = 20;
const ZIP64_EOCD_SIG: [u8; 4] = [b'P', b'K', 0x06, 0x06];
const ZIP64_EOCD_MIN_LEN: usize = 56;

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

/// Resolve ZIP64 sentinel fields (`0xFFFF_FFFF`) against extra-field id
/// `0x0001`'s 64-bit values, in APPNOTE's fixed field order (uncompressed
/// size, compressed size, [local-header offset, [disk-start number]] —
/// each field present in the extra data iff *that* field's own classic
/// 32-bit slot carries the sentinel). `fields` is read in that same fixed
/// order and updated in place; a slot not carrying the sentinel is left
/// untouched and consumes no bytes from `data` (APPNOTE 4.5.3's "each data
/// field... is only present if the corresponding LOC/CEN size/offset field
/// is set to the sentinel" rule) — this is what lets the same walk resolve
/// both the central-directory entry's own extra (which emits only the
/// field(s) that actually overflowed, SPEC-03's writer-side "per field"
/// choice) and the local header's (which per APPNOTE 4.5.3's "must include
/// BOTH" clause always carries both sizes together once either is
/// triggered — this writer's own `writer.rs` doc comment). Extra data too
/// short to hold a slot's 8 bytes, or no `0x0001` record found at all,
/// leaves that slot at its sentinel value rather than erroring: this is a
/// resolution best-effort, not a boundary the caller trusts blindly —
/// [`walk_central_directory`]'s own ceilings run against whatever value
/// comes back (the sentinel `0xFFFF_FFFF` itself if resolution failed,
/// which under-counts rather than over-counts, so a ceiling check downstream
/// stays safe on the failure path), and [`consult_local_header`]'s
/// discrepancy note falls back to its own pre-resolution tolerance (see that
/// function) when a slot never resolves.
fn resolve_zip64_extra(extra: &[u8], fields: &mut [u64]) {
    let mut i = 0;
    while i + 4 <= extra.len() {
        let id = u16_at(extra, i);
        let size = u16_at(extra, i + 2) as usize;
        let data_end = i + 4 + size;
        if data_end > extra.len() {
            return;
        }
        if id == 0x0001 {
            let data = &extra[i + 4..data_end];
            let mut j = 0;
            for field in fields.iter_mut() {
                if *field == 0xFFFF_FFFF && j + 8 <= data.len() {
                    *field = u64_at(data, j);
                    j += 8;
                }
            }
            return; // id 0x0001 never repeats within one entry's extra data.
        }
        i = data_end;
    }
}

struct Eocd {
    entries_total: u64,
    cd_offset: u64,
    cd_size: u64,
    /// The archive's own EOCD comment (SPEC-03 "ZIP writer settings (pinned
    /// table)": "archive comment: none; original comment preserved on
    /// round-trip"). Left empty by the constructors below and filled in by
    /// [`scan_tail_for_eocd`] once a candidate is confirmed the winner —
    /// see [`capture_eocd_comment`]'s own doc comment for why that single
    /// call site is where this belongs.
    comment: Vec<u8>,
}

/// Per-member byte access: consult the local header (data offset only —
/// the CD stays authoritative for names/sizes), record LH/CD discrepancy
/// notes, and return the member's bytes. Stored members (method 0) copy;
/// Deflate members inflate under the IO-A6 ceilings once the sanctioned
/// inflate dependency lands. Quarantined entries stay readable — their
/// bytes are preserved for round-trip even though they never get a part
/// name (SPEC-03 edge table, SEC-REQ-3).
pub fn read_member_bytes(
    file: &[u8],
    entry: &MemberEntry,
    limits: &OpcLimits,
) -> Result<MemberBytes, ContainerError> {
    let (data_offset, notes) = consult_local_header(file, entry)?;

    // Ceilings before the data is touched (IO-A2 step 2 / IO-A6): the
    // per-member hard ceiling, then the declared-size counter bound.
    // Declared sizes are untrusted in both directions.
    if entry.compressed_size > file.len() as u64 - data_offset as u64 {
        return Err(ContainerError::MemberMalformed {
            detail: "member data outside file",
        });
    }
    let data = &file[data_offset..data_offset + entry.compressed_size as usize];

    match entry.method {
        METHOD_STORED => {
            if entry.compressed_size > limits.max_part_bytes {
                return Err(ContainerError::Resource {
                    limit: "max_part_bytes",
                });
            }
            if entry.compressed_size > entry.uncompressed_size {
                return Err(ContainerError::Resource {
                    limit: "declared_size",
                });
            }
            Ok(MemberBytes {
                bytes: data.to_vec(),
                notes,
            })
        }
        METHOD_DEFLATE => Ok(MemberBytes {
            bytes: inflate_member(data, entry, limits)?,
            notes,
        }),
        _ => Err(ContainerError::MemberMalformed {
            detail: "unsupported compression method",
        }),
    }
}

/// Preallocation clamp for the untrusted declared size (IO-A6's
/// `PREALLOC_CAP`): an implementation constant — it bounds a speculative
/// allocation and never affects output bytes.
const PREALLOC_CAP: u64 = 1 << 20;
const INFLATE_CHUNK: usize = 32 * 1024;

/// IO-A6 — streaming inflate with ceilings. The hard counter runs per
/// chunk; declared sizes are untrusted (IO-A2 step 2), so the counter is
/// bounded by the per-part ceiling, the declared size, and the ratio
/// ceiling, in that order. Hostile or truncated streams take the
/// malformed-member path, never a panic (IO-REQ-15).
fn inflate_member(
    data: &[u8],
    entry: &MemberEntry,
    limits: &OpcLimits,
) -> Result<Vec<u8>, ContainerError> {
    use miniz_oxide::inflate::stream::{inflate, InflateState};
    use miniz_oxide::{DataFormat, MZFlush, MZStatus};

    let ratio_ceiling = entry.compressed_size.saturating_mul(limits.max_part_ratio);
    let mut out: Vec<u8> = Vec::with_capacity(
        usize::try_from(entry.uncompressed_size.min(PREALLOC_CAP)).unwrap_or(PREALLOC_CAP as usize),
    );
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    let mut buf = [0u8; INFLATE_CHUNK];
    let mut consumed = 0usize;
    loop {
        let step = inflate(&mut state, &data[consumed..], &mut buf, MZFlush::None);
        consumed += step.bytes_consumed;
        out.extend_from_slice(&buf[..step.bytes_written]);

        let len = out.len() as u64;
        if len > limits.max_part_bytes {
            return Err(ContainerError::Resource {
                limit: "max_part_bytes",
            });
        }
        if len > entry.uncompressed_size {
            return Err(ContainerError::Resource {
                limit: "declared_size",
            });
        }
        if len > ratio_ceiling {
            return Err(ContainerError::Resource { limit: "max_ratio" });
        }

        match step.status {
            Ok(MZStatus::StreamEnd) => return Ok(out),
            Ok(_) => {
                if step.bytes_consumed == 0 && step.bytes_written == 0 {
                    // No progress and no end: the stream ran dry (truncated)
                    // or the state machine is stuck on hostile input.
                    return Err(ContainerError::MemberMalformed {
                        detail: "truncated deflate stream",
                    });
                }
            }
            Err(_) => {
                return Err(ContainerError::MemberMalformed {
                    detail: "hostile deflate stream",
                })
            }
        }
    }
}

/// The IO-A7 raw-copy read side: still-compressed member bytes exactly as
/// stored (method untouched — Stored stays Stored, Deflate stays whatever
/// bytes the original encoder produced), for the writer's clean-part path
/// (IO-REQ-6/7: clean parts stream back raw bytes, never decompress then
/// recompress). Same local-header consultation and ceiling as
/// `read_member_bytes`; the only difference is no inflate step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMemberBytes {
    pub bytes: Vec<u8>,
    pub notes: Vec<ContainerNote>,
}

pub fn read_member_raw_bytes(
    file: &[u8],
    entry: &MemberEntry,
    limits: &OpcLimits,
) -> Result<RawMemberBytes, ContainerError> {
    let (data, notes) = member_raw_slice(file, entry, limits)?;
    Ok(RawMemberBytes {
        bytes: data.to_vec(),
        notes,
    })
}

/// [`read_member_raw_bytes`] without the copy: the member's
/// still-compressed bytes where they lie in `file`, under the same
/// local-header consultation and the same ceiling, with the same notes.
/// For a reader that only needs to LOOK at them -- to compare one
/// package's member with another's, say -- and would otherwise copy every
/// picture in the document to do it.
///
/// # Errors
/// What [`read_member_raw_bytes`] returns.
pub fn member_raw_slice<'a>(
    file: &'a [u8],
    entry: &MemberEntry,
    limits: &OpcLimits,
) -> Result<(&'a [u8], Vec<ContainerNote>), ContainerError> {
    let (data_offset, notes) = consult_local_header(file, entry)?;
    if entry.compressed_size > limits.max_part_bytes {
        return Err(ContainerError::Resource {
            limit: "max_part_bytes",
        });
    }
    if entry.compressed_size > file.len() as u64 - data_offset as u64 {
        return Err(ContainerError::MemberMalformed {
            detail: "member data outside file",
        });
    }
    Ok((
        &file[data_offset..data_offset + entry.compressed_size as usize],
        notes,
    ))
}

/// The local-header consultation of IO-A5's extraction note: validate the
/// signature, compute the data offset (LH name/extra lengths — the only
/// facts the LH is trusted for), and collect LH/CD discrepancy notes.
fn consult_local_header(
    file: &[u8],
    entry: &MemberEntry,
) -> Result<(usize, Vec<ContainerNote>), ContainerError> {
    let malformed = |detail| Err(ContainerError::MemberMalformed { detail });
    let lho = usize::try_from(entry.local_header_offset)
        .ok()
        .filter(|&o| {
            o.checked_add(LOCAL_HEADER_LEN)
                .is_some_and(|e| e <= file.len())
        });
    let Some(lho) = lho else {
        return malformed("local header outside file");
    };
    let lh = &file[lho..lho + LOCAL_HEADER_LEN];
    if lh[..4] != LOCAL_HEADER_SIG {
        return malformed("bad local-header signature");
    }
    let flags = u16_at(lh, 6);
    let mut lh_compressed = u32_at(lh, 18) as u64;
    let mut lh_uncompressed = u32_at(lh, 22) as u64;
    let name_len = u16_at(lh, 26) as usize;
    let extra_len = u16_at(lh, 28) as usize;

    let name_end = lho + LOCAL_HEADER_LEN + name_len;
    let data_offset = name_end + extra_len;
    if data_offset > file.len() {
        return malformed("local header name/extra outside file");
    }

    let mut notes = Vec::new();
    let lh_name = &file[lho + LOCAL_HEADER_LEN..name_end];
    if lh_name != entry.name_raw.as_slice() {
        notes.push(ContainerNote::LhCdNameMismatch {
            lh_name: lh_name.to_vec(),
        });
    }

    // A ZIP64 LH stores 0xFFFFFFFF sentinels for either/both sizes with its
    // own extra field (0x0001) carrying the real 64-bit value(s) — APPNOTE
    // 4.5.3's local-header rule always writes both sizes together once
    // either is triggered (`writer.rs`'s own "ZIP64 output" section), so
    // this resolves exactly like the central-directory entry's own ZIP64
    // extra (`resolve_zip64_extra`, shared), just over the two fields a
    // local header actually has (no offset/disk-start slots here — those
    // are central-directory-only concepts). A sentinel that fails to
    // resolve (missing/short extra data) is left as `u32::MAX` and stays
    // covered by `matches_cd`'s forgiving fallback below, exactly as before
    // this resolution existed — resolving is strictly additive precision,
    // never a new way to fail closed on an honest-but-unusual LH.
    if extra_len > 0
        && (lh_compressed == u64::from(u32::MAX) || lh_uncompressed == u64::from(u32::MAX))
    {
        let extra = &file[name_end..data_offset];
        let mut fields = [lh_uncompressed, lh_compressed];
        resolve_zip64_extra(extra, &mut fields);
        [lh_uncompressed, lh_compressed] = fields;
    }

    let descriptor_convention =
        flags & FLAG_DATA_DESCRIPTOR != 0 && lh_compressed == 0 && lh_uncompressed == 0;
    // Post-resolution, an unresolved sentinel (`u32::MAX`) is still treated
    // as "not a discrepancy" — the same tolerance this check has always had
    // — but a *resolved* value is now compared for real, so a LH whose
    // ZIP64 extra genuinely disagrees with the CD's own (already-resolved)
    // size is no longer waved through just because it wore a sentinel.
    let matches_cd = |lh_v: u64, cd_v: u64| lh_v == cd_v || lh_v == u64::from(u32::MAX);
    if !descriptor_convention
        && (!matches_cd(lh_compressed, entry.compressed_size)
            || !matches_cd(lh_uncompressed, entry.uncompressed_size))
    {
        notes.push(ContainerNote::LhCdSizeMismatch {
            lh_compressed,
            lh_uncompressed,
        });
    }
    Ok((data_offset, notes))
}

/// IO-A3 + the EOCD scan + IO-A5 CD walk. See module docs for scope.
pub fn read_inventory(bytes: &[u8], limits: &OpcLimits) -> Result<PartInventory, ContainerError> {
    // IO-A3: encrypted-envelope detection before any ZIP interpretation.
    if bytes.len() >= 8 && bytes[..8] == CFB_SIG {
        return Err(ContainerError::Encrypted);
    }

    let eocd = scan_tail_for_eocd(bytes, limits)?;
    walk_central_directory(bytes, &eocd, limits)
}

/// Backward scan for the EOCD within the last `max_eocd_scan` bytes.
/// Candidates are validated for self-consistency (CD lands inside the file,
/// entry count sane); the scan runs backward from EOF, so the first hit that
/// validates is the *last* valid candidate in the file — the fake-EOCD-in-
/// comment disambiguation SPEC-03 pins.
fn scan_tail_for_eocd(bytes: &[u8], limits: &OpcLimits) -> Result<Eocd, ContainerError> {
    let scan_len = usize::min(bytes.len(), limits.max_eocd_scan);
    let not_opc = |detail| {
        Err(ContainerError::NotOpc {
            detail,
            scanned_tail_bytes: scan_len,
        })
    };
    if bytes.len() < EOCD_LEN {
        return not_opc("no end-of-central-directory");
    }
    let scan_start = bytes.len() - scan_len;
    let mut pos = bytes.len() - EOCD_LEN;
    loop {
        if bytes[pos..pos + 4] == EOCD_SIG {
            if let Some(mut eocd) = validate_eocd(bytes, pos)? {
                eocd.comment = capture_eocd_comment(bytes, pos);
                return Ok(eocd);
            }
        }
        if pos == scan_start {
            return not_opc("no end-of-central-directory");
        }
        pos -= 1;
    }
}

/// The classic EOCD record's own comment field, starting right after the
/// fixed 22-byte record at `eocd_pos` (SPEC-03 "ZIP writer settings (pinned
/// table)": "archive comment: none; original comment preserved on
/// round-trip"). Present regardless of whether this EOCD needed the ZIP64
/// locator/record — those precede the classic EOCD in the file, they never
/// replace it, and the comment is a classic-EOCD-only concept (APPNOTE has
/// no ZIP64 comment field).
///
/// The declared 16-bit length (offset 20 of the record) is trusted here —
/// unlike the CD size/offset/entry-count fields elsewhere in this module,
/// which are cross-checked for self-consistency before anything relies on
/// them — because a comment length can never smuggle a resource-exhaustion
/// amount of work: it is a `u16`, so at most 65,535 bytes, already far
/// below every ceiling this reader enforces elsewhere (`OpcLimits::
/// max_member_name_len` alone is 1,024, and a whole part's ceiling is
/// measured in GiB). Clamped to whatever bytes are actually present so a
/// truncated tail or an honestly-wrong length can never read past `bytes`'
/// end (IO-REQ-15: never panic on any input, hostile or merely malformed).
fn capture_eocd_comment(bytes: &[u8], eocd_pos: usize) -> Vec<u8> {
    let rec = &bytes[eocd_pos..eocd_pos + EOCD_LEN];
    let declared_len = u16_at(rec, 20) as usize;
    let start = eocd_pos + EOCD_LEN;
    let available = bytes.len().saturating_sub(start);
    let len = declared_len.min(available);
    bytes[start..start + len].to_vec()
}

/// Self-consistency check of one EOCD candidate at `pos`; resolves ZIP64
/// sentinels through the locator when present. `Ok(None)` = candidate
/// invalid, keep scanning.
fn validate_eocd(bytes: &[u8], pos: usize) -> Result<Option<Eocd>, ContainerError> {
    let rec = &bytes[pos..pos + EOCD_LEN];
    let entries_total = u16_at(rec, 10) as u64;
    let cd_size = u32_at(rec, 12) as u64;
    let cd_offset = u32_at(rec, 16) as u64;

    let needs_zip64 = entries_total == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF;
    if needs_zip64 {
        return read_zip64_eocd(bytes, pos);
    }

    // CD must land inside the file, ending at or before this EOCD.
    if cd_offset.saturating_add(cd_size) > pos as u64 {
        return Ok(None);
    }
    // Sanity: each CD entry occupies at least its fixed header.
    if entries_total.saturating_mul(CD_ENTRY_LEN as u64) > cd_size {
        return Ok(None);
    }
    Ok(Some(Eocd {
        entries_total,
        cd_offset,
        cd_size,
        comment: Vec::new(),
    }))
}

/// ZIP64 EOCD locator (fixed offset preceding a validated EOCD) + record.
fn read_zip64_eocd(bytes: &[u8], eocd_pos: usize) -> Result<Option<Eocd>, ContainerError> {
    if eocd_pos < ZIP64_LOCATOR_LEN {
        return Ok(None);
    }
    let loc_pos = eocd_pos - ZIP64_LOCATOR_LEN;
    let loc = &bytes[loc_pos..eocd_pos];
    if loc[..4] != ZIP64_LOCATOR_SIG {
        return Ok(None);
    }
    let rec_offset = u64_at(loc, 8);
    let rec_end = rec_offset.saturating_add(ZIP64_EOCD_MIN_LEN as u64);
    if rec_end > loc_pos as u64 {
        return Ok(None);
    }
    let rec_pos = rec_offset as usize;
    let rec = &bytes[rec_pos..rec_pos + ZIP64_EOCD_MIN_LEN];
    if rec[..4] != ZIP64_EOCD_SIG {
        return Ok(None);
    }
    let entries_total = u64_at(rec, 32);
    let cd_size = u64_at(rec, 40);
    let cd_offset = u64_at(rec, 48);
    if cd_offset.saturating_add(cd_size) > rec_pos as u64 {
        return Ok(None);
    }
    if entries_total.saturating_mul(CD_ENTRY_LEN as u64) > cd_size {
        return Ok(None);
    }
    Ok(Some(Eocd {
        entries_total,
        cd_offset,
        cd_size,
        comment: Vec::new(),
    }))
}

/// IO-A5 central-directory walk: names/sizes from the CD (authoritative),
/// traversal quarantine, ceilings; CD order preserved as member order.
fn walk_central_directory(
    bytes: &[u8],
    eocd: &Eocd,
    limits: &OpcLimits,
) -> Result<PartInventory, ContainerError> {
    let cd_end = (eocd.cd_offset + eocd.cd_size) as usize;
    let mut cursor = eocd.cd_offset as usize;
    let mut members = Vec::new();
    // IO-A2 step 1: sum declared uncompressed sizes; breach aborts
    // E_RESOURCE before any member is inflated (the "5 GB deck" edge row).
    let mut total_declared: u64 = 0;

    for _ in 0..eocd.entries_total {
        if members.len() as u64 >= limits.max_parts {
            return Err(ContainerError::Resource { limit: "max_parts" });
        }
        if cursor + CD_ENTRY_LEN > cd_end {
            return Err(ContainerError::NotOpc {
                detail: "central directory truncated",
                scanned_tail_bytes: 0,
            });
        }
        let e = &bytes[cursor..cursor + CD_ENTRY_LEN];
        if e[..4] != CD_ENTRY_SIG {
            return Err(ContainerError::NotOpc {
                detail: "bad central-directory entry signature",
                scanned_tail_bytes: 0,
            });
        }
        let method = u16_at(e, 10);
        let crc32 = u32_at(e, 16);
        let mut compressed_size = u32_at(e, 20) as u64;
        let mut uncompressed_size = u32_at(e, 24) as u64;
        let name_len = u16_at(e, 28) as usize;
        let extra_len = u16_at(e, 30) as usize;
        let comment_len = u16_at(e, 32) as usize;
        let mut local_header_offset = u32_at(e, 42) as u64;

        if name_len > limits.max_member_name_len {
            return Err(ContainerError::Resource {
                limit: "max_member_name_len",
            });
        }
        let row_end = cursor + CD_ENTRY_LEN + name_len + extra_len + comment_len;
        if row_end > cd_end {
            return Err(ContainerError::NotOpc {
                detail: "central directory truncated",
                scanned_tail_bytes: 0,
            });
        }
        let name_raw = bytes[cursor + CD_ENTRY_LEN..cursor + CD_ENTRY_LEN + name_len].to_vec();

        // ZIP64 extra field 0x0001: sentinel fields, in spec order.
        if uncompressed_size == 0xFFFF_FFFF
            || compressed_size == 0xFFFF_FFFF
            || local_header_offset == 0xFFFF_FFFF
        {
            let extra = &bytes
                [cursor + CD_ENTRY_LEN + name_len..cursor + CD_ENTRY_LEN + name_len + extra_len];
            let mut fields = [uncompressed_size, compressed_size, local_header_offset];
            resolve_zip64_extra(extra, &mut fields);
            [uncompressed_size, compressed_size, local_header_offset] = fields;
        }

        total_declared = total_declared.saturating_add(uncompressed_size);
        if total_declared > limits.max_total_inflated {
            return Err(ContainerError::Resource {
                limit: "max_total_inflated",
            });
        }

        members.push(MemberEntry {
            quarantine: quarantine_reason(&name_raw),
            name_raw,
            method,
            crc32,
            compressed_size,
            uncompressed_size,
            local_header_offset,
        });
        cursor = row_end;
    }

    Ok(PartInventory {
        members,
        comment: eocd.comment.clone(),
    })
}

/// The `check(e.name)` step of IO-A5: names that must never act as part
/// names or filesystem paths. The entry itself stays in the inventory.
fn quarantine_reason(name: &[u8]) -> Option<QuarantineReason> {
    if name.contains(&b'\\') {
        return Some(QuarantineReason::Backslash);
    }
    let name = match core::str::from_utf8(name) {
        Ok(n) => n,
        Err(_) => return Some(QuarantineReason::NotUtf8),
    };
    if name.starts_with('/') {
        return Some(QuarantineReason::AbsolutePath);
    }
    if name.is_empty() {
        return Some(QuarantineReason::EmptySegment);
    }
    // SEC-REQ-3 "no drive/UNC forms": a single ASCII letter immediately
    // followed by `:` at the very start of the name is the Windows
    // drive-letter form, whether drive-absolute ("C:/Windows/win.ini") or
    // drive-relative ("C:secret.txt" — resolves against that drive's CWD).
    // OPC part names never legitimately start this way (no colon appears
    // anywhere in the ECMA-376 part-name grammar), so any name shaped like
    // one is quarantined before it can be handed to a host filesystem API
    // that might reinterpret it. Checked on `chars()` (post-UTF-8-decode)
    // rather than bytes so a multi-byte lead character can never
    // false-positive by having `:` as one of its continuation bytes.
    let mut leading = name.chars();
    if let (Some(first), Some(':')) = (leading.next(), leading.next()) {
        if first.is_ascii_alphabetic() {
            return Some(QuarantineReason::DriveLetter);
        }
    }
    for segment in name.split('/') {
        match segment {
            "" => return Some(QuarantineReason::EmptySegment),
            "." | ".." => return Some(QuarantineReason::DotSegment),
            _ => {}
        }
    }
    None
}
