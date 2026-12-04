// --- The format bar, the palette and the typing field ----------------------
buildPalette();
initColourFields();
// A press on a bar button or a swatch must not take the keyboard away from
// the typing field: the click still happens, the focus stays put.
for (const id of ["fmtBar", "palette", "menu"]) {
  $(id).addEventListener("mousedown", (e) => {
    if (e.target.closest("button")) e.preventDefault();
  });
}
document.addEventListener("pointerdown", (e) => {
  proofMenuSeq++;
  if (!$("palette").hidden && !e.target.closest("#palette") && !(palAnchor && palAnchor.contains(e.target))) {
    closePalette();
  }
  if (!$("menu").hidden && !e.target.closest("#menu") && !(menuAnchor && menuAnchor.contains(e.target))) {
    closeMenu();
  }
  if (!$("insertPop").hidden && !e.target.closest("#insertPop") && !$("fbInsert").contains(e.target)) {
    $("insertPop").hidden = true;
  }
  if (!$("themePop").hidden && !e.target.closest("#themePop") && !$("fbThemes").contains(e.target)) {
    $("themePop").hidden = true;
  }
  if (!$("linkPop").hidden && !e.target.closest("#linkPop") && !$("fbLink").contains(e.target)) {
    $("linkPop").hidden = true;
  }
  // The kinds of slide shut on a press anywhere but themselves and the
  // button that opened them, which shuts them itself.
  if (!$("slidePop").hidden && !e.target.closest("#slidePop, #stripAdd, #addSlideBtn")) {
    $("slidePop").hidden = true;
  }
  // An options dropdown shuts on a press anywhere but itself, its own
  // button, or a palette or menu it opened.
  if (optionsOpen && !e.target.closest("#edit, .optBtn, #palette, #menu")) closeOptions();
}, true);
$("palNone").addEventListener("click", () => choosePaletteColour(null));
// The format bar scrolls sideways when it is wider than the window: the
// wheel scrolls it (at once -- the glide is for the arrows and for the
// bar moving by itself), and an arrow stands at each edge with more past it.
$("fmtBar").addEventListener("wheel", (e) => {
  const bar = $("fmtBar");
  if (bar.scrollWidth <= bar.clientWidth || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
  bar.scrollTo({ left: bar.scrollLeft + e.deltaY, behavior: "instant" });
  e.preventDefault();
}, { passive: false });
$("fmtBar").addEventListener("scroll", paintBarEdges);
$("barBack").addEventListener("click", () => pageBar(-1));
$("barMore").addEventListener("click", () => pageBar(1));
window.addEventListener("resize", paintBarEdges);
$("palApply").addEventListener("click", useCustomColour);
$("palHex").addEventListener("keydown", (e) => {
  if (e.key === "Enter") { e.preventDefault(); useCustomColour(); }
  if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); closePalette(); refocusTyping(); }
});
$("palNative").addEventListener("input", () => { $("palHex").value = $("palNative").value.slice(1).toUpperCase(); });
$("palNative").addEventListener("change", useCustomColour);

$("saveTop").addEventListener("click", openSave);
$("fbBg").addEventListener("click", () => openPalette($("fbBg"), {
  value: lastBgHex || "", none: "No background fill", onPick: barBackground,
}));
$("fbFill").addEventListener("click", () => {
  const fill = selectedShape && selectedShape.fill && selectedShape.fill.resolved;
  openPalette($("fbFill"), {
    value: fill && fill.srgb ? fill.srgb : "", none: "No fill",
    onPick: (hex) => pickedOp("set_shape_fill", { fill: hex ? { solid: hex } : "none" }, ["sp"]),
  });
});
$("fbLine").addEventListener("click", () => openPalette($("fbLine"), {
  value: lastLineHex || "",
  onPick: (hex) => { lastLineHex = hex; pickedOp("set_shape_line", { color_rgb: hex }, ["sp", "cxnSp"]); },
}));
$("fbLineW").addEventListener("click", () => openMenu($("fbLineW"),
  [["Hairline", 0.25], ["Thin", 0.75], ["1 pt", 1], ["2 pt", 2], ["3 pt", 3], ["4.5 pt", 4.5], ["6 pt", 6]].map(([label, pt], i) => ({
    label, ic: `weight${i + 1}`, run: () => pickedOp("set_shape_line", { width_emu: Math.round(pt * 12700) }, ["sp", "cxnSp"]),
  }))));
$("fbFont").addEventListener("change", () => { if ($("fbFont").value) barFont($("fbFont").value); });
$("fbSzDn").addEventListener("click", () => barSize(-1, null));
$("fbSzUp").addEventListener("click", () => barSize(1, null));
$("fbSz").addEventListener("keydown", (e) => {
  if (e.key === "Enter") { e.preventDefault(); $("fbSz").blur(); }
});
$("fbSz").addEventListener("change", () => barSize(0, Number($("fbSz").value.trim().replace(",", "."))));
$("fbB").addEventListener("click", () => barToggle("bold"));
$("fbI").addEventListener("click", () => barToggle("italic"));
$("fbU").addEventListener("click", () => barToggle("underline"));
$("fbColor").addEventListener("click", () => pickTextColour($("fbColor")));
$("fbHl").addEventListener("click", () => pickHighlight($("fbHl")));
// One Align button; it opens the four choices, with the one in force ticked.
$("fbAlign").addEventListener("click", () => openAlignMenu($("fbAlign")));
$("fbStrike").addEventListener("click", barStrike);
$("fbList").addEventListener("click", openListMenu);
$("fbSpacing").addEventListener("click", openSpacingMenu);
$("fbCase").addEventListener("click", openCaseMenu);
$("fbBox").addEventListener("click", openBoxMenu);
$("fbLink").addEventListener("click", openLinkPop);
$("fbLinkApply").addEventListener("click", () => applyLink(false));
$("fbLinkRemove").addEventListener("click", () => applyLink(true));
$("fbLinkUrl").addEventListener("keydown", (e) => {
  if (e.key === "Enter") { e.preventDefault(); applyLink(false); }
  if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); closePops(); refocusTyping(); }
});
$("fbDup").addEventListener("click", duplicateSelected);
$("fbDel").addEventListener("click", deleteSelected);

$("typeBox").addEventListener("input", () => {
  if (!typing) return;
  const t = typing;
  const box = $("typeBox");
  // Emptied right out: one empty line to type on.
  if (!box.firstChild) {
    const line = textNode("div", "tp", "");
    line.append(document.createElement("br"));
    box.append(line);
    setTypeSel(0, 0);
  }
  // A pending piece that now has a letter in it no longer needs the
  // zero-width space the caret was standing on.
  for (const span of box.querySelectorAll("span[data-pend]")) {
    if (shownLength(span) === 0) continue;
    const walker = document.createTreeWalker(span, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const at = node.nodeValue.indexOf("\u200b");
      if (at >= 0 && node.nodeValue.length > 1) node.deleteData(at, 1);
    }
  }
  renumberTypeBox();
  t.value = typeValue();
  // Sent when the typing pauses, never per keystroke -- and quietly: see
  // `flushSession`.
  clearTimeout(t.timer);
  t.timer = setTimeout(() => { flushSession(t); }, 900);
});
// Moving the caret or the selection changes what the bar is describing, and
// is remembered for when the keyboard comes back from a box in the bar.
let selTick = 0;
document.addEventListener("selectionchange", () => {
  if (!typing) return;
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !$("typeBox").contains(sel.anchorNode)) return;
  // A pending piece nobody typed in is dropped once the caret has left it:
  // the formatting was for the next letter there, and there was none.
  for (const span of $("typeBox").querySelectorAll("span[data-pend]")) {
    if (shownLength(span) === 0 && !span.contains(sel.anchorNode)) span.remove();
  }
  typing.sel = typeSel();
  if (typedIssues.length) paintTypedProof();
  cancelAnimationFrame(selTick);
  selTick = requestAnimationFrame(() => { if (typing) syncBar(); });
});
$("typeBox").addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    // Esc closes what is on top first: a pop-up, then the typing itself.
    if (!$("palette").hidden || !$("menu").hidden || !$("linkPop").hidden || optionsOpen) closePops();
    else stopTyping();
    return;
  }
  if (e.key === "Enter" && e.shiftKey) {
    e.preventDefault();
    document.execCommand("insertParagraph");
    return;
  }
  if (e.key === "Tab") { e.preventDefault(); return; }
  if ((e.ctrlKey || e.metaKey) && !e.altKey) {
    const field = { b: "bold", i: "italic", u: "underline" }[e.key.toLowerCase()];
    if (field) { e.preventDefault(); barToggle(field); }
  }
});
// Formatting reaches the document through the bar's ops and nothing else:
// the browser's own bold, its drag-and-drop and a styled paste are all
// turned away, and a paste arrives as the plain text it holds.
$("typeBox").addEventListener("beforeinput", (e) => {
  if ((e.inputType || "").startsWith("format") || e.inputType === "insertFromDrop") e.preventDefault();
  // A line break inside a paragraph is not something the typing can carry
  // yet: wherever one comes from, it starts a new line instead.
  if (e.inputType === "insertLineBreak") { e.preventDefault(); document.execCommand("insertParagraph"); }
});
$("typeBox").addEventListener("input", () => {
  if (!typing) return;
  proofMenuSeq++;
  closeMenu();
  scheduleTypedProof();
});
$("typeBox").addEventListener("click", typedProofClick);
$("typeBox").addEventListener("compositionstart", () => { if (typing) typing.composing = true; });
$("typeBox").addEventListener("compositionend", () => { if (typing) typing.composing = false; });
$("typeBox").addEventListener("drop", (e) => e.preventDefault());
$("typeBox").addEventListener("paste", (e) => {
  e.preventDefault();
  const text = (e.clipboardData && e.clipboardData.getData("text/plain")) || "";
  // Line by line, so each pasted line becomes a line of the field.
  text.replace(/\r\n?/g, "\n").split("\n").forEach((line, i) => {
    if (i > 0) document.execCommand("insertParagraph");
    if (line) document.execCommand("insertText", false, line.replace(/[\u000b\u200b]/g, " "));
  });
});
// A table's cells: the field for the one being typed in, and the Table
// button in the bar.
$("cellBox").addEventListener("keydown", cellKeyDown);
$("cellBox").addEventListener("input", cellTyped);
$("cellBox").addEventListener("paste", cellPasted);
$("cellBox").addEventListener("drop", (e) => e.preventDefault());
$("cellBox").addEventListener("compositionstart", () => { if (cellTyping) cellTyping.composing = true; });
$("cellBox").addEventListener("compositionend", () => { if (cellTyping) cellTyping.composing = false; });
// A press in the field is typing, not a press on the slide under it.
$("cellBox").addEventListener("pointerdown", (e) => e.stopPropagation());
$("cellBox").addEventListener("click", (e) => e.stopPropagation());
$("fbTable").addEventListener("click", openTableMenu);
// The field's size is its text's when that is larger than its cell, and
// the strips along a table's lines are as thick as its cells leave room
// for: both are measured in pixels, so both are measured again when the
// slide is shown at another size.
if (window.ResizeObserver) new ResizeObserver(() => { if (tableEl && !tableEl.hidden) paintTable(); }).observe($("overlay"));
window.addEventListener("pointermove", dragMove);
// Which handles fit, and where the knob has room, depend on the size of things.
window.addEventListener("resize", () => paintOverlay());
window.addEventListener("pointerup", dragEnd);
window.addEventListener("pointercancel", dragEnd);
window.addEventListener("resize", () => { closePops(); layoutTypeBox(); });

$("applyGrad").addEventListener("click", applyGradient);
$("applyPic").addEventListener("click", () => {
  if (!selectedId) { logEdit("Select a shape first", "bad"); return; }
  $("picFile").click();
});
$("picFile").addEventListener("change", (e) => {
  const file = e.target.files && e.target.files[0];
  // Cleared so choosing the SAME file twice in a row still fires.
  e.target.value = "";
  pickPicture(file);
});
$("applyFill").addEventListener("click", () => applyFill("solid"));
$("clearFill").addEventListener("click", () => applyFill("none"));
$("applyAlign").addEventListener("click", applyAlign);
$("zBack").addEventListener("click", () => moveZ("back"));
$("zBackward").addEventListener("click", () => moveZ("backward"));
$("zForward").addEventListener("click", () => moveZ("forward"));
$("zFront").addEventListener("click", () => moveZ("front"));
$("dupBtn").addEventListener("click", duplicateSelected);
$("applyLine").addEventListener("click", applyLine);
$("addSlideBtn").addEventListener("click", () => openSlideKinds($("addSlideBtn")));
for (const kind of document.querySelectorAll("#slidePop button[data-layout]")) {
  kind.addEventListener("click", () => addSlide(kind.dataset.layout));
}
$("addTitleBtn").addEventListener("click", addTitle);
$("applyBg").addEventListener("click", () => applyBackground("solid"));
$("clearBg").addEventListener("click", () => applyBackground("none"));
$("groupBtn").addEventListener("click", groupSelected);
$("clearGroupSet").addEventListener("click", () => { groupSet.clear(); paintGroupSet(); });
$("ungroupBtn").addEventListener("click", ungroupSelected);
$("shadowOn").addEventListener("click", () => setShadow(true));
$("shadowOff").addEventListener("click", () => setShadow(false));
$("bulNone").addEventListener("click", () => setBullet("none"));
$("bulDot").addEventListener("click", () => setBullet("dot"));
$("bulNum").addEventListener("click", () => setBullet("num"));
$("insPara").addEventListener("click", insertParagraph);
$("delPara").addEventListener("click", deleteParagraph);
$("insRun").addEventListener("click", insertRun);
$("delRun").addEventListener("click", deleteRun);
$("setLink").addEventListener("click", () => setLink(false));
$("clearLink").addEventListener("click", () => setLink(true));
// Changing the coordinate re-reads what the engine says about it, so the
// style boxes and B/I/U always describe the run actually addressed.
$("pIdx").addEventListener("change", seedStyleFields);
$("rIdx").addEventListener("change", seedStyleFields);
$("deleteShapeBtn").addEventListener("click", deleteSelected);
$("resetBtn").addEventListener("click", resetAll);
$("saveBtn").addEventListener("click", openSave);
$("saveClose").addEventListener("click", closeSave);
$("saveDownload").addEventListener("click", downloadSaved);
$("saveWrite").addEventListener("click", writeSaved);
$("saveSheet").addEventListener("click", (e) => { if (e.target === $("saveSheet")) closeSave(); });
// Clicking empty space clears the selection, the way a canvas app does --
// and "empty space" includes the slide image itself between shapes, not only
// the margin around it. The overlay is `pointer-events: none` except on its
// hit boxes, so a click that lands on a shape never reaches here.
$("stage").addEventListener("click", (e) => {
  if (hitPress) return;
  if (e.target === $("stage") || e.target === $("stageView") || e.target === $("slide") || e.target === $("overlay")) {
    clearSelection();
  }
});
// How large the slide is shown: the buttons under it, Ctrl with the
// wheel over it; and what has to follow when its size on screen changes.
$("zoomOut").addEventListener("click", () => zoomStep(-1));
$("zoomIn").addEventListener("click", () => zoomStep(1));
$("zoomMenu").addEventListener("click", openZoomMenu);
$("stageView").addEventListener("wheel", zoomWheel, { passive: false });
$("stageView").addEventListener("scroll", stageScrolled);
window.addEventListener("resize", stageResized);
if (window.ResizeObserver) new ResizeObserver(stageResized).observe($("stageView"));
// One point of the slide at the size the slide is shown, for the prompts
// of empty boxes: kept as the slide is zoomed and the window resized.
if (window.ResizeObserver) new ResizeObserver(noteSlideScale).observe($("overlay"));

$("presentBtn").addEventListener("click", () => enterPresent());
$("presentMore").addEventListener("click", openPresentMenu);
$("pvExit").addEventListener("click", exitPresent);
$("pvPrev").addEventListener("click", () => presentShow(nextShown(presentAt - 1, -1)));
$("pvNext").addEventListener("click", presentNext);
$("pvNowImg").addEventListener("click", presenterSlideClicked);
$("pvPause").addEventListener("click", toggleClock);
$("pvReset").addEventListener("click", resetClock);
$("pvOpen").addEventListener("click", reopenAudience);
// The audience's window does not outlive the page that runs it.
window.addEventListener("pagehide", stopPresenter);
$("pExit").addEventListener("click", exitPresent);
$("pPrev").addEventListener("click", (e) => { e.stopPropagation(); presentShow(nextShown(presentAt - 1, -1)); });
$("pNext").addEventListener("click", (e) => { e.stopPropagation(); presentNext(); });
$("present").addEventListener("click", (e) => {
  // Clicking the slide advances, the way every presenter expects, skipping
  // hidden slides as the keys do. The bar's own buttons stopPropagation so
  // they do not also advance. A slide whose timing turns "On click" off
  // waits for the keyboard or its timer, as in PowerPoint.
  if (e.target.closest("#presentBar, #presenter")) return;
  const t = slideFlags[presentAt] && slideFlags[presentAt].transition;
  if (t && !t.advance_on_click) return;
  presentNext();
});
$("present").addEventListener("mousemove", flashPresentUi);
// Leaving fullscreen by the browser's own Esc must leave presentation mode
// too, or the page is left with a black overlay and no visible way out.
document.addEventListener("fullscreenchange", () => {
  if (!document.fullscreenElement && presenting && !presenter) exitPresent();
});

