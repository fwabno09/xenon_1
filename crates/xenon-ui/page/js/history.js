// --- Copy, cut, paste -------------------------------------------------------

/// Post ops without redrawing anything: the first half of a two-step edit
/// whose second half (`postEdit`) will. Logged exactly as `postEdit` logs.
async function sendTxn(ops, label, group) {
  let res, body;
  try {
    res = await fetch("/api/edit", { method: "POST", body: JSON.stringify(withGroup({ ops }, group)) });
    body = await res.text();
  } catch (e) {
    logEdit(`${opLabel(label)} \u2014 could not reach the viewer: ${e}`, "bad");
    return null;
  }
  if (!res.ok) {
    logEdit(`${opLabel(label)} \u2014 not applied: ${refusalReason(body)}`, "bad", body);
    setStatus(`${opLabel(label)} was not applied`);
    return null;
  }
  logEdit(`${opLabel(label)} \u2014 applied`, "good", body);
  noteEdited();
  try { return JSON.parse(body); } catch (e) { return null; }
}

// --- Undo and redo ------------------------------------------------------------
//
// The engine keeps the versions (`undo`/`redo`, op set 0.25): each
// transaction is a step back, unless it carries the same `undo_group` as
// the one before it, when it joins that step. The page's part is to say
// which transactions are ONE thing to the person making them -- a burst
// of typing, a shape drawn and then styled, a paste in two halves -- and
// to offer the two buttons and the keys.

/// Whether there is a step to take back, or one to take again.
let canUndo = false;
let canRedo = false;
/// The group every transaction sent now joins, while an action of several
/// transactions is running (`asOneStep`).
let stepGroup = null;
let groupSerial = 0;
/// The ops that move the whole document to another version of itself.
const WHOLE_DOCUMENT_STEPS = new Set(["undo", "redo", "reset_all"]);

/// A group name no earlier one shares -- not even one from before the
/// page was last loaded, which the engine may still be holding open.
function newGroup(kind) {
  return `${kind}-${Date.now().toString(36)}-${++groupSerial}`;
}

/// The transaction, in `group` (or the running action's group) when there
/// is one.
function withGroup(txn, group) {
  const g = group || stepGroup;
  return g ? { ...txn, undo_group: g } : txn;
}

/// Run `fn`, an action that sends several transactions, as one step.
async function asOneStep(fn) {
  if (stepGroup) return fn();
  stepGroup = newGroup("step");
  try { return await fn(); } finally { stepGroup = null; }
}

/// An edit was applied: there is now a step to take back, and nothing to
/// take again -- what the engine does on every edit.
function stepTaken() {
  canUndo = true;
  canRedo = false;
  paintHistory();
  scheduleAutosave();
}

function paintHistory(deck) {
  if (deck) {
    canUndo = !!deck.can_undo;
    canRedo = !!deck.can_redo;
  }
  $("fbUndo").disabled = !canUndo;
  $("fbRedo").disabled = !canRedo;
}

let historyBusy = false;

/// Take the last step back (`back`), or take again the one last taken back.
async function stepHistory(back) {
  const name = back ? "undo" : "redo";
  if (historyBusy || slideCount === 0) return;
  historyBusy = true;
  try {
    // An open crop is not a step yet: Undo puts the picture back as it
    // was, the way Esc does.
    if (cropping) {
      await finishCrop(false);
      if (back) { setStatus("Crop cancelled"); return; }
    }
    // What is being typed is sent first, so it is part of what is undone.
    if (typing || cellTyping || typingStop) await stopTyping();
    // So are notes typed under the slide.
    await settleNotes();
    if (!(back ? canUndo : canRedo)) {
      setStatus(back ? "Nothing to undo" : "Nothing to redo");
      return;
    }
    dropTyping();
    forgetShapeNotes();
    const result = await postEdit({ ops: [{ [name]: {} }] }, name);
    if (!result) return;
    await readTheme();
    setStatus(back ? "Undone \u2014 Ctrl+Y puts it back" : "Redone");
  } finally {
    historyBusy = false;
  }
}

/// Redraw after `sendTxn` when no `postEdit` followed it: the slide's
/// picture first, its shapes right behind, its thumbnail after.
async function refreshAfterEdits() {
  // What was sent quietly was all on the slide being shown.
  staleThumbs([current]);
  holdThumbs();
  let shapes;
  try {
    const drawn = showSlide(current, { shapes: false });
    shapes = loadShapes();
    await drawn;
  } finally {
    releaseThumbs();
  }
  await shapes;
  fetchDeckState().then((deck) => noteDeck(deck, ""));
}

/// Copy the selected shapes -- or, with nothing selected, this slide.
function copySelection(cut) {
  if (slideCount === 0) return;
  if (picked.size > 0) {
    // In drawing order, so a pasted pile keeps its own back-to-front.
    const ids = slideShapes.filter((s) => picked.has(s.id)).map((s) => s.id);
    clip = { kind: "shapes", ids, cut, pastes: 0 };
    const what = ids.length === 1 ? "Shape" : `${ids.length} shapes`;
    setStatus(cut ? `${what} cut \u2014 go to where it belongs and paste (Ctrl+V)` : `${what} copied \u2014 Ctrl+V to paste`);
  } else {
    const flags = slideFlags[current];
    if (!flags || !flags.id) {
      setStatus("This slide is still being read \u2014 try again in a moment");
      return;
    }
    clip = { kind: "slide", id: flags.id, cut };
    setStatus(cut ? `Slide ${current + 1} cut \u2014 go to where it belongs and paste (Ctrl+V)`
      : `Slide ${current + 1} copied \u2014 Ctrl+V to paste it after the slide you are on`);
  }
  paintOverlay();
  paintStrip();
}

/// Copies of these shapes on this slide, set off down and right so they
/// are not hidden exactly on top of their originals.
function duplicateIds(ids, steps) {
  return asOneStep(() => duplicateIdsNow(ids, steps));
}

async function duplicateIdsNow(ids, steps) {
  const first = await sendTxn(ids.map((target) => ({ duplicate_shape: { target } })), "duplicate_shape");
  if (!first) return;
  const made = (first.applied || []).map((a) => a.created);
  const gap = Math.round(slideCx / 50) * steps;
  const ops = [];
  ids.forEach((id, i) => {
    const it = boxOf(id);
    if (made[i] && it) ops.push(moveOp(made[i], { x: it.off.x + gap, y: it.off.y + gap }, null));
  });
  if (!ops.length || !(await postEdit({ ops }, "duplicate_shape"))) await refreshAfterEdits();
  await selectMany(made.filter(Boolean));
}

async function pasteSlide() {
  const c = clip;
  const src = slideFlags.findIndex((f) => f && f.id === c.id);
  if (src < 0) {
    clip = null;
    paintStrip();
    setStatus("The slide that was copied is no longer in this presentation");
    return;
  }
  if (c.cut) {
    clip = null;
    // After the slide is lifted out, this is where "just after the one
    // being looked at" is.
    const to = current < src ? current + 1 : current;
    if (src === current || to === src) { paintStrip(); setStatus("That slide is already here"); return; }
    await postEdit({ ops: [{ reorder_slide: { slide: src, to } }] }, "reorder_slide", null, { land: () => to });
    setStatus(`Slide moved: it is now slide ${to + 1}`);
    return;
  }
  // The copy is made right after its source, then carried to just after
  // the slide being looked at -- one transaction, so there is never a
  // moment with the copy in the wrong place.
  const to = current + 1;
  const ops = [{ duplicate_slide: { slide: src } }];
  if (src + 1 !== to) ops.push({ reorder_slide: { slide: src + 1, to } });
  if (!(await postEdit({ ops }, "duplicate_slide", null, { land: () => to }))) return;
  setStatus(`Slide pasted as slide ${to + 1}`);
}

function pasteClip() {
  return asOneStep(pasteClipNow);
}

async function pasteClipNow() {
  if (!clip) { setStatus("Nothing to paste yet \u2014 copy a shape or a slide first"); return; }
  if (typing || cellTyping) await stopTyping();
  if (clip.kind === "slide") { await pasteSlide(); return; }
  const c = clip;
  if (c.ids.some((id) => slideShapes.some((s) => s.id === id))) {
    // Same slide as the originals.
    if (c.cut) { clip = null; paintOverlay(); setStatus("Already on this slide \u2014 nothing was moved"); return; }
    c.pastes += 1;
    await duplicateIds(c.ids, c.pastes);
    return;
  }
  // Another slide: copies there and, for a cut, the originals removed --
  // one transaction, so a cut is never half done.
  const ops = c.ids.map((target) => ({ duplicate_shape: { target, slide: current } }));
  if (c.cut) for (const target of c.ids) ops.push({ delete_shape: { target } });
  const result = await postEdit({ ops }, c.cut ? "move" : "duplicate_shape");
  if (!result) return;
  const made = (result.applied || []).map((a) => a.created).filter(Boolean);
  if (c.cut) clip = { kind: "shapes", ids: made, cut: false, pastes: 0 };
  await selectMany(made);
  const what = made.length === 1 ? "Shape" : `${made.length} shapes`;
  setStatus(c.cut ? `${what} moved here` : `${what} pasted`);
}

