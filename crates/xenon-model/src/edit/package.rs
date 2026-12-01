//! Putting an edited part (or several) back into the package, and the
//! small relationship helpers that go with it.

use super::error::EditError;
use super::slide_add::find_part_entry;
use crate::rels;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_raw_bytes, OpcLimits, PartInventory};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// Reassemble a whole `.pptx` ZIP with exactly one part's bytes replaced —
/// the shared reassembly tail both [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize) and
/// [`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize) use: the edited part freshly
/// Deflate-6-compressed ([`compress_member`]), every other part
/// **raw-copied at the ZIP-member level** (original compressed bytes,
/// method, and CRC32 untouched — [`read_member_raw_bytes`], the same
/// IO-REQ-7 clean-part rule `xenon_opc::writer::reserialize_unedited`
/// already follows), in the original member order
/// ([`xenon_opc::container::read_inventory`]'s own central-directory
/// order, IO-INV-5). Factored out once both entry points needed the exact
/// same tail, rather than duplicated a second time.
pub(super) fn reassemble_with_edited_part(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    part_name: &str,
    new_part_bytes: &[u8],
) -> Result<Vec<u8>, EditError> {
    let mut members = Vec::with_capacity(inventory.members.len());
    for entry in &inventory.members {
        if entry.part_name().as_deref() == Some(part_name) {
            members.push(compress_member(entry.name_raw.clone(), new_part_bytes));
        } else {
            let raw = read_member_raw_bytes(pptx_bytes, entry, opc_limits)?;
            members.push(RawMember {
                name: entry.name_raw.clone(),
                method: entry.method,
                crc32: entry.crc32,
                compressed: raw.bytes,
                uncompressed_size: entry.uncompressed_size,
            });
        }
    }
    Ok(write_zip(&members)?)
}

/// A minimal, schema-valid, brand-new `.rels` part body carrying no
/// relationships yet -- [`set_run_hyperlink_and_reserialize`](super::hyperlink::set_run_hyperlink_and_reserialize)'s own base
/// case when the target part has no `.rels` member in the package at all
/// (OPC's own "a part with zero relationships may omit its own `.rels`
/// part entirely" convention). No `[Content_Types].xml` edit is needed
/// alongside a freshly-created one: every real `corpus/00_smoke/*.pptx`
/// fixture's own `[Content_Types].xml` already carries a package-wide
/// `<Default Extension="rels" .../>` covering every `.rels`-suffixed
/// member regardless of which part it belongs to (confirmed by reading a
/// real fixture directly before writing this primitive, not assumed).
pub(super) const EMPTY_RELS_XML: &[u8] =
    br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"#;

/// Mints a fresh, collision-free relationship id for a `.rels` part whose
/// existing rows are `rows` -- the OOXML-conventional `rId{N}` scheme
/// every real authoring tool uses (not itself REQUIRED by OPC, which only
/// requires `Id` to be unique per `.rels` part -- ECMA-376 Part 2 -- but
/// universal in practice, and the only scheme this crate's own reader
/// special-cases nowhere, so there is no reason to deviate): scans every
/// existing `Id` matching exactly `rId` followed by one or more ASCII
/// digits, takes the largest such N, and returns `rId{N+1}` -- `rId1` when
/// no existing row matches that shape at all (an empty `rows`, or a
/// `.rels` part whose own ids happen to use some other convention
/// entirely -- a collision with a non-conventional existing id spelled
/// some other way is structurally impossible, since this scan's own
/// lexical match is exact).
///
/// `saturating_add`, not a bare `+1` -- REL-REQ-5 (never panic on
/// adversarial/malformed input), the identical defensive posture this
/// module's own [`mint_next_slide_number`](super::slide_add::mint_next_slide_number)/[`max_sldid`](super::slide_add::max_sldid)/
/// [`max_numeric_rid`](super::slide_add::max_numeric_rid)'s own call site already take for the structurally
/// identical "mint the next N" computation one cluster over. Reachable: an
/// adversarially-crafted (never PowerPoint-authored, but not OPC-illegal --
/// `Id` is only constrained to be a unique `xsd:ID` token) `.rels` row with
/// `Id="rId18446744073709551615"` (`u64::MAX`) previously panicked this
/// function with "attempt to add with overflow" on any debug/
/// overflow-checks build, confirmed via a throwaway repro against the real
/// public entry point before writing this fix, not assumed. Saturating
/// instead means that one specific, already-pathological input (`max_seen
/// == u64::MAX` exactly) mints a NON-fresh id equal to the existing one --
/// a real but honestly-inferior-to-panicking fallback, and one call so
/// far outside any real authored file's reach (a 20-ASCII-digit relationship
/// id) that this crate's read side would need its own dedicated ceiling to
/// ever improve on, out of scope for this fix.
pub(super) fn mint_fresh_relationship_id(rows: &[rels::RawRel]) -> String {
    let max_seen = rows
        .iter()
        .filter_map(|r| r.id.strip_prefix("rId"))
        .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|digits| digits.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    format!("rId{}", max_seen.saturating_add(1))
}

/// Reassemble a whole `.pptx` ZIP with the given parts replaced OR (when
/// no existing member matches) ADDED as brand-new members -- the plural
/// generalization of [`reassemble_with_edited_part`] that
/// [`set_run_hyperlink_and_reserialize`](super::hyperlink::set_run_hyperlink_and_reserialize) needs since it may touch up to
/// two parts in one call (the target slide part, always; its own `.rels`
/// part, whenever this edit minted or pruned a relationship -- see that
/// function's own doc comment). Every part named in `edits` is freshly
/// Deflate-6-compressed ([`compress_member`]); every other existing
/// member is **raw-copied at the ZIP-member level**, unchanged from
/// [`reassemble_with_edited_part`]'s own IO-REQ-7 clean-part rule. A
/// member in `edits` with NO matching existing inventory entry is
/// appended as a brand-new ZIP member after every pre-existing one, in
/// the order given in `edits` -- `xenon_opc::writer::write_zip`'s own
/// documented "original slots, then any new parts" member-order
/// convention (that module's own doc comment).
/// Replace several existing parts whole, in one write: what a deck-wide
/// restyle (`set_theme`) comes to. Each is `(part, bytes, root path)`, and
/// each is declared in the changeset at its root, because any of it may
/// have changed. No new part can be made this way.
///
/// # Errors
/// A named part that is not in the package, or bytes that do not parse.
pub fn replace_parts_and_reserialize_recording(
    pptx_bytes: &[u8],
    parts: &[(&str, &[u8], &str)],
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let mut changeset = ChangeSet::new();
    let mut edits: Vec<(&str, &[u8])> = Vec::new();
    for &(name, bytes, path) in parts {
        if find_part_entry(&inventory, name).is_none() {
            return Err(EditError::PartNotFound {
                name: name.to_string(),
            });
        }
        RawTree::parse(bytes, &XmlLimits::default())?;
        changeset.record_touch(name, Some(path.to_string()))?;
        edits.push((name, bytes));
    }
    let out = reassemble_with_edited_parts(pptx_bytes, &inventory, &opc_limits, &edits)?;
    Ok((out, changeset))
}

pub(super) fn reassemble_with_edited_parts(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    edits: &[(&str, &[u8])],
) -> Result<Vec<u8>, EditError> {
    let mut matched = vec![false; edits.len()];
    let mut members = Vec::with_capacity(inventory.members.len() + edits.len());
    for entry in &inventory.members {
        let hit = entry
            .part_name()
            .and_then(|name| edits.iter().position(|(n, _)| *n == name));
        if let Some(i) = hit {
            matched[i] = true;
            members.push(compress_member(entry.name_raw.clone(), edits[i].1));
        } else {
            let raw = read_member_raw_bytes(pptx_bytes, entry, opc_limits)?;
            members.push(RawMember {
                name: entry.name_raw.clone(),
                method: entry.method,
                crc32: entry.crc32,
                compressed: raw.bytes,
                uncompressed_size: entry.uncompressed_size,
            });
        }
    }
    for (i, (name, bytes)) in edits.iter().enumerate() {
        if !matched[i] {
            let zip_name = name.trim_start_matches('/').as_bytes().to_vec();
            members.push(compress_member(zip_name, bytes));
        }
    }
    Ok(write_zip(&members)?)
}
