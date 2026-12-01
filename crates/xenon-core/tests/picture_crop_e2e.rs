//! `set_picture_crop`, end to end: the op writes `p:blipFill/a:srcRect`
//! where ECMA puts it, the slide draws the kept part across the whole
//! frame, taking the crop off gives back the very bytes it started from,
//! the shape view reports it, and the crop view gets the WHOLE image.
//!
//! The picture is a 40 x 20 PNG, red on its left half and blue on its
//! right, so "the left half was cropped away" is a colour a test can
//! read off the rendered slide.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_model::edit::set_picture_crop_and_reserialize_recording;
use xenon_model::loss::{detect_losses, EditOpKind, EditTarget};
use xenon_model::object_id::ObjectId;
use xenon_model::tree::SrcRect;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip};

const SLIDE_PART: &str = "/ppt/slides/slide1.xml";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

const OTHER_MEMBERS: &[&str] = &[
    "_rels/.rels",
    "ppt/_rels/presentation.xml.rels",
    "ppt/presentation.xml",
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    "ppt/slideLayouts/slideLayout1.xml",
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    "ppt/slideMasters/slideMaster1.xml",
    "ppt/theme/theme1.xml",
];

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>
"#;

const SLIDE_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/>
</Relationships>
"#;

/// One picture (id 2) and one ordinary shape (id 3).
fn slide(blip_fill: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:pic>
        <p:nvPicPr><p:cNvPr id="2" name="Halves"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>
        {blip_fill}
        <p:spPr>
          <a:xfrm><a:off x="914400" y="914400"/><a:ext cx="3657600" cy="1828800"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
        </p:spPr>
      </p:pic>
      <p:sp>
        <p:nvSpPr><p:cNvPr id="3" name="Box"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
        <p:spPr>
          <a:xfrm><a:off x="5486400" y="914400"/><a:ext cx="914400" cy="914400"/></a:xfrm>
          <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:solidFill><a:srgbClr val="00AA00"/></a:solidFill>
        </p:spPr>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>
"#
    )
}

const PLAIN_BLIP_FILL: &str =
    r#"<p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>"#;

/// 40 x 20: red left half, blue right half.
fn halves_png() -> Vec<u8> {
    let (w, h) = (40_u32, 20_u32);
    let mut px = Vec::new();
    for _ in 0..h {
        for x in 0..w {
            px.extend_from_slice(if x < w / 2 {
                &[255, 0, 0, 255]
            } else {
                &[0, 0, 255, 255]
            });
        }
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().expect("header");
    writer.write_image_data(&px).expect("data");
    drop(writer);
    out
}

fn deck(blip_fill: &str) -> Vec<u8> {
    let src = repo_root()
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("minimal");
    let mut members = Vec::new();
    for rel in OTHER_MEMBERS {
        let path = src.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        members.push(compress_member(rel.as_bytes().to_vec(), &bytes));
    }
    members.push(compress_member(
        b"[Content_Types].xml".to_vec(),
        CONTENT_TYPES.as_bytes(),
    ));
    members.push(compress_member(
        b"ppt/slides/_rels/slide1.xml.rels".to_vec(),
        SLIDE_RELS.as_bytes(),
    ));
    members.push(compress_member(
        b"ppt/slides/slide1.xml".to_vec(),
        slide(blip_fill).as_bytes(),
    ));
    members.push(compress_member(
        b"ppt/media/image1.png".to_vec(),
        &halves_png(),
    ));
    write_zip(&members).expect("write_zip")
}

fn picture() -> ObjectId {
    ObjectId::derive_shape(SLIDE_PART, 2)
}

fn box_shape() -> ObjectId {
    ObjectId::derive_shape(SLIDE_PART, 3)
}

fn open(bytes: Vec<u8>) -> Engine {
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    Engine::open(&blobs, "{}").expect("open")
}

fn slide_xml(pptx: &[u8]) -> String {
    let limits = OpcLimits::default();
    let inv = read_inventory(pptx, &limits).expect("inventory");
    let entry = inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(SLIDE_PART))
        .expect("slide part");
    String::from_utf8(
        read_member_bytes(pptx, entry, &limits)
            .expect("bytes")
            .bytes,
    )
    .expect("utf8")
}

fn crop_op(target: ObjectId, l: i32, t: i32, r: i32, b: i32) -> String {
    format!(
        r#"{{"ops":[{{"set_picture_crop":{{"target":"{}","l":{l},"t":{t},"r":{r},"b":{b}}}}}]}}"#,
        target.to_hex()
    )
}

fn decode(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    let mut reader = decoder.read_info().expect("png info");
    let mut buf = vec![0; reader.output_buffer_size().expect("size")];
    let info = reader.next_frame(&mut buf).expect("frame");
    buf.truncate(info.buffer_size());
    let channels = buf.len() / (info.width as usize * info.height as usize);
    let rgba = if channels == 4 {
        buf
    } else {
        buf.chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect()
    };
    (info.width, info.height, rgba)
}

/// The colour at slide EMU (x, y) in a scale-1 render (96 DPI).
fn colour_at(engine: &mut Engine, x_emu: i64, y_emu: i64) -> [u8; 3] {
    let png_bytes = engine.render_png(0, r#"{"scale":1}"#).expect("render");
    let (w, _h, px) = decode(&png_bytes);
    let (x, y) = ((x_emu / 9525) as u32, (y_emu / 9525) as u32);
    let i = ((y * w + x) * 4) as usize;
    [px[i], px[i + 1], px[i + 2]]
}

fn is_red(c: [u8; 3]) -> bool {
    c[0] > 200 && c[1] < 60 && c[2] < 60
}

fn is_blue(c: [u8; 3]) -> bool {
    c[2] > 200 && c[0] < 60 && c[1] < 60
}

/// Cropping away the left half: `a:srcRect l="50000"` straight after
/// `a:blip`, nothing else of `p:blipFill` moved, and the frame -- which
/// this op does not move -- now shows only the blue half, stretched
/// across it.
#[test]
fn cropping_the_left_half_shows_the_right_half_across_the_frame() {
    let mut engine = open(deck(PLAIN_BLIP_FILL));
    // Before: red on the left of the frame, blue on the right.
    assert!(is_red(colour_at(
        &mut engine,
        914400 + 400000,
        914400 + 900000
    )));
    assert!(is_blue(colour_at(
        &mut engine,
        914400 + 3257600,
        914400 + 900000
    )));

    engine
        .apply_transaction(&crop_op(picture(), 50000, 0, 0, 0))
        .expect("crop");
    let (bytes, _loss) = engine.serialize().expect("serialize");
    let xml = slide_xml(&bytes);
    assert!(
        xml.contains(
            r#"<p:blipFill><a:blip r:embed="rId2"/><a:srcRect l="50000"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>"#
        ),
        "{xml}"
    );

    // After: blue on both sides of the same frame.
    assert!(is_blue(colour_at(
        &mut engine,
        914400 + 400000,
        914400 + 900000
    )));
    assert!(is_blue(colour_at(
        &mut engine,
        914400 + 3257600,
        914400 + 900000
    )));
}

/// Changing a crop rewrites the element in place, and taking it off
/// (all four zero) removes it -- giving back the slide part byte for byte.
#[test]
fn a_crop_is_rewritten_in_place_and_taking_it_off_restores_the_bytes() {
    let original = deck(PLAIN_BLIP_FILL);
    let before = slide_xml(&original);
    let mut engine = open(original);
    engine
        .apply_transaction(&crop_op(picture(), 10000, 5000, 20000, -15000))
        .expect("crop");
    engine
        .apply_transaction(&crop_op(picture(), 0, 25000, 0, 0))
        .expect("recrop");
    let (bytes, _) = engine.serialize().expect("serialize");
    let xml = slide_xml(&bytes);
    assert_eq!(xml.matches("srcRect").count(), 1, "{xml}");
    assert!(xml.contains(r#"<a:srcRect t="25000"/>"#), "{xml}");

    engine
        .apply_transaction(&crop_op(picture(), 0, 0, 0, 0))
        .expect("uncrop");
    let (bytes, _) = engine.serialize().expect("serialize");
    assert_eq!(slide_xml(&bytes), before);
}

/// An authored crop with the attributes in another order, and another
/// sibling (`@dpi` on the start tag), is replaced where it stands and
/// the rest is untouched.
#[test]
fn an_authored_crop_is_replaced_where_it_stands() {
    let authored = r#"<p:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rId2"><a:grayscl/></a:blip><a:srcRect b="1000" l="2000"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>"#;
    let mut engine = open(deck(authored));
    engine
        .apply_transaction(&crop_op(picture(), 0, 0, 30000, 0))
        .expect("crop");
    let (bytes, _) = engine.serialize().expect("serialize");
    assert!(
        slide_xml(&bytes).contains(
            r#"<p:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rId2"><a:grayscl/></a:blip><a:srcRect r="30000"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>"#
        ),
        "{}",
        slide_xml(&bytes)
    );
}

/// The shape view says what the crop is -- and `null` for a shape.
#[test]
fn the_shape_view_reports_the_crop() {
    let mut engine = open(deck(PLAIN_BLIP_FILL));
    let view = |e: &mut Engine, id: ObjectId| {
        e.model_view(&format!(
            r#"{{"kind":"shape","object_id":"{}"}}"#,
            id.to_hex()
        ))
        .expect("view")
    };
    assert!(view(&mut engine, picture()).contains(r#""crop":{"l":0,"t":0,"r":0,"b":0}"#));
    assert!(view(&mut engine, box_shape()).contains(r#""crop":null"#));
    engine
        .apply_transaction(&crop_op(picture(), 12500, 0, 0, 25000))
        .expect("crop");
    let v = view(&mut engine, picture());
    assert!(
        v.contains(r#""crop":{"l":12500,"t":0,"r":0,"b":25000}"#),
        "{v}"
    );
}

/// What is refused, and that a refusal changes nothing.
#[test]
fn a_crop_that_leaves_nothing_or_names_a_shape_is_refused() {
    let mut engine = open(deck(PLAIN_BLIP_FILL));
    for (op, why) in [
        (crop_op(picture(), 60000, 0, 40000, 0), "the two sides meet"),
        (crop_op(picture(), 0, 99950, 0, 0), "less than 0.1% left"),
        (
            crop_op(picture(), -1_000_001, 0, 0, 0),
            "past ten times the size",
        ),
        (crop_op(box_shape(), 10000, 0, 0, 0), "not a picture"),
        (
            format!(
                r#"{{"ops":[{{"set_picture_crop":{{"target":"{}","l":1,"t":0,"r":0}}}}]}}"#,
                picture().to_hex()
            ),
            "a side missing",
        ),
    ] {
        let err = engine.apply_transaction(&op).expect_err(why);
        let _ = err;
    }
    let (bytes, _) = engine.serialize().expect("serialize");
    assert!(
        !slide_xml(&bytes).contains("srcRect"),
        "nothing was written"
    );

    let tiled = r#"<p:blipFill><a:blip r:embed="rId2"/><a:tile/></p:blipFill>"#;
    let mut engine = open(deck(tiled));
    engine
        .apply_transaction(&crop_op(picture(), 10000, 0, 0, 0))
        .expect_err("a tiled picture is not cropped");
}

/// The crop view's image is the WHOLE picture whatever the crop, and
/// shrinks to fit the size asked for.
#[test]
fn the_crop_view_gets_the_whole_image() {
    let mut engine = open(deck(PLAIN_BLIP_FILL));
    engine
        .apply_transaction(&crop_op(picture(), 50000, 0, 0, 0))
        .expect("crop");
    let hex = picture().to_hex();
    let whole = engine
        .picture_source_png(&hex, 2000)
        .expect("found")
        .expect("decoded");
    let (w, h, px) = decode(&whole);
    assert_eq!((w, h), (40, 20));
    assert!(
        is_red([px[0], px[1], px[2]]),
        "the cropped-away half is there"
    );
    let small = engine
        .picture_source_png(&hex, 10)
        .expect("found")
        .expect("decoded");
    assert_eq!((decode(&small).0, decode(&small).1), (10, 5));
    assert!(engine
        .picture_source_png(&box_shape().to_hex(), 100)
        .is_err());
}

/// The loss contract explains the engine's own edit, and does not
/// explain a crop under another op's name.
#[test]
fn the_loss_contract_covers_a_crop() {
    let original = deck(PLAIN_BLIP_FILL);
    let crop = SrcRect {
        l_pct1000: 10000,
        t_pct1000: 0,
        r_pct1000: 0,
        b_pct1000: 5000,
    };
    let (cropped, _) =
        set_picture_crop_and_reserialize_recording(&original, SLIDE_PART, picture(), crop)
            .expect("crop");
    let target = Some(EditTarget::Shape {
        shape_id: picture(),
    });
    let clean = |before: &[u8], after: &[u8], op| {
        detect_losses(before, after, SLIDE_PART, target, &[op])
            .expect("detect")
            .is_clean()
    };
    assert!(clean(&original, &cropped, EditOpKind::PictureCropSet));
    assert!(!clean(&original, &cropped, EditOpKind::ShapeSoftEdgeSet));
    // Changing it, and taking it off.
    let (recropped, _) = set_picture_crop_and_reserialize_recording(
        &cropped,
        SLIDE_PART,
        picture(),
        SrcRect {
            r_pct1000: 40000,
            ..SrcRect::default()
        },
    )
    .expect("recrop");
    assert!(clean(&cropped, &recropped, EditOpKind::PictureCropSet));
    let (off, _) = set_picture_crop_and_reserialize_recording(
        &recropped,
        SLIDE_PART,
        picture(),
        SrcRect::default(),
    )
    .expect("off");
    assert!(clean(&recropped, &off, EditOpKind::PictureCropSet));
}
