//! `add_picture`, end to end: the image is stored in the package as a new
//! media part with a relationship and a content type, a new `p:pic` shows
//! it where it was asked to be, the saved file opens again and draws the
//! same, undo takes it all away, and the loss detector explains the slide's
//! change and nothing beside it.
//!
//! The image is a 40 x 20 PNG, red on its left half and blue on its right,
//! so "it is drawn in its frame, the right way round" is a colour a test
//! can read off the rendered slide.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::engine::{Blob, Engine};
use xenon_model::edit::{add_picture_and_reserialize_recording, ImageFormat, NewPictureSpec};
use xenon_model::loss::{detect_losses, EditOpKind, EditTarget};
use xenon_model::object_id::ObjectId;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip};

const SLIDE_PART: &str = "/ppt/slides/slide1.xml";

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

/// No `png` Default: the first picture has to add one.
const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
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
</Relationships>
"#;

/// One green box (id 3), nothing else.
const SLIDE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
      <p:grpSpPr/>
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
"#;

fn deck() -> Vec<u8> {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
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
        SLIDE.as_bytes(),
    ));
    write_zip(&members).expect("write_zip")
}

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

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn open(bytes: &[u8]) -> Engine {
    Engine::open(
        &[Blob {
            name: "document",
            bytes,
        }],
        "{}",
    )
    .expect("open")
}

fn add_op(x: i64, y: i64, cx: i64, cy: i64, format: &str, image: &[u8]) -> String {
    format!(
        r#"{{"ops":[{{"add_picture":{{"slide":0,"off_emu":{{"x":{x},"y":{y}}},"ext_emu":{{"cx":{cx},"cy":{cy}}},"format":"{format}","image_base64":"{}"}}}}]}}"#,
        base64(image)
    )
}

fn member_names(pptx: &[u8]) -> Vec<String> {
    read_inventory(pptx, &OpcLimits::default())
        .expect("inventory")
        .members
        .iter()
        .filter_map(|m| m.part_name())
        .collect()
}

fn part_text(pptx: &[u8], part: &str) -> String {
    let limits = OpcLimits::default();
    let inv = read_inventory(pptx, &limits).expect("inventory");
    let entry = inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part))
        .unwrap_or_else(|| panic!("{part} is in the package"));
    String::from_utf8(
        read_member_bytes(pptx, entry, &limits)
            .expect("bytes")
            .bytes,
    )
    .expect("utf8")
}

/// The colour at slide EMU (x, y) in a scale-1 render (96 DPI).
fn colour_at(engine: &mut Engine, x_emu: i64, y_emu: i64) -> [u8; 3] {
    let png_bytes = engine.render_png(0, r#"{"scale":1}"#).expect("render");
    let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    let mut reader = decoder.read_info().expect("png info");
    let mut buf = vec![0; reader.output_buffer_size().expect("size")];
    let info = reader.next_frame(&mut buf).expect("frame");
    let channels = info.buffer_size() / (info.width as usize * info.height as usize);
    let (x, y) = ((x_emu / 9525) as usize, (y_emu / 9525) as usize);
    let i = (y * info.width as usize + x) * channels;
    [buf[i], buf[i + 1], buf[i + 2]]
}

fn is_red(c: [u8; 3]) -> bool {
    c[0] > 200 && c[1] < 60 && c[2] < 60
}

fn is_blue(c: [u8; 3]) -> bool {
    c[2] > 200 && c[0] < 60 && c[1] < 60
}

// The frame: 4 x 2 inches at (1 in, 1 in).
const X: i64 = 914_400;
const Y: i64 = 914_400;
const CX: i64 = 3_657_600;
const CY: i64 = 1_828_800;

#[test]
fn a_picture_is_stored_and_drawn_in_its_frame() {
    let original = deck();
    let mut engine = open(&original);
    let result = engine
        .apply_transaction(&add_op(X, Y, CX, CY, "png", &halves_png()))
        .expect("add_picture");
    let new_id = ObjectId::derive_shape(SLIDE_PART, 4);
    assert!(
        result.contains(&format!(r#""created":"{}""#, new_id.to_hex())),
        "{result}"
    );

    // Left quarter red, right quarter blue, outside the frame not.
    assert!(is_red(colour_at(&mut engine, X + CX / 4, Y + CY / 2)));
    assert!(is_blue(colour_at(&mut engine, X + 3 * CX / 4, Y + CY / 2)));
    assert!(!is_red(colour_at(&mut engine, X - 50_000, Y + CY / 2)));

    // The package: the image, its relationship, its content type.
    let bytes = engine.document_bytes().to_vec();
    assert!(member_names(&bytes).contains(&"/ppt/media/image1.png".to_string()));
    let rels = part_text(&bytes, "/ppt/slides/_rels/slide1.xml.rels");
    assert!(rels.contains(r#"Target="../media/image1.png""#), "{rels}");
    let types = part_text(&bytes, "/[Content_Types].xml");
    assert!(
        types.contains(r#"Extension="png" ContentType="image/png""#),
        "{types}"
    );
    let slide = part_text(&bytes, SLIDE_PART);
    assert!(
        slide.contains(
            r#"<p:cNvPr id="4" name="Picture 3"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/>"#
        ),
        "{slide}"
    );
    assert!(
        slide.contains(r#"<a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch>"#),
        "{slide}"
    );

    // The shape view reports a picture, uncropped.
    let view = engine
        .model_view(&format!(
            r#"{{"kind":"shape","object_id":"{}"}}"#,
            new_id.to_hex()
        ))
        .expect("shape view");
    assert!(
        view.contains(r#""crop":{"l":0,"t":0,"r":0,"b":0}"#),
        "{view}"
    );

    // Saved, it passes the loss check, opens again and draws the same.
    let (saved, _loss) = engine.serialize().expect("serialize");
    let mut again = open(&saved);
    assert!(is_red(colour_at(&mut again, X + CX / 4, Y + CY / 2)));
    assert!(is_blue(colour_at(&mut again, X + 3 * CX / 4, Y + CY / 2)));
}

/// A photo stored sideways is put upright by turning its frame: turned a
/// quarter clockwise, the red left half is on top.
#[test]
fn a_turned_frame_shows_the_picture_turned() {
    let mut engine = open(&deck());
    let op = add_op(X, Y, CX, CY, "png", &halves_png()).replace(
        r#""format":"png""#,
        r#""format":"png","rot_60kdeg":5400000,"flip_h":false"#,
    );
    engine.apply_transaction(&op).expect("add");
    let slide = part_text(engine.document_bytes(), SLIDE_PART);
    assert!(
        slide.contains(r#"<a:xfrm rot="5400000"><a:off x="914400" y="914400"/>"#),
        "{slide}"
    );
    let (mid_x, mid_y) = (X + CX / 2, Y + CY / 2);
    assert!(is_red(colour_at(&mut engine, mid_x, mid_y - CX / 4)));
    assert!(is_blue(colour_at(&mut engine, mid_x, mid_y + CX / 4)));
    let bad = add_op(X, Y, CX, CY, "png", &halves_png()).replace(
        r#""format":"png""#,
        r#""format":"png","rot_60kdeg":21600000"#,
    );
    assert_eq!(engine.apply_transaction(&bad).unwrap_err().code(), 8);
}

#[test]
fn a_second_picture_gets_its_own_part_and_relationship_and_undo_takes_one_away() {
    let original = deck();
    let mut engine = open(&original);
    engine
        .apply_transaction(&add_op(X, Y, CX, CY, "png", &halves_png()))
        .unwrap();
    let one = engine.document_bytes().to_vec();
    engine
        .apply_transaction(&add_op(0, 0, 400_000, 200_000, "png", &halves_png()))
        .unwrap();
    let bytes = engine.document_bytes().to_vec();
    let names = member_names(&bytes);
    assert!(
        names.contains(&"/ppt/media/image2.png".to_string()),
        "{names:?}"
    );
    let rels = part_text(&bytes, "/ppt/slides/_rels/slide1.xml.rels");
    assert!(
        rels.contains(r#"Id="rId3""#) && rels.contains("../media/image2.png"),
        "{rels}"
    );
    let types = part_text(&bytes, "/[Content_Types].xml");
    assert_eq!(
        types.matches(r#"Extension="png""#).count(),
        1,
        "one Default per extension"
    );
    assert!(part_text(&bytes, SLIDE_PART).contains(r#"name="Picture 4""#));

    engine
        .apply_transaction(r#"{"ops":[{"undo":{}}]}"#)
        .unwrap();
    assert_eq!(engine.document_bytes(), one.as_slice());
    engine
        .apply_transaction(r#"{"ops":[{"undo":{}}]}"#)
        .unwrap();
    assert!(engine.is_as_opened());
}

#[test]
fn a_jpeg_keeps_its_own_type_and_a_name_can_be_given() {
    let mut engine = open(&deck());
    // The bytes are not checked as JPEG here: the type is what was declared.
    let op = add_op(X, Y, CX, CY, "jpg", &halves_png()).replace(
        r#""format":"jpg""#,
        r#""format":"jpg","name":"Saturn & rings""#,
    );
    engine.apply_transaction(&op).expect("add");
    let bytes = engine.document_bytes().to_vec();
    assert!(member_names(&bytes).contains(&"/ppt/media/image1.jpeg".to_string()));
    assert!(part_text(&bytes, "/[Content_Types].xml")
        .contains(r#"Extension="jpeg" ContentType="image/jpeg""#));
    assert!(part_text(&bytes, SLIDE_PART).contains(r#"name="Saturn &amp; rings""#));
}

#[test]
fn what_cannot_be_a_picture_is_refused_and_nothing_changes() {
    let mut engine = open(&deck());
    let png = halves_png();
    for (op, code) in [
        (add_op(X, Y, CX, CY, "webp", &png), 8),
        (add_op(X, Y, 0, CY, "png", &png), 8),
        (add_op(X, Y, CX, -5, "png", &png), 8),
        (add_op(X, Y, CX, CY, "png", &png).replace(&base64(&png), "!!!"), 1),
        (add_op(X, Y, CX, CY, "png", &[]), 8),
        (
            r#"{"ops":[{"add_picture":{"slide":7,"off_emu":{"x":0,"y":0},"ext_emu":{"cx":5,"cy":5},"format":"png","image_base64":"AAAA"}}]}"#
                .to_string(),
            8,
        ),
    ] {
        let err = engine.apply_transaction(&op).expect_err("refused");
        assert_eq!(err.code(), code, "{err} for {}", &op[..op.len().min(160)]);
    }
    assert!(engine.is_as_opened());
    assert!(!engine.can_undo());
}

/// The slide's change is explained by `PictureInserted` at the right
/// index, and by nothing else.
#[test]
fn the_loss_detector_explains_the_new_picture() {
    let original = deck();
    let spec = NewPictureSpec {
        off: (X, Y),
        ext: (CX, CY),
        ..NewPictureSpec::default()
    };
    let (edited, new_id, changes) = add_picture_and_reserialize_recording(
        &original,
        SLIDE_PART,
        &spec,
        &halves_png(),
        ImageFormat::Png,
    )
    .expect("add");
    assert_eq!(new_id, ObjectId::derive_shape(SLIDE_PART, 4));
    assert!(changes.covers_part_content_change(SLIDE_PART));
    // The detector reads one part: the new media part, the relationship
    // and the content type are other parts, which the change log declares
    // (and `serialize`'s container check holds them to, above). What is
    // asked here is that the SLIDE's own change is explained.
    let explained = |op| {
        detect_losses(
            &original,
            &edited,
            SLIDE_PART,
            Some(EditTarget::Part),
            &[op],
        )
        .expect("detect")
        .unexplained
        .iter()
        .all(|row| row.part != SLIDE_PART)
    };
    for part in ["/ppt/media/image1.png", "/ppt/slides/_rels/slide1.xml.rels"] {
        assert!(
            changes
                .structure()
                .iter()
                .any(|c| format!("{c:?}").contains(part)),
            "{part} is declared: {changes:?}"
        );
    }
    assert!(explained(EditOpKind::PictureInserted { at_pic_index: 0 }));
    assert!(!explained(EditOpKind::PictureInserted { at_pic_index: 1 }));
    assert!(!explained(EditOpKind::ShapeInserted { at_sp_index: 1 }));
}
