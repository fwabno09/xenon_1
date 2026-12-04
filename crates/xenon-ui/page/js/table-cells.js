// --- Typing in a table ---------------------------------------------------------
//
// A table is typed in one cell at a time. The cell's field is laid over
// the cell and shows its text where the engine's picture has it -- same
// size, same colour, same place -- so nothing shifts when the typing
// starts or ends. What is typed goes to the engine when the typing pauses
// and when the cell is left (`set_table_cell_text`), quietly: the field is
// covering that text. A cell that has been left shows what was typed in it
// on a cover of the same look, until the engine's picture of it is in.
//
// One session (`cellTyping`) lasts for as long as the typing stays in the
// table. Everything it asks of the engine takes its turn on the session's
// lane, so each edit is worked out against what the one before it left.
// ---------------------------------------------------------------------------

/// How far under the top of a line the engine stands a cell's letters, in
/// sizes of the text: the bundled face's own ascent (1950 of 2048 units).
const CELL_ASCENT = 1950 / 2048;
/// The margins the engine gives a cell's text, in points: at the sides,
/// and above and below.
const CELL_PAD_X = 7.2, CELL_PAD_Y = 3.6;
/// The least and the most a row or a column may measure (EMU): the
/// engine's own limits for one.
const TABLE_MIN_EMU = 91440, TABLE_MAX_EMU = 51206400;
/// What the status line says for as long as a table is being typed in.
const CELL_SAYING = "Typing in the table — Tab goes to the next cell; press Esc, or click away, when you are done";
/// A new session is being opened: a second request waits its turn out.
let cellOpening = false;
/// Where the browser's own face stands its letters in a line as tall as
/// the text, measured once (`cellBaseline`).
let cellFontBase = null;

/// The table `id` as the page keeps it, when it is one whose cells can be
/// typed in: a table on the slide itself, whose place the engine reports.
function tableOf(id) {
  const s = slideShapes.find((x) => x.id === id);
  const x = s && s.info && s.info.xfrm;
  return s && s.depth === 0 && s.table && x && x.off ? s : null;
}

/// Where the lines of table `s` are on the slide, in EMU: `x[c]` is the
/// left of column `c` and `y[r]` the top of row `r`, each with one more
/// entry for the far edge. The engine draws the grid from the frame's
/// top-left corner by the widths and heights the file states; so does this.
function tableLines(s) {
  const x = [s.info.xfrm.off.x], y = [s.info.xfrm.off.y];
  for (const w of s.table.cols) x.push(x[x.length - 1] + w);
  for (const h of s.table.rows) y.push(y[y.length - 1] + h);
  return { x, y };
}

/// How much of the grid the cell at (r, c) takes up: `[columns, rows]`.
function cellSpan(t, r, c) {
  const span = t.cells[r] && t.cells[r][c] ? t.cells[r][c].span : null;
  return span ? [Math.max(1, span[0]), Math.max(1, span[1])] : [1, 1];
}

/// The cell that is SEEN at (r, c): itself, or for one that lies under a
/// merged cell, the cell that covers it -- which is the one typed in.
function seenCell(t, r, c) {
  const cell = t.cells[r] && t.cells[r][c];
  if (!cell || !cell.covered) return [r, c];
  for (let r0 = r; r0 >= 0; r0--) {
    for (let c0 = c; c0 >= 0; c0--) {
      const over = t.cells[r0] && t.cells[r0][c0];
      if (!over || over.covered || !over.span) continue;
      if (r0 + over.span[1] > r && c0 + over.span[0] > c) return [r0, c0];
    }
  }
  return [r, c];
}

/// The box of the cell at (r, c) on the slide, in EMU: all of what a
/// merged cell covers.
function cellRect(s, r, c) {
  const g = tableLines(s);
  const [w, h] = cellSpan(s.table, r, c);
  const c1 = Math.min(c + w, s.table.cols.length), r1 = Math.min(r + h, s.table.rows.length);
  return { x: g.x[c], y: g.y[r], cx: g.x[c1] - g.x[c], cy: g.y[r1] - g.y[r] };
}

/// The cell of table `s` under a point on screen, as `[row, col]`: the
/// nearest one for a point just off the table's edge.
function cellAtPoint(s, clientX, clientY) {
  const r = $("overlay").getBoundingClientRect();
  if (r.width <= 0 || r.height <= 0) return null;
  const px = (clientX - r.left) / r.width * slideCx, py = (clientY - r.top) / r.height * slideCy;
  const g = tableLines(s);
  const among = (lines, v) => {
    let i = 0;
    while (i < lines.length - 2 && v >= lines[i + 1]) i++;
    return i;
  };
  return seenCell(s.table, among(g.y, py), among(g.x, px));
}

/// The least height row `r` can have for its text, in EMU, by PowerPoint's
/// own rule: 1.2 lines of the text's size for each line, and the cell's
/// margins above and below -- for the tallest of its cells. `textOf(c)` is
/// what the cell in column `c` holds.
function rowNeed(t, r, textOf) {
  let need = 0;
  (t.cells[r] || []).forEach((cell, c) => {
    // A cell that runs down into other rows has their room as well.
    if (cell.covered || (cell.span && cell.span[1] > 1)) return;
    const lines = String(textOf(c)).split("\n").length;
    need = Math.max(need, lines * 1.2 * cell.sz_centipt / 100 + 2 * CELL_PAD_Y);
  });
  return Math.round(need * 12700);
}

const cellKey = (r, c) => r + "," + c;

/// What the engine holds in the cell at (r, col), as far as session `c`
/// knows: what it last sent there, or else what the engine last reported.
function cellText(c, s, r, col) {
  const sent = c.sent.get(cellKey(r, col));
  return sent ? sent.text : s.table.cells[r][col].text;
}

/// How tall row `r` is, likewise.
function rowHeight(c, s, r) {
  const sent = c.rows.get(r);
  return sent ? sent.h : s.table.rows[r];
}

/// Text as a cell can hold it: one line feed between lines, and a space
/// for anything else that is not a letter (a tab from a spreadsheet, say).
function cleanCellText(value) {
  return String(value).replace(/\r\n?/g, "\n").replace(/[\x00-\x09\x0b-\x1f\x7f]/g, " ");
}

/// Take a turn on the session's lane.
function cellJob(c, fn) {
  const run = c.lane.then(fn);
  c.lane = run.then(() => {}, () => {});
  return run;
}

/// Send what the cell at (r, col) now holds, in the session's turn: its
/// text, and with it the row's height when the text needs more room than
/// the row has (or no longer needs room this session gave it). Nothing is
/// sent for a cell whose text is what the engine already holds.
function sendCell(c, r, col, value, group) {
  const s = tableOf(c.id);
  if (!s || !s.table.cells[r] || !s.table.cells[r][col] || cellText(c, s, r, col) === value) return c.lane;
  const key = cellKey(r, col), seq = ++c.seq;
  const ops = [{ set_table_cell_text: { target: c.id, row: r, col, text: value } }];
  const was = { text: c.sent.get(key), row: c.rows.get(r) };
  c.sent.set(key, { text: value, seq });
  const now = rowHeight(c, s, r);
  if (!c.base.has(r)) c.base.set(r, now);
  const need = rowNeed(s.table, r, (k) => (k === col ? value : cellText(c, s, r, k)));
  const want = Math.min(TABLE_MAX_EMU, Math.max(c.base.get(r), need, TABLE_MIN_EMU));
  if (want !== now) {
    ops.push({ set_table_row_height: { target: c.id, row: r, h_emu: want } });
    c.rows.set(r, { h: want, seq });
  }
  // A redraw asked for before this can no longer stand for it.
  c.redraw = null;
  const sending = cellJob(c, async () => {
    if (c.dropped) return;
    if (await sendTxn(ops, "set_table_cell_text", group)) { c.stale = true; return; }
    // Refused (the log says why): the engine holds what it held before.
    const put = (map, k, v) => { if (v) map.set(k, v); else map.delete(k); };
    if ((c.sent.get(key) || {}).seq === seq) put(c.sent, key, was.text);
    if ((c.rows.get(r) || {}).seq === seq) put(c.rows, r, was.row);
  });
  // The rows under one that changed height have moved: the picture is
  // drawn again now, not when the typing ends.
  if (want !== now) redrawCells(c);
  return sending;
}

/// Have the engine's picture catch up with what the session has sent, in
/// its turn. The covers of the cells it then shows come off.
function redrawCells(c) {
  if (c.redraw) return c.redraw;
  const upto = c.seq;
  const asked = cellJob(c, async () => {
    if (c.redraw === asked) c.redraw = null;
    if (c.dropped) return;
    // More has been sent since this was asked for: one redraw after that.
    if (c.seq > upto) { redrawCells(c); return; }
    if (c.stale) {
      c.stale = false;
      if (c.slide === current) {
        await refreshAfterEdits();
        // The slide being drawn again said so; the typing is still on.
        if (cellTyping === c) setStatus(CELL_SAYING);
      } else {
        staleThumbs([c.slide]);
        paintStrip();
      }
    }
    forgetSent(c, upto);
  });
  c.redraw = asked;
  return asked;
}

/// The picture now shows everything the session sent up to `upto`: its
/// own notes of that are done with, and so are the covers made from them.
function forgetSent(c, upto) {
  for (const [key, sent] of c.sent) if (sent.seq <= upto) c.sent.delete(key);
  for (const [r, sent] of c.rows) if (sent.seq <= upto) c.rows.delete(r);
  paintCellCovers(c);
}

/// Where the browser stands the letters of the typing face in a line as
/// tall as the text, as a share of the text's size. The engine's picture
/// stands them `CELL_ASCENT` down; the difference is made up in the
/// field's top margin (`dressCell`), whichever face the browser has.
function cellBaseline() {
  if (cellFontBase !== null) return cellFontBase;
  const probe = textNode("div", "cellProbe", "x");
  const mark = textNode("span", "", "");
  probe.append(mark);
  $("cellLayer").append(probe);
  const size = parseFloat(getComputedStyle(probe).fontSize) || 0;
  const down = mark.getBoundingClientRect().top - probe.getBoundingClientRect().top;
  probe.remove();
  // Not laid out (the layer is hidden): asked again when it is.
  if (!(size > 0) || !(down > 0)) return 0.75;
  cellFontBase = down / size;
  return cellFontBase;
}

/// The colour behind the text of `cell`: its own fill, or what the slide
/// shows behind the table. `field`: the box is the one being typed in, so
/// text of the very colour behind it is given a ground it shows up on.
function cellGround(s, cell, ink, field) {
  const behind = cell.fill || colourBehind(s);
  if (!behind) return hexLuma(ink) > 0.6 ? "rgba(22, 20, 30, .92)" : "rgba(255, 255, 255, .94)";
  const n = parseInt(behind, 16);
  let rgb = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  if (field && Math.abs(hexLuma(behind) - hexLuma(ink)) < 0.04) {
    const step = hexLuma(behind) > 0.5 ? -34 : 34;
    rgb = rgb.map((v) => Math.max(0, Math.min(255, v + step)));
  }
  return `rgb(${rgb[0]}, ${rgb[1]}, ${rgb[2]})`;
}

/// Give `el` -- the field, or a cover -- the place and the look the
/// engine's picture gives the text of the cell at (r, col): the cell's
/// box, its text's size and colour, the engine's margins, and the first
/// line standing where the engine stands it. Returns the cell's width and
/// height as shares of the slide.
function dressCell(el, s, r, col, field) {
  const cell = s.table.cells[r][col];
  const b = cellRect(s, r, col);
  const unit = slideCx > 0 ? 100 * 12700 / slideCx : 0.1;
  el.style.left = (100 * b.x / slideCx) + "%";
  el.style.top = (100 * b.y / slideCy) + "%";
  el.style.fontSize = (cell.sz_centipt / 100 * unit).toFixed(4) + "cqw";
  const side = (CELL_PAD_X * unit).toFixed(4) + "cqw", edge = (CELL_PAD_Y * unit).toFixed(4) + "cqw";
  el.style.padding = `calc(${edge} + ${(CELL_ASCENT - cellBaseline()).toFixed(4)}em) ${side} ${edge}`;
  const ink = cell.color || "000000";
  el.style.color = "#" + ink;
  el.style.caretColor = "#" + ink;
  el.style.background = cellGround(s, cell, ink, field);
  return { w: (100 * b.cx / slideCx) + "%", h: (100 * b.cy / slideCy) + "%" };
}

/// Make the field as large as its cell, or as its text where that is
/// larger: the engine's picture does not break a line that is too long for
/// its cell, and neither does the field.
function sizeCellBox() {
  const box = $("cellBox");
  box.style.width = box.dataset.w || "";
  box.style.height = box.dataset.h || "";
  if (box.scrollWidth > box.clientWidth + 1) box.style.width = (box.scrollWidth + 1) + "px";
  if (box.scrollHeight > box.clientHeight + 1) box.style.height = (box.scrollHeight + 1) + "px";
  box.scrollLeft = 0;
  box.scrollTop = 0;
}

/// Put the field over the cell being typed in, as the table now is.
function layoutCell() {
  const c = cellTyping;
  const s = c ? tableOf(c.id) : null;
  if (!s || c.row < 0) return;
  // The table has fewer rows or columns than it had: the nearest cell.
  c.row = Math.min(c.row, s.table.rows.length - 1);
  c.col = Math.min(c.col, s.table.cols.length - 1);
  if (!s.table.cells[c.row] || !s.table.cells[c.row][c.col]) return;
  const box = $("cellBox");
  const size = dressCell(box, s, c.row, c.col, true);
  box.dataset.w = size.w;
  box.dataset.h = size.h;
  sizeCellBox();
}

/// A cover over every cell whose text session `c` has sent and the
/// engine's picture does not show yet -- but not over the one being typed
/// in, which the field covers.
function paintCellCovers(c) {
  const s = c ? tableOf(c.id) : null;
  const kids = [];
  for (const [key, sent] of s ? c.sent : []) {
    const [r, col] = key.split(",").map(Number);
    if ((r === c.row && col === c.col) || !s.table.cells[r] || !s.table.cells[r][col]) continue;
    const el = textNode("div", "cellCover", sent.text);
    const size = dressCell(el, s, r, col, false);
    el.style.width = size.w;
    el.style.height = size.h;
    kids.push(el);
  }
  $("cellCovers").replaceChildren(...kids);
}

/// Where the caret goes in a cell just entered: at a point on screen (a
/// click), over all of its text ("all", as Tab does it), or at its start
/// or -- the default -- its end.
function placeCellCaret(box, how) {
  const end = box.value.length;
  if (how === "all") { box.setSelectionRange(0, end); return; }
  let at = how === "start" ? 0 : end;
  if (how && typeof how === "object" && document.caretPositionFromPoint) {
    const hit = document.caretPositionFromPoint(how.x, how.y);
    if (hit && hit.offsetNode === box) at = hit.offset;
  }
  box.setSelectionRange(at, at);
}

/// Put the field on the cell at (row, col) of the session's table. Each
/// visit to a cell is one step back for Undo.
function enterCell(c, row, col, how) {
  const s = tableOf(c.id);
  if (!s) return;
  [c.row, c.col] = seenCell(s.table, Math.min(row, s.table.rows.length - 1), Math.min(col, s.table.cols.length - 1));
  c.group = newGroup("cell");
  const box = $("cellBox");
  box.value = cellText(c, s, c.row, c.col);
  layoutCell();
  paintCellCovers(c);
  box.focus();
  placeCellCaret(box, how);
}

/// Send what the cell being typed in holds, if the engine does not have it.
function settleCell(c) {
  clearTimeout(c.timer);
  c.timer = null;
  if (c.row < 0) return c.lane;
  return sendCell(c, c.row, c.col, cleanCellText($("cellBox").value), c.group);
}

/// Go on to another cell of the table: what this one holds is sent, and
/// the field is on the other at once -- the cell left behind wears a cover
/// until the engine's picture shows what was typed in it.
function moveToCell(row, col, how) {
  const c = cellTyping;
  const s = c ? tableOf(c.id) : null;
  if (!s) return;
  const [r, k] = seenCell(s.table, row, col);
  if (r === c.row && k === c.col) {
    $("cellBox").focus();
    if (how) placeCellCaret($("cellBox"), how);
    return;
  }
  settleCell(c);
  enterCell(c, r, k, how);
  if (c.sent.size) redrawCells(c);
}

/// A press on the table being typed in: the cell under it is the one to
/// type in now, the caret where the press was.
function cellPress(e) {
  const c = cellTyping;
  const s = c ? tableOf(c.id) : null;
  const at = s ? cellAtPoint(s, e.clientX, e.clientY) : null;
  if (!at) return;
  if (at[0] !== c.row || at[1] !== c.col) moveToCell(at[0], at[1], { x: e.clientX, y: e.clientY });
  // The press itself would take the keyboard away from the field.
  setTimeout(() => { if (cellTyping === c) $("cellBox").focus(); }, 0);
}

/// Start typing in the cell at (row, col) of table `id`, or go to that
/// cell when the table is already being typed in.
async function startCellTyping(id, row, col, how) {
  if (cellTyping && cellTyping.id === id) { moveToCell(row, col, how); return; }
  if (cellOpening) return;
  cellOpening = true;
  try {
    if (typingStop) await typingStop;
    if (typing || cellTyping) await stopTyping();
    if (selectedId !== id || picked.size !== 1) {
      picked.clear();
      await selectShape(id, true);
    }
    if (!tableOf(id) || selectedId !== id || typing || cellTyping) return;
    cellTyping = {
      id, slide: current, row: -1, col: -1, group: null, timer: null, composing: false,
      lane: Promise.resolve(), seq: 0, redraw: null, stale: false, dropped: false,
      // What was sent and is not in the picture yet: each cell's text, and
      // each row's height; and the height each row had before this session
      // made it taller for its text.
      sent: new Map(), rows: new Map(), base: new Map(),
    };
    $("cellBox").hidden = false;
    $("cellBox").readOnly = false;
    $("cellLayer").hidden = false;
    enterCell(cellTyping, row, col, how);
    syncBar();
    paintOverlay();
    setStatus(CELL_SAYING);
  } finally {
    cellOpening = false;
  }
}

/// Leave the table's field without sending anything: the table it
/// belonged to is going away, or the deck is.
function dropCellTyping() {
  const c = cellTyping;
  if (!c) return;
  clearTimeout(c.timer);
  c.dropped = true;
  cellTyping = null;
  $("cellLayer").hidden = true;
  $("cellCovers").replaceChildren();
}

/// Finish typing in the table: send what is still unsent, have the engine
/// draw the slide as it now is, and only then take the covers away -- so
/// no cell is seen to blink back to what it held before.
async function stopCellTyping() {
  const c = cellTyping;
  if (!c) return typingStop;
  settleCell(c);
  cellTyping = null;
  // The last cell wears a cover like the others until the picture has it.
  c.row = -1;
  c.col = -1;
  $("cellBox").hidden = true;
  paintCellCovers(c);
  syncBar();
  paintOverlay();
  typingStop = (async () => {
    await redrawCells(c);
    await c.lane;
    c.sent.clear();
    if (!cellTyping) {
      $("cellCovers").replaceChildren();
      $("cellLayer").hidden = true;
    }
    syncBar();
    // Nothing was typed, so nothing has said the typing is over.
    const left = slideShapes.find((x) => x.id === c.id);
    if (!typing && !cellTyping && left && selectedId === c.id && $("status").textContent.startsWith("Typing ")) {
      setStatus(selectedSaying(left));
    }
  })();
  try {
    await typingStop;
  } finally {
    typingStop = null;
  }
}

/// Tab: the next cell, reading across and then down (`way` 1), or the one
/// before (-1). Past the last cell it adds a row and goes on into it.
function cellTab(c, way) {
  const s = tableOf(c.id);
  if (!s) return;
  const t = s.table, cols = t.cols.length, rows = t.rows.length;
  for (let at = c.row * cols + c.col + way; at >= 0; at += way) {
    if (at >= rows * cols) {
      if (!t.merged) tableAdd("row", rows, { enter: [rows, 0, "all"] });
      return;
    }
    const r = Math.floor(at / cols), col = at % cols;
    if (t.cells[r] && t.cells[r][col] && !t.cells[r][col].covered) { moveToCell(r, col, "all"); return; }
  }
}

/// An arrow key at the edge of a cell's text goes on into the cell that
/// way: `[row, col, where the caret goes]`. Null when the key is the
/// text's own, or there is no cell that way.
function cellArrow(c, key) {
  const box = $("cellBox");
  const s = tableOf(c.id);
  if (!s || box.selectionStart !== box.selectionEnd) return null;
  const at = box.selectionStart, text = box.value, t = s.table;
  const [w, h] = cellSpan(t, c.row, c.col);
  let to = null;
  if (key === "ArrowUp" && !text.slice(0, at).includes("\n")) to = [c.row - 1, c.col, "end"];
  else if (key === "ArrowDown" && !text.slice(at).includes("\n")) to = [c.row + h, c.col, "end"];
  else if (key === "ArrowLeft" && at === 0) to = [c.row, c.col - 1, "end"];
  else if (key === "ArrowRight" && at === text.length) to = [c.row, c.col + w, "start"];
  if (!to || to[0] < 0 || to[1] < 0 || to[0] >= t.rows.length || to[1] >= t.cols.length) return null;
  return to;
}

/// A key pressed in the table's field.
function cellKeyDown(e) {
  const c = cellTyping;
  if (!c) return;
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    // Esc lets go of what is on top first: a line being dragged, then a
    // pop-up, then the typing itself.
    if (tableDrag) cancelTableDrag();
    else if (!$("palette").hidden || !$("menu").hidden || optionsOpen) closePops();
    else stopCellTyping();
    return;
  }
  if (e.isComposing || c.composing) return;
  if (e.key === "Tab") {
    e.preventDefault();
    if (!$("cellBox").readOnly) cellTab(c, e.shiftKey ? -1 : 1);
    return;
  }
  if (!e.key.startsWith("Arrow") || e.shiftKey || e.ctrlKey || e.metaKey || e.altKey) return;
  const to = cellArrow(c, e.key);
  if (!to) return;
  e.preventDefault();
  moveToCell(to[0], to[1], to[2]);
}

/// Something was typed in the table's field: it grows with its text, and
/// what it holds is sent when the typing pauses.
function cellTyped() {
  const c = cellTyping;
  if (!c) return;
  sizeCellBox();
  clearTimeout(c.timer);
  c.timer = setTimeout(() => {
    // A letter still being composed is not text yet: its end types again.
    if (cellTyping === c && !c.composing) settleCell(c);
  }, 700);
}

/// A paste into a cell arrives as the plain text it holds.
function cellPasted(e) {
  e.preventDefault();
  const text = cleanCellText((e.clipboardData && e.clipboardData.getData("text/plain")) || "");
  if (text) document.execCommand("insertText", false, text);
}
