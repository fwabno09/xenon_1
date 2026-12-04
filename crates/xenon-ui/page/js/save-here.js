// --- Ctrl+S ---------------------------------------------------------------
//
// Saves over the file that was opened, as every editor does
// (`/api/save/here`). The server writes beside the file and then swaps it
// in, so a failure leaves the old file whole; a file some other program
// has saved since it was opened here is asked about, never replaced
// unasked. A presentation with no file yet opens the save sheet instead.


/// One try: "saved", "changed", "choose" or "failed". `quiet` (saving
/// automatically) says nothing in the status line: the note beside the
/// name says it.
async function saveHereOnce(replace, quiet) {
  if (!quiet) setStatus("Saving\u2026");
  paintSaveState("saving");
  let res, body;
  try {
    res = await fetch("/api/save/here", { method: "POST", body: replace ? "replace" : "" });
    body = await res.json().catch(() => ({}));
  } catch (e) {
    if (!quiet) setStatus("Could not save: " + e);
    paintSaveState("failed", "Could not reach Xenon: " + e);
    return "failed";
  }
  if (res.ok) {
    dirty = false;
    $("dirtyDot").hidden = true;
    markSaved(true);
    const leaf = String(body.written || "").split(/[\\/]/).pop();
    if (!quiet) setStatus(`Saved \u2014 ${leaf}`);
    paintSaveState("saved", `All changes saved to ${body.written || leaf}`);
    return "saved";
  }
  if (body.choose) { paintSaveState(dirty ? "untitled" : null); return "choose"; }
  if (body.changed) { paintSaveState("changed"); return "changed"; }
  const why = String(body.error || body.message || "Could not save").replace(/^E_[A-Z_]+:\s*/, "");
  if (!quiet) setStatus(why);
  paintSaveState("failed", why);
  return "failed";
}

/// `saveHereOnce`, one at a time with every other save.
async function saveHereGuarded(replace, quiet) {
  if (saveHereBusy) return "failed";
  saveHereBusy = true;
  try { return await saveHereOnce(replace, quiet); } finally { saveHereBusy = false; }
}

// --- Saving automatically ------------------------------------------------------
//
// As Google Slides does: a moment after each change the presentation is
// saved over its own file, and the note beside its name says "Saving..."
// then "Saved". The server first keeps the file as it was -- before the
// first save of the session, and then every ten minutes -- as a version
// that History (versions.js) can go back to. A file another
// program has saved over is not written to again until the person says
// so (Ctrl+S asks); a file that could not be written (open in PowerPoint)
// is tried again. A new presentation has no file to save to until it is
// given one (Ctrl+S, or Save a copy).

const AUTOSAVE_AFTER_MS = 2000;
const AUTOSAVE_RETRY_MS = 10000;
// `autosaveTimer` and `autosaveHeld` (declared at the top) are the pending
// save, and "changed" while the file was saved over elsewhere: no saving
// automatically until the person decides.

function hasOwnFile() {
  return !!openPath && openPath !== UNSAVED_PATH;
}

/// The note beside the name: null (nothing to say), "saving", "saved",
/// "failed", "changed" or "untitled".
function paintSaveState(state, why) {
  const el = $("saveState");
  if (!el) return;
  const look = {
    saving: ["Saving\u2026", "save", "Saving to " + openPath],
    saved: ["Saved", "check", why || "All changes saved"],
    failed: ["Not saved", "warning", (why || "Could not save") + " \u2014 click to try again"],
    changed: ["Not saved", "warning", "Another program has saved over this file since it was opened here. Click (or press Ctrl+S) to choose what to keep."],
    untitled: ["Not saved yet", "save", "This presentation has no file yet: click (or press Ctrl+S) to choose where to save it"],
  }[state];
  el.hidden = !look;
  if (!look) return;
  setLabel(el, look[0], look[1]);
  el.title = look[2];
  el.classList.toggle("bad", state === "failed" || state === "changed");
}

function scheduleAutosave() {
  clearTimeout(autosaveTimer);
  autosaveTimer = null;
  if (!hasOwnFile()) { paintSaveState("untitled"); return; }
  if (autosaveHeld) { paintSaveState("changed"); return; }
  paintSaveState("saving");
  autosaveTimer = setTimeout(autosaveNow, AUTOSAVE_AFTER_MS);
}

async function autosaveNow() {
  autosaveTimer = null;
  if (!hasOwnFile() || autosaveHeld || slideCount === 0) return;
  // Another save, an undo or the end of a typing session is under way:
  // this one waits its turn rather than racing it.
  if (saveHereBusy || historyBusy || typingStop) {
    autosaveTimer = setTimeout(autosaveNow, AUTOSAVE_AFTER_MS);
    return;
  }
  const result = await saveHereGuarded(false, true);
  if (result === "changed") autosaveHeld = "changed";
  else if (result === "failed") autosaveTimer = setTimeout(autosaveNow, AUTOSAVE_RETRY_MS);
}

/// A deck was opened (or the page reloaded onto one).
function resetAutosave(state) {
  clearTimeout(autosaveTimer);
  autosaveTimer = null;
  autosaveHeld = null;
  if (state.edited && !state.saved) scheduleAutosave();
  else paintSaveState(null);
}

/// Save the presentation over its own file. True when it was saved.
async function saveHere() {
  if (slideCount === 0 || saveHereBusy) return false;
  clearTimeout(autosaveTimer);
  autosaveTimer = null;
  saveHereBusy = true;
  try {
    if (typing || cellTyping || typingStop) await stopTyping();
    if (cropping) await finishCrop(true);
    // The notes under the slide are part of what is saved.
    await settleNotes();
    let result = await saveHereOnce(false);
    if (result === "changed") {
      const name = String(openPath || "").split(/[\\/]/).pop();
      const answer = await askUser({
        title: "This file was changed somewhere else",
        text: `Since you opened ${name} here, another program has saved over it. Replace that version with this one? The other one is kept: History can bring it back.`,
        ok: "Replace it", okIcon: "save", danger: true,
      });
      if (answer !== "ok") {
        setStatus("Not saved \u2014 Save a copy keeps both versions");
        return false;
      }
      result = await saveHereOnce(true);
      if (result === "saved") autosaveHeld = null;
    }
    if (result === "choose") {
      setStatus("");
      await openSave();
      return false;
    }
    return result === "saved";
  } finally {
    saveHereBusy = false;
  }
}

