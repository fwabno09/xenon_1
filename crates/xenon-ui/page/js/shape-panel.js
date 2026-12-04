/// Align and distribute act on what is SELECTED ON THE SLIDE: several
/// shapes are lined up with each other, one shape with the slide -- the
/// rule every editor's Arrange menu follows. In drawing order, top-level
/// objects only (a piece of a group moves with its group).
///
/// They used to act on a separate collection made by Ctrl-clicking rows
/// of the shape list, and ignored the selection: six shapes selected on
/// the slide, Align Left pressed, and one of them went to the slide's
/// edge. That collection still serves when nothing more than one shape is
/// selected on the slide.
function arrangeTargets() {
  const onSlide = slideShapes.filter((s) => s.depth === 0 && picked.has(s.id)).map((s) => s.id);
  if (onSlide.length >= 2) return onSlide;
  if (groupSet.size >= 2) return [...groupSet];
  return onSlide.length ? onSlide : selectedId ? [selectedId] : [];
}

function paintArrangeNote() {
  const n = arrangeTargets().length;
  $("arrangeNote").textContent = n >= 2
    ? `Acts on the ${n} selected shapes.`
    : "Acts on the selected shape, against the slide. Select several (Shift-click, or drag a box round them) to line them up with each other.";
}

async function alignShapes(edge) {
  const targets = arrangeTargets();
  if (targets.length === 0) { setStatus("Select a shape first"); return; }
  const op = { targets, align: edge };
  const toSlide = targets.length === 1 || $("arrangeToSlide").checked;
  if (toSlide) op.relative_to = "slide";
  if (await postEdit({ ops: [{ align_shapes: op }] }, "align_shapes")) {
    setStatus(toSlide ? "Lined up with the slide" : `${targets.length} shapes lined up with each other`);
  }
}

async function distributeShapes(direction) {
  const targets = arrangeTargets();
  const toSlide = $("arrangeToSlide").checked;
  if (targets.length < (toSlide ? 1 : 3)) {
    setStatus("To space shapes out evenly, select at least three of them");
    return;
  }
  const op = { targets, direction, relative_to: toSlide ? "slide" : "shapes" };
  if (await postEdit({ ops: [{ distribute_shapes: op }] }, "distribute_shapes")) {
    setStatus(`${targets.length} shapes spaced out evenly`);
  }
}

/// The next slide in `dir` (+1/-1) that is not hidden, starting from
/// `from` itself; `from` again when every candidate is hidden.
function nextShown(from, dir) {
  for (let n = from; n >= 0 && n < slideCount; n += dir) {
    if (!(slideFlags[n] && slideFlags[n].hidden)) return n;
  }
  return Math.max(0, Math.min(from - dir, slideCount - 1));
}

async function applyLang() {
  const lang = $("tLang").value.trim();
  if (!lang) { logEdit("Enter a language, such as en-GB", "bad"); return; }
  await runOp("set_run_language", { lang });
}

/// Arrows: either end, or both. A size with no end is refused by the
/// engine, so it is not sent at all unless an end goes with it.
/// Which `a:avLst` guides each preset defines.
///
/// A copy of `xenon_model::edit::preset_adjust_guides`, which is itself
/// PowerPoint's own answer rather than anyone's recollection. A copy
/// because the engine does not publish the table over HTTP; kept in
/// step by `the_pages_adjust_guide_table_matches_the_engines`, which
/// reads this literal out of the page and holds it against the real
/// one. A preset absent here has no handles.
const ADJUST_GUIDES = {
  roundRect: ["adj"], snip1Rect: ["adj"], triangle: ["adj"], smileyFace: ["adj"],
  snip2SameRect: ["adj1", "adj2"], leftArrow: ["adj1", "adj2"], rightArrow: ["adj1", "adj2"],
  curvedConnector3: ["adj1"], curvedConnector4: ["adj1", "adj2"],
  curvedConnector5: ["adj1", "adj2", "adj3"],
};

/// The guides this build's RENDERER acts on, measured per preset
/// against an unedited render. A subset of the above: a triangle's
/// `adj` is real in the file and invisible here.
const ADJUST_DRAWN = ["roundRect", "snip1Rect", "snip2SameRect", "smileyFace",
                      "curvedConnector3", "curvedConnector4", "curvedConnector5"];

/// Enable the handle boxes the selected shape actually has, fill them
/// from the document, and say in one line what the preview will show.
function paintAdjust() {
  const geo = selectedShape && selectedShape.geometry;
  const preset = geo && geo.kind === "preset" ? geo.preset : null;
  const defined = (preset && ADJUST_GUIDES[preset]) || [];
  // `geometry.adjust` is a map of guide name to value, straight from
  // the model view.
  const authored = (geo && geo.adjust) || {};

  for (const [id, guide] of [["adjA", "adj"], ["adj1", "adj1"], ["adj2", "adj2"], ["adj3", "adj3"]]) {
    const box = $(id);
    const has = defined.includes(guide);
    box.disabled = !has;
    // Only ever REPLACE a value the user has not typed over: refilling
    // on every repaint would fight them mid-edit.
    if (!has) box.value = "";
    else if (document.activeElement !== box && authored[guide] !== undefined) {
      box.value = authored[guide];
    }
  }

  const note = $("adjNote");
  // The menu's own label for the preset ("Rounded rectangle"), not its
  // ECMA name ("roundRect").
  const opt = preset && [...$("geoPreset").options].find((o) => o.value === preset);
  const name = opt ? opt.textContent : (preset || "This shape");
  const count = defined.length;
  if (!preset || count === 0) {
    note.textContent = `${name} has no adjustable handles.`;
  } else {
    note.textContent = `${name} has ${count} handle${count === 1 ? "" : "s"}.`
      + (ADJUST_DRAWN.includes(preset) ? "" : " Changes are saved but not shown in the preview.");
  }
}

async function applyAdjust() {
  if (!selectedId) return;
  const op = { target: selectedId };
  for (const [id, guide] of [["adjA", "adj"], ["adj1", "adj1"], ["adj2", "adj2"], ["adj3", "adj3"]]) {
    if ($(id).disabled) continue;
    const v = intOrNull(id);
    if (v !== null) op[guide] = v;
  }
  if (Object.keys(op).length === 1) {
    logEdit("Handles: enter a value for at least one handle", "bad");
    return;
  }
  await postEdit({ ops: [{ set_shape_adjust: op }] }, "set_shape_adjust");
}

async function applyAltText() {
  if (!selectedId) return;
  const op = { target: selectedId };
  // Blank is a REAL value here -- it clears -- so these two are sent
  // whenever their box is not identical to what the document has.
  // Simplest honest rule: send whichever boxes the user has touched,
  // and require at least one.
  const descr = $("spDescr").value;
  const title = $("spTitle").value;
  if ($("spDescr").dataset.touched === "1") op.description = descr;
  if ($("spTitle").dataset.touched === "1") op.title = title;
  if (Object.keys(op).length === 1) {
    logEdit("Alt text: enter a description or a title first", "bad");
    return;
  }
  await postEdit({ ops: [{ set_shape_alt_text: op }] }, "set_shape_alt_text");
}

for (const id of ["spDescr", "spTitle"]) {
  $(id).addEventListener("input", () => { $(id).dataset.touched = "1"; });
}

async function applyArrows() {
  if (!selectedId) return;
  const op = { target: selectedId };
  const head = $("lnHead").value;
  const tail = $("lnTail").value;
  const size = $("lnArrowSize").value;
  if (head) { op.head = head; if (size) op.head_size = size; }
  if (tail) { op.tail = tail; if (size) op.tail_size = size; }
  if (!head && !tail) {
    logEdit("Arrowheads: choose a start arrow, an end arrow, or both", "bad");
    return;
  }
  await postEdit({ ops: [{ set_shape_line_arrows: op }] }, "set_shape_line_arrows");
}

async function applyBulSz() {
  const v = intOrNull("pBulSz");
  // Checked here as well as in the engine so the message names the
  // range rather than echoing an E_RANGE record.
  if (v === null || v < 25 || v > 400) {
    logEdit("Bullet size is a percentage of the text, from 25 to 400", "bad");
    return;
  }
  await shapeOp("set_paragraph_bullet_size", paraTarget(), { percent: v });
}

async function applyBulClr() {
  const hex = normHex("pBulClr");
  if (!hex) { logEdit("Bullet colour must be a six-digit hex value, such as 1F6FEB", "bad"); return; }
  await shapeOp("set_paragraph_bullet_color", paraTarget(), { color_rgb: hex });
}

async function applyBulFont() {
  const typeface = $("pBulFont").value.trim();
  if (!typeface) { logEdit("Enter a bullet font first", "bad"); return; }
  await shapeOp("set_paragraph_bullet_font", paraTarget(), { typeface });
}

/// Columns: a count, a gap, or both -- the op takes either alone.
async function applyCols() {
  if (!selectedId) return;
  const op = { target: selectedId };
  const count = intOrNull("bCols");
  if (count !== null) {
    if (count < 1 || count > 16) { logEdit("Columns must be between 1 and 16", "bad"); return; }
    op.count = count;
  }
  const gap = intOrNull("bColGap");
  if (gap !== null) op.gap_emu = gap;
  if (Object.keys(op).length === 1) {
    logEdit("Columns: enter a number of columns, a gap, or both", "bad");
    return;
  }
  await postEdit({ ops: [{ set_shape_text_columns: op }] }, "set_shape_text_columns");
}

async function applyLvl() {
  const v = intOrNull("pLvl");
  if (v === null || v < 0 || v > 8) { logEdit("Level must be between 0 and 8", "bad"); return; }
  await shapeOp("set_paragraph_level", paraTarget(), { level: v });
}

async function applyIndent() {
  const margin_l_emu = intOrNull("pMarL");
  const indent_emu = intOrNull("pInd");
  if (margin_l_emu === null && indent_emu === null) {
    logEdit("Indent: enter a left margin, an indent, or both", "bad");
    return;
  }
  // Only the fields actually filled in are sent: the engine treats an
  // absent field as "leave it alone", and sending a 0 instead would be a
  // different, real edit.
  const fields = {};
  if (margin_l_emu !== null) fields.margin_l_emu = margin_l_emu;
  if (indent_emu !== null) fields.indent_emu = indent_emu;
  await shapeOp("set_paragraph_indent", paraTarget(), fields);
}

async function applyInset() {
  const map = { left_emu: "bL", top_emu: "bT", right_emu: "bR", bottom_emu: "bB" };
  const fields = {};
  for (const [field, id] of Object.entries(map)) {
    const v = intOrNull(id);
    if (v !== null) fields[field] = v;
  }
  if (Object.keys(fields).length === 0) { logEdit("Insets: enter at least one value", "bad"); return; }
  await shapeOp("set_shape_text_inset", selectedId, fields);
}

async function moveZ(direction) {
  if (!selectedId) return;
  await postEdit(
    { ops: [{ reorder_shape_z: { target: selectedId, direction } }] },
    "reorder_shape_z"
  );
}

async function duplicateSelected() {
  if (!selectedId) return;
  if (typing || cellTyping) await stopTyping();
  // The copies are what end up selected, not the originals: they are what
  // the user just made and almost certainly what they want to move next.
  await duplicateIds(slideShapes.filter((s) => picked.has(s.id)).map((s) => s.id), 1);
}

/// Seed the appearance/style boxes from the engine's own reported values
/// for the selection, so the panel shows what IS rather than a blank.
function seedStyleFields() {
  const props = firstRunProps();
  $("szPt").value = props && props.sz_centipt ? (props.sz_centipt / 100) : "";
  $("txHex").value =
    props && props.color && props.color.srgb ? props.color.srgb : "";
  const fill = selectedShape && selectedShape.fill && selectedShape.fill.resolved;
  $("fillHex").value = fill && fill.srgb ? fill.srgb : "";
  // Opacity 0-255 from the engine, shown as the percentage TRANSPARENCY
  // an editor's slider uses. Only for a fill of the shape's own: a
  // theme-style fill cannot take one, and a number here would invite it.
  const own = selectedShape && selectedShape.fill && selectedShape.fill.provenance === "own";
  $("fillAlpha").value = fill && own ? Math.round((255 - fill.alpha) / 255 * 100) : "";
  // The model view reports no resolved line colour, so the outline boxes
  // are left as the user set them rather than cleared to a guess.
  const para = selectedText && (selectedText.paragraphs || [])[pIdx()];
  const align = para && para.props && para.props.align;
  // The model view reports ECMA's own short names; the picker uses the
  // grammar's long ones, so the two are mapped rather than assumed equal.
  $("align").value = ECMA_ALIGN[align] || "";
  paintColourFields();
}

