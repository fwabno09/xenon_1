// ---------------------------------------------------------------------------
// Per-slide flags: which slides are hidden, and what each is called.
//
// The engine's own slide views -- every slide's in one answer when the
// deck is opened or its slides change, one slide's after an edit to it --
// the same "the server is the source of truth" posture `/api/deck` takes.
// Nothing here renders; it decides how the strip marks a slide and which
// slides presentation mode skips.
// ---------------------------------------------------------------------------
let slideFlags = [];
let flagsSeq = 0;

/// What the page keeps of one slide's view.
function flagsOf(v) {
  if (!v) return null;
  return {
    id: v.object_id || null,
    hidden: !!v.hidden, name: v.name, transition: v.transition || null,
    notes: typeof v.notes === "string" ? v.notes : null,
    // Which part of the package this slide is: how an edit's list of
    // changed parts is turned into the slides whose pictures changed.
    part: v.part_name || null,
    // What the slide is painted on, as the engine resolves it.
    background: v.background || null,
  };
}

/// Every slide's marks as the engine has them now, or null when they
/// could not be read.
async function fetchSlideFlags() {
  try {
    const res = await fetch("/api/slides");
    if (!res.ok) return null;
    return ((await res.json()).slides || []).map(flagsOf);
  } catch (e) {
    return null;
  }
}

async function refreshSlideFlags() {
  const seq = ++flagsSeq;
  const next = await fetchSlideFlags();
  if (!next || seq !== flagsSeq) return;
  slideFlags = next;
  paintStrip();
  paintSlideControls();
}

/// One slide's view has just been read (with its shapes, or by itself):
/// its marks are brought up to date, and what shows them with it.
function noteSlideView(n, view) {
  if (!view || !(n >= 0 && n < slideCount)) return;
  // The whole list is being read, or was never read: that answer stands.
  if (slideFlags.length !== slideCount) return;
  const had = slideFlags[n], now = flagsOf(view);
  slideFlags[n] = now;
  if (!had || had.hidden !== now.hidden || had.name !== now.name) paintStrip();
  if (n === current) paintSlideControls();
}

/// Read one slide's marks again: an edit changed that slide.
async function refreshSlideFlag(n) {
  try {
    const res = await fetch("/api/model?q=" + encodeURIComponent(JSON.stringify({ kind: "slide", index: n })));
    if (res.ok) noteSlideView(n, await res.json());
  } catch (e) { /* that slide keeps the marks it had; the next read retries */ }
}

/// The "This slide" box follows the current slide.
function paintSlideControls() {
  const f = slideFlags[current];
  if (f && f.hidden) setLabel($("toggleHidden"), "Show slide", "eye");
  else setLabel($("toggleHidden"), "Hide slide", "eyeOff");
  paintTransitionControls(f ? f.transition : null);
  if (document.activeElement !== $("notesText")) $("notesText").value = (f && f.notes) || "";
  if (presenting) paintPresentNotes();
  if (document.activeElement !== $("slideName")) $("slideName").value = (f && f.name) || "";
  const cx = slideCx, cy = slideCy;
  const inch = (e) => String(Math.round(e / 914400 * 100) / 100);
  const match = [...$("pageSize").options].find(
    (o) => Number(o.dataset.cx) === cx && Number(o.dataset.cy) === cy);
  $("pageNow").textContent = `Current size: ${inch(cx)} \u00d7 ${inch(cy)} in`
    + (match ? "" : " (custom)");
  if (match && document.activeElement !== $("pageSize")) $("pageSize").value = match.value;
}

async function toggleHidden() {
  const f = slideFlags[current];
  const hidden = !(f && f.hidden);
  await postEdit({ ops: [{ set_slide_hidden: { slide: current, hidden } }] }, "set_slide_hidden");
}

async function applySlideName() {
  await postEdit({ ops: [{ set_slide_name: { slide: current, name: $("slideName").value } }] },
    "set_slide_name");
}

async function applyPageSize() {
  await postEdit({ ops: [{ set_slide_size: { preset: $("pageSize").value } }] }, "set_slide_size");
}

// ---------------------------------------------------------------------------
// Transitions and timing.
//
// The controls show what the engine's slide view reports, in the
// grammar's own words, so what is displayed is what can be written back.
// ---------------------------------------------------------------------------

/// The direction choices each effect has, as (grammar value, label).
/// ECMA names the way a push or wipe TRAVELS; people name the side it
/// comes in from, so "left" is "From right".
const TRANSITION_DIRS = {
  push: [["up", "From bottom"], ["left", "From right"], ["down", "From top"], ["right", "From left"]],
  wipe: [["left", "From right"], ["up", "From bottom"], ["right", "From left"], ["down", "From top"]],
  split: [["horizontal_out", "Horizontal out"], ["horizontal_in", "Horizontal in"],
          ["vertical_out", "Vertical out"], ["vertical_in", "Vertical in"]],
};

/// Rebuild the direction menu for the chosen effect, keeping `want` when
/// that effect has it.
function paintTransitionDirs(want) {
  const effect = $("trEffect").value;
  const dirs = TRANSITION_DIRS[effect] || [];
  const sel = $("trDir");
  sel.replaceChildren(...(dirs.length ? dirs : [["", "\u2014"]]).map(([v, label]) => {
    const o = document.createElement("option");
    o.value = v;
    o.textContent = label;
    return o;
  }));
  if (want && dirs.some(([v]) => v === want)) sel.value = want;
  sel.disabled = dirs.length === 0;
  sel.title = dirs.length === 0 && effect !== "none" ? "This effect has no direction. Push, Wipe and Split do." : "";
  const black = effect === "fade" || effect === "cut";
  $("trBlack").disabled = !black;
  if (!black) $("trBlack").checked = false;
  $("trSpeed").disabled = effect === "none" || effect === "cut";
}

function transitionSummary(t) {
  if (!t) return "No transition; advances on click.";
  const effect = $("trEffect").querySelector(`option[value="${t.effect}"]`);
  const dir = (TRANSITION_DIRS[t.effect] || []).find(([v]) => v === t.direction);
  let text = effect ? effect.textContent : `${t.effect} (not editable here)`;
  if (dir) text += " " + dir[1].toLowerCase();
  if (t.through_black) text += " through black";
  if (t.effect !== "none" && t.effect !== "cut") text += `, ${t.speed}`;
  const when = [];
  if (t.advance_on_click) when.push("on click");
  if (t.advance_after_ms !== null) when.push(`after ${t.advance_after_ms / 1000} s`);
  return `${text}; advances ${when.length ? when.join(" or ") : "by keyboard only"}.`;
}

function paintTransitionControls(t) {
  $("trNow").textContent = "Current: " + transitionSummary(t);
  // Never repaint a control the user is in the middle of changing.
  const busy = ["trEffect", "trDir", "trSpeed", "trBlack", "advClick", "advAfter"]
    .some((id) => document.activeElement === $(id));
  if (busy) return;
  const known = t && [...$("trEffect").options].some((o) => o.value === t.effect);
  $("trEffect").value = known ? t.effect : "none";
  paintTransitionDirs(t && t.direction);
  $("trSpeed").value = t ? t.speed : "fast";
  $("trBlack").checked = !!(t && t.through_black);
  $("advClick").checked = !t || t.advance_on_click;
  $("advAfter").value = t && t.advance_after_ms !== null ? t.advance_after_ms / 1000 : "";
}

async function applyTransition() {
  const effect = $("trEffect").value;
  const op = { slide: current, effect };
  if (TRANSITION_DIRS[effect]) op.direction = $("trDir").value;
  if (effect === "fade" || effect === "cut") op.through_black = $("trBlack").checked;
  if (effect !== "none" && effect !== "cut") op.speed = $("trSpeed").value;
  await postEdit({ ops: [{ set_slide_transition: op }] }, "set_slide_transition");
}

async function applyAdvance() {
  const raw = $("advAfter").value.trim();
  const secs = raw === "" ? null : Number(raw);
  if (secs !== null && !(secs >= 0)) {
    logEdit("Timing: enter a number of seconds, or leave it empty to wait for a click", "bad");
    return;
  }
  await postEdit({ ops: [{ set_slide_advance: {
    slide: current,
    on_click: $("advClick").checked,
    after_ms: secs === null ? null : Math.round(secs * 1000),
  } }] }, "set_slide_advance");
}

async function applyNotes() {
  await postEdit({ ops: [{ set_slide_notes: { slide: current, text: $("notesText").value } }] },
    "set_slide_notes");
}

