//! Picture fills: embedding an image, replacing one, refusing one.

use super::*;

/// **A picture fill is four things, and a package missing any one of
/// them is broken.** The media part, the relationship to it, the
/// content-type declaration for its extension, and the `a:blipFill`
/// that names the relationship.
///
/// The last assertion is the one that matters most: it follows the
/// `r:embed` through the relationship to a part that is actually in
/// the package, which is the only way to tell a working picture fill
/// from four plausible-looking pieces that do not line up.
#[test]
fn a_picture_fill_embeds_the_image_and_every_reference_to_it() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    let txn = format!(
        r#"{{"ops":[{{"set_shape_picture_fill":{{"target":"{shape}","format":"png",
               "image_base64":"{}"}}}}]}}"#,
        tiny_png_base64()
    );
    engine
        .apply_transaction(&txn)
        .expect("the picture must apply");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let limits = OpcLimits::default();
    let inventory = read_inventory(&bytes, &limits).expect("read back");
    let names: Vec<String> = inventory
        .members
        .iter()
        .filter_map(|m| m.part_name())
        .collect();

    assert!(
        names.iter().any(|n| n == "/ppt/media/image1.png"),
        "the image must be a part: {names:?}"
    );
    let ct = part_text(&bytes, "/[Content_Types].xml");
    assert!(
        ct.contains(r#"<Default Extension="png" ContentType="image/png"/>"#),
        "the extension must be declared:\n{ct}"
    );

    let slide = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(slide.contains("<a:blipFill>"), "{slide}");
    assert!(
        slide.contains("<a:stretch><a:fillRect/></a:stretch>"),
        "{slide}"
    );

    // Follow the reference rather than trusting that it looks right.
    let key = "embed=\"";
    let from = slide.find(key).expect("an r:embed") + key.len();
    let rid = &slide[from..from + slide[from..].find('"').expect("closed")];
    let rels = part_text(&bytes, "/ppt/slides/_rels/slide1.xml.rels");
    let row = rels
        .split("<Relationship")
        .find(|r| r.contains(&format!("Id=\"{rid}\"")))
        .unwrap_or_else(|| panic!("{rid} must be in the slide's rels:\n{rels}"));
    assert!(
        row.contains("/image"),
        "it must be an image relationship: {row}"
    );
    assert!(
        row.contains("../media/image1.png"),
        "and point at the part that exists: {row}"
    );

    // The stored bytes are the ones handed in.
    let stored = member_bytes(&bytes, "/ppt/media/image1.png");
    assert_eq!(
        stored,
        tiny_png(),
        "the image must round-trip byte for byte"
    );
}

/// **A picture fill this engine wrote is not permanent either.**
///
/// Same claim as the gradient round trip, and the same reason it
/// needs making: a recognizer that only ever answered "no" for
/// `a:blipFill` would leave a shape stuck the moment it got a
/// picture.
#[test]
fn a_picture_fill_this_engine_wrote_can_be_replaced() {
    let mut engine = open_real_fixture("one-title.pptx");
    let shape = "5329802510274a490de252469825e827";
    let picture = format!(
        r#"{{"ops":[{{"set_shape_picture_fill":{{"target":"{shape}","format":"png",
               "image_base64":"{}"}}}}]}}"#,
        tiny_png_base64()
    );
    let solid = format!(
        r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"112233"}}}}}}]}}"#
    );

    engine.apply_transaction(&picture).expect("picture");
    engine.apply_transaction(&solid).expect("picture -> solid");
    engine
        .apply_transaction(&picture)
        .expect("solid -> picture again");

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let slide = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(
        slide.contains("<a:blipFill>"),
        "ends on the picture:\n{slide}"
    );

    // **The documented waste**: the first image is still in the
    // package, unreferenced. Asserted rather than left implicit,
    // because it is a real property a reader should know about.
    let limits = OpcLimits::default();
    let inventory = read_inventory(&bytes, &limits).expect("read back");
    let media: Vec<String> = inventory
        .members
        .iter()
        .filter_map(|m| m.part_name())
        .filter(|n| n.starts_with("/ppt/media/"))
        .collect();
    assert_eq!(
        media.len(),
        2,
        "replacing a picture leaves the old image behind: {media:?}"
    );
}

/// **An authored picture fill is not overwritten**: a `a:blipFill`
/// carrying a crop or an image effect holds intent this engine
/// cannot rewrite, so it is refused — the counter-case that proves
/// the recognizer discriminates rather than always agreeing.
#[test]
fn an_authored_picture_fill_is_not_overwritten() {
    let shape = "5329802510274a490de252469825e827";
    let authored = concat!(
        r#"<a:blipFill rotWithShape="1">"#,
        r#"<a:blip r:embed="rId1"><a:duotone><a:prstClr val="black"/></a:duotone></a:blip>"#,
        r#"<a:srcRect l="10000" t="10000"/>"#,
        r#"<a:stretch><a:fillRect/></a:stretch></a:blipFill>"#,
    );
    let mut engine = fixture_with_shape_fill(authored);

    let txn = format!(
        r#"{{"ops":[{{"set_shape_fill":{{"target":"{shape}","fill":{{"solid":"112233"}}}}}}]}}"#
    );
    let err = engine
        .apply_transaction(&txn)
        .expect_err("a cropped, duotoned picture must not be flattened");
    assert!(
        err.message().contains("cannot read all of it"),
        "the refusal should say why: {}",
        err.message()
    );

    let (bytes, _loss) = engine.serialize().expect("serialize");
    let slide = part_text(&bytes, "/ppt/slides/slide1.xml");
    assert!(slide.contains("a:duotone"), "the effect survived:\n{slide}");
    assert!(slide.contains("a:srcRect"), "the crop survived:\n{slide}");
}

/// Image bytes this engine will not embed, and a format it does not
/// know, are each refused before anything is written.
#[test]
fn a_picture_fill_refuses_what_it_will_not_embed() {
    let shape = "5329802510274a490de252469825e827";
    for (txn, why) in [
        (
            format!(
                r#"{{"ops":[{{"set_shape_picture_fill":{{"target":"{shape}","format":"png","image_base64":""}}}}]}}"#
            ),
            "an empty image",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_picture_fill":{{"target":"{shape}","format":"svg","image_base64":"{}"}}}}]}}"#,
                tiny_png_base64()
            ),
            "a format the engine does not embed",
        ),
        (
            format!(
                r#"{{"ops":[{{"set_shape_picture_fill":{{"target":"{shape}","format":"png","image_base64":"not base64!"}}}}]}}"#
            ),
            "an unparseable payload",
        ),
    ] {
        let mut engine = open_real_fixture("one-title.pptx");
        assert!(
            engine.apply_transaction(&txn).is_err(),
            "{why} must be refused"
        );
    }
}
