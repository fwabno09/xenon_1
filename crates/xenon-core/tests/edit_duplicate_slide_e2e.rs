//! Real-file end-to-end proof for
//! `xenon_model::edit::duplicate_slide_and_reserialize`, GAPS.md §5.4's
//! "produces structurally broken packages for realistic content" finding
//! -- this crate's own established "real fixture, two independent real
//! read paths" discipline (`edit_e2e.rs`'s own module doc comment)
//! extended past `edit_add_slide_e2e.rs`'s own render-only proof to the
//! ONE mechanism GAPS.md §5.4 says a layout-only clone `.rels` actually
//! breaks: `xenon_core::image::resolve_slide_images`'s own `(source part,
//! rel id)` lookup through `Package::rel_graph`
//! (`resolve_picture_bytes`'s own doc comment) -- a picture whose `r:embed`
//! does not resolve against ITS OWN part's `.rels` is silently SKIPPED,
//! never an error (`resolve_slide_images_skips_a_dangling_rel_id`, this
//! crate's own `image.rs` unit test), so the broken-package symptom this
//! finding describes is invisible to "does it render/error" alone -- it
//! only shows up as a MISSING image, exactly what this file's own render
//! comparison (`clone_and_source_render_pixel_identical...`) is built to
//! catch.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::image::resolve_slide_images;
use xenon_core::render::render_slide_png_with_theme;
use xenon_layout::math::SCALE_FX_ONE;
use xenon_model::edit::duplicate_slide_and_reserialize;
use xenon_model::lift::lift_part;
use xenon_model::package::Package;
use xenon_opc::container::{read_inventory, read_member_raw_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, RawMember};
use xenon_xml::guard::XmlLimits;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// `corpus/00_smoke/{name}` -- the same helper shape `edit_e2e.rs`'s own
/// `corpus_pptx` already establishes.
fn corpus_pptx(name: &str) -> Vec<u8> {
    fs::read(repo_root().join("corpus").join("00_smoke").join(name))
        .unwrap_or_else(|e| panic!("read corpus fixture {name}: {e}"))
}

fn read_text_member(bytes: &[u8], name: &str) -> String {
    let limits = OpcLimits::default();
    let inventory = read_inventory(bytes, &limits).expect("read inventory");
    let entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw == name.as_bytes())
        .unwrap_or_else(|| panic!("{name} present in the real archive"));
    let raw =
        xenon_opc::container::read_member_bytes(bytes, entry, &limits).expect("decode member");
    String::from_utf8(raw.bytes).expect("member is UTF-8")
}

/// Real container round-trip, replace-and-append -- the identical helper
/// `crates/xenon-model/tests/edit_duplicate_slide.rs`'s own
/// `with_replaced_and_added_members` already establishes, duplicated here
/// (this workspace's own established "no shared `tests/common` module
/// across separate integration-test binaries, small helper duplicated per
/// file" posture, `verify_broken_reference_e2e.rs`'s own doc comment).
fn with_replaced_and_added_members(
    original: &[u8],
    replacements: &[(&str, Vec<u8>)],
    added: &[(&str, Vec<u8>)],
) -> Vec<u8> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(original, &limits).expect("read a real fixture's inventory");
    let mut members = Vec::with_capacity(inventory.members.len() + added.len());
    let mut replaced_count = 0usize;
    for entry in &inventory.members {
        if let Some((_, new_bytes)) = replacements
            .iter()
            .find(|(name, _)| entry.name_raw == name.as_bytes())
        {
            replaced_count += 1;
            members.push(compress_member(entry.name_raw.clone(), new_bytes));
        } else {
            let raw = read_member_raw_bytes(original, entry, &limits)
                .unwrap_or_else(|e| panic!("raw-copy member {:?}: {e}", entry.name_raw));
            members.push(RawMember {
                name: entry.name_raw.clone(),
                method: entry.method,
                crc32: entry.crc32,
                compressed: raw.bytes,
                uncompressed_size: entry.uncompressed_size,
            });
        }
    }
    assert_eq!(
        replaced_count,
        replacements.len(),
        "every target member must be found in the real archive's own inventory"
    );
    for (name, bytes) in added {
        members.push(compress_member(name.as_bytes().to_vec(), bytes));
    }
    write_zip(&members).expect("reassemble a real, structurally valid ZIP/OPC container")
}

/// A genuinely valid, minimal (1x1, RGB, no palette) PNG stream -- real
/// zlib/CRC32 checksums, decodes through this workspace's own real
/// `xenon_raster::image::decode_png` (`png` crate underneath), not merely
/// an opaque byte blob -- the identical constant
/// `crates/xenon-model/tests/edit_duplicate_slide.rs` already establishes,
/// duplicated here per this file's own "no shared tests/common module"
/// posture above.
const RED_PNG_1X1: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 218, 99, 248, 207, 192, 0, 0, 3, 1,
    1, 0, 247, 3, 65, 67, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// A schema-valid `p:pic` referencing relationship id `rId2` -- the
/// identical constant `edit_duplicate_slide.rs` already establishes.
const PIC_XML: &str = r#"<p:pic><p:nvPicPr><p:cNvPr id="2" name="Picture 1"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="1828800" cy="1828800"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#;

/// `three-slides.pptx`, with slide 1 given a real `p:pic`/`a:blip
/// r:embed="rId2"` shape backed by a real `image` relationship (on top of
/// its own original, real `rId1` `slideLayout` relationship) and a real
/// `ppt/media/image1.png` part -- the identical fixture
/// `edit_duplicate_slide.rs`'s own `three_slides_with_image_on_slide1`
/// already builds, duplicated here per this file's own "no shared
/// tests/common module" posture above.
fn three_slides_with_image_on_slide1() -> Vec<u8> {
    let original = corpus_pptx("three-slides.pptx");

    let slide1_xml = read_text_member(&original, "ppt/slides/slide1.xml");
    let marker = "<p:grpSpPr/>";
    assert_eq!(slide1_xml.matches(marker).count(), 1);
    let mutated_slide1 = slide1_xml.replacen(marker, &format!("{marker}{PIC_XML}"), 1);
    assert_ne!(mutated_slide1, slide1_xml);

    let slide1_rels = read_text_member(&original, "ppt/slides/_rels/slide1.xml.rels");
    let img_rel = r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/>"#;
    let mutated_slide1_rels = slide1_rels.replacen(
        "</Relationships>",
        &format!("  {img_rel}\n</Relationships>"),
        1,
    );
    assert_ne!(mutated_slide1_rels, slide1_rels);

    let ct_xml = read_text_member(&original, "[Content_Types].xml");
    let png_default = r#"<Default Extension="png" ContentType="image/png"/>"#;
    let mutated_ct = ct_xml.replacen(
        "<Default Extension=\"xml\"",
        &format!("{png_default}\n  <Default Extension=\"xml\""),
        1,
    );
    assert_ne!(mutated_ct, ct_xml);

    with_replaced_and_added_members(
        &original,
        &[
            ("ppt/slides/slide1.xml", mutated_slide1.into_bytes()),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                mutated_slide1_rels.into_bytes(),
            ),
            ("[Content_Types].xml", mutated_ct.into_bytes()),
        ],
        &[("ppt/media/image1.png", RED_PNG_1X1.to_vec())],
    )
}

/// Lift `part_name` out of `pptx_bytes` and resolve its own images via the
/// real `xenon_core::image::resolve_slide_images` entry point -- the exact
/// mechanism GAPS.md §5.4 says a layout-only clone `.rels` breaks
/// (`resolve_picture_bytes`'s own `package.rel_graph().edge(part_name,
/// rid)` lookup, keyed by THIS part's own name, fails to find a row when
/// the clone's `.rels` is missing it).
fn resolve_images_for(pptx_bytes: &[u8], part_name: &str) -> Vec<Vec<u8>> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let package = Package::open(pptx_bytes, &opc_limits, &xml_limits).expect("package opens");
    let part = package.part(part_name).expect("part present");
    let tree = part.xml(&xml_limits).expect("part XML parses");
    let mut diags = Vec::new();
    let lifted = lift_part(tree, part_name, &mut diags)
        .expect("lift does not hit its internal-invariant class")
        .expect("part is shape-bearing");
    resolve_slide_images(&lifted.tree, &package, part_name)
        .into_iter()
        .map(|(_, bytes)| bytes)
        .collect()
}

/// **The core proof this file exists for.** `three-slides.pptx`'s slide 1
/// is given a real image; slide 1 is duplicated to slide 4 via the real
/// public entry point; slide 4's own image must resolve through the real
/// `xenon_core::image::resolve_slide_images` entry point to the SAME
/// bytes as slide 1's -- not merely "the clone's `.rels` byte count
/// changed" (GAPS.md §5.4's own explicit warning: a raw relationship-row
/// count can pass while the primitive still writes the WRONG rows, or
/// rows with mismatched `Id`s the copied XML's own `r:embed` never
/// actually references), but that the real, independent, render-time
/// lookup path this crate's own raster pipeline actually uses resolves
/// correctly against the CLONE's own part name.
#[test]
fn clones_own_image_resolves_to_the_same_bytes_as_the_sources_via_the_real_image_pipeline() {
    let derived = three_slides_with_image_on_slide1();

    let source_images = resolve_images_for(&derived, "/ppt/slides/slide1.xml");
    assert_eq!(
        source_images,
        vec![RED_PNG_1X1.to_vec()],
        "fixture assumption: slide1's own real image resolves correctly before any edit"
    );

    let (edited, new_part_name) =
        duplicate_slide_and_reserialize(&derived, "/ppt/slides/slide1.xml")
            .expect("duplicate_slide_and_reserialize must succeed");
    assert_eq!(new_part_name, "/ppt/slides/slide4.xml");

    let clone_images = resolve_images_for(&edited, &new_part_name);
    assert_eq!(
        clone_images,
        vec![RED_PNG_1X1.to_vec()],
        "the clone's own r:embed=\"rId2\" must resolve through Package::rel_graph, keyed by the \
         CLONE's own part name, to the same real image bytes the source resolves to -- a \
         layout-only clone .rels (GAPS.md §5.4's own finding) makes this resolve to an EMPTY \
         list instead (resolve_picture_bytes silently skips an unresolvable rel, never errors)"
    );
}

/// **The full-pipeline render proof.** `render_slide_png_with_theme` --
/// this crate's real raster entry point, the same one
/// `edit_add_slide_e2e.rs`'s own headline test already uses -- must
/// produce PIXEL-IDENTICAL output for the clone as for its own source:
/// both share the exact same byte-for-byte geometry (the clone's XML is a
/// verbatim copy) and, after this fix, the exact same resolvable image.
/// Under GAPS.md §5.4's own described bug, the render would NOT error
/// (`resolve_slide_images` silently drops the unresolvable picture rather
/// than failing the whole slide) -- it would render successfully but
/// WRONG, missing the red square present in the source's own render, so a
/// mere "does it render without erroring" check would not catch this; a
/// pixel comparison against the real source render does.
#[test]
fn clone_and_source_render_pixel_identical_through_the_real_raster_pipeline() {
    let derived = three_slides_with_image_on_slide1();
    let (edited, new_part_name) =
        duplicate_slide_and_reserialize(&derived, "/ppt/slides/slide1.xml")
            .expect("duplicate_slide_and_reserialize must succeed");
    assert_eq!(new_part_name, "/ppt/slides/slide4.xml");

    let source_png = render_slide_png_with_theme(&edited, "/ppt/slides/slide1.xml", SCALE_FX_ONE)
        .expect("source slide must render");
    let clone_png = render_slide_png_with_theme(&edited, &new_part_name, SCALE_FX_ONE)
        .expect("clone slide must render");

    assert_eq!(
        clone_png, source_png,
        "the clone must render PIXEL-IDENTICAL to its own source (same geometry, same \
         resolvable image) -- a broken clone .rels would still render successfully (no error) \
         but WITHOUT the image, producing different PNG bytes than the source's own render"
    );
    assert!(
        clone_png.len() > 100,
        "must be a real PNG stream, not an empty/error placeholder"
    );
}
