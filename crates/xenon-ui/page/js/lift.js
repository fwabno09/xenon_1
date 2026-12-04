// --- The slide in layers: a held shape follows the pointer --------------------
//
// While a shape was dragged, only its outline moved: the shape itself
// stayed where it was until it was let go and the engine had drawn the
// slide again. Now the engine hands the page the slide taken apart
// (`/api/lift`): the slide WITHOUT the shapes being held, those shapes by
// themselves, and -- when something lies over them -- that by itself too.
// The page lays the three one over another and moves the middle one with
// the pointer, so what is seen moving is the engine's own drawing of the
// shape, at every frame.
//
// A shape being RESIZED cannot be shown by stretching a picture of it (its
// text would stretch with it), so for that the engine is asked what the
// slide would look like (`/api/preview`), as fast as it can answer, and
// each answer is shown as it arrives.
//
// **Every pixel is still the engine's (VV-INV-1).** The layers and the
// previews are engine renders, shown verbatim; the page moves one, and
// draws none. And they are shown only while the pointer is down and until
// the engine's render of the finished edit is on the stage.
// ---------------------------------------------------------------------------

/// Counts every change to the document this page knows of. Layers and
/// previews are pictures of the document at one count, and are thrown
/// away when it moves on.
let docRev = 0;
/// The layers asked for or held: `{sig, rev, slide, ids, state, urls,
/// box, over}` with `state` one of "asked", "ready", "failed".
let lift = null;
/// The layers on the stage now. Usually `lift`; not when newer layers
/// were asked for while these were still being shown, and these are the
/// ones whose pictures must then be kept until they come off.
let liftOnStage = null;
let liftTimer = null;
/// How long the stage's last picture took the engine, in milliseconds:
/// layers are not fetched ahead of need on a slide that is slow to draw.
let lastRenderMs = 0;
/// The preview being asked for while a shape is resized.
const preview = { busy: false, want: null, shown: null, url: null, seq: 0 };

/// The scale the layers of a drag are drawn at: the scale the stage's own
/// picture is wanted at, so that picking a shape up does not change how
/// sharp the slide looks -- up to the scale that is still quick to draw,
/// which is also the scale of the picture shown the moment the shape is
/// let go, so that letting go changes nothing either.
function liftScale() {
  return Math.min(wantedScale(), QUICK_MAX_SCALE);
}

/// The top-level shapes drawn over ALL of `ids`: everything later in the
/// drawing order than the last of them. They go in a layer of their own
/// over the held shapes, so that a shape dragged under another is seen to
/// go under it -- which is where it will be when it is let go.
///
/// A shape that is see-through is left where it is, under the held ones:
/// its layer could only show it solid, and a shape dragged beneath it
/// would vanish when in truth it shows through.
function shapesOver(ids) {
  const mine = new Set(ids);
  const tops = slideShapes.filter((s) => s.depth === 0);
  let last = -1;
  tops.forEach((s, i) => { if (mine.has(s.id)) last = i; });
  const seeThrough = (s) => {
    const fill = s.info && s.info.fill && s.info.fill.resolved;
    return !!fill && Number.isFinite(fill.alpha) && fill.alpha < 255;
  };
  return tops.slice(last + 1)
    .filter((s) => s.info && s.info.xfrm && !s.info.hidden && !seeThrough(s))
    .map((s) => s.id);
}

function freeLift(held) {
  if (!held || !held.urls) return;
  for (const url of Object.values(held.urls)) if (url) URL.revokeObjectURL(url);
  held.urls = null;
}

/// Forget the layers: the document moved on, or another slide is shown.
function dropLift() {
  clearTimeout(liftTimer);
  if (lift !== liftOnStage) freeLift(lift);
  lift = null;
}

function liftShowing() { return !$("liftLayer").hidden; }

/// One layer's picture, ready to show (decoded), or null.
async function liftPicture(key, layer) {
  const res = await fetch(`/api/lift/png?key=${encodeURIComponent(key)}&layer=${layer}`);
  if (!res.ok) return null;
  const url = URL.createObjectURL(await res.blob());
  const ready = new Image();
  ready.src = url;
  try {
    await Promise.race([ready.decode(), new Promise((go) => setTimeout(go, 300))]);
  } catch (e) { /* shown anyway */ }
  return url;
}

/// Ask the engine for the slide taken apart round the shapes `ids`.
async function wantLift(asked) {
  // Not while the arrow keys are moving shapes: their run is being shown
  // with the layers it began with.
  if (slideCount === 0 || asked.length === 0 || typing || cellTyping || cropping || nudgeRun.busy) return;
  // In one order, whoever asks: the pointer resting on a shape and the
  // press that follows are asking for the same thing.
  const ids = [...asked].sort();
  const over = shapesOver(ids);
  const scale = liftScale();
  const sig = `${docRev}|${current}|${scale}|${ids.join(",")}|${over.join(",")}`;
  if (lift && lift.sig === sig) return;
  if (lift !== liftOnStage) freeLift(lift);
  const mine = lift = { sig, rev: docRev, slide: current, ids: [...ids], state: "asked", urls: null, box: null, over: null };
  try {
    const res = await fetch(`/api/lift?n=${mine.slide}&scale=${scale}&ids=${ids.join(",")}&above=${over.join(",")}`);
    if (!res.ok) throw new Error(await res.text());
    const meta = await res.json();
    // A shape that draws nothing has nothing to follow the pointer.
    if (!meta.lifted || !(meta.width > 0)) throw new Error("nothing drawn");
    const [back, held, above] = await Promise.all([
      liftPicture(meta.key, "backdrop"),
      liftPicture(meta.key, "lifted"),
      meta.above ? liftPicture(meta.key, "above") : null,
    ]);
    mine.urls = { back, held, above };
    if (!back || !held || (meta.above && !above)) throw new Error("a layer is missing");
    if (lift !== mine || mine.rev !== docRev || mine.slide !== current) { freeLift(mine); return; }
    const pct = (b) => ({ x: 100 * b.x / meta.width, y: 100 * b.y / meta.height, w: 100 * b.w / meta.width, h: 100 * b.h / meta.height });
    mine.box = pct(meta.lifted);
    mine.over = meta.above ? pct(meta.above) : null;
    mine.state = "ready";
    // A drag already under way takes its shape up at once.
    if (drag && drag.moved) paintLift(drag);
  } catch (e) {
    freeLift(mine);
    mine.state = "failed";
  }
}

/// Fetch the layers for the selection a little ahead of need, so that a
/// drag starting on it has them from its first movement. Not on a slide
/// the engine is slow to draw: there they are fetched when a drag starts.
function scheduleLift() {
  clearTimeout(liftTimer);
  if (lastRenderMs > 350) return;
  liftTimer = setTimeout(() => {
    if (drag || marq || typing || cellTyping || cropping || presenting) return;
    const ids = slideShapes.filter((s) => s.depth === 0 && picked.has(s.id)).map((s) => s.id);
    if (ids.length) wantLift(ids);
  }, 220);
}

/// The pointer has come to rest on a shape: the slide is taken apart
/// round it now, so that if it is pressed and dragged the shape follows
/// from the first movement instead of catching up a moment later.
function hoverLift(id) {
  clearTimeout(liftTimer);
  if (lastRenderMs > 350 || drag || marq || typing || cellTyping || cropping || drawKind) return;
  liftTimer = setTimeout(() => {
    if (drag || marq || typing || cellTyping || cropping || presenting) return;
    const together = picked.has(id) && picked.size > 1;
    wantLift(together ? slideShapes.filter((s) => s.depth === 0 && picked.has(s.id)).map((s) => s.id) : [id]);
  }, 90);
}

/// Whether drag `d` can be shown by moving the held shapes' own picture:
/// any move, a turn, and the resizing of a picture (which is its picture
/// at another size). Anything else that changes a shape is previewed.
function liftFits(d) {
  if (!lift || lift.state !== "ready" || lift.rev !== docRev || lift.slide !== current) return false;
  if (d.items.length !== lift.ids.length || !d.items.every((it) => lift.ids.includes(it.id))) return false;
  if (!d.mode || d.mode === "turn") return true;
  return d.mode === "size" && d.items[0].kind === "pic";
}

function placeLayer(el, box) {
  el.style.left = box.x + "%";
  el.style.top = box.y + "%";
  el.style.width = box.w + "%";
  el.style.height = box.h + "%";
}

/// Put the layers on the stage, each where the slide has it.
function showLift() {
  if (liftShowing() && $("liftLayer").dataset.sig === lift.sig) return;
  const held = $("liftHeld"), above = $("liftAbove");
  $("liftBack").src = lift.urls.back;
  held.src = lift.urls.held;
  held.hidden = false;
  held.style.transform = "";
  placeLayer(held, lift.box);
  above.hidden = !lift.over;
  if (lift.over) {
    above.src = lift.urls.above;
    placeLayer(above, lift.over);
  }
  $("liftLayer").dataset.sig = lift.sig;
  $("liftLayer").hidden = false;
  const was = liftOnStage;
  liftOnStage = lift;
  if (was && was !== lift) freeLift(was);
}

/// Take the layers off the stage: the engine's picture of the slide as it
/// now is shows again.
function hideLift() {
  preview.seq++;
  preview.want = null;
  const layer = $("liftLayer");
  if (layer.hidden) return;
  layer.hidden = true;
  delete layer.dataset.sig;
  for (const id of ["liftBack", "liftHeld", "liftAbove"]) $(id).removeAttribute("src");
  if (preview.url) { URL.revokeObjectURL(preview.url); preview.url = null; }
  preview.shown = null;
  // Layers that outlived the document they were of, or were replaced
  // while they were on the stage, were only being kept for as long as
  // they were shown.
  const was = liftOnStage;
  liftOnStage = null;
  if (was && was !== lift) freeLift(was);
  if (lift && lift.rev !== docRev) { freeLift(lift); lift = null; }
}

/// Show drag `d` where it has got to: by moving the held shapes' picture
/// when that shows it truly, by asking the engine otherwise.
function paintLift(d) {
  if (!d || !d.moved || d.toggle) return;
  if (!liftFits(d)) {
    if (d.mode === "size" || d.mode === "end") previewDrag(d);
    // No layers of the slide as it is now (the last edit has only just
    // landed, say): they are asked for, and the shape is taken up when
    // they come. Asking again for what is already asked for is nothing.
    else wantLift(d.items.map((it) => it.id));
    return;
  }
  showLift();
  const px = (emu, across) => emu / (across ? slideCx : slideCy) * (across ? d.w : d.h);
  const held = $("liftHeld");
  // Several shapes only ever move together.
  if (d.items.length > 1 || !d.mode) {
    held.style.transformOrigin = "0 0";
    held.style.transform = `translate(${px(d.dx, true)}px, ${px(d.dy, false)}px)`;
    return;
  }
  // One shape, turned or resized about its own middle: where a point of
  // it goes is its new middle, plus the point turned back to upright,
  // stretched, and turned to the new angle.
  const was = d.items[0], now = draggedBox(was, d);
  const c0 = centreOf(was), c1 = centreOf(now);
  const kx = was.ext.cx > 0 ? now.ext.cx / was.ext.cx : 1, ky = was.ext.cy > 0 ? now.ext.cy / was.ext.cy : 1;
  const ox = px(c0.x, true) - lift.box.x / 100 * d.w, oy = px(c0.y, false) - lift.box.y / 100 * d.h;
  held.style.transformOrigin = `${ox}px ${oy}px`;
  held.style.transform = `translate(${px(c1.x - c0.x, true)}px, ${px(c1.y - c0.y, false)}px) `
    + `rotate(${now.deg}deg) scale(${kx}, ${ky}) rotate(${-was.deg}deg)`;
}

/// The transaction that would leave drag `d`'s shapes where it has them.
function dragOps(d) {
  return d.items.map((it) => draggedBox(it, d)).map((it) => (d.mode ? reshapeOp(it) : moveOp(it.id, it.off, it.ext)));
}

/// Ask the engine what the slide looks like with drag `d` where it is
/// now. One question at a time: while one is out, the newest place the
/// drag has reached is what is asked next, and the places between are
/// never asked about.
function previewDrag(d) {
  const body = JSON.stringify({ ops: dragOps(d) });
  if (body === preview.shown) return;
  preview.want = body;
  pumpPreview();
}

async function pumpPreview() {
  if (preview.busy || preview.want === null) return;
  const body = preview.want;
  preview.want = null;
  preview.busy = true;
  const seq = preview.seq, rev = docRev, slide = current;
  try {
    const res = await fetch(`/api/preview?n=${slide}`, { method: "POST", body });
    if (res.ok && seq === preview.seq && rev === docRev && slide === current) {
      const url = URL.createObjectURL(await res.blob());
      if (seq === preview.seq && rev === docRev) showPreview(url, body);
      else URL.revokeObjectURL(url);
    }
  } catch (e) { /* the outline still shows where the shape is going */ }
  preview.busy = false;
  if (preview.want !== null && seq === preview.seq) pumpPreview();
}

/// Put one preview on the stage, in the last one's place.
function showPreview(url, body) {
  const back = $("liftBack");
  const old = preview.url;
  preview.url = url;
  preview.shown = body;
  back.src = url;
  if (old) back.addEventListener("load", () => URL.revokeObjectURL(old), { once: true });
  $("liftHeld").hidden = true;
  $("liftAbove").hidden = true;
  $("liftLayer").dataset.sig = "preview";
  $("liftLayer").hidden = false;
}
