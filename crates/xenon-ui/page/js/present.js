// ===========================================================================
// Presentation mode.
//
// The same engine PNGs the stage shows, on black, at the display's own size.
// Nothing is re-drawn, re-scaled by the page, or composited -- the <img> does
// the fitting, so what is on screen is still exactly Engine::render_png
// output, which is the whole of VV-INV-1's requirement.
//
// Requests scale=1 and lets the browser fit; asking the engine for a
// display-sized raster would mean a fresh render on every window resize and
// on every monitor, defeating the cache the server just gained.
// ===========================================================================
let presenting = false;
let presentAt = 0;
let uiTimer = null;
/// The slide actually on screen, which `presentAt` runs ahead of while the
/// next one is fetched; -1 before the first is shown.
let shownAt = -1;
let presentSeq = 0;
let swapSeq = 0;
let advanceTimer = null;
let running = [];

/// ECMA names three speeds and no durations; these are close to what
/// PowerPoint plays for each.
const TRANSITION_MS = { fast: 500, medium: 750, slow: 1000 };
/// A single black pixel, stretched over the screen as the "slide" the
/// first one replaces: PowerPoint plays the opening slide's transition
/// out of black.
const BLACK_PIXEL = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";

/// Fullscreen, requested but never waited on.
///
/// **Awaiting it was a real bug, not a theoretical one.** `requestFullscreen`
/// can be refused (no user gesture, an iframe without `allow="fullscreen"`,
/// a policy that blocks it) -- and in some embeddings the promise it returns
/// simply never settles. An `await` in front of it therefore did not
/// degrade to "no fullscreen"; it stopped `presentShow` from ever running,
/// leaving presentation mode as a black rectangle with no slide in it.
/// Presentation must not depend on a decoration, so the request is fired
/// and its outcome ignored either way.
function tryFullscreen(on) {
  try {
    const p = on
      ? document.documentElement.requestFullscreen()
      : (document.fullscreenElement ? document.exitFullscreen() : null);
    if (p && typeof p.catch === "function") p.catch(() => {});
  } catch (e) { /* refused; the overlay covers the page regardless */ }
}

/// Start the show: over the whole screen, or -- `withNotes` -- as the
/// presenter's view here with the slide in a window of its own.
async function enterPresent(withNotes) {
  if (slideCount === 0 || presenting) return;
  // The audience's window is asked for while the click that started the
  // show is still being handled: a browser opens a window only then.
  if (withNotes === true) startPresenter();
  presenting = true;
  // No spelling or grammar line is ever part of a slide show, fixed or not.
  closeMenu();
  proofMenuSeq++;
  paintProof();
  clearTypedProof();
  presentAt = current;
  shownAt = -1;
  $("present").hidden = false;
  // The presenter's view stays a window among the others; the plain show
  // takes the whole screen.
  if (!presenter) tryFullscreen(true);
  // What is still in the typing field belongs in the show; the field does not.
  if (typing || cellTyping) await stopTyping();
  // And the notes the presenter is about to read are the ones just typed.
  await settleNotes();
  // Nothing behind the show keeps the keyboard: a key pressed is the show's.
  if (document.activeElement && document.activeElement !== document.body) document.activeElement.blur();
  await presentShow(presentAt);
  flashPresentUi();
}

async function exitPresent() {
  presenting = false;
  stopPresenter();
  clearAdvance();
  finishTransition();
  $("presentOld").hidden = true;
  $("present").hidden = true;
  paintProof();
  tryFullscreen(false);
  if (presentAt !== current) await showSlide(presentAt);
}

function flashPresentUi() {
  $("present").classList.add("showUi");
  if (uiTimer !== null) clearTimeout(uiTimer);
  uiTimer = setTimeout(() => $("present").classList.remove("showUi"), 2200);
}

async function presentShow(n) {
  if (!presenting) return;
  clearAdvance();
  presentAt = Math.max(0, Math.min(n, slideCount - 1));
  $("presentCount").textContent = `${presentAt + 1} / ${slideCount}`;
  paintPresentNotes();
  paintPresenter();
  const msg = $("presentMsg");
  const want = presentAt;
  const seq = ++presentSeq;
  // Only a slow fetch earns a message: on a quick one it would flash
  // across the transition.
  const slow = setTimeout(() => {
    if (seq !== presentSeq) return;
    msg.hidden = false;
    msg.textContent = `Drawing slide ${want + 1}\u2026`;
  }, 300);
  try {
    const res = await fetch(`/api/slide?n=${want}&scale=1`);
    if (!presenting || seq !== presentSeq) return;
    if (!res.ok) {
      msg.hidden = false;
      msg.textContent = await res.text();
      $("presentImg").removeAttribute("src");
      return;
    }
    const url = URL.createObjectURL(await res.blob());
    if (!presenting || seq !== presentSeq) { URL.revokeObjectURL(url); return; }
    // The picture is here: the message has nothing left to say, and must
    // not come up while the slide's transition plays.
    clearTimeout(slow);
    msg.hidden = true;
    await swapIn(url, want);
  } catch (e) {
    if (presenting) { msg.hidden = false; msg.textContent = "Could not draw the slide: " + e; }
  } finally {
    clearTimeout(slow);
  }
  // Warm the next one so a forward step is usually instant. Fire-and-forget,
  // and only forward, because that is the direction a presenter moves.
  if (presentAt + 1 < slideCount) fetch(`/api/slide?n=${presentAt + 1}&scale=1`).catch(() => {});
}

/// The current slide's notes in the slide-show overlay, when it is on.
let presentNotesOn = false;
function paintPresentNotes() {
  const box = $("presentNotes");
  box.textContent = notesOf(presentAt) || "No notes for this slide.";
  box.hidden = !presentNotesOn;
}

function togglePresentNotes() {
  presentNotesOn = !presentNotesOn;
  paintPresentNotes();
}

function presentNext() {
  const n = nextShown(presentAt + 1, 1);
  if (n !== presentAt) presentShow(n);
}

function clearAdvance() {
  if (advanceTimer !== null) clearTimeout(advanceTimer);
  advanceTimer = null;
}

/// A slide timed to move on by itself does, unless the presenter has
/// already moved.
function scheduleAdvance() {
  clearAdvance();
  const t = slideFlags[shownAt] && slideFlags[shownAt].transition;
  if (!presenting || !t || t.advance_after_ms === null) return;
  const from = shownAt;
  advanceTimer = setTimeout(() => {
    advanceTimer = null;
    if (presenting && presentAt === from) presentNext();
  }, t.advance_after_ms);
}

/// Snap any transition in flight to its end.
function finishTransition() {
  for (const a of running) { try { a.finish(); } catch (e) { /* already done */ } }
}

/// Put `url` on screen as slide `want`, playing that slide's transition
/// when moving forward (or starting the show), as PowerPoint does.
///
/// The outgoing slide moves to the back image and the incoming one takes
/// the front; the transition only moves, fades and reveals those two
/// engine images. `swapSeq` makes a swap that a quicker key press has
/// overtaken leave the screen alone.
///
/// The two images are the show's own -- or, presenting with notes, those
/// of the audience's window (`showImages`).
async function swapIn(url, want) {
  const my = ++swapSeq;
  finishTransition();
  const { img, old } = showImages();
  const prevUrl = img.dataset.url || null;
  const from = shownAt;
  old.src = prevUrl || BLACK_PIXEL;
  old.style.objectFit = prevUrl ? "" : "fill";
  old.hidden = false;
  img.src = url;
  img.dataset.url = url;
  img.alt = `Slide ${want + 1}`;
  paintPresenterNow(url, want);
  try { await img.decode(); } catch (e) { /* shown as soon as it loads */ }

  const t = slideFlags[want] && slideFlags[want].transition;
  const forward = from < 0 || want > from;
  const still = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  // This swap's own animations: an overtaken swap cleans up only these,
  // never the newer swap's.
  const anims = [];
  running = anims;
  // With notes and no window for the audience, the two images are not on
  // screen at all: there is nothing to play a transition on.
  const seen = !presenter || img.offsetParent !== null;
  if (my === swapSeq && t && forward && !still && seen) await playTransition(t, img, old, anims);

  for (const a of anims) a.cancel();
  if (running === anims) running = [];
  if (prevUrl && prevUrl !== url) URL.revokeObjectURL(prevUrl);
  if (my !== swapSeq) return;
  old.hidden = true;
  old.removeAttribute("src");
  old.style.objectFit = "";
  img.style.zIndex = "";
  old.style.zIndex = "";
  shownAt = want;
  scheduleAdvance();
}

/// One transition, as Web Animations on the two images.
function playTransition(t, img, old, anims) {
  const ms = TRANSITION_MS[t.speed] || TRANSITION_MS.fast;
  const run = (el, frames, opts) => {
    const a = el.animate(frames, { duration: ms, easing: "ease-in-out", fill: "both", ...opts });
    anims.push(a);
    return a.finished.catch(() => {});
  };
  // The incoming slide is on top unless a split closes in over it.
  img.style.zIndex = "1";
  old.style.zIndex = "0";
  // A push moves by the slide's own on-screen size, not the window's,
  // so the two slides travel edge to edge even when the screen's shape
  // letterboxes them.
  const box = img.parentElement.getBoundingClientRect();
  const nw = img.naturalWidth || box.width;
  const nh = img.naturalHeight || box.height;
  const fit = Math.min(box.width / nw, box.height / nh);
  const w = nw * fit;
  const h = nh * fit;
  const slide = { left: [w, 0], right: [-w, 0], up: [0, h], down: [0, -h] };
  const reveal = {
    left: "inset(0 0 0 100%)", right: "inset(0 100% 0 0)",
    up: "inset(100% 0 0 0)", down: "inset(0 0 100% 0)",
  };
  switch (t.effect) {
    case "fade":
      if (!t.through_black) return run(img, [{ opacity: 0 }, { opacity: 1 }]);
      return Promise.all([
        run(old, [{ opacity: 1 }, { opacity: 0 }], { duration: ms / 2 }),
        run(img, [{ opacity: 0 }, { opacity: 1 }], { duration: ms / 2, delay: ms / 2 }),
      ]);
    case "cut":
      if (!t.through_black) return Promise.resolve();
      old.hidden = true;
      return run(img, [{ opacity: 0 }, { opacity: 0, offset: 0.99 }, { opacity: 1 }],
        { duration: 250, easing: "linear" });
    case "push": {
      const [x, y] = slide[t.direction] || slide.left;
      return Promise.all([
        run(img, [{ transform: `translate(${x}px, ${y}px)` }, { transform: "translate(0px, 0px)" }]),
        run(old, [{ transform: "translate(0px, 0px)" }, { transform: `translate(${-x}px, ${-y}px)` }]),
      ]);
    }
    case "wipe":
      return run(img, [{ clipPath: reveal[t.direction] || reveal.left }, { clipPath: "inset(0 0 0 0)" }]);
    case "split": {
      const band = (t.direction || "").startsWith("vertical") ? "inset(0 50% 0 50%)" : "inset(50% 0 50% 0)";
      if ((t.direction || "").endsWith("_in")) {
        img.style.zIndex = "0";
        old.style.zIndex = "1";
        return run(old, [{ clipPath: "inset(0 0 0 0)" }, { clipPath: band }]);
      }
      return run(img, [{ clipPath: band }, { clipPath: "inset(0 0 0 0)" }]);
    }
    default:
      return Promise.resolve();
  }
}

