//! What an editor asks about the tables on a slide.
//!
//! The `"shape"` view says a graphic frame is there and where; it says
//! nothing of what is in it. An editor that lets a table be typed in has
//! to know its grid -- to find the cell under a click, and to put its
//! typing field over that cell -- and, for each cell, what it holds and
//! what the slide's picture shows there: the text, the size and colour
//! text typed into it will have, and the colour it is filled with.
//!
//! The grid, the text and the look of typed text are read by the reading
//! the table edits are made from ([`xenon_model::edit::table_facts`]), so
//! "row 2, column 1" is the same cell here and in the edit that follows.
//! The colours are resolved by what the picture is drawn from: the
//! slide's theme and colour map, and for a cell's fill the same resolver
//! the renderer asks ([`resolve_cell_fill`]).

use super::Engine;
use crate::error::json_string;
use crate::table::{table_in_graphic_frame_bag, RawTable};
use crate::table_style::{
    read_table_style_list_for_presentation, resolve_cell_fill, CellPosition, TableStyleList,
};
use crate::text::DEFAULT_SZ_CENTIPT;
use crate::theme::{color_ref_in, resolve_scheme_color_name, ClrMap, ColorScheme, FillColorRef};
use xenon_layout::color::{apply_color_transforms, ResolvedColor};
use xenon_model::edit::{table_facts, CellFacts, TableFacts};
use xenon_model::lift::lift_part;
use xenon_model::tree::{GraphicFrame, ShapeNode};

/// Every graphic frame under `nodes`, in drawing order, groups included.
fn frames<'a>(nodes: &'a [ShapeNode], out: &mut Vec<&'a GraphicFrame>) {
    for node in nodes {
        match node {
            ShapeNode::GraphicFrame(frame) => out.push(frame),
            ShapeNode::Group(group) => frames(&group.children, out),
            ShapeNode::Shape(_) | ShapeNode::Connector(_) | ShapeNode::Picture(_) => {}
        }
    }
}

/// `"RRGGBB"`, or `null`.
fn hex_or_null(color: Option<ResolvedColor>) -> String {
    color.map_or_else(
        || "null".to_string(),
        |c| format!("\"{:02X}{:02X}{:02X}\"", c.r, c.g, c.b),
    )
}

/// The colours a slide's tables are resolved against.
struct Palette<'a> {
    clr_map: &'a ClrMap,
    scheme: &'a ColorScheme,
    styles: Option<TableStyleList>,
}

impl Palette<'_> {
    /// An `a:solidFill`, as XML, against the slide's theme.
    fn ink(&self, solid_fill_xml: &str) -> Option<ResolvedColor> {
        let authored = color_ref_in(solid_fill_xml)?;
        let base = match &authored.base {
            FillColorRef::Srgb(rgb) => Some(*rgb),
            FillColorRef::Scheme(name) => {
                resolve_scheme_color_name(name, self.clr_map, self.scheme)
            }
        }?;
        Some(apply_color_transforms(
            (base.r, base.g, base.b),
            &authored.transforms,
        ))
    }

    /// What the picture fills the cell at `row`, `col` with.
    fn fill(&self, table: &RawTable, row: usize, col: usize) -> Option<ResolvedColor> {
        let cell = table.rows.get(row)?.cells.get(col)?;
        let style = self
            .styles
            .as_ref()
            .and_then(|list| list.style_for(table.tbl_pr.table_style_id.as_deref()));
        let pos = CellPosition {
            row_idx: row,
            col_idx: col,
            row_count: table.rows.len(),
            col_count: table.col_widths_emu.len(),
            first_row_flag: table.tbl_pr.first_row,
            last_row_flag: table.tbl_pr.last_row,
            first_col_flag: table.tbl_pr.first_col,
            last_col_flag: table.tbl_pr.last_col,
            band_row_flag: table.tbl_pr.band_row,
            band_col_flag: table.tbl_pr.band_col,
        };
        resolve_cell_fill(
            style,
            cell.direct_fill.as_ref(),
            pos,
            self.clr_map,
            self.scheme,
        )
    }
}

/// What a merged cell adds to its entry: `"span": [columns, rows]` for a
/// cell that takes up more than its own place in the grid, and
/// `"covered": true` for one that lies under such a cell. Nothing for
/// every other cell, which is nearly all of them.
fn merge_json(cell: &CellFacts) -> String {
    let mut out = String::new();
    if cell.grid_span > 1 || cell.row_span > 1 {
        out.push_str(&format!(",\"span\":[{},{}]", cell.grid_span, cell.row_span));
    }
    if cell.covered {
        out.push_str(",\"covered\":true");
    }
    out
}

/// One table as JSON.
fn table_json(facts: &TableFacts, drawn: Option<&RawTable>, palette: &Palette<'_>) -> String {
    let numbers = |values: &[i64]| {
        values
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",")
    };
    let mut rows = Vec::with_capacity(facts.cells.len());
    for (r, row) in facts.cells.iter().enumerate() {
        let cells: Vec<String> = row
            .iter()
            .enumerate()
            .map(|(c, cell)| {
                format!(
                    "{{\"text\":{},\"sz_centipt\":{},\"color\":{},\"fill\":{}{}}}",
                    json_string(&cell.text),
                    cell.sz_centipt.unwrap_or(DEFAULT_SZ_CENTIPT),
                    hex_or_null(cell.color_xml.as_deref().and_then(|xml| palette.ink(xml))),
                    hex_or_null(drawn.and_then(|table| palette.fill(table, r, c))),
                    merge_json(cell),
                )
            })
            .collect();
        rows.push(format!("[{}]", cells.join(",")));
    }
    format!(
        "{{\"cols\":[{}],\"rows\":[{}],\"merged\":{},\"cells\":[{}]}}",
        numbers(&facts.col_widths_emu),
        numbers(&facts.row_heights_emu),
        facts.merged,
        rows.join(","),
    )
}

impl Engine {
    /// The tables of the slide at `part_name`, as one JSON object keyed
    /// by object id, in drawing order:
    ///
    /// ```json
    /// {"<hex>": {"cols": [2000000, 2000000], "rows": [400000, 400000],
    ///            "merged": false,
    ///            "cells": [[{"text": "Planet", "sz_centipt": 1400,
    ///                        "color": "FFFFFF", "fill": "4472C4"}, ..], ..]}}
    /// ```
    ///
    /// `cols` and `rows` are each column's width and each row's height,
    /// EMU, as the file states them -- the grid the picture is drawn on,
    /// from the frame's top-left corner. `merged` says a cell spans
    /// others: the rows and columns of such a table cannot be added or
    /// removed. Each cell's `text` is its paragraphs with a line feed
    /// between them -- what `set_table_cell_text` replaces; `sz_centipt`
    /// and `color` are what text typed into it will be written with
    /// (`null`: no colour is stated, and the picture draws black); `fill`
    /// is the colour the picture fills it with (`null`: none). A cell
    /// merged with others also says `"span": [columns, rows]` -- how much
    /// of the grid it takes up -- and each cell under it `"covered":
    /// true`: an editor types in the cell that covers it.
    ///
    /// `{}` when the slide has no table, or its part does not lift.
    pub(super) fn tables_json(&self, part_name: &str) -> String {
        let Some(slide_raw) = self
            .package
            .part(part_name)
            .and_then(|p| p.xml(&self.xml_limits).ok())
        else {
            return "{}".to_string();
        };
        let mut diags = Vec::new();
        let Ok(Some(lifted)) = lift_part(slide_raw, part_name, &mut diags) else {
            return "{}".to_string();
        };
        let mut found = Vec::new();
        frames(&lifted.tree.shapes, &mut found);
        let tables: Vec<(&GraphicFrame, TableFacts)> = found
            .into_iter()
            .filter_map(|frame| Some((frame, table_facts(slide_raw, frame.at.node)?)))
            .collect();
        if tables.is_empty() {
            // Most slides: nothing of the theme is read for them.
            return "{}".to_string();
        }
        let chain = self.text_chain(part_name, slide_raw);
        let palette = Palette {
            clr_map: &chain.clr_map,
            scheme: &chain.scheme,
            styles: read_table_style_list_for_presentation(&self.package, &self.xml_limits),
        };
        let entries: Vec<String> = tables
            .iter()
            .map(|(frame, facts)| {
                let drawn = table_in_graphic_frame_bag(&frame.unknown);
                format!(
                    "{}:{}",
                    json_string(&frame.id.to_hex()),
                    table_json(facts, drawn.as_ref(), &palette)
                )
            })
            .collect();
        format!("{{{}}}", entries.join(","))
    }
}
