function hitDown(e, id) {
  if (e.button !== 0) return;
  hitPress = true;
  closePops();
  // A press on the table being typed in is a press on one of its cells.
  if (cellTyping && cellTyping.id === id && !e.shiftKey && !e.ctrlKey && !e.metaKey) {
    e.preventDefault();
    drag = { toggle: true };
    cellPress(e);
    return;
  }
  if ((typing && typing.id !== id) || cellTyping) stopTyping();
  e.preventDefault();
  // Shift or Ctrl adds a shape to the selection, or takes it back out.
  if (e.shiftKey || e.ctrlKey || e.metaKey) {
    drag = { toggle: true };
    togglePicked(id);
    return;
  }
  const box = $("overlay").getBoundingClientRect();
  const group = picked.has(id) && picked.size > 1;
  drag = {
    id, mode: null, group,
    x0: e.clientX, y0: e.clientY, w: box.width, h: box.height,
    // Where the slide and the stage are on screen, measured once: they
    // do not move while a shape is held.
    rect: box, stageRect: $("stageView").getBoundingClientRect(),
    was: selectedId === id && picked.size === 1, moved: false,
    items: (group ? [...picked] : [id]).map(boxOf).filter(Boolean),
    dx: 0, dy: 0,
  };
  // The slide taken apart round what is about to be dragged, so that the
  // shapes themselves follow the pointer (`lift.js`).
  wantLift(drag.items.map((it) => it.id));
  if (!group && !drag.was) selectShape(id);
}

function dragMove(e) {
  if (cropping && cropping.drag) { cropMove(e); return; }
  if (marq) { marqueeMove(e); return; }
  const d = drag;
  if (!d || d.toggle || d.items.length === 0 || d.w <= 0 || d.h <= 0) return;
  const dx = e.clientX - d.x0, dy = e.clientY - d.y0;
  d.shift = e.shiftKey;
  d.alt = e.altKey;
  d.px = e.clientX;
  d.py = e.clientY;
  if (!d.moved && Math.hypot(dx, dy) < (d.mode ? 2 : 4)) return;
  if (d.mode === "turn") {
    d.turn = (Math.atan2(e.clientY - d.cy, e.clientX - d.cx) - d.a0) * 180 / Math.PI;
    showAngle(d, e.clientX, e.clientY);
  }
  if (!d.moved) {
    proofMoving = new Set(d.items.map((it) => it.id));
    paintProof();
  }
  d.moved = true;
  d.dx = dx / d.w * slideCx;
  d.dy = dy / d.h * slideCy;
  // A shape being moved lines up with the slide and the shapes on it.
  if (!d.mode) snapMove(d);
  askDragPaint();
  // Held at the edge of a slide that is larger than its room, it brings
  // more of the slide into view.
  if (zoom !== null && edgeScrollTimer === null) edgeScrollTimer = setTimeout(edgeScroll, 16);
}

// --- Dragging to the edge of the room ------------------------------------------
//
// A slide shown larger than its room has parts out of view. While a shape
// is held within a few pixels of an edge of the room, the room scrolls
// that way -- faster the nearer the pointer is to the edge -- and the
// shape stays under the pointer (`stageScrolled`), so it can be carried
// to where it could not be seen when it was picked up.

const EDGE_SCROLL_PX = 28;
let edgeScrollTimer = null;

/// How far the room should scroll this step, across and down, for a drag
/// whose pointer is at `d.px`, `d.py`.
function edgeScrollStep(d) {
  const r = d.stageRect;
  const past = (at, lo, hi) => (at < lo + EDGE_SCROLL_PX ? at - (lo + EDGE_SCROLL_PX)
    : at > hi - EDGE_SCROLL_PX ? at - (hi - EDGE_SCROLL_PX) : 0);
  const pace = (by) => Math.sign(by) * Math.min(18, Math.ceil(Math.abs(by) / 2));
  return { x: pace(past(d.px, r.left, r.right)), y: pace(past(d.py, r.top, r.bottom)) };
}

function edgeScroll() {
  edgeScrollTimer = null;
  const d = drag;
  if (!d || !d.moved || d.toggle || !d.stageRect || zoom === null) return;
  const view = $("stageView");
  const step = edgeScrollStep(d);
  const left = view.scrollLeft, top = view.scrollTop;
  view.scrollLeft += step.x;
  view.scrollTop += step.y;
  // Nothing more of the slide that way: the next movement asks again.
  if (view.scrollLeft === left && view.scrollTop === top) return;
  stageScrolled();
  // The pointer has not moved, but the slide has moved under it.
  dragMove({ clientX: d.px, clientY: d.py, shiftKey: d.shift, altKey: d.alt });
}

/// Whether a repaint of the drag is waiting for the next frame.
let dragPaintAsked = false;

/// Paint the drag where it has got to, once per frame however many times
/// the pointer reported moving in it. A page that is not being painted
/// runs no animation frames, so a timer stands behind the frame.
function askDragPaint() {
  if (dragPaintAsked) return;
  dragPaintAsked = true;
  const paint = () => {
    if (!dragPaintAsked) return;
    dragPaintAsked = false;
    paintDrag();
  };
  requestAnimationFrame(paint);
  setTimeout(paint, 50);
}

// --- Line-up guides -----------------------------------------------------------
//
// While shapes are dragged, an edge or the middle of what is being moved
// that comes within a few pixels of the slide's edge or middle, or of an
// edge or middle of another shape, jumps onto it, and a thin line shows
// what it lined up with. Alt moves freely. The lines are only there while
// the shape is held.

/// How near, in pixels on the screen, an edge has to come to be held.
const GUIDE_SNAP_PX = 6;

/// The upright box a shape takes up on the slide, turned or not.
function outerBox(it) {
  const c = centreOf(it);
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const [sx, sy] of [[-1, -1], [1, -1], [1, 1], [-1, 1]]) {
    const v = it.deg ? turned(sx * it.ext.cx / 2, sy * it.ext.cy / 2, it.deg) : { x: sx * it.ext.cx / 2, y: sy * it.ext.cy / 2 };
    x0 = Math.min(x0, c.x + v.x); x1 = Math.max(x1, c.x + v.x);
    y0 = Math.min(y0, c.y + v.y); y1 = Math.max(y1, c.y + v.y);
  }
  return { x0, y0, x1, y1 };
}

/// What a moving box can line up with, across (`x`) or down (`y`): the
/// slide's two edges and middle, and every other shape's.
function guideTargets(others, axis) {
  const [lo, hi, size] = axis === "x" ? ["x0", "x1", slideCx] : ["y0", "y1", slideCy];
  const out = [{ at: 0, by: null }, { at: size / 2, by: null }, { at: size, by: null }];
  for (const b of others) {
    out.push({ at: b[lo], by: b }, { at: (b[lo] + b[hi]) / 2, by: b }, { at: b[hi], by: b });
  }
  return out;
}

/// The nearest line-up within reach, as the distance to move by.
function nearestLineUp(box, targets, axis, reach) {
  const [lo, hi] = axis === "x" ? ["x0", "x1"] : ["y0", "y1"];
  const mine = [box[lo], (box[lo] + box[hi]) / 2, box[hi]];
  let best = null;
  for (const t of targets) {
    for (const m of mine) {
      const by = t.at - m;
      if (Math.abs(by) <= reach && (best === null || Math.abs(by) < Math.abs(best))) best = by;
    }
  }
  return best || 0;
}

/// Move the drag onto the nearest line-ups and note the lines to show.
function snapMove(d) {
  d.guides = [];
  if (d.alt || slideCx <= 0 || slideCy <= 0) return;
  const ids = new Set(d.items.map((it) => it.id));
  if (!d.others) {
    // Fixed for the drag: the shapes that stay where they are.
    d.others = slideShapes
      .filter((s) => s.depth === 0 && !ids.has(s.id) && !(s.info && s.info.hidden))
      .map((s) => boxOf(s.id)).filter(Boolean).map(outerBox)
      .filter((b) => b.x1 - b.x0 > 0 || b.y1 - b.y0 > 0);
  }
  const union = () => {
    const all = d.items.map((it) => outerBox(draggedBox(it, d)));
    return {
      x0: Math.min(...all.map((b) => b.x0)), y0: Math.min(...all.map((b) => b.y0)),
      x1: Math.max(...all.map((b) => b.x1)), y1: Math.max(...all.map((b) => b.y1)),
    };
  };
  const reachX = GUIDE_SNAP_PX / d.w * slideCx, reachY = GUIDE_SNAP_PX / d.h * slideCy;
  const xs = guideTargets(d.others, "x"), ys = guideTargets(d.others, "y");
  const before = union();
  d.dx += nearestLineUp(before, xs, "x", reachX);
  d.dy += nearestLineUp(before, ys, "y", reachY);
  // Every line-up the box now sits on, merged into one line per place.
  const box = union();
  const lines = new Map();
  const note = (axis, at, from, to) => {
    const key = axis + Math.round(at);
    const had = lines.get(key);
    if (had) { had.from = Math.min(had.from, from); had.to = Math.max(had.to, to); }
    else lines.set(key, { axis, at, from, to });
  };
  const near = (a, b, reach) => Math.abs(a - b) <= reach / 6;
  for (const [axis, targets, reach, lo, hi, across0, across1, size] of [
    ["x", xs, reachX, "x0", "x1", "y0", "y1", slideCy],
    ["y", ys, reachY, "y0", "y1", "x0", "x1", slideCx],
  ]) {
    const mine = [box[lo], (box[lo] + box[hi]) / 2, box[hi]];
    for (const t of targets) {
      if (!mine.some((m) => near(m, t.at, reach))) continue;
      if (t.by) note(axis, t.at, Math.min(box[across0], t.by[across0]), Math.max(box[across1], t.by[across1]));
      else note(axis, t.at, 0, size);
    }
  }
  d.guides = [...lines.values()];
}

/// Show the line-up guides a drag has, or none.
function paintGuides(guides) {
  const layer = $("guides");
  if (!layer) return;
  if (!(guides && guides.length) && !layer.firstChild) return;
  const kids = (guides || []).map((g) => {
    const el = document.createElement("div");
    el.className = "guide " + (g.axis === "x" ? "v" : "h");
    if (g.axis === "x") {
      el.style.left = (100 * g.at / slideCx) + "%";
      el.style.top = (100 * g.from / slideCy) + "%";
      el.style.height = (100 * (g.to - g.from) / slideCy) + "%";
    } else {
      el.style.top = (100 * g.at / slideCy) + "%";
      el.style.left = (100 * g.from / slideCx) + "%";
      el.style.width = (100 * (g.to - g.from) / slideCx) + "%";
    }
    return el;
  });
  layer.replaceChildren(...kids);
}

/// Show the dragged boxes where the drag has taken them so far.
function paintDrag() {
  const d = drag;
  if (!d || !d.moved) return;
  for (const it of d.items) {
    const el = $("overlay").querySelector(`.hit[data-id="${it.id}"]`);
    if (!el) continue;
    const now = draggedBox(it, d);
    placeBox(el, now, now.ext.cy < slideCy / 100, now.ext.cx < slideCx / 100);
  }
  paintFrame();
  paintGuides(d.guides);
  // A table's own lines and buttons are put away while it is carried.
  paintTable();
  // And the shapes themselves, not just their outlines.
  paintLift(d);
}

async function dragEnd() {
  if (cropping && cropping.drag) {
    cropping.drag = null;
    setTimeout(() => { hitPress = false; }, 0);
    return;
  }
  if (marq) { marqueeEnd(); return; }
  const d = drag;
  drag = null;
  dragPaintAsked = false;
  clearTimeout(edgeScrollTimer);
  edgeScrollTimer = null;
  if (!d) return;
  // Where it was let go is where it is shown, whatever frame was pending.
  if (d.moved && !d.toggle) { drag = d; paintDrag(); drag = null; }
  paintGuides(null);
  endTurning();
  setTimeout(() => { hitPress = false; }, 0);
  if (d.toggle) return;
  if (!d.moved) {
    // A click on one of several selected shapes: that one alone. A click
    // on the shape that was already the only selection: type in it.
    if (d.group) { selectShape(d.id); return; }
    if (d.mode) return;
    // A click on marked words offers their fix, whether or not the shape
    // was selected; its menu leads on to typing, as a double-click does.
    const marked = proofAt(d.id, d.x0, d.y0);
    if (marked) {
      openProofMenu(marked.issue, marked.rect, (to) => fixOnSlide(marked.issue, to),
        () => typeAt(d.id, d.x0, d.y0));
    } else {
      const s = slideShapes.find((x) => x.id === d.id);
      // An empty box of the slide's layout does what its prompt says, at
      // the first click. Otherwise it is a second click that types -- and
      // a picture holds no text: a second click on it is the first half
      // of the double-click that crops it, and says nothing of its own.
      if (answerPrompt(s, d.x0, d.y0)) return;
      if (d.was && (!s || s.kind !== "pic")) typeAt(d.id, d.x0, d.y0);
    }
    return;
  }
  const now = d.items.map((it) => draggedBox(it, d));
  const ops = now.map((it) => (d.mode ? reshapeOp(it) : moveOp(it.id, it.off, it.ext)));
  // The outline stays where it was let go until the slide has been drawn
  // again, and goes back if the engine would not have it.
  const before = now.map((it) => {
    const x = slideShapes.find((s) => s.id === it.id).info.xfrm;
    const was = { ...x };
    Object.assign(x, {
      off: { ...it.off }, ext: { ...it.ext },
      rot_60kdeg: Math.round(wholeTurn(it.deg) * 60000), flip_h: it.flipH, flip_v: it.flipV,
    });
    return [x, was];
  });
  paintOverlay();
  if (ops.length) {
    const label = d.mode === "turn" ? "rotate" : d.mode ? "resize" : "move";
    if (!(await postEdit({ ops }, label))) {
      for (const [x, was] of before) Object.assign(x, was);
      paintOverlay();
    }
  }
  // The engine's picture of the slide as it now is has taken the stage:
  // the layers that showed the shape on its way there are done -- unless
  // another drag has begun in the meantime, whose layers these now are.
  if (!drag) hideLift();
  proofMoving = null;
  paintProof();
}

// --- Moving with the arrow keys -------------------------------------------------
//
// Each press moves the selected shapes one step, and a run of presses is
// one move: one step back with Undo. The shapes are WHERE THE KEYS HAVE
// PUT THEM from the moment of the press -- their outlines, and their own
// pictures when the slide's layers are in hand (`lift.js`) -- and the
// engine is told as fast as it can take it: one edit at a time, each
// carrying wherever the keys have got to by then.
//
// It used to send an edit per press, each worked out from where the page
// last heard the shape was. Presses that came faster than the engine
// answered all started from the same place, so eight quick presses moved
// a shape one step.

/// The run of arrow-key moves in hand: its undo group (until the keys rest
/// a second), where each shape is to be (`at`, by id), where each was when
/// the run began (`from`), and whether edits are being sent.
const nudgeRun = { group: null, timer: null, at: new Map(), from: new Map(), busy: false, lift: null };

/// Move every selected shape one step with the arrow keys.
function keyNudge(dx, dy, big) {
  const step = Math.round(slideCx / (big ? 40 : 200));
  const items = [...picked].map(boxOf).filter(Boolean);
  if (items.length === 0) return;
  clearTimeout(nudgeRun.timer);
  if (!nudgeRun.group) nudgeRun.group = newGroup("nudge");
  nudgeRun.timer = setTimeout(() => { nudgeRun.group = null; }, 1000);
  if (nudgeRun.at.size === 0) {
    // The layers of the slide as it is now serve for the whole run: its
    // own edits only move what they were lifted round.
    const same = lift && lift.state === "ready" && lift.rev === docRev && lift.slide === current
      && lift.ids.length === items.length && items.every((it) => lift.ids.includes(it.id));
    nudgeRun.lift = same ? lift : null;
  }
  for (const it of items) {
    const was = nudgeRun.at.get(it.id) || it.off;
    if (!nudgeRun.from.has(it.id)) nudgeRun.from.set(it.id, { ...it.off });
    nudgeRun.at.set(it.id, { x: was.x + dx * step, y: was.y + dy * step });
  }
  paintNudge();
  pumpNudge();
}

/// Show the shapes where the keys have put them.
function paintNudge() {
  let moved = null;
  for (const [id, at] of nudgeRun.at) {
    const s = slideShapes.find((x) => x.id === id);
    if (!s || !s.info || !s.info.xfrm) continue;
    s.info.xfrm.off = { ...at };
    const from = nudgeRun.from.get(id);
    if (from && !moved) moved = { x: at.x - from.x, y: at.y - from.y };
  }
  paintOverlay();
  // The shapes' own picture goes with them, while the layers it is in
  // are still the ones this run began with.
  if (!moved || !nudgeRun.lift || nudgeRun.lift !== lift || !lift.urls) return;
  const r = $("overlay").getBoundingClientRect();
  showLift();
  $("liftHeld").style.transformOrigin = "0 0";
  $("liftHeld").style.transform = `translate(${moved.x / slideCx * r.width}px, ${moved.y / slideCy * r.height}px)`;
}

/// Tell the engine where the keys have put the shapes: one edit at a time,
/// each with the latest places, then the slide drawn once when they rest.
async function pumpNudge() {
  if (nudgeRun.busy) return;
  nudgeRun.busy = true;
  try {
    let sent = null;
    for (;;) {
      const want = JSON.stringify([...nudgeRun.at]);
      if (want === sent) {
        // Nothing newer than what the engine has: draw it. Presses that
        // arrive while it is being drawn go round again.
        await refreshAfterEdits();
        if (JSON.stringify([...nudgeRun.at]) === sent) break;
        paintNudge();
        continue;
      }
      const ops = [...nudgeRun.at].map(([id, at]) => {
        const it = boxOf(id);
        return it ? moveOp(id, at, it.ext) : null;
      }).filter(Boolean);
      sent = want;
      if (!ops.length || !(await sendTxn(ops, "nudge", nudgeRun.group))) break;
    }
  } finally {
    nudgeRun.at.clear();
    nudgeRun.from.clear();
    nudgeRun.lift = null;
    nudgeRun.busy = false;
    if (!drag) hideLift();
    // The layers for the next run, of the slide as it now is.
    scheduleLift();
  }
}
