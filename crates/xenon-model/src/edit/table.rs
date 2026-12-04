//! Editing a table: the text of a cell, the rows and columns, their sizes.
//!
//! A table is an `a:tbl` inside a `p:graphicFrame`. The typed model holds
//! only a mined copy of it ([`crate::tree::Table`]); the document is the
//! frame's own XML, and every edit here is a splice into that XML: the
//! bytes of the element that changes are rebuilt, and every other byte of
//! the part is reproduced as it was.
//!
//! **What an edit keeps.** A cell's look belongs to the cell: its
//! `a:tcPr` (fill, borders, margins), and the properties its text is
//! written with. Setting a cell's text keeps both -- the new text takes
//! the paragraph and run properties the cell's first paragraph and first
//! run had -- and a row or column that is added is a copy of its
//! neighbour with the text taken out, so it looks like the table it joins.
//!
//! **The frame is kept the size of its grid.** `p:xfrm/a:ext` is rewritten
//! to the sum of the columns and the sum of the rows after any edit that
//! changes one, which is what PowerPoint itself stores.
//!
//! **Merged cells.** A table with a cell that spans others (`gridSpan`,
//! `rowSpan`, `hMerge`, `vMerge`) can have its text and its sizes changed,
//! but not its rows and columns: where a new row or column would cut
//! through a span, what the result should be is a judgement this module
//! does not make ([`TableEditError::Merged`]).

use super::error::EditError;
use super::locate::{child_element_named, find_any_node};
use super::package::reassemble_with_edited_part;
use super::run_text::contains_illegal_xml_char;
use super::slide_add::local_name;
use super::table_cell::{cell_with_text, emptied_cell};
use crate::emit::{build_start_tag_with_attrs, AttrEdit};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use crate::tree::ShapeNode;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

/// The narrowest a column, and the shortest a row, may be made: a tenth
/// of an inch. Narrower than that and the cell cannot be pointed at.
pub const TABLE_MIN_SIZE_EMU: i64 = 91_440;

/// The widest a column, and the tallest a row, may be made: DM-REQ-17's
/// ceiling for any extent.
pub const TABLE_MAX_SIZE_EMU: i64 = 51_206_400;

/// The most rows, and the most columns, a table may be given here.
pub const TABLE_MAX_LINES: u32 = 75;

/// One change to a table that exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableEdit {
    /// The text of the cell at `row`, `col`: its paragraphs, separated by
    /// line feeds. An empty string leaves one empty paragraph.
    CellText {
        /// 0-based row.
        row: u32,
        /// 0-based column.
        col: u32,
        /// The paragraphs, `\n` between them.
        text: String,
    },
    /// A new row before row `at` (`at` = the row count adds one at the
    /// end): a copy of row `like` with its text taken out.
    InsertRow {
        /// Where the new row goes.
        at: u32,
        /// The row it is a copy of; `None` is the row before `at`, or the
        /// first row for `at = 0`.
        like: Option<u32>,
    },
    /// Row `row` removed.
    DeleteRow {
        /// 0-based row.
        row: u32,
    },
    /// A new column before column `at`, as [`TableEdit::InsertRow`].
    InsertColumn {
        /// Where the new column goes.
        at: u32,
        /// The column it is a copy of, as for a row.
        like: Option<u32>,
        /// Keep the table as wide as it was: every column, the new one
        /// among them, is narrowed in proportion. Otherwise the table
        /// grows by the new column's width.
        keep_width: bool,
    },
    /// Column `col` removed.
    DeleteColumn {
        /// 0-based column.
        col: u32,
    },
    /// The width of column `col`, EMU.
    ColumnWidth {
        /// 0-based column.
        col: u32,
        /// The new width.
        w_emu: i64,
    },
    /// The height of row `row`, EMU.
    RowHeight {
        /// 0-based row.
        row: u32,
        /// The new height.
        h_emu: i64,
    },
}

impl TableEdit {
    /// The edit's name on the op surface.
    #[must_use]
    pub fn op_name(&self) -> &'static str {
        match self {
            TableEdit::CellText { .. } => "set_table_cell_text",
            TableEdit::InsertRow { .. } => "insert_table_row",
            TableEdit::DeleteRow { .. } => "delete_table_row",
            TableEdit::InsertColumn { .. } => "insert_table_column",
            TableEdit::DeleteColumn { .. } => "delete_table_column",
            TableEdit::ColumnWidth { .. } => "set_table_column_width",
            TableEdit::RowHeight { .. } => "set_table_row_height",
        }
    }

    /// Whether the edit adds or removes a row or a column.
    fn changes_structure(&self) -> bool {
        matches!(
            self,
            TableEdit::InsertRow { .. }
                | TableEdit::DeleteRow { .. }
                | TableEdit::InsertColumn { .. }
                | TableEdit::DeleteColumn { .. }
        )
    }
}

/// Why a table edit was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableEditError {
    /// The target exists and is not a table.
    NotATable {
        /// The object named.
        shape_id: ObjectId,
    },
    /// A row or column index past the end.
    OutOfRange {
        /// `"row"` or `"column"`.
        what: &'static str,
        /// The index given.
        index: u32,
        /// How many there are.
        count: u32,
    },
    /// The only row, or the only column, cannot be deleted.
    LastOne {
        /// `"row"` or `"column"`.
        what: &'static str,
    },
    /// The table already has as many rows, or columns, as it may.
    Full {
        /// `"row"` or `"column"`.
        what: &'static str,
    },
    /// A size outside [`TABLE_MIN_SIZE_EMU`]..=[`TABLE_MAX_SIZE_EMU`], or
    /// a count outside 1..=[`TABLE_MAX_LINES`].
    InvalidSize {
        /// What was being sized.
        what: &'static str,
        /// The value given.
        value: i64,
    },
    /// Text holding a character XML 1.0 cannot carry.
    InvalidText,
    /// Rows and columns of a table with merged cells are not changed here.
    Merged,
    /// Anything the other edit primitives also refuse.
    Edit(EditError),
}

impl std::fmt::Display for TableEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TableEditError::NotATable { shape_id } => {
                write!(f, "{} is not a table", shape_id.to_hex())
            }
            TableEditError::OutOfRange { what, index, count } => {
                write!(f, "{what} {index} is past the end: the table has {count}")
            }
            TableEditError::LastOne { what } => {
                write!(
                    f,
                    "a table keeps at least one {what}: its only {what} cannot be deleted"
                )
            }
            TableEditError::Full { what } => {
                write!(f, "a table may have at most {TABLE_MAX_LINES} {what}s")
            }
            TableEditError::InvalidSize { what, value } => {
                write!(f, "{value} is not a size a table's {what} can have")
            }
            TableEditError::InvalidText => {
                write!(f, "the text holds a character XML 1.0 cannot carry")
            }
            TableEditError::Merged => write!(
                f,
                "the table has merged cells: its rows and columns cannot be added or removed here"
            ),
            TableEditError::Edit(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for TableEditError {}

impl From<EditError> for TableEditError {
    fn from(e: EditError) -> Self {
        TableEditError::Edit(e)
    }
}

/// One replacement of `start..end` of a part's bytes (`start == end`
/// inserts).
pub(super) struct Splice {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) bytes: Vec<u8>,
}

/// `src` with every splice made. They are applied in document order and
/// must not overlap; one that would is left out rather than corrupting
/// the part (no edit here produces one).
pub(super) fn apply_splices(src: &[u8], mut splices: Vec<Splice>) -> Vec<u8> {
    splices.sort_by_key(|s| (s.start, s.end));
    let mut out =
        Vec::with_capacity(src.len() + splices.iter().map(|s| s.bytes.len()).sum::<usize>());
    let mut at = 0;
    for splice in splices {
        if splice.start < at || splice.end < splice.start || splice.end > src.len() {
            continue;
        }
        out.extend_from_slice(&src[at..splice.start]);
        out.extend_from_slice(&splice.bytes);
        at = splice.end;
    }
    out.extend_from_slice(&src[at..]);
    out
}

/// The element children of `node` whose local name is `local`, in order.
pub(super) fn children_named(tree: &RawTree, node: usize, local: &[u8]) -> Vec<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return Vec::new();
    };
    children
        .iter()
        .copied()
        .filter(|&c| matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_name(name) == local))
        .collect()
}

/// One attribute of an element, by its full name, as text.
pub(super) fn attr_text(tree: &RawTree, node: usize, name: &[u8]) -> Option<String> {
    let RawKind::Element { attrs, .. } = &tree.node(node).kind else {
        return None;
    };
    let attr = attrs.iter().find(|a| a.name.as_slice() == name)?;
    String::from_utf8(attr.value_raw.clone()).ok()
}

/// The namespace prefix an element is written with (`a` of `a:tc`), with
/// its colon; empty for an unprefixed name.
pub(super) fn prefix_of(tree: &RawTree, node: usize) -> Vec<u8> {
    let RawKind::Element { name, .. } = &tree.node(node).kind else {
        return Vec::new();
    };
    match name.iter().position(|&b| b == b':') {
        Some(colon) => name[..=colon].to_vec(),
        None => Vec::new(),
    }
}

/// Where a table is in its part: the nodes an edit reads and rewrites.
pub(super) struct TableAt {
    /// `p:graphicFrame/p:xfrm/a:ext`, when the frame has one.
    ext: Option<usize>,
    /// `a:tblGrid`.
    grid: usize,
    /// Its `a:gridCol` children.
    pub(super) cols: Vec<usize>,
    /// The table's `a:tr` children.
    pub(super) rows: Vec<usize>,
}

impl TableAt {
    /// The table inside the graphic frame at `frame`, or `None` for a
    /// frame that holds something else (a chart, a diagram) or a table
    /// with no grid.
    pub(super) fn find(tree: &RawTree, frame: usize) -> Option<TableAt> {
        let graphic = child_element_named(tree, frame, b"graphic")?;
        let data = child_element_named(tree, graphic, b"graphicData")?;
        let tbl = child_element_named(tree, data, b"tbl")?;
        let grid = child_element_named(tree, tbl, b"tblGrid")?;
        let cols = children_named(tree, grid, b"gridCol");
        let rows = children_named(tree, tbl, b"tr");
        if cols.is_empty() || rows.is_empty() {
            return None;
        }
        let ext = child_element_named(tree, frame, b"xfrm")
            .and_then(|xfrm| child_element_named(tree, xfrm, b"ext"));
        Some(TableAt {
            ext,
            grid,
            cols,
            rows,
        })
    }

    /// The `a:tc` children of row `row`.
    pub(super) fn cells(&self, tree: &RawTree, row: usize) -> Vec<usize> {
        children_named(tree, self.rows[row], b"tc")
    }

    /// Whether any cell spans, or is covered by, another.
    pub(super) fn is_merged(&self, tree: &RawTree) -> bool {
        const SPANS: [&[u8]; 4] = [b"gridSpan", b"rowSpan", b"hMerge", b"vMerge"];
        (0..self.rows.len()).any(|row| {
            self.cells(tree, row)
                .into_iter()
                .any(|tc| SPANS.iter().any(|name| attr_text(tree, tc, name).is_some()))
        })
    }

    /// A column's width (`a:gridCol@w`), 0 when it has none.
    pub(super) fn col_width(&self, tree: &RawTree, col: usize) -> i64 {
        attr_text(tree, self.cols[col], b"w")
            .and_then(|w| w.parse().ok())
            .unwrap_or(0)
    }

    /// A row's height (`a:tr@h`), 0 when it has none.
    pub(super) fn row_height(&self, tree: &RawTree, row: usize) -> i64 {
        attr_text(tree, self.rows[row], b"h")
            .and_then(|h| h.parse().ok())
            .unwrap_or(0)
    }

    /// The frame's `a:ext` rewritten to `cx` by `cy`; nothing for a frame
    /// with no `a:ext`.
    fn ext_splice(&self, tree: &RawTree, cx: i64, cy: i64) -> Option<Splice> {
        let ext = self.ext?;
        Some(start_tag_splice(
            tree,
            ext,
            &[
                (b"cx", AttrEdit::Set(cx.max(0).to_string().into_bytes())),
                (b"cy", AttrEdit::Set(cy.max(0).to_string().into_bytes())),
            ],
        ))
    }
}

/// The start tag of `node` rewritten with these attributes.
fn start_tag_splice(tree: &RawTree, node: usize, table: &[(&[u8], AttrEdit)]) -> Splice {
    let (start, end) = match &tree.node(node).kind {
        RawKind::Element { start_tag, .. } => (start_tag.start, start_tag.end),
        _ => (0, 0),
    };
    Splice {
        start,
        end,
        bytes: build_start_tag_with_attrs(tree, node, table),
    }
}

/// `index` as a position among `count` rows or columns.
fn checked(what: &'static str, index: u32, count: usize) -> Result<usize, TableEditError> {
    let at = usize::try_from(index).unwrap_or(usize::MAX);
    if at < count {
        Ok(at)
    } else {
        Err(TableEditError::OutOfRange {
            what,
            index,
            count: u32::try_from(count).unwrap_or(u32::MAX),
        })
    }
}

/// `value` as a column's width or a row's height.
fn checked_size(what: &'static str, value: i64) -> Result<i64, TableEditError> {
    if (TABLE_MIN_SIZE_EMU..=TABLE_MAX_SIZE_EMU).contains(&value) {
        Ok(value)
    } else {
        Err(TableEditError::InvalidSize { what, value })
    }
}

/// Where a new row or column goes among `count`, and which existing one
/// it is a copy of: `like`, or the one before the new one's place.
fn insertion(
    what: &'static str,
    at: u32,
    like: Option<u32>,
    count: usize,
) -> Result<(usize, usize), TableEditError> {
    let at_index = usize::try_from(at).unwrap_or(usize::MAX);
    if at_index > count {
        return Err(TableEditError::OutOfRange {
            what,
            index: at,
            count: u32::try_from(count).unwrap_or(u32::MAX),
        });
    }
    if count >= usize::try_from(TABLE_MAX_LINES).unwrap_or(usize::MAX) {
        return Err(TableEditError::Full { what });
    }
    let like = match like {
        Some(like) => checked(what, like, count)?,
        None => at_index.saturating_sub(1),
    };
    Ok((at_index, like))
}

/// An insertion of `bytes` before sibling `at` of `nodes`, or after the
/// last when `at` is their count.
fn sibling_splice(tree: &RawTree, nodes: &[usize], at: usize, bytes: Vec<u8>) -> Splice {
    let offset = match nodes.get(at) {
        Some(&node) => tree.node(node).span.start,
        None => nodes.last().map_or(0, |&last| tree.node(last).span.end),
    };
    Splice {
        start: offset,
        end: offset,
        bytes,
    }
}

/// The removal of `node`.
fn removal(tree: &RawTree, node: usize) -> Splice {
    let span = tree.node(node).span;
    Splice {
        start: span.start,
        end: span.end,
        bytes: Vec::new(),
    }
}

/// A copy of row `row` with the text of every cell taken out, and without
/// the row's own `a:extLst` (which carries an id no two rows may share).
fn emptied_row(tree: &RawTree, table: &TableAt, row: usize) -> Vec<u8> {
    let node = table.rows[row];
    let RawKind::Element {
        start_tag,
        end_tag,
        empty_form,
        ..
    } = &tree.node(node).kind
    else {
        return Vec::new();
    };
    let mut out = tree.bytes(*start_tag).to_vec();
    if *empty_form {
        return out;
    }
    for tc in table.cells(tree, row) {
        out.extend_from_slice(&emptied_cell(tree, tc));
    }
    if let Some(end) = end_tag {
        out.extend_from_slice(tree.bytes(*end));
    }
    out
}

/// `widths` narrowed in proportion so that they add up to `total`. Left
/// as they are when `total` cannot be shared out without a column falling
/// under [`TABLE_MIN_SIZE_EMU`].
fn share_width(widths: &mut [i64], total: i64) {
    let sum: i64 = widths.iter().sum();
    let count = i64::try_from(widths.len()).unwrap_or(i64::MAX);
    if sum <= 0 || total < count.saturating_mul(TABLE_MIN_SIZE_EMU) {
        return;
    }
    let mut left = total;
    let last = widths.len().saturating_sub(1);
    for (i, w) in widths.iter_mut().enumerate() {
        let room = left - TABLE_MIN_SIZE_EMU * i64::try_from(last - i).unwrap_or(0);
        let share = if i == last {
            left
        } else {
            let exact = i128::from(*w) * i128::from(total) / i128::from(sum);
            i64::try_from(exact).unwrap_or(TABLE_MIN_SIZE_EMU)
        };
        *w = share.clamp(TABLE_MIN_SIZE_EMU, room.max(TABLE_MIN_SIZE_EMU));
        left -= *w;
    }
}

/// A new column: its `a:gridCol`, a cell in every row, and -- when the
/// table is to stay as wide as it was -- every other column's new width.
fn column_insertion(
    tree: &RawTree,
    table: &TableAt,
    widths: &mut Vec<i64>,
    (at, like, keep_width): (u32, Option<u32>, bool),
) -> Result<Vec<Splice>, TableEditError> {
    let (at, like) = insertion("column", at, like, table.cols.len())?;
    let before: i64 = widths.iter().sum();
    let old = widths.clone();
    widths.insert(at, old[like]);
    if keep_width {
        share_width(widths, before);
    }
    let mut col = b"<".to_vec();
    col.extend_from_slice(&prefix_of(tree, table.grid));
    col.extend_from_slice(format!("gridCol w=\"{}\"/>", widths[at]).as_bytes());
    let mut splices = vec![sibling_splice(tree, &table.cols, at, col)];
    for (i, &node) in table.cols.iter().enumerate() {
        let now = widths[if i < at { i } else { i + 1 }];
        if now != old[i] {
            let w = AttrEdit::Set(now.to_string().into_bytes());
            splices.push(start_tag_splice(tree, node, &[(b"w", w)]));
        }
    }
    for row in 0..table.rows.len() {
        let cells = table.cells(tree, row);
        let Some(&source) = cells.get(like.min(cells.len().saturating_sub(1))) else {
            continue;
        };
        splices.push(sibling_splice(
            tree,
            &cells,
            at.min(cells.len()),
            emptied_cell(tree, source),
        ));
    }
    Ok(splices)
}

/// A column taken out: its `a:gridCol` and its cell in every row.
fn column_removal(tree: &RawTree, table: &TableAt, col: usize) -> Vec<Splice> {
    let mut splices = vec![removal(tree, table.cols[col])];
    for row in 0..table.rows.len() {
        if let Some(&tc) = table.cells(tree, row).get(col) {
            splices.push(removal(tree, tc));
        }
    }
    splices
}

/// The text of one cell replaced.
fn cell_text_splice(
    tree: &RawTree,
    table: &TableAt,
    (row, col): (u32, u32),
    text: &str,
) -> Result<Splice, TableEditError> {
    let row = checked("row", row, table.rows.len())?;
    let cells = table.cells(tree, row);
    let col = checked("column", col, cells.len())?;
    let span = tree.node(cells[col]).span;
    let paragraphs: Vec<&str> = text.split('\n').collect();
    Ok(Splice {
        start: span.start,
        end: span.end,
        bytes: cell_with_text(tree, cells[col], &paragraphs),
    })
}

/// What the edit does to the part. An edit that changes the grid also
/// rewrites the frame's own size to the grid's.
fn splices_for(
    tree: &RawTree,
    table: &TableAt,
    edit: &TableEdit,
) -> Result<Vec<Splice>, TableEditError> {
    let (n_rows, n_cols) = (table.rows.len(), table.cols.len());
    let mut widths: Vec<i64> = (0..n_cols).map(|c| table.col_width(tree, c)).collect();
    let mut heights: Vec<i64> = (0..n_rows).map(|r| table.row_height(tree, r)).collect();
    let mut splices = Vec::new();
    match edit {
        TableEdit::CellText { row, col, text } => {
            return Ok(vec![cell_text_splice(tree, table, (*row, *col), text)?]);
        }
        TableEdit::InsertRow { at, like } => {
            let (at, like) = insertion("row", *at, *like, n_rows)?;
            splices.push(sibling_splice(
                tree,
                &table.rows,
                at,
                emptied_row(tree, table, like),
            ));
            heights.insert(at, heights[like]);
        }
        TableEdit::DeleteRow { row } => {
            let row = checked("row", *row, n_rows)?;
            if n_rows == 1 {
                return Err(TableEditError::LastOne { what: "row" });
            }
            splices.push(removal(tree, table.rows[row]));
            heights.remove(row);
        }
        TableEdit::InsertColumn {
            at,
            like,
            keep_width,
        } => {
            splices = column_insertion(tree, table, &mut widths, (*at, *like, *keep_width))?;
        }
        TableEdit::DeleteColumn { col } => {
            let col = checked("column", *col, n_cols)?;
            if n_cols == 1 {
                return Err(TableEditError::LastOne { what: "column" });
            }
            splices = column_removal(tree, table, col);
            widths.remove(col);
        }
        TableEdit::ColumnWidth { col, w_emu } => {
            let col = checked("column", *col, n_cols)?;
            widths[col] = checked_size("column", *w_emu)?;
            let w = AttrEdit::Set(widths[col].to_string().into_bytes());
            splices.push(start_tag_splice(tree, table.cols[col], &[(b"w", w)]));
        }
        TableEdit::RowHeight { row, h_emu } => {
            let row = checked("row", *row, n_rows)?;
            heights[row] = checked_size("row", *h_emu)?;
            let h = AttrEdit::Set(heights[row].to_string().into_bytes());
            splices.push(start_tag_splice(tree, table.rows[row], &[(b"h", h)]));
        }
    }
    splices.extend(table.ext_splice(tree, widths.iter().sum(), heights.iter().sum()));
    Ok(splices)
}

/// **Change one table**: the text of a cell, a row or column added or
/// removed, a column's width or a row's height. Returns the new package
/// and the declaration of what changed: one touch on the slide part,
/// naming the table and the edit.
///
/// # Errors
/// [`TableEditError::NotATable`] for a target that is something else;
/// [`TableEditError::OutOfRange`], [`TableEditError::LastOne`],
/// [`TableEditError::Full`], [`TableEditError::InvalidSize`],
/// [`TableEditError::InvalidText`] and [`TableEditError::Merged`] as each
/// says; [`TableEditError::Edit`] with [`EditError::PartNotFound`],
/// [`EditError::PartNotShapeBearing`] or [`EditError::ShapeNotFound`] for
/// a target that is not there, and for the container and XML failures any
/// edit can meet.
pub fn edit_table_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: &TableEdit,
) -> Result<(Vec<u8>, ChangeSet), TableEditError> {
    if let TableEdit::CellText { text, .. } = edit {
        if contains_illegal_xml_char(text) {
            return Err(TableEditError::InvalidText);
        }
    }
    let opc_limits = OpcLimits::default();
    let inventory = read_inventory(pptx_bytes, &opc_limits).map_err(EditError::from)?;
    let entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, entry, &opc_limits).map_err(EditError::from)?;
    let tree = RawTree::parse(&member.bytes, &XmlLimits::default()).map_err(EditError::from)?;
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, part_name, &mut diags)
        .map_err(EditError::from)?
        .ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;
    let node = find_any_node(&lifted.tree.shapes, shape_id)
        .ok_or(EditError::ShapeNotFound { shape_id })?;
    let table = match node {
        ShapeNode::GraphicFrame(frame) => TableAt::find(&tree, frame.at.node),
        _ => None,
    }
    .ok_or(TableEditError::NotATable { shape_id })?;
    if edit.changes_structure() && table.is_merged(&tree) {
        return Err(TableEditError::Merged);
    }

    let new_part = apply_splices(tree.src(), splices_for(&tree, &table, edit)?);
    let final_bytes =
        reassemble_with_edited_part(pptx_bytes, &inventory, &opc_limits, part_name, &new_part)?;
    let mut changeset = ChangeSet::new();
    changeset
        .record_touch(
            part_name,
            Some(format!(
                "/graphicFrame[{}]/tbl/{}",
                shape_id.to_hex(),
                edit.op_name()
            )),
        )
        .map_err(EditError::from)?;
    Ok((final_bytes, changeset))
}
