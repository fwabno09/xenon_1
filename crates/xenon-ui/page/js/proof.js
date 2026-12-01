// --- Spelling and grammar ----------------------------------------------------
//
// Red under a misspelled word, blue under a grammar mistake. Click one and
// a menu offers the fix; clicking the fix makes it, as ordinary text ops.
//
// The server does the checking, on this machine, from the dictionary and
// rules built into it. The lines are EDITOR CHROME: boxes over the stage's
// picture, and the browser's own highlight over the typing field. They are
// in no render, so the saved file, the thumbnails and the slide show cannot
// contain them; presenting takes the layer away as well.
// ---------------------------------------------------------------------------

/// The current slide's mistakes, with where the engine drew them.
let proofIssues = [];
let proofSeq = 0;
/// The mistakes in the typing field, as offsets in `typeValue()`.
let typedIssues = [];
let typedProofTimer = null;
let typedProofSeq = 0;
/// The shape the typing field is covering: its words are marked in the field.
let proofCovered = null;
/// Shapes being dragged: their lines wait for where they land.
let proofMoving = null;

const IGNORE_KEY = "xenon.proof.ignore.1";
let proofIgnored = new Set();
try {
  const saved = JSON.parse(localStorage.getItem(IGNORE_KEY) || "[]");
  if (Array.isArray(saved)) proofIgnored = new Set(saved);
} catch (e) { /* nothing remembered */ }

/// What "Ignore" remembers: a word wherever it is, a mistake with its words.
function ignoreKey(issue) {
  return issue.kind === "spelling" ? "w:" + issue.was.toLowerCase() : "g:" + issue.message + ":" + issue.was;
}

function ignoreIssue(issue) {
  proofIgnored.add(ignoreKey(issue));
  try { localStorage.setItem(IGNORE_KEY, JSON.stringify([...proofIgnored])); } catch (e) { /* this visit only */ }
  paintProof();
  paintTypedProof();
}

function forgetProof() {
  proofSeq++;
  proofIssues = [];
  $("proofLayer").replaceChildren();
}

async function loadProof() {
  if (slideCount === 0) { forgetProof(); return; }
  const seq = ++proofSeq;
  const slide = current;
  try {
    const res = await fetch("/api/proof?n=" + slide);
    const found = res.ok ? (await res.json()).issues : [];
    if (seq !== proofSeq || slide !== current) return;
    proofIssues = found;
  } catch (e) {
    if (seq !== proofSeq) return;
    proofIssues = [];
  }
  paintProof();
}

/// Whether an issue has a line on the slide right now.
function proofShown(issue) {
  if (proofIgnored.has(ignoreKey(issue)) || issue.id === proofCovered) return false;
  if (!proofMoving) return true;
  const s = slideShapes.find((x) => x.id === issue.id);
  return !s || !proofMoving.has(topOf(s).id);
}

function paintProof() {
  const layer = $("proofLayer");
  layer.hidden = presenting;
  if (presenting || slideCx <= 0 || slideCy <= 0) { layer.replaceChildren(); return; }
  const lines = [];
  for (const issue of proofIssues) {
    if (!proofShown(issue)) continue;
    for (const b of issue.boxes) {
      const line = textNode("div", "proofBox " + issue.kind, "");
      line.style.left = (100 * b.x / slideCx) + "%";
      line.style.top = (100 * b.y / slideCy) + "%";
      line.style.width = (100 * b.w / slideCx) + "%";
      line.style.height = (100 * b.h / slideCy) + "%";
      // A wave is about a seventh of the line of text it is under.
      line.style.setProperty("--wave-size", (14 * b.h / slideCy) + "cqh");
      if (b.deg) line.style.transform = `rotate(${b.deg}deg)`;
      lines.push(line);
    }
  }
  layer.replaceChildren(...lines);
}

/// The top-level object `s` is part of: itself, or the outermost group.
function topOf(s) {
  for (let j = slideShapes.indexOf(s); j >= 0; j--) {
    if (slideShapes[j].depth === 0) return slideShapes[j];
  }
  return s;
}

/// The marked word of object `topId` under a point of the window, and the
/// rectangle on screen to hang its menu from.
function proofAt(topId, clientX, clientY) {
  const r = $("overlay").getBoundingClientRect();
  if (r.width <= 0 || r.height <= 0) return null;
  const px = (clientX - r.left) / r.width * slideCx;
  const py = (clientY - r.top) / r.height * slideCy;
  // A few pixels of slack: a thin line, or a single space, is hard to hit.
  const slack = 4 / r.width * slideCx;
  for (const issue of proofIssues) {
    if (!proofShown(issue)) continue;
    const s = slideShapes.find((x) => x.id === issue.id);
    if (!s || topOf(s).id !== topId) continue;
    for (const b of issue.boxes) {
      const a = b.deg * Math.PI / 180;
      const along = (px - b.x) * Math.cos(a) + (py - b.y) * Math.sin(a);
      const down = -(px - b.x) * Math.sin(a) + (py - b.y) * Math.cos(a);
      if (along < -slack || along > b.w + slack || down < 0 || down > b.h + slack) continue;
      const left = r.left + b.x / slideCx * r.width;
      const top = r.top + b.y / slideCy * r.height;
      return { issue, rect: new DOMRect(left, top, b.w / slideCx * r.width, b.h / slideCy * r.height) };
    }
  }
  return null;
}

/// The menu under a marked word. `fix` makes a replacement; `edit`, when
/// given, is the way on to typing in that text.
async function openProofMenu(issue, rect, fix, edit) {
  const spelling = issue.kind === "spelling";
  let fixes = issue.fixes;
  const seq = ++proofMenuSeq;
  if (spelling) {
    try {
      const res = await fetch("/api/proof/suggest", { method: "POST", body: issue.was });
      fixes = res.ok ? (await res.json()).fixes : [];
    } catch (e) { fixes = []; }
    // The click this menu was for has been followed by another.
    if (seq !== proofMenuSeq || presenting) return;
  }
  const items = [{ note: spelling ? "Spelling" : issue.message, kind: issue.kind }];
  for (const to of fixes) items.push({ label: to === " " ? "Use one space" : to, ic: "check", run: () => fix(to) });
  if (fixes.length === 0) items.push({ note: "No suggestions", kind: "none" });
  items.push({ label: "Ignore", ic: "eyeOff", cls: "mMinor", run: () => ignoreIssue(issue) });
  if (edit) items.push({ label: "Edit text", ic: "editText", cls: "mMinor", run: edit });
  // Placed under the words; there is no button it belongs to.
  openMenu({ getBoundingClientRect: () => rect, contains: () => false }, items);
}

/// Make a fix on the slide, against the text as the engine has it NOW.
async function fixOnSlide(issue, to) {
  const model = await fetchTextModel(issue.id);
  const para = model && (model.paragraphs || []).find((p) => p.index === issue.paragraph);
  const was = para ? (para.runs || []).map((r) => r.text).join("") : "";
  if (!para || was.slice(issue.from, issue.to) !== issue.was) {
    await loadProof();
    setStatus("That text has changed since it was checked");
    return;
  }
  // The word differences only: the pieces round it keep their formatting.
  const ops = lineOps(issue.id, para, was, was.slice(0, issue.from) + to + was.slice(issue.to));
  if (ops.length && await postEdit({ ops }, "set_run_text")) setStatus("Fixed");
}

/// Make a fix in the typing field, touching only the letters that differ,
/// so the rest keep their look and the browser's undo can take it back.
function fixInField(issue, to) {
  if (!typing) return;
  if (typeValue().slice(issue.start, issue.end) !== issue.was) { scheduleTypedProof(); return; }
  let a = 0, z = 0;
  const most = Math.min(issue.was.length, to.length);
  while (a < most && issue.was[a] === to[a]) a++;
  while (z < most - a && issue.was[issue.was.length - 1 - z] === to[to.length - 1 - z]) z++;
  const put = to.slice(a, to.length - z);
  $("typeBox").focus();
  setTypeSel(issue.start + a, issue.end - z);
  if (put) document.execCommand("insertText", false, put);
  else document.execCommand("delete");
  const at = issue.start + to.length;
  setTypeSel(at, at);
  typing.sel = [at, at];
}

function clearTypedProof() {
  clearTimeout(typedProofTimer);
  typedProofSeq++;
  typedIssues = [];
  if (typeof Highlight !== "function" || !CSS.highlights) return;
  CSS.highlights.delete("xSpelling");
  CSS.highlights.delete("xGrammar");
}

function scheduleTypedProof() {
  clearTimeout(typedProofTimer);
  if (typing) typedProofTimer = setTimeout(checkTypedText, 250);
}

async function checkTypedText() {
  const t = typing;
  if (!t || t.composing) return;
  const text = typeValue();
  const seq = ++typedProofSeq;
  let found;
  try {
    const res = await fetch("/api/proof/text", { method: "POST", body: text });
    if (!res.ok) return;
    found = (await res.json()).issues;
  } catch (e) {
    return;
  }
  if (typing !== t || seq !== typedProofSeq || typeValue() !== text) return;
  const starts = [0];
  for (const line of text.split("\n")) starts.push(starts[starts.length - 1] + line.length + 1);
  typedIssues = found.map((i) => ({ ...i, start: starts[i.paragraph] + i.from, end: starts[i.paragraph] + i.to }));
  paintTypedProof();
}

/// Draw the lines in the typing field: the browser underlines ranges of
/// the text, and the field's own content is not touched.
function paintTypedProof() {
  if (typeof Highlight !== "function" || !CSS.highlights) return;
  const ranges = { spelling: [], grammar: [] };
  if (typing && !presenting) {
    const text = typeValue();
    const [from, to] = typeSel();
    const caret = from === to && document.activeElement === $("typeBox") ? from : -1;
    for (const i of typedIssues) {
      if (proofIgnored.has(ignoreKey(i)) || text.slice(i.start, i.end) !== i.was) continue;
      // The word still being typed is not yet misspelled.
      if (i.kind === "spelling" && caret === i.end && caret === text.length) continue;
      const a = typePoint(i.start), b = typePoint(i.end);
      const range = document.createRange();
      range.setStart(a[0], a[1]);
      range.setEnd(b[0], b[1]);
      ranges[i.kind].push(range);
    }
  }
  CSS.highlights.set("xSpelling", new Highlight(...ranges.spelling));
  CSS.highlights.set("xGrammar", new Highlight(...ranges.grammar));
}

/// A click in the typing field, on marked words: their menu.
function typedProofClick(e) {
  if (!typing || e.button !== 0) return;
  const [from, to] = typeSel();
  if (from !== to) return;
  const text = typeValue();
  for (const i of typedIssues) {
    if (from < i.start || from > i.end) continue;
    if (proofIgnored.has(ignoreKey(i)) || text.slice(i.start, i.end) !== i.was) continue;
    const a = typePoint(i.start), b = typePoint(i.end);
    const range = document.createRange();
    range.setStart(a[0], a[1]);
    range.setEnd(b[0], b[1]);
    // The caret lands at the nearest letter even for a click past the end
    // of the line: only a click ON the words opens the menu.
    const hit = [...range.getClientRects()].find((r) => e.clientX >= r.left - 3 && e.clientX <= r.right + 3
      && e.clientY >= r.top - 2 && e.clientY <= r.bottom + 4);
    if (hit) { openProofMenu(i, hit, (fix) => fixInField(i, fix)); return; }
  }
}

