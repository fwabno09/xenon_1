// ---------------------------------------------------------------------------
// Slide strip: virtualized (VV-REQ-10 "slide strip virtualized"), with the
// thumbnail fan-out capped at four in flight.
//
// The strip is a scroll container of uniform-height rows, so only the rows
// intersecting the viewport (plus a small overscan) are ever in the DOM. A
// 500-slide deck therefore costs ~10 buttons, not 500.
// ---------------------------------------------------------------------------
function measureThumb() {
  const usable = Math.max(60, $("strip").clientWidth - 20 - 4);
  // The image box is sized from the deck's OWN p:sldSz, reported by
  // /api/deck from Engine::slide_size_emu -- not a guessed 16:9 -- so the
  // reserved row height matches what the engine will actually return.
  const imgH = Math.round(usable * (slideCy / slideCx));
  thumbH = imgH + 18 + 10;
}

/// Make `kids` the children of `parent`, touching only what is not already
/// in its place. Replacing the lot takes out and puts back every element
/// that was staying, which restarts its animations and repaints its
/// picture -- on a strip of thumbnails, a flicker.
function setChildren(parent, kids) {
  const keep = new Set(kids);
  for (const el of [...parent.children]) if (!keep.has(el)) el.remove();
  kids.forEach((kid, j) => {
    if (parent.children[j] !== kid) parent.insertBefore(kid, parent.children[j] || null);
  });
}

function paintStrip() {
  const strip = $("strip");
  const win = $("stripWin");
  $("stripSpacer").style.height = (slideCount * thumbH) + "px";
  if (slideCount === 0) { win.replaceChildren(); return; }

  const first = Math.max(0, Math.floor(strip.scrollTop / thumbH) - 3);
  const last = Math.min(slideCount, Math.ceil((strip.scrollTop + strip.clientHeight) / thumbH) + 3);
  win.style.transform = `translateY(${first * thumbH}px)`;

  // A slide's row is the SAME element from one repaint to the next and
  // keeps the picture it has. The rows used to be rebuilt on every
  // repaint, and a repaint follows every edit: each time, every thumbnail
  // went blank and faded back in -- "all of the slides on the left blink".
  const had = new Map();
  for (const el of win.children) had.set(el.dataset.n, el);
  const kids = [];
  for (let i = first; i < last; i++) kids.push(makeThumb(i, had.get(String(i))));
  setChildren(win, kids);
  pumpThumbs();
}

/// The strip's row for slide `i`: `old` brought up to date when there is
/// one, a new row otherwise.
function makeThumb(i, old) {
  const btn = old || document.createElement("button");
  if (!old) {
    btn.dataset.n = String(i);
    btn.append(textNode("div", "box"), textNode("div", "n", ""));
    btn.addEventListener("click", () => showSlide(i));
  }
  const flags = slideFlags[i];
  const cut = !!(clip && clip.cut && clip.kind === "slide" && flags && flags.id === clip.id);
  const dragged = !!(stripDrag && stripDrag.on && stripDrag.from === i);
  btn.className = "thumb" + (flags && flags.hidden ? " hiddenSlide" : "") + (cut ? " cut" : "")
    + (dragged ? " dragging" : "");
  btn.style.height = (thumbH - 10) + "px";
  btn.setAttribute("aria-current", i === current ? "true" : "false");

  const box = btn.querySelector(".box");
  box.style.height = (thumbH - 28) + "px";
  const cached = thumbCache.get(i);
  const img = box.querySelector("img");
  if (cached) {
    if (!img) box.replaceChildren(thumbImage(cached, i, true));
    else if (img.dataset.url !== cached) showThumb(img, cached);
  } else if (!box.querySelector(".pending")) {
    // No picture of this slide is held: a new deck, or the slides were
    // added to, removed or reordered, so that a picture left here would be
    // a picture of some other slide.
    box.replaceChildren(textNode("div", "pending", "\u2026"));
  }
  if (!cached || thumbStale.has(i)) requestThumb(i);

  const label = flags && flags.name ? `${i + 1} \u00b7 ${flags.name}` : String(i + 1);
  const n = btn.querySelector(".n");
  if (n.textContent !== label) n.textContent = label;
  const tag = btn.querySelector(".hiddenTag");
  if (flags && flags.hidden) {
    if (!tag) {
      const mark = textNode("span", "hiddenTag", "");
      mark.append(icon("eyeOff"), "hidden");
      btn.append(mark);
    }
    btn.title = `Slide ${i + 1} is hidden: skipped when presenting`;
  } else {
    if (tag) tag.remove();
    btn.removeAttribute("title");
  }
  return btn;
}

// VV-INV-1: the only thing that ever becomes an <img> src is a blob of
// /api/slide bytes, which are Engine::render_png output verbatim.
//
// `fresh` marks a picture arriving where there was none, which fades in so
// that a strip filling up reads as filling up. A picture that takes
// another's place (`showThumb`) does not fade: that is what a blink is.
function thumbImage(url, i, fresh) {
  const img = document.createElement("img");
  img.src = url;
  img.dataset.url = url;
  img.alt = `Slide ${i + 1}`;
  if (fresh) {
    img.className = "fresh";
    // Once only: an element put back into the page would play it again.
    img.addEventListener("animationend", () => img.classList.remove("fresh"), { once: true });
  }
  return img;
}

/// Put a newer picture into a thumbnail that is already showing one. The
/// browser keeps the old picture on screen until the new one has loaded,
/// so the row is never empty in between.
function showThumb(img, url) {
  img.classList.remove("fresh");
  img.dataset.url = url;
  img.src = url;
}

function thumbButton(i) {
  return $("stripWin").querySelector(`.thumb[data-n="${i}"]`);
}

function requestThumb(i) {
  const held = thumbCache.has(i) && !thumbStale.has(i);
  if (held || thumbInFlight.has(i) || thumbQueue.includes(i)) return;
  thumbQueue.push(i);
  pumpThumbs();
}

/// Thumbnails wait until `releaseThumbs`: the stage's own picture is about
/// to be asked for, and it is drawn first.
function holdThumbs() { thumbHeld++; }

function releaseThumbs() {
  thumbHeld = Math.max(0, thumbHeld - 1);
  pumpThumbs();
}

function pumpThumbs() {
  if (thumbHeld > 0) return;
  while (thumbActive < THUMB_CONCURRENCY && thumbQueue.length > 0) {
    const i = thumbQueue.shift();
    if ((thumbCache.has(i) && !thumbStale.has(i)) || thumbInFlight.has(i)) continue;
    // SPEC-09's "cancel scroll-abandoned thumbnails": a slide that has
    // scrolled out of the rendered window before its turn came up is
    // dropped rather than paid for.
    if (!thumbButton(i)) continue;

    thumbActive++;
    thumbInFlight.add(i);
    // What this request is a picture OF: this deck, and this slide as it
    // stood when the request was made.
    const gen = thumbGen;
    const ver = thumbVer.get(i) || 0;
    fetch(`/api/slide?n=${i}&scale=0.28`)
      .then(async (res) => {
        if (!res.ok) throw new Error(await res.text());
        const url = URL.createObjectURL(await res.blob());
        // Every picture was dropped while this one was being drawn (another
        // deck, or the slides were reordered): it is a picture of nothing
        // this strip still shows.
        if (gen !== thumbGen) { URL.revokeObjectURL(url); return; }
        const old = thumbCache.get(i);
        thumbCache.set(i, url);
        // Drawn before the slide's latest edit? It is still newer than
        // what is showing, so it is shown -- and asked for again below.
        if ((thumbVer.get(i) || 0) === ver) thumbStale.delete(i);
        else thumbStale.add(i);
        const box = thumbButton(i) && thumbButton(i).querySelector(".box");
        const img = box && box.querySelector("img");
        if (img) showThumb(img, url);
        else if (box) box.replaceChildren(thumbImage(url, i, true));
        // The old picture's address is given up once nothing is showing it.
        if (old && img) img.addEventListener("load", () => URL.revokeObjectURL(old), { once: true });
        else if (old) URL.revokeObjectURL(old);
      })
      .catch(() => {
        if (gen !== thumbGen) return;
        const box = thumbButton(i) && thumbButton(i).querySelector(".box");
        // Never a viewer-drawn substitute image -- that is the second
        // rendering path VV-INV-1 forbids. Text, saying what happened.
        // A picture that is already there stays: an old picture of the
        // slide is still the engine's, and better than none.
        if (box && !box.querySelector("img")) box.replaceChildren(textNode("div", "failed", "render failed"));
      })
      .finally(() => {
        thumbActive--;
        thumbInFlight.delete(i);
        if (gen === thumbGen && thumbStale.has(i)) requestThumb(i);
        pumpThumbs();
      });
  }
}

