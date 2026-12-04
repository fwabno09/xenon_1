//! A new table on a slide.
//!
//! The table is a real one: a `p:graphicFrame` holding an `a:tbl`, which
//! PowerPoint, Google Slides and LibreOffice all open as a table.
//!
//! **Every cell says how it looks.** A table can take its look from a
//! table style, named by id and defined in `ppt/tableStyles.xml`; most
//! decks define none, programs differ in which ids they know without a
//! definition, and what a style does to a cell depends on where the cell
//! is, so a row copied elsewhere changes colour. A table made here leans
//! on none of that. It names the style that adds nothing ("No Style, No
//! Grid"), and each cell states its own fill, its own four borders and
//! the size and colour of its text -- all by reference to the theme, so
//! the table is still the deck's colours, and follows a change of theme.
//!
//! The first row is a header -- filled with the theme's first accent,
//! its text the theme's light colour -- when the table has a second row
//! to be the header of.

use super::error::EditError;
use super::package::reassemble_with_edited_part;
use super::recording::added_shape_node_path;
use super::shape_lifecycle::mint_next_cnvpr_id;
use super::table::{TableEditError, TABLE_MAX_LINES, TABLE_MAX_SIZE_EMU, TABLE_MIN_SIZE_EMU};
use crate::emit::emit_part_with_appended_shape;
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// The style a new table names: PowerPoint's "No Style, No Grid", which
/// gives a cell nothing the cell does not say itself.
const NO_STYLE_ID: &str = "{2D5ABB26-0587-4C30-8999-92F81FD0307C}";

/// The size of a new table's text, hundredths of a point.
const TEXT_SZ_CENTIPT: u32 = 1400;

/// The width of a new table's cell borders, EMU: three quarters of a
/// point, one pixel at 96 to the inch.
const BORDER_W_EMU: u32 = 9525;

/// A table to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewTableSpec {
    /// How many rows, 1..=[`TABLE_MAX_LINES`].
    pub rows: u32,
    /// How many columns, 1..=[`TABLE_MAX_LINES`].
    pub cols: u32,
    /// Where its top-left corner goes, EMU.
    pub off: (i64, i64),
    /// How much room it is given, EMU. The columns share the width and
    /// the rows the height, in whole EMU, so the table made can be up to
    /// a column's count of EMU narrower, and a row's count shorter.
    pub ext: (i64, i64),
}

/// `count` as a number of rows or columns.
fn checked_count(what: &'static str, count: u32) -> Result<i64, TableEditError> {
    if (1..=TABLE_MAX_LINES).contains(&count) {
        Ok(i64::from(count))
    } else {
        Err(TableEditError::InvalidSize {
            what,
            value: i64::from(count),
        })
    }
}

/// One share of `whole` among `count`, as a column's width or a row's
/// height.
fn checked_share(what: &'static str, whole: i64, count: i64) -> Result<i64, TableEditError> {
    let share = whole.div_euclid(count);
    if (TABLE_MIN_SIZE_EMU..=TABLE_MAX_SIZE_EMU).contains(&share) {
        Ok(share)
    } else {
        Err(TableEditError::InvalidSize { what, value: whole })
    }
}

/// `<a:solidFill>` naming one of the theme's colours.
fn theme_fill(name: &str) -> String {
    format!("<a:solidFill><a:schemeClr val=\"{name}\"/></a:solidFill>")
}

/// One cell: empty, with the text typed into it `ink`, filled `fill`,
/// and a thin border in the theme's text colour on each side.
fn cell_xml(fill: &str, ink: &str) -> String {
    let mut out = format!(
        "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr sz=\"{TEXT_SZ_CENTIPT}\">{}\
         </a:endParaRPr></a:p></a:txBody><a:tcPr>",
        theme_fill(ink)
    );
    for side in ["lnL", "lnR", "lnT", "lnB"] {
        out.push_str(&format!(
            "<a:{side} w=\"{BORDER_W_EMU}\" cap=\"flat\" cmpd=\"sng\" algn=\"ctr\">{}\
             <a:prstDash val=\"solid\"/></a:{side}>",
            theme_fill("tx1")
        ));
    }
    out.push_str(&theme_fill(fill));
    out.push_str("</a:tcPr></a:tc>");
    out
}

/// The whole `p:graphicFrame`.
fn table_xml(id: u32, spec: NewTableSpec, col_w: i64, row_h: i64) -> Vec<u8> {
    let (cols, rows) = (i64::from(spec.cols), i64::from(spec.rows));
    let mut out = format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Table {id}\"/>\
         <p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/>\
         </p:nvGraphicFramePr><p:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></p:xfrm>\
         <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\">\
         <a:tbl><a:tblPr{}><a:tableStyleId>{NO_STYLE_ID}</a:tableStyleId></a:tblPr><a:tblGrid>",
        spec.off.0,
        spec.off.1,
        col_w * cols,
        row_h * rows,
        if spec.rows > 1 { " firstRow=\"1\"" } else { "" },
    );
    for _ in 0..spec.cols {
        out.push_str(&format!("<a:gridCol w=\"{col_w}\"/>"));
    }
    out.push_str("</a:tblGrid>");
    let header = cell_xml("accent1", "lt1");
    let body = cell_xml("bg1", "tx1");
    for row in 0..spec.rows {
        out.push_str(&format!("<a:tr h=\"{row_h}\">"));
        let cell = if row == 0 && spec.rows > 1 {
            &header
        } else {
            &body
        };
        for _ in 0..spec.cols {
            out.push_str(cell);
        }
        out.push_str("</a:tr>");
    }
    out.push_str("</a:tbl></a:graphicData></a:graphic></p:graphicFrame>");
    out.into_bytes()
}

/// **Add a table** to the slide at `part_name`, on top of everything
/// else on it. Returns the new package, the table's id and the
/// declaration of what changed: one touch on the slide part, naming the
/// table that now exists.
///
/// # Errors
/// [`TableEditError::InvalidSize`] for a count of rows or columns outside
/// 1..=[`TABLE_MAX_LINES`], or room that leaves a column narrower, or a
/// row shorter, than [`TABLE_MIN_SIZE_EMU`] (or more than
/// [`TABLE_MAX_SIZE_EMU`]); [`TableEditError::Edit`] with
/// [`EditError::PartNotFound`] or [`EditError::PartNotShapeBearing`] for
/// a part that is not a slide, and for the container and XML failures any
/// edit can meet.
pub fn add_table_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    spec: NewTableSpec,
) -> Result<(Vec<u8>, ObjectId, ChangeSet), TableEditError> {
    let col_w = checked_share("column", spec.ext.0, checked_count("columns", spec.cols)?)?;
    let row_h = checked_share("row", spec.ext.1, checked_count("rows", spec.rows)?)?;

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

    let minted = mint_next_cnvpr_id(&lifted.tree.shapes);
    let new_part =
        emit_part_with_appended_shape(&tree, &lifted, table_xml(minted, spec, col_w, row_h));
    let final_bytes =
        reassemble_with_edited_part(pptx_bytes, &inventory, &opc_limits, part_name, &new_part)?;
    let id = ObjectId::derive_shape(part_name, minted);
    let mut changeset = ChangeSet::new();
    changeset
        .record_touch(part_name, Some(added_shape_node_path(id)))
        .map_err(EditError::from)?;
    Ok((final_bytes, id, changeset))
}
