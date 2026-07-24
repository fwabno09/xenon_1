//! IO-A3 + IO-A5: the container's first read, precisely (SPEC-03 §"EOCD
//! scan" and §"Container algorithms").
//!
//! Scope of this W2 slice: `read_inventory` produces the `PartInventory`
//! (member names, methods, sizes, CRCs, offsets, quarantine flags) in
//! central-directory order. The CD is authoritative for names/sizes
//! (SPEC-03 §"ZIP local-header vs central-directory discrepancies"); local
//! headers are consulted per-entry at extraction, which is not implemented
//! until the inflate dependency intake (declared sizes stay untrusted then,
//! IO-A6 ratio ceilings).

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
}

impl Default for OpcLimits {
    fn default() -> Self {
        OpcLimits {
            max_parts: 65_536,
            max_member_name_len: 1024,
            max_eocd_scan: 66_560,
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
    /// A container ceiling was breached before any inflation (IO-A2/IO-A5).
    Resource { limit: &'static str },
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
}

impl PartInventory {
    /// Byte-exact member lookup by stored name (no normalization — callers
    /// wanting part semantics go through `MemberEntry::part_name`).
    pub fn contains_member(&self, name: &str) -> bool {
        self.members.iter().any(|m| m.name_raw == name.as_bytes())
    }
}

const CFB_SIG: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const EOCD_SIG: [u8; 4] = [b'P', b'K', 0x05, 0x06];
const EOCD_LEN: usize = 22;
const CD_ENTRY_SIG: [u8; 4] = [b'P', b'K', 0x01, 0x02];
const CD_ENTRY_LEN: usize = 46;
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

struct Eocd {
    entries_total: u64,
    cd_offset: u64,
    cd_size: u64,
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
            if let Some(eocd) = validate_eocd(bytes, pos)? {
                return Ok(eocd);
            }
        }
        if pos == scan_start {
            return not_opc("no end-of-central-directory");
        }
        pos -= 1;
    }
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
            let mut i = 0;
            while i + 4 <= extra.len() {
                let id = u16_at(extra, i);
                let size = u16_at(extra, i + 2) as usize;
                let data_end = i + 4 + size;
                if data_end > extra.len() {
                    break;
                }
                if id == 0x0001 {
                    let data = &extra[i + 4..data_end];
                    let mut j = 0;
                    for field in [
                        &mut uncompressed_size,
                        &mut compressed_size,
                        &mut local_header_offset,
                    ] {
                        if *field == 0xFFFF_FFFF && j + 8 <= data.len() {
                            *field = u64_at(data, j);
                            j += 8;
                        }
                    }
                }
                i = data_end;
            }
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

    Ok(PartInventory { members })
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
    for segment in name.split('/') {
        match segment {
            "" => return Some(QuarantineReason::EmptySegment),
            "." | ".." => return Some(QuarantineReason::DotSegment),
            _ => {}
        }
    }
    None
}
