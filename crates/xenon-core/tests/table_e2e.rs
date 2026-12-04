//! Tables through the transaction surface (op set 0.28), end to end: a
//! table is added in one op and is a real table in the file; the eight
//! ops change it; what the engine tells an editor about it
//! (`slide_shapes_json` -> `tables`) is what the picture shows; a refusal
//! says which kind of mistake was made and changes nothing; undo takes a
//! step back; and the saved file passes the loss check and opens again.
//!
//! On the checked-in `corpus/00_smoke/one-title.pptx`, whose theme's
//! first accent is `4472C4`, light colour white and dark colour black.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_core::container_loss::verify_no_silent_loss;
use xenon_core::engine::{Blob, Engine};
use xenon_model::edit::replace_parts_and_reserialize_recording;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

const SLIDE_PART: &str = "/ppt/slides/slide1.xml";

// The table: 3 rows by 4 columns, 8,000,000 by 1,200,000 EMU.
const X: i64 = 500_000;
const Y: i64 = 2_000_000;
const COL: i64 = 2_000_000;
const ROW: i64 = 400_000;

fn deck() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join("one-title.pptx");
    fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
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

/// The fixture with the table on it, and the table's id.
fn with_table() -> (Engine, String) {
    let mut engine = open(&deck());
    let result = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"add_table":{{"slide":0,"rows":3,"cols":4,"off_emu":{{"x":{X},"y":{Y}}},"ext_emu":{{"cx":{},"cy":{}}}}}}}]}}"#,
            4 * COL,
            3 * ROW
        ))
        .expect("add_table");
    // The title is shape 2; the table is the next id.
    let id = ObjectId::derive_shape(SLIDE_PART, 3).to_hex();
    assert!(result.contains(&format!(r#""created":"{id}""#)), "{result}");
    (engine, id)
}

/// One table op against the table `id`.
fn table_op(id: &str, op: &str, fields: &str) -> String {
    format!(r#"{{"ops":[{{"{op}":{{"target":"{id}",{fields}}}}}]}}"#)
}

fn apply(engine: &mut Engine, id: &str, op: &str, fields: &str) {
    engine
        .apply_transaction(&table_op(id, op, fields))
        .unwrap_or_else(|e| panic!("{op} {fields}: {}", e.record()));
}

/// What the engine says about the slide's tables: the `tables` member of
/// `slide_shapes_json`.
fn tables(engine: &mut Engine) -> String {
    let shapes = engine.slide_shapes_json(0).expect("slide shapes");
    let from = shapes.find(r#""tables":"#).expect("a tables member") + 9;
    shapes[from..shapes.len() - 1].to_string()
}

/// A scale-1 render (96 DPI) as RGB rows.
struct Picture {
    width: usize,
    channels: usize,
    px: Vec<u8>,
}

impl Picture {
    fn of(engine: &mut Engine) -> Picture {
        let png_bytes = engine.render_png(0, r#"{"scale":1}"#).expect("render");
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
        let mut reader = decoder.read_info().expect("png info");
        let mut px = vec![0; reader.output_buffer_size().expect("size")];
        let info = reader.next_frame(&mut px).expect("frame");
        let width = info.width as usize;
        let channels = info.buffer_size() / (width * info.height as usize);
        Picture {
            width,
            channels,
            px,
        }
    }

    /// The colour at slide EMU (x, y).
    fn at(&self, x_emu: i64, y_emu: i64) -> [u8; 3] {
        let (x, y) = ((x_emu / 9525) as usize, (y_emu / 9525) as usize);
        let i = (y * self.width + x) * self.channels;
        [self.px[i], self.px[i + 1], self.px[i + 2]]
    }

    /// How many pixels inside the cell at `row`, `col` -- away from its
    /// borders -- have channels adding up to something `wanted` accepts.
    fn count_in_cell(&self, row: i64, col: i64, wanted: impl Fn(u32) -> bool) -> usize {
        let (x0, y0) = (X + col * COL + 30_000, Y + row * ROW + 30_000);
        let (x1, y1) = (X + (col + 1) * COL - 30_000, Y + (row + 1) * ROW - 30_000);
        let mut count = 0;
        for y in (y0 / 9525)..(y1 / 9525) {
            for x in (x0 / 9525)..(x1 / 9525) {
                let c = self.at(x * 9525, y * 9525);
                if wanted(u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2])) {
                    count += 1;
                }
            }
        }
        count
    }

    /// Pixels in the cell darker than mid grey: dark text on a light cell.
    fn dark_in_cell(&self, row: i64, col: i64) -> usize {
        self.count_in_cell(row, col, |sum| sum < 384)
    }

    /// Pixels in the cell that are nearly white: light text on a filled
    /// cell.
    fn light_in_cell(&self, row: i64, col: i64) -> usize {
        self.count_in_cell(row, col, |sum| sum > 690)
    }
}

const HEADER: &str = r#"{"text":"","sz_centipt":1400,"color":"FFFFFF","fill":"4472C4"}"#;
const BODY: &str = r#"{"text":"","sz_centipt":1400,"color":"000000","fill":"FFFFFF"}"#;

fn row_of(cell: &str, count: usize) -> String {
    format!("[{}]", vec![cell; count].join(","))
}

#[test]
fn a_table_is_added_in_one_op_and_told_as_it_is_drawn() {
    let original = deck();
    let (mut engine, id) = with_table();

    // What an editor is told: the grid, and each cell.
    assert_eq!(
        tables(&mut engine),
        format!(
            r#"{{"{id}":{{"cols":[2000000,2000000,2000000,2000000],"rows":[400000,400000,400000],"merged":false,"cells":[{},{},{}]}}}}"#,
            row_of(HEADER, 4),
            row_of(BODY, 4),
            row_of(BODY, 4)
        )
    );

    // What the picture shows: the header filled with the accent, the body
    // white, nothing typed anywhere.
    let picture = Picture::of(&mut engine);
    assert_eq!(picture.at(X + COL / 2, Y + ROW / 2), [0x44, 0x72, 0xC4]);
    assert_eq!(picture.at(X + 7 * COL / 2, Y + ROW / 2), [0x44, 0x72, 0xC4]);
    assert_eq!(picture.at(X + COL / 2, Y + 3 * ROW / 2), [255, 255, 255]);
    assert_eq!(picture.dark_in_cell(1, 0), 0);

    // The slide's own list of shapes has it as a graphic frame, placed.
    let shapes = engine.slide_shapes_json(0).unwrap();
    assert!(
        shapes.contains(&format!(
            r#"{{"object_id":"{id}","node_kind":"graphicFrame","depth":0,"#
        )),
        "{shapes}"
    );

    // The change is declared, and the file opens again as it is.
    let after = engine.document_bytes().to_vec();
    verify_no_silent_loss(&original, &after, engine.last_changeset()).expect("declared");
    let (saved, _loss) = engine.serialize().expect("serialize");
    let mut again = open(&saved);
    assert_eq!(tables(&mut again), tables(&mut engine));
}

#[test]
fn text_typed_into_a_cell_is_reported_and_drawn_in_that_cell() {
    let (mut engine, id) = with_table();
    apply(
        &mut engine,
        &id,
        "set_table_cell_text",
        r#""row":1,"col":2,"text":"Rock\nIce""#,
    );

    let told = tables(&mut engine);
    assert!(
        told.contains(r#"{"text":"Rock\nIce","sz_centipt":1400,"color":"000000","fill":"FFFFFF"}"#),
        "{told}"
    );
    assert_eq!(told.matches(r#""text":"""#).count(), 11, "{told}");

    let picture = Picture::of(&mut engine);
    assert!(
        picture.dark_in_cell(1, 2) > 20,
        "the text is drawn in its cell"
    );
    assert_eq!(
        picture.dark_in_cell(1, 1),
        0,
        "and not in the one beside it"
    );
    assert_eq!(picture.dark_in_cell(2, 2), 0, "nor in the one below");

    // Header text is drawn in the header's own light colour, on the
    // header's fill.
    assert_eq!(Picture::of(&mut engine).light_in_cell(0, 0), 0);
    apply(
        &mut engine,
        &id,
        "set_table_cell_text",
        r#""row":0,"col":0,"text":"Body""#,
    );
    let picture = Picture::of(&mut engine);
    assert!(picture.light_in_cell(0, 0) > 20, "light text on the accent");
    assert_eq!(picture.at(X + COL / 2, Y + 3 * ROW / 4), [0x44, 0x72, 0xC4]);
}

#[test]
fn rows_and_columns_are_added_removed_and_sized() {
    let (mut engine, id) = with_table();
    apply(
        &mut engine,
        &id,
        "set_table_cell_text",
        r#""row":2,"col":3,"text":"corner""#,
    );

    apply(&mut engine, &id, "insert_table_row", r#""at":3"#);
    apply(&mut engine, &id, "insert_table_row", r#""at":1,"like":1"#);
    let told = tables(&mut engine);
    assert!(
        told.contains(r#""rows":[400000,400000,400000,400000,400000]"#),
        "{told}"
    );
    // One header row still: the row put under it was a copy of a body row.
    assert_eq!(told.matches(r#""fill":"4472C4""#).count(), 4, "{told}");

    apply(
        &mut engine,
        &id,
        "insert_table_column",
        r#""at":4,"keep_width":true"#,
    );
    let told = tables(&mut engine);
    assert!(
        told.contains(r#""cols":[1600000,1600000,1600000,1600000,1600000]"#),
        "{told}"
    );
    apply(
        &mut engine,
        &id,
        "insert_table_column",
        r#""at":0,"like":0"#,
    );
    let told = tables(&mut engine);
    assert!(
        told.contains(r#""cols":[1600000,1600000,1600000,1600000,1600000,1600000]"#),
        "{told}"
    );

    apply(&mut engine, &id, "delete_table_column", r#""col":0"#);
    apply(&mut engine, &id, "delete_table_row", r#""row":1"#);
    apply(
        &mut engine,
        &id,
        "set_table_column_width",
        r#""col":0,"w_emu":2400000"#,
    );
    apply(
        &mut engine,
        &id,
        "set_table_row_height",
        r#""row":3,"h_emu":800000"#,
    );
    let told = tables(&mut engine);
    assert!(
        told.contains(r#""cols":[2400000,1600000,1600000,1600000,1600000],"rows":[400000,400000,400000,800000]"#),
        "{told}"
    );
    // The text stayed with its cell through all of it.
    assert_eq!(told.matches(r#""text":"corner""#).count(), 1, "{told}");

    // The frame is the size of its grid, which is where the picture
    // draws the last row: its fill, low in the taller row.
    let shape = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
        .expect("shape view");
    assert!(
        shape.contains(r#""cx":8800000"#) && shape.contains(r#""cy":2000000"#),
        "{shape}"
    );
}

#[test]
fn a_refusal_says_what_kind_of_mistake_it_was_and_changes_nothing() {
    let (mut engine, id) = with_table();
    let before = engine.document_bytes().to_vec();
    let code = |engine: &mut Engine, op: &str, fields: &str| {
        engine
            .apply_transaction(&table_op(&id, op, fields))
            .expect_err(op)
            .code()
    };

    // A row or column the table does not have: E_RANGE.
    assert_eq!(code(&mut engine, "delete_table_row", r#""row":3"#), 6);
    assert_eq!(
        code(
            &mut engine,
            "set_table_cell_text",
            r#""row":0,"col":9,"text":"x""#
        ),
        6
    );
    assert_eq!(code(&mut engine, "insert_table_column", r#""at":5"#), 6);
    // A request the table will not carry out: E_MUTATION_REJECTED.
    assert_eq!(
        code(
            &mut engine,
            "set_table_column_width",
            r#""col":0,"w_emu":10"#
        ),
        8
    );
    assert_eq!(
        code(&mut engine, "set_table_row_height", r#""row":0,"h_emu":-1"#),
        8
    );
    // A malformed request: E_INVALID_ARG.
    assert_eq!(
        code(&mut engine, "set_table_cell_text", r#""row":0,"col":0"#),
        1
    );
    assert_eq!(code(&mut engine, "delete_table_row", r#""row":-1"#), 1);
    assert_eq!(
        code(
            &mut engine,
            "insert_table_column",
            r#""at":0,"keep_width":"yes""#
        ),
        1
    );

    // The title is not a table.
    let title = ObjectId::derive_shape(SLIDE_PART, 2).to_hex();
    let err = engine
        .apply_transaction(&table_op(&title, "delete_table_row", r#""row":0"#))
        .expect_err("not a table");
    assert_eq!(err.code(), 8, "{}", err.record());

    // A table that cannot be made.
    let add = |rows: i64, cx: i64| {
        format!(
            r#"{{"ops":[{{"add_table":{{"slide":0,"rows":{rows},"cols":2,"off_emu":{{"x":0,"y":0}},"ext_emu":{{"cx":{cx},"cy":800000}}}}}}]}}"#
        )
    };
    assert_eq!(
        engine
            .apply_transaction(&add(0, 2_000_000))
            .unwrap_err()
            .code(),
        8
    );
    assert_eq!(
        engine.apply_transaction(&add(2, 100)).unwrap_err().code(),
        8
    );
    assert_eq!(
        engine
            .apply_transaction(&add(-2, 2_000_000))
            .unwrap_err()
            .code(),
        1
    );

    // A transaction whose second op is refused leaves its first undone.
    let both = format!(
        r#"{{"ops":[{{"set_table_cell_text":{{"target":"{id}","row":0,"col":0,"text":"kept?"}}}},{{"delete_table_row":{{"target":"{id}","row":7}}}}]}}"#
    );
    assert_eq!(engine.apply_transaction(&both).unwrap_err().code(), 6);
    assert_eq!(engine.document_bytes(), &before[..]);
}

#[test]
fn undo_takes_a_table_edit_back_and_then_the_table() {
    let (mut engine, id) = with_table();
    let empty = tables(&mut engine);
    apply(
        &mut engine,
        &id,
        "set_table_cell_text",
        r#""row":1,"col":1,"text":"typed""#,
    );
    apply(&mut engine, &id, "insert_table_row", r#""at":3"#);
    assert_ne!(tables(&mut engine), empty);

    engine
        .apply_transaction(r#"{"ops":[{"undo":{}}]}"#)
        .expect("undo the row");
    engine
        .apply_transaction(r#"{"ops":[{"undo":{}}]}"#)
        .expect("undo the text");
    assert_eq!(tables(&mut engine), empty);
    engine
        .apply_transaction(r#"{"ops":[{"undo":{}}]}"#)
        .expect("undo the table");
    assert_eq!(tables(&mut engine), "{}");
    engine
        .apply_transaction(r#"{"ops":[{"redo":{}}]}"#)
        .expect("redo the table");
    assert_eq!(tables(&mut engine), empty);
}

#[test]
fn a_table_edited_many_times_is_declared_and_opens_again() {
    let original = deck();
    let (mut engine, id) = with_table();
    for (r, c, text) in [
        (0, 0, "Planet"),
        (0, 1, "Moons"),
        (1, 0, "Mars"),
        (1, 1, "2"),
    ] {
        apply(
            &mut engine,
            &id,
            "set_table_cell_text",
            &format!(r#""row":{r},"col":{c},"text":"{text}""#),
        );
    }
    apply(&mut engine, &id, "insert_table_row", r#""at":3"#);
    apply(&mut engine, &id, "delete_table_column", r#""col":3"#);

    let after = engine.document_bytes().to_vec();
    verify_no_silent_loss(&original, &after, engine.last_changeset()).expect("every edit declared");
    let (saved, _loss) = engine.serialize().expect("serialize");
    let mut again = open(&saved);
    let told = tables(&mut again);
    assert_eq!(told, tables(&mut engine));
    assert!(
        told.contains(r#""text":"Planet""#) && told.contains(r#""text":"Mars""#),
        "{told}"
    );
    assert!(
        told.contains(r#""cols":[2000000,2000000,2000000],"rows":[400000,400000,400000,400000]"#),
        "{told}"
    );
}

/// **A merged cell says how much of the grid it takes up.** A table from
/// PowerPoint that has a heading across two columns is two cells in the
/// file: the one that is seen, which says it spans two, and one under it
/// that is there to keep the grid whole. An editor has to be told which
/// is which, or a click on the right half of the heading would type into
/// the cell nobody sees.
#[test]
fn a_merged_cell_says_what_it_covers() {
    let (mut engine, id) = with_table();
    apply(
        &mut engine,
        &id,
        "set_table_cell_text",
        r#""row":0,"col":0,"text":"Across""#,
    );
    // Merge the first two cells of the first row, as PowerPoint writes it.
    let package = Package::open(
        engine.document_bytes(),
        &OpcLimits::default(),
        &XmlLimits::default(),
    )
    .expect("the document opens");
    let slide = String::from_utf8(
        package
            .part(SLIDE_PART)
            .expect("the slide")
            .bytes()
            .to_vec(),
    )
    .expect("utf-8");
    let merged = slide
        .replacen("<a:tc>", "<a:tc gridSpan=\"2\">", 1)
        .replacen("</a:tc><a:tc>", "</a:tc><a:tc hMerge=\"1\">", 1);
    assert_ne!(merged, slide);
    let (bytes, _) = replace_parts_and_reserialize_recording(
        engine.document_bytes(),
        &[(SLIDE_PART, merged.as_bytes(), "/p:sld")],
    )
    .expect("the slide is replaced");

    let mut engine = open(&bytes);
    let told = tables(&mut engine);
    assert!(told.contains(r#""merged":true"#), "{told}");
    let first =
        r#"[{"text":"Across","sz_centipt":1400,"color":"FFFFFF","fill":"4472C4","span":[2,1]},"#;
    let under = r#"{"text":"","sz_centipt":1400,"color":"FFFFFF","fill":"4472C4","covered":true},"#;
    assert!(told.contains(&format!("{first}{under}")), "{told}");
    // No other cell says anything of the kind.
    assert_eq!(told.matches(r#""span""#).count(), 1, "{told}");
    assert_eq!(told.matches(r#""covered""#).count(), 1, "{told}");

    // It can still be typed in; its rows and columns stay as they are.
    apply(
        &mut engine,
        &id,
        "set_table_cell_text",
        r#""row":0,"col":0,"text":"Heading""#,
    );
    assert!(tables(&mut engine).contains(r#""text":"Heading""#));
    let refused = engine
        .apply_transaction(&table_op(&id, "insert_table_row", r#""at":1"#))
        .unwrap_err();
    assert_eq!(refused.code(), 8, "{}", refused.record());
}

#[test]
fn a_slide_with_no_table_reports_none() {
    let mut engine = open(&deck());
    assert_eq!(tables(&mut engine), "{}");
}
