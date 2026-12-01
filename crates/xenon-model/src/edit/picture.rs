//! Pictures: an image embedded as a shape's fill or as a picture of its
//! own, and cropping one.

use super::error::EditError;
use super::locate::{child_element_named, find_any_node, find_shape, splice_node};
use super::package::{reassemble_with_edited_part, EMPTY_RELS_XML};
use super::recording::{added_shape_node_path, shape_pr_node_path};
use super::run_text::contains_illegal_xml_char;
use super::shape_lifecycle::mint_next_cnvpr_id;
use super::slide_add::{find_part_entry, max_numeric_rid, root_ns_prefix};
use super::slide_lifecycle::reassemble_parts;
use crate::emit::{
    emit_edited_part, emit_part_with_appended_shape, synthesize_new_picture_xml, EditKind,
    FillWrite,
};
use crate::lift::{lift_part, NS_REL};
use crate::object_id::ObjectId;
use crate::tree::{ShapeNode, SrcRect};
use crate::{content_types, rels};
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits, PartInventory};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// The image formats a picture fill may carry.
///
/// A closed set, because each member is really a pair — a file
/// extension and the content type that must be declared for it — and a
/// caller supplying both independently could supply a mismatched pair
/// that produces a package no reader can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// `.png`, `image/png`.
    Png,
    /// `.jpeg`, `image/jpeg`.
    Jpeg,
    /// `.gif`, `image/gif`.
    Gif,
    /// `.bmp`, `image/bmp`.
    Bmp,
    /// `.tiff`, `image/tiff`.
    Tiff,
}

impl ImageFormat {
    /// The part-name extension, without a dot.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpeg",
            ImageFormat::Gif => "gif",
            ImageFormat::Bmp => "bmp",
            ImageFormat::Tiff => "tiff",
        }
    }

    /// The content type `[Content_Types].xml` must declare for it.
    #[must_use]
    pub fn content_type(self) -> &'static str {
        match self {
            ImageFormat::Png => "image/png",
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::Gif => "image/gif",
            ImageFormat::Bmp => "image/bmp",
            ImageFormat::Tiff => "image/tiff",
        }
    }
}

/// The largest image a picture fill will embed, in bytes.
///
/// A bound rather than a judgement about what a deck should contain:
/// the bytes arrive base64-encoded inside a transaction, are held in
/// memory whole, and are written into a package held in memory whole.
/// Without a ceiling, one op could ask the process for an unbounded
/// allocation — the same reasoning behind every other limit in this
/// crate.
pub const MAX_EMBEDDED_IMAGE_BYTES: usize = 32 * 1024 * 1024;

/// Fill one shape with an image, embedding the image in the package.
///
/// Four things happen together, and a package missing any of them is
/// broken: the image becomes a part under `/ppt/media`, the owning
/// part's `_rels` gains a relationship to it,
/// `[Content_Types].xml` gains a `Default` for the extension if it has
/// none, and the shape's fill slot gets an `a:blipFill` naming the new
/// relationship.
///
/// **Replacing a picture fill leaves its image in the package.** The
/// relationship and the media part stay, unreferenced by that shape.
/// They are not removed because another shape — or another slide — may
/// reference the same image, and finding out costs a scan of every part
/// that could. An unreferenced media part is valid OPC, and it is what
/// PowerPoint itself leaves behind; it is waste, not corruption, and
/// saying so is better than a sweep that could delete an image still in
/// use.
///
/// # Errors
/// [`EditError::InvalidImage`] for empty bytes or more than
/// [`MAX_EMBEDDED_IMAGE_BYTES`]; [`EditError::PartMissingNamespaceDeclaration`]
/// for an owning part that does not declare the relationships
/// namespace; plus every identity and existing-fill error
/// [`set_shape_fill_and_reserialize`](super::fill::set_shape_fill_and_reserialize) documents.
pub fn set_shape_picture_fill_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    image: &[u8],
    format: ImageFormat,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if image.is_empty() {
        return Err(EditError::InvalidImage {
            shape_id,
            detail: "the image is empty".to_string(),
        });
    }
    if image.len() > MAX_EMBEDDED_IMAGE_BYTES {
        return Err(EditError::InvalidImage {
            shape_id,
            detail: format!(
                "the image is {} bytes, over the {MAX_EMBEDDED_IMAGE_BYTES}-byte ceiling",
                image.len()
            ),
        });
    }

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    // Same reject-check every fill write runs -- see `write_shape_fill`.
    {
        let shape = find_shape(&lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        let sp_pr = shape
            .sp_pr
            .as_ref()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        let (existing_fill, _ln) = crate::lift::scan_sp_pr_fill_and_ln(&tree, sp_pr.at.node);
        if let Some(existing) = existing_fill {
            if !crate::lift::fill_choice_is_replaceable(&tree, existing.at.node, existing.kind) {
                return Err(EditError::UnsupportedExistingFill {
                    shape_id,
                    kind: existing.kind,
                });
            }
        }
    }

    // ---- 1-3. The new media part, its relationship, its content type.
    let embedded = embed_image(
        pptx_bytes,
        &inventory,
        part_name,
        &tree,
        format,
        &mut changeset,
    )?;
    let (embed_attr, new_rid) = (embedded.embed_attr.clone(), embedded.rid.clone());

    // ---- 4. The fill itself.
    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ShapeFill {
            write: FillWrite::Picture {
                embed_attr,
                rid: new_rid,
            },
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!("{part_name}: shape resolved during lookup but not during re-emit"),
    })?;
    changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/fill")))?;

    // ---- 5. Reassemble: two or three parts replaced, one or two added.
    let final_bytes = reassemble_with_image(
        pptx_bytes,
        &inventory,
        part_name,
        &new_part_bytes,
        image,
        &embedded,
    )?;
    Ok((final_bytes, changeset))
}

/// What storing one image in the package takes, worked out (and recorded
/// in the change log) before anything is written: a new
/// `/ppt/media/imageN.ext` part, a relationship to it from the part that
/// shows it, and a content-type Default for its extension if there is
/// none yet.
struct EmbeddedImage {
    media_member: String,
    rels_part: String,
    had_rels: bool,
    new_rels_xml: Vec<u8>,
    new_ct_xml: Vec<u8>,
    /// `r:embed`, spelled with the prefix the owning part uses.
    embed_attr: String,
    rid: String,
}

fn embed_image(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    part_name: &str,
    tree: &RawTree,
    format: ImageFormat,
    changeset: &mut ChangeSet,
) -> Result<EmbeddedImage, EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut diags = Vec::new();

    // The new media part.
    let image_num = mint_next_media_number(inventory);
    let extension = format.extension();
    let media_part = format!("/ppt/media/image{image_num}.{extension}");
    let media_member = format!("ppt/media/image{image_num}.{extension}");
    if inventory.contains_member(&media_member) {
        return Err(EditError::NewPartNameCollision { name: media_part });
    }
    changeset.record_part_added(media_part.clone())?;

    // The owning part's own rels, and the `r:` prefix IT uses.
    let rels_part = sibling_rels_part_name(part_name);
    let rels_bytes = match find_part_entry(inventory, &rels_part) {
        Some(entry) => read_member_bytes(pptx_bytes, entry, &opc_limits)?.bytes,
        None => EMPTY_RELS_XML.to_vec(),
    };
    let had_rels = find_part_entry(inventory, &rels_part).is_some();
    let rels_tree = RawTree::parse(&rels_bytes, &xml_limits)?;
    let rels_rows = rels::parse_rels_tree(&rels_tree, part_name, &mut diags);
    let rid = format!(
        "rId{}",
        max_numeric_rid(&rels_rows).map_or(1, |m| m.saturating_add(1))
    );

    // The `r:embed` attribute is spelled with whatever prefix THIS part
    // binds to the relationships namespace -- `r` by overwhelming
    // convention, but a document is free to choose another, and writing
    // a prefix the part never declared produces XML no reader can
    // resolve.
    let r_prefix =
        root_ns_prefix(tree, NS_REL).ok_or_else(|| EditError::PartMissingNamespaceDeclaration {
            part_name: part_name.to_string(),
        })?;
    let embed_attr = if r_prefix.is_empty() {
        "embed".to_string()
    } else {
        format!("{r_prefix}:embed")
    };

    // `../media/image1.png` -- relative to the owning part's own folder,
    // which is how every authoring tool writes it.
    let new_rels_xml = rels::append_relationship(
        &rels_tree,
        &rid,
        rels::IMAGE_RELATIONSHIP_TYPE,
        &format!("../media/image{image_num}.{extension}"),
    );
    changeset.record_rel_added(&rels_part, rid.clone())?;
    if !had_rels {
        changeset.record_part_added(rels_part.clone())?;
    }

    // The content-type Default, if the extension has none.
    let ct_entry = find_part_entry(inventory, "/[Content_Types].xml").ok_or_else(|| {
        EditError::PartNotFound {
            name: "/[Content_Types].xml".to_string(),
        }
    })?;
    let ct_bytes = read_member_bytes(pptx_bytes, ct_entry, &opc_limits)?.bytes;
    let ct_tree = RawTree::parse(&ct_bytes, &xml_limits)?;
    let new_ct_xml =
        content_types::append_default_if_absent(&ct_tree, extension, format.content_type());
    if new_ct_xml != ct_bytes {
        changeset.record_content_type_changed(media_part.clone())?;
    }

    Ok(EmbeddedImage {
        media_member,
        rels_part,
        had_rels,
        new_rels_xml,
        new_ct_xml,
        embed_attr,
        rid,
    })
}

/// The package with `part_name` rewritten and the image of `embedded`
/// stored: two or three parts replaced, one or two added.
fn reassemble_with_image(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    part_name: &str,
    new_part_bytes: &[u8],
    image: &[u8],
    embedded: &EmbeddedImage,
) -> Result<Vec<u8>, EditError> {
    let rels_member = embedded.rels_part.trim_start_matches('/').to_string();
    let mut replaced: Vec<(&str, &[u8])> = vec![
        (part_name, new_part_bytes),
        ("/[Content_Types].xml", embedded.new_ct_xml.as_slice()),
    ];
    let mut appended: Vec<(&str, &[u8])> = vec![(embedded.media_member.as_str(), image)];
    if embedded.had_rels {
        replaced.push((
            embedded.rels_part.as_str(),
            embedded.new_rels_xml.as_slice(),
        ));
    } else {
        appended.push((rels_member.as_str(), embedded.new_rels_xml.as_slice()));
    }
    Ok(reassemble_parts(
        pptx_bytes,
        inventory,
        &OpcLimits::default(),
        &replaced,
        &appended,
        &[],
    )?)
}

/// Where a new picture goes ([`add_picture_and_reserialize_recording`]):
/// its frame, in EMU, as `a:xfrm` spells it -- the UNTURNED box, then a
/// turn about its middle and mirrorings. A photo whose camera stored it
/// sideways is put upright with the turn, so every reader shows it the
/// same way whether or not it reads the photo's own orientation tag.
#[derive(Debug, Clone, Default)]
pub struct NewPictureSpec {
    pub off: (i64, i64),
    pub ext: (i64, i64),
    /// Clockwise, in 60000ths of a degree.
    pub rot_60kdeg: i32,
    pub flip_h: bool,
    pub flip_v: bool,
    /// `Picture N` when `None`.
    pub name: Option<String>,
}

/// **Insert a picture**: `image` stored in the package as a new media part
/// and shown on the slide `part_name` by a fresh top-level `p:pic` with
/// the frame `off`/`ext` (EMU), stretched to fill it -- what PowerPoint
/// writes for Insert > Picture. The picture is the new LAST child of
/// `p:spTree`, so it lands in front of everything already there.
///
/// `name` defaults to PowerPoint's own `Picture N`. The frame is the
/// caller's to choose: keeping the image's proportions is a question of
/// what size to ask for, which only the caller (who knows the pixels and
/// the slide) can answer.
///
/// # Errors
/// [`EditError::InvalidShapeExtent`] for a frame that is not positive both
/// ways; [`EditError::InvalidShapeName`] for a name XML cannot carry;
/// [`EditError::InvalidImage`] for an empty image or one over
/// [`MAX_EMBEDDED_IMAGE_BYTES`]; the identity errors of
/// [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize) for the part itself.
pub fn add_picture_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    spec: &NewPictureSpec,
    image: &[u8],
    format: ImageFormat,
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
    let ext = spec.ext;
    if ext.0 <= 0 || ext.1 <= 0 {
        return Err(EditError::InvalidShapeExtent {
            cx: ext.0,
            cy: ext.1,
        });
    }
    let name = spec.name.as_deref();
    if name.is_some_and(contains_illegal_xml_char) {
        return Err(EditError::InvalidShapeName);
    }

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry =
        find_part_entry(&inventory, part_name).ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;
    let mut diags = Vec::new();
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let minted_id = mint_next_cnvpr_id(&lifted.tree.shapes);
    let new_id = ObjectId::derive_shape(part_name, minted_id);
    if image.is_empty() {
        return Err(EditError::InvalidImage {
            shape_id: new_id,
            detail: "the image is empty".to_string(),
        });
    }
    if image.len() > MAX_EMBEDDED_IMAGE_BYTES {
        return Err(EditError::InvalidImage {
            shape_id: new_id,
            detail: format!(
                "the image is {} bytes, over the {MAX_EMBEDDED_IMAGE_BYTES}-byte ceiling",
                image.len()
            ),
        });
    }

    let mut changeset = ChangeSet::new();
    let embedded = embed_image(
        pptx_bytes,
        &inventory,
        part_name,
        &tree,
        format,
        &mut changeset,
    )?;
    // PowerPoint numbers its pictures from the id, one below it (the
    // group root holds id 1).
    let name = name.map_or_else(
        || format!("Picture {}", minted_id.saturating_sub(1)),
        str::to_string,
    );
    let pic =
        synthesize_new_picture_xml(minted_id, &name, &embedded.embed_attr, &embedded.rid, spec);
    let new_part_bytes = emit_part_with_appended_shape(&tree, &lifted, pic);
    changeset.record_touch(part_name, Some(added_shape_node_path(new_id)))?;

    let final_bytes = reassemble_with_image(
        pptx_bytes,
        &inventory,
        part_name,
        &new_part_bytes,
        image,
        &embedded,
    )?;
    Ok((final_bytes, new_id, changeset))
}

/// `/ppt/slides/slide1.xml` -> `/ppt/slides/_rels/slide1.xml.rels`.
///
/// The same derivation `slide_rels_part_name` does, kept separate
/// because that one is about slides specifically and this one is about
/// whatever part a shape happens to live in.
fn sibling_rels_part_name(part_name: &str) -> String {
    match part_name.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part_name}.rels"),
    }
}

/// The next unused `/ppt/media/imageN.*` number: `max(N) + 1`.
///
/// Scans every media member whatever its extension, because the number
/// is what must be unique -- `image3.png` and `image3.jpeg` would be two
/// different parts with one confusingly shared ordinal. Same
/// "gaps are real, count+1 could collide" reasoning as
/// [`mint_next_slide_number`](super::slide_add::mint_next_slide_number).
fn mint_next_media_number(inventory: &PartInventory) -> u32 {
    let mut max: Option<u32> = None;
    for member in &inventory.members {
        let Some(name) = member.part_name() else {
            continue;
        };
        let Some(rest) = name.strip_prefix("/ppt/media/image") else {
            continue;
        };
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(n) = digits.parse::<u32>() {
            max = Some(max.map_or(n, |m: u32| m.max(n)));
        }
    }
    max.map_or(1, |m| m.saturating_add(1))
}

/// The furthest a crop side may reach PAST the picture's own edge, in
/// thousandths of a percent: ten times the picture's size. ECMA puts no
/// bound on `a:srcRect`'s sides; this one only keeps a slip of the
/// mouse from writing a number no editor would.
pub const CROP_MIN_PCT1000: i32 = -1_000_000;

/// The least of the picture a crop must leave on each axis, in
/// thousandths of a percent (0.1%).
pub const CROP_MIN_KEPT_PCT1000: i32 = 100;

/// **Crop one picture** -- write `p:pic/p:blipFill/a:srcRect`, the part
/// of the picture's own image the frame shows.
///
/// Each side is measured inward from that edge of the IMAGE, in
/// thousandths of a percent of its width (`l`, `r`) or height (`t`,
/// `b`); a negative side reaches past the image (PowerPoint draws the
/// gap empty). All four zero REMOVES the element, which is how an
/// uncropped picture is written.
///
/// **Only `a:srcRect` moves.** The frame (`a:xfrm`) is the caller's to
/// set in the same transaction -- cropping the left edge in by a fifth
/// both trims the image and moves the frame's left edge, and those are
/// two separate facts in the file. Everything else of `p:blipFill`
/// (`a:blip` and its effects, `a:stretch`, `@dpi`, `@rotWithShape`) is
/// kept byte for byte; the splice touches only the element itself.
///
/// # Errors
///
/// [`EditError::NotAPicture`] for any other kind of object;
/// [`EditError::InvalidCrop`] for a crop that leaves less than
/// [`CROP_MIN_KEPT_PCT1000`] on an axis or reaches past
/// [`CROP_MIN_PCT1000`]; [`EditError::PictureIsTiled`] for a tiled
/// picture; plus the usual lookup, package and XML errors.
pub fn set_picture_crop_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    crop: SrcRect,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let SrcRect {
        l_pct1000: l,
        t_pct1000: t,
        r_pct1000: r,
        b_pct1000: b,
    } = crop;
    let kept = |a: i32, z: i32| 100_000_i64 - i64::from(a) - i64::from(z);
    if [l, t, r, b].iter().any(|&v| v < CROP_MIN_PCT1000)
        || kept(l, r) < i64::from(CROP_MIN_KEPT_PCT1000)
        || kept(t, b) < i64::from(CROP_MIN_KEPT_PCT1000)
    {
        return Err(EditError::InvalidCrop {
            shape_id,
            l,
            t,
            r,
            b,
        });
    }

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let node = find_any_node(&lifted.tree.shapes, shape_id)
        .ok_or(EditError::ShapeNotFound { shape_id })?;
    let ShapeNode::Picture(picture) = node else {
        return Err(EditError::NotAPicture { shape_id });
    };
    let blip_fill = child_element_named(&tree, picture.at.node, b"blipFill").ok_or_else(|| {
        EditError::Internal {
            detail: format!(
                "{part_name}: picture {} has no p:blipFill",
                shape_id.to_hex()
            ),
        }
    })?;
    if child_element_named(&tree, blip_fill, b"tile").is_some() {
        return Err(EditError::PictureIsTiled { shape_id });
    }

    let new_blip_fill = crate::emit::blip_fill_with_crop(&tree, blip_fill, crop);
    let new_part_bytes = splice_node(&tree, blip_fill, &new_blip_fill);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(
        part_name,
        Some(format!("/pic[{}]/blipFill/srcRect", shape_id.to_hex())),
    )?;
    Ok((final_bytes, changeset))
}
