//! Minimal, dependency-free ZIP/OPC container writer + reader, backing
//! CO-REQ-9's synthetic fixture generator.
//!
//! Kept hand-rolled for the same reason every other module in this crate
//! is (see `sha256.rs`'s doc comment): a `.pptx` is just a ZIP/OPC
//! package, and this crate's whole design point is producing one without
//! reaching for a third-party zip crate (which, per this project's
//! standing dependency-intake rule, would need its own written intake
//! record before landing here even though the engine workspace already
//! has its own independent hand-rolled reader at
//! `crates/xenon-opc/src/container.rs`).
//!
//! Deliberately narrow: only the **Stored** (method 0, no compression)
//! member format is written or read. That is a fully valid ZIP member
//! encoding -- `crates/xenon-opc/src/container.rs`'s own reader supports
//! it explicitly (`METHOD_STORED`) -- and it keeps this writer free of a
//! hand-rolled Deflate encoder, which CO-REQ-9's determinism requirement
//! does not need (Store is exactly as deterministic as Deflate, just
//! larger on disk). No ZIP64, no data descriptors, no per-entry extra
//! fields, no archive comment: every fixture this generator produces is
//! far below the 4 GiB / 65,535-entry ZIP64 thresholds.
//!
//! Byte layout follows the published ZIP spec (PKWARE APPNOTE.TXT) local
//! file header / central directory header / end-of-central-directory
//! record fields exactly, cross-checked against
//! `crates/xenon-opc/src/container.rs`'s own field offsets and signature
//! constants while writing this module (that reader is the actual code
//! this generator's output must satisfy).

const LOCAL_HEADER_SIG: u32 = 0x0403_4B50;
const CD_ENTRY_SIG: u32 = 0x0201_4B50;
const EOCD_SIG: u32 = 0x0605_4B50;
const METHOD_STORED: u16 = 0;
const VERSION_NEEDED: u16 = 20;
const VERSION_MADE_BY: u16 = 20;
/// A fixed DOS date (1980-01-01, the DOS-epoch minimum representable date;
/// `0x0000` is not a valid DOS date -- day/month 0 is out of range) and a
/// fixed DOS time (midnight). Deliberately **not** `SystemTime::now()`:
/// CO-REQ-9 requires "same seed => byte-identical fixture", and a
/// wall-clock timestamp would make every fixture unique regardless of
/// seed. Every fixture this generator ever produces carries this same
/// constant timestamp, on purpose.
const FIXED_DOS_TIME: u16 = 0x0000;
const FIXED_DOS_DATE: u16 = 0x0021;

use crate::crc32::crc32;

/// One member to place in the ZIP/OPC package: an OPC part name (e.g.
/// `"ppt/presentation.xml"`, no leading slash -- ZIP member names are
/// package-relative) and its raw bytes.
#[derive(Debug, Clone)]
pub struct ZipEntry {
    pub name: String,
    pub data: Vec<u8>,
}

impl ZipEntry {
    pub fn new(name: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        ZipEntry {
            name: name.into(),
            data: data.into(),
        }
    }
}

/// Writes `entries` as a Stored-only ZIP/OPC package, in the given order
/// (member order is preserved end to end -- local headers, central
/// directory rows, and therefore `read_zip`'s own output all iterate in
/// exactly the order `entries` was given).
///
/// Returns `Err` if two entries share the same `name`: a naive writer
/// would silently emit two same-named ZIP members (a real, previously
/// observed ad hoc packaging bug class -- a hostile *or merely buggy*
/// package where one part name resolves to two different byte blobs
/// depending on which reader picks which central-directory row). Refusing
/// this outright, rather than silently letting the later entry "win" in
/// the central directory while the earlier entry's bytes still occupy
/// space in the file, is this module's own instance of the
/// "overwriting-an-already-populated-value" bug class this project's
/// standing rules call out.
pub fn write_zip(entries: &[ZipEntry]) -> Result<Vec<u8>, String> {
    let mut seen: Vec<&str> = Vec::with_capacity(entries.len());
    for e in entries {
        if seen.contains(&e.name.as_str()) {
            return Err(format!("duplicate ZIP member name: {:?}", e.name));
        }
        seen.push(&e.name);
    }

    let mut out = Vec::new();
    // (name, crc, size, local_header_offset) for the central directory pass.
    let mut cd_rows: Vec<(&str, u32, u32, u32)> = Vec::with_capacity(entries.len());

    for e in entries {
        let offset = out.len() as u32;
        let crc = crc32(&e.data);
        let size = e.data.len() as u32;
        let name_bytes = e.name.as_bytes();

        out.extend_from_slice(&LOCAL_HEADER_SIG.to_le_bytes());
        out.extend_from_slice(&VERSION_NEEDED.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // general purpose flag
        out.extend_from_slice(&METHOD_STORED.to_le_bytes());
        out.extend_from_slice(&FIXED_DOS_TIME.to_le_bytes());
        out.extend_from_slice(&FIXED_DOS_DATE.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes()); // compressed size == uncompressed (Stored)
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra field length
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&e.data);

        cd_rows.push((e.name.as_str(), crc, size, offset));
    }

    let cd_start = out.len() as u32;
    for (name, crc, size, offset) in &cd_rows {
        let name_bytes = name.as_bytes();
        out.extend_from_slice(&CD_ENTRY_SIG.to_le_bytes());
        out.extend_from_slice(&VERSION_MADE_BY.to_le_bytes());
        out.extend_from_slice(&VERSION_NEEDED.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // general purpose flag
        out.extend_from_slice(&METHOD_STORED.to_le_bytes());
        out.extend_from_slice(&FIXED_DOS_TIME.to_le_bytes());
        out.extend_from_slice(&FIXED_DOS_DATE.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra field length
        out.extend_from_slice(&0u16.to_le_bytes()); // comment length
        out.extend_from_slice(&0u16.to_le_bytes()); // disk number start
        out.extend_from_slice(&0u16.to_le_bytes()); // internal file attrs
        out.extend_from_slice(&0u32.to_le_bytes()); // external file attrs
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(name_bytes);
    }
    let cd_size = out.len() as u32 - cd_start;

    out.extend_from_slice(&EOCD_SIG.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment length

    Ok(out)
}

/// Reads back a package `write_zip` produced (Stored members only),
/// returning `(name, data)` pairs in central-directory order -- which is
/// member-insertion order for anything this module itself wrote. This is
/// deliberately **not** a general-purpose ZIP reader (no Deflate, no
/// ZIP64, no quarantine/discrepancy handling): it exists to let this
/// crate's own tests prove `write_zip`'s output round-trips correctly,
/// the same purpose `manifest.rs`'s tests use `json::parse` for.
pub fn read_zip(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    if bytes.len() < 22 {
        return Err("file too short to contain an EOCD record".to_string());
    }
    let mut eocd_pos = None;
    let scan_floor = bytes.len().saturating_sub(66_560);
    let mut pos = bytes.len() - 22;
    loop {
        if u32_at(bytes, pos)? == EOCD_SIG {
            eocd_pos = Some(pos);
            break;
        }
        if pos == scan_floor {
            break;
        }
        pos -= 1;
    }
    let eocd_pos = eocd_pos.ok_or("no end-of-central-directory record found")?;

    let entry_count = u16_at(bytes, eocd_pos + 10)? as usize;
    let cd_offset = u32_at(bytes, eocd_pos + 16)? as usize;

    let mut out = Vec::with_capacity(entry_count);
    let mut cursor = cd_offset;
    for _ in 0..entry_count {
        if u32_at(bytes, cursor)? != CD_ENTRY_SIG {
            return Err(format!("bad central-directory signature at {cursor}"));
        }
        let method = u16_at(bytes, cursor + 10)?;
        let crc = u32_at(bytes, cursor + 16)?;
        let comp_size = u32_at(bytes, cursor + 20)? as usize;
        let uncomp_size = u32_at(bytes, cursor + 24)? as usize;
        let name_len = u16_at(bytes, cursor + 28)? as usize;
        let extra_len = u16_at(bytes, cursor + 30)? as usize;
        let comment_len = u16_at(bytes, cursor + 32)? as usize;
        let lh_offset = u32_at(bytes, cursor + 42)? as usize;
        let name_start = cursor + 46;
        let name_bytes = slice_at(bytes, name_start, name_len)?;
        let name = String::from_utf8(name_bytes.to_vec())
            .map_err(|_| format!("non-UTF-8 member name at {cursor}"))?;

        if method != METHOD_STORED {
            return Err(format!(
                "member {name:?}: unsupported compression method {method} (this reader only \
                 handles Stored, matching what write_zip ever produces)"
            ));
        }
        if comp_size != uncomp_size {
            return Err(format!(
                "member {name:?}: Stored member with mismatched compressed/uncompressed sizes"
            ));
        }

        // Local header: only trusted for locating the data start (name/extra
        // lengths), matching xenon-opc's own "CD stays authoritative"
        // convention -- see crates/xenon-opc/src/container.rs.
        if u32_at(bytes, lh_offset)? != LOCAL_HEADER_SIG {
            return Err(format!("member {name:?}: bad local-header signature"));
        }
        let lh_name_len = u16_at(bytes, lh_offset + 26)? as usize;
        let lh_extra_len = u16_at(bytes, lh_offset + 28)? as usize;
        let data_start = lh_offset + 30 + lh_name_len + lh_extra_len;
        let data = slice_at(bytes, data_start, comp_size)?;

        if crc32(data) != crc {
            return Err(format!("member {name:?}: CRC-32 mismatch"));
        }

        out.push((name, data.to_vec()));
        cursor = name_start + name_len + extra_len + comment_len;
    }
    Ok(out)
}

fn slice_at(bytes: &[u8], start: usize, len: usize) -> Result<&[u8], String> {
    bytes.get(start..start + len).ok_or_else(|| {
        format!(
            "range {start}..{} out of bounds ({} bytes)",
            start + len,
            bytes.len()
        )
    })
}

fn u16_at(bytes: &[u8], pos: usize) -> Result<u16, String> {
    let s = slice_at(bytes, pos, 2)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(bytes: &[u8], pos: usize) -> Result<u32, String> {
    let s = slice_at(bytes, pos, 4)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_a_small_package() {
        let entries = vec![
            ZipEntry::new("[Content_Types].xml", b"<Types/>".to_vec()),
            ZipEntry::new("ppt/presentation.xml", b"<p:presentation/>".to_vec()),
        ];
        let bytes = write_zip(&entries).unwrap();
        // A real ZIP signature at the very start -- this is what makes the
        // output openable by any ZIP-aware tool, not just our own reader.
        assert_eq!(&bytes[0..4], &[0x50, 0x4B, 0x03, 0x04]);
        let read_back = read_zip(&bytes).unwrap();
        assert_eq!(read_back.len(), 2);
        assert_eq!(read_back[0].0, "[Content_Types].xml");
        assert_eq!(read_back[0].1, b"<Types/>");
        assert_eq!(read_back[1].0, "ppt/presentation.xml");
        assert_eq!(read_back[1].1, b"<p:presentation/>");
    }

    #[test]
    fn preserves_member_order_not_just_membership() {
        // Order/structure, not just presence: central-directory order must
        // equal insertion order (CO-REQ-9's generator relies on this to
        // put `[Content_Types].xml` and `_rels/.rels` first, as real OPC
        // packages conventionally do).
        let entries = vec![
            ZipEntry::new("z_last.xml", b"z".to_vec()),
            ZipEntry::new("a_first.xml", b"a".to_vec()),
            ZipEntry::new("m_middle.xml", b"m".to_vec()),
        ];
        let bytes = write_zip(&entries).unwrap();
        let read_back = read_zip(&bytes).unwrap();
        let names: Vec<&str> = read_back.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["z_last.xml", "a_first.xml", "m_middle.xml"]);
    }

    #[test]
    fn rejects_duplicate_member_names() {
        let entries = vec![
            ZipEntry::new("ppt/slides/slide1.xml", b"one".to_vec()),
            ZipEntry::new("ppt/slides/slide1.xml", b"two".to_vec()),
        ];
        let err = write_zip(&entries).unwrap_err();
        assert!(err.contains("duplicate"), "{err}");
        assert!(err.contains("slide1.xml"), "{err}");
    }

    #[test]
    fn same_input_produces_byte_identical_output() {
        let entries = vec![ZipEntry::new("a.xml", b"hello".to_vec())];
        let a = write_zip(&entries).unwrap();
        let b = write_zip(&entries).unwrap();
        assert_eq!(a, b, "no wall-clock timestamp may leak into the output");
    }

    #[test]
    fn empty_package_round_trips() {
        let bytes = write_zip(&[]).unwrap();
        let read_back = read_zip(&bytes).unwrap();
        assert!(read_back.is_empty());
    }

    #[test]
    fn detects_corrupted_data_via_crc() {
        let entries = vec![ZipEntry::new("a.xml", b"hello".to_vec())];
        let mut bytes = write_zip(&entries).unwrap();
        // Flip a byte inside the stored data region (right after the 30-byte
        // local header + 5-byte name "a.xml").
        let data_pos = 30 + 5;
        bytes[data_pos] ^= 0xFF;
        let err = read_zip(&bytes).unwrap_err();
        assert!(err.contains("CRC-32 mismatch"), "{err}");
    }
}
