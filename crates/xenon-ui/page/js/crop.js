// --- Cropping -----------------------------------------------------------------
//
// Double-click a picture (or press Crop) and the whole of it shows, faint,
// round the part its frame keeps. Pull the black marks on the corners and
// sides to cut it down or let more of it back in; drag the picture to slide
// it about inside the frame. Enter, Crop (now Done) or a click anywhere else
// keeps the crop; Esc puts it back as it was.
//
// All of it is worked in the picture's own axes, measured from the middle
// of the frame it had when the crop began -- so a turned picture crops
// along its own sides, and the part kept stays exactly where it is on the
// slide. One transaction writes the frame (`set_shape_transform`) and the
// crop (`set_picture_crop`) together.


/// A crop mark's words on a tile button.
function cropWord(el, word) {
  const name = el.querySelector(".tName");
  if (name) name.textContent = word;
  el.setAttribute("aria-label", word);
}

function cropLayer() {
  if (cropEl) return cropEl;
  cropEl = textNode("div", "cropStage", "");
  cropEl.hidden = true;
  const whole = textNode("div", "cropWhole", "");
  const win = textNode("div", "cropWin", "");
  const marks = textNode("div", "cropMarks", "");
  for (const holder of [whole, win]) {
    const img = document.createElement("img");
    img.alt = "";
    img.draggable = false;
    img.addEventListener("error", () => { img.hidden = true; });
    holder.append(img);
    holder.addEventListener("pointerdown", (e) => cropDown(e, "pan"));
    holder.addEventListener("dblclick", (e) => { e.stopPropagation(); finishCrop(true); });
  }
  HANDLE_AT.forEach(([hx, hy], i) => {
    const mark = textNode("span", "cropMark " + (hx && hy ? "corner" : "side " + (hx ? "v" : "h"))
      + (hx < 0 ? " l" : hx > 0 ? " r" : "") + (hy < 0 ? " t" : hy > 0 ? " b" : ""), "");
    mark.style.left = (50 + 50 * hx) + "%";
    mark.style.top = (50 + 50 * hy) + "%";
    mark.title = "Drag to crop";
    mark.addEventListener("pointerdown", (e) => cropDown(e, i));
    marks.append(mark);
  });
  cropEl.append(whole, win, marks);
  cropEl.addEventListener("click", (e) => e.stopPropagation());
  return cropEl;
}

/// Begin cropping one picture.
async function startCrop(id) {
  const s = slideShapes.find((x) => x.id === id);
  if (!s || s.kind !== "pic" || s.depth !== 0) return;
  if (cropping) {
    if (cropping.id === id) return;
    await finishCrop(true);
  }
  if (typing || cellTyping) stopTyping();
  if (selectedId !== id || picked.size !== 1) await selectShape(id);
  const it = boxOf(id);
  const now = slideShapes.find((x) => x.id === id);
  if (!it || !now || it.ext.cx <= 0 || it.ext.cy <= 0) return;
  const c = (now.info && now.info.crop) || { l: 0, t: 0, r: 0, b: 0 };
  const part = (v) => (v || 0) / 100000;
  const L = part(c.l), T = part(c.t), R = part(c.r), B = part(c.b);
  const fw = it.ext.cx, fh = it.ext.cy;
  const iw = fw / Math.max(0.001, 1 - L - R), ih = fh / Math.max(0.001, 1 - T - B);
  // A mirrored picture shows its image's left side on the right.
  const ix = -fw / 2 - (it.flipH ? R : L) * iw, iy = -fh / 2 - (it.flipV ? B : T) * ih;
  const img = { x0: ix, y0: iy, x1: ix + iw, y1: iy + ih };
  const win = { x0: -fw / 2, y0: -fh / 2, x1: fw / 2, y1: fh / 2 };
  cropping = { id, it, img, win, was: { img: { ...img }, win: { ...win } }, drag: null };
  const el = cropLayer();
  const url = `/api/picture/whole?id=${encodeURIComponent(id)}&at=${Date.now()}`;
  for (const im of el.querySelectorAll("img")) {
    im.hidden = false;
    im.src = url;
  }
  document.body.classList.add("cropping");
  closePops();
  paintOverlay();
  syncBar();
  setStatus("Cropping — drag the black marks to cut the picture down, drag the picture to move it inside. Enter keeps it, Esc puts it back.");
}

/// Where a box in the picture's own axes sits, as a share of its frame.
function cropPlace(el, r, fw, fh) {
  el.style.left = (100 * (r.x0 + fw / 2) / fw) + "%";
  el.style.top = (100 * (r.y0 + fh / 2) / fh) + "%";
  el.style.width = (100 * (r.x1 - r.x0) / fw) + "%";
  el.style.height = (100 * (r.y1 - r.y0) / fh) + "%";
}

function paintCrop() {
  const el = cropLayer();
  const k = cropping;
  if (!k || !slideShapes.some((x) => x.id === k.id)) {
    el.hidden = true;
    return;
  }
  el.hidden = false;
  const it = k.it, fw = it.ext.cx, fh = it.ext.cy;
  placeBox(el, it, false, false);
  const [whole, win, marks] = el.children;
  cropPlace(whole, k.img, fw, fh);
  cropPlace(win, k.win, fw, fh);
  cropPlace(marks, k.win, fw, fh);
  // The kept part's copy of the image, lined up with the faint one.
  const ww = k.win.x1 - k.win.x0, wh = k.win.y1 - k.win.y0;
  const inner = win.querySelector("img");
  inner.style.left = (100 * (k.img.x0 - k.win.x0) / ww) + "%";
  inner.style.top = (100 * (k.img.y0 - k.win.y0) / wh) + "%";
  inner.style.width = (100 * (k.img.x1 - k.img.x0) / ww) + "%";
  inner.style.height = (100 * (k.img.y1 - k.img.y0) / wh) + "%";
  const mirror = `scale(${it.flipH ? -1 : 1}, ${it.flipV ? -1 : 1})`;
  for (const im of el.querySelectorAll("img")) im.style.transform = mirror;
  // A window too small for every mark keeps the corners.
  const r = $("overlay").getBoundingClientRect();
  const w = ww / slideCx * r.width, h = wh / slideCy * r.height;
  [...marks.children].forEach((mark, i) => {
    const [hx, hy] = HANDLE_AT[i];
    mark.hidden = hx && hy ? false : hx ? h < 40 : w < 40;
    const way = Math.atan2(hx, -hy) * 180 / Math.PI + it.deg;
    const which = ((Math.round(way / 45) % 4) + 4) % 4;
    mark.style.cursor = ["ns", "nesw", "ew", "nwse"][which] + "-resize";
  });
}

/// Take hold of a mark (its index in HANDLE_AT) or of the picture ("pan").
function cropDown(e, which) {
  if (e.button !== 0 || !cropping) return;
  e.preventDefault();
  e.stopPropagation();
  hitPress = true;
  const box = $("overlay").getBoundingClientRect();
  cropping.drag = {
    which, x0: e.clientX, y0: e.clientY, w: box.width, h: box.height,
    img: { ...cropping.img }, win: { ...cropping.win },
  };
}

function cropMove(e) {
  const k = cropping, d = k.drag;
  if (d.w <= 0 || d.h <= 0) return;
  const p = turned((e.clientX - d.x0) / d.w * slideCx, (e.clientY - d.y0) / d.h * slideCy, -k.it.deg);
  const fit = (v, lo, hi) => (lo > hi ? (lo + hi) / 2 : Math.min(hi, Math.max(lo, v)));
  if (d.which === "pan") {
    // The picture slides, the window stays: as far as the picture still
    // covers the window (or, where it never did, no further out than it was).
    const span = (a0, a1, w0, w1) => [Math.min(0, w1 - a1), Math.max(0, w0 - a0)];
    const [xl, xh] = span(d.img.x0, d.img.x1, d.win.x0, d.win.x1);
    const [yl, yh] = span(d.img.y0, d.img.y1, d.win.y0, d.win.y1);
    const mx = fit(p.x, xl, xh), my = fit(p.y, yl, yh);
    k.img = { x0: d.img.x0 + mx, x1: d.img.x1 + mx, y0: d.img.y0 + my, y1: d.img.y1 + my };
  } else {
    const [hx, hy] = HANDLE_AT[d.which];
    const least = Math.min(slideCx / 100, (d.win.x1 - d.win.x0), (d.win.y1 - d.win.y0));
    // Out to the picture's own edge, and no further -- unless the frame
    // already reached past it when the crop began.
    const was = k.was.win;
    const lim = {
      x0: Math.min(d.img.x0, was.x0), x1: Math.max(d.img.x1, was.x1),
      y0: Math.min(d.img.y0, was.y0), y1: Math.max(d.img.y1, was.y1),
    };
    const w = { ...d.win };
    if (hx < 0) w.x0 = fit(d.win.x0 + p.x, lim.x0, w.x1 - least);
    if (hx > 0) w.x1 = fit(d.win.x1 + p.x, w.x0 + least, lim.x1);
    if (hy < 0) w.y0 = fit(d.win.y0 + p.y, lim.y0, w.y1 - least);
    if (hy > 0) w.y1 = fit(d.win.y1 + p.y, w.y0 + least, lim.y1);
    k.win = w;
  }
  paintCrop();
}

/// Esc while a mark or the picture is held: back to where it was taken.
function cropCancelDrag() {
  const k = cropping;
  if (!k || !k.drag) return;
  k.img = k.drag.img;
  k.win = k.drag.win;
  k.drag = null;
  setTimeout(() => { hitPress = false; }, 0);
  paintCrop();
}

/// The whole picture again: the window opened out to every edge of it.
function uncropAll() {
  if (!cropping) return;
  cropping.win = { ...cropping.img };
  paintCrop();
  setStatus("The whole picture is in the frame — Enter keeps it, or pull the marks in again.");
}

/// Leave cropping: `keep` writes what the crop now is, otherwise the
/// picture stays as it was.
async function finishCrop(keep) {
  const k = cropping;
  if (!k) return;
  cropping = null;
  document.body.classList.remove("cropping");
  if (cropEl) cropEl.hidden = true;
  const near = (a, b) => ["x0", "y0", "x1", "y1"].every((key) => Math.abs(a[key] - b[key]) < 0.5);
  if (!keep || (near(k.img, k.was.img) && near(k.win, k.was.win))) {
    paintOverlay();
    syncBar();
    setStatus(keep ? "Crop unchanged" : "Crop put back as it was");
    return;
  }
  const { it, img, win } = k;
  const iw = img.x1 - img.x0, ih = img.y1 - img.y0;
  // Each side's share of the image, from its own edge inward.
  const share = (v) => {
    const n = Math.round(v * 100000);
    return Math.abs(n) <= 2 ? 0 : n;
  };
  const fromL = (win.x0 - img.x0) / iw, fromR = (img.x1 - win.x1) / iw;
  const fromT = (win.y0 - img.y0) / ih, fromB = (img.y1 - win.y1) / ih;
  const crop = {
    l: share(it.flipH ? fromR : fromL), r: share(it.flipH ? fromL : fromR),
    t: share(it.flipV ? fromB : fromT), b: share(it.flipV ? fromT : fromB),
  };
  // The frame is the window: its middle, turned back onto the slide.
  const cx = win.x1 - win.x0, cy = win.y1 - win.y0;
  const mid = turned((win.x0 + win.x1) / 2, (win.y0 + win.y1) / 2, it.deg);
  const c0 = centreOf(it);
  const box = { ...it, off: { x: c0.x + mid.x - cx / 2, y: c0.y + mid.y - cy / 2 }, ext: { cx, cy } };
  const ops = [reshapeOp(box), { set_picture_crop: { target: it.id, ...crop } }];
  // Shown cropped straight away; put back if the engine will not have it.
  const s = slideShapes.find((x) => x.id === it.id);
  const x = s && s.info && s.info.xfrm;
  const before = x ? { xfrm: { ...x }, crop: s.info.crop } : null;
  if (x) {
    Object.assign(x, { off: { x: box.off.x, y: box.off.y }, ext: { cx, cy } });
    s.info.crop = crop;
  }
  paintOverlay();
  syncBar();
  if (await postEdit({ ops }, "set_picture_crop")) setStatus("Picture cropped");
  else if (before) {
    Object.assign(x, before.xfrm);
    s.info.crop = before.crop;
    paintOverlay();
  }
}

