//! Slide-level edit paths: the slide size, whether a slide is shown, and
//! its name.

use super::error::EditError;
use super::notes::open_part_tree;
use super::package::reassemble_with_edited_part;
use super::slide_add::{find_child_by_local_name, find_part_entry};
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// The slide sizes PowerPoint itself writes, and the `p:sldSz@type` it
/// writes with each — **asked of the application, not recalled.**
///
/// Produced by setting `PageSetup.SlideSize` to every `ppSlideSizeType`
/// in turn, saving, and reading `@cx`/`@cy`/`@type` back out of
/// `ppt/presentation.xml`. Three things came out of that which a table
/// written from memory would have got wrong:
///
/// 1. **The modern widescreen default writes NO `@type` at all.**
///    13⅓ × 7½ inches (12192000 × 6858000) is what a new deck gets, and
///    PowerPoint leaves the attribute off entirely rather than calling
///    it `custom`.
/// 2. **`screen16x9` is a DIFFERENT size** — 9144000 × 5143500, the
///    legacy 10 × 5.625 inch one. The two 16:9 sizes are not the same
///    deck.
/// 3. **The mapping is not a function.** `screen4x3`, `letter` and
///    `overhead` all write 9144000 × 6858000, so a type cannot be
///    derived from the dimensions. That is why
///    [`set_slide_size_and_reserialize_recording`] takes the type from
///    the caller and removes the attribute when none is given, rather
///    than guessing one.
///
/// Ordered as a menu would present them: the two screen ratios first.
pub const SLIDE_SIZE_PRESETS: &[(&str, Option<&str>, i64, i64)] = &[
    ("widescreen", None, 12_192_000, 6_858_000),
    ("standard", Some("screen4x3"), 9_144_000, 6_858_000),
    ("screen16x9", Some("screen16x9"), 9_144_000, 5_143_500),
    ("screen16x10", Some("screen16x10"), 9_144_000, 5_715_000),
    ("letter", Some("letter"), 9_144_000, 6_858_000),
    ("A3", Some("A3"), 12_801_600, 9_601_200),
    ("A4", Some("A4"), 9_906_000, 6_858_000),
    ("B4ISO", Some("B4ISO"), 10_826_750, 8_120_063),
    ("B5ISO", Some("B5ISO"), 7_169_150, 5_376_863),
    ("B4JIS", Some("B4JIS"), 10_972_800, 8_229_600),
    ("B5JIS", Some("B5JIS"), 7_315_200, 5_486_400),
    ("ledger", Some("ledger"), 12_179_300, 9_134_475),
    ("35mm", Some("35mm"), 10_287_000, 6_858_000),
    ("overhead", Some("overhead"), 9_144_000, 6_858_000),
    ("banner", Some("banner"), 7_315_200, 914_400),
    ("hagakiCard", Some("hagakiCard"), 4_572_000, 2_971_800),
];

/// **Change the deck's slide size** — `p:sldSz` on
/// `/ppt/presentation.xml`, the whole presentation's page setup.
///
/// **Nothing on any slide moves.** PowerPoint offers to rescale content
/// when the aspect ratio changes and this primitive does not: it writes
/// two numbers. Scaling every shape would be dozens of transform edits
/// this call did not declare, with its own rounding and its own
/// opinions about text. A caller that wants content rescaled has
/// `set_shape_transform` and knows its own deck.
///
/// `size_type` is written to `@type` when given and REMOVES the
/// attribute when not — see [`SLIDE_SIZE_PRESETS`] for why it cannot be
/// derived from the dimensions, and why "absent" is a real, PowerPoint-
/// authored state rather than a fallback.
///
/// # Errors
///
/// [`EditError::InvalidSlideSize`] for a non-positive extent;
/// [`EditError::PresentationHasNoSlideSize`] for a presentation part
/// with no `p:sldSz` (ECMA makes it required, so that is malformed
/// input); plus the usual package and XML errors.
pub fn set_slide_size_and_reserialize_recording(
    pptx_bytes: &[u8],
    cx_emu: i64,
    cy_emu: i64,
    size_type: Option<&str>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if cx_emu <= 0 || cy_emu <= 0 {
        return Err(EditError::InvalidSlideSize { cx_emu, cy_emu });
    }

    const PRES_PART: &str = "/ppt/presentation.xml";
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let entry = find_part_entry(&inventory, PRES_PART).ok_or_else(|| EditError::PartNotFound {
        name: PRES_PART.to_string(),
    })?;
    let member = read_member_bytes(pptx_bytes, entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let sld_sz = find_child_by_local_name(&tree, tree.root_index(), b"sldSz").ok_or_else(|| {
        EditError::PresentationHasNoSlideSize {
            part_name: PRES_PART.to_string(),
        }
    })?;

    let table = [
        (
            b"cx" as &[u8],
            crate::emit::AttrEdit::Set(cx_emu.to_string().into_bytes()),
        ),
        (
            b"cy",
            crate::emit::AttrEdit::Set(cy_emu.to_string().into_bytes()),
        ),
        (
            b"type",
            match size_type {
                Some(t) => crate::emit::AttrEdit::Set(t.as_bytes().to_vec()),
                None => crate::emit::AttrEdit::Remove,
            },
        ),
    ];
    let new_part_bytes = crate::emit::part_with_rewritten_attrs(&tree, sld_sz, &table);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        PRES_PART,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(PRES_PART, Some("/presentation/sldSz".to_string()))?;
    Ok((final_bytes, changeset))
}

/// **Hide or show one slide in the presentation** — `p:sld@show`.
///
/// A hidden slide stays in the deck, keeps its number, and is skipped
/// when the deck is presented. ECMA's default when the attribute is
/// absent is "shown", and this primitive writes an EXPLICIT `1` rather
/// than removing the attribute for the same reason
/// [`crate::tree::RunProps::set_bold`] writes an explicit `0`: a
/// caller turning something off should get an authored "off" rather
/// than a silence that happens to mean the same thing today.
///
/// # Errors
///
/// The usual package and XML errors. A part whose root is not an
/// element yields [`EditError::Internal`].
pub fn set_slide_show_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    show: bool,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let (tree, inventory, opc_limits) = open_part_tree(pptx_bytes, part_name)?;
    let table = [(
        b"show" as &[u8],
        crate::emit::AttrEdit::Set(if show { b"1".to_vec() } else { b"0".to_vec() }),
    )];
    let new_part_bytes = crate::emit::part_with_rewritten_attrs(&tree, tree.root_index(), &table);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some("/sld@show".to_string()))?;
    Ok((final_bytes, changeset))
}

/// **Name one slide** — `p:cSld@name`.
///
/// The slide's own label, distinct from any title text on it. An empty
/// string is accepted and clears the name, the same posture
/// [`set_shape_identity_and_reserialize_recording`](super::geometry::set_shape_identity_and_reserialize_recording) takes for
/// `p:cNvPr@name`.
///
/// # Errors
///
/// [`EditError::SlideHasNoCSld`] for a slide part with no `p:cSld`
/// (ECMA makes it required); plus the usual package and XML errors.
pub fn set_slide_name_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    name: &str,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let (tree, inventory, opc_limits) = open_part_tree(pptx_bytes, part_name)?;
    let c_sld = find_child_by_local_name(&tree, tree.root_index(), b"cSld").ok_or_else(|| {
        EditError::SlideHasNoCSld {
            part_name: part_name.to_string(),
        }
    })?;

    let table = [(
        b"name" as &[u8],
        crate::emit::AttrEdit::Set(crate::emit::escape_attr_value(name).into_bytes()),
    )];
    let new_part_bytes = crate::emit::part_with_rewritten_attrs(&tree, c_sld, &table);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some("/cSld@name".to_string()))?;
    Ok((final_bytes, changeset))
}
