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

function applyDeck(state) {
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
    $("stripAdd").hidden = true;
    $("deckName").hidden = true;
    $("saveTop").disabled = true;
    disarmDraw();
    dropTyping();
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
  $("path").value = state.path;
  openPath = state.path;
  $("empty").hidden = true;
  showStart(false);
  $("canvasWrap").hidden = false;
  $("verifyBtn").disabled = false;
  $("presentBtn").disabled = false;
  $("stripAdd").hidden = false;
  disarmDraw();
  measureThumb();
  paintStrip();
  slideFlags = [];
  showSlide(0);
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

