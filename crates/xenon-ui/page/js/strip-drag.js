// --- Dragging a slide in the strip ----------------------------------------
//
// Press on a slide in the strip and move: the slide is picked up, a line
// shows where it would go, and letting go puts it there (one step, which
// Ctrl+Z undoes). Near the top or bottom of the strip, the strip scrolls.
// Escape, or letting go where it started, leaves it where it was. A press
// that does not move is a click, which goes to the slide as before.

const STRIP_DRAG_START_PX = 6;
const STRIP_SCROLL_EDGE_PX = 40;

/// The gap between slides nearest the pointer: 0 is before the first
/// slide, `slideCount` after the last.
function stripGapAt(clientY) {
  const strip = $("strip");
  const y = clientY - strip.getBoundingClientRect().top + strip.scrollTop;
  return Math.max(0, Math.min(slideCount, Math.round(y / thumbH)));
}

/// Where the dragged slide lands for a gap: dropping it right before or
/// right after itself leaves it where it is.
function stripTargetFor(gap, from) {
  return gap > from ? gap - 1 : gap;
}

function paintStripDrag() {
  const d = stripDrag;
  const line = $("stripDrop");
  const ghost = $("stripGhost");
  if (!d || !d.on) {
    line.hidden = true;
    ghost.hidden = true;
    return;
  }
  d.gap = stripGapAt(d.y);
  const to = stripTargetFor(d.gap, d.from);
  line.hidden = to === d.from;
  line.style.top = Math.max(0, d.gap * thumbH - 7) + "px";
  ghost.hidden = false;
  ghost.style.left = (d.x - d.grabX) + "px";
  ghost.style.top = (d.y - d.grabY) + "px";
}

function startStripDrag() {
  const d = stripDrag;
  d.on = true;
  document.body.classList.add("stripDragging");
  const row = thumbButton(d.from);
  const r = row ? row.getBoundingClientRect() : { left: d.x0 - 60, top: d.y0 - 35, width: 120, height: 70 };
  const ghost = $("stripGhost");
  ghost.style.width = r.width + "px";
  ghost.style.height = Math.max(24, r.height - 18) + "px";
  d.grabX = Math.min(r.width - 4, Math.max(4, d.x0 - r.left));
  d.grabY = Math.min(r.height - 4, Math.max(4, d.y0 - r.top));
  const url = thumbCache.get(d.from);
  if (url) {
    const img = document.createElement("img");
    img.src = url;
    img.alt = "";
    ghost.replaceChildren(img);
  } else {
    ghost.replaceChildren(document.createTextNode(`Slide ${d.from + 1}`));
  }
  paintStrip();
  paintStripDrag();
  stripAutoScroll();
}

/// While a slide is held near the top or bottom of the strip, the strip
/// scrolls, faster the nearer the edge.
function stripAutoScroll() {
  const d = stripDrag;
  if (!d || !d.on) return;
  const strip = $("strip");
  const r = strip.getBoundingClientRect();
  let step = 0;
  if (d.y < r.top + STRIP_SCROLL_EDGE_PX) step = -Math.ceil((r.top + STRIP_SCROLL_EDGE_PX - d.y) / 3);
  else if (d.y > r.bottom - STRIP_SCROLL_EDGE_PX) step = Math.ceil((d.y - (r.bottom - STRIP_SCROLL_EDGE_PX)) / 3);
  if (step) {
    strip.scrollBy({ top: Math.max(-30, Math.min(30, step)), behavior: "instant" });
    paintStrip();
    paintStripDrag();
  }
  d.frame = setTimeout(stripAutoScroll, 16);
}

function endStripDrag(drop) {
  const d = stripDrag;
  stripDrag = null;
  if (!d) return;
  if (d.frame) clearTimeout(d.frame);
  try { $("strip").releasePointerCapture(d.pointer); } catch (e) { /* already released */ }
  if (!d.on) return;
  document.body.classList.remove("stripDragging");
  paintStripDrag();
  paintStrip();
  // The press and release make a click on the row as well, which would
  // go to whichever slide is under the pointer: a drag is not a click.
  const swallow = (e) => { e.stopPropagation(); e.preventDefault(); };
  window.addEventListener("click", swallow, { capture: true, once: true });
  setTimeout(() => window.removeEventListener("click", swallow, { capture: true }), 0);
  if (!drop) { setStatus("Slide left where it was"); return; }
  const to = stripTargetFor(stripGapAt(d.y), d.from);
  if (to === d.from || stripMoving) return;
  stripMoving = true;
  reorderSlide(d.from, to).finally(() => { stripMoving = false; });
}

$("strip").addEventListener("pointerdown", (e) => {
  if (e.button !== 0 || e.pointerType === "touch" || stripMoving || stripDrag) return;
  const row = e.target.closest && e.target.closest(".thumb");
  if (!row || !$("stripWin").contains(row) || slideCount < 2) return;
  stripDrag = {
    from: Number(row.dataset.n), pointer: e.pointerId,
    x0: e.clientX, y0: e.clientY, x: e.clientX, y: e.clientY, on: false, frame: 0,
  };
});
$("strip").addEventListener("pointermove", (e) => {
  const d = stripDrag;
  if (!d || e.pointerId !== d.pointer) return;
  d.x = e.clientX;
  d.y = e.clientY;
  if (!d.on) {
    if (Math.hypot(d.x - d.x0, d.y - d.y0) < STRIP_DRAG_START_PX) return;
    // Held from here on, so the drag carries on above or below the strip.
    try { $("strip").setPointerCapture(d.pointer); } catch (err) { /* carries on uncaptured */ }
    startStripDrag();
    return;
  }
  e.preventDefault();
  paintStripDrag();
});
$("strip").addEventListener("pointerup", (e) => {
  if (stripDrag && e.pointerId === stripDrag.pointer) endStripDrag(true);
});
$("strip").addEventListener("pointercancel", (e) => {
  if (stripDrag && e.pointerId === stripDrag.pointer) endStripDrag(false);
});
$("strip").addEventListener("lostpointercapture", (e) => {
  if (stripDrag && stripDrag.on && e.pointerId === stripDrag.pointer) endStripDrag(true);
});
// Escape puts the slide down where it was; ahead of every other key.
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && stripDrag && stripDrag.on) {
    e.preventDefault();
    e.stopImmediatePropagation();
    endStripDrag(false);
  }
}, true);
// A picture of a slide is not something to drag out of the page.
$("strip").addEventListener("dragstart", (e) => e.preventDefault());

