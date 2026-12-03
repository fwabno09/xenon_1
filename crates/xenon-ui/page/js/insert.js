/// Make several shapes on the current slide, then dress them, then select
/// them all -- so what was just inserted can be moved as one thing.
///
/// Two transactions: the shapes first (their ids come back in the result),
/// then every style op against those ids. A spec is `{kind: "rectangle" |
/// "ellipse" | "textbox", x, y, w, h, text?, preset?, fill?, line?,
/// lineWidth?, anchor?, align?, size?, color?, bold?}` or `{kind: "line",
/// x0, y0, x1, y1, color?, width?, arrow?}`, all in EMU and points.
/// `asOne`: put everything made into one group, which is then selected --
/// a table, a chart or a diagram is one thing to move, not forty.
function buildShapes(specs, label, asOne) {
  return asOneStep(() => buildShapesNow(specs, label, asOne));
}

async function buildShapesNow(specs, label, asOne) {
  if (typing) await stopTyping();
  const adds = specs.map((s) => {
    if (s.kind === "line") {
      return { add_shape: {
        slide: current, kind: "line",
        off_emu: { x: Math.round(Math.min(s.x0, s.x1)), y: Math.round(Math.min(s.y0, s.y1)) },
        ext_emu: { cx: Math.round(Math.abs(s.x1 - s.x0)), cy: Math.round(Math.abs(s.y1 - s.y0)) },
      } };
    }
    return { add_shape: {
      slide: current, kind: s.kind,
      off_emu: { x: Math.round(s.x), y: Math.round(s.y) },
      ext_emu: { cx: Math.max(1, Math.round(s.w)), cy: Math.max(1, Math.round(s.h)) },
      // Always a text body, even an empty one: it is what makes the shape
      // something that can be typed in later.
      text: s.text || "",
    } };
  });
  const first = await sendTxn(adds, label);
  if (!first) return [];
  const made = (first.applied || []).map((a) => a.created);

  const ops = [];
  specs.forEach((s, i) => {
    const id = made[i];
    if (!id) return;
    forgetShapeNotes(id);
    if (s.kind === "line") {
      // The line is written top-left to bottom-right; a drag the other way
      // is the same line flipped, which also puts its far end -- where an
      // arrowhead goes -- where the drag ended.
      if (s.x1 < s.x0 || s.y1 < s.y0) {
        ops.push({ set_shape_transform: { target: id, flip_h: s.x1 < s.x0, flip_v: s.y1 < s.y0 } });
      }
      if (s.color || s.width) {
        const pen = { target: id };
        if (s.color) pen.color_rgb = s.color;
        if (s.width) pen.width_emu = Math.round(s.width * 12700);
        ops.push({ set_shape_line: pen });
      }
      if (s.arrow) {
        const ends = { target: id, tail: "triangle" };
        if (s.arrow === "both") ends.head = "triangle";
        ops.push({ set_shape_line_arrows: ends });
      }
      return;
    }
    if (s.preset) ops.push({ set_shape_geometry: { target: id, preset: s.preset } });
    if (s.fill !== undefined) ops.push({ set_shape_fill: { target: id, fill: s.fill ? { solid: s.fill } : "none" } });
    if (s.line) {
      ops.push({ set_shape_line: { target: id, color_rgb: s.line, width_emu: Math.round((s.lineWidth || 1) * 12700) } });
    }
    if (s.anchor) ops.push({ set_shape_text_anchor: { target: id, anchor: s.anchor } });
    anchorOf.set(id, s.anchor === "middle" ? "middle" : "top");
    // Left is how a new paragraph already is: saying so again is an op
    // per shape for nothing (a table is dozens of shapes).
    if (s.align && s.align !== "left") ops.push({ set_paragraph_align: { target: `${id}:p0`, align: s.align } });
    const style = { target: `${id}:p0:r0` };
    if (s.size) style.size_centipt = Math.round(s.size * 100);
    if (s.color) style.color_rgb = s.color;
    if (s.bold) style.bold = true;
    if (Object.keys(style).length > 1) ops.push({ set_run_style: style });
  });
  const ids = made.filter(Boolean);
  if (asOne && ids.length > 1) {
    // Styled quietly, then grouped -- one redraw. The two are separate
    // transactions so that a refused grouping cannot take the styling
    // with it.
    if (ops.length) await sendTxn(ops, label);
    const grouped = await postEdit({ ops: [{ group_shapes: { targets: ids } }] }, "group_shapes");
    const group = grouped && (grouped.applied || []).map((a) => a.created).find(Boolean);
    if (group) {
      await selectShape(group);
      return [group];
    }
    if (!grouped) await refreshAfterEdits();
    await selectMany(ids);
    return ids;
  }
  if (!ops.length || !(await postEdit({ ops }, label))) await refreshAfterEdits();
  await selectMany(ids);
  return ids;
}

/// A line from where the drag began to where it ended.
async function drawLine(a, b, dragged, arrow) {
  const x0 = a.x * slideCx, y0 = a.y * slideCy;
  let x1 = b.x * slideCx, y1 = b.y * slideCy;
  // A click without a drag: a level line of a sensible length from there.
  if (!dragged) { x1 = Math.min(slideCx, x0 + slideCx / 4); y1 = y0; }
  // Nearly level, or nearly upright, was meant to be exactly so.
  if (Math.abs(y1 - y0) < slideCy / 70) y1 = y0;
  if (Math.abs(x1 - x0) < slideCx / 70) x1 = x0;
  if (x0 === x1 && y0 === y1) return;
  const made = await buildShapes([{ kind: "line", x0, y0, x1, y1, arrow }], "add_shape");
  if (made.length) setStatus(`${arrow ? "Arrow" : "Line"} added \u2014 drag it to move it; its colour and thickness are in the bar`);
}

const TABLE_INK = "1F1F1F";

/// A table: one rectangle per cell, a filled header row, banded rows.
async function insertTable(rows, cols) {
  const w = slideCx * 0.78, rowH = slideCy * 0.085;
  const x = (slideCx - w) / 2;
  const y = Math.max(slideCy * 0.06, (slideCy - rowH * rows) / 2);
  const cw = w / cols;
  const specs = [];
  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const head = r === 0;
      specs.push({
        kind: "rectangle", x: x + c * cw, y: y + r * rowH, w: cw, h: rowH,
        fill: head ? tone("accent1", "4472C4") : r % 2 ? tone("lt1", "E9EDF7") : tone("lt2", "D2DAEE"),
        line: tone("lt2", "FFFFFF"), lineWidth: 1,
        anchor: "middle", align: "left", size: 14, bold: head,
        color: head ? tone("lt1", "FFFFFF") : tone("dk1", TABLE_INK),
      });
    }
  }
  setStatus("Adding the table…");
  const made = await buildShapes(specs, "add_shape", true);
  if (made.length) setStatus("Table added \u2014 drag it to move it; double-click a cell to type in it");
}

/// The shapes that draw `values` as a column, bar or line chart.
function chartSpecs(type, title, names, values) {
  const W = slideCx, H = slideCy, n = values.length;
  const most = Math.max(...values, 0) || 1;
  const show = (v) => String(Math.round(v * 100) / 100);
  const ink = tone("dk1", "333333"), accent = tone("accent1", "4472C4"), axis = tone("dk2", "808080");
  const specs = [];
  if (title) {
    specs.push({ kind: "textbox", x: W * 0.1, y: H * 0.06, w: W * 0.8, h: H * 0.11, text: title, size: 24, bold: true, align: "center", color: ink });
  }
  const left = W * 0.14, right = W * 0.9, top = H * 0.24, bottom = H * 0.8;
  const labelH = H * 0.07;
  if (type === "bar") {
    const slot = (bottom - top) / n;
    const x0 = W * 0.27, room = right - x0 - W * 0.08;
    for (let i = 0; i < n; i++) {
      const len = Math.max(1, room * values[i] / most);
      const mid = top + slot * i + (slot - labelH) / 2;
      specs.push({ kind: "textbox", x: W * 0.05, y: mid, w: x0 - W * 0.06, h: labelH, text: names[i], size: 14, align: "right", color: ink });
      specs.push({ kind: "rectangle", x: x0, y: top + slot * (i + 0.2), w: len, h: slot * 0.6, fill: accent });
      specs.push({ kind: "textbox", x: x0 + len, y: mid, w: W * 0.1, h: labelH, text: show(values[i]), size: 13, align: "left", color: ink });
    }
    specs.push({ kind: "line", x0, y0: top, x1: x0, y1: bottom, color: axis, width: 1 });
    return specs;
  }
  const slot = (right - left) / n;
  // The tallest value stops short of the top, leaving room for its label.
  const plotH = bottom - top - labelH;
  const yOf = (v) => bottom - plotH * v / most;
  for (let i = 0; i < n; i++) {
    const cx = left + slot * (i + 0.5), y = yOf(values[i]);
    if (type === "column") {
      specs.push({ kind: "rectangle", x: cx - slot * 0.3, y, w: slot * 0.6, h: Math.max(1, bottom - y), fill: accent });
    }
    specs.push({ kind: "textbox", x: cx - slot / 2, y: y - labelH * 1.05, w: slot, h: labelH, text: show(values[i]), size: 13, align: "center", color: ink });
    specs.push({ kind: "textbox", x: cx - slot / 2, y: bottom + H * 0.012, w: slot, h: labelH, text: names[i], size: 14, align: "center", color: ink });
  }
  if (type === "line") {
    for (let i = 0; i + 1 < n; i++) {
      specs.push({ kind: "line", x0: left + slot * (i + 0.5), y0: yOf(values[i]), x1: left + slot * (i + 1.5), y1: yOf(values[i + 1]), color: accent, width: 2.25 });
    }
    const dot = Math.min(W, H) * 0.022;
    for (let i = 0; i < n; i++) {
      specs.push({ kind: "ellipse", x: left + slot * (i + 0.5) - dot / 2, y: yOf(values[i]) - dot / 2, w: dot, h: dot, fill: accent });
    }
  }
  specs.push({ kind: "line", x0: left, y0: bottom, x1: right, y1: bottom, color: axis, width: 1 });
  return specs;
}

function openChartSheet(type) {
  closePops();
  $("chartType").value = type;
  $("chartMsg").hidden = true;
  $("chartSheet").hidden = false;
  $("chartLabels").focus();
}

function closeChartSheet() {
  $("chartSheet").hidden = true;
}

async function insertChart() {
  const fail = (text) => { $("chartMsg").textContent = text; $("chartMsg").hidden = false; };
  const labels = $("chartLabels").value.split(",").map((s) => s.trim()).filter((s) => s !== "");
  const raw = $("chartValues").value.split(/[,;]+/).map((s) => s.trim()).filter((s) => s !== "");
  const values = raw.map((s) => Number(s.replace(/\s/g, "")));
  if (values.length === 0 || values.some((v) => !Number.isFinite(v))) {
    fail("Values: type numbers with commas between them, such as 12, 30, 21");
    return;
  }
  if (values.some((v) => v < 0)) { fail("Values below zero cannot be drawn yet \u2014 use zero or more"); return; }
  if (values.length > 12) { fail("Up to twelve values fit across one slide"); return; }
  if (labels.length > 0 && labels.length !== values.length) {
    fail(`There are ${labels.length} labels and ${values.length} values \u2014 one label for each value, or none at all`);
    return;
  }
  closeChartSheet();
  const names = labels.length ? labels : values.map((_, i) => String(i + 1));
  const made = await buildShapes(chartSpecs($("chartType").value, $("chartName").value.trim(), names, values), "add_shape", true);
  if (made.length) setStatus("Chart added \u2014 drag it to move it, or its corner to resize it; double-click a label to change it");
}

