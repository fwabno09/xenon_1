// ---------------------------------------------------------------------------
// Main view
//
// A slide render is the *other* engine call that can take a visible amount of
// time -- the engine is a single `&mut self`, so a render issued while a
// verify (or four thumbnails) is in flight waits its turn. A static
// "rendering…" would leave exactly the working-vs-hung ambiguity the verify
// panel exists to abolish, so the wait is counted out loud. This is a
// client-side elapsed timer and says so: unlike the verify poll it is not a
// round trip to the server, because the server cannot answer a question
// about the deck while it is holding the engine to render this slide.
// ---------------------------------------------------------------------------
let slideSeq = 0;
let renderTicker = null;
let renderTickerSeq = -1;

function stopRenderTicker(seq) {
  if (seq !== undefined && seq !== renderTickerSeq) return;
  if (renderTicker !== null) { clearInterval(renderTicker); renderTicker = null; }
}

function startRenderTicker(seq, n, total) {
  stopRenderTicker();
  renderTickerSeq = seq;
  const t0 = performance.now();
  renderTicker = setInterval(() => {
    const secs = ((performance.now() - t0) / 1000).toFixed(1);
    setStatus(`Slide ${n} of ${total} \u2014 rendering (${secs} s)\u2026`);
  }, 250);
}

/// Show slide `n`. Turning to another slide puts away what belonged to the
/// one being left; drawing the same slide again (after an edit) changes
/// its picture and nothing else. `opts.turned` says the slide at `n` is a
/// different slide from the one that was there (the one before it was
/// deleted, say), and `opts.shapes === false` that the caller reads the
/// slide's shapes itself.
async function showSlide(n, opts) {
  if (cropping) finishCrop(true);
  if (slideCount === 0) return;
  const was = current;
  current = Math.max(0, Math.min(n, slideCount - 1));
  const movedSlide = was !== current || !!(opts && opts.turned);
  // Typing belongs to a shape on the slide being left: send it and put the
  // field away before anything about that slide is forgotten. (`stopTyping`
  // takes the field down at once; only the sending waits.)
  if (movedSlide && (typing || cellTyping)) stopTyping();
  // The stage's picture is drawn before any thumbnail: the engine draws
  // one picture at a time, and this is the one being looked at.
  holdThumbs();
  try {
    bringThumbIntoView(current);
    paintStrip();
    $("counter").textContent = `${current + 1} / ${slideCount}`;
    paintSlideControls();
    $("prevBtn").disabled = current === 0;
    $("nextBtn").disabled = current === slideCount - 1;
    if (movedSlide) leaveSlide(!(opts && opts.shapes === false));
    await drawSlide(!movedSlide);
  } finally {
    releaseThumbs();
  }
}

/// Scroll the strip just far enough that slide `n`'s row is in it.
function bringThumbIntoView(n) {
  const top = n * thumbH;
  const strip = $("strip");
  if (top < strip.scrollTop) strip.scrollTop = top;
  else if (top + thumbH > strip.scrollTop + strip.clientHeight) {
    strip.scrollTop = top + thumbH - strip.clientHeight;
  }
}

/// The shape tree belongs to a slide, so moving slides invalidates it and
/// any selection into it. Cleared at once rather than after the render, so
/// no stale outline is ever painted over a new slide.
function leaveSlide(readShapes) {
  slideShapes = [];
  shapesAsked = false;
  picked.clear();
  selectedId = null;
  selectedShape = null;
  selectedText = null;
  $("sel").hidden = true;
  $("overlay").replaceChildren();
  forgetProof();
  dropLift();
  hideLift();
  closePalette();
  closeMenu();
  syncBar();
  if (readShapes) loadShapes();
}

/// Ask the engine for the picture of the slide being shown and put it on
/// the stage. `refresh` is the SAME slide being drawn again, after an
/// edit, as against another slide being turned to: it says nothing in the
/// status line while it waits.
///
/// Either way the new picture takes the old one's place in a single step:
/// it is decoded before it is shown, and the old one stays up until then.
/// A slide used to fade up from nothing each time, which between two
/// slides is a flash of the empty stage -- a blink, on every turn.
///
/// **At the scale the screen can show.** A slide shown large, or on a
/// screen with several pixels to the point, wants a picture with more
/// pixels than its real size has (`wantedScale`). Up to the scale that is
/// still quick to draw (`QUICK_MAX_SCALE`) that picture is the only one
/// asked for. Past it, a picture at that scale is shown first, so that an
/// edit is seen at once, and the sharp one takes its place when things
/// have been still for a moment (`sharpenSlide`).
async function drawSlide(refresh) {
  const img = $("slide");
  const err = $("slideErr");
  err.style.display = "none";
  const quiet = refresh && !img.hidden && !!img.dataset.url;
  if (!quiet) setStatus(`Slide ${current + 1} of ${slideCount} \u2014 rendering\u2026`);

  // Fetched rather than assigned straight to img.src so a render error can
  // show the engine's real error-0.1 record instead of a broken-image icon.
  const seq = ++slideSeq;
  const t0 = performance.now();
  const want = wantedScale();
  const scale = Math.min(want, QUICK_MAX_SCALE);
  startRenderTicker(seq, current + 1, slideCount);
  try {
    const res = await fetch(`/api/slide?n=${current}&scale=${scale}`);
    if (seq !== slideSeq) return;
    if (!res.ok) {
      const detail = await res.text();
      if (seq !== slideSeq) return;
      img.hidden = true;
      $("canvasWrap").hidden = true;
      err.style.display = "block";
      err.textContent = detail;
      setStatus(`Slide ${current + 1} of ${slideCount} \u2014 could not be drawn`);
      return;
    }
    const url = URL.createObjectURL(await res.blob());
    if (seq !== slideSeq || !(await pictureReady(url, seq))) { URL.revokeObjectURL(url); return; }
    putSlidePicture(url, scale);
    // VV-REQ-10's round-trip target is \pending in the spec ("measured
    // Spike wk 12--13"), so this reports the real measurement rather than
    // asserting a budget -- on the status line's tooltip, where it does
    // not compete with the one fact a reader wants from a status line.
    const ms = Math.round(performance.now() - t0);
    lastRenderMs = ms;
    setStatus(`Slide ${current + 1} of ${slideCount}`);
    statusEl.title = `Rendered by the engine in ${ms} ms`;
    if (scale < want) {
      clearTimeout(stageResizeTimer);
      stageResizeTimer = setTimeout(sharpenSlide, 160);
    }
  } catch (e) {
    if (seq === slideSeq) setStatus("Could not draw the slide: " + e);
  } finally {
    // Only this render's own ticker: a newer one may already have
    // superseded us and started its own.
    stopRenderTicker(seq);
  }
}

/// Put a picture of the slide, drawn at `scale`, on the stage in place of
/// the one that is there.
function putSlidePicture(url, scale) {
  const img = $("slide");
  const old = img.dataset.url;
  img.dataset.url = url;
  img.dataset.scale = String(scale);
  img.src = url;
  // The old picture's address is given up once the new one is showing.
  if (old) img.addEventListener("load", () => URL.revokeObjectURL(old), { once: true });
  img.alt = `Slide ${current + 1}`;
  img.hidden = false;
  $("canvasWrap").hidden = false;
}

/// When the picture on the stage is coarser than the screen can show at
/// the size the slide now has -- it was zoomed, the window grew, or a
/// quick picture was shown first after an edit -- ask for the sharp one
/// and put it in the other's place. It is a picture of the same slide of
/// the same document or it is not shown.
async function sharpenSlide() {
  const img = $("slide");
  if (slideCount === 0 || presenting || img.hidden || !img.dataset.url) return;
  const want = wantedScale();
  if (want <= (Number(img.dataset.scale) || 1)) return;
  const seq = slideSeq, slide = current, rev = docRev;
  const still = () => seq === slideSeq && slide === current && rev === docRev;
  try {
    const res = await fetch(`/api/slide?n=${slide}&scale=${want}`);
    if (!res.ok || !still()) return;
    const url = URL.createObjectURL(await res.blob());
    if (!(await pictureReady(url, seq)) || !still()) { URL.revokeObjectURL(url); return; }
    putSlidePicture(url, want);
  } catch (e) { /* the picture on the stage stays */ }
}

/// Wait until the picture at `url` can be shown without a gap, and say
/// whether it is still the one wanted (`seq`).
///
/// With a limit: a page that is not being painted (a hidden pane, a
/// minimised window) may NEVER settle decode(), and everything after an
/// edit waits on this. An edit must not wait on a picture.
async function pictureReady(url, seq) {
  const ready = new Image();
  ready.src = url;
  try {
    await Promise.race([ready.decode(), new Promise((go) => setTimeout(go, 300))]);
  } catch (e) { /* shown anyway */ }
  return seq === slideSeq;
}
