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

async function showSlide(n) {
  if (cropping) finishCrop(true);
  if (slideCount === 0) return;
  const was = current;
  current = Math.max(0, Math.min(n, slideCount - 1));
  const movedSlide = was !== current;
  // Typing belongs to a shape on the slide being left: send it and put the
  // field away before anything about that slide is forgotten. (`stopTyping`
  // takes the field down at once; only the sending waits.)
  if (movedSlide && typing) stopTyping();

  const top = current * thumbH;
  const strip = $("strip");
  if (top < strip.scrollTop) strip.scrollTop = top;
  else if (top + thumbH > strip.scrollTop + strip.clientHeight) {
    strip.scrollTop = top + thumbH - strip.clientHeight;
  }
  paintStrip();

  $("counter").textContent = `${current + 1} / ${slideCount}`;
  paintSlideControls();
  $("prevBtn").disabled = current === 0;
  $("nextBtn").disabled = current === slideCount - 1;

  // The shape tree belongs to a slide, so moving slides invalidates it and
  // any selection into it. Cleared synchronously here rather than after the
  // render, so no stale outline is ever painted over a new slide.
  if (movedSlide) {
    slideShapes = [];
    shapesAsked = false;
    picked.clear();
    selectedId = null;
    selectedShape = null;
    selectedText = null;
    $("sel").hidden = true;
    $("overlay").replaceChildren();
    forgetProof();
    closePalette();
    closeMenu();
    syncBar();
    loadShapes();
  }

  const img = $("slide");
  const err = $("slideErr");
  err.style.display = "none";
  // The SAME slide being drawn again -- after an edit -- as against a
  // different slide being turned to. The first must not look like the
  // second: no "rendering" notice, no fade, the new picture simply in the
  // old one's place.
  const refresh = !movedSlide && !img.hidden && !!img.dataset.url;
  if (!refresh) setStatus(`Slide ${current + 1} of ${slideCount} \u2014 rendering\u2026`);

  // Fetched rather than assigned straight to img.src so a render error can
  // show the engine's real error-0.1 record instead of a broken-image icon.
  const seq = ++slideSeq;
  const t0 = performance.now();
  startRenderTicker(seq, current + 1, slideCount);
  try {
    const res = await fetch(`/api/slide?n=${current}&scale=1`);
    if (seq !== slideSeq) return;
    if (!res.ok) {
      const detail = await res.text();
      img.hidden = true;
      err.style.display = "block";
      err.textContent = detail;
      setStatus(`Slide ${current + 1} of ${slideCount} \u2014 could not be drawn`);
      return;
    }
    const blob = await res.blob();
    if (seq !== slideSeq) return;
    const url = URL.createObjectURL(blob);
    const old = img.dataset.url;
    if (refresh) {
      // Decoded before it is shown, so that the new picture takes the old
      // one's place in a single step. The old picture stays up meanwhile.
      const ready = new Image();
      ready.src = url;
      // With a limit: a page that is not being painted (a hidden pane, a
      // minimised window) may NEVER settle decode(), and everything after
      // an edit waits on this. An edit must not wait on a picture.
      try {
        await Promise.race([ready.decode(), new Promise((go) => setTimeout(go, 300))]);
      } catch (e) { /* shown anyway */ }
      if (seq !== slideSeq) { URL.revokeObjectURL(url); return; }
    }
    img.dataset.url = url;
    img.src = url;
    // The old picture's address is given up once the new one is showing.
    if (old) img.addEventListener("load", () => URL.revokeObjectURL(old), { once: true });
    img.alt = `Slide ${current + 1}`;
    img.hidden = false;
    $("canvasWrap").hidden = false;
    if (!refresh) {
      // Restart the fade-up, for a slide that was turned to. A CSS
      // animation runs once per element, and this <img> is reused for
      // every slide, so swapping `src` alone would animate the first
      // slide and nothing after it. Removing the class, forcing a reflow
      // by reading a layout property, then re-adding it is the one way to
      // retrigger without recreating the element.
      //
      // NOT after an edit: the slide fading up again every time something
      // on it was changed is the blink that was reported.
      img.classList.remove("in");
      void img.offsetWidth;
      img.classList.add("in");
    }
    // VV-REQ-10's round-trip target is \pending in the spec ("measured
    // Spike wk 12--13"), so this reports the real measurement rather than
    // asserting a budget.
    // The round-trip time is still measured and still available -- on
    // the status line's tooltip, where it does not compete with the
    // one fact a reader wants from a status line.
    const ms = Math.round(performance.now() - t0);
    setStatus(`Slide ${current + 1} of ${slideCount}`);
    statusEl.title = `Rendered by the engine in ${ms} ms`;
  } catch (e) {
    setStatus("Could not draw the slide: " + e);
  } finally {
    // Only this render's own ticker: a newer showSlide may already have
    // superseded us and started its own.
    stopRenderTicker(seq);
  }
}

