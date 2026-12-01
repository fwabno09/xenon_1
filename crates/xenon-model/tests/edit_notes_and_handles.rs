//! Speaker notes, and the two slide-lifecycle ops that must respect them,
//! on the real `corpus/00_smoke/three-slides.pptx` -- a deck with no notes
//! master at all, so the first note creates one -- plus the handle fix:
//! a multi-handle preset is always written with its whole guide list.
//!
//! Every package shape asserted here was first checked the other way
//! round: PowerPoint itself opened the engine's output and read the notes
//! back (`Slides(i).NotesPage...TextRange.Text`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::edit::{
    delete_slide_and_reserialize_recording, duplicate_slide_and_reserialize_recording,
    read_notes_text, set_shape_adjust_and_reserialize_recording,
    set_shape_geometry_and_reserialize_recording, set_slide_notes_and_reserialize_recording,
    AdjustWrite, EditError,
};
use xenon_model::loss::{detect_losses, EditOpKind, EditTarget};
use xenon_model::object_id::ObjectId;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

fn three_slides() -> Vec<u8> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/00_smoke/three-slides.pptx");
    fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn part(package: &[u8], name: &str) -> Option<String> {
    let limits = OpcLimits::default();
    let inv = read_inventory(package, &limits).expect("package parses");
    let entry = inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(name))?;
    Some(
        String::from_utf8(
            read_member_bytes(package, entry, &limits)
                .expect("reads")
                .bytes,
        )
        .expect("utf-8"),
    )
}

fn part_names(package: &[u8]) -> Vec<String> {
    let inv = read_inventory(package, &OpcLimits::default()).expect("package parses");
    let mut names: Vec<String> = inv.members.iter().filter_map(|m| m.part_name()).collect();
    names.sort();
    names
}

fn notes_of(package: &[u8], notes_part: &str) -> Option<String> {
    let xml = part(package, notes_part)?;
    let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("parses");
    read_notes_text(&tree)
}

/// The first note in a deck that never had one builds what PowerPoint
/// builds: a notes master with its own copy of the theme, the notes page,
/// and every relationship, list entry and content type that ties them in.
#[test]
fn the_first_note_creates_the_notes_master_and_page() {
    let original = three_slides();
    assert!(part(&original, "/ppt/notesMasters/notesMaster1.xml").is_none());

    let (edited, changes) =
        set_slide_notes_and_reserialize_recording(&original, 1, "Line one\n\nLine three & more")
            .expect("notes on slide 2");
    let names = part_names(&edited);
    for expected in [
        "/ppt/notesMasters/notesMaster1.xml",
        "/ppt/notesMasters/_rels/notesMaster1.xml.rels",
        "/ppt/notesSlides/notesSlide1.xml",
        "/ppt/notesSlides/_rels/notesSlide1.xml.rels",
        "/ppt/theme/theme2.xml",
    ] {
        assert!(
            names.iter().any(|n| n == expected),
            "missing {expected}: {names:?}"
        );
        assert!(changes.covers_part_added(expected), "{expected} undeclared");
    }
    // The theme is the deck's own, byte for byte.
    assert_eq!(
        part(&edited, "/ppt/theme/theme2.xml"),
        part(&original, "/ppt/theme/theme1.xml")
    );

    let pres = part(&edited, "/ppt/presentation.xml").unwrap();
    let master_list = pres.find("<p:notesMasterIdLst>").expect("listed");
    assert!(
        pres.find("</p:sldMasterIdLst>").unwrap() < master_list
            && master_list < pres.find("<p:sldIdLst>").unwrap(),
        "notesMasterIdLst goes between the slide masters and the slides:\n{pres}"
    );
    let ct = part(&edited, "/[Content_Types].xml").unwrap();
    for (name, ty) in [
        ("/ppt/notesMasters/notesMaster1.xml", "notesMaster+xml"),
        ("/ppt/notesSlides/notesSlide1.xml", "notesSlide+xml"),
        ("/ppt/theme/theme2.xml", "theme+xml"),
    ] {
        assert!(
            ct.contains(&format!("PartName=\"{name}\" ContentType=\"application/vnd.openxmlformats-officedocument.{}", if ty == "theme+xml" { ty.to_string() } else { format!("presentationml.{ty}") })),
            "{name}:\n{ct}"
        );
    }
    let slide_rels = part(&edited, "/ppt/slides/_rels/slide2.xml.rels").unwrap();
    assert!(
        slide_rels.contains("Target=\"../notesSlides/notesSlide1.xml\""),
        "{slide_rels}"
    );
    let notes_rels = part(&edited, "/ppt/notesSlides/_rels/notesSlide1.xml.rels").unwrap();
    assert!(
        notes_rels.contains("Target=\"../slides/slide2.xml\""),
        "{notes_rels}"
    );
    assert!(
        notes_rels.contains("Target=\"../notesMasters/notesMaster1.xml\""),
        "{notes_rels}"
    );

    assert_eq!(
        notes_of(&edited, "/ppt/notesSlides/notesSlide1.xml").as_deref(),
        Some("Line one\n\nLine three & more")
    );

    // A second note reuses the master.
    let (again, _) =
        set_slide_notes_and_reserialize_recording(&edited, 0, "Opening").expect("slide 1");
    let names = part_names(&again);
    assert_eq!(
        names
            .iter()
            .filter(|n| n.starts_with("/ppt/notesMasters/notesMaster"))
            .count(),
        1,
        "one notes master, shared: {names:?}"
    );
    assert_eq!(
        notes_of(&again, "/ppt/notesSlides/notesSlide2.xml").as_deref(),
        Some("Opening")
    );
}

/// Editing notes in place replaces the body text and nothing else, and
/// the loss detector agrees.
#[test]
fn editing_existing_notes_replaces_only_the_body_text() {
    let (with_notes, _) =
        set_slide_notes_and_reserialize_recording(&three_slides(), 0, "First").expect("create");
    let (edited, changes) =
        set_slide_notes_and_reserialize_recording(&with_notes, 0, "Second\nThird").expect("edit");
    assert!(changes.covers_part_content_change("/ppt/notesSlides/notesSlide1.xml"));
    assert_eq!(
        part_names(&edited),
        part_names(&with_notes),
        "no part added or removed"
    );
    assert_eq!(
        notes_of(&edited, "/ppt/notesSlides/notesSlide1.xml").as_deref(),
        Some("Second\nThird")
    );
    let before = part(&with_notes, "/ppt/notesSlides/notesSlide1.xml").unwrap();
    let after = part(&edited, "/ppt/notesSlides/notesSlide1.xml").unwrap();
    let cut = |s: &str| s[..s.find("<p:txBody>").unwrap()].to_string();
    // Everything up to the body's text is untouched -- the slide image
    // placeholder included.
    assert_eq!(cut(&before), cut(&after));

    let summary = detect_losses(
        &with_notes,
        &edited,
        "/ppt/notesSlides/notesSlide1.xml",
        Some(EditTarget::Part),
        &[EditOpKind::SlideNotesSet],
    )
    .expect("detects");
    assert!(summary.is_clean(), "{:?}", summary.unexplained);

    // Clearing keeps the page, with one empty paragraph.
    let (cleared, _) = set_slide_notes_and_reserialize_recording(&edited, 0, "").expect("clear");
    assert_eq!(
        notes_of(&cleared, "/ppt/notesSlides/notesSlide1.xml").as_deref(),
        Some("")
    );
}

/// Nothing to clear is nothing to do: empty notes on a slide with no notes
/// page leave the package exactly as it was.
#[test]
fn empty_notes_on_a_slide_without_notes_change_nothing() {
    let original = three_slides();
    let (edited, _) = set_slide_notes_and_reserialize_recording(&original, 2, "").expect("noop");
    assert_eq!(edited, original);
    let err = set_slide_notes_and_reserialize_recording(&original, 0, "bad \u{1} char")
        .expect_err("XML cannot carry U+0001");
    assert!(
        matches!(err, EditError::InvalidNotesText { slide_index: 0 }),
        "{err:?}"
    );
    let err =
        set_slide_notes_and_reserialize_recording(&original, 3, "x").expect_err("past the end");
    assert!(
        matches!(err, EditError::SlideIndexOutOfRange { .. }),
        "{err:?}"
    );
}

/// A duplicate gets its OWN notes page, pointed back at the copy -- two
/// slides sharing one notes page is a file PowerPoint repairs.
#[test]
fn a_duplicated_slide_gets_its_own_copy_of_the_notes() {
    let (with_notes, _) =
        set_slide_notes_and_reserialize_recording(&three_slides(), 0, "Original notes")
            .expect("notes");
    let (dup, new_slide, changes) =
        duplicate_slide_and_reserialize_recording(&with_notes, 0).expect("duplicate");
    assert!(changes.covers_part_added("/ppt/notesSlides/notesSlide2.xml"));
    let file = new_slide.rsplit('/').next().unwrap();
    let copy_rels = part(&dup, &format!("/ppt/slides/_rels/{file}.rels")).unwrap();
    assert!(
        copy_rels.contains("Target=\"../notesSlides/notesSlide2.xml\""),
        "{copy_rels}"
    );
    let original_rels = part(&dup, "/ppt/slides/_rels/slide1.xml.rels").unwrap();
    assert!(
        original_rels.contains("Target=\"../notesSlides/notesSlide1.xml\""),
        "{original_rels}"
    );
    let notes_rels = part(&dup, "/ppt/notesSlides/_rels/notesSlide2.xml.rels").unwrap();
    assert!(
        notes_rels.contains(&format!("Target=\"../slides/{file}\"")),
        "{notes_rels}"
    );
    assert_eq!(
        notes_of(&dup, "/ppt/notesSlides/notesSlide2.xml").as_deref(),
        Some("Original notes")
    );
}

/// Deleting a slide removes the notes page it owns, so nothing is left
/// pointing at a slide that no longer exists.
#[test]
fn deleting_a_slide_removes_its_notes_page() {
    let (with_notes, _) =
        set_slide_notes_and_reserialize_recording(&three_slides(), 1, "Doomed").expect("notes");
    let (deleted, changes) =
        delete_slide_and_reserialize_recording(&with_notes, 1).expect("delete");
    let names = part_names(&deleted);
    assert!(
        !names.iter().any(|n| n.starts_with("/ppt/notesSlides/")),
        "{names:?}"
    );
    assert!(changes.covers_part_removed("/ppt/notesSlides/notesSlide1.xml"));
    let ct = part(&deleted, "/[Content_Types].xml").unwrap();
    assert!(!ct.contains("notesSlide1.xml"), "{ct}");
    // The master stays: other slides may gain notes later.
    assert!(names
        .iter()
        .any(|n| n == "/ppt/notesMasters/notesMaster1.xml"));
}

// ----------------------------------------------------------------- handles

fn snip_shape_deck() -> (Vec<u8>, ObjectId) {
    // three-slides' slide 1 has no shapes of its own; give it one with a
    // known id through the geometry op's own target -- the title from
    // `edit.rs`'s fixtures is not available here, so add via the real
    // `one-title.pptx` instead.
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/00_smoke/one-title.pptx");
    let bytes = fs::read(path).expect("one-title");
    let slide = "/ppt/slides/slide1.xml";
    let xml = part(&bytes, slide).unwrap();
    let id: u32 = xml
        .split("<p:cNvPr id=\"")
        .nth(2)
        .and_then(|s| s.split('"').next())
        .and_then(|s| s.parse().ok())
        .expect("the title's cNvPr id");
    (bytes, ObjectId::derive_shape(slide, id))
}

/// A preset with two handles is written with BOTH, the untouched one at
/// PowerPoint's default -- `adj1` alone on a `snip2SameRect` is a file
/// PowerPoint refuses to open.
#[test]
fn a_multi_handle_preset_is_written_with_its_whole_guide_list() {
    let (deck, id) = snip_shape_deck();
    let slide = "/ppt/slides/slide1.xml";
    for (preset, edit, expected) in [
        (
            "snip2SameRect",
            AdjustWrite {
                adj1: Some(40_000),
                ..AdjustWrite::default()
            },
            r#"<a:avLst><a:gd name="adj1" fmla="val 40000"/><a:gd name="adj2" fmla="val 0"/></a:avLst>"#,
        ),
        (
            "leftArrow",
            AdjustWrite {
                adj2: Some(30_000),
                ..AdjustWrite::default()
            },
            r#"<a:avLst><a:gd name="adj1" fmla="val 50000"/><a:gd name="adj2" fmla="val 30000"/></a:avLst>"#,
        ),
        (
            "roundRect",
            AdjustWrite {
                adj: Some(25_000),
                ..AdjustWrite::default()
            },
            r#"<a:avLst><a:gd name="adj" fmla="val 25000"/></a:avLst>"#,
        ),
    ] {
        let (shaped, _) =
            set_shape_geometry_and_reserialize_recording(&deck, slide, id, preset.to_string())
                .expect("geometry");
        let (adjusted, _) =
            set_shape_adjust_and_reserialize_recording(&shaped, slide, id, edit).expect("adjust");
        let xml = part(&adjusted, slide).unwrap();
        assert!(xml.contains(expected), "{preset}:\n{xml}");

        // A second edit to the other handle keeps the first's value.
        if preset == "snip2SameRect" {
            let (again, _) = set_shape_adjust_and_reserialize_recording(
                &adjusted,
                slide,
                id,
                AdjustWrite {
                    adj2: Some(5_000),
                    ..AdjustWrite::default()
                },
            )
            .expect("adjust again");
            let xml = part(&again, slide).unwrap();
            assert!(
                xml.contains(
                    r#"<a:gd name="adj1" fmla="val 40000"/><a:gd name="adj2" fmla="val 5000"/>"#
                ),
                "{xml}"
            );
        }
    }
}
