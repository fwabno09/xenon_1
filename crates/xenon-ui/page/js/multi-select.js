// --- Several shapes at once -------------------------------------------------

function saySelection() {
  if (picked.size > 1) setStatus(`${picked.size} shapes selected \u2014 drag one to move them all`);
}

/// Add a shape to the selection, or take it out again.
async function togglePicked(id) {
  if (picked.has(id)) {
    picked.delete(id);
    if (picked.size === 0) { clearSelection(); return; }
    await selectShape(selectedId === id ? [...picked].pop() : selectedId, true);
  } else {
    picked.add(id);
    await selectShape(id, true);
  }
  saySelection();
}

/// Select exactly these shapes; the last becomes the one the bar describes.
async function selectMany(ids) {
  if (typing || cellTyping) await stopTyping();
  if (ids.length === 0) { clearSelection(); return; }
  picked.clear();
  for (const id of ids) picked.add(id);
  await selectShape(ids[ids.length - 1], true);
  saySelection();
}

function selectAllShapes() {
  // Top-level shapes only: a group moves its own children, and selecting
  // both would move them twice.
  const ids = slideShapes.filter((s) => s.depth === 0 && s.info && s.info.xfrm).map((s) => s.id);
  if (ids.length === 0) { setStatus("There is nothing on this slide to select"); return; }
  selectMany(ids);
}

function marqueeStart(e) {
  if (e.button !== 0 || e.target !== $("slide") || drawKind) return;
  marq = { x0: e.clientX, y0: e.clientY, x1: e.clientX, y1: e.clientY, moved: false };
  // Also what stops the browser dragging the slide picture away as a file.
  e.preventDefault();
}

function marqueeMove(e) {
  const m = marq;
  if (!m.moved && Math.hypot(e.clientX - m.x0, e.clientY - m.y0) < 5) return;
  m.moved = true;
  m.x1 = e.clientX;
  m.y1 = e.clientY;
  const r = $("canvasWrap").getBoundingClientRect();
  const box = $("marquee").style;
  box.display = "block";
  box.left = (100 * (Math.min(m.x0, m.x1) - r.left) / r.width) + "%";
  box.top = (100 * (Math.min(m.y0, m.y1) - r.top) / r.height) + "%";
  box.width = (100 * Math.abs(m.x1 - m.x0) / r.width) + "%";
  box.height = (100 * Math.abs(m.y1 - m.y0) / r.height) + "%";
}

function marqueeEnd() {
  const m = marq;
  marq = null;
  $("marquee").style.display = "none";
  // A plain click on the empty slide is the stage's to handle: it clears.
  if (!m || !m.moved) return;
  hitPress = true;
  setTimeout(() => { hitPress = false; }, 0);
  const r = $("canvasWrap").getBoundingClientRect();
  if (r.width <= 0 || r.height <= 0) return;
  const left = (Math.min(m.x0, m.x1) - r.left) / r.width * slideCx;
  const right = (Math.max(m.x0, m.x1) - r.left) / r.width * slideCx;
  const top = (Math.min(m.y0, m.y1) - r.top) / r.height * slideCy;
  const bottom = (Math.max(m.y0, m.y1) - r.top) / r.height * slideCy;
  const ids = slideShapes.filter((s) => {
    const x = s.depth === 0 && s.info && s.info.xfrm;
    return x && x.off && x.ext
      && x.off.x <= right && x.off.x + x.ext.cx >= left
      && x.off.y <= bottom && x.off.y + x.ext.cy >= top;
  }).map((s) => s.id);
  selectMany(ids);
}

/// One shape-level op on every selected shape of a kind that takes it.
async function pickedOp(op, fields, kinds) {
  const ids = (picked.size ? [...picked] : selectedId ? [selectedId] : []).filter((id) => {
    const s = slideShapes.find((x) => x.id === id);
    return s && (!kinds || kinds.includes(s.kind));
  });
  if (ids.length === 0) { setStatus("Nothing selected takes that"); return; }
  await postEdit({ ops: ids.map((target) => ({ [op]: { target, ...fields } })) }, op);
}

