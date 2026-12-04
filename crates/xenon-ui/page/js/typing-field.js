// --- The typing field's own text ---------------------------------------------
//
// The field is an editable box whose lines are the paragraphs and whose
// pieces are the runs, each dressed the way the engine reports it: size,
// weight, slant, underline, strikethrough, colour, alignment, bullet. So
// the text keeps its look WHILE it is being typed -- a plain text field
// could show none of that, and what was coloured or bulleted went plain
// for as long as the typing lasted.
//
// It is still an input and nothing more. The page builds it with
// `textContent` and inline styles, never from markup; all that is ever
// read back from it is its text, line by line (`typeValue`), which becomes
// engine ops exactly as before; and a paste arrives as plain text. The
// picture of the slide, whenever the field is not up, is the engine's.
// ---------------------------------------------------------------------------

/// The field's lines: its blocks, in order (a stray text node is a line).
function typeBlocks() {
  return [...$("typeBox").childNodes].filter((n) => n.nodeType === 1 || (n.nodeType === 3 && n.nodeValue !== ""));
}

function blockText(node) {
  return (node.textContent || "").replace(/[\n\r\u200b]/g, "");
}

/// What the field holds, as text: one line per paragraph.
function typeValue() {
  return typeBlocks().map(blockText).join("\n");
}

/// Where a point in the field falls in `typeValue()`.
function typeOffsetOf(node, offset) {
  const box = $("typeBox");
  const blocks = typeBlocks();
  let at = 0;
  if (node === box) {
    // Between lines: the start of the line at that position, or the end.
    const kids = [...box.childNodes];
    for (const block of blocks) {
      if (kids.indexOf(block) >= offset) return at;
      at += blockText(block).length + 1;
    }
    return Math.max(0, at - 1);
  }
  for (const block of blocks) {
    if (block === node || block.contains(node)) {
      const r = document.createRange();
      r.setStart(block, 0);
      r.setEnd(node, offset);
      return at + r.toString().replace(/[\n\r\u200b]/g, "").length;
    }
    at += blockText(block).length + 1;
  }
  return Math.max(0, at - 1);
}

/// The selection in the field as `[from, to]` in `typeValue()` -- or, when
/// the keyboard is somewhere else (a size box, the link box), the last
/// selection the field had.
function typeSel() {
  const sel = window.getSelection();
  const box = $("typeBox");
  if (sel && sel.rangeCount > 0 && box.contains(sel.anchorNode) && box.contains(sel.focusNode)) {
    const r = sel.getRangeAt(0);
    const a = typeOffsetOf(r.startContainer, r.startOffset);
    const b = typeOffsetOf(r.endContainer, r.endOffset);
    return [Math.min(a, b), Math.max(a, b)];
  }
  return typing && typing.sel ? typing.sel : [0, 0];
}

/// The place in the field that offset `at` of `typeValue()` names.
function typePoint(at) {
  const blocks = typeBlocks();
  let left = Math.max(0, at);
  for (let i = 0; i < blocks.length; i++) {
    const block = blocks[i];
    const len = blockText(block).length;
    if (left <= len || i === blocks.length - 1) {
      left = Math.min(left, len);
      if (block.nodeType === 3) return [block, left];
      const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT);
      let node = walker.nextNode(), last = null;
      while (node) {
        // A pending piece's zero-width space is not a character of the text.
        const pad = node.nodeValue.startsWith("\u200b") ? 1 : 0;
        const len = node.nodeValue.length - pad;
        if (left <= len) return [node, left + pad];
        left -= len;
        last = node;
        node = walker.nextNode();
      }
      return last ? [last, last.nodeValue.length] : [block, 0];
    }
    left -= len + 1;
  }
  return [$("typeBox"), 0];
}

function setTypeSel(from, to) {
  const a = typePoint(from), b = typePoint(to);
  const r = document.createRange();
  r.setStart(a[0], a[1]);
  r.setEnd(b[0], b[1]);
  const sel = window.getSelection();
  sel.removeAllRanges();
  sel.addRange(r);
}

/// The typefaces this preview draws in a face of their own. The engine
/// carries four families -- stand-ins for Calibri, Times New Roman,
/// Courier New and Cambria -- and draws every other typeface in the first.
const OWN_FACES = {
  "calibri": 'Calibri, Carlito, "Segoe UI", Arial, sans-serif',
  "times new roman": '"Times New Roman", Tinos, "Liberation Serif", serif',
  "times": '"Times New Roman", Tinos, "Liberation Serif", serif',
  "courier new": '"Courier New", Cousine, "Liberation Mono", monospace',
  "courier": '"Courier New", Cousine, "Liberation Mono", monospace',
  "cambria": 'Cambria, Caladea, Georgia, serif',
};

/// The face the typing field shows a typeface in: the one the engine's
/// picture will show it in, so the text does not change face when the
/// typing ends and that picture takes over. The file keeps the real name,
/// and PowerPoint uses it.
function previewFace(typeface) {
  return OWN_FACES[(typeface || "").trim().toLowerCase()] || OWN_FACES.calibri;
}

/// Dress an element of the field like the run `props` describes.
function dressText(el, props, unit, face, decorate) {
  if (props.sz_centipt) el.style.fontSize = (props.sz_centipt / 100 * unit).toFixed(4) + "cqw";
  el.style.fontWeight = props.b ? "700" : "400";
  el.style.fontStyle = props.i ? "italic" : "normal";
  if (props.color && props.color.srgb) el.style.color = "#" + props.color.srgb;
  el.style.fontFamily = previewFace(face);
  if (decorate) {
    const lines = [];
    if (props.u && props.u !== "none") lines.push("underline");
    if (props.strike && props.strike !== "none") lines.push("line-through");
    el.style.textDecoration = lines.join(" ") || "none";
  }
}

/// The mark a bulleted line shows. A bullet's character means what it does
/// only in the bullet's own font -- in Wingdings "\u00a7" is a small square
/// and "\u00fc" a tick -- and the text model does not say which font that
/// is. So a mark that is a letter, a digit or an accented letter is shown
/// as a plain round bullet; one that is a symbol in any font, as itself.
function bulletMark(ch) {
  const c = ch ? ch.codePointAt(0) : 0;
  if (!c) return "\u2022";
  if ((c >= 0x2010 && c < 0xE000) || c > 0xF8FF) return ch;
  return /^[-*+>]$/.test(ch) ? ch : "\u2022";
}

/// The mark the `n`th line of a numbered list shows. PowerPoint's scheme
/// names are a counter ("arabic", "alphaLc", "romanUc") and what goes
/// round it ("Period", "ParenR", "ParenBoth", "Plain").
function numberMark(scheme, n) {
  const roman = (k) => {
    let out = "";
    for (const [v, s] of [[1000, "m"], [900, "cm"], [500, "d"], [400, "cd"], [100, "c"], [90, "xc"], [50, "l"], [40, "xl"], [10, "x"], [9, "ix"], [5, "v"], [4, "iv"], [1, "i"]]) {
      while (k >= v) { out += s; k -= v; }
    }
    return out;
  };
  // PowerPoint's lettering: a to z, then aa, bb, cc -- the letter repeated.
  const alpha = (k) => String.fromCharCode(97 + (k - 1) % 26).repeat(Math.floor((k - 1) / 26) + 1);
  let digits = String(n);
  if (/^alphaLc/.test(scheme)) digits = alpha(n);
  else if (/^alphaUc/.test(scheme)) digits = alpha(n).toUpperCase();
  else if (/^romanLc/.test(scheme)) digits = roman(n);
  else if (/^romanUc/.test(scheme)) digits = roman(n).toUpperCase();
  if (/ParenBoth$/.test(scheme)) return "(" + digits + ")";
  if (/ParenR$/.test(scheme)) return digits + ")";
  if (/Plain$/.test(scheme)) return digits;
  return digits + ".";
}

/// Number the numbered lines again, 1 upward within each run of them,
/// and size the strip of veil that the marks stand on.
function renumberTypeBox() {
  let n = 0, scheme = null, widest = 0, marked = false;
  for (const block of typeBlocks()) {
    if (block.nodeType !== 1 || !block.classList.contains("bul")) { n = 0; scheme = null; continue; }
    marked = true;
    // A mark starts one em (of its own line) to the left of the text...
    let lead = 1;
    if (block.dataset.num) {
      n = block.dataset.num === scheme ? n + 1 : 1;
      scheme = block.dataset.num;
      block.dataset.mark = numberMark(scheme, n);
      // ...and a number half an em further for each character past its
      // second, which is where the engine starts a longer one.
      lead = Math.min(3, 1 + Math.max(0, block.dataset.mark.length - 2) / 2);
    } else {
      n = 0;
      scheme = null;
    }
    if (lead > 1) block.dataset.lead = String(lead);
    else delete block.dataset.lead;
    widest = Math.max(widest, (parseFloat(block.style.fontSize) || 2) * lead);
  }
  const box = $("typeBox");
  box.classList.toggle("hasBul", marked);
  box.style.setProperty("--tb-gutter", (widest > 0 ? widest * 1.15 : 2).toFixed(4) + "cqw");
}

/// The field's lines for the engine's report of the text: a line for each
/// paragraph, a piece for each run, each dressed as reported. Built, not
/// yet shown.
function typeBlocksFor(model) {
  const unit = slideCx > 0 ? 100 * 12700 / slideCx : 0.1;
  const face = typing ? faceOf.get(typing.id) : null;
  const blocks = [];
  for (const p of model.paragraphs || []) {
    const line = textNode("div", "tp", "");
    line.style.textAlign = ECMA_ALIGN[p.props && p.props.align] || "left";
    const runs = p.runs || [];
    // What text typed straight into the line (not into a piece) looks like.
    const lead = runs.find((r) => r.text !== "") || runs[0];
    if (lead) dressText(line, lead.props || {}, unit, lead.typeface || face, false);
    const bullet = p.bullet && p.bullet !== "none" ? p.bullet : null;
    if (bullet) {
      line.classList.add("bul");
      if (bullet.auto_num) line.dataset.num = bullet.auto_num;
      else line.dataset.mark = bulletMark(bullet.char);
    }
    for (const r of runs) {
      if (r.text === "") continue;
      const piece = textNode("span", "", r.text);
      dressText(piece, r.props || {}, unit, r.typeface || face, true);
      if (r.highlight) piece.style.backgroundColor = "#" + r.highlight;
      line.append(piece);
    }
    // An empty line still needs something for the caret to stand on.
    if (!line.textContent) line.append(document.createElement("br"));
    blocks.push(line);
  }
  if (blocks.length === 0) {
    const line = textNode("div", "tp", "");
    line.append(document.createElement("br"));
    blocks.push(line);
  }
  return blocks;
}

/// What a set of lines looks like, as one string: their text and how each
/// piece of it is dressed. Two sets with the same look show the same thing.
function lookOf(nodes) {
  const out = [];
  const walk = (n) => {
    if (n.nodeType === 3) {
      if (n.nodeValue === "") return;
      // The browser splits a piece of text in two as it is typed in; the
      // two halves still look like the one.
      if (out.length && out[out.length - 1].startsWith("t:")) out[out.length - 1] += n.nodeValue;
      else out.push("t:" + n.nodeValue);
      return;
    }
    if (n.nodeType !== 1 || n.tagName === "BR") return;
    out.push(`<${n.tagName}|${n.className}|${n.dataset.num || ""}|${n.dataset.num ? "" : n.dataset.mark || ""}|${n.style.cssText}>`);
    for (const child of n.childNodes) walk(child);
    out.push("</>");
  };
  for (const n of nodes) walk(n);
  return out.join("\n");
}

/// Show the engine's report of the text in the field. When the field
/// already looks exactly like it -- which is the usual case after plain
/// typing -- nothing is touched, so the caret, and the browser's own undo
/// of what was just typed, are left alone. Returns whether it rebuilt.
function fillTypeBox(model, always) {
  const blocks = typeBlocksFor(model);
  if (!always && lookOf(blocks) === lookOf(typeBlocks())) return false;
  $("typeBox").replaceChildren(...blocks);
  renumberTypeBox();
  // The marked ranges were in the pieces just replaced.
  scheduleTypedProof();
  return true;
}

/// Put the typing field exactly over its shape, on a veil that hides the
/// engine's own drawing of the same text for as long as the field is up.
function layoutTypeBox() {
  if (!typing) return;
  const box = $("typeBox");
  const s = slideShapes.find((x) => x.id === typing.id);
  const x = s && s.info && s.info.xfrm;
  // A piece of a group is placed by where it is ON THE SLIDE: its own
  // transform is in the group's coordinates, which move with the group.
  const inGroup = !!s && s.depth > 0 && !!slideBox(s);
  const placed = inGroup ? s.info.placed : null;
  const b = placed || (inGroup ? slideBox(s)
    : x && x.off && x.ext ? { x: x.off.x, y: x.off.y, cx: x.ext.cx, cy: x.ext.cy } : null);
  if (b && slideCx > 0 && slideCy > 0) {
    box.style.left = (100 * b.x / slideCx) + "%";
    box.style.top = (100 * b.y / slideCy) + "%";
    box.style.width = (100 * b.cx / slideCx) + "%";
    // At least as tall as the shape; it grows with the text by itself.
    box.style.minHeight = (100 * b.cy / slideCy) + "%";
    const deg = (placed ? placed.rot_60kdeg : inGroup ? 0 : x.rot_60kdeg || 0) / 60000;
    box.style.transform = deg ? `rotate(${deg}deg)` : "";
  } else {
    // The engine reported no position for this shape, so there is no box
    // to sit on: a plain field across the middle of the slide instead.
    box.style.left = "10%";
    box.style.top = "35%";
    box.style.width = "80%";
    box.style.minHeight = "20%";
    box.style.transform = "";
  }
  const unit = slideCx > 0 ? 100 * 12700 / slideCx : 0.1;
  // PowerPoint's default text insets: 0.1 in at the sides, 0.05 in above.
  box.style.padding = `${(3.6 * unit).toFixed(4)}cqw ${(7.2 * unit).toFixed(4)}cqw`;
  // Text that sits in the middle of its shape is typed in the middle, and
  // text that stands on the bottom of it, at the bottom.
  box.classList.toggle("middle", typing.anchor === "middle");
  box.classList.toggle("bottom", typing.anchor === "bottom");

  // An empty box has no text to take its look from. The engine has said
  // what text typed there will look like (`text_boxes`), so the first
  // letter is shown as the engine is going to draw it.
  const own = firstRunOf(typing.base);
  const run = own || emptyBoxRun(typing.id);
  const props = run.props || {};
  box.style.fontSize = ((props.sz_centipt || 1800) / 100 * unit).toFixed(4) + "cqw";
  box.style.fontFamily = !own && run.typeface ? previewFace(run.typeface) : "";
  const ink = props.color && props.color.srgb ? props.color.srgb : "000000";
  box.style.setProperty("--tb-ink", "#" + ink);
  // The veil is the colour the slide itself shows behind this text, so the
  // box does not change colour when the typing starts, whatever colour the
  // text is: white on a slide nobody has coloured.
  const behind = colourBehind(s);
  let veil;
  if (behind) {
    const n = parseInt(behind, 16);
    let rgb = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
    // Text of the very colour behind it would be typed blind. The veil
    // steps a little way off that colour -- enough to see the letters by.
    if (Math.abs(hexLuma(behind) - hexLuma(ink)) < 0.04) {
      const step = hexLuma(behind) > 0.5 ? -34 : 34;
      rgb = rgb.map((c) => Math.max(0, Math.min(255, c + step)));
    }
    veil = `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, .96)`;
  } else {
    // A picture is behind the text and its colours are not known here:
    // whichever of light and dark the text will show up against.
    veil = hexLuma(ink) > 0.6 ? "rgba(22, 20, 30, .9)" : "rgba(255, 255, 255, .93)";
  }
  box.style.setProperty("--tb-bg", veil);
}

/// The colour the slide shows behind shape `s`'s text, as "RRGGBB", or
/// null when it cannot be known from here (a picture). In order: the
/// shape's own fill; the fill of the topmost shape lying under the middle
/// of it (a label on a coloured box); the slide's background, which the
/// engine reports and which is white where nobody has set one.
///
/// **Not the text's colour.** The veil used to be chosen from that --
/// light text, so a dark veil -- and the box turned black the moment
/// yellow text was typed on a white slide.
function colourBehind(s) {
  const solid = (shape) => {
    const fill = shape && shape.info && shape.info.fill && shape.info.fill.resolved;
    return fill && fill.srgb ? fill.srgb : null;
  };
  const own = solid(s);
  if (own) return own;
  const x = s && s.info && s.info.xfrm;
  if (x && x.off && x.ext && s.depth === 0) {
    const cx = x.off.x + x.ext.cx / 2, cy = x.off.y + x.ext.cy / 2;
    // Earlier in the list is further back on the slide.
    for (let i = slideShapes.indexOf(s) - 1; i >= 0; i--) {
      const under = slideShapes[i];
      const u = under.info && under.info.xfrm;
      if (under.depth !== 0 || !u || !u.off || !u.ext) continue;
      if (cx < u.off.x || cx > u.off.x + u.ext.cx || cy < u.off.y || cy > u.off.y + u.ext.cy) continue;
      if (under.kind === "pic") return null;
      const hex = solid(under);
      if (hex) return hex;
    }
  }
  const back = slideFlags[current] && slideFlags[current].background;
  if (!back) return "FFFFFF";
  // A theme's shaded page is its page colour running into its panel colour.
  if (!back.srgb && back.kind === "gradient") return tone("lt1", null);
  return back.srgb || null;
}

/// The end of the previous typing session, while it is still putting the
/// slide right: a new session waits for it rather than share the field.
let typingStop = null;

/// Start typing in shape `id`. `opts.fresh` marks a box drawn a moment ago
/// (left empty, it is removed again); `opts.say` reports why nothing
/// happened when the shape cannot hold text.
async function startTyping(id, opts) {
  if (typingStop) await typingStop;
  if (typing && typing.id === id) { $("typeBox").focus(); return; }
  if (typing || cellTyping) await stopTyping();
  const model = await fetchTextModel(id);
  const paras = model ? model.paragraphs || [] : [];
  if (paras.length === 0) {
    if (opts && opts.say) setStatus("This shape cannot hold text");
    return;
  }
  if (paras.some((p) => (p.runs || []).some((r) => /[\n\r\u000b]/.test(r.text)))) {
    setStatus("This text has line breaks inside a paragraph and cannot be typed in on the slide yet");
    return;
  }
  if (selectedId !== id) await selectShape(id, true);
  if (selectedId !== id || typing) return;
  typing = {
    id, fresh: !!(opts && opts.fresh), anchor: textAnchorOf(id),
    base: model, value: modelText(model), sel: [0, 0],
    timer: null, queue: Promise.resolve(), stale: false, composing: false,
    // Formatting chosen with only a caret, waiting for the letters it is for.
    pends: new Map(), pendSeq: 0, dropped: false,
    // Everything this session sends is one step back. A text box drawn to
    // type in shares the step it was drawn in.
    group: (opts && opts.group) || stepGroup || newGroup("typing"),
  };
  const box = $("typeBox");
  box.contentEditable = "true";
  fillTypeBox(model, true);
  // A box that was asking to be typed in is now being typed in.
  paintPrompts();
  $("typeLayer").hidden = false;
  layoutTypeBox();
  box.focus();
  const end = typeValue().length;
  setTypeSel(end, end);
  typing.sel = [end, end];
  syncBar();
  proofCovered = id;
  paintProof();
  clearTypedProof();
  checkTypedText();
  setStatus("Typing \u2014 click outside the box, or press Esc, when you are done");
}

/// Leave the field without sending anything: the shape it belonged to is
/// going away, or the deck is.
function dropTyping() {
  // A table's cells are typed in by a session of their own.
  dropCellTyping();
  if (!typing) return;
  clearTimeout(typing.timer);
  // The field no longer shows this session's text: nothing still queued
  // for it may read the field.
  typing.dropped = true;
  typing = null;
  $("typeLayer").hidden = true;
  clearTypedProof();
  proofCovered = null;
  paintPrompts();
}

/// Finish typing: send what is still unsent, have the engine draw the
/// slide as it now is, and only then take the field away -- so the text is
/// never seen to blink back to what it was.
async function stopTyping() {
  // A table's cells are typed in by a session of their own.
  if (cellTyping) return stopCellTyping();
  const t = typing;
  if (!t) return typingStop;
  t.value = typeValue();
  typing = null;
  $("typeBox").contentEditable = "false";
  syncBar();
  typingStop = (async () => {
    await flushSession(t);
    // A text box drawn and then left empty is not something anyone meant
    // to add: it would be an invisible shape on the slide.
    if (t.fresh && t.value.trim() === "") {
      if (selectedId === t.id) clearSelection();
      await postEdit({ ops: [{ delete_shape: { target: t.id } }] }, "delete_shape", t.group);
    } else if (t.stale) {
      await refreshAfterEdits();
    }
    if (!typing) {
      $("typeLayer").hidden = true;
      clearTypedProof();
      proofCovered = null;
      paintProof();
    }
    // A box left empty asks to be typed in again.
    paintPrompts();
    syncBar();
    // Nothing was typed, so nothing has said the typing is over.
    const left = slideShapes.find((x) => x.id === t.id);
    if (!typing && left && selectedId === t.id && $("status").textContent.startsWith("Typing ")) {
      setStatus(selectedSaying(left));
    }
  })();
  try {
    await typingStop;
  } finally {
    typingStop = null;
  }
}

