// ---------------------------------------------------------------------------
// Deck open / state
// ---------------------------------------------------------------------------
function dropThumbs() {
  for (const url of thumbCache.values()) URL.revokeObjectURL(url);
  thumbCache.clear();
  thumbQueue.length = 0;
  thumbInFlight.clear();
  thumbStale.clear();
  thumbVer.clear();
  thumbGen++;
}

/// The pictures of these slides are out of date. Unlike `dropThumbs`,
/// which forgets every picture at once, the old pictures stay where they
/// are until their replacements have been drawn and then give way to them
/// in place -- so after an edit the strip changes where the slide changed
/// and nowhere else.
function staleThumbs(indices) {
  for (const i of indices) {
    if (!(i >= 0 && i < slideCount)) continue;
    thumbVer.set(i, (thumbVer.get(i) || 0) + 1);
    if (thumbCache.has(i)) thumbStale.add(i);
  }
}

/// Slides were added, removed or put in another order. Every picture that
/// is still a picture of a slide in the deck goes to where that slide now
/// is, and only what is new or was changed is drawn -- the strip used to
/// go blank and fill up again each time a slide was added or deleted.
///
/// `before` and `after` are the slides' marks (`slideFlags`) on either
/// side of the change: a slide is the same slide when its id is. Which of
/// the pictures carried over are out of date is the caller's to say
/// (`staleThumbs`).
function rekeyThumbs(before, after) {
  const was = new Map();
  before.forEach((f, i) => { if (f && f.id) was.set(f.id, i); });
  const cache = new Map(), ver = new Map(), stale = new Set(), kept = new Set();
  after.forEach((f, j) => {
    const i = f && f.id ? was.get(f.id) : undefined;
    if (i === undefined || !thumbCache.has(i)) return;
    cache.set(j, thumbCache.get(i));
    kept.add(thumbCache.get(i));
    ver.set(j, thumbVer.get(i) || 0);
    if (thumbStale.has(i)) stale.add(j);
  });
  for (const url of thumbCache.values()) if (!kept.has(url)) URL.revokeObjectURL(url);
  thumbCache.clear();
  thumbVer.clear();
  thumbStale.clear();
  for (const [j, url] of cache) thumbCache.set(j, url);
  for (const [j, v] of ver) thumbVer.set(j, v);
  for (const j of stale) thumbStale.add(j);
  // Pictures being drawn were asked for by position, and the positions
  // now name other slides: they are let go.
  thumbQueue.length = 0;
  thumbInFlight.clear();
  thumbGen++;
}

function applyDeck(state) {
  docRev++;
  dropLift();
  hideLift();
  dropThumbs();
  if (!state.open) {
    slideCount = 0;
    dirty = false;
    openPath = "";
    markSaved(false);
    // No document: the start screen IS the no-deck state, so the old
    // inline "no deck open" line stays hidden behind it.
    showStart(true);
    $("empty").hidden = true;
    $("slide").hidden = true;
    $("canvasWrap").hidden = true;
    $("verifyBtn").disabled = true;
    $("presentBtn").disabled = true;
    $("presentMore").disabled = true;
    $("stripAdd").hidden = true;
    $("zoomBar").hidden = true;
    $("deckName").hidden = true;
    $("versionsBtn").hidden = true;
    closeVersions();
    $("saveTop").disabled = true;
    disarmDraw();
    dropTyping();
    dropNotes();
    forgetShapeNotes();
    closePalette();
    closeMenu();
    syncBar();
    $("stripWin").replaceChildren();
    $("stripSpacer").style.height = "0px";
    setStatus("No presentation open");
    return;
  }
  slideCount = state.slide_count;
  current = 0;
  // The window/tab title names the presentation, the way every editor
  // does. An unsaved new deck is "Untitled".
  const base = String(state.path || "").split(/[\\/]/).pop();
  document.title = (state.title || (state.path === UNSAVED_PATH || !base ? "Untitled" : base)) + " \u2014 Xenon";
  slideCx = state.slide_cx_emu > 0 ? state.slide_cx_emu : 9144000;
  slideCy = state.slide_cy_emu > 0 ? state.slide_cy_emu : 6858000;
  // Every deck opens fitted to the window, whatever the last was shown at.
  zoom = null;
  $("stage").classList.remove("zoomed");
  sizeStage();
  paintZoom();
  $("zoomBar").hidden = false;
  $("path").value = state.path;
  openPath = state.path;
  $("empty").hidden = true;
  showStart(false);
  $("canvasWrap").hidden = false;
  $("verifyBtn").disabled = false;
  $("presentBtn").disabled = false;
  $("presentMore").disabled = false;
  $("stripAdd").hidden = false;
  disarmDraw();
  measureThumb();
  paintStrip();
  slideFlags = [];
  // Nothing typed for the deck that was open is sent to this one.
  dropNotes();
  showSlide(0);
  readTheme(state);
  refreshSlideFlags();
  setStatus(`${state.slide_count} slide${state.slide_count === 1 ? "" : "s"}`);
  $("nav").hidden = false;
  // **The reason arrow keys appeared dead after opening a deck.** The
  // global keydown handler ignores events whose target is an <input> (so
  // typing a path does not page through slides), and opening from the path
  // box leaves focus sitting in that box -- so every subsequent arrow key
  // was swallowed and nothing moved. Hand focus back to the document, which
  // is exactly when a user first reaches for the keyboard.
  $("path").blur();
  // A different document: the previous one's selection, shape list, dirty
  // flag and transaction log all describe something no longer open, and
  // carrying any of them over would be the quiet staleness the render cache
  // generation exists to prevent on the server side.
  slideShapes = [];
  shapesAsked = false;
  groupSet.clear();
  clearSelection();
  seedInsertDefaults();
  // Whether this deck has edits that are in no file yet is the SERVER's to
  // say: the document lives there, and outlives this page. A page that
  // was closed and opened again used to start from "no edits", which took
  // the dot off Save and the warning off leaving -- with the edits still
  // sitting in the server, one click from being discarded unannounced.
  dirty = !!state.edited;
  $("dirtyDot").hidden = !dirty;
  paintHistory(state);
  const log = $("editLog");
  log.dataset.empty = "";
  log.replaceChildren(document.createTextNode("no transactions yet"));
  showTitle(state.title, state.path);
  $("versionsBtn").hidden = false;
  $("saveTop").disabled = false;
  $("saveTop").classList.toggle("dirty", dirty);
  markSaved(!!state.saved);
  resetAutosave(state);
  dropTyping();
  forgetShapeNotes();
  forgetProof();
  syncBar();
  loadShapes();
}

async function openDeck() {
  const path = $("path").value.trim();
  if (!path) return;
  if (!(await okToLeave())) {
    $("path").value = openPath;
    return;
  }
  setStatus("Opening…");
  $("openBtn").disabled = true;
  try {
    const res = await fetch("/api/open", { method: "POST", body: path });
    const data = await res.json();
    if (!res.ok) {
      // `data.error` is engine/OS text -- textContent, never markup.
      setStatus("");
      // Report the failure ON the start screen when that is where the user
      // is, rather than behind it on a stage they cannot see.
      if (!$("start").hidden) {
        startError(data.error || "open failed");
        $("openBtn").disabled = false;
        return;
      }
      $("empty").hidden = false;
      $("empty").replaceChildren(textNode("div", null, data.error || "open failed"));
      $("slide").hidden = true;
      $("canvasWrap").hidden = true;
      $("report").hidden = true;
      closeOptions();
      document.body.classList.remove("picking");
      dropThumbs();
      $("stripWin").replaceChildren();
      // The spacer is what gives the virtualized strip its scroll height, so
      // clearing the rows without clearing it would leave a tall empty
      // scroll area behind.
      $("stripSpacer").style.height = "0px";
      return;
    }
    report = null;
    reportText = "";
    rows = [];
    expanded.clear();
    $("report").hidden = true;
    applyDeck(data);
  } catch (e) {
    setStatus("Could not open the presentation: " + e);
  } finally {
    $("openBtn").disabled = false;
  }
}

