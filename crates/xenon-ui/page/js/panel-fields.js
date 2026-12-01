function setXfrmFields(x) {
  $("fx").value = x && x.off ? x.off.x : "";
  $("fy").value = x && x.off ? x.off.y : "";
  $("fw").value = x && x.ext ? x.ext.cx : "";
  $("fh").value = x && x.ext ? x.ext.cy : "";
  $("frot").value = x ? ((x.rot_60kdeg || 0) / 60000) : "";
}

/// The pause timer for typing in a run box (see `setRunEditors`).
let runTypingTimer = null;

function setRunEditors(text, errText) {
  const box = $("runs");
  if (!text) {
    box.replaceChildren(textNode("div", "hint warn", errText || "no text model"));
    return;
  }

  // **Never overwrite what someone is in the middle of typing.**
  // Committing one run re-reads the whole text model and rebuilds every box,
  // and that rebuild used to land on top of a box the user had already moved
  // to -- so tabbing from run 1 to run 2 and typing would silently lose the
  // typing about a second later, when run 1's transaction came back. The
  // in-progress box's value, caret and focus are carried across the rebuild.
  //
  // **Only genuinely uncommitted typing is carried across.** A box whose
  // value still equals its last committed value (`dataset.was`) has nothing
  // to protect, and restoring it anyway would paint a stale string over
  // whatever the engine now says -- which is exactly what happened after a
  // `reset_all` fired while a committed box held focus: the document really
  // had reverted, and the panel showed the old text back over it. Dirty
  // means dirty; everything else takes the engine's answer.
  const live = document.activeElement;
  const dirtyBox =
    live && live.tagName === "TEXTAREA" && live.dataset.key && live.value !== live.dataset.was;
  const keep = dirtyBox
    ? { key: live.dataset.key, value: live.value, start: live.selectionStart, end: live.selectionEnd }
    : null;
  // The caret is worth keeping even when the text is not, so focus is
  // restored separately below for a clean box that happens to be focused.
  const focusedKey = live && live.tagName === "TEXTAREA" ? live.dataset.key : null;
  const focusedSel = focusedKey ? { start: live.selectionStart, end: live.selectionEnd } : null;

  const blocks = [];
  for (const p of text.paragraphs || []) {
    for (const r of p.runs || []) {
      const wrap = textNode("div", "runBlock");
      wrap.append(textNode("div", "rk", r.key));
      const ta = document.createElement("textarea");
      ta.value = r.text;
      ta.rows = Math.min(5, Math.max(1, Math.ceil((r.text.length || 1) / 42)));
      ta.dataset.key = r.key;
      ta.dataset.was = r.text;
      // Commit on blur and on Ctrl/Cmd-Enter; never on every keystroke,
      // which would send one whole-document re-save per character.
      ta.addEventListener("blur", () => commitRun(ta));
      // ...and when the typing pauses, so the slide follows along without
      // the user having to click away first. Still not per keystroke: one
      // transaction per pause, and the rebuild below keeps the caret.
      ta.addEventListener("input", () => {
        clearTimeout(runTypingTimer);
        runTypingTimer = setTimeout(() => { if (ta.isConnected) commitRun(ta); }, 700);
      });
      ta.addEventListener("keydown", (e) => {
        if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); ta.blur(); }
        if (e.key === "Escape") { ta.value = ta.dataset.was; ta.blur(); }
      });
      wrap.append(ta);
      blocks.push(wrap);
    }
  }
  if (blocks.length === 0) blocks.push(textNode("div", "hint", "this shape has a text body with no runs"));
  box.replaceChildren(...blocks);

  if (keep) {
    const again = box.querySelector(`textarea[data-key="${cssEscape(keep.key)}"]`);
    if (again) {
      again.value = keep.value;
      again.focus();
      try { again.setSelectionRange(keep.start, keep.end); } catch (e) { /* value shrank */ }
    }
  } else if (focusedKey) {
    // Clean box: keep the cursor where the user put it, but show what the
    // engine says rather than what was on screen a moment ago.
    const again = box.querySelector(`textarea[data-key="${cssEscape(focusedKey)}"]`);
    if (again) {
      again.focus();
      // Put the caret back where it was: the text was committed while the
      // user was still in the box, and they may not be typing at its end.
      try { again.setSelectionRange(focusedSel.start, focusedSel.end); } catch (e) { /* shorter now */ }
    }
  }
}

/// Escape a run key for use inside an attribute selector. Run keys are
/// engine-generated (`<32 hex>:p<N>:r<M>`) so the colons are the only
/// character that needs it today, but this goes through the platform's own
/// escaper where there is one rather than assuming the format never widens.
function cssEscape(raw) {
  if (window.CSS && typeof CSS.escape === "function") return CSS.escape(raw);
  return raw.replace(/[^a-zA-Z0-9_-]/g, (c) => "\\" + c);
}

async function commitRun(ta) {
  if (ta.value === ta.dataset.was) return;
  const next = ta.value;
  ta.dataset.was = next;
  await postEdit({ ops: [{ set_run_text: { target: ta.dataset.key, text: next } }] }, "set_run_text");
}

/// A number field's value AS TYPED, or `null` when it is blank.
///
/// Blank means "not naming this one", which matters for every op that
/// takes several optional numbers: sending `0` for an untouched box
/// would write a real zero into the document.
///
/// **Deliberately does not round.** Rotation is typed in degrees and
/// multiplied by 60000 on the way out, so a tenth of a degree is a real
/// value here; a nudge step likewise. Callers whose op takes a whole
/// number use [`intOrNull`] instead, or round at the point where they
/// know what unit they are rounding to.
function numOrNull(id) {
  const raw = $(id).value.trim();
  if (raw === "") return null;
  const v = Number(raw);
  return Number.isFinite(v) ? v : null;
}

/// The same, rounded -- for the ops whose field is an integer in the
/// document (EMU, centipoints, whole points, pct1000, a level, a count).
function intOrNull(id) {
  const v = numOrNull(id);
  return v === null ? null : Math.round(v);
}

/// Build a set_shape_transform op from whichever fields have a value.
/// Blank means "leave unchanged" -- the engine treats an absent field that
/// way, so an empty box must not become a zero.
function transformOp(overrides) {
  const op = { target: selectedId };
  const x = numOrNull("fx"), y = numOrNull("fy");
  const w = numOrNull("fw"), h = numOrNull("fh");
  const rot = numOrNull("frot");
  if (x !== null && y !== null) op.off_emu = { x: Math.round(x), y: Math.round(y) };
  if (w !== null && h !== null) op.ext_emu = { cx: Math.round(w), cy: Math.round(h) };
  if (rot !== null) op.rot_60kdeg = Math.round(rot * 60000);
  Object.assign(op, overrides || {});
  return op;
}

async function applyTransform(overrides, label) {
  if (!selectedId) return;
  const op = transformOp(overrides);
  const named = Object.keys(op).filter((k) => k !== "target");
  if (named.length === 0) {
    logEdit("Position and size: enter at least one value", "bad");
    return;
  }
  await postEdit({ ops: [{ set_shape_transform: op }] }, label || "set_shape_transform");
}

async function nudge(dx, dy) {
  const step = numOrNull("fstep");
  if (step === null || !selectedId) return;
  const x = numOrNull("fx"), y = numOrNull("fy");
  if (x === null || y === null) {
    logEdit("Nudge: this shape has no position of its own to move from", "bad");
    return;
  }
  $("fx").value = Math.round(x + dx * step);
  $("fy").value = Math.round(y + dy * step);
  await applyTransform(null, "nudge");
}

async function spin(deltaDeg) {
  if (!selectedId) return;
  const cur = numOrNull("frot") || 0;
  let next = (cur + deltaDeg) % 360;
  if (next < 0) next += 360;
  $("frot").value = next;
  await applyTransform({ rot_60kdeg: Math.round(next * 60000) }, "rotate");
}

async function flip(axis) {
  if (!selectedId || !selectedShape || !selectedShape.xfrm) {
    logEdit("Flip: this shape's current orientation is not available", "bad");
    return;
  }
  const cur = axis === "h" ? selectedShape.xfrm.flip_h : selectedShape.xfrm.flip_v;
  await applyTransform(axis === "h" ? { flip_h: !cur } : { flip_v: !cur }, "flip " + axis);
}

/// Insert a shape on the current slide.
///
/// The op addresses a **slide index**, not a shape — it is the one op in
/// the set whose target does not exist until after it runs. The engine
/// hands back the new shape's ObjectId in the result's `created` field,
/// which is the only way the page can then select what it just made.
async function addShape() {
  if (slideCount === 0) return;
  const kind = $("nkind").value;
  const text = $("ntext").value;
  const op = {
    slide: current,
    kind,
    off_emu: { x: Math.round(numOrNull("nx") ?? 0), y: Math.round(numOrNull("ny") ?? 0) },
    ext_emu: { cx: Math.round(numOrNull("nw") ?? 0), cy: Math.round(numOrNull("nh") ?? 0) },
  };
  // An empty box means "no text body at all", which is a different document
  // from a shape holding one empty run -- the engine draws that distinction
  // and the page must not collapse it.
  if (text !== "") op.text = text;

  const result = await postEdit({ ops: [{ add_shape: op }] }, "add_shape");
  if (result && Array.isArray(result.applied)) {
    const created = result.applied.map((a) => a.created).find(Boolean);
    // Select what was just made: without this the user has a new shape and
    // no way to tell which row in the list is theirs.
    if (created) await selectShape(created);
  }
}

// ===========================================================================
// The format bar, the colour palette, and typing on the slide.
//
// This is the everyday way to edit: pick something on the slide, and the bar
// above it shows the controls that apply. Nothing here is a second editor --
// every control posts frozen-grammar ops through the same `postEdit` the
// option dropdowns use, and the slide is redrawn by the engine afterwards
// exactly as it is for them.
// ===========================================================================

