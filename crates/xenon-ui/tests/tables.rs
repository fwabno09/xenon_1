//! Tables in the editor: a table is a real table (one op makes it), its
//! cells are typed in through a field dressed as the engine's picture, and
//! its rows and columns are added, removed and resized by the engine's own
//! table ops. Each test pins how the feature is built into the page.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_ui::PAGE;

/// The text of one function of the page's script, by its opening line.
fn body(start: &str) -> &'static str {
    xenon_ui::function_body(start).unwrap_or_else(|| panic!("{start} is in the page"))
}

/// Every one of `needed` is in `text`.
fn has_all(text: &str, needed: &[&str]) {
    for n in needed {
        assert!(text.contains(n), "{n}\n--- in ---\n{text}");
    }
}

/// **Insert > Table is one op.** The page asks the engine for a table
/// (`add_table`) and goes straight into its first cell. It draws no boxes
/// of its own and groups nothing: the stand-in made of grouped shapes is
/// gone.
#[test]
fn a_table_is_one_op_and_its_first_cell_is_ready() {
    let insert = body("async function insertTable(rows, cols) {");
    has_all(
        insert,
        &[
            "{ add_table: { slide: current, rows, cols, off_emu: off, ext_emu: { cx, cy } } }",
            r#"await startCellTyping(id, 0, 0, "all");"#,
        ],
    );
    for gone in ["add_shape", "group_shapes", "set_shape_text"] {
        assert!(!insert.contains(gone), "{gone}: {insert}");
    }
    assert!(
        !PAGE.contains("TABLE_INK"),
        "the stand-in's colours are gone"
    );
}

/// **The field mirrors the engine's picture.** It is a text area, never a
/// drawing; it is dressed with the cell's text size, colour, the engine's
/// margins, and its first line stands where the engine stands it -- the
/// difference between the engine face's ascent and the browser's measured
/// baseline is made up in the top margin. Lines are one size apart and are
/// never broken, as in the engine's picture.
#[test]
fn the_cell_field_is_dressed_as_the_engines_picture() {
    has_all(
        PAGE,
        &[
            r#"<textarea id="cellBox" wrap="off""#,
            r#"<div id="cellCovers" aria-hidden="true">"#,
            "const CELL_ASCENT = 1950 / 2048;",
            "const CELL_PAD_X = 7.2, CELL_PAD_Y = 3.6;",
            "line-height: 1em; white-space: pre;",
        ],
    );
    let dress = body("function dressCell(el, s, r, col, field) {");
    has_all(
        dress,
        &[
            r#"el.style.fontSize = (cell.sz_centipt / 100 * unit).toFixed(4) + "cqw";"#,
            "(CELL_ASCENT - cellBaseline()).toFixed(4)}em)",
            r#"const ink = cell.color || "000000";"#,
            "el.style.background = cellGround(s, cell, ink, field);",
        ],
    );
    let probe = body("function cellBaseline() {");
    has_all(
        probe,
        &[
            r#"textNode("div", "cellProbe", "x")"#,
            "cellFontBase = down / size;",
        ],
    );
}

/// **Typing is sent quietly, in turn.** What a cell holds goes to the
/// engine when the typing pauses and when the cell is left, as one
/// `set_table_cell_text` on the session's lane -- with the row's height
/// when the text needs more room, by PowerPoint's rule of 1.2 lines of the
/// text's size per line plus the cell's margins. It is a quiet send: the
/// slide is drawn again once, after the sends a redraw stands for.
#[test]
fn typing_is_sent_quietly_and_the_row_grows_with_its_text() {
    let send = body("function sendCell(c, r, col, value, group) {");
    has_all(
        send,
        &[
            "{ set_table_cell_text: { target: c.id, row: r, col, text: value } }",
            "{ set_table_row_height: { target: c.id, row: r, h_emu: want } }",
            r#"await sendTxn(ops, "set_table_cell_text", group)"#,
            "const sending = cellJob(c, async () => {",
            "if (want !== now) redrawCells(c);",
        ],
    );
    assert!(!send.contains("postEdit"), "a quiet send: {send}");
    let need = body("function rowNeed(t, r, textOf) {");
    assert!(
        need.contains("lines * 1.2 * cell.sz_centipt / 100 + 2 * CELL_PAD_Y"),
        "{need}"
    );
    let typed = body("function cellTyped() {");
    has_all(typed, &["sizeCellBox();", "}, 700);"]);
    let redraw = body("function redrawCells(c) {");
    has_all(
        redraw,
        &[
            "if (c.redraw) return c.redraw;",
            "if (c.seq > upto) { redrawCells(c); return; }",
            "await refreshAfterEdits();",
            "if (cellTyping === c) setStatus(CELL_SAYING);",
            "forgetSent(c, upto);",
        ],
    );
    // Each visit to a cell is one step for Undo.
    let enter = body("function enterCell(c, row, col, how) {");
    assert!(enter.contains(r#"c.group = newGroup("cell");"#), "{enter}");
}

/// **Tab, arrows, Esc.** Tab goes to the next cell that is seen (a cell
/// under a merged one is skipped) and past the last one adds a row --
/// except in a table with merged cells. An arrow at the edge of the text
/// goes on into the cell that way. Esc lets go of a held line first, then
/// a pop-up, then the typing.
#[test]
fn the_keys_of_a_cell() {
    let keys = body("function cellKeyDown(e) {");
    has_all(
        keys,
        &[
            r#"if (e.key === "Tab") {"#,
            "cellTab(c, e.shiftKey ? -1 : 1);",
            "if (tableDrag) cancelTableDrag();",
            "else stopCellTyping();",
            "const to = cellArrow(c, e.key);",
        ],
    );
    let tab = body("function cellTab(c, way) {");
    has_all(
        tab,
        &[
            r#"if (!t.merged) tableAdd("row", rows, { enter: [rows, 0, "all"] });"#,
            "!t.cells[r][col].covered",
            r#"moveToCell(r, col, "all");"#,
        ],
    );
    has_all(
        PAGE,
        &[
            r#"$("cellBox").addEventListener("keydown", cellKeyDown);"#,
            r#"$("cellBox").addEventListener("input", cellTyped);"#,
            r#"$("cellBox").addEventListener("paste", cellPasted);"#,
        ],
    );
    // A paste is plain text: no tab or other control character gets in.
    let clean = body("function cleanCellText(value) {");
    assert!(clean.contains(r#".replace(/\r\n?/g, "\n")"#), "{clean}");
}

/// **Clicks.** A click on a selected table (or Enter) types in a cell; a
/// press on the table being typed in goes to the cell under it rather than
/// starting a drag; a click on the covered part of a merged cell lands in
/// the cell that covers it.
#[test]
fn a_click_types_in_the_cell_under_it() {
    let at = body("function typeAt(id, clientX, clientY) {");
    has_all(
        at,
        &[
            "const cell = table ? cellAtPoint(table, clientX, clientY) : null;",
            "startCellTyping(id, cell[0], cell[1], { x: clientX, y: clientY });",
        ],
    );
    let down = body("function hitDown(e, id) {");
    has_all(
        down,
        &[
            "if (cellTyping && cellTyping.id === id && !e.shiftKey && !e.ctrlKey && !e.metaKey) {",
            "cellPress(e);",
        ],
    );
    let enter = body("function keyEnterOnShape(s) {");
    assert!(
        enter.contains(r#"else if (s && tableOf(s.id)) startCellTyping(s.id, 0, 0, "all");"#),
        "{enter}"
    );
    let point = body("function cellAtPoint(s, clientX, clientY) {");
    assert!(point.contains("return seenCell(s.table,"), "{point}");
    // The engine's answer carries the cells; the page keeps them per shape.
    let load = body("async function loadShapes() {");
    has_all(
        load,
        &[
            "const tables = answer.tables || {};",
            "s.table = tables[s.id] || null;",
        ],
    );
}

/// **Lines are dragged, "+" adds.** Every line of the grid has a strip to
/// drag, never thicker than a third of the cells beside it (so a table
/// shown small can still be clicked into). A line between two columns
/// takes from one what it gives the other; the last column's edge and
/// every row's change only themselves. A table with merged cells has no
/// "+" buttons.
#[test]
fn lines_are_dragged_and_plus_adds() {
    let edges = body("function tableEdges(s, g, w, h) {");
    has_all(
        edges,
        &[
            r#"return Math.max(3, Math.min(9, px / 3)).toFixed(1) + "px";"#,
            r#"el.style.setProperty("--t", room);"#,
            r#"el.addEventListener("pointerdown", (e) => tableEdgeDown(e, s.id, axis, index));"#,
        ],
    );
    assert!(
        PAGE.contains("width: var(--t, 9px)"),
        "the strip's thickness"
    );
    let up = body("async function tableEdgeUp(e) {");
    has_all(
        up,
        &[
            "{ set_table_row_height: { target: d.id, row: d.index, h_emu: heights[d.index] + d.by } }",
            "{ set_table_column_width: { target: d.id, col: d.index, w_emu: t.cols[d.index] + d.by } }",
            "{ set_table_column_width: { target: d.id, col: d.index + 1, w_emu: t.cols[d.index + 1] - d.by } }",
        ],
    );
    let down = body("function tableEdgeDown(e, id, axis, index) {");
    has_all(
        down,
        &[
            "lo = TABLE_COL_MIN_EMU - t.cols[index];",
            "rowNeed(t, index, (k) => t.cells[index][k].text)",
            "el.setPointerCapture(e.pointerId);",
        ],
    );
    let adds = body("function tableAddButtons(s) {");
    has_all(
        adds,
        &[
            "if (s.table.merged) return [];",
            r#"b.append(icon("plus"));"#,
            r#"return [make("col", "Add a column"), make("row", "Add a row")];"#,
        ],
    );
    let add = body("async function tableAdd(kind, at, opts) {");
    has_all(
        add,
        &[
            "{ insert_table_row: { target: id, at, like } }",
            "{ insert_table_column: { target: id, at, like, keep_width: right + t.cols[like] > slideCx } }",
            "if (row && like === 0 && at === 1 && count > 1) like = 1;",
        ],
    );
    // Esc lets go of a held line before anything else of the editor's.
    assert!(PAGE.contains("keyDragCancel, keyTableDrag, keyPresent"));
}

/// **The Table button.** One dropdown for the family: rows and columns put
/// in beside the cell being typed in, and taken out; with the table only
/// selected, at its end. Every choice has an icon. A table with merged
/// cells says why it offers none.
#[test]
fn the_table_menu_has_rows_and_columns() {
    let menu = body("function openTableMenu() {");
    for (label, ic) in [
        ("Insert row above", "rowAbove"),
        ("Insert row below", "rowBelow"),
        ("Delete this row", "rowDel"),
        ("Insert column on the left", "colLeft"),
        ("Insert column on the right", "colRight"),
        ("Delete this column", "colDel"),
        ("Add a row at the bottom", "rowBelow"),
        ("Delete the bottom row", "rowDel"),
        ("Add a column on the right", "colRight"),
        ("Delete the right-hand column", "colDel"),
    ] {
        let item = format!(r#"{{ label: "{label}", ic: "{ic}", run:"#);
        assert!(menu.contains(&item), "{item}\n{menu}");
    }
    assert!(menu.contains("This table has merged cells."), "{menu}");
    for name in [
        "plus", "rowAbove", "rowBelow", "rowDel", "colLeft", "colRight", "colDel",
    ] {
        let drawn = format!(r#"<svg class="i" data-i="{name}" "#);
        assert_eq!(PAGE.matches(&drawn).count(), 1, "{name} is drawn once");
    }
    let remove = body("async function tableRemove(kind, index) {");
    has_all(
        remove,
        &[
            "{ delete_table_row: { target: id, row: index } }",
            "{ delete_table_column: { target: id, col: index } }",
            "if (count < 2) {",
        ],
    );
    has_all(
        PAGE,
        &[
            r#"<button id="fbTable" class="fb" type="button" aria-haspopup="menu""#,
            r#"'#fbTable': "table""#,
            r#"$("fbTable").addEventListener("click", openTableMenu);"#,
        ],
    );
}

/// **A change to the rows or columns while a cell is typed in** first
/// sends what the cell holds, so nothing typed is lost; the field cannot
/// be typed in while the change is on its way, and ends up on the cell it
/// was on (or the one the change says to go to).
#[test]
fn a_structure_edit_sends_the_typed_text_first() {
    let edit = body("async function tableEdit(id, build, label, opts) {");
    let settle = edit.find("settleCell(c);").expect("the cell is sent");
    let wait = edit.find("await c.lane;").expect("and waited for");
    let post = edit
        .find("await postEdit({ ops }, label);")
        .expect("then the edit");
    assert!(settle < wait && wait < post, "{edit}");
    has_all(
        edit,
        &[
            "if (tableBusy) return null;",
            "box.readOnly = true;",
            "box.readOnly = false;",
            "c.sent.clear();",
        ],
    );
}

/// **Everything that ends typing ends cell typing too.** `stopTyping` and
/// `dropTyping` hand over to the table's own, and no guard in the page
/// asks only about a shape's text before it stops the typing.
#[test]
fn whatever_ends_typing_ends_cell_typing() {
    let stop = body("async function stopTyping() {");
    let hands_over = stop
        .find("if (cellTyping) return stopCellTyping();")
        .expect("stopTyping hands over");
    assert!(
        hands_over < stop.find("const t = typing;").expect("its own work"),
        "{stop}"
    );
    let drop = body("function dropTyping() {");
    let drops = drop.find("dropCellTyping();").expect("dropTyping too");
    assert!(
        drops < drop.find("if (!typing) return;").expect("its own work"),
        "{drop}"
    );
    for alone in [
        "if (typing) stopTyping();",
        "if (typing) await stopTyping();",
    ] {
        assert!(!PAGE.contains(alone), "{alone}");
    }
    // The session ends with the engine's picture in, then the covers go.
    let end = body("async function stopCellTyping() {");
    let redraw = end.find("await redrawCells(c);").expect("the redraw");
    let covers = end
        .find(r#"$("cellCovers").replaceChildren();"#)
        .expect("the covers");
    assert!(redraw < covers, "{end}");
}

/// **The bar while cells are typed in** is Undo, Redo and Table: the
/// groups for shapes and shape text are put away, and the Table group
/// shows for one selected table as well.
#[test]
fn the_bar_follows_the_table() {
    let sync = body("function syncBar() {");
    has_all(
        sync,
        &[
            "const cellMode = !!cellTyping;",
            r#"$("fmtBar").classList.toggle("cellMode", cellMode);"#,
            r#"$("fgText").hidden = !hasText || cellMode;"#,
            r#"$("fgTable").hidden = !(cellMode || (picked.size === 1 && !textMode && !!selectedId && !!tableOf(selectedId)));"#,
        ],
    );
    let saying = body("function selectedSaying(s) {");
    assert!(
        saying.contains("selected — click a cell to type in it"),
        "{saying}"
    );
}

/// **A prompt keeps quiet under what covers its box.** The prompts of
/// empty boxes are chrome over the engine's picture, so they cannot be
/// drawn under a table or a picture put over the box; they are not drawn
/// at all while something is.
#[test]
fn a_prompt_is_not_written_across_what_covers_its_box() {
    let paint = body("function paintPrompts() {");
    assert!(
        paint.contains("const kind = asks && !promptCovered(s) ? asks : null;"),
        "{paint}"
    );
    let covered = body("function promptCovered(s) {");
    has_all(
        covered,
        &[
            "for (let i = slideShapes.indexOf(s) + 1; i < slideShapes.length; i++) {",
            "if (over.depth !== 0 || promptKind(over) || (over.info && over.info.hidden)) continue;",
        ],
    );
}
