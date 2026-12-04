// --- Icons ---------------------------------------------------------------------

/// Which control wears which icon.
const ICON_FOR = {
  '#askCancel': "close", '#askOk': "check", '#askOther': "exit",
  '#saveTop': "save", '#saveBtn': "save", '#verifyBtn': "verify", '#presentBtn': "present", '#browseBtn': "open",
  '#openBtn': "open", '#pickGo': "open", '#gOpen': "open", '#aboutBtn': "help", '#startAbout': "help",
  '#fbUndo': "undo", '#fbRedo': "redo", '#barBack': "prev", '#barMore': "next",
  '#zoomOut': "zoomOut", '#zoomIn': "zoomIn", '#zoomMenu': "zoom", '#saveState': "check", '#insImage': "picture",
  '#fbInsert': "insert", '#toolText': "textbox", '#fbEdit': "edit", '#fbThemes': "themes", '#optSlide': "slide",
  '#tabSlide': "slide", '#optShape': "shape", '#tabShape': "shape", '#optText': "text", '#tabText': "text",
  '#fbBg': "background", '#fbFill': "fill", '#applyFill': "fill", '#fbLine': "outline", '#applyLine': "outline",
  '#fbLineW': "lineWeight", '#fbSzDn': "fontDown", '#fbSzUp': "fontUp", '#fbStrike': "strike",
  '#applyStrike': "strike", '#fbHl': "highlight", '#applyHl': "highlight", '#fbList': "bullets",
  '#bulDot': "bullets", '#fbSpacing': "spacing", '#applyLine2': "spacing", '#fbCase': "case", '#fbBox': "boxLayout",
  '#fbLink': "link", '#fbLinkApply': "link", '#setLink': "link", '#fbLinkRemove': "unlink", '#clearLink': "unlink",
  '#fbArrange': "arrange", '#fbTable': "table", '#fbCrop': "crop", '#fbCropReset': "uncrop", '#fbDup': "duplicate", '#dupBtn': "duplicate", '#fbDel': "trash",
  '#deleteShapeBtn': "trash", '#stripAdd': "slideNew", '#addSlideBtn': "slideNew", '#prevBtn': "prev",
  '#pPrev': "prev", '#nextBtn': "next", '#pNext': "next", '#cancelBtn': "cancel", '#gCancel': "cancel",
  '[data-sev="all"]': "all", '[data-sev="error"]': "error", '[data-sev="warning"]': "warning",
  '[data-sev="info"]': "info", '#foldAll': "up", '#nUp': "up", '#unfoldAll': "down", '#nDown': "down",
  '#nLeft': "left", '#nRight': "right", '#applyBg': "bgApply", '#clearBg': "bgNone", '#addTitleBtn': "slideTitle",
  '#applySlideName': "name", '#applyName': "name", '#toggleHidden': "eyeOff", '#hideShape': "eyeOff",
  '#showShape': "eye", '#applyTransition': "replay", '#applyPageSize': "pageSize",
  '#dupSlideBtn': "slideDup", '#delSlideBtn': "slideDel", '#slideLeft': "earlier", '#slideRight': "later",
  '#moveSlideBtn': "move", '#addShapeBtn': "shapeAdd", '#flipH': "flipH", '#flipV': "flipV",
  '#rotCcw': "rotateLeft", '#rotCw': "rotateRight", '#applyXfrm': "position", '#applyGrad': "fillGradient",
  '#applyPic': "picture", '#clearFill': "fillNone", '#palNone': "fillNone", '#applyFillAlpha': "transparency",
  '#applyLnAlpha': "transparency", '#shadowOn': "shadow", '#shadowOff': "shadowNone", '#applySoftEdge': "softEdge",
  '#clearSoftEdge': "softEdgeNone", '#applyGeometry': "changeShape", '#applyAdjust': "handles",
  '#applyDash': "dash", '#applyJoin': "corners", '#applyCap': "lineEnds", '#applyArrows': "arrows",
  '#applyAltText': "altText", '#zBack': "back", '#zBackward': "backward", '#zForward': "forward",
  '#zFront': "front", '#groupBtn': "group", '#ungroupBtn': "ungroup", '[data-align="left"]': "alignL",
  '[data-align="center"]': "alignC", '[data-align="right"]': "alignR", '[data-align="top"]': "alignT",
  '[data-align="middle"]': "alignM", '[data-align="bottom"]': "alignB", '#distH': "distH", '#distV': "distV",
  '#applyStyle': "applyText", '#applyFont': "font", '#applyCaps': "caps", '#applySpc': "tracking",
  '#applyBase': "baseline", '#applyULine': "underline", '#applyLang': "language", '#applyAlign': "paraAlign",
  '#applyLvl': "level", '#applyIndent': "indent", '#applyRtl': "ltr", '#applyBefore': "before1",
  '#applyAfter': "after1", '#bulNone': "listNone", '#bulNum': "numbers", '#applyBulSz': "bulletSize",
  '#applyBulClr': "bulletColour", '#applyBulFont': "bulletFont", '#applyAnchor': "middle", '#applyWrap': "wrap",
  '#applyInset': "inset", '#applyVert': "readDown", '#applyAutofit': "shrink", '#applyCols': "col2",
  '#applyCtr': "centreBlock", '#insPara': "paraAdd", '#delPara': "paraDel", '#insRun': "runAdd",
  '#delRun': "runDel", '#resetBtn': "discard", '#pickUp': "folderUp", '#pickClose': "close", '#saveClose': "close",
  '#aboutClose': "close", '#chartClose': "close", '#versionClose': "close", '#versionsBtn': "history",
  '#versionPrev': "prev", '#versionNext': "next", '#versionCopy': "duplicate", '#versionRestore': "restart",
  '#saveDownload': "download", '#saveWrite': "writeFile",
  '#pNotes': "notes", '#pExit': "exit", '#presentMore': "chevDown", '#pvPause': "pause", '#pvReset': "restart",
  '#pvExit': "exit", '#pvPrev': "prev", '#pvNext': "next", '#pvOpen': "desktop", '#recentClear': "clear", '#clearGroupSet': "clear", '#themeBack': "undo",
  '[data-chart="column"]': "chartColumn", '#chartInsert': "chartColumn", '[data-chart="bar"]': "chartBar",
  '[data-chart="line"]': "chartLine", '[data-diagram="process"]': "process", '[data-diagram="cycle"]': "cycle",
  '[data-diagram="hierarchy"]': "hierarchy", '[data-diagram="timeline"]': "timeline", '#palApply': "check",
  '[data-layout="title"]': "layTitle", '[data-layout="title_text"]': "layText",
  '[data-layout="two_columns"]': "layCols", '[data-layout="picture_caption"]': "layPic",
  '[data-layout="blank"]': "layBlank",
};
/// The icon of each section or sheet, by the words of its heading.
const HEAD_ICON = {
  'This slide': "slide", 'Transition': "transition", 'Page setup': "pageSize",
  'Slides': "slides", 'Add a shape': "shapeAdd", 'Position & size': "position", 'Fill': "fill",
  'Outline, shadow & edges': "effects", 'Shape': "changeShape", 'Line style': "dash",
  'Name, alt text & visibility': "altText", 'Arrange': "arrange", 'Which text': "whichText",
  'Run style': "textStyle", 'Paragraph': "paragraph", 'Text box': "boxLayout", 'Add & remove': "paraAdd",
  'The text itself': "editText", 'Edit history': "history", 'Report': "report", 'Open a presentation': "open",
  'Save a copy': "saveAs", 'Write to a file on this machine': "writeFile", 'Insert a chart': "charts",
  'About Xenon': "info", 'Keyboard shortcuts': "keyboard", 'What this version covers': "all",
  'Recent presentations': "recent", 'Shapes': "shape", 'Lines': "arrows", 'Table': "table", 'Chart': "charts",
  'Diagram': "hierarchy", 'Image': "picture", 'New slide': "slideNew", 'Version history': "history",
};
/// The bar's main commands, shown as a picture over a name.
const TILE_BUTTONS = "#fbUndo,#fbRedo,#fbInsert,#toolText,#fbEdit,#fbThemes,#optSlide,#optShape,#optText,#fbBg,#fbTable,#fbArrange,#fbCrop,#fbCropReset";

/// A copy of the named icon.
function icon(name) {
  const copy = $("iconSet").querySelector(`[data-i="${name}"]`).cloneNode(true);
  copy.removeAttribute("data-i");
  copy.setAttribute("aria-hidden", "true");
  return copy;
}

/// New words for a button that keeps its icon, or takes another.
function setLabel(el, text, name) {
  const kept = name ? [icon(name)] : [...el.querySelectorAll(":scope > svg.i")];
  el.replaceChildren(...kept, text);
  if (text) el.classList.remove("icOnly");
}

function dressIcons() {
  for (const [selector, name] of Object.entries(ICON_FOR)) {
    for (const el of document.querySelectorAll(`button${selector}`)) {
      el.classList.add(el.textContent.trim() ? "hasIc" : "icOnly");
      el.prepend(icon(name));
    }
  }
  for (const el of document.querySelectorAll(TILE_BUTTONS)) {
    el.dataset.tile = "";
    for (const node of [...el.childNodes]) {
      if (node.nodeType !== Node.TEXT_NODE) continue;
      if (node.textContent.trim()) node.replaceWith(textNode("span", "tName", node.textContent.trim()));
      else node.remove();
    }
    if (el.querySelector(":scope > .alCaret, :scope > .cbar")) el.classList.add("withTail");
  }
  for (const el of document.querySelectorAll("h1, h2, h3, .insHead, #logBox > summary")) {
    const first = el.firstChild;
    const words = first && first.nodeType === Node.TEXT_NODE ? first.textContent.trim() : "";
    if (!Object.prototype.hasOwnProperty.call(HEAD_ICON, words)) continue;
    if (el.classList.contains("insHead")) first.replaceWith(textNode("span", "insWord", words));
    el.prepend(icon(HEAD_ICON[words]));
  }
}

