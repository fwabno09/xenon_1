//! The table ops' parsers (op set 0.28).
//!
//! `add_table` makes a table; the other seven change one that exists, and
//! share one shape -- a shape target, then what to do to the table at it
//! -- so they share one parser and one [`TxnOp`] variant, as the run and
//! paragraph attribute ops do.
//!
//! Rows and columns are counted from 0, in document order. What a number
//! may be -- a row that exists, a width a column can have -- is the write
//! primitive's check, made against the table itself.

use super::fields::{
    bool_field, check_text_ceiling, integer_field, op_body_fields, parse_shape_target,
    required_ordinal, required_pair, required_slide, required_string,
};
use super::parse::invalid_arg;
use super::txn_op::TxnOp;
use crate::error::XnError;
use xenon_model::edit::{NewTableSpec, TableEdit};

/// Every op that changes a table that exists.
pub(crate) const TABLE_EDIT_OPS: [&str; 7] = [
    "set_table_cell_text",
    "insert_table_row",
    "delete_table_row",
    "insert_table_column",
    "delete_table_column",
    "set_table_column_width",
    "set_table_row_height",
];

/// An op name [`super::parse`]'s own list does not have: a table op, or
/// an op this build does not know.
pub(super) fn parse_table_op(index: usize, name: &str, body: &str) -> Result<TxnOp, XnError> {
    if name == "add_table" {
        return parse_add_table(index, body);
    }
    match TABLE_EDIT_OPS.iter().find(|op| **op == name) {
        Some(op) => parse_table_edit(index, op, body),
        None => Err(invalid_arg(&format!(
            "ops[{index}] names unknown op {name:?}"
        ))),
    }
}

/// A required integer field.
fn required_integer(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    key: &str,
) -> Result<i64, XnError> {
    integer_field(index, op, fields, key)?
        .ok_or_else(|| invalid_arg(&format!("ops[{index}].{op} has no {key:?} field")))
}

/// A required count: how many rows, how many columns.
fn required_count(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    key: &str,
) -> Result<u32, XnError> {
    let value = required_integer(index, op, fields, key)?;
    u32::try_from(value).map_err(|_| {
        invalid_arg(&format!(
            "ops[{index}].{op}.{key} {value} is not a count of rows or columns"
        ))
    })
}

/// `add_table{slide, rows, cols, off_emu, ext_emu}`: a table of `rows` by
/// `cols` empty cells, its top-left corner at `off_emu`, sharing the room
/// `ext_emu` among its columns and its rows.
fn parse_add_table(index: usize, body: &str) -> Result<TxnOp, XnError> {
    const OP: &str = "add_table";
    let fields = op_body_fields(index, OP, body)?;
    Ok(TxnOp::AddTable {
        slide: required_slide(index, OP, &fields)?,
        spec: NewTableSpec {
            rows: required_count(index, OP, &fields, "rows")?,
            cols: required_count(index, OP, &fields, "cols")?,
            off: required_pair(index, OP, &fields, "off_emu", "x", "y")?,
            ext: required_pair(index, OP, &fields, "ext_emu", "cx", "cy")?,
        },
    })
}

/// An optional 0-based index; `null` is its absence.
fn optional_ordinal(
    index: usize,
    op: &str,
    fields: &[(String, String)],
    key: &str,
) -> Result<Option<u32>, XnError> {
    match super::fields::last_field(fields, key) {
        None | Some("null") => Ok(None),
        Some(_) => required_ordinal(index, op, fields, key).map(Some),
    }
}

/// One of [`TABLE_EDIT_OPS`]:
///
/// * `set_table_cell_text{target, row, col, text}` -- the cell's
///   paragraphs, a line feed between them;
/// * `insert_table_row{target, at, like?}` and
///   `insert_table_column{target, at, like?, keep_width?}` -- a new one
///   before `at` (`at` = how many there are adds one at the end), a copy
///   of `like` without its text; `keep_width` narrows every column so the
///   table stays as wide as it was;
/// * `delete_table_row{target, row}`, `delete_table_column{target, col}`;
/// * `set_table_column_width{target, col, w_emu}`,
///   `set_table_row_height{target, row, h_emu}`.
fn parse_table_edit(index: usize, op: &'static str, body: &str) -> Result<TxnOp, XnError> {
    let fields = op_body_fields(index, op, body)?;
    let target = required_string(index, op, &fields, "target")?;
    let shape_hex = parse_shape_target(&target)?;
    let ordinal = |key: &str| required_ordinal(index, op, &fields, key);
    let edit = match op {
        "set_table_cell_text" => {
            let text = required_string(index, op, &fields, "text")?;
            check_text_ceiling(index, op, &target, &text)?;
            TableEdit::CellText {
                row: ordinal("row")?,
                col: ordinal("col")?,
                text,
            }
        }
        "insert_table_row" => TableEdit::InsertRow {
            at: ordinal("at")?,
            like: optional_ordinal(index, op, &fields, "like")?,
        },
        "delete_table_row" => TableEdit::DeleteRow {
            row: ordinal("row")?,
        },
        "insert_table_column" => TableEdit::InsertColumn {
            at: ordinal("at")?,
            like: optional_ordinal(index, op, &fields, "like")?,
            keep_width: bool_field(index, op, &fields, "keep_width")?.unwrap_or(false),
        },
        "delete_table_column" => TableEdit::DeleteColumn {
            col: ordinal("col")?,
        },
        "set_table_column_width" => TableEdit::ColumnWidth {
            col: ordinal("col")?,
            w_emu: required_integer(index, op, &fields, "w_emu")?,
        },
        _ => TableEdit::RowHeight {
            row: ordinal("row")?,
            h_emu: required_integer(index, op, &fields, "h_emu")?,
        },
    };
    Ok(TxnOp::TableOp {
        target,
        shape_hex,
        edit,
    })
}
