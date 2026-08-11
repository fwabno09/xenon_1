//! `a:tbl` (DrawingML table) raw-XML extraction — the same posture as
//! [`crate::theme`]'s `a:blipFill`/`a:solidFill` scanners and
//! [`crate::shape_kind`]'s `a:prstGeom` scanner: `p:graphicFrame`'s own
//! `a:graphic` subtree is not in `xenon-model`'s P0 typed subset at all
//! (`xenon_model::tree::GraphicFrame`'s own doc comment: "Internals stay
//! entirely bag-preserved... no content survives worse than before this
//! type existed"), so this module scans the already-captured
//! [`UnknownBag`] entry's raw bytes directly rather than re-parsing the
//! part's XML or waiting on a real typed `xenon-model` lift of `a:tbl`
//! (explicitly out of scope for this slice — too large a change, see
//! [`crate::shape_kind::slide_tables`]'s own doc comment for where this
//! feeds into rendering).
//!
//! **Scope, stated plainly (mirrors every other narrow-first-slice module
//! in this crate)**: this reads only what a *first*, visibly-correct
//! render needs —
//!
//! 1. the grid: column widths (`a:tblGrid/a:gridCol@w`) and row heights
//!    (`a:tr@h`), both EMU, authored values used verbatim (never
//!    reconciled against the graphic frame's own `ext`, never recomputed
//!    from content — real PowerPoint sometimes grows a row taller than its
//!    authored `@h` to fit content; this module never does);
//! 2. each cell's own plain text, grouped by paragraph and run
//!    (`a:tc/a:txBody/a:p/a:r` — `a:t`'s text content, decoded, plus a
//!    directly-authored `a:rPr@sz` when present).
//!
//! **Explicitly not read here** (all deliberate, all documented at their
//! own would-be call site rather than silently absent):
//! - `a:tblPr@firstRow`/`@bandRow`/`a:tableStyleId` and the `tblStyleLst`
//!   part it points into — no banding, no theme-derived cell colors. A
//!   real render needs a second part lookup (`tblStyleLst` lives in its
//!   own `ppt/tableStyles.xml`-shaped part) this slice does not add.
//! - `a:tcPr` entirely — no per-cell fill, no borders-per-side (`a:lnL/R/
//!   T/B`), no vertical anchor (`@anchor`), no cell margins (`@marL/R/T/
//!   B` — a plain fixed default is used at the paint call site instead,
//!   see [`crate::render`]'s own table paint code).
//! - `gridSpan`/`rowSpan`/`hMerge`/`vMerge` — merged cells are read as
//!   however many plain `a:tc` elements are actually present; no cell
//!   spans multiple grid positions.
//! - `a:br`/`a:fld` inside a paragraph — only `a:r` runs contribute text;
//!   a line break or a field code contributes nothing (neither appears in
//!   this project's own real fixture's table).
//!
//! Every scan here shares one real limitation of the raw-byte-span
//! technique itself (already true of every sibling scanner in this
//! crate): it assumes none of `a:tbl`/`a:tblGrid`/`a:tr`/`a:tc`/`a:p`/
//! `a:r` ever nests inside another instance of itself — true for all six
//! per ECMA-376's own table/paragraph content models — and it assumes
//! `a:t`'s own text content contains no literal, unescaped `</` byte
//! sequence, true for every entity-escaped run PowerPoint itself ever
//! authors (a CDATA-wrapped `a:t` containing a literal `</` would defeat
//! [`element_text_in`]'s own naive inner-text search; PowerPoint never
//! authors `a:t` as CDATA in practice).

use xenon_xml::emit::UnknownBag;

/// One `a:tbl`, narrowly lifted (see the module's own doc comment for the
/// exact scope). Column count is `col_widths_emu.len()`; a row's own cell
/// count may legitimately differ (a malformed/unusual deck) — callers
/// index defensively (`min(columns, row.cells.len())`), never assume the
/// two agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTable {
    /// `a:tblGrid/a:gridCol@w`, in document order, EMU, verbatim.
    pub col_widths_emu: Vec<i64>,
    /// `a:tr` elements, in document order.
    pub rows: Vec<RawTableRow>,
}

/// One `a:tr`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTableRow {
    /// `a:tr@h`, EMU, verbatim; `0` if absent/unparseable (defensive
    /// degrade, never a fabricated non-zero default — REL-REQ-5 posture).
    pub height_emu: i64,
    /// `a:tc` elements, in document order.
    pub cells: Vec<RawTableCell>,
}

/// One `a:tc`. Absent `a:txBody` (legal, if unusual) lifts as zero
/// paragraphs, never an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTableCell {
    /// `a:txBody/a:p` elements, each holding its own `a:r` runs, both in
    /// document order.
    pub paragraphs: Vec<Vec<RawTableRun>>,
}

/// One `a:r` inside a table cell's paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTableRun {
    /// `a:t`'s own decoded text content (entity/numeric references
    /// resolved via [`xenon_xml::text::attr_value`] — the same decode
    /// rules `xenon_xml::text::element_text` uses for a typed `Run.text`,
    /// applied to a raw byte span instead of a `RawTree` node since this
    /// run was never lifted through the typed model at all).
    pub text: String,
    /// This run's own directly-authored `a:rPr@sz` (hundredths of a
    /// point), or `None` when absent/unparseable — callers default to
    /// [`crate::text::DEFAULT_SZ_CENTIPT`], the same ECMA default every
    /// other run in this engine already falls back to. No chain
    /// resolution (`p:lstStyle`/theme/placeholder) — "directly authored
    /// or the flat engine default," the same posture the task's own scope
    /// note states for cell text generally.
    pub sz_centipt: Option<i32>,
}

/// Scan a `p:graphicFrame`'s own [`UnknownBag`] (`xenon_model::tree::
/// GraphicFrame::unknown`) for its `a:graphic` child and, within it, a
/// nested `a:tbl` — the exact "search the bag's entries for the one whose
/// local name matches, then string-scan its raw bytes" idiom
/// [`crate::theme::shape_blip_fill_rid`] already established for
/// `a:blipFill`. `None` when there is no `a:graphic` entry at all, no
/// nested `a:tbl`, or the `a:tblGrid` has zero parseable `a:gridCol`
/// entries (nothing to lay a grid out with) — never a panic, and never a
/// half-built [`RawTable`] with an empty grid.
///
/// Callers are expected to already know this frame's `graphic_ref.uri` is
/// the table graphic-data URI ([`crate::shape_kind::TABLE_GRAPHIC_DATA_URI`])
/// before calling this — this function itself never re-checks that URI
/// (same "caller already classified it" posture as every other bag
/// scanner in this crate, which never re-derives its own precondition
/// either).
#[must_use]
pub fn table_in_graphic_frame_bag(bag: &UnknownBag) -> Option<RawTable> {
    let graphic_bytes = bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"graphic".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(graphic_bytes).ok()?;

    let tbl_start = find_tag_start(text, "tbl")?;
    let tbl_end = find_tag_close(text, tbl_start, "tbl")?;
    let tbl_text = &text[tbl_start..tbl_end];

    let grid_start = find_tag_start(tbl_text, "tblGrid")?;
    let grid_end = find_tag_close(tbl_text, grid_start, "tblGrid")?;
    let col_widths_emu = parse_grid_cols(&tbl_text[grid_start..grid_end]);
    if col_widths_emu.is_empty() {
        return None;
    }

    let rows = parse_rows(&tbl_text[grid_end..]);

    Some(RawTable {
        col_widths_emu,
        rows,
    })
}

/// Repeated `a:gridCol@w` within an `a:tblGrid`'s own span — the same
/// "`find_tag_start`/`find_tag_close`, advance the cursor past each
/// match" repeated-sibling idiom [`crate::theme`]'s own `a:gs` (gradient
/// stop) scanner already uses. A `gridCol` with no parseable `@w` is
/// silently skipped (never a zero-width fabrication).
fn parse_grid_cols(grid_text: &str) -> Vec<i64> {
    let mut widths = Vec::new();
    let mut rest = grid_text;
    while let Some(col_start) = find_tag_start(rest, "gridCol") {
        let Some(col_end) = find_tag_close(rest, col_start, "gridCol") else {
            break;
        };
        if let Some(w) = extract_own_attr(rest, col_start, "w").and_then(|s| s.parse().ok()) {
            widths.push(w);
        }
        rest = &rest[col_end..];
    }
    widths
}

/// Repeated `a:tr` within (the post-`a:tblGrid` remainder of) an `a:tbl`'s
/// own span — same repeated-sibling idiom as [`parse_grid_cols`].
fn parse_rows(rest_of_tbl: &str) -> Vec<RawTableRow> {
    let mut rows = Vec::new();
    let mut rest = rest_of_tbl;
    while let Some(tr_start) = find_tag_start(rest, "tr") {
        let Some(tr_end) = find_tag_close(rest, tr_start, "tr") else {
            break;
        };
        let height_emu = extract_own_attr(rest, tr_start, "h")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let cells = parse_cells(&rest[tr_start..tr_end]);
        rows.push(RawTableRow { height_emu, cells });
        rest = &rest[tr_end..];
    }
    rows
}

/// Repeated `a:tc` within one `a:tr`'s own span.
fn parse_cells(tr_text: &str) -> Vec<RawTableCell> {
    let mut cells = Vec::new();
    let mut rest = tr_text;
    while let Some(tc_start) = find_tag_start(rest, "tc") {
        let Some(tc_end) = find_tag_close(rest, tc_start, "tc") else {
            break;
        };
        let paragraphs = parse_txbody_paragraphs(&rest[tc_start..tc_end]);
        cells.push(RawTableCell { paragraphs });
        rest = &rest[tc_end..];
    }
    cells
}

/// `a:tc/a:txBody/a:p*` — `Vec::new()` when the cell has no `a:txBody` at
/// all (an empty cell, legal and common — e.g. the corner cell of a
/// header-banded table).
fn parse_txbody_paragraphs(tc_text: &str) -> Vec<Vec<RawTableRun>> {
    let Some(txbody_start) = find_tag_start(tc_text, "txBody") else {
        return Vec::new();
    };
    let Some(txbody_end) = find_tag_close(tc_text, txbody_start, "txBody") else {
        return Vec::new();
    };
    let txbody_text = &tc_text[txbody_start..txbody_end];

    let mut paragraphs = Vec::new();
    let mut rest = txbody_text;
    while let Some(p_start) = find_tag_start(rest, "p") {
        let Some(p_end) = find_tag_close(rest, p_start, "p") else {
            break;
        };
        paragraphs.push(parse_runs(&rest[p_start..p_end]));
        rest = &rest[p_end..];
    }
    paragraphs
}

/// `a:p/a:r*` — a run with no `a:t` at all contributes an empty-text
/// entry rather than being dropped (mirrors `xenon_core::text::
/// resolve_slide_text_runs`'s own "an empty text run gets its own
/// zero-width entry" posture: structurally present, just nothing to
/// shape).
fn parse_runs(p_text: &str) -> Vec<RawTableRun> {
    let mut runs = Vec::new();
    let mut rest = p_text;
    while let Some(r_start) = find_tag_start(rest, "r") {
        let Some(r_end) = find_tag_close(rest, r_start, "r") else {
            break;
        };
        let r_text = &rest[r_start..r_end];
        let sz_centipt = find_tag_start(r_text, "rPr")
            .and_then(|rpr_start| extract_own_attr(r_text, rpr_start, "sz"))
            .and_then(|s| s.parse().ok());
        let text = find_tag_start(r_text, "t")
            .map(|t_start| element_text_in(r_text, t_start, "t"))
            .unwrap_or_default();
        runs.push(RawTableRun { text, sz_centipt });
        rest = &rest[r_end..];
    }
    runs
}

/// The decoded character-data content of the leaf element opening at
/// `tag_start` whose local name is `tag` (`a:t`'s only real caller here) —
/// empty string for a self-closing element (`<a:t/>`) or one with no `</`
/// closer found. See the module's own doc comment for the CDATA-
/// containing-a-literal-`</`edge case this does not handle (never
/// authored by PowerPoint in practice). Decodes via [`xenon_xml::text::
/// attr_value`] — that function's own contract ("decode one attribute
/// value") is written for attributes, but XML's entity/numeric-reference
/// decode rules are identical for text content, so reusing it here avoids
/// a second hand-rolled unescaper for the same five-entity-plus-numeric-
/// refs grammar quick-xml already implements once.
fn element_text_in(text: &str, tag_start: usize, tag: &str) -> String {
    let Some(attrs_end) = text[tag_start..].find(['>', '/']).map(|p| p + tag_start) else {
        return String::new();
    };
    if text.as_bytes().get(attrs_end) == Some(&b'/') {
        return String::new(); // self-closing <a:t/>: no text
    }
    let open_end = attrs_end + 1;
    let Some(tag_end) = find_tag_close(text, tag_start, tag) else {
        return String::new();
    };
    let Some(close_rel) = text.get(open_end..tag_end).and_then(|s| s.find("</")) else {
        return String::new();
    };
    let inner = &text[open_end..open_end + close_rel];
    xenon_xml::text::attr_value(inner.as_bytes()).unwrap_or_default()
}

/// The local (prefix-stripped) element name of one `<tag …>`-starting
/// byte span, or `None` if `bytes` does not start with a `<` tag open.
/// Same tiny helper as `crate::theme`'s/`crate::shape_kind`'s own copies —
/// kept separate rather than shared, per those modules' own doc comments
/// ("a future `xenon-model` typed read path retires every raw-XML half
/// together").
fn element_local_name(bytes: &[u8]) -> Option<&[u8]> {
    let rest = bytes.strip_prefix(b"<")?;
    let end = rest.iter().position(|&b| {
        b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b'/' || b == b'>'
    })?;
    let name = &rest[..end];
    Some(match name.iter().rposition(|&b| b == b':') {
        Some(colon) => &name[colon + 1..],
        None => name,
    })
}

/// Byte offset just past `<` for a tag whose local name is `tag` (matches
/// any namespace prefix), or `None` if not found. Same helper as
/// `crate::theme::find_tag_start`.
fn find_tag_start(text: &str, tag: &str) -> Option<usize> {
    let mut search_from = 0;
    while let Some(rel) = text[search_from..].find('<') {
        let start = search_from + rel + 1;
        let after = &text[start..];
        let Some(name_end) = after.find([' ', '\t', '\n', '\r', '/', '>']) else {
            return None;
        };
        let name = &after[..name_end];
        let local = name.rsplit(':').next().unwrap_or(name);
        if local == tag {
            return Some(start);
        }
        search_from = start;
    }
    None
}

/// The value of `attr` on the *opening* tag starting at `tag_start`. Same
/// helper as `crate::theme::extract_own_attr`.
fn extract_own_attr(text: &str, tag_start: usize, attr: &str) -> Option<String> {
    let attrs_end = text[tag_start..].find(['>', '/'])? + tag_start;
    let tag_text = &text[tag_start..attrs_end];
    let needle = format!("{attr}=\"");
    let attr_start = tag_text.find(&needle)? + needle.len();
    let rest = &tag_text[attr_start..];
    let attr_end = rest.find('"')?;
    Some(rest[..attr_end].to_string())
}

/// The byte offset just past the matching close of the tag opened at
/// `tag_start` (self-closing, or the paired end tag). Same helper (and
/// same "does not nest inside itself" precondition on `tag`) as
/// `crate::theme::find_tag_close` — see the module's own doc comment for
/// why that precondition holds for every tag this module ever passes in.
fn find_tag_close(text: &str, tag_start: usize, tag: &str) -> Option<usize> {
    let attrs_end = text[tag_start..].find(['>', '/'])? + tag_start;
    if text.as_bytes().get(attrs_end) == Some(&b'/') {
        let gt = text[attrs_end..].find('>')? + attrs_end;
        return Some(gt + 1);
    }
    let mut search_from = attrs_end;
    loop {
        let close_rel = text[search_from..].find("</")?;
        let close_start = search_from + close_rel + 2;
        let after = &text[close_start..];
        let name_end = after.find('>')?;
        let name = &after[..name_end];
        let local = name.rsplit(':').next().unwrap_or(name);
        if local == tag {
            return Some(close_start + name_end + 1);
        }
        search_from = close_start + name_end + 1;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_xml::emit::Anchor;

    fn bag_with(xml: &[u8]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    /// Byte-for-byte this task's own real fixture (`Test_Examples/pptx/
    /// python-pptx_test_slides.pptx` slide1's "Table 15" shape, confirmed
    /// against the real deck's own `a:graphicFrame/a:graphic` subtree) —
    /// a 2-column, 2-row table with plain header/body text, no `a:rPr@sz`
    /// authored on any run (so every run must default at the *caller*,
    /// not resolve a size here).
    fn real_fixture_graphic_xml() -> Vec<u8> {
        br#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" bandRow="1"><a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId></a:tblPr><a:tblGrid><a:gridCol w="2052228"/><a:gridCol w="2052228"/></a:tblGrid><a:tr h="370840"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Col head 1</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Col head 2</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr><a:tr h="370840"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Cell text 1</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Cell text 2</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#.to_vec()
    }

    #[test]
    fn table_in_graphic_frame_bag_reads_the_real_fixtures_grid_and_cell_text() {
        let bag = bag_with(&real_fixture_graphic_xml());
        let table = table_in_graphic_frame_bag(&bag).expect("real fixture must parse");
        assert_eq!(table.col_widths_emu, vec![2_052_228, 2_052_228]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0].height_emu, 370_840);
        assert_eq!(table.rows[1].height_emu, 370_840);

        let cell_text = |r: usize, c: usize| -> &str {
            table.rows[r].cells[c].paragraphs[0][0].text.as_str()
        };
        assert_eq!(cell_text(0, 0), "Col head 1");
        assert_eq!(cell_text(0, 1), "Col head 2");
        assert_eq!(cell_text(1, 0), "Cell text 1");
        assert_eq!(cell_text(1, 1), "Cell text 2");

        // No `a:rPr@sz` authored anywhere in the real fixture -- every run
        // must resolve `None`, not a fabricated size.
        assert_eq!(table.rows[0].cells[0].paragraphs[0][0].sz_centipt, None);
    }

    #[test]
    fn table_in_graphic_frame_bag_none_without_a_graphic_entry() {
        let bag = UnknownBag::new();
        assert_eq!(table_in_graphic_frame_bag(&bag), None);
    }

    /// `table_in_graphic_frame_bag` never re-checks `a:graphicData@uri`
    /// itself (the module's own doc comment: "callers are expected to
    /// already know... this function itself never re-checks that URI") —
    /// what actually makes a non-table `a:graphic` (e.g. a chart) resolve
    /// to `None` here is simply the *absence* of any `a:tbl` element to
    /// find, proven directly rather than only asserted in prose.
    #[test]
    fn table_in_graphic_frame_bag_none_without_a_tbl_element() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="urn:x" r:id="rId1"/></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        assert_eq!(table_in_graphic_frame_bag(&bag), None);
    }

    #[test]
    fn table_in_graphic_frame_bag_none_when_tblgrid_has_no_gridcols() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid/></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        assert_eq!(table_in_graphic_frame_bag(&bag), None);
    }

    #[test]
    fn table_in_graphic_frame_bag_reads_a_run_with_an_authored_sz() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:rPr lang="en-US" sz="2400" b="1"/><a:t>Big</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        let run = &table.rows[0].cells[0].paragraphs[0][0];
        assert_eq!(run.text, "Big");
        assert_eq!(run.sz_centipt, Some(2400));
    }

    #[test]
    fn table_in_graphic_frame_bag_decodes_entity_references_in_cell_text() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>R&amp;D &lt;lab&gt;</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.rows[0].cells[0].paragraphs[0][0].text, "R&D <lab>");
    }

    #[test]
    fn table_in_graphic_frame_bag_gives_an_empty_cell_zero_paragraphs() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="100"/><a:gridCol w="100"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:p><a:r><a:t>Left</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.rows[0].cells.len(), 2);
        assert!(table.rows[0].cells[1].paragraphs.is_empty());
    }

    #[test]
    fn table_in_graphic_frame_bag_reads_multiple_rows_and_columns_at_their_own_position() {
        let xml = br#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="10"/><a:gridCol w="20"/><a:gridCol w="30"/></a:tblGrid><a:tr h="1"><a:tc><a:txBody><a:p><a:r><a:t>A1</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>B1</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>C1</a:t></a:r></a:p></a:txBody></a:tc></a:tr><a:tr h="2"><a:tc><a:txBody><a:p><a:r><a:t>A2</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>B2</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>C2</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic>"#;
        let bag = bag_with(xml);
        let table = table_in_graphic_frame_bag(&bag).unwrap();
        assert_eq!(table.col_widths_emu, vec![10, 20, 30]);
        assert_eq!(table.rows.len(), 2);
        let text_at = |r: usize, c: usize| table.rows[r].cells[c].paragraphs[0][0].text.clone();
        assert_eq!(text_at(0, 0), "A1");
        assert_eq!(text_at(0, 1), "B1");
        assert_eq!(text_at(0, 2), "C1");
        assert_eq!(text_at(1, 0), "A2");
        assert_eq!(text_at(1, 1), "B2");
        assert_eq!(text_at(1, 2), "C2");
    }
}
