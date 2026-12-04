// --- A table's rows and columns ---------------------------------------------------
//
// One selected table -- and a table being typed in -- wears its own chrome
// over the engine's picture: a strip along every line of its grid, to drag
// that line and so make a column wider or a row taller; and a "+" on its
// right and bottom edges, to add a column or a row. The Table button in the
// bar has the rest: rows and columns put in beside the cell being typed in,
// and taken out. Like the selection's handles this is chrome, never
// picture: the table itself changes when the engine has applied the edit
// and drawn the slide again.
// ---------------------------------------------------------------------------

/// The narrowest a column may be dragged (EMU): a fifth of an inch.
const TABLE_COL_MIN_EMU = 182880;
/// How tall each row of a new table is (EMU): room for one line of its
/// 14-point text, with the margins round it.
const TABLE_ROW_EMU = 320040;
let tableEl = null;
/// A line of the table held by the pointer: which line of which table,
/// how far it may go either way, and how far it has gone.
let tableDrag = null;
/// A change to the rows or columns is on its way to the engine.
let tableBusy = false;

function tableLayer() {
  if (tableEl) return tableEl;
  tableEl = textNode("div", "tblChrome", "");
  tableEl.hidden = true;
  tableEl.addEventListener("click", (e) => e.stopPropagation());
  return tableEl;
}

/// Draw the chrome of the one selected table, where the table now is.
function paintTable() {
  const el = tableLayer();
  // A session whose table is no longer on the slide has nothing to type in.
  if (cellTyping && cellTyping.slide === current && shapesAsked && !tableOf(cellTyping.id)) dropCellTyping();
  const s = picked.size === 1 && selectedId && !cropping && !typing ? tableOf(selectedId) : null;
  const held = !!drag && !!drag.moved && !drag.toggle;
  if (tableDrag && (!s || s.id !== tableDrag.id)) cancelTableDrag();
  if (!s || held) {
    el.hidden = true;
    return;
  }
  // While its cells are typed in, a press on the table is a press on a cell.
  const hit = $("overlay").querySelector(`.hit[data-id="${s.id}"]`);
  if (hit) hit.classList.toggle("cells", !!cellTyping && cellTyping.id === s.id);
  const g = tableLines(s);
  const w = g.x[g.x.length - 1] - g.x[0], h = g.y[g.y.length - 1] - g.y[0];
  el.hidden = !(w > 0 && h > 0);
  if (el.hidden) return;
  placeBox(el, { off: { x: g.x[0], y: g.y[0] }, ext: { cx: w, cy: h }, deg: 0 }, false, false);
  // A line being dragged keeps the strip it was taken hold of by.
  if (!tableDrag) el.replaceChildren(...tableEdges(s, g, w, h), ...tableAddButtons(s));
  layoutCell();
}

/// A strip along the right edge of every column and the bottom edge of
/// every row of table `s`: what is dragged to resize them.
function tableEdges(s, g, w, h) {
  const out = [];
  const r = $("overlay").getBoundingClientRect();
  // A strip is easy to take hold of, but never so thick that the cells
  // beside it cannot be pressed: a third of the smaller of the two.
  const thick = (a, b, c, across) => {
    const least = Math.min(b - a, c === undefined ? Infinity : c - b);
    const px = least / (across ? slideCx : slideCy) * (across ? r.width : r.height);
    return Math.max(3, Math.min(9, px / 3)).toFixed(1) + "px";
  };
  const strip = (axis, index, at, room) => {
    const el = textNode("div", "tblEdge " + (axis === "col" ? "v" : "h"), "");
    el.style[axis === "col" ? "left" : "top"] = (100 * at) + "%";
    el.style.setProperty("--t", room);
    el.title = axis === "col" ? "Drag to make the column wider or narrower" : "Drag to make the row taller or shorter";
    el.addEventListener("pointerdown", (e) => tableEdgeDown(e, s.id, axis, index));
    el.addEventListener("pointermove", tableEdgeMove);
    el.addEventListener("pointerup", tableEdgeUp);
    el.addEventListener("pointercancel", cancelTableDrag);
    out.push(el);
  };
  for (let c = 1; c < g.x.length; c++) {
    strip("col", c - 1, (g.x[c] - g.x[0]) / w, thick(g.x[c - 1], g.x[c], g.x[c + 1], true));
  }
  for (let k = 1; k < g.y.length; k++) {
    strip("row", k - 1, (g.y[k] - g.y[0]) / h, thick(g.y[k - 1], g.y[k], g.y[k + 1], false));
  }
  return out;
}

/// The two "+" buttons of table `s`: a column at its right edge, a row at
/// its bottom. A table with merged cells has neither: its rows and
/// columns cannot be added to.
function tableAddButtons(s) {
  if (s.table.merged) return [];
  const make = (kind, title) => {
    const b = textNode("button", "tblAdd " + kind, "");
    b.type = "button";
    b.title = title;
    b.setAttribute("aria-label", title);
    b.append(icon("plus"));
    // The press neither starts anything on the slide under it nor takes
    // the keyboard away from a cell being typed in.
    b.addEventListener("pointerdown", (e) => e.stopPropagation());
    b.addEventListener("mousedown", (e) => e.preventDefault());
    b.addEventListener("click", () => {
      const now = tableOf(s.id);
      if (now) tableAdd(kind, kind === "row" ? now.table.rows.length : now.table.cols.length);
    });
    return b;
  };
  return [make("col", "Add a column"), make("row", "Add a row")];
}

/// Take hold of a line of table `id`: the right edge of column `index`
/// ("col"), or the bottom edge of row `index` ("row").
function tableEdgeDown(e, id, axis, index) {
  const s = tableOf(id);
  if (e.button !== 0 || tableDrag || tableBusy || !s) return;
  e.preventDefault();
  e.stopPropagation();
  closePops();
  const rect = $("overlay").getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return;
  const t = s.table;
  // How far the line may go each way. A line between two columns takes
  // from one what it gives the other, so the table stays as wide as it
  // is; the table's own right edge, and every row's, has only itself.
  let lo, hi;
  if (axis === "col") {
    lo = TABLE_COL_MIN_EMU - t.cols[index];
    hi = index < t.cols.length - 1 ? t.cols[index + 1] - TABLE_COL_MIN_EMU : TABLE_MAX_EMU - t.cols[index];
  } else {
    // Never shorter than its text: PowerPoint would only make it taller again.
    lo = Math.max(TABLE_MIN_EMU, rowNeed(t, index, (k) => t.cells[index][k].text)) - t.rows[index];
    hi = TABLE_MAX_EMU - t.rows[index];
  }
  const el = e.currentTarget;
  tableDrag = {
    id, axis, index, el, pointer: e.pointerId, by: 0,
    start: axis === "col" ? e.clientX : e.clientY,
    scale: axis === "col" ? slideCx / rect.width : slideCy / rect.height,
    lo: Math.min(lo, 0), hi: Math.max(hi, 0),
  };
  el.setPointerCapture(e.pointerId);
  el.classList.add("held");
}

/// The held line goes with the pointer, as far as it may.
function tableEdgeMove(e) {
  const d = tableDrag;
  if (!d || e.pointerId !== d.pointer) return;
  const by = ((d.axis === "col" ? e.clientX : e.clientY) - d.start) * d.scale;
  d.by = Math.round(Math.max(d.lo, Math.min(d.hi, by)));
  const px = (d.by / d.scale).toFixed(2);
  d.el.style.transform = d.axis === "col" ? `translateX(${px}px)` : `translateY(${px}px)`;
}

/// Esc, or the pointer taken away: the line goes back where it was.
function cancelTableDrag() {
  const d = tableDrag;
  if (!d) return;
  tableDrag = null;
  d.el.classList.remove("held");
  d.el.style.transform = "";
  if (d.el.hasPointerCapture && d.el.hasPointerCapture(d.pointer)) d.el.releasePointerCapture(d.pointer);
}

/// Let go of the line: the column or row is as wide or tall as that.
async function tableEdgeUp(e) {
  const d = tableDrag;
  if (!d || e.pointerId !== d.pointer) return;
  tableDrag = null;
  d.el.classList.remove("held");
  const col = d.axis === "col";
  const done = d.by !== 0 && await tableEdit(d.id, (t, heights) => {
    if (!col) return [{ set_table_row_height: { target: d.id, row: d.index, h_emu: heights[d.index] + d.by } }];
    const ops = [{ set_table_column_width: { target: d.id, col: d.index, w_emu: t.cols[d.index] + d.by } }];
    if (d.index < t.cols.length - 1) {
      ops.push({ set_table_column_width: { target: d.id, col: d.index + 1, w_emu: t.cols[d.index + 1] - d.by } });
    }
    return ops;
  }, col ? "set_table_column_width" : "set_table_row_height");
  // Not applied: the line is drawn back where the table has it.
  if (!done) paintOverlay();
}

/// Esc while a line of a table is held.
function keyTableDrag(e) {
  if (!(e.key === "Escape" && tableDrag)) return false;
  cancelTableDrag();
  e.preventDefault();
  return true;
}

/// Make one change to the rows or columns of table `id`. `build(table,
/// heights)` answers the ops, worked out against the table as it then is
/// (`heights`: each row's height, counting what a cell being typed in has
/// just made of it). While its cells are being typed in, what the cell
/// holds is sent first, and the field ends up where `opts` says: `move`,
/// the place the same cell has in the changed table, or `enter`, another
/// cell to go to.
async function tableEdit(id, build, label, opts) {
  if (tableBusy) return null;
  const c = cellTyping && cellTyping.id === id ? cellTyping : null;
  const box = $("cellBox");
  tableBusy = true;
  try {
    if (c) {
      box.readOnly = true;
      settleCell(c);
      await c.lane;
    }
    const s = tableOf(id);
    if (!s || (c && cellTyping !== c)) return null;
    const ops = build(s.table, s.table.rows.map((h, r) => (c ? rowHeight(c, s, r) : h)));
    if (!ops.length) return null;
    const was = c ? [c.row, c.col] : null;
    // The field is where its cell will be before the new picture is in.
    const to = (opts && (opts.move || opts.enter)) || null;
    if (c && to) [c.row, c.col] = [to[0], to[1]];
    const done = await postEdit({ ops }, label);
    if (!c || cellTyping !== c) return done;
    if (!done) {
      [c.row, c.col] = was;
      layoutCell();
      return null;
    }
    // The picture shows everything sent so far, and rows and columns may
    // have other numbers now: the session's notes of them are done with.
    c.sent.clear();
    c.rows.clear();
    c.base.clear();
    c.stale = false;
    if (opts && opts.enter) enterCell(c, opts.enter[0], opts.enter[1], opts.enter[2]);
    else paintCellCovers(c);
    return done;
  } finally {
    tableBusy = false;
    if (c) {
      box.readOnly = false;
      if (cellTyping === c) box.focus();
    }
  }
}

/// The table the bar and the "+" buttons act on: the one being typed in,
/// or the one selected.
function tableInHand() {
  return tableOf(cellTyping ? cellTyping.id : selectedId);
}

/// Add a row or a column (`kind`) to the table in hand, before the one
/// numbered `at` -- or, with `at` how many there are, after the last. It
/// takes the look of row or column `opts.like`: by default the one before
/// it, and under a heading row the row below that instead, so a table
/// with one heading keeps one.
async function tableAdd(kind, at, opts) {
  const s = tableInHand();
  if (!s) return;
  const id = s.id;
  const row = kind === "row";
  const done = await tableEdit(id, (t) => {
    const count = row ? t.rows.length : t.cols.length;
    let like = opts && opts.like !== undefined ? opts.like : at - 1;
    if (row && like === 0 && at === 1 && count > 1) like = 1;
    like = Math.max(0, Math.min(like, count - 1));
    if (row) return [{ insert_table_row: { target: id, at, like } }];
    // A column that would take the table past the slide's right-hand edge
    // is made room for inside the table instead.
    const right = s.info.xfrm.off.x + t.cols.reduce((sum, w) => sum + w, 0);
    return [{ insert_table_column: { target: id, at, like, keep_width: right + t.cols[like] > slideCx } }];
  }, row ? "insert_table_row" : "insert_table_column", opts);
  if (done) setStatus(row ? "Row added" : "Column added");
}

/// Take row or column `index` out of the table in hand; the typing goes
/// on in the one that takes its place.
async function tableRemove(kind, index) {
  const s = tableInHand();
  if (!s) return;
  const id = s.id, c = cellTyping;
  const row = kind === "row";
  const count = row ? s.table.rows.length : s.table.cols.length;
  if (count < 2) { setStatus(`A table keeps at least one ${row ? "row" : "column"}`); return; }
  const at = Math.min(index, count - 2);
  const enter = c ? (row ? [at, c.col, "all"] : [c.row, at, "all"]) : null;
  const done = await tableEdit(id, () => [row
    ? { delete_table_row: { target: id, row: index } }
    : { delete_table_column: { target: id, col: index } }],
  row ? "delete_table_row" : "delete_table_column", enter ? { enter } : null);
  if (done) setStatus(`${row ? "Row" : "Column"} deleted — Ctrl+Z brings it back`);
}

/// The Table dropdown: rows and columns put in beside the cell being
/// typed in and taken out -- or, with the table only selected, at its end.
function openTableMenu() {
  const s = tableInHand();
  if (!s) return;
  const t = s.table, rows = t.rows.length, cols = t.cols.length;
  if (t.merged) {
    openMenu($("fbTable"), [{
      note: "This table has merged cells. Its cells can be typed in and its lines dragged, but rows and columns cannot be added or removed here.",
      kind: "",
    }]);
    return;
  }
  const c = cellTyping;
  const r = c ? c.row : rows - 1, col = c ? c.col : cols - 1;
  const items = c ? [
    { heading: "Rows" },
    { label: "Insert row above", ic: "rowAbove", run: () => tableAdd("row", r, { like: r, move: [r + 1, col] }) },
    { label: "Insert row below", ic: "rowBelow", run: () => tableAdd("row", r + 1, { like: r }) },
    rows > 1 && { label: "Delete this row", ic: "rowDel", run: () => tableRemove("row", r) },
    { heading: "Columns" },
    { label: "Insert column on the left", ic: "colLeft", run: () => tableAdd("col", col, { like: col, move: [r, col + 1] }) },
    { label: "Insert column on the right", ic: "colRight", run: () => tableAdd("col", col + 1, { like: col }) },
    cols > 1 && { label: "Delete this column", ic: "colDel", run: () => tableRemove("col", col) },
  ] : [
    { heading: "Rows" },
    { label: "Add a row at the bottom", ic: "rowBelow", run: () => tableAdd("row", rows) },
    rows > 1 && { label: "Delete the bottom row", ic: "rowDel", run: () => tableRemove("row", rows - 1) },
    { heading: "Columns" },
    { label: "Add a column on the right", ic: "colRight", run: () => tableAdd("col", cols) },
    cols > 1 && { label: "Delete the right-hand column", ic: "colDel", run: () => tableRemove("col", cols - 1) },
  ];
  openMenu($("fbTable"), items.filter(Boolean));
}

/// A table of `rows` by `cols` empty cells in the middle of the slide:
/// one op, and its first cell is ready to be typed in.
async function insertTable(rows, cols) {
  if (typing || cellTyping || typingStop) await stopTyping();
  const cx = Math.round(slideCx * 0.78), cy = rows * TABLE_ROW_EMU;
  const off = { x: Math.round((slideCx - cx) / 2), y: Math.round(Math.max(slideCy * 0.06, (slideCy - cy) / 2)) };
  const added = await postEdit(
    { ops: [{ add_table: { slide: current, rows, cols, off_emu: off, ext_emu: { cx, cy } } }] }, "add_table");
  const id = added && (added.applied || []).map((a) => a.created).find(Boolean);
  if (!id) return;
  await startCellTyping(id, 0, 0, "all");
  if (cellTyping && cellTyping.id === id) setStatus("Table added — type in a cell; Tab goes on to the next one");
}
