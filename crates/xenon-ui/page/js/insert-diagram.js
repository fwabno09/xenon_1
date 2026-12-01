/// The shapes of a ready-made diagram, with words to replace.
function diagramSpecs(kind) {
  const W = slideCx, H = slideCy, accent = tone("accent1", "4472C4");
  const soft = tone("accent2", "8EA9DB"), grey = tone("dk2", "7F7F7F");
  const box = (x, y, w, h, text, fill) => ({
    kind: "rectangle", preset: "roundRect", x, y, w, h, text, fill: fill || accent,
    anchor: "middle", align: "center", size: 16, color: tone("lt1", "FFFFFF"),
  });
  const specs = [];
  if (kind === "process") {
    const n = 4, bw = W * 0.17, gap = W * 0.055, bh = H * 0.2;
    const x0 = (W - (n * bw + (n - 1) * gap)) / 2, y = (H - bh) / 2;
    for (let i = 0; i < n; i++) {
      const x = x0 + i * (bw + gap);
      specs.push(box(x, y, bw, bh, `Step ${i + 1}`));
      if (i + 1 < n) {
        specs.push({ kind: "rectangle", preset: "rightArrow", x: x + bw + gap * 0.12, y: y + bh * 0.3, w: gap * 0.76, h: bh * 0.4, fill: soft });
      }
    }
  } else if (kind === "cycle") {
    const bw = W * 0.17, bh = H * 0.16, cx = W / 2, cy = H / 2, rx = W * 0.25, ry = H * 0.3;
    [[cx, cy - ry], [cx + rx, cy], [cx, cy + ry], [cx - rx, cy]]
      .forEach(([x, y], i) => specs.push(box(x - bw / 2, y - bh / 2, bw, bh, `Stage ${i + 1}`)));
    // Clockwise, each arrow from one box's side to the next box's.
    for (const [x0, y0, x1, y1] of [
      [cx + bw / 2, cy - ry, cx + rx, cy - bh / 2],
      [cx + rx, cy + bh / 2, cx + bw / 2, cy + ry],
      [cx - bw / 2, cy + ry, cx - rx, cy + bh / 2],
      [cx - rx, cy - bh / 2, cx - bw / 2, cy - ry],
    ]) specs.push({ kind: "line", x0, y0, x1, y1, color: grey, width: 2, arrow: "end" });
  } else if (kind === "hierarchy") {
    const bw = W * 0.2, bh = H * 0.15, top = H * 0.2, low = H * 0.58;
    const mid = (top + bh + low) / 2, xs = [W * 0.2, W * 0.5, W * 0.8];
    specs.push(box(W / 2 - bw / 2, top, bw, bh, "Lead"));
    xs.forEach((x, i) => specs.push(box(x - bw / 2, low, bw, bh, `Team ${i + 1}`, soft)));
    const rule = (x0, y0, x1, y1) => specs.push({ kind: "line", x0, y0, x1, y1, color: grey, width: 1.5 });
    rule(W / 2, top + bh, W / 2, mid);
    rule(xs[0], mid, xs[2], mid);
    xs.forEach((x) => rule(x, mid, x, low));
  } else {
    const y = H * 0.5, left = W * 0.1, right = W * 0.9, n = 4, dot = Math.min(W, H) * 0.045;
    specs.push({ kind: "line", x0: left, y0: y, x1: right, y1: y, color: grey, width: 2.25, arrow: "end" });
    for (let i = 0; i < n; i++) {
      const x = left + (right - left) * (i + 0.5) / n;
      specs.push({ kind: "ellipse", x: x - dot / 2, y: y - dot / 2, w: dot, h: dot, fill: accent });
      specs.push({ kind: "textbox", x: x - W * 0.09, y: i % 2 === 0 ? y - H * 0.17 : y + H * 0.06, w: W * 0.18, h: H * 0.1, text: `Milestone ${i + 1}`, size: 14, align: "center", color: tone("dk1", "333333") });
    }
  }
  return specs;
}

async function insertDiagram(kind) {
  closePops();
  const made = await buildShapes(diagramSpecs(kind), "add_shape", true);
  if (made.length) setStatus("Diagram added \u2014 drag it to move it; double-click a box to change its words");
}

function openInsert() {
  const pop = $("insertPop");
  const wasOpen = !pop.hidden;
  closePops();
  if (!wasOpen) placePop(pop, $("fbInsert"));
}

/// The table-size grid: move over it to choose, click to insert.
function buildTableGrid() {
  const ROWS = 6, COLS = 8;
  const cells = [];
  const paint = (r, c) => {
    cells.forEach((cell) => cell.classList.toggle("on", Number(cell.dataset.r) <= r && Number(cell.dataset.c) <= c));
    $("tblSize").textContent = r < 0 ? "move over the grid, then click" : `${c + 1} across, ${r + 1} down`;
  };
  for (let r = 0; r < ROWS; r++) {
    for (let c = 0; c < COLS; c++) {
      const cell = textNode("button", "", "");
      cell.type = "button";
      cell.dataset.r = String(r);
      cell.dataset.c = String(c);
      cell.setAttribute("aria-label", `Table ${c + 1} across, ${r + 1} down`);
      cell.addEventListener("mouseenter", () => paint(r, c));
      cell.addEventListener("focus", () => paint(r, c));
      cell.addEventListener("click", () => { closePops(); insertTable(r + 1, c + 1); });
      cells.push(cell);
    }
  }
  $("tblGrid").replaceChildren(...cells);
  $("tblGrid").addEventListener("mouseleave", () => paint(-1, -1));
}

