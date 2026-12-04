// --- What is typed next ------------------------------------------------------
//
// With characters selected, a change of character formatting goes to those
// characters (`rangeTargets`). With only a caret it goes to what is typed
// NEXT, as it does in every editor -- it used to go to all the text in the
// box, which nobody expects of a Bold button.
//
// The change waits in a PENDING PIECE: an empty piece of the field at the
// caret, dressed the way the next letters will look, which is where they
// land when they are typed. When the typing is next sent to the engine,
// each pending piece that has text in it is given its formatting as ops on
// exactly those characters -- the same `split_run`-and-style transaction a
// selection gets. A pending piece nobody types in is dropped when the
// caret leaves it, and nothing reaches the document.
// ---------------------------------------------------------------------------

/// How many real characters `node` holds. A pending piece holds a
/// zero-width space, so that the caret has somewhere to stand.
function shownLength(node) {
  return (node.textContent || "").replace(/[\u200b\n\r]/g, "").length;
}

/// The pending piece the caret is in, when it is in one.
function pendSpanAtCaret() {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !sel.isCollapsed) return null;
  const node = sel.anchorNode;
  const el = node && (node.nodeType === 1 ? node : node.parentElement);
  const span = el && el.closest ? el.closest("span[data-pend]") : null;
  return span && $("typeBox").contains(span) ? span : null;
}

/// The pending piece that is still waiting for its first letter, if any:
/// the one the caret is in, when it is in one (Enter in an empty pending
/// piece leaves a second on the new line, and that is where the caret is).
function emptyPendSpan() {
  const here = pendSpanAtCaret();
  if (here && shownLength(here) === 0) return here;
  return [...$("typeBox").querySelectorAll("span[data-pend]")].find((s) => shownLength(s) === 0) || null;
}

/// The run at the caret, as the bar describes it and as the next change
/// builds on it: the pending piece's look when the caret is in one, else
/// the engine's run there.
function caretLook(t) {
  const span = pendSpanAtCaret();
  const rec = span ? t.pends.get(span.dataset.pend) : null;
  if (rec) return rec.look;
  const from = typeSel()[0];
  // In a box with no text yet, the next letter looks as the engine says
  // text typed there will.
  return textRange(t.base, from, from).runs[0] || firstRunOf(t.base) || emptyBoxRun(t.id);
}

/// Put the caret at the end of a pending piece.
function caretInto(span) {
  let node = span.lastChild;
  if (!node || node.nodeType !== 3) {
    node = document.createTextNode("\u200b");
    span.append(node);
  }
  const r = document.createRange();
  r.setStart(node, node.nodeValue.length);
  r.collapse(true);
  const sel = window.getSelection();
  sel.removeAllRanges();
  sel.addRange(r);
}

/// Dress a pending piece the way the letters typed into it will look.
function dressPend(span, look) {
  const unit = slideCx > 0 ? 100 * 12700 / slideCx : 0.1;
  dressText(span, look.props || {}, unit, look.typeface || (typing ? faceOf.get(typing.id) : null), true);
  span.style.backgroundColor = look.highlight ? "#" + look.highlight : "";
}

/// Make the change a set of op fields describes to a look.
function wearFields(look, op, f) {
  const p = look.props;
  if (op === "set_run_style") {
    if ("bold" in f) p.b = !!f.bold;
    if ("italic" in f) p.i = !!f.italic;
    if ("underline" in f) p.u = f.underline ? "single" : "none";
    if ("size_centipt" in f) p.sz_centipt = f.size_centipt;
    if ("color_rgb" in f) p.color = { kind: "solid", srgb: f.color_rgb, alpha: 255 };
  } else if (op === "set_run_font") {
    look.typeface = f.typeface;
  } else if (op === "set_run_highlight") {
    look.highlight = f.color_rgb;
  } else if (op === "set_run_strike") {
    p.strike = f.strike;
  }
}

/// Open pending piece `rec` at the caret. A piece of text the caret is
/// inside is cut in two round it, so the pending piece stands BETWEEN the
/// halves and not inside one (inside, it would wear that piece's underline
/// whatever its own look said).
function openPend(t, rec) {
  const box = $("typeBox");
  // Coming back from a box in the bar (the size, the font), the caret goes
  // where it last was in the text -- a bare focus() would not put it there.
  if (document.activeElement !== box) {
    box.focus();
    setTypeSel(t.sel[0], t.sel[0]);
  }
  let sel = window.getSelection();
  if (!sel.rangeCount || !box.contains(sel.anchorNode)) setTypeSel(t.sel[0], t.sel[0]);
  sel = window.getSelection();
  if (!sel.rangeCount || !box.contains(sel.anchorNode)) return null;
  const node = sel.anchorNode;
  const offset = sel.anchorOffset;
  const span = document.createElement("span");
  span.dataset.pend = rec.id;
  span.append(document.createTextNode("\u200b"));
  if (node.nodeType === 3) {
    const host = node.parentElement;
    const tail = node.splitText(offset);
    if (host && host !== box && host.tagName === "SPAN") {
      const after = host.cloneNode(false);
      for (let n = tail; n;) {
        const next = n.nextSibling;
        after.append(n);
        n = next;
      }
      host.after(span);
      if (shownLength(after) > 0) span.after(after);
      if (shownLength(host) === 0) host.remove();
    } else {
      tail.before(span);
      if (tail.nodeValue === "") tail.remove();
    }
  } else if (node !== box && node.tagName === "SPAN") {
    if (offset === 0) node.before(span);
    else node.after(span);
  } else {
    // In a line with nothing at the caret (an empty line), or between lines.
    let line = node, at = offset;
    if (node === box) {
      const blocks = typeBlocks();
      line = blocks[Math.min(offset, blocks.length - 1)] || box;
      at = 0;
    }
    if (line.nodeType === 1) line.insertBefore(span, line.childNodes[at] || null);
    else line.before(span);
  }
  dressPend(span, rec.look);
  caretInto(span);
  return span;
}

/// With only a caret in the text, take a change of character formatting as
/// something for what is typed next. Returns whether it did: false means
/// there is a selection (or no typing), and the caller formats that.
///
/// Runs without waiting for anything, so the piece is in place before the
/// keyboard is handed back to the field.
function pendAtCaret(op, fieldsFor) {
  const t = typing;
  if (!t) return false;
  const [from, to] = typeSel();
  if (from !== to) return false;
  // One pending piece collects every choice made before the first letter.
  let span = emptyPendSpan();
  let rec = span ? t.pends.get(span.dataset.pend) : null;
  if (!rec) {
    const base = caretLook(t);
    rec = {
      id: "p" + (++t.pendSeq),
      ops: [],
      look: { props: { ...(base.props || {}) }, typeface: base.typeface || null, highlight: base.highlight || null },
    };
    t.pends.set(rec.id, rec);
    span = openPend(t, rec);
    if (!span) { t.pends.delete(rec.id); return false; }
  }
  const fields = fieldsFor(rec.look);
  rec.ops.push({ op, fields });
  wearFields(rec.look, op, fields);
  dressPend(span, rec.look);
  caretInto(span);
  syncBar();
  return true;
}

/// The pending pieces that have been typed in: where each one's text is,
/// and the formatting it is owed.
function pendRanges(t) {
  const out = [];
  for (const span of $("typeBox").querySelectorAll("span[data-pend]")) {
    const rec = t.pends.get(span.dataset.pend);
    const len = shownLength(span);
    if (!rec || len === 0) continue;
    const from = typeOffsetOf(span, 0);
    out.push({ span, from, to: from + len, ops: rec.ops });
  }
  return out;
}

/// Give one typed-in pending piece its formatting: ops on exactly its
/// characters, the splits that isolate them riding in front, as one
/// transaction. Run in the session's turn, after the text itself is in.
async function applyPend(t, piece) {
  const targets = rangeTargets(t.id, t.base, piece.from, piece.to);
  if (targets.runs.length === 0 || piece.ops.length === 0) return;
  const ops = [...targets.pre];
  for (const { op, fields } of piece.ops) {
    for (const r of targets.runs) ops.push({ [op]: { target: r.key, ...fields } });
  }
  if (!(await sendTxn(ops, piece.ops[0].op, t.group))) return;
  t.stale = true;
  const after = await fetchTextModel(t.id);
  if (after) t.base = after;
}

/// One thing at a time on a typing session's text. A commit of what was
/// typed and a change of formatting both read the engine's text model and
/// then write ops worked out from it; side by side, one would be writing
/// against a model the other had just changed (a `split_run` renumbers the
/// runs after it). So they take turns.
function inSession(t, fn) {
  const run = t.queue.then(fn);
  t.queue = run.then(() => {}, () => {});
  return run;
}

/// Send session `t`'s unsent typing: the difference between the engine's
/// text and the field's, as one transaction. Only ever run in the
/// session's turn (`inSession`).
///
/// **Sent quietly.** The field is covering this text, so nothing on screen
/// needs to change when the document does -- and redrawing the slide after
/// every pause was a stall in the middle of a sentence. The slide is drawn
/// once, when the typing ends (`stopTyping`).
async function commitTyping(t, value) {
  const model = await fetchTextModel(t.id);
  if (!model) return;
  t.base = model;
  if (modelText(model) === value) return;
  const ops = typingOps(t.id, model, value, faceOf.get(t.id));
  if (ops.length === 0) return;
  // A refusal is in the log with the engine's reason.
  if (!(await sendTxn(ops, "set_run_text", t.group))) return;
  t.stale = true;
  const after = await fetchTextModel(t.id);
  if (after) t.base = after;
}

/// Commit session `t`'s typing in its turn, then let the field follow the
/// engine's report of the text -- the document's own account of which
/// piece each letter went into.
function flushSession(t) {
  clearTimeout(t.timer);
  t.timer = null;
  return inSession(t, async () => {
    await settleTyping(t);
    if (typing !== t) return;
    restyleTypeBox(t, false);
    syncBar();
  });
}

/// Bring the engine up to date with the field: the text, then what the
/// pending pieces that were typed in are owed. Only ever run in the
/// session's turn. Everything that is about to read the engine's text or
/// rebuild the field from it does this first -- a rebuild before the
/// pieces were paid would throw their formatting away.
async function settleTyping(t) {
  if (t.dropped) return;
  // What the field holds now, and the pending pieces in it, read at the
  // same moment: the places of the pieces are places in THIS text. (More
  // typing that arrives while this is being sent is the next commit's.)
  const value = typeValue();
  t.value = value;
  const owed = pendRanges(t);
  for (const piece of owed) delete piece.span.dataset.pend;
  await commitTyping(t, value);
  // Only against the text they were measured in: after a refused commit
  // the engine's text is not that text.
  if (modelText(t.base) !== value) return;
  for (const piece of owed) await applyPend(t, piece);
}

/// Make the field show the engine's latest report of the text, selection
/// kept: how a change of formatting shows up while typing. It waits when
/// the field holds newer typing than the engine has (the next commit comes
/// back here), and while a character is still being composed.
function restyleTypeBox(t, focus) {
  const box = $("typeBox");
  const had = document.activeElement === box;
  if (focus && !had) box.focus();
  if (t.composing || typeValue() !== modelText(t.base)) return;
  const sel = had ? typeSel() : t.sel;
  // A pending piece still waiting for its first letter is not in the
  // engine's report, so a rebuild would lose it: it is put back.
  const open = had ? emptyPendSpan() : null;
  const keep = open ? t.pends.get(open.dataset.pend) : null;
  const rebuilt = fillTypeBox(t.base, false);
  layoutTypeBox();
  if (rebuilt) t.value = typeValue();
  if (rebuilt || (focus && !had)) setTypeSel(sel[0], sel[1]);
  if (rebuilt && keep) openPend(t, keep);
  t.sel = sel;
}

/// Run `fn` -- a change to the text's formatting -- in the typing
/// session's turn when there is one.
function textJob(fn) {
  return typing ? inSession(typing, fn) : fn();
}

/// Post a change to text. While typing it goes quietly, like the typing
/// itself: the field shows the new look (`afterBarEdit`) and the slide is
/// drawn once, when the typing ends.
async function textEdit(ops, label) {
  const t = typing;
  if (!t) return postEdit({ ops }, label);
  const done = await sendTxn(ops, label, t.group);
  if (done) t.stale = true;
  return done;
}

/// The ops that turn `model`'s text into `value` (one line per paragraph).
///
/// Lines the two share at the top and at the bottom are left alone. Of the
/// lines between, those that pair up are edited in place (`lineOps`); extra
/// new lines become `insert_paragraph`, extra old ones `delete_paragraph`.
/// Edits come first and touch only lower indices; inserts ascend and
/// deletes descend, so no op moves the target of one that follows it.
function typingOps(id, model, value, face) {
  const paras = model.paragraphs || [];
  const oldLines = paras.map((p) => (p.runs || []).map((r) => r.text).join(""));
  const newLines = value.replace(/\r\n?/g, "\n").split("\n");
  const m = oldLines.length, n = newLines.length;
  let pre = 0;
  while (pre < m && pre < n && oldLines[pre] === newLines[pre]) pre++;
  let suf = 0;
  while (suf < m - pre && suf < n - pre && oldLines[m - 1 - suf] === newLines[n - 1 - suf]) suf++;
  const om = m - pre - suf, nm = n - pre - suf;
  const ops = [];
  for (let k = 0; k < Math.min(om, nm); k++) {
    ops.push(...lineOps(id, paras[pre + k], oldLines[pre + k], newLines[pre + k]));
  }
  if (nm > om) {
    // A new line is dressed like the line above it (or, at the very top,
    // the line below): `insert_paragraph` writes a bare paragraph, and a
    // person pressing Enter expects the next line to look like this one.
    let ref = null;
    for (let i = Math.min(pre + om - 1, m - 1); i >= 0 && !ref; i--) {
      if ((paras[i].runs || []).length) ref = paras[i];
    }
    for (let i = Math.max(0, pre + om); i < m && !ref; i++) {
      if ((paras[i].runs || []).length) ref = paras[i];
    }
    const rp = ref ? ref.runs[ref.runs.length - 1].props || {} : null;
    const font = (ref && ref.runs[ref.runs.length - 1].typeface) || face;
    const align = ref && ref.props ? ECMA_ALIGN[ref.props.align] : null;
    // The engine reports a paragraph's bullet in the words its own op
    // takes, so the line above's bullet is handed on as it stands.
    const bullet = ref && ref.bullet && ref.bullet !== "none" ? ref.bullet : null;
    for (let j = 0; j < nm - om; j++) {
      const at = pre + om + j;
      ops.push({ insert_paragraph: { target: id, at, text: newLines[at] } });
      if (rp) {
        const style = { target: `${id}:p${at}:r0`, bold: !!rp.b, italic: !!rp.i, underline: !!rp.u && rp.u !== "none" };
        if (rp.sz_centipt) style.size_centipt = rp.sz_centipt;
        if (rp.color && rp.color.srgb) style.color_rgb = rp.color.srgb;
        ops.push({ set_run_style: style });
      }
      if (font) ops.push({ set_run_font: { target: `${id}:p${at}:r0`, typeface: font } });
      if (align && align !== "left") ops.push({ set_paragraph_align: { target: `${id}:p${at}`, align } });
      if (bullet) ops.push({ set_paragraph_bullet: { target: `${id}:p${at}`, bullet } });
    }
  } else {
    for (let k = om - 1; k >= nm; k--) {
      ops.push({ delete_paragraph: { target: `${id}:p${paras[pre + k].index}` } });
    }
  }
  return ops;
}

/// The ops that turn one paragraph's text from `oldLine` into `newLine`.
///
/// Only the part that differs is rewritten, and it is rewritten inside the
/// run it falls in, so the rest of the paragraph keeps its own formatting.
/// Typing at the end of a run continues that run, as in every editor. A
/// change spanning several runs keeps the first (with the new text),
/// trims the last, and removes the ones swallowed whole -- highest index
/// first, so each `:r<M>` still names what it named when the op was made.
function lineOps(id, para, oldLine, newLine) {
  const runs = para.runs || [];
  const paraTargetOf = `${id}:p${para.index}`;
  if (runs.length === 0) {
    return newLine === "" ? [] : [{ insert_run: { target: paraTargetOf, at: 0, text: newLine } }];
  }
  const most = Math.min(oldLine.length, newLine.length);
  let a = 0;
  while (a < most && oldLine[a] === newLine[a]) a++;
  let z = 0;
  while (z < most - a && oldLine[oldLine.length - 1 - z] === newLine[newLine.length - 1 - z]) z++;
  // Never cut between the two halves of one character outside the BMP.
  const high = (c) => c >= 0xD800 && c <= 0xDBFF;
  const low = (c) => c >= 0xDC00 && c <= 0xDFFF;
  if (a > 0 && high(oldLine.charCodeAt(a - 1))) a--;
  if (z > 0 && low(oldLine.charCodeAt(oldLine.length - z))) z--;
  const b = oldLine.length - z;
  const put = newLine.slice(a, newLine.length - z);

  let pos = 0;
  const spans = runs.map((r) => { const s = pos; pos += r.text.length; return [s, pos]; });
  let first, last;
  if (a === b) {
    first = spans.findIndex(([s, e]) => a > s && a <= e);
    if (first < 0) first = 0;
    last = first;
  } else {
    first = spans.findIndex(([s, e]) => a >= s && a < e);
    last = first;
    for (let i = first; i < spans.length; i++) {
      if (b > spans[i][0] && b <= spans[i][1]) last = i;
    }
  }
  if (first < 0) return [];
  const setText = (run, text) => ({ set_run_text: { target: run.key, text } });
  const fs = spans[first][0];
  if (last === first) {
    const was = runs[first].text;
    return [setText(runs[first], was.slice(0, a - fs) + put + was.slice(b - fs))];
  }
  const ops = [];
  const tail = runs[last].text.slice(b - spans[last][0]);
  ops.push(tail === "" ? { delete_run: { target: runs[last].key } } : setText(runs[last], tail));
  for (let i = last - 1; i > first; i--) ops.push({ delete_run: { target: runs[i].key } });
  ops.push(setText(runs[first], runs[first].text.slice(0, a - fs) + put));
  return ops;
}

