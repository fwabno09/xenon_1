//! What a table holds, read for an editor.
//!
//! The typed model's own copy of a table ([`crate::tree::Table`]) is what
//! the first renderer needed and no more: run text and sizes. An editor
//! asks other things -- how wide each column is, which cells are merged,
//! what text typed into an empty cell will look like -- and it has to be
//! told them by the reading the edits themselves are made from, so that
//! "row 2, column 1" means the same cell to the question and to the edit
//! that follows it. This is that reading.

use super::locate::child_element_named;
use super::slide_add::local_name;
use super::table::{attr_text, children_named, TableAt};
use super::table_cell::typed_props_node;
use xenon_xml::rawtree::{RawKind, RawTree};
use xenon_xml::text::element_text;

/// One table, as an editor sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableFacts {
    /// Each column's width (`a:gridCol@w`), EMU; 0 for one that states
    /// none.
    pub col_widths_emu: Vec<i64>,
    /// Each row's height (`a:tr@h`), EMU; 0 for one that states none.
    pub row_heights_emu: Vec<i64>,
    /// Whether any cell spans, or is covered by, another. The rows and
    /// columns of such a table cannot be added or removed
    /// ([`super::TableEditError::Merged`]).
    pub merged: bool,
    /// The cells, row by row, in document order -- the order
    /// [`super::TableEdit::CellText`] counts them in.
    pub cells: Vec<Vec<CellFacts>>,
}

/// One cell, as an editor sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellFacts {
    /// The cell's text: its paragraphs, a line feed between them. A line
    /// break inside a paragraph reads as a line feed too.
    pub text: String,
    /// The size text typed into the cell will have, hundredths of a
    /// point: the first run's, or an empty cell's end mark's. `None` when
    /// the cell states none.
    pub sz_centipt: Option<i32>,
    /// The `a:solidFill` that text will be written with, as XML. `None`
    /// when the cell states no colour.
    pub color_xml: Option<String>,
    /// How many columns the cell takes up (`gridSpan`): 1 for a cell that
    /// is not merged with the ones beside it.
    pub grid_span: u32,
    /// How many rows the cell takes up (`rowSpan`): 1 for a cell that is
    /// not merged with the ones under it.
    pub row_span: u32,
    /// Whether the cell is covered by one that spans it (`hMerge`,
    /// `vMerge`). Such a cell is in the file to keep the grid whole: an
    /// application that merges cells shows nothing of its own for it, and
    /// an editor types in the cell that covers it instead.
    pub covered: bool,
}

/// The text of the text body at `body`.
fn body_text(tree: &RawTree, body: usize) -> String {
    let mut lines = Vec::new();
    for p in children_named(tree, body, b"p") {
        let mut line = String::new();
        let RawKind::Element { children, .. } = &tree.node(p).kind else {
            continue;
        };
        for &child in children {
            let RawKind::Element { name, .. } = &tree.node(child).kind else {
                continue;
            };
            match local_name(name) {
                b"r" | b"fld" => {
                    let text = child_element_named(tree, child, b"t")
                        .and_then(|t| element_text(tree, t).ok());
                    line.push_str(text.as_deref().unwrap_or_default());
                }
                b"br" => line.push('\n'),
                _ => {}
            }
        }
        lines.push(line);
    }
    lines.join("\n")
}

/// How many columns (`gridSpan`) or rows (`rowSpan`) the cell at `tc`
/// takes up: 1 when it does not say, or says something that is not a
/// count.
fn span(tree: &RawTree, tc: usize, name: &[u8]) -> u32 {
    attr_text(tree, tc, name)
        .and_then(|count| count.parse::<u32>().ok())
        .filter(|count| *count > 0)
        .unwrap_or(1)
}

/// Whether the cell at `tc` sets the flag `name` (`hMerge`, `vMerge`).
fn flag(tree: &RawTree, tc: usize, name: &[u8]) -> bool {
    matches!(attr_text(tree, tc, name).as_deref(), Some("1" | "true"))
}

/// The cell at `tc`.
fn cell_facts(tree: &RawTree, tc: usize) -> CellFacts {
    let body = child_element_named(tree, tc, b"txBody");
    let props = body.and_then(|body| typed_props_node(tree, body));
    CellFacts {
        text: body.map(|body| body_text(tree, body)).unwrap_or_default(),
        sz_centipt: props
            .and_then(|node| attr_text(tree, node, b"sz"))
            .and_then(|sz| sz.parse().ok()),
        color_xml: props
            .and_then(|node| child_element_named(tree, node, b"solidFill"))
            .and_then(|fill| std::str::from_utf8(tree.bytes(tree.node(fill).span)).ok())
            .map(str::to_string),
        grid_span: span(tree, tc, b"gridSpan"),
        row_span: span(tree, tc, b"rowSpan"),
        covered: flag(tree, tc, b"hMerge") || flag(tree, tc, b"vMerge"),
    }
}

/// The table inside the graphic frame at node `frame` of `tree`, or
/// `None` for a frame that holds something else (a chart, a diagram), or
/// a table with no column or no row.
#[must_use]
pub fn table_facts(tree: &RawTree, frame: usize) -> Option<TableFacts> {
    let table = TableAt::find(tree, frame)?;
    Some(TableFacts {
        col_widths_emu: (0..table.cols.len())
            .map(|col| table.col_width(tree, col))
            .collect(),
        row_heights_emu: (0..table.rows.len())
            .map(|row| table.row_height(tree, row))
            .collect(),
        merged: table.is_merged(tree),
        cells: (0..table.rows.len())
            .map(|row| {
                table
                    .cells(tree, row)
                    .into_iter()
                    .map(|tc| cell_facts(tree, tc))
                    .collect()
            })
            .collect(),
    })
}
