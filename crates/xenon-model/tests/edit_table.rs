//! Tables: making one, typing in its cells, adding and removing its rows
//! and columns, sizing them.
//!
//! Two kinds of table are edited here. One is the table
//! `add_table_and_reserialize_recording` makes, on a real checked-in
//! fixture (`corpus/00_smoke/one-title.pptx`). The other is a table of
//! the shape PowerPoint writes -- a table style named by id, ids on its
//! columns and rows, formatted runs, a line break, a field, a cell with
//! no text body -- written out here and put into that fixture's slide,
//! because the claim that matters most for a table made elsewhere is
//! what an edit leaves alone.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::edit::{
    add_table_and_reserialize_recording, edit_table_and_reserialize_recording,
    replace_parts_and_reserialize_recording, table_facts, EditError, NewTableSpec, TableEdit,
    TableEditError, TableFacts, TABLE_MAX_LINES, TABLE_MAX_SIZE_EMU, TABLE_MIN_SIZE_EMU,
};
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::ShapeNode;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

const SLIDE: &str = "/ppt/slides/slide1.xml";
const TABLE_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/table";

fn one_title() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join("one-title.pptx");
    fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The slide part of a package, as text.
fn slide_xml(pptx: &[u8]) -> String {
    let package =
        Package::open(pptx, &OpcLimits::default(), &XmlLimits::default()).expect("package opens");
    String::from_utf8(package.part(SLIDE).expect("the slide").bytes().to_vec()).expect("utf-8")
}

/// What an editor is told about the table `id` on the slide.
fn facts(pptx: &[u8], id: ObjectId) -> TableFacts {
    let xml = slide_xml(pptx);
    let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("the slide parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, SLIDE, &mut diags)
        .expect("the slide lifts")
        .expect("a slide bears shapes");
    let frame = lifted
        .tree
        .shapes
        .iter()
        .find_map(|node| match node {
            ShapeNode::GraphicFrame(frame) if node.id() == id => Some(frame.at.node),
            _ => None,
        })
        .expect("the table's frame");
    table_facts(&tree, frame).expect("the frame holds a table")
}

/// The ids of the slide's top-level shapes, in drawing order.
fn shape_ids(pptx: &[u8]) -> Vec<ObjectId> {
    let xml = slide_xml(pptx);
    let tree = RawTree::parse(xml.as_bytes(), &XmlLimits::default()).expect("the slide parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, SLIDE, &mut diags).unwrap().unwrap();
    lifted.tree.shapes.iter().map(ShapeNode::id).collect()
}

/// A 3-row, 4-column table on the fixture's slide, 8,000,000 by
/// 1,200,000 EMU.
fn with_table() -> (Vec<u8>, ObjectId) {
    let spec = NewTableSpec {
        rows: 3,
        cols: 4,
        off: (500_000, 2_000_000),
        ext: (8_000_000, 1_200_000),
    };
    let (bytes, id, _) =
        add_table_and_reserialize_recording(&one_title(), SLIDE, spec).expect("a table is added");
    (bytes, id)
}

fn edit(pptx: &[u8], id: ObjectId, edit: TableEdit) -> Vec<u8> {
    edit_table_and_reserialize_recording(pptx, SLIDE, id, &edit)
        .unwrap_or_else(|e| panic!("{edit:?} is accepted: {e}"))
        .0
}

fn refusal(pptx: &[u8], id: ObjectId, edit: TableEdit) -> TableEditError {
    edit_table_and_reserialize_recording(pptx, SLIDE, id, &edit)
        .err()
        .unwrap_or_else(|| panic!("{edit:?} is refused"))
}

fn texts(facts: &TableFacts) -> Vec<Vec<&str>> {
    facts
        .cells
        .iter()
        .map(|row| row.iter().map(|cell| cell.text.as_str()).collect())
        .collect()
}

/// The frame's own size as written: `p:xfrm/a:ext` of the last graphic
/// frame on the slide.
fn frame_ext(pptx: &[u8]) -> (i64, i64) {
    let xml = slide_xml(pptx);
    let frame = &xml[xml.rfind("<p:graphicFrame>").expect("a graphic frame")..];
    let ext = &frame[frame.find("<a:ext ").expect("the frame's a:ext")..];
    let attr = |name: &str| -> i64 {
        let from = ext.find(&format!("{name}=\"")).expect("the attribute") + name.len() + 2;
        let to = from + ext[from..].find('"').expect("its closing quote");
        ext[from..to].parse().expect("a whole number")
    };
    (attr("cx"), attr("cy"))
}

// ------------------------------------------------------------ a new table

#[test]
fn a_new_table_is_a_real_table_of_the_size_asked_for() {
    let before = one_title();
    let spec = NewTableSpec {
        rows: 3,
        cols: 4,
        off: (500_000, 2_000_000),
        ext: (8_000_000, 1_200_000),
    };
    let (bytes, id, changes) =
        add_table_and_reserialize_recording(&before, SLIDE, spec).expect("a table is added");

    // One more shape, on top of what was there, and nothing else touched.
    let (was, now) = (shape_ids(&before), shape_ids(&bytes));
    assert_eq!(now.len(), was.len() + 1);
    assert_eq!(&now[..was.len()], &was[..]);
    assert_eq!(now.last(), Some(&id));
    assert_eq!(changes.touches().len(), 1);
    assert_eq!(changes.touches()[0].part, SLIDE);
    assert!(
        changes.structure().is_empty(),
        "no part is added for a table"
    );

    let xml = slide_xml(&bytes);
    assert!(xml.contains(&format!("<a:graphicData uri=\"{TABLE_URI}\">")));
    assert!(xml.contains("<a:graphicFrameLocks noGrp=\"1\"/>"));
    assert!(xml.contains("<a:off x=\"500000\" y=\"2000000\"/>"));

    let facts = facts(&bytes, id);
    assert_eq!(facts.col_widths_emu, vec![2_000_000; 4]);
    assert_eq!(facts.row_heights_emu, vec![400_000; 3]);
    assert!(!facts.merged);
    assert_eq!(texts(&facts), vec![vec![""; 4]; 3]);
    assert_eq!(frame_ext(&bytes), (8_000_000, 1_200_000));
}

#[test]
fn a_new_tables_cells_say_how_they_look_by_the_themes_colours() {
    let (bytes, id) = with_table();
    let facts = facts(&bytes, id);
    for (r, row) in facts.cells.iter().enumerate() {
        for cell in row {
            assert_eq!(cell.sz_centipt, Some(1400));
            let ink = cell.color_xml.as_deref().expect("typed text has a colour");
            // The first row is the header: light text on the accent.
            assert_eq!(ink.contains("val=\"lt1\""), r == 0, "{ink}");
            assert_eq!(ink.contains("val=\"tx1\""), r != 0, "{ink}");
        }
    }
    let xml = slide_xml(&bytes);
    assert_eq!(xml.matches("<a:tc>").count(), 12);
    assert_eq!(xml.matches("<a:schemeClr val=\"accent1\"/>").count(), 4);
    assert_eq!(xml.matches("<a:lnL w=\"9525\"").count(), 12);
    assert_eq!(xml.matches("<a:lnB w=\"9525\"").count(), 12);
    assert!(xml.contains("<a:tblPr firstRow=\"1\">"));
    // No colour is written as a fixed one: the table is the deck's.
    assert!(!xml[xml.find("<a:tbl>").unwrap()..].contains("srgbClr"));
}

#[test]
fn a_table_of_one_row_has_no_header() {
    let spec = NewTableSpec {
        rows: 1,
        cols: 2,
        off: (0, 0),
        ext: (4_000_000, 400_000),
    };
    let (bytes, _, _) = add_table_and_reserialize_recording(&one_title(), SLIDE, spec).unwrap();
    let xml = slide_xml(&bytes);
    assert!(!xml.contains("accent1"));
    assert!(xml.contains("<a:tblPr>"));
}

#[test]
fn a_table_that_cannot_be_made_is_refused_whole() {
    let before = one_title();
    let spec = |rows, cols, cx, cy| NewTableSpec {
        rows,
        cols,
        off: (0, 0),
        ext: (cx, cy),
    };
    let refused = |s: NewTableSpec| {
        add_table_and_reserialize_recording(&before, SLIDE, s).expect_err("refused")
    };
    assert!(matches!(
        refused(spec(0, 3, 3_000_000, 1_000_000)),
        TableEditError::InvalidSize {
            what: "rows",
            value: 0
        }
    ));
    assert!(matches!(
        refused(spec(3, TABLE_MAX_LINES + 1, 30_000_000, 1_000_000)),
        TableEditError::InvalidSize {
            what: "columns",
            ..
        }
    ));
    // Room for three columns of less than a tenth of an inch each.
    assert!(matches!(
        refused(spec(2, 3, 3 * TABLE_MIN_SIZE_EMU - 1, 1_000_000)),
        TableEditError::InvalidSize { what: "column", .. }
    ));
    assert!(matches!(
        refused(spec(2, 3, 3_000_000, -5)),
        TableEditError::InvalidSize { what: "row", .. }
    ));
    assert!(matches!(
        add_table_and_reserialize_recording(
            &before,
            "/ppt/slides/slide9.xml",
            spec(2, 2, 3_000_000, 1_000_000)
        ),
        Err(TableEditError::Edit(EditError::PartNotFound { .. }))
    ));
}

// ---------------------------------------------------------------- typing

#[test]
fn text_typed_into_a_cell_takes_the_cells_own_look() {
    let (bytes, id) = with_table();
    let typed = edit(
        &bytes,
        id,
        TableEdit::CellText {
            row: 1,
            col: 2,
            text: "Rock & <dust>\nIce".to_string(),
        },
    );
    let facts_now = facts(&typed, id);
    let mut expected = vec![vec![""; 4]; 3];
    expected[1][2] = "Rock & <dust>\nIce";
    assert_eq!(texts(&facts_now), expected);
    assert_eq!(facts_now.cells[1][2].sz_centipt, Some(1400));

    // Two paragraphs, each one run in the size and colour the empty cell
    // promised, each still closed by the mark an empty paragraph is typed
    // in.
    let xml = slide_xml(&typed);
    let run =
        "<a:r><a:rPr sz=\"1400\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill></a:rPr>";
    assert!(xml.contains(&format!(
        "{run}<a:t>Rock &amp; &lt;dust&gt;</a:t></a:r><a:endParaRPr sz=\"1400\">"
    )));
    assert!(xml.contains(&format!(
        "{run}<a:t>Ice</a:t></a:r><a:endParaRPr sz=\"1400\">"
    )));
    // Nothing about the table's shape changed.
    assert_eq!(facts_now.col_widths_emu, facts(&bytes, id).col_widths_emu);
    assert_eq!(frame_ext(&typed), frame_ext(&bytes));
}

#[test]
fn a_cell_emptied_and_typed_in_again_still_looks_the_same() {
    let (bytes, id) = with_table();
    let cell = |text: &str| TableEdit::CellText {
        row: 0,
        col: 0,
        text: text.to_string(),
    };
    let typed = edit(&bytes, id, cell("Planet"));
    let emptied = edit(&typed, id, cell(""));
    // Emptied, the part is byte for byte the part before anything was typed.
    assert_eq!(slide_xml(&emptied), slide_xml(&bytes));
    let again = edit(&emptied, id, cell("Moon"));
    let facts = facts(&again, id);
    assert_eq!(facts.cells[0][0].text, "Moon");
    assert_eq!(facts.cells[0][0].sz_centipt, Some(1400));
    assert!(facts.cells[0][0]
        .color_xml
        .as_deref()
        .unwrap()
        .contains("lt1"));
}

#[test]
fn a_cell_edit_is_declared_as_one_touch_on_the_slide() {
    let (bytes, id) = with_table();
    let change = TableEdit::CellText {
        row: 2,
        col: 3,
        text: "x".to_string(),
    };
    let (_, changes) = edit_table_and_reserialize_recording(&bytes, SLIDE, id, &change).unwrap();
    assert_eq!(changes.touches().len(), 1);
    assert_eq!(changes.touches()[0].part, SLIDE);
    assert_eq!(
        changes.touches()[0].node_path.as_deref(),
        Some(format!("/graphicFrame[{}]/tbl/set_table_cell_text", id.to_hex()).as_str())
    );
}

// ----------------------------------------------------- rows and columns

#[test]
fn a_row_is_added_looking_like_the_row_it_is_a_copy_of() {
    let (bytes, id) = with_table();
    let filled = edit(
        &bytes,
        id,
        TableEdit::CellText {
            row: 2,
            col: 0,
            text: "last".to_string(),
        },
    );

    // At the end: a copy of the last row, without its text.
    let grown = edit(&filled, id, TableEdit::InsertRow { at: 3, like: None });
    let f = facts(&grown, id);
    assert_eq!(f.row_heights_emu, vec![400_000; 4]);
    assert_eq!(texts(&f)[2], vec!["last", "", "", ""]);
    assert_eq!(texts(&f)[3], vec![""; 4]);
    assert!(f.cells[3][0].color_xml.as_deref().unwrap().contains("tx1"));
    assert_eq!(frame_ext(&grown), (8_000_000, 1_600_000));

    // Below the header, asked to look like the row under it: not a
    // second header.
    let below = edit(
        &filled,
        id,
        TableEdit::InsertRow {
            at: 1,
            like: Some(1),
        },
    );
    let f = facts(&below, id);
    assert!(f.cells[1][0].color_xml.as_deref().unwrap().contains("tx1"));
    assert_eq!(slide_xml(&below).matches("val=\"accent1\"").count(), 4);

    // Above everything: a copy of the first row.
    let above = edit(&filled, id, TableEdit::InsertRow { at: 0, like: None });
    assert_eq!(slide_xml(&above).matches("val=\"accent1\"").count(), 8);
    assert_eq!(texts(&facts(&above, id))[3], vec!["last", "", "", ""]);
}

#[test]
fn a_row_is_removed_and_the_frame_follows() {
    let (bytes, id) = with_table();
    let marked = edit(
        &bytes,
        id,
        TableEdit::CellText {
            row: 1,
            col: 1,
            text: "going".to_string(),
        },
    );
    let shorter = edit(&marked, id, TableEdit::DeleteRow { row: 1 });
    let f = facts(&shorter, id);
    assert_eq!(f.row_heights_emu.len(), 2);
    assert!(!slide_xml(&shorter).contains("going"));
    assert_eq!(frame_ext(&shorter), (8_000_000, 800_000));
}

#[test]
fn a_column_added_makes_the_table_wider_unless_told_to_keep_its_width() {
    let (bytes, id) = with_table();
    let marked = edit(
        &bytes,
        id,
        TableEdit::CellText {
            row: 1,
            col: 3,
            text: "end".to_string(),
        },
    );

    let wider = edit(
        &marked,
        id,
        TableEdit::InsertColumn {
            at: 4,
            like: None,
            keep_width: false,
        },
    );
    let f = facts(&wider, id);
    assert_eq!(f.col_widths_emu, vec![2_000_000; 5]);
    assert!(f.cells.iter().all(|row| row.len() == 5));
    assert_eq!(texts(&f)[1], vec!["", "", "", "end", ""]);
    assert_eq!(frame_ext(&wider), (10_000_000, 1_200_000));

    let kept = edit(
        &marked,
        id,
        TableEdit::InsertColumn {
            at: 0,
            like: None,
            keep_width: true,
        },
    );
    let f = facts(&kept, id);
    assert_eq!(f.col_widths_emu, vec![1_600_000; 5]);
    assert_eq!(texts(&f)[1], vec!["", "", "", "", "end"]);
    assert_eq!(frame_ext(&kept), (8_000_000, 1_200_000));
    // The new column's cells look like the column they were copied from:
    // header on top, body below.
    assert_eq!(slide_xml(&kept).matches("val=\"accent1\"").count(), 5);
}

#[test]
fn keeping_the_width_shares_it_out_to_the_last_emu() {
    let spec = NewTableSpec {
        rows: 2,
        cols: 3,
        off: (0, 0),
        ext: (1_000_000, 800_000),
    };
    let (bytes, id, _) = add_table_and_reserialize_recording(&one_title(), SLIDE, spec).unwrap();
    // Three columns of 333,333: the table is 999,999 wide.
    assert_eq!(frame_ext(&bytes).0, 999_999);
    let kept = edit(
        &bytes,
        id,
        TableEdit::InsertColumn {
            at: 1,
            like: None,
            keep_width: true,
        },
    );
    let f = facts(&kept, id);
    assert_eq!(f.col_widths_emu.iter().sum::<i64>(), 999_999);
    assert_eq!(frame_ext(&kept).0, 999_999);
    assert!(
        f.col_widths_emu
            .iter()
            .all(|w| (249_999..=250_002).contains(w)),
        "{:?}",
        f.col_widths_emu
    );
}

#[test]
fn a_column_is_removed_from_every_row() {
    let (bytes, id) = with_table();
    let marked = edit(
        &bytes,
        id,
        TableEdit::CellText {
            row: 2,
            col: 1,
            text: "going".to_string(),
        },
    );
    let narrower = edit(&marked, id, TableEdit::DeleteColumn { col: 1 });
    let f = facts(&narrower, id);
    assert_eq!(f.col_widths_emu, vec![2_000_000; 3]);
    assert!(f.cells.iter().all(|row| row.len() == 3));
    assert!(!slide_xml(&narrower).contains("going"));
    assert_eq!(frame_ext(&narrower), (6_000_000, 1_200_000));
}

#[test]
fn a_column_and_a_row_are_sized_and_the_frame_follows() {
    let (bytes, id) = with_table();
    let wide = edit(
        &bytes,
        id,
        TableEdit::ColumnWidth {
            col: 0,
            w_emu: 3_000_000,
        },
    );
    assert_eq!(
        facts(&wide, id).col_widths_emu,
        vec![3_000_000, 2_000_000, 2_000_000, 2_000_000]
    );
    assert_eq!(frame_ext(&wide), (9_000_000, 1_200_000));

    let tall = edit(
        &wide,
        id,
        TableEdit::RowHeight {
            row: 2,
            h_emu: 900_000,
        },
    );
    assert_eq!(
        facts(&tall, id).row_heights_emu,
        vec![400_000, 400_000, 900_000]
    );
    assert_eq!(frame_ext(&tall), (9_000_000, 1_700_000));
}

#[test]
fn what_a_table_cannot_do_is_refused_and_says_why() {
    let (bytes, id) = with_table();
    assert!(matches!(
        refusal(&bytes, id, TableEdit::DeleteRow { row: 3 }),
        TableEditError::OutOfRange {
            what: "row",
            index: 3,
            count: 3
        }
    ));
    assert!(matches!(
        refusal(
            &bytes,
            id,
            TableEdit::CellText {
                row: 0,
                col: 4,
                text: String::new()
            }
        ),
        TableEditError::OutOfRange {
            what: "column",
            index: 4,
            count: 4
        }
    ));
    assert!(matches!(
        refusal(&bytes, id, TableEdit::InsertRow { at: 4, like: None }),
        TableEditError::OutOfRange { what: "row", .. }
    ));
    assert!(matches!(
        refusal(
            &bytes,
            id,
            TableEdit::InsertRow {
                at: 1,
                like: Some(7)
            }
        ),
        TableEditError::OutOfRange {
            what: "row",
            index: 7,
            ..
        }
    ));
    assert!(matches!(
        refusal(
            &bytes,
            id,
            TableEdit::ColumnWidth {
                col: 0,
                w_emu: TABLE_MIN_SIZE_EMU - 1
            }
        ),
        TableEditError::InvalidSize { what: "column", .. }
    ));
    assert!(matches!(
        refusal(
            &bytes,
            id,
            TableEdit::RowHeight {
                row: 0,
                h_emu: TABLE_MAX_SIZE_EMU + 1
            }
        ),
        TableEditError::InvalidSize { what: "row", .. }
    ));
    assert!(matches!(
        refusal(
            &bytes,
            id,
            TableEdit::CellText {
                row: 0,
                col: 0,
                text: "a\u{1}b".to_string()
            }
        ),
        TableEditError::InvalidText
    ));

    // The title is a shape, not a table; and an id nothing has.
    let title = shape_ids(&bytes)[0];
    assert!(matches!(
        refusal(&bytes, title, TableEdit::DeleteRow { row: 0 }),
        TableEditError::NotATable { .. }
    ));
    let nobody = ObjectId::derive_shape(SLIDE, 9_999);
    assert!(matches!(
        refusal(&bytes, nobody, TableEdit::DeleteRow { row: 0 }),
        TableEditError::Edit(EditError::ShapeNotFound { .. })
    ));
}

#[test]
fn a_table_keeps_its_last_row_and_column_and_stops_at_its_most() {
    let spec = NewTableSpec {
        rows: 1,
        cols: 1,
        off: (0, 0),
        ext: (2_000_000, 400_000),
    };
    let (mut bytes, id, _) =
        add_table_and_reserialize_recording(&one_title(), SLIDE, spec).unwrap();
    assert!(matches!(
        refusal(&bytes, id, TableEdit::DeleteRow { row: 0 }),
        TableEditError::LastOne { what: "row" }
    ));
    assert!(matches!(
        refusal(&bytes, id, TableEdit::DeleteColumn { col: 0 }),
        TableEditError::LastOne { what: "column" }
    ));
    for _ in 1..TABLE_MAX_LINES {
        bytes = edit(&bytes, id, TableEdit::InsertRow { at: 0, like: None });
    }
    assert_eq!(
        facts(&bytes, id).row_heights_emu.len(),
        TABLE_MAX_LINES as usize
    );
    assert!(matches!(
        refusal(&bytes, id, TableEdit::InsertRow { at: 0, like: None }),
        TableEditError::Full { what: "row" }
    ));
}

// ------------------------------------------- a table made somewhere else

/// A table of the shape PowerPoint writes: a named style, ids on the
/// columns and the rows, a cell of two differently formatted runs with a
/// line break and a field, a cell with no text body, and one with
/// nothing in it at all.
const MADE_ELSEWHERE: &str = concat!(
    "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"7\" name=\"Table 6\"/>",
    "<p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/>",
    "</p:nvGraphicFramePr>\n  <p:xfrm><a:off x=\"100\" y=\"200\"/><a:ext cx=\"3000000\" cy=\"800000\"/></p:xfrm>",
    "<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\">",
    "<a:tbl><a:tblPr firstRow=\"1\" bandRow=\"1\">",
    "<a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId></a:tblPr>",
    "<a:tblGrid>\n",
    "<a:gridCol w=\"1000000\"><a:extLst><a:ext uri=\"{9D8B030D-6E8A-4147-A177-3AD203B41FA5}\">",
    "<a16:colId xmlns:a16=\"http://schemas.microsoft.com/office/drawing/2014/main\" val=\"11\"/>",
    "</a:ext></a:extLst></a:gridCol>\n",
    "<a:gridCol w=\"2000000\"/>",
    "</a:tblGrid>",
    "<a:tr h=\"400000\">",
    "<a:tc><a:txBody><a:bodyPr wrap=\"square\"/><a:lstStyle/>",
    "<a:p><a:pPr algn=\"ctr\"/>",
    "<a:r><a:rPr lang=\"en-GB\" sz=\"2000\" b=\"1\"><a:solidFill><a:srgbClr val=\"C00000\"/></a:solidFill></a:rPr><a:t>Big</a:t></a:r>",
    "<a:br><a:rPr lang=\"en-GB\"/></a:br>",
    "<a:r><a:rPr lang=\"en-GB\" i=\"1\"/><a:t>small</a:t></a:r>",
    "<a:fld id=\"{B1F2A3C4-0000-4000-8000-000000000001}\" type=\"slidenum\"><a:rPr lang=\"en-GB\"/><a:t>4</a:t></a:fld>",
    "<a:endParaRPr lang=\"en-GB\"/></a:p></a:txBody>",
    "<a:tcPr marL=\"0\" anchor=\"ctr\"><a:noFill/></a:tcPr></a:tc>",
    "<a:tc><a:tcPr/></a:tc>",
    "<a:extLst><a:ext uri=\"{0D108BD9-81ED-4DB2-BD59-A6C34878D82A}\">",
    "<a16:rowId xmlns:a16=\"http://schemas.microsoft.com/office/drawing/2014/main\" val=\"21\"/>",
    "</a:ext></a:extLst></a:tr>",
    "<a:tr h=\"400000\">",
    "<a:tc/>",
    "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-GB\" sz=\"1100\"/></a:p></a:txBody><a:tcPr/></a:tc>",
    "</a:tr>",
    "</a:tbl></a:graphicData></a:graphic></p:graphicFrame>",
);

/// The fixture with `table` on its slide, after the title.
fn with_table_xml(table: &str) -> (Vec<u8>, ObjectId) {
    let before = one_title();
    let xml = slide_xml(&before).replace("</p:spTree>", &format!("{table}</p:spTree>"));
    let (bytes, _) =
        replace_parts_and_reserialize_recording(&before, &[(SLIDE, xml.as_bytes(), "/p:sld")])
            .expect("the slide is replaced");
    (bytes, ObjectId::derive_shape(SLIDE, 7))
}

#[test]
fn a_table_made_elsewhere_is_read_as_it_is() {
    let (bytes, id) = with_table_xml(MADE_ELSEWHERE);
    let f = facts(&bytes, id);
    assert_eq!(f.col_widths_emu, vec![1_000_000, 2_000_000]);
    assert_eq!(f.row_heights_emu, vec![400_000, 400_000]);
    assert!(!f.merged);
    // A line break is a line; a field's text is text.
    assert_eq!(texts(&f), vec![vec!["Big\nsmall4", ""], vec!["", ""]]);
    // Typed text looks like the first run: or, with no run, the end mark.
    assert_eq!(f.cells[0][0].sz_centipt, Some(2000));
    assert!(f.cells[0][0]
        .color_xml
        .as_deref()
        .unwrap()
        .contains("C00000"));
    assert_eq!(f.cells[0][1].sz_centipt, None);
    assert_eq!(f.cells[1][1].sz_centipt, Some(1100));
    assert_eq!(f.cells[1][1].color_xml, None);
    // No cell of it is merged with another.
    assert!(f
        .cells
        .iter()
        .flatten()
        .all(|c| c.grid_span == 1 && c.row_span == 1 && !c.covered));
}

#[test]
fn typing_in_a_table_made_elsewhere_changes_that_cell_and_nothing_else() {
    let (bytes, id) = with_table_xml(MADE_ELSEWHERE);
    let before = slide_xml(&bytes);
    let typed = edit(
        &bytes,
        id,
        TableEdit::CellText {
            row: 0,
            col: 0,
            text: "One\n\nThree".to_string(),
        },
    );
    let after = slide_xml(&typed);

    let look = "<a:rPr lang=\"en-GB\" sz=\"2000\" b=\"1\"><a:solidFill><a:srgbClr val=\"C00000\"/></a:solidFill></a:rPr>";
    let end = "<a:endParaRPr lang=\"en-GB\" sz=\"2000\" b=\"1\"><a:solidFill><a:srgbClr val=\"C00000\"/></a:solidFill></a:endParaRPr>";
    let para = "<a:p><a:pPr algn=\"ctr\"/>";
    let new_cell = format!(
        "<a:tc><a:txBody><a:bodyPr wrap=\"square\"/><a:lstStyle/>\
         {para}<a:r>{look}<a:t>One</a:t></a:r>{end}</a:p>\
         {para}{end}</a:p>\
         {para}<a:r>{look}<a:t>Three</a:t></a:r>{end}</a:p>\
         </a:txBody><a:tcPr marL=\"0\" anchor=\"ctr\"><a:noFill/></a:tcPr></a:tc>"
    );
    // Everything before the cell and everything after it is as it was.
    let cell_from = before.find("<a:tc>").unwrap();
    let cell_to = before.find("<a:tc><a:tcPr/></a:tc>").unwrap();
    assert_eq!(
        after,
        format!("{}{new_cell}{}", &before[..cell_from], &before[cell_to..])
    );
}

#[test]
fn cells_with_no_text_body_can_be_typed_in() {
    let (bytes, id) = with_table_xml(MADE_ELSEWHERE);
    // `<a:tc><a:tcPr/></a:tc>`: the body goes before the properties.
    let a = edit(
        &bytes,
        id,
        TableEdit::CellText {
            row: 0,
            col: 1,
            text: "in".to_string(),
        },
    );
    assert!(slide_xml(&a).contains(
        "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>in</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>"
    ));
    // `<a:tc/>`: opened to hold it.
    let b = edit(
        &a,
        id,
        TableEdit::CellText {
            row: 1,
            col: 0,
            text: "too".to_string(),
        },
    );
    assert!(slide_xml(&b).contains(
        "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>too</a:t></a:r></a:p></a:txBody></a:tc>"
    ));
    assert_eq!(
        texts(&facts(&b, id)),
        vec![vec!["Big\nsmall4", "in"], vec!["too", ""]]
    );
}

#[test]
fn a_row_copied_in_a_table_made_elsewhere_does_not_copy_the_rows_id() {
    let (bytes, id) = with_table_xml(MADE_ELSEWHERE);
    let grown = edit(
        &bytes,
        id,
        TableEdit::InsertRow {
            at: 1,
            like: Some(0),
        },
    );
    let xml = slide_xml(&grown);
    assert_eq!(xml.matches("a16:rowId").count(), 1, "an id is one row's");
    let f = facts(&grown, id);
    assert_eq!(f.row_heights_emu, vec![400_000; 3]);
    assert_eq!(
        texts(&f),
        vec![vec!["Big\nsmall4", ""], vec!["", ""], vec!["", ""]]
    );
    // The copy keeps the cell's own properties and the look of its text.
    assert_eq!(
        xml.matches("<a:tcPr marL=\"0\" anchor=\"ctr\"><a:noFill/></a:tcPr>")
            .count(),
        2
    );
    assert_eq!(f.cells[1][0].sz_centipt, Some(2000));
    assert_eq!(frame_ext(&grown), (3_000_000, 1_200_000));

    let wider = edit(
        &bytes,
        id,
        TableEdit::InsertColumn {
            at: 1,
            like: Some(0),
            keep_width: false,
        },
    );
    let xml = slide_xml(&wider);
    assert_eq!(xml.matches("a16:colId").count(), 1, "an id is one column's");
    assert_eq!(
        facts(&wider, id).col_widths_emu,
        vec![1_000_000, 1_000_000, 2_000_000]
    );
    assert_eq!(frame_ext(&wider), (4_000_000, 800_000));
}

#[test]
fn a_table_with_merged_cells_can_be_typed_in_and_sized_but_not_restructured() {
    let merged = MADE_ELSEWHERE
        .replace(
            "<a:tc><a:txBody><a:bodyPr wrap=\"square\"/>",
            "<a:tc gridSpan=\"2\"><a:txBody><a:bodyPr wrap=\"square\"/>",
        )
        .replace(
            "<a:tc><a:tcPr/></a:tc>",
            "<a:tc hMerge=\"1\"><a:tcPr/></a:tc>",
        );
    let (bytes, id) = with_table_xml(&merged);
    let f = facts(&bytes, id);
    assert!(f.merged);
    // Which cell takes up how much of the grid, and which lies under it:
    // what an editor needs to type in the cell that is seen.
    assert_eq!((f.cells[0][0].grid_span, f.cells[0][0].row_span), (2, 1));
    assert!(!f.cells[0][0].covered);
    assert!(f.cells[0][1].covered);
    assert_eq!((f.cells[0][1].grid_span, f.cells[0][1].row_span), (1, 1));
    assert!(f.cells[1].iter().all(|c| !c.covered && c.grid_span == 1));

    for change in [
        TableEdit::InsertRow { at: 0, like: None },
        TableEdit::DeleteRow { row: 0 },
        TableEdit::InsertColumn {
            at: 0,
            like: None,
            keep_width: false,
        },
        TableEdit::DeleteColumn { col: 0 },
    ] {
        assert!(matches!(
            refusal(&bytes, id, change),
            TableEditError::Merged
        ));
    }

    let typed = edit(
        &bytes,
        id,
        TableEdit::CellText {
            row: 0,
            col: 0,
            text: "Across".to_string(),
        },
    );
    assert!(slide_xml(&typed).contains("<a:tc gridSpan=\"2\"><a:txBody>"));
    assert_eq!(facts(&typed, id).cells[0][0].text, "Across");
    let sized = edit(
        &typed,
        id,
        TableEdit::ColumnWidth {
            col: 1,
            w_emu: 2_500_000,
        },
    );
    assert_eq!(facts(&sized, id).col_widths_emu, vec![1_000_000, 2_500_000]);
}

#[test]
fn a_chart_frame_is_not_a_table() {
    let chart = MADE_ELSEWHERE
        .replace("drawingml/2006/table", "drawingml/2006/chart")
        .replace("<a:tbl>", "<c:chart xmlns:c=\"urn:x\">")
        .replace("</a:tbl>", "</c:chart>");
    let (bytes, id) = with_table_xml(&chart);
    assert!(matches!(
        refusal(&bytes, id, TableEdit::DeleteRow { row: 0 }),
        TableEditError::NotATable { .. }
    ));
}
