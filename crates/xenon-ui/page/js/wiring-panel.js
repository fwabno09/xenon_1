// --- Wiring for everything added above -------------------------------------
$("delSlideBtn").addEventListener("click", deleteSlide);
$("dupSlideBtn").addEventListener("click", duplicateSlide);
$("slideLeft").addEventListener("click", () => moveSlide(current - 1));
$("slideRight").addEventListener("click", () => moveSlide(current + 1));
$("moveSlideBtn").addEventListener("click", () => {
  // The box is 1-based, the op is 0-based.
  const raw = $("moveTo").value.trim();
  if (raw === "") { logEdit("Enter the slide number to move to", "bad"); return; }
  moveSlide(Math.round(Number(raw)) - 1);
});
$("applyFont").addEventListener("click", applyFont);
$("applyHl").addEventListener("click", applyHl);
$("applyStrike").addEventListener("click", () =>
  runOp("set_run_strike", { strike: $("tStrike").value }));
$("applyCaps").addEventListener("click", () =>
  runOp("set_run_caps", { caps: $("tCaps").value }));
$("applySpc").addEventListener("click", applySpc);
$("applyBase").addEventListener("click", applyBase);
$("applyLvl").addEventListener("click", applyLvl);
$("applyIndent").addEventListener("click", applyIndent);
$("applyRtl").addEventListener("click", () =>
  shapeOp("set_paragraph_direction", paraTarget(), { rtl: $("pRtl").value === "true" }));
$("applyAnchor").addEventListener("click", () =>
  shapeOp("set_shape_text_anchor", selectedId, { anchor: $("bAnchor").value }));
$("applyWrap").addEventListener("click", () =>
  shapeOp("set_shape_text_wrap", selectedId, { wrap: $("bWrap").value === "true" }));
$("applyInset").addEventListener("click", applyInset);
$("applyLine2").addEventListener("click", () =>
  spacingOp("set_paragraph_line_spacing", "percent", $("pLine").value));
$("applyBefore").addEventListener("click", () =>
  spacingOp("set_paragraph_space_before", "points", $("pBefore").value));
$("applyAfter").addEventListener("click", () =>
  spacingOp("set_paragraph_space_after", "points", $("pAfter").value));
$("applyVert").addEventListener("click", () =>
  shapeOp("set_shape_text_vertical", selectedId, { vert: $("bVert").value }));
$("applyAutofit").addEventListener("click", () =>
  shapeOp("set_shape_autofit", selectedId, { autofit: $("bAutofit").value }));
$("applyULine").addEventListener("click", () =>
  runOp("set_run_underline", { underline: $("tULine").value }));
$("applyLang").addEventListener("click", applyLang);
$("toggleHidden").addEventListener("click", toggleHidden);
$("applySlideName").addEventListener("click", applySlideName);
$("applyPageSize").addEventListener("click", applyPageSize);
$("applyDash").addEventListener("click", () =>
  shapeOp("set_shape_line_dash", selectedId, { dash: $("lnDash").value }));
$("applyJoin").addEventListener("click", () =>
  shapeOp("set_shape_line_join", selectedId, { join: $("lnJoin").value }));
$("applyCap").addEventListener("click", () =>
  shapeOp("set_shape_line_cap", selectedId, { cap: $("lnCap").value }));
$("applyArrows").addEventListener("click", applyArrows);
$("applyGeometry").addEventListener("click", () =>
  shapeOp("set_shape_geometry", selectedId, { preset: $("geoPreset").value }));
$("applyAdjust").addEventListener("click", applyAdjust);
$("applySoftEdge").addEventListener("click", () => {
  const v = intOrNull("softEdge");
  if (v === null || v < 0) { logEdit("Enter a soft-edge radius in EMU (12 700 = 1 pt)", "bad"); return; }
  shapeOp("set_shape_soft_edge", selectedId, { radius_emu: v });
});
$("clearSoftEdge").addEventListener("click", () =>
  shapeOp("set_shape_soft_edge", selectedId, { radius_emu: null }));
$("applyName").addEventListener("click", () =>
  shapeOp("set_shape_name", selectedId, { name: $("spName").value }));
$("hideShape").addEventListener("click", () =>
  shapeOp("set_shape_hidden", selectedId, { hidden: true }));
$("showShape").addEventListener("click", () =>
  shapeOp("set_shape_hidden", selectedId, { hidden: false }));
/// Transparency boxes hold the percentage people think in; the engine
/// takes opacity in thousandths of a percent.
function alphaOp(op, box) {
  const t = intOrNull(box);
  if (t === null || t < 0 || t > 100) {
    logEdit("Transparency is a percentage from 0 (solid) to 100 (invisible)", "bad");
    return;
  }
  shapeOp(op, selectedId, { alpha_pct1000: (100 - t) * 1000 });
}
$("applyFillAlpha").addEventListener("click", () => alphaOp("set_shape_fill_alpha", "fillAlpha"));
$("applyLnAlpha").addEventListener("click", () => alphaOp("set_shape_line_alpha", "lnAlpha"));
// Every transition control applies as it is changed, and the slide plays
// the result: a choice that waited for a second button looked, to anyone
// who did not press it, like a control that did nothing.
$("trEffect").addEventListener("change", () => {
  paintTransitionDirs($("trDir").value);
  applyTransitionNow();
});
for (const id of ["trDir", "trSpeed", "trBlack"]) $(id).addEventListener("change", applyTransitionNow);
for (const id of ["advClick", "advAfter"]) $(id).addEventListener("change", applyAdvance);
$("applyTransition").addEventListener("click", () =>
  previewTransition(slideFlags[current] && slideFlags[current].transition));
$("fbEdit").addEventListener("click", () => openMenu($("fbEdit"), [
  { label: "Undo", ic: "undo", hint: "Ctrl+Z", run: () => stepHistory(true) },
  { label: "Redo", ic: "redo", hint: "Ctrl+Y", run: () => stepHistory(false) },
  { label: "Cut", ic: "cut", hint: "Ctrl+X", run: () => copySelection(true) },
  { label: "Copy", ic: "copy", hint: "Ctrl+C", run: () => copySelection(false) },
  { label: "Paste", ic: "paste", hint: "Ctrl+V", run: pasteClip },
  { label: "Duplicate", ic: "duplicate", hint: "Ctrl+D", run: () => (selectedId ? duplicateSelected() : duplicateSlide()) },
  { label: "Select all", ic: "selectAll", hint: "Ctrl+A", run: selectAllShapes },
  { label: "Delete", ic: "trash", hint: "Del", run: () => (selectedId ? deleteSelected() : setStatus("Select a shape to delete it")) },
  { label: "Discard all changes\u2026", ic: "discard", run: resetAllAsk },
]));
$("fbArrange").addEventListener("click", openArrangeMenu);
$("fbUndo").addEventListener("click", () => stepHistory(true));
$("saveState").addEventListener("click", () => saveHere());
$("insImage").addEventListener("click", () => {
  pictureBoxWaiting = null;
  $("imgFile").value = "";
  $("imgFile").click();
});
$("imgFile").addEventListener("change", () => {
  const file = $("imgFile").files && $("imgFile").files[0];
  // Chosen from an empty picture box, the picture is for that box.
  const into = pictureBoxWaiting;
  pictureBoxWaiting = null;
  closePops();
  if (file) insertImageFile(file, null, into);
});
// A picture file dropped on the editor goes on the slide where it lands.
// Dropped anywhere else (the start page, a sheet) it is turned away
// rather than left to the browser, which would open the file in place of
// the editor.
document.addEventListener("dragover", (e) => {
  if (!dragHasFiles(e)) return;
  e.preventDefault();
  const editing = slideCount > 0 && $("start").hidden && !presenting;
  e.dataTransfer.dropEffect = editing ? "copy" : "none";
});
document.addEventListener("drop", (e) => {
  if (!dragHasFiles(e)) return;
  e.preventDefault();
  if (slideCount === 0 || !$("start").hidden || presenting) return;
  const file = [...e.dataTransfer.files].find((f) => /^image\//.test(f.type));
  if (!file) { setStatus("Only a picture can be dropped on a slide"); return; }
  // On an empty picture box it fills that box; anywhere else it lies loose.
  insertImageFile(file, slideFraction(e), pictureBoxAt(e));
});
$("fbRedo").addEventListener("click", () => stepHistory(false));
$("fbCrop").addEventListener("click", () => {
  if (cropping) finishCrop(true);
  else if (selectedId) startCrop(selectedId);
});
$("fbCropReset").addEventListener("click", uncropAll);
$("canvasWrap").addEventListener("pointerdown", marqueeStart);
$("notesStrip").addEventListener("input", notesTyped);
$("notesStrip").addEventListener("blur", notesLeft);
$("notesStrip").addEventListener("keydown", notesKeyDown);
// The strip is not the slide: typing that was going on there is over.
$("notesStrip").addEventListener("focus", () => { if (typing || cellTyping) stopTyping(); });
$("notesBar").prepend(icon("notes"));
for (const b of document.querySelectorAll(".alignRow button")) {
  b.addEventListener("click", () => alignShapes(b.dataset.align));
}
$("distH").addEventListener("click", () => distributeShapes("horizontal"));
$("distV").addEventListener("click", () => distributeShapes("vertical"));
$("pNotes").addEventListener("click", (e) => { e.stopPropagation(); togglePresentNotes(); });
paintArrangeNote();
$("applyAltText").addEventListener("click", applyAltText);
$("applyBulSz").addEventListener("click", applyBulSz);
$("applyBulClr").addEventListener("click", applyBulClr);
$("applyBulFont").addEventListener("click", applyBulFont);
$("applyCols").addEventListener("click", applyCols);
$("applyCtr").addEventListener("click", () =>
  shapeOp("set_shape_text_anchor_center", selectedId, { center: $("bCtr").value === "true" }));
$("homeBtn").addEventListener("click", goHome);
// A press on Xenon through the dimming of an open window is a press on
// Xenon: the window shuts (its own handler has done that) and it works the
// first time. A question is the exception -- it has to be answered.
document.addEventListener("click", (e) => {
  if (askDone || slideCount === 0 || !e.target.classList || !e.target.classList.contains("modal")) return;
  const r = $("homeBtn").getBoundingClientRect();
  if (e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom) {
    e.target.hidden = true;
    goHome();
  }
});
$("askCancel").addEventListener("click", () => answerAsk(null));
$("askOther").addEventListener("click", () => answerAsk("other"));
$("askOk").addEventListener("click", () => answerAsk("ok"));
$("startOpen").addEventListener("click", openPicker);
$("startNew").addEventListener("click", newDeck);
$("recentClear").addEventListener("click", clearRecents);
$("gOpen").addEventListener("click", openFromGoogle);
$("gLink").addEventListener("keydown", (e) => { if (e.key === "Enter") openFromGoogle(); });
$("gCancel").addEventListener("click", stopGoogleWatch);
$("startAbout").addEventListener("click", openAbout);
$("browseBtn").addEventListener("click", openPicker);
$("pickClose").addEventListener("click", closePicker);
$("pickUp").addEventListener("click", () => browseTo($("pickUp").dataset.to || ""));
$("pickGo").addEventListener("click", () => {
  const typed = $("pickPath").value.trim();
  if (!typed) return;
  closePicker();
  $("path").value = typed;
  openDeck();
});
$("pickPath").addEventListener("keydown", (e) => { if (e.key === "Enter") $("pickGo").click(); });
$("picker").addEventListener("click", (e) => { if (e.target === $("picker")) closePicker(); });

for (const b of document.querySelectorAll(".optBtn")) {
  b.addEventListener("click", () => openOptions(b.dataset.opt));
}
$("applyXfrm").addEventListener("click", () => applyTransform(null, "set_shape_transform"));
$("nLeft").addEventListener("click", () => nudge(-1, 0));
$("nRight").addEventListener("click", () => nudge(1, 0));
$("nUp").addEventListener("click", () => nudge(0, -1));
$("nDown").addEventListener("click", () => nudge(0, 1));
$("rotCcw").addEventListener("click", () => spin(-15));
$("rotCw").addEventListener("click", () => spin(15));
$("flipH").addEventListener("click", () => flip("h"));
$("flipV").addEventListener("click", () => flip("v"));
$("addShapeBtn").addEventListener("click", addShape);
$("applyStyle").addEventListener("click", () => applyRunStyle(null));
$("styB").addEventListener("click", () => toggleRunStyle("bold"));
$("styI").addEventListener("click", () => toggleRunStyle("italic"));
$("styU").addEventListener("click", () => toggleRunStyle("underline"));
// Tabs. The panel's own class decides which section shows (see the
// stylesheet), so switching is one attribute write and no layout work.
for (const tab of document.querySelectorAll(".tab")) {
  tab.addEventListener("click", () => showTab(tab.dataset.tab));
}
$("stripAdd").addEventListener("click", () => openSlideKinds($("stripAdd")));
for (const tool of document.querySelectorAll(".tool[data-draw]")) {
  tool.addEventListener("click", () => armDraw(tool.dataset.draw, {
    preset: tool.dataset.preset, arrow: tool.dataset.arrow, name: tool.dataset.name,
  }));
}
buildTableGrid();
$("fbInsert").addEventListener("click", openInsert);
$("fbThemes").addEventListener("click", openThemes);
$("themeBack").addEventListener("click", () => applyTheme("original"));
$("themePop").addEventListener("mousedown", (e) => { if (e.target.closest("button")) e.preventDefault(); });
$("insertPop").addEventListener("mousedown", (e) => { if (e.target.closest("button")) e.preventDefault(); });
$("slidePop").addEventListener("mousedown", (e) => { if (e.target.closest("button")) e.preventDefault(); });
for (const b of document.querySelectorAll("#insertPop [data-chart]")) {
  b.addEventListener("click", () => openChartSheet(b.dataset.chart));
}
for (const b of document.querySelectorAll("#insertPop [data-diagram]")) {
  b.addEventListener("click", () => insertDiagram(b.dataset.diagram));
}
$("chartClose").addEventListener("click", closeChartSheet);
$("chartInsert").addEventListener("click", insertChart);
$("chartSheet").addEventListener("click", (e) => { if (e.target === $("chartSheet")) closeChartSheet(); });
for (const id of ["chartName", "chartLabels", "chartValues"]) {
  $(id).addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); insertChart(); } });
}
$("drawLayer").addEventListener("pointerdown", drawStart);
$("drawLayer").addEventListener("pointermove", drawMove);
$("drawLayer").addEventListener("pointerup", drawEnd);
$("drawLayer").addEventListener("pointercancel", drawCancel);

