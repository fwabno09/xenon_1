// --- Picking, moving and resizing on the slide -----------------------------
//
// Press on a shape to select it; drag to move it; drag the corner square to
// resize it; click the selected shape again (or press Enter) to type in it.
// While the pointer is down the selection outline follows it -- chrome over
// the picture, as ever -- and the shape itself moves when the engine has
// applied one `set_shape_transform` and drawn the slide again.
// ---------------------------------------------------------------------------
let drag = null;
/// True from a press on a shape until just after the click it ends in, so
/// the stage's own "click on nothing clears the selection" does not fire
/// for a press that selected something.
let hitPress = false;

/// Every selected shape. `selectedId` is the one the bar and the panel
/// describe -- the last one picked -- and is always a member.
const picked = new Set();
/// What Copy or Cut last took: shapes (by id) or a slide (by its id).
/// A cut is carried out when it is PASTED. Until then the shapes or the
/// slide stay where they are, marked, the way a cut file does in a file
/// manager -- so nothing is ever taken out of the document that the user
/// then forgets to put back.
let clip = null;
/// A selection rectangle being dragged out over the empty slide.
let marq = null;

function closePops() {
  closePalette();
  closeMenu();
  for (const id of ["insertPop", "linkPop", "themePop", "slidePop"]) {
    const pop = document.getElementById(id);
    if (pop) pop.hidden = true;
  }
  if (optionsOpen) closeOptions();
}

/// A move (and, when the box has a size to keep, that size with it: a shape
/// whose position comes from its layout has no box of its own until it is
/// given both). A flat line has no size the grammar would accept, and
/// never needs one.
function moveOp(id, off, ext) {
  const op = { target: id, off_emu: { x: Math.round(off.x), y: Math.round(off.y) } };
  if (ext && ext.cx > 0 && ext.cy > 0) op.ext_emu = { cx: Math.round(ext.cx), cy: Math.round(ext.cy) };
  return { set_shape_transform: op };
}

function boxOf(id) {
  const s = slideShapes.find((x) => x.id === id);
  const x = s && s.info && s.info.xfrm;
  if (!x || !x.off || !x.ext) return null;
  return {
    id, kind: s.kind, off: { x: x.off.x, y: x.off.y }, ext: { cx: x.ext.cx, cy: x.ext.cy },
    deg: (x.rot_60kdeg || 0) / 60000, flipH: !!x.flip_h, flipV: !!x.flip_v,
    preset: s.info.geometry ? s.info.geometry.preset : null, frame: s.info.frame,
  };
}

// --- Handles -----------------------------------------------------------------
//
// Resizing and turning, as slide editors do it: a square on each corner and
// each side, a circle on a stem to turn. The arithmetic is in the shape's
// own axes, so a turned or mirrored shape grows the way it is pulled and
// the side opposite the one held stays where it is.

/// Which way each square pulls: -1, 0 or 1 across and down the shape.
const HANDLE_AT = [[-1, -1], [0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0]];
/// Turning holds at every one of these, from this many degrees either side.
const SNAP_EVERY = 45, SNAP_WITHIN = 6;
let frameEl = null;

function wholeTurn(deg) { return ((deg % 360) + 360) % 360; }

/// A vector turned clockwise on the screen by `deg`.
function turned(x, y, deg) {
  const a = deg * Math.PI / 180;
  return { x: x * Math.cos(a) - y * Math.sin(a), y: x * Math.sin(a) + y * Math.cos(a) };
}

function centreOf(it) { return { x: it.off.x + it.ext.cx / 2, y: it.off.y + it.ext.cy / 2 }; }

/// A straight line is its two ends, and is edited by them.
function isStraightLine(it) { return it.preset === "line" || it.preset === "straightConnector1"; }

/// The ends of a straight line, where they are on the slide.
function lineEnds(it) {
  const c = centreOf(it);
  return [-1, 1].map((end) => {
    const v = turned(end * (it.flipH ? -1 : 1) * it.ext.cx / 2, end * (it.flipV ? -1 : 1) * it.ext.cy / 2, it.deg);
    return { x: c.x + v.x, y: c.y + v.y };
  });
}

/// The box a resize has reached. `d.hx`/`d.hy` is the handle, `d.dx`/`d.dy`
/// how far the pointer has gone. A PICTURE keeps its proportions by its
/// corners and stretches by its sides; Shift swaps that for a corner, and
/// gives any other shape's corner proportions to keep.
function reshapedBox(it, d) {
  const pull = turned(d.dx, d.dy, -it.deg);
  const w0 = it.ext.cx, h0 = it.ext.cy;
  const least = slideCx / 100;
  let w = d.hx ? Math.max(Math.min(w0, least), w0 + d.hx * pull.x) : w0;
  let h = d.hy ? Math.max(Math.min(h0, least), h0 + d.hy * pull.y) : h0;
  if (d.hx && d.hy && w0 > 0 && h0 > 0 && (it.kind === "pic") !== !!d.shift) {
    // The nearest point to the pointer on the box's own diagonal.
    const reach = ((w0 + d.hx * pull.x) * w0 + (h0 + d.hy * pull.y) * h0) / (w0 * w0 + h0 * h0);
    const k = Math.max(Math.min(1, least / Math.min(w0, h0)), reach);
    w = w0 * k;
    h = h0 * k;
  }
  const c = centreOf(it);
  const shift = turned(d.hx * (w - w0) / 2, d.hy * (h - h0) / 2, it.deg);
  return { ...it, off: { x: c.x + shift.x - w / 2, y: c.y + shift.y - h / 2 }, ext: { cx: w, cy: h } };
}

/// The box a turn has reached: held at 0, 45, 90... unless Alt is down;
/// Shift goes in steps of 15.
function turnedBox(it, d) {
  let deg = wholeTurn(it.deg + d.turn);
  if (d.shift) deg = wholeTurn(Math.round(deg / 15) * 15);
  else if (!d.alt) {
    const held = Math.round(deg / SNAP_EVERY) * SNAP_EVERY;
    if (Math.abs(deg - held) <= SNAP_WITHIN) deg = wholeTurn(held);
  }
  return { ...it, deg };
}

/// The box a line has once one of its ends has been dragged.
function endMovedBox(it, d) {
  const ends = lineEnds(it);
  const fixed = ends[1 - d.end];
  let vx = ends[d.end].x + d.dx - fixed.x, vy = ends[d.end].y + d.dy - fixed.y;
  if (!d.alt) {
    const way = Math.atan2(vy, vx) * 180 / Math.PI;
    const held = Math.round(way / SNAP_EVERY) * SNAP_EVERY;
    if (d.shift || Math.abs(way - held) <= SNAP_WITHIN / 2) {
      const len = Math.hypot(vx, vy), a = held * Math.PI / 180;
      vx = Math.round(len * Math.cos(a));
      vy = Math.round(len * Math.sin(a));
    }
  }
  const moving = { x: fixed.x + vx, y: fixed.y + vy };
  const [a, b] = d.end === 0 ? [moving, fixed] : [fixed, moving];
  return {
    ...it, deg: 0, flipH: b.x < a.x, flipV: b.y < a.y,
    off: { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y) },
    // The op takes no size of zero: a level line is one EMU high.
    ext: { cx: Math.max(1, Math.abs(b.x - a.x)), cy: Math.max(1, Math.abs(b.y - a.y)) },
  };
}

/// Where a drag has one of its boxes now.
function draggedBox(it, d) {
  if (d.mode === "size") return reshapedBox(it, d);
  if (d.mode === "turn") return turnedBox(it, d);
  if (d.mode === "end") return endMovedBox(it, d);
  return { ...it, off: { x: it.off.x + d.dx, y: it.off.y + d.dy } };
}

/// What has to be written for the box a handle left. Its turning and
/// mirroring go along: a placeholder placed by its layout gets a transform
/// of its own here, and would lose them otherwise.
function reshapeOp(it) {
  const built = moveOp(it.id, it.off, { cx: Math.max(1, it.ext.cx), cy: Math.max(1, it.ext.cy) });
  Object.assign(built.set_shape_transform, {
    rot_60kdeg: Math.round(wholeTurn(it.deg) * 60000), flip_h: it.flipH, flip_v: it.flipV,
  });
  return built;
}

/// Put a box of chrome where a shape's box is. One too thin to press is
/// given height (or width) about its own middle.
function placeBox(el, box, thinH, thinV) {
  el.style.left = (100 * (box.off.x + (thinV ? box.ext.cx / 2 : 0)) / slideCx) + "%";
  el.style.top = (100 * (box.off.y + (thinH ? box.ext.cy / 2 : 0)) / slideCy) + "%";
  el.style.width = (thinV ? 0 : 100 * box.ext.cx / slideCx) + "%";
  el.style.height = (thinH ? 0 : 100 * box.ext.cy / slideCy) + "%";
  el.style.transform = box.deg ? `rotate(${box.deg}deg)` : "";
  el.classList.toggle("thinH", !!thinH);
  el.classList.toggle("thinV", !!thinV);
}

function frameLayer() {
  if (frameEl) return frameEl;
  frameEl = textNode("div", "frame", "");
  frameEl.hidden = true;
  for (let i = 0; i < HANDLE_AT.length; i++) {
    const square = textNode("span", "handle", "");
    square.addEventListener("pointerdown", (e) => frameDown(e, i));
    frameEl.append(square);
  }
  const knob = textNode("span", "knob", "");
  knob.title = "Drag to rotate. It holds at 0, 45, 90\u2026 degrees (Alt: freely; Shift: steps of 15)";
  knob.addEventListener("pointerdown", (e) => frameDown(e, "turn"));
  frameEl.append(knob);
  frameEl.addEventListener("click", (e) => e.stopPropagation());
  return frameEl;
}

/// Draw the handles round the one selected shape, or round where a drag
/// has it.
function paintFrame() {
  const el = frameLayer();
  const d = drag;
  const it = picked.size === 1 && selectedId && !typing && !cropping ? boxOf(selectedId) : null;
  const top = it && slideShapes.find((x) => x.id === it.id);
  // A table's size comes from its columns and rows, so stretching its
  // frame would change nothing; and a piece of a group goes with the group.
  if (!it || top.depth !== 0 || (it.kind === "graphicFrame" && it.frame === "table")) {
    el.hidden = true;
    return;
  }
  const dragged = d && d.moved && !d.toggle && d.items[0] && d.items[0].id === it.id;
  const now = dragged ? draggedBox(d.items[0], d) : it;
  el.hidden = false;
  const line = isStraightLine(it);
  const thinH = now.ext.cy < slideCy / 100, thinV = now.ext.cx < slideCx / 100;
  placeBox(el, now, thinH, thinV);
  // While a handle is held, which ones show and where the knob is stay put.
  if (dragged && d.mode && !line) return;

  // Mid-drag the slide is where it was when the drag began: reading its
  // place again at every frame would lay the page out at every frame.
  const r = dragged && d.rect ? d.rect : $("overlay").getBoundingClientRect();
  const w = now.ext.cx / slideCx * r.width, h = now.ext.cy / slideCy * r.height;
  const squares = el.querySelectorAll(".handle");
  HANDLE_AT.forEach(([hx, hy], i) => {
    const square = squares[i];
    let at = [hx, hy], show;
    if (line) {
      const sign = i === 0 ? -1 : 1;
      at = [sign * (now.flipH ? -1 : 1), sign * (now.flipV ? -1 : 1)];
      if (thinH) at[1] = 0;
      if (thinV) at[0] = 0;
      show = i < 2;
    } else if (thinH || thinV) {
      show = thinH ? hy === 0 : hx === 0;
    } else if (hx && hy) {
      // A shape too small for four corners keeps the two that oppose.
      show = w >= 22 || h >= 22 || hx === hy;
    } else {
      show = hx ? h >= 34 : w >= 34;
    }
    square.hidden = !show;
    square.classList.toggle("round", line);
    square.style.left = (50 + 50 * at[0]) + "%";
    square.style.top = (50 + 50 * at[1]) + "%";
    const way = Math.atan2(hx, -hy) * 180 / Math.PI + now.deg;
    const which = ((Math.round(way / 45) % 4) + 4) % 4;
    square.style.cursor = line ? "" : ["ns", "nesw", "ew", "nwse"][which] + "-resize";
    square.title = line ? "Drag this end of the line" : hx && hy ? "Drag to resize" : "Drag to stretch";
  });

  const knob = el.querySelector(".knob");
  // PowerPoint's own charts, tables and diagrams do not turn.
  knob.hidden = line || it.kind === "graphicFrame";
  if (knob.hidden) return;
  const stage = dragged && d.stageRect ? d.stageRect : $("stageView").getBoundingClientRect();
  const c = centreOf(now);
  const cx = r.left + c.x / slideCx * r.width, cy = r.top + c.y / slideCy * r.height;
  const high = Math.max(h, thinH ? 14 : 0) / 2 + 25;
  const inView = (sign) => {
    const v = turned(0, sign * high, now.deg);
    const x = cx + v.x, y = cy + v.y;
    return x >= stage.left + 10 && x <= stage.right - 10 && y >= stage.top + 10 && y <= stage.bottom - 10;
  };
  const above = inView(-1);
  const below = !above && inView(1);
  knob.classList.toggle("below", below);
  knob.classList.toggle("inside", !above && !below);
}

/// Take hold of a handle (its index in HANDLE_AT) or of the knob ("turn").
function frameDown(e, which) {
  if (e.button !== 0 || !selectedId) return;
  const it = boxOf(selectedId);
  if (!it) return;
  hitPress = true;
  closePops();
  e.preventDefault();
  const box = $("overlay").getBoundingClientRect();
  const mode = which === "turn" ? "turn" : isStraightLine(it) ? "end" : "size";
  drag = {
    id: it.id, mode, group: false, was: true, moved: false, items: [it],
    x0: e.clientX, y0: e.clientY, w: box.width, h: box.height, dx: 0, dy: 0,
    rect: box, stageRect: $("stageView").getBoundingClientRect(),
    hx: mode === "size" ? HANDLE_AT[which][0] : 0, hy: mode === "size" ? HANDLE_AT[which][1] : 0,
    end: which === 0 ? 0 : 1, turn: 0, shift: e.shiftKey, alt: e.altKey,
  };
  // A turn, and a picture being resized, are shown by the shape's own
  // picture (`lift.js`); other changes of size are previewed.
  if (mode === "turn" || (mode === "size" && it.kind === "pic")) wantLift([it.id]);
  if (mode === "turn") {
    const c = centreOf(it);
    drag.cx = box.left + c.x / slideCx * box.width;
    drag.cy = box.top + c.y / slideCy * box.height;
    drag.a0 = Math.atan2(e.clientY - drag.cy, e.clientX - drag.cx);
    document.body.classList.add("turning");
    showAngle(drag, e.clientX, e.clientY);
  }
}

/// The angle, by the pointer, for as long as the knob is held.
function showAngle(d, x, y) {
  const tip = $("angleTip");
  const deg = Math.round(wholeTurn(turnedBox(d.items[0], d).deg)) % 360;
  tip.textContent = `${deg}\u00b0`;
  tip.classList.toggle("snapped", deg % SNAP_EVERY === 0);
  tip.hidden = false;
  tip.style.left = Math.min(x + 16, window.innerWidth - 54) + "px";
  tip.style.top = Math.min(y + 16, window.innerHeight - 30) + "px";
}

function endTurning() {
  $("angleTip").hidden = true;
  document.body.classList.remove("turning");
}

/// Esc while dragging: everything back where it was.
function cancelDrag() {
  drag = null;
  dragPaintAsked = false;
  clearTimeout(edgeScrollTimer);
  edgeScrollTimer = null;
  hideLift();
  paintGuides(null);
  endTurning();
  proofMoving = null;
  setTimeout(() => { hitPress = false; }, 0);
  paintOverlay();
  paintProof();
}

