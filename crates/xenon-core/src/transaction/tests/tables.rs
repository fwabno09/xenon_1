//! The table ops (op set 0.28): what each parses to, and what is refused
//! before anything is asked of a document.

use super::super::parse_table::TABLE_EDIT_OPS;
use super::*;
use xenon_model::edit::{NewTableSpec, TableEdit};

fn table_op(edit: TableEdit) -> TxnOp {
    TxnOp::TableOp {
        target: HEX.to_string(),
        shape_hex: HEX.to_string(),
        edit,
    }
}

fn parsed(op: &str, fields: &str) -> TxnOp {
    one_op(&format!(
        r#"{{"ops":[{{"{op}":{{"target":"{HEX}"{fields}}}}}]}}"#
    ))
}

fn refused(op: &str, body: &str) -> String {
    parse_transaction(&format!(r#"{{"ops":[{{"{op}":{body}}}]}}"#))
        .expect_err(body)
        .record()
        .to_string()
}

#[test]
fn add_table_parses_to_a_slide_and_a_table_to_make() {
    let op = one_op(
        r#"{"ops":[{"add_table":{"slide":2,"rows":3,"cols":4,"off_emu":{"x":10,"y":-20},"ext_emu":{"cx":8000000,"cy":1200000}}}]}"#,
    );
    assert_eq!(
        op,
        TxnOp::AddTable {
            slide: 2,
            spec: NewTableSpec {
                rows: 3,
                cols: 4,
                off: (10, -20),
                ext: (8_000_000, 1_200_000),
            },
        }
    );
    assert_eq!(op.name(), "add_table");
    assert_eq!(op.slide_index(), Some(2));
    assert_eq!(op.target(), None);
    assert_eq!(op.shape_hex(), None);
}

#[test]
fn each_table_edit_parses_to_the_edit_it_names() {
    let cases = [
        (
            "set_table_cell_text",
            r#","row":1,"col":2,"text":"a\nb""#,
            TableEdit::CellText {
                row: 1,
                col: 2,
                text: "a\nb".to_string(),
            },
        ),
        (
            "insert_table_row",
            r#","at":3"#,
            TableEdit::InsertRow { at: 3, like: None },
        ),
        (
            "insert_table_row",
            r#","at":1,"like":2"#,
            TableEdit::InsertRow {
                at: 1,
                like: Some(2),
            },
        ),
        (
            "delete_table_row",
            r#","row":0"#,
            TableEdit::DeleteRow { row: 0 },
        ),
        (
            "insert_table_column",
            r#","at":0,"like":null"#,
            TableEdit::InsertColumn {
                at: 0,
                like: None,
                keep_width: false,
            },
        ),
        (
            "insert_table_column",
            r#","at":4,"like":3,"keep_width":true"#,
            TableEdit::InsertColumn {
                at: 4,
                like: Some(3),
                keep_width: true,
            },
        ),
        (
            "delete_table_column",
            r#","col":5"#,
            TableEdit::DeleteColumn { col: 5 },
        ),
        (
            "set_table_column_width",
            r#","col":1,"w_emu":914400"#,
            TableEdit::ColumnWidth {
                col: 1,
                w_emu: 914_400,
            },
        ),
        (
            "set_table_row_height",
            r#","row":2,"h_emu":-5"#,
            TableEdit::RowHeight { row: 2, h_emu: -5 },
        ),
    ];
    for (name, fields, edit) in cases {
        let op = parsed(name, fields);
        assert_eq!(op, table_op(edit), "{name} {fields}");
        // The op is called what the caller called it, and its target is
        // the table: what the pre-pass resolves before anything applies.
        assert_eq!(op.name(), name);
        assert_eq!(op.target(), Some(HEX));
        assert_eq!(op.shape_hex(), Some(HEX));
        assert_eq!(op.slide_index(), None);
    }
}

#[test]
fn every_table_op_is_in_the_supported_list_under_its_own_name() {
    assert!(SUPPORTED_OPS.contains(&"add_table"));
    for name in TABLE_EDIT_OPS {
        assert!(SUPPORTED_OPS.contains(&name), "{name}");
    }
    // Seven names, seven edits: none is spelled twice.
    let mut names = TABLE_EDIT_OPS.to_vec();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), TABLE_EDIT_OPS.len());
}

#[test]
fn a_malformed_table_op_is_refused_in_its_own_name() {
    let target = format!(r#""target":"{HEX}""#);
    for (op, body, says) in [
        ("add_table", r#"{"rows":2,"cols":2}"#.to_string(), "slide"),
        (
            "add_table",
            r#"{"slide":0,"cols":2,"off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1}}"#.to_string(),
            "rows",
        ),
        (
            "add_table",
            r#"{"slide":0,"rows":-1,"cols":2,"off_emu":{"x":0,"y":0},"ext_emu":{"cx":1,"cy":1}}"#
                .to_string(),
            "count of rows or columns",
        ),
        (
            "add_table",
            r#"{"slide":0,"rows":2,"cols":2,"off_emu":{"x":0,"y":0}}"#.to_string(),
            "ext_emu",
        ),
        ("delete_table_row", r#"{"row":0}"#.to_string(), "target"),
        (
            "delete_table_row",
            r#"{"target":"not-a-shape","row":0}"#.to_string(),
            "target",
        ),
        ("delete_table_row", format!("{{{target}}}"), "row"),
        (
            "delete_table_row",
            format!(r#"{{{target},"row":-1}}"#),
            "0-based",
        ),
        (
            "delete_table_column",
            format!(r#"{{{target},"col":1.5}}"#),
            "col",
        ),
        (
            "set_table_cell_text",
            format!(r#"{{{target},"row":0,"col":0}}"#),
            "text",
        ),
        (
            "set_table_cell_text",
            format!(r#"{{{target},"row":0,"col":0,"text":7}}"#),
            "text",
        ),
        (
            "insert_table_row",
            format!(r#"{{{target},"at":0,"like":"first"}}"#),
            "like",
        ),
        (
            "insert_table_column",
            format!(r#"{{{target},"at":0,"keep_width":1}}"#),
            "keep_width",
        ),
        (
            "set_table_column_width",
            format!(r#"{{{target},"col":0}}"#),
            "w_emu",
        ),
        (
            "set_table_row_height",
            format!(r#"{{{target},"row":0,"h_emu":"tall"}}"#),
            "h_emu",
        ),
        ("set_table_row_height", "true".to_string(), "JSON object"),
    ] {
        let record = refused(op, &body);
        assert!(record.contains(says), "{op} {body}: {record}");
        assert!(record.contains(op), "{op} {body}: {record}");
    }
}

#[test]
fn cell_text_has_the_ceiling_every_text_op_has() {
    let long = "x".repeat(MAX_RUN_TEXT_CHARS + 1);
    let record = refused(
        "set_table_cell_text",
        &format!(r#"{{"target":"{HEX}","row":0,"col":0,"text":"{long}"}}"#),
    );
    assert!(
        record.contains("ceiling"),
        "{}",
        &record[..200.min(record.len())]
    );
}

#[test]
fn an_op_no_list_has_is_still_refused_with_the_list() {
    let record = refused("set_table_colour", "{}");
    assert!(record.contains("unknown op"), "{record}");
    assert!(record.contains("add_table"), "{record}");
    assert!(record.contains(r#""op_set_version":"0.28""#), "{record}");
}
