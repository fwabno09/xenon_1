// ---------------------------------------------------------------------------
// Slide-level ops, grouping, effects.
// ---------------------------------------------------------------------------

async function addSlide() {
  if (typing || typingStop) await stopTyping();
  // The engine reports the new slide's index; go there, since a user who
  // just made a slide almost certainly wants to see it.
  const made = (result) => {
    const entry = result && (result.applied || []).find((a) => a.op === "add_slide");
    return entry && Number.isInteger(entry.slide) ? entry.slide : current;
  };
  await postEdit({ ops: [{ add_slide: {} }] }, "add_slide", null, { land: made });
}

async function addTitle() {
  const result = await postEdit(
    { ops: [{ add_title: { slide: current, text: $("titleText").value } }] },
    "add_title"
  );
  const created = result && (result.applied || []).map((a) => a.created).find(Boolean);
  if (created) await selectShape(created);
}

async function applyBackground(kind) {
  let fill;
  if (kind === "none") fill = "none";
  else {
    const hex = normHex("bgHex");
    if (!hex) { logEdit("Background colour must be a six-digit hex value, such as 0F1A2E", "bad"); return; }
    fill = { solid: hex };
  }
  // The bar's Background button shows the colour last chosen, wherever it
  // was chosen.
  lastBgHex = kind === "none" ? null : fill.solid;
  await postEdit({ ops: [{ set_slide_background: { slide: current, fill } }] }, "set_slide_background");
  syncBar();
}

/// The shapes collected for grouping. Separate from the single selection
/// the rest of the panel acts on, because every other op here takes ONE
/// target and must not start silently taking several.
const groupSet = new Set();

function paintGroupSet() {
  if ($("arrangeNote")) paintArrangeNote();
  const n = groupSet.size;
  setLabel($("groupBtn"), `Group ${n} shape${n === 1 ? "" : "s"}`);
  $("groupBtn").disabled = n < 2;
  for (const row of document.querySelectorAll(".shapeRow")) {
    row.classList.toggle("inGroupSet", groupSet.has(row.dataset.id));
  }
}

function toggleGroupMember(id) {
  if (groupSet.has(id)) groupSet.delete(id); else groupSet.add(id);
  paintGroupSet();
}

async function groupSelected() {
  if (groupSet.size < 2) return;
  const targets = [...groupSet];
  groupSet.clear();
  paintGroupSet();
  const result = await postEdit({ ops: [{ group_shapes: { targets } }] }, "group_shapes");
  const created = result && (result.applied || []).map((a) => a.created).find(Boolean);
  if (created) await selectShape(created);
}

async function ungroupSelected() {
  if (!selectedId) return;
  const target = selectedId;
  clearSelection();
  await postEdit({ ops: [{ ungroup_shapes: { target } }] }, "ungroup_shapes");
}

async function setShadow(on) {
  if (!selectedId) return;
  // A fixed, conventional soft shadow: 40% black, 3pt blur, 2pt offset,
  // down-right. The engine takes all five values; the panel exposing none
  // of them is a disclosed simplification, not a limit of the op.
  const shadow = on
    ? { color_rgb: "000000", alpha_pct1000: 40000, blur_emu: 38100, dist_emu: 25400, direction_60kdeg: 2700000 }
    : null;
  await postEdit({ ops: [{ set_shape_shadow: { target: selectedId, shadow } }] }, "set_shape_shadow");
}

async function setBullet(kind) {
  if (!selectedId) return;
  const bullet = kind === "none" ? "none"
    : kind === "dot" ? { char: "\u2022" }
    : { auto_num: "arabicPeriod" };
  await postEdit(
    { ops: [{ set_paragraph_bullet: { target: paraTarget(), bullet } }] },
    "set_paragraph_bullet"
  );
}

async function resetAll() {
  dropTyping();
  forgetShapeNotes();
  await postEdit({ ops: [{ reset_all: {} }] }, "reset_all");
  dirty = false;
  $("dirtyDot").hidden = true;
  $("saveTop").classList.remove("dirty");
}

