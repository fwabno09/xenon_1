// --- How large the slide is shown ---------------------------------------------
//
// FITTED, which is how every deck opens, the slide is as large as the
// window leaves room for (the stylesheet sizes it: see `#stageView`). It
// used to stop at the size of its own picture -- 960 pixels across for a
// ten-inch slide -- and sit small in the middle of a large window.
//
// It can also be shown at a size of the user's choosing, from a tenth of
// its real size to four times it: the + and - beside the arrows, the
// dropdown between them, the + - and 0 keys, and Ctrl with the wheel
// (which keeps the point under the pointer where it is). Larger than the
// room, the slide scrolls in it.
//
// Whatever size it is shown at, the picture is the engine's, asked for at
// a scale that gives the screen a picture pixel for each of its own
// (`wantedScale`), so that a slide shown large is drawn sharp rather than
// stretched. Everything laid over the picture -- outlines, handles, the
// typing field, the layers of a drag -- is placed in fractions of the
// slide, and so follows it to any size.
// ---------------------------------------------------------------------------

/// How large the slide is shown: null when it is fitted to the window,
/// else times its real size (1 is 100%: 96 pixels to the slide's inch).
let zoom = null;
const ZOOM_MIN = 0.1, ZOOM_MAX = 4;
/// The sizes + and - step through.
const ZOOM_STEPS = [0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1, 1.25, 1.5, 2, 3, 4];
/// The sizes the dropdown offers, after "Fit".
const ZOOM_CHOICES = [0.5, 0.75, 1, 1.5, 2, 4];

/// The scales the stage's picture is asked for at: few, so that the same
/// slide shown at nearly the same size is the same picture.
const STAGE_SCALES = [1, 1.25, 1.5, 2, 2.5, 3];
/// No picture is asked for with more pixels than this (2880 by 1620 for
/// a widescreen slide): past it a render takes over half a second, and
/// the slide is shown stretched from this instead.
const STAGE_MAX_PIXELS = 4.7e6;
/// The finest scale that is still quick to draw (under a fifth of a second
/// for a slide with a large picture on it). What is shown the moment
/// something changes -- the picture after an edit, the layers of a drag --
/// is drawn no finer than this; when the screen can show more, the sharp
/// picture follows once things have been still for a moment.
const QUICK_MAX_SCALE = 1.5;

/// The slide's real size in CSS pixels: 9,525 EMU to the pixel.
function slideRealPx() {
  return { w: slideCx / 9525, h: slideCy / 9525 };
}

/// How large the slide is being shown now, as a factor of its real size.
function shownZoom() {
  const w = $("canvasWrap").getBoundingClientRect().width;
  return w > 0 ? w / slideRealPx().w : 1;
}

/// The scale at which the slide's picture is as sharp as the screen can
/// show it at the size it has now: the smallest listed scale that gives
/// every screen pixel a picture pixel, within the limit on its size.
function wantedScale() {
  const real = slideRealPx();
  const need = shownZoom() * (window.devicePixelRatio || 1);
  const most = Math.sqrt(STAGE_MAX_PIXELS / Math.max(1, real.w * real.h));
  let best = STAGE_SCALES[0];
  for (const s of STAGE_SCALES) {
    if (s > most) break;
    best = s;
    if (s >= need) break;
  }
  return best;
}

/// The deck's own slide shape, for the stylesheet that fits it.
function sizeStage() {
  $("stage").style.setProperty("--slide-w", String(slideCx));
  $("stage").style.setProperty("--slide-h", String(slideCy));
  if (zoom !== null) $("stage").style.setProperty("--zoom-w", (slideRealPx().w * zoom) + "px");
}

/// Show the slide `z` times its real size, or fitted when `z` is null.
/// The point of the slide at `anchor` -- a place in the window; the middle
/// of the room when none is given -- stays where it is.
function setZoom(z, anchor) {
  if (slideCount === 0 || drag || marq) return;
  const view = $("stageView"), wrap = $("canvasWrap");
  const room = view.getBoundingClientRect();
  const at = anchor || { x: room.left + room.width / 2, y: room.top + room.height / 2 };
  const was = wrap.getBoundingClientRect();
  const fx = was.width > 0 ? (at.x - was.left) / was.width : 0.5;
  const fy = was.height > 0 ? (at.y - was.top) / was.height : 0.5;
  zoom = z === null ? null : Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, z));
  $("stage").classList.toggle("zoomed", zoom !== null);
  sizeStage();
  // Read back where the slide now is, and scroll the same point of it
  // under the same point of the window.
  const now = wrap.getBoundingClientRect();
  view.scrollLeft += now.left + fx * now.width - at.x;
  view.scrollTop += now.top + fy * now.height - at.y;
  paintZoom();
  stageResized();
}

/// One step larger (`way` 1) or smaller (-1) than the slide is shown now.
function zoomStep(way, anchor) {
  const now = shownZoom();
  const next = way > 0
    ? ZOOM_STEPS.find((s) => s > now * 1.02)
    : [...ZOOM_STEPS].reverse().find((s) => s < now / 1.02);
  if (next === undefined) {
    setStatus(way > 0 ? "That is as large as the slide is shown" : "That is as small as the slide is shown");
    return;
  }
  setZoom(next, anchor || zoomAnchor());
}

/// Where a zoom from the keys or the buttons holds still: the middle of
/// the selected shape when it is in view, else the middle of the room.
function zoomAnchor() {
  const el = selectedId ? $("overlay").querySelector(`.hit[data-id="${selectedId}"]`) : null;
  if (!el) return null;
  const r = el.getBoundingClientRect(), room = $("stageView").getBoundingClientRect();
  const x = r.left + r.width / 2, y = r.top + r.height / 2;
  const seen = x > room.left && x < room.right && y > room.top && y < room.bottom;
  return seen ? { x, y } : null;
}

/// What the dropdown between - and + says: "Fit", or the size in force.
function paintZoom() {
  setLabel($("zoomMenu"), zoom === null ? "Fit" : `${Math.round(zoom * 100)}%`);
}

/// The dropdown of sizes, with the one in force ticked.
function openZoomMenu() {
  const tick = (on) => (on ? "✓" : "");
  const items = [{ label: "Fit the window", ic: "zoomFit", hint: tick(zoom === null), run: () => setZoom(null) }];
  for (const z of ZOOM_CHOICES) {
    items.push({
      label: `${Math.round(z * 100)}%`, ic: z < 1 ? "zoomOut" : z > 1 ? "zoomIn" : "zoom",
      hint: tick(zoom !== null && Math.abs(zoom - z) < 0.005), run: () => setZoom(z, zoomAnchor()),
    });
  }
  openMenu($("zoomMenu"), items);
}

/// Ctrl with the wheel (and a pinch on a trackpad, which arrives as the
/// same thing): larger or smaller about the pointer.
function zoomWheel(e) {
  if (!(e.ctrlKey || e.metaKey) || slideCount === 0) return;
  // The browser's own zoom would resize the whole page instead.
  e.preventDefault();
  // A notch of a wheel is a hundred or so; a pinch comes in small steps.
  const k = Math.exp(-e.deltaY * (Math.abs(e.deltaY) < 50 ? 0.01 : 0.0015));
  setZoom(shownZoom() * k, { x: e.clientX, y: e.clientY });
}

let stageResizeTimer = null;

/// The slide is another size on screen (zoomed, or the window resized):
/// what is drawn in pixels over it is put right now, and a picture sharp
/// enough for the new size is asked for once the size has settled.
function stageResized() {
  if (slideCount === 0) return;
  paintOverlay();
  // Layers drawn for the old size would be softer or finer than the
  // picture they lie on.
  dropLift();
  clearTimeout(stageResizeTimer);
  stageResizeTimer = setTimeout(sharpenSlide, 160);
}

/// The room scrolled while a shape is held: the slide moved under the
/// pointer, so the drag is measured from where its start now is.
function stageScrolled() {
  const d = drag;
  if (!d || !d.rect) return;
  const r = $("overlay").getBoundingClientRect();
  const dx = r.left - d.rect.left, dy = r.top - d.rect.top;
  d.x0 += dx;
  d.y0 += dy;
  if (d.mode === "turn") { d.cx += dx; d.cy += dy; }
  d.rect = r;
}
