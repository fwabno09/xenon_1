// --- The format bar --------------------------------------------------------

function setBar(id, hex) {
  const el = $(id);
  el.classList.toggle("none", !hex);
  el.style.setProperty("--c", hex ? "#" + hex : "transparent");
}

/// Show the groups that apply to the selection, and what it currently is.
/// Kinds of object the bar's fill and outline controls do not apply to: a
/// picture, a group and a table or chart frame (the engine would refuse
/// them). Their position, order and the rest are still the bar's.
const NO_FILL_KINDS = ["pic", "grpSp", "graphicFrame"];

/// Mark which edges of the format bar have more controls past them, and
/// show the arrow at each edge that does. The bar is one fixed row and
/// scrolls sideways when what it shows is wider than the window (see its
/// stylesheet).
function paintBarEdges() {
  const bar = $("fmtBar");
  const over = bar.scrollWidth - bar.clientWidth > 1;
  const left = over && bar.scrollLeft > 1;
  const right = over && bar.scrollLeft < bar.scrollWidth - bar.clientWidth - 1;
  bar.classList.toggle("moreLeft", left);
  bar.classList.toggle("moreRight", right);
  $("barBack").hidden = !left;
  $("barMore").hidden = !right;
  // The left arrow stands just past Undo and Redo, which do not scroll.
  $("barBack").style.left = $("fgHistory").offsetWidth + "px";
}

/// What the bar is showing controls FOR: nothing, a shape, text being
/// typed, a table's cells being typed in. The bar moves by itself only
/// when this changes.
let barShows = "";

/// In a window too narrow for the whole bar, bring the controls of what
/// was just selected into view, right after Undo and Redo -- and when the
/// selection goes, go back to the start. A bar that stayed where it was
/// showed Insert and Themes to someone who had just clicked a text box,
/// with the font and the colours out of sight past the right-hand edge.
function barFollowsSelection() {
  const bar = $("fmtBar");
  const lead = ["fgShape", "fgText", "fgTable", "fgArrange"].map($).find((g) => !g.hidden);
  const whole = bar.classList.contains("textMode") ? "typing" : bar.classList.contains("cellMode") ? "cells" : "";
  const shows = whole || (lead && selectedId ? lead.id : "");
  if (shows === barShows) return;
  barShows = shows;
  let to = 0;
  if (shows && !whole) {
    // Past Undo and Redo, and past the arrow that will stand beside them.
    const past = $("fgHistory").getBoundingClientRect().right + 26;
    to = Math.max(0, bar.scrollLeft + lead.getBoundingClientRect().left - past);
  }
  if (Math.abs(to - bar.scrollLeft) > 1) bar.scrollTo({ left: to });
}

/// Scroll the bar one screenful of controls towards `way` (-1 or 1).
function pageBar(way) {
  const bar = $("fmtBar");
  bar.scrollBy({ left: way * Math.max(120, bar.clientWidth - $("fgHistory").offsetWidth - 60) });
}

function syncBar() {
  const open = slideCount > 0;
  $("fmtBar").hidden = !open;
  if (!open) return;
  const info = selectedId ? selectedShape : null;
  const model = typing ? typing.base : (selectedText && selectedText.object_id === selectedId ? selectedText : null);
  const hasText = !!selectedId && !!model && (model.paragraphs || []).length > 0;
  // While text is being typed the bar is the text's alone: inserting, the
  // slide's and the shape's own controls and arranging all step aside
  // until the typing ends, and the text group shows everything it has.
  const textMode = !!typing;
  // And while a table's cells are typed in, it is the table's: what there
  // is to do to its rows and columns, with Undo and Redo.
  const cellMode = !!cellTyping;
  const apart = textMode || cellMode;
  if (frameEl) paintFrame();
  $("fmtBar").classList.toggle("textMode", textMode);
  $("fmtBar").classList.toggle("cellMode", cellMode);
  // Which controls show changes how wide the bar is: once this update has
  // been laid out, bring the selection's controls into view and re-mark
  // the bar's edges.
  setTimeout(() => { barFollowsSelection(); paintBarEdges(); }, 0);
  $("fgInsert").hidden = apart;
  $("optSlide").hidden = apart;
  $("fbThemes").hidden = apart;
  $("optShape").hidden = apart;
  $("fgSlide").hidden = apart || !!selectedId;
  // A picture has no fill or outline of the kind these three set (the
  // engine would refuse them), so they are not offered for one.
  const picked1 = selectedId ? slideShapes.find((x) => x.id === selectedId) : null;
  $("fgShape").hidden = apart || !info || (!!picked1 && NO_FILL_KINDS.includes(picked1.kind));
  $("fgText").hidden = !hasText || cellMode;
  // One table selected, or being typed in: its rows and columns.
  $("fgTable").hidden = !(cellMode || (picked.size === 1 && !textMode && !!selectedId && !!tableOf(selectedId)));
  $("fgArrange").hidden = apart || !selectedId;
  // A picture is sized and turned by its handles, so it has no Arrange
  // button. Its order and mirroring are under Shape. Several at once keep
  // the button, which is where they are grouped.
  $("fbArrange").hidden = picked.size === 1 && !!picked1 && picked1.kind === "pic";
  // In its place, for one picture on the slide (not one inside a group):
  // Crop, which reads Done while the crop is being changed.
  $("fbCrop").hidden = !(picked.size === 1 && !!picked1 && picked1.kind === "pic" && picked1.depth === 0);
  $("fbCrop").setAttribute("aria-pressed", String(!!cropping));
  cropWord($("fbCrop"), cropping ? "Done" : "Crop");
  $("fbCropReset").hidden = !cropping;
  setBar("fbBgBar", lastBgHex);
  if (info) {
    const fill = info.fill && info.fill.resolved;
    setBar("fbFillBar", fill && fill.srgb ? fill.srgb : null);
    setBar("fbLineBar", lastLineHex);
  }
  if (hasText) {
    // While typing, the bar describes the text at the caret or in the
    // selection; otherwise the first of the shape's text.
    const caret = typing ? typeSel() : null;
    const at = caret ? textRange(model, caret[0], caret[1]) : null;
    // With only a caret, the bar shows what the NEXT letter will look like.
    // An empty box has no text to describe: the bar shows what the engine
    // says text typed there will look like.
    const run = typing && caret[0] === caret[1] ? caretLook(typing)
      : (at && at.runs[0]) || firstRunOf(model) || emptyBoxRun(selectedId);
    const p = run ? run.props || {} : {};
    if (document.activeElement !== $("fbSz")) $("fbSz").value = p.sz_centipt ? String(p.sz_centipt / 100) : "";
    $("fbB").setAttribute("aria-pressed", String(!!p.b));
    $("fbI").setAttribute("aria-pressed", String(!!p.i));
    $("fbU").setAttribute("aria-pressed", String(!!p.u && p.u !== "none"));
    $("fbStrike").setAttribute("aria-pressed", String(!!p.strike && p.strike !== "none"));
    setBar("fbColorBar", p.color && p.color.srgb ? p.color.srgb : "000000");
    setBar("fbHlBar", lastHlHex);
    const para = (at && at.paras[0]) || (model.paragraphs || [])[0];
    const al = ECMA_ALIGN[para && para.props && para.props.align] || "left";
    // The Align button shows what is in force.
    $("fbAlign").dataset.al = al;
    // The font box shows the text's own font when it is one of the choices.
    $("fbFont").value = (run && run.typeface) || faceOf.get(selectedId) || "";
    if ($("fbFont").selectedIndex < 0) $("fbFont").value = "";
  }
}

/// What a text control in the bar acts on.
///
/// With text selected in the typing field: the runs and paragraphs that
/// selection touches (whole runs -- the engine has no op that splits one).
/// Otherwise: all the text in the selected shape. Unsent typing is sent
/// first, so the answer is about the text as it is now.
async function barTargets() {
  if (typing) {
    const t = typing;
    const [from, to] = typeSel();
    await settleTyping(t);
    if (typing !== t) return null;
    const model = t.base;
    if (to > from) return rangeTargets(t.id, model, from, to);
    // Nothing selected. Character formatting never gets here -- with only
    // a caret it is for what is typed next (`pendAtCaret`). Paragraph
    // formatting (alignment, lists) takes the paragraph the caret is in,
    // which is what every slide editor does with a caret.
    const all = model.paragraphs || [];
    const here = textRange(model, from, from).paras;
    return {
      pre: [],
      runs: all.flatMap((p) => p.runs || []),
      paras: (here.length ? here : all).map((p) => `${t.id}:p${p.index}`),
    };
  }
  // Not typing: all the text of every selected shape that has any.
  const ids = picked.size ? [...picked] : selectedId ? [selectedId] : [];
  const out = { pre: [], runs: [], paras: [] };
  for (const id of ids) {
    const mine = id === selectedId && selectedText && selectedText.object_id === id;
    const model = mine ? selectedText : await fetchTextModel(id);
    for (const p of (model && model.paragraphs) || []) {
      out.paras.push(`${id}:p${p.index}`);
      out.runs.push(...(p.runs || []));
    }
  }
  return ids.length ? out : null;
}

/// The targets for characters `from`..`to` of a shape's text -- EXACTLY
/// those characters. A run the selection only partly covers is split
/// first (`split_run`: two runs, same formatting), so what gets styled is
/// the piece and not the whole run. `pre` holds those splits; `runs` names
/// the pieces by the keys they will have once the splits have been
/// applied, with the formatting they have now. The caller posts `pre` and
/// its own style ops as ONE transaction.
///
/// Within a paragraph only the first and the last selected run can be cut,
/// and the last is cut first: cutting the first shifts every later run's
/// index by one, which the keys below allow for.
function rangeTargets(id, model, from, to) {
  const out = { pre: [], runs: [], paras: [] };
  // How many characters (not UTF-16 units) the first `n` units of `text` are.
  const chars = (text, n) => [...text.slice(0, n)].length;
  let at = 0;
  for (const p of model.paragraphs || []) {
    const start = at;
    let pos = at;
    const hits = [];
    (p.runs || []).forEach((r, ri) => {
      const s = pos;
      pos += r.text.length;
      if (s < to && pos > from) hits.push({ ri, r, a: Math.max(from, s) - s, b: Math.min(to, pos) - s });
    });
    at = pos + 1;
    if (!(from <= pos && to > start)) continue;
    out.paras.push(`${id}:p${p.index}`);
    if (hits.length === 0) continue;
    const first = hits[0], last = hits[hits.length - 1];
    if (last.b < last.r.text.length) {
      out.pre.push({ split_run: { target: last.r.key, at: chars(last.r.text, last.b) } });
    }
    let shift = 0;
    if (first.a > 0) {
      out.pre.push({ split_run: { target: first.r.key, at: chars(first.r.text, first.a) } });
      shift = 1;
    }
    for (const h of hits) {
      out.runs.push({ key: `${id}:p${p.index}:r${h.ri + shift}`, text: h.r.text.slice(h.a, h.b), props: h.r.props });
    }
  }
  return out;
}

/// After a bar edit made while typing: the field follows the new look and
/// keeps the keyboard.
async function afterBarEdit() {
  const t = typing;
  if (!t) return;
  const model = await fetchTextModel(t.id);
  if (typing !== t) return;
  if (model) t.base = model;
  // The field shows the new look at once, and has the keyboard again.
  restyleTypeBox(t, true);
  syncBar();
}

/// One run-level op on every targeted run, as one transaction.
async function barRuns(op, fieldsFor) {
  if (pendAtCaret(op, fieldsFor)) return;
  await textJob(async () => {
    const t = await barTargets();
    if (!t || t.runs.length === 0) { setStatus("Select a shape with text first"); return; }
    await textEdit([...t.pre, ...t.runs.map((r) => ({ [op]: { target: r.key, ...fieldsFor(r) } }))], op);
    await afterBarEdit();
  });
}

/// One paragraph-level op on every targeted paragraph, as one transaction.
async function barParas(op, fields) {
  await textJob(async () => {
    const t = await barTargets();
    if (!t || t.paras.length === 0) { setStatus("Select a shape with text first"); return; }
    await textEdit(t.paras.map((target) => ({ [op]: { target, ...fields } })), op);
    await afterBarEdit();
  });
}

/// Bold, italic or underline: on for all of it unless all of it already is.
async function barToggle(field) {
  const isOn = (r) => {
    const p = r.props || {};
    return field === "underline" ? !!p.u && p.u !== "none" : !!p[field === "bold" ? "b" : "i"];
  };
  if (pendAtCaret("set_run_style", (r) => ({ [field]: !isOn(r) }))) return;
  await textJob(async () => {
    const t = await barTargets();
    if (!t || t.runs.length === 0) { setStatus("Select a shape with text first"); return; }
    const want = !t.runs.every(isOn);
    await textEdit(
      [...t.pre, ...t.runs.map((r) => ({ set_run_style: { target: r.key, [field]: want } }))],
      "set_run_style",
    );
    await afterBarEdit();
  });
}

/// Move the selected shapes in the drawing order, keeping their own order
/// among themselves: to the front they go bottom one first (so the top one
/// lands on top), to the back top one first, and by single steps in
/// whichever order stops them leapfrogging each other.
async function arrangeZ(direction) {
  let ids = slideShapes.filter((s) => picked.has(s.id)).map((s) => s.id);
  if (ids.length === 0) return;
  if (direction === "back" || direction === "forward") ids = ids.reverse();
  await postEdit({ ops: ids.map((target) => ({ reorder_shape_z: { target, direction } })) }, "reorder_shape_z");
}

/// Group the selected shapes into one.
async function groupPicked() {
  const targets = slideShapes.filter((s) => picked.has(s.id) && s.depth === 0).map((s) => s.id);
  if (targets.length < 2) { setStatus("Select two or more shapes to group them"); return; }
  if (typing || cellTyping) await stopTyping();
  const result = await postEdit({ ops: [{ group_shapes: { targets } }] }, "group_shapes");
  const created = result && (result.applied || []).map((a) => a.created).find(Boolean);
  if (created) await selectShape(created);
}

/// The Arrange dropdown: order, turning, lining up, spacing out and
/// grouping -- one dropdown for the family, under headings. Lining up
/// says what it will line the selection up WITH: several shapes with
/// each other, one shape with the slide.
function openArrangeMenu() {
  const several = picked.size > 1;
  const align = (edge) => () => alignShapes(edge);
  const groups = [
    ["Order", false, [
      ["Bring to front", () => arrangeZ("front"), "front"], ["Bring forward", () => arrangeZ("forward"), "forward"],
      ["Send backward", () => arrangeZ("backward"), "backward"], ["Send to back", () => arrangeZ("back"), "back"],
    ]],
    [several ? "Line up with each other" : "Line up with the slide", false, [
      ["Left", align("left"), "alignL"], ["Centre", align("center"), "alignC"], ["Right", align("right"), "alignR"],
      ["Top", align("top"), "alignT"], ["Middle", align("middle"), "alignM"], ["Bottom", align("bottom"), "alignB"],
    ]],
  ];
  if (picked.size >= 3) {
    groups.push(["Space out evenly", false, [
      ["Across", () => distributeShapes("horizontal"), "distH"], ["Down", () => distributeShapes("vertical"), "distV"],
    ]]);
  }
  groups.push(["Turn and flip", false, [
    ["Rotate right 90°", () => spin(90), "rotateRight"], ["Rotate left 90°", () => spin(-90), "rotateLeft"],
    ["Flip left to right", () => flip("h"), "flipH"], ["Flip top to bottom", () => flip("v"), "flipV"],
  ]]);
  groups.push(["Group", false, [several
    ? [`Group these ${picked.size} shapes`, groupPicked, "group"]
    : ["Ungroup", ungroupSelected, "ungroup"]]]);
  openSettings($("fbArrange"), groups);
}

/// Throw away every change made since the presentation was opened. It
/// asks first, being so much at once; Undo brings it all back.
async function resetAllAsk() {
  if (!dirty) { setStatus("There are no changes to discard"); return; }
  if (typing || cellTyping || typingStop) await stopTyping();
  if (await askUser({
    title: "Discard all changes?",
    text: "Every change made since this presentation was opened will be taken away. Undo (Ctrl+Z) brings them back.",
    ok: "Discard changes", okIcon: "discard", danger: true,
  }) !== "ok") return;
  await resetAll();
  setStatus("All changes discarded");
}

/// What the status line says after a setting this preview cannot draw.
const GAP_NOTE = "Saved in the file. This preview does not draw that yet \u2014 PowerPoint will show it.";

/// A dropdown of settings in groups, under a bar button. `groups` is
/// `[[heading, previewGap, [[label, run, icon], ...]], ...]`. A group this
/// preview cannot draw says so in its heading and again in the status line
/// once one of its choices is made -- a setting that changes the file and
/// nothing on screen must not look like a button that did nothing.
function openSettings(anchor, groups) {
  const items = [];
  for (const [heading, gap, choices] of groups) {
    items.push({ heading: gap ? `${heading} \u00b7 not shown in this preview` : heading });
    for (const [label, run, ic] of choices) {
      items.push({ label, ic, run: gap ? async () => { await run(); setStatus(GAP_NOTE); } : run });
    }
  }
  openMenu(anchor, items);
}

/// One op on the text BOX itself (where its text sits, how it fits): the
/// box being typed in, or every selected shape that can hold text.
async function boxOp(op, fields) {
  if (!typing) { await pickedOp(op, fields, ["sp"]); return; }
  await textJob(async () => {
    const t = typing;
    if (!t) return;
    await settleTyping(t);
    if (typing !== t) return;
    // The box itself may change shape with one of these (fitting, columns),
    // so this one has the engine draw the slide again: the field has to
    // sit on the box as it now is.
    if (!(await postEdit({ ops: [{ [op]: { target: t.id, ...fields } }] }, op))) return;
    t.stale = false;
    // The text's place in the box has been SET: the typing field follows
    // it, by the engine's word for where it now is.
    if (op === "set_shape_text_anchor") {
      if (fields.anchor === "top" || fields.anchor === "middle") anchorOf.set(t.id, fields.anchor);
      else anchorOf.delete(t.id);
      t.anchor = textAnchorOf(t.id);
    }
    await afterBarEdit();
  });
}

/// Strikethrough: on for all of it unless all of it already is.
async function barStrike() {
  const isStruck = (r) => !!(r.props && r.props.strike && r.props.strike !== "none");
  if (pendAtCaret("set_run_strike", (r) => ({ strike: isStruck(r) ? "none" : "single" }))) return;
  await textJob(async () => {
    const t = await barTargets();
    if (!t || t.runs.length === 0) { setStatus("Select a shape with text first"); return; }
    const struck = t.runs.every(isStruck);
    await textEdit(
      [...t.pre, ...t.runs.map((r) => ({ set_run_strike: { target: r.key, strike: struck ? "none" : "single" } }))],
      "set_run_strike",
    );
    await afterBarEdit();
  });
}

function openListMenu() {
  const list = (bullet) => () => barParas("set_paragraph_bullet", { bullet });
  const level = (n) => () => barParas("set_paragraph_level", { level: n });
  openSettings($("fbList"), [
    ["List", false, [["None", list("none"), "listNone"], ["Bullets", list({ char: "\u2022" }), "bullets"], ["Numbers", list({ auto_num: "arabicPeriod" }), "numbers"]]],
    ["List level", true, [["First", level(0), "paraAlign"], ["Second", level(1), "level"], ["Third", level(2), "indent"]]],
  ]);
}

function openSpacingMenu() {
  const line = (percent) => () => barParas("set_paragraph_line_spacing", { percent });
  const before = (points) => () => barParas("set_paragraph_space_before", { points });
  const after = (points) => () => barParas("set_paragraph_space_after", { points });
  const letters = (spacing_centipt) => () => barRuns("set_run_spacing", () => ({ spacing_centipt }));
  openSettings($("fbSpacing"), [
    ["Line spacing", false, [["Single", line(100), "lineGap1"], ["1.15", line(115), "lineGap2"], ["1.5", line(150), "lineGap3"], ["Double", line(200), "lineGap4"]]],
    ["Space before a paragraph", false, [["None", before(0), "before0"], ["Small", before(6), "before1"], ["Large", before(12), "before2"]]],
    ["Space after a paragraph", false, [["None", after(0), "after0"], ["Small", after(6), "after1"], ["Large", after(12), "after2"]]],
    ["Letter spacing", true, [["Tight", letters(-100), "trackTight"], ["Normal", letters(0), "trackNormal"], ["Loose", letters(200), "trackLoose"]]],
  ]);
}

function openCaseMenu() {
  const base = (v) => () => barRuns("set_run_baseline", () => ({ baseline_pct1000: v }));
  const strike = (v) => () => barRuns("set_run_strike", () => ({ strike: v }));
  const under = (v) => () => barRuns("set_run_underline", () => ({ underline: v }));
  const caps = (v) => () => barRuns("set_run_caps", () => ({ caps: v }));
  openSettings($("fbCase"), [
    ["Raised or lowered", false, [["Normal", base(0), "plainText"], ["Superscript", base(30000), "super"], ["Subscript", base(-25000), "sub"]]],
    ["Strikethrough", false, [["None", strike("none"), "strikeNone"], ["Single", strike("single"), "strikeOne"], ["Double", strike("double"), "strikeTwo"]]],
    ["Underline", false, [["None", under("none"), "underNone"], ["Single", under("single"), "underline"], ["Double", under("double"), "underTwo"]]],
    ["Capitals", true, [["As typed", caps("none"), "case"], ["Small capitals", caps("small"), "smallCaps"], ["All capitals", caps("all"), "caps"]]],
  ]);
}

function openBoxMenu() {
  const anchor = (v) => () => boxOp("set_shape_text_anchor", { anchor: v });
  const fit = (v) => () => boxOp("set_shape_autofit", { autofit: v });
  const wrap = (v) => () => boxOp("set_shape_text_wrap", { wrap: v });
  const cols = (n) => () => boxOp("set_shape_text_columns", { count: n });
  const turn = (v) => () => boxOp("set_shape_text_vertical", { vert: v });
  const rtl = (v) => () => barParas("set_paragraph_direction", { rtl: v });
  openSettings($("fbBox"), [
    ["Where the text sits in its box", false, [["Top", anchor("top"), "top"], ["Middle", anchor("middle"), "middle"], ["Bottom", anchor("bottom"), "bottom"]]],
    ["When the text does not fit", true, [["Leave it", fit("none"), "overflow"], ["Shrink the text", fit("shrink"), "shrink"], ["Grow the box", fit("resize"), "grow"]]],
    ["Lines", true, [["Wrap inside the box", wrap(true), "wrap"], ["Keep on one line", wrap(false), "noWrap"]]],
    ["Columns", true, [["One", cols(1), "col1"], ["Two", cols(2), "col2"], ["Three", cols(3), "col3"]]],
    ["Direction of the text", true, [["Across", turn("horizontal"), "across"], ["Turned to read downwards", turn("rotate90"), "readDown"],
      ["Turned to read upwards", turn("rotate270"), "readUp"], ["Stacked", turn("stacked"), "stacked"]]],
    ["Reading direction", true, [["Left to right", rtl(false), "ltr"], ["Right to left", rtl(true), "rtl"]]],
  ]);
}

function openLinkPop() {
  const wasOpen = !$("linkPop").hidden;
  closePops();
  if (wasOpen) return;
  placePop($("linkPop"), $("fbLink"));
  $("fbLinkUrl").focus();
}

/// Put a link on the targeted text, or take it off.
async function applyLink(remove) {
  let url = $("fbLinkUrl").value.trim();
  if (!remove && url === "") { setStatus("Type the web address the text should open"); return; }
  // An address typed the way people type one ("www...") is given the
  // secure web scheme. The address is the user's own data: it is written
  // into the document and never fetched, loaded or followed by this page.
  if (!remove && !/^[a-z][a-z0-9+.-]*:/i.test(url)) url = "https:" + "//" + url;
  $("linkPop").hidden = true;
  await barRuns("set_run_hyperlink", () => ({ url: remove ? null : url }));
  setStatus(remove ? "Link removed" : "Link added \u2014 it opens when the text is clicked in a slide show");
}

const ALIGN_CHOICES = [["left", "Left"], ["center", "Centre"], ["right", "Right"], ["justify", "Justify"]];

/// The alignment dropdown, under whichever Align button was pressed.
function openAlignMenu(anchor) {
  openMenu(anchor, ALIGN_CHOICES.map(([value, label]) => ({
    label,
    icon: anchor.querySelector(".al-" + value),
    hint: anchor.dataset.al === value ? "\u2713" : "",
    run: () => barParas("set_paragraph_align", { align: value }),
  })));
}

/// The text-colour and highlight palettes, opened under whichever button
/// was pressed: the bar's, or the one at the text.
function pickTextColour(anchor) {
  const run = firstRunOf(typing ? typing.base : selectedText);
  openPalette(anchor, {
    value: run && run.props && run.props.color ? run.props.color.srgb : "",
    onPick: (hex) => barRuns("set_run_style", () => ({ color_rgb: hex })),
  });
}

function pickHighlight(anchor) {
  // The swatch marked as current is the highlight the text at the caret
  // (or the first of the selected shape's text) has now, if it has one.
  const run = typing ? caretLook(typing) : firstRunOf(selectedText);
  openPalette(anchor, {
    value: (run && run.highlight) || lastHlHex,
    // "No highlight" takes it off: the op's `color_rgb: null`. Like any
    // other choice here it goes to the selection, or to what is typed next.
    none: "No highlight",
    onPick: (hex) => {
      if (hex) lastHlHex = hex;
      barRuns("set_run_highlight", () => ({ color_rgb: hex }));
    },
  });
}

const clampPt = (pt) => Math.round(Math.min(400, Math.max(1, pt)) * 100);

/// Text size: `by` steps each run from its own size; `to` sets them all.
async function barSize(by, to) {
  if (to !== null && !(Number.isFinite(to) && to > 0)) {
    setStatus("Text size is a number of points, such as 18");
    return;
  }
  await barRuns("set_run_style", (r) => ({
    size_centipt: to !== null ? clampPt(to) : clampPt(((r.props && r.props.sz_centipt) || 1800) / 100 + by),
  }));
}

async function barFont(face) {
  if (selectedId) faceOf.set(selectedId, face);
  await barRuns("set_run_font", () => ({ typeface: face }));
  // A font this preview has no face for changes the file and nothing on
  // screen, which must not look like a control that did nothing.
  if (face && !OWN_FACES[face.trim().toLowerCase()]) {
    setStatus(`${face} is saved in the file. This preview draws it in a stand-in font \u2014 PowerPoint will show the real one.`);
  }
}

async function barBackground(hex) {
  lastBgHex = hex;
  const fill = hex ? { solid: hex } : "none";
  await postEdit({ ops: [{ set_slide_background: { slide: current, fill } }] }, "set_slide_background");
  syncBar();
}

